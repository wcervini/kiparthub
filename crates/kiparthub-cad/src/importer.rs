use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use kiparthub_core::http::HttpClient;
use kiparthub_core::lifecycle::{lifecycle_warning, requires_confirmation, status_label};
use kiparthub_core::models::{now_iso, Component, ImportReport, LifecycleStatus};
use kiparthub_core::{KiparThubError, Result};
use kiparthub_kicad::agents_md::{update_agents_md, validate_markers};
use kiparthub_kicad::footprint_lib::{
    footprint_pad_numbers, rename_footprint, sanitize_footprint_name, set_footprint_model,
    validate_footprint_text,
};
use kiparthub_kicad::lib_tables::{update_footprint_table, update_symbol_table, LIBRARY_NICKNAME};
use kiparthub_kicad::project::{
    resolve_project_root, FOOTPRINT_LIB_REL, FP_TABLE, LEGACY_MANIFEST_REL, MANIFEST_REL,
    MODELS_DIR_REL, SYMBOL_LIB_REL, SYM_TABLE,
};
use kiparthub_kicad::symbol_lib::{
    extract_first_symbol, load_library_file, new_empty_library, rename_symbol,
    set_symbol_properties, symbol_pin_numbers, upsert_symbol, validate_library_text,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::archive::{enforce_license, AssetBundle};
use crate::datasheet::{
    datasheet_target, find_existing_pdf_for, sanitize_segment, validate_pdf_bytes,
};
use crate::model3d::{
    model_filename_for, model_kind, validate_model_against_footprint, validate_model_bytes,
};

#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    pub allow_unadvised: bool,
    pub allow_restricted_license: bool,
    pub download_datasheets: bool,
    pub dry_run: bool,
}

impl ImportOptions {
    pub fn interactive() -> Self {
        Self {
            download_datasheets: true,
            ..Default::default()
        }
    }
}

struct PlannedWrite {
    path: PathBuf,
    content: Vec<u8>,
}

/// Importador seguro de componentes a un proyecto KiCad.
pub struct ProjectImporter {
    pub root: PathBuf,
    pub http: HttpClient,
    pub max_download_mb: usize,
    pub timeout_seconds: u64,
    manifest_path: PathBuf,
    symbols_path: PathBuf,
    footprints_dir: PathBuf,
    models_dir: PathBuf,
}

impl ProjectImporter {
    pub fn new(project_dir: &Path) -> Result<Self> {
        let root = resolve_project_root(project_dir)?;
        let http = HttpClient::new(Duration::from_secs(20), 80 * 1024 * 1024);
        Ok(Self {
            manifest_path: root.join(MANIFEST_REL),
            symbols_path: root.join(SYMBOL_LIB_REL),
            footprints_dir: root.join(FOOTPRINT_LIB_REL),
            models_dir: root.join(MODELS_DIR_REL),
            root,
            http,
            max_download_mb: 80,
            timeout_seconds: 20,
        })
    }

    pub fn with_http(mut self, http: HttpClient) -> Self {
        self.http = http;
        self
    }

    pub fn with_download_limit(mut self, max_download_mb: usize) -> Self {
        self.max_download_mb = max_download_mb.max(1);
        self
    }

    /// Descarga únicamente el datasheet de un componente al proyecto.
    pub fn import_datasheet_only(
        &self,
        url: &str,
        manufacturer: &str,
        mpn: &str,
    ) -> Result<crate::datasheet::DatasheetResult> {
        crate::datasheet::download_datasheet(
            url,
            &self.root,
            manufacturer,
            mpn,
            &self.http,
            Some(self.max_download_mb * 1024 * 1024),
            false,
        )
    }

    pub fn load_manifest(&self) -> Result<Value> {
        let manifest_path = if self.manifest_path.exists() {
            self.manifest_path.clone()
        } else {
            let legacy = self.root.join(LEGACY_MANIFEST_REL);
            if legacy.exists() {
                legacy
            } else {
                return Ok(json!({"version": 1, "components": {}, "updated_at": ""}));
            }
        };
        let text = fs::read_to_string(&manifest_path).map_err(|e| {
            KiparThubError::project(format!(
                "No se pudo leer el manifiesto {}: {e}",
                manifest_path.display()
            ))
        })?;
        let data: Value = serde_json::from_str(&text).map_err(|e| {
            KiparThubError::project(format!(
                "El manifiesto {} está dañado: {e}",
                manifest_path.display()
            ))
        })?;
        if !data.is_object()
            || !data
                .get("components")
                .map(Value::is_object)
                .unwrap_or(false)
        {
            return Err(KiparThubError::project(format!(
                "El manifiesto {} tiene un formato inválido.",
                manifest_path.display()
            )));
        }
        Ok(data)
    }

    /// Vista previa de la importación sin escribir ni descargar nada.
    pub fn preview_import(
        &self,
        component: &Component,
        bundle: Option<&AssetBundle>,
        options: &ImportOptions,
    ) -> Result<ImportReport> {
        let mut opts = options.clone();
        opts.dry_run = true;
        self.import_component(component, bundle, &opts)
    }

    pub fn import_component(
        &self,
        component: &Component,
        bundle: Option<&AssetBundle>,
        options: &ImportOptions,
    ) -> Result<ImportReport> {
        let mut component = component.clone();
        if let Some(b) = bundle {
            enforce_license(b, options.allow_restricted_license)?;
            merge_bundle_metadata(&mut component, b);
        }
        if component.mpn.trim().is_empty() {
            return Err(KiparThubError::validation(
                "El componente no tiene referencia (MPN).",
            ));
        }
        let status = component.lifecycle;
        if requires_confirmation(status) && !options.allow_unadvised {
            let warning = lifecycle_warning(status);
            return Err(KiparThubError::ConfirmationRequired {
                message: format!(
                    "{}: {warning} Se requiere confirmación explícita para importarlo.",
                    component.mpn
                ),
                status: status.as_str().to_string(),
            });
        }
        // Validar AGENTS.md antes de calcular o escribir nada.
        let agents_path = self.root.join("AGENTS.md");
        let existing_agents = if agents_path.exists() {
            let text = fs::read_to_string(&agents_path)?;
            validate_markers(&text)?;
            text
        } else {
            String::new()
        };

        let manifest = self.load_manifest()?;
        let key = component.key();
        let existing = manifest
            .get("components")
            .and_then(|c| c.get(&key))
            .cloned()
            .unwrap_or_else(|| json!({}));
        let had_existing = existing.as_object().map(|o| !o.is_empty()).unwrap_or(false);

        let imported_at = now_iso();
        let mut report = ImportReport {
            component_key: key.clone(),
            mpn: component.mpn.clone(),
            manufacturer: component.manufacturer.clone(),
            project_dir: self.root.to_string_lossy().to_string(),
            imported_at: imported_at.clone(),
            updated_existing: had_existing,
            datasheet_url: component.datasheet_url.clone(),
            dry_run: options.dry_run,
            ..Default::default()
        };
        if let Some(b) = bundle {
            report.warnings.extend(b.warnings.clone());
        }
        let mut conflicts: Vec<String> = Vec::new();
        if had_existing {
            conflicts.push(format!(
                "El componente {} ya existe en el proyecto; se actualizará sin duplicar entradas.",
                component.mpn
            ));
        }

        let symbol_name = sanitize_footprint_name(&component.mpn);
        let footprint_name = sanitize_footprint_name(&component.mpn);
        let mut writes: Vec<PlannedWrite> = Vec::new();
        let mut modified_set: BTreeSet<String> = BTreeSet::new();
        let mut created_set: BTreeSet<String> = BTreeSet::new();
        let mut backups_set: BTreeSet<String> = BTreeSet::new();

        // 1) Datasheet.
        let mut ds_prop_path = existing
            .get("datasheet_local")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let datasheet_url = component.datasheet_url.clone();
        report.datasheet_url = if datasheet_url.is_empty() {
            existing
                .get("datasheet_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        } else {
            datasheet_url.clone()
        };
        if let Some(existing_pdf) =
            find_existing_pdf_for(&self.root, &component.manufacturer, &component.mpn)
        {
            if let Ok(rel) = existing_pdf.strip_prefix(&self.root) {
                let rel = rel.to_string_lossy().replace('\\', "/");
                ds_prop_path = format!("${{KIPRJMOD}}/{rel}");
                report.datasheet_imported = true;
                report.datasheet_local = ds_prop_path.clone();
                report
                    .extras
                    .insert("datasheet_reused".to_string(), json!(true));
            }
        } else if let Some(b) =
            bundle.and_then(|b| b.datasheet_bytes.as_ref().map(|bytes| (b, bytes)))
        {
            let (bundle_ref, bytes) = b;
            match validate_pdf_bytes(bytes) {
                Ok(()) => {
                    let target =
                        datasheet_target(&self.root, &component.manufacturer, &component.mpn);
                    plan_write(
                        &target,
                        bytes.clone(),
                        &self.root,
                        &mut writes,
                        &mut created_set,
                        &mut modified_set,
                        &mut backups_set,
                    );
                    if let Ok(rel) = target.strip_prefix(&self.root) {
                        let rel = rel.to_string_lossy().replace('\\', "/");
                        ds_prop_path = format!("${{KIPRJMOD}}/{rel}");
                        report.datasheet_local = ds_prop_path.clone();
                        report.datasheet_imported = true;
                    }
                    let _ = bundle_ref;
                }
                Err(error) => {
                    report.warnings.push(format!(
                        "Datasheet ignorado: {error} Se conservó el enlace original para reintentar más adelante."
                    ));
                }
            }
        } else if !datasheet_url.is_empty() {
            if !options.download_datasheets {
                report.warnings.push(
                    "Descarga de datasheet desactivada. Se conservó el enlace original para reintentar más adelante."
                        .to_string(),
                );
            } else if options.dry_run {
                let target = datasheet_target(&self.root, &component.manufacturer, &component.mpn);
                plan_write(
                    &target,
                    Vec::new(),
                    &self.root,
                    &mut writes,
                    &mut created_set,
                    &mut modified_set,
                    &mut backups_set,
                );
                if let Ok(rel) = target.strip_prefix(&self.root) {
                    let rel = rel.to_string_lossy().replace('\\', "/");
                    ds_prop_path = format!("${{KIPRJMOD}}/{rel}");
                    report.datasheet_local = ds_prop_path.clone();
                    report.datasheet_imported = true;
                }
                report.warnings.push(
                    "Vista previa: el datasheet se descargará al importar (no se ha descargado en --dry-run)."
                        .to_string(),
                );
                report
                    .extras
                    .insert("datasheet_pending_download".to_string(), json!(true));
            } else {
                let max_bytes = self.max_download_mb * 1024 * 1024;
                match self.http.get_bytes(&datasheet_url, Some(max_bytes)) {
                    Ok(response) => match validate_pdf_bytes(&response.body) {
                        Ok(()) => {
                            let target = datasheet_target(
                                &self.root,
                                &component.manufacturer,
                                &component.mpn,
                            );
                            plan_write(
                                &target,
                                response.body,
                                &self.root,
                                &mut writes,
                                &mut created_set,
                                &mut modified_set,
                                &mut backups_set,
                            );
                            if let Ok(rel) = target.strip_prefix(&self.root) {
                                let rel = rel.to_string_lossy().replace('\\', "/");
                                ds_prop_path = format!("${{KIPRJMOD}}/{rel}");
                                report.datasheet_local = ds_prop_path.clone();
                                report.datasheet_imported = true;
                            }
                        }
                        Err(error) => {
                            report.warnings.push(format!(
                                "Datasheet inválido: {error} Se conservó el enlace original para reintentar más adelante."
                            ));
                        }
                    },
                    Err(err) => {
                        let message = match err {
                            KiparThubError::Network { message, .. } => message,
                            other => other.to_string(),
                        };
                        report.warnings.push(format!(
                            "No se pudo descargar el datasheet: {message} Se conservó el enlace original para reintentar más adelante."
                        ));
                    }
                }
            }
        } else if existing
            .get("datasheet_local")
            .and_then(Value::as_str)
            .map(|s| !s.is_empty())
            .unwrap_or(false)
        {
            report.datasheet_imported = true;
            report.datasheet_local = ds_prop_path.clone();
        }
        if report.datasheet_local.is_empty() {
            if let Some(existing_local) = existing.get("datasheet_local").and_then(Value::as_str) {
                report.datasheet_local = existing_local.to_string();
                ds_prop_path = existing_local.to_string();
            }
        }

        // 2) Modelo 3D.
        let mut model_rel = existing
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut model_prop_path = if model_rel.is_empty() {
            String::new()
        } else {
            format!("${{KIPRJMOD}}/{model_rel}")
        };
        if let Some(b) = bundle {
            if let (Some(bytes), Some(filename)) =
                (b.model_bytes.as_ref(), Some(b.model_filename.as_str()))
            {
                if !filename.is_empty() {
                    let (ok, messages) = validate_model_bytes(bytes, filename);
                    if !ok {
                        for message in messages {
                            report
                                .warnings
                                .push(format!("Modelo 3D ignorado: {message}"));
                        }
                    } else {
                        let mut ext = Path::new(filename)
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("")
                            .to_lowercase();
                        if ext == "stp" {
                            ext = "step".to_string();
                        }
                        let model_filename = model_filename_for(&component.mpn, &ext);
                        let target = self.models_dir.join(&model_filename);
                        let relative = format!("{MODELS_DIR_REL}/{model_filename}");
                        model_prop_path = format!("${{KIPRJMOD}}/{relative}");
                        model_rel = relative.clone();
                        let reused = target.exists()
                            && fs::read(&target)
                                .map(|old| sha256(&old) == sha256(bytes))
                                .unwrap_or(false);
                        if reused {
                            report
                                .extras
                                .insert("model_reused".to_string(), json!(true));
                        } else {
                            plan_write(
                                &target,
                                bytes.clone(),
                                &self.root,
                                &mut writes,
                                &mut created_set,
                                &mut modified_set,
                                &mut backups_set,
                            );
                        }
                        report.model_imported = true;
                        report.model_path = relative;
                    }
                }
            }
        }

        // 3) Footprint.
        let mut footprint_rel = existing
            .get("footprint")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let mut footprint_text_final = String::new();
        if let Some(b) = bundle {
            if !b.footprint_text.is_empty() {
                validate_footprint_text(&b.footprint_text)?;
                let mut fp_text = rename_footprint(&b.footprint_text, &footprint_name)?;
                if !model_prop_path.is_empty() {
                    fp_text = set_footprint_model(&fp_text, &model_prop_path)?;
                }
                validate_footprint_text(&fp_text)?;
                let target = self
                    .footprints_dir
                    .join(format!("{footprint_name}.kicad_mod"));
                let content = if fp_text.ends_with('\n') {
                    fp_text.clone()
                } else {
                    format!("{fp_text}\n")
                };
                plan_write(
                    &target,
                    content.into_bytes(),
                    &self.root,
                    &mut writes,
                    &mut created_set,
                    &mut modified_set,
                    &mut backups_set,
                );
                footprint_rel = format!("{FOOTPRINT_LIB_REL}/{footprint_name}.kicad_mod");
                footprint_text_final = fp_text;
                report.footprint_imported = true;
                report.footprint_library = FOOTPRINT_LIB_REL.to_string();
                report.footprint_ref = format!("{LIBRARY_NICKNAME}:{footprint_name}");
                report
                    .extras
                    .insert("footprint_name".to_string(), json!(footprint_name));
            }
        }
        if !report.footprint_imported {
            let target = self
                .footprints_dir
                .join(format!("{footprint_name}.kicad_mod"));
            if target.exists() {
                footprint_text_final = fs::read_to_string(&target)?;
                if footprint_rel.is_empty() {
                    footprint_rel = format!("{FOOTPRINT_LIB_REL}/{footprint_name}.kicad_mod");
                }
            }
            if !footprint_rel.is_empty() {
                report.footprint_library = FOOTPRINT_LIB_REL.to_string();
                report.footprint_ref = existing
                    .get("footprint_ref")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
            }
        }

        // 4) Símbolo.
        let mut symbol_block_final: Option<String> = None;
        if let Some(b) = bundle {
            if !b.symbol_text.is_empty() {
                validate_library_text(&b.symbol_text)?;
                let (_, block) = extract_first_symbol(&b.symbol_text)?;
                let (renamed_block, _) = rename_symbol(&block, &symbol_name)?;
                let footprint_ref_for_symbol =
                    if !footprint_rel.is_empty() || report.footprint_imported {
                        format!("{LIBRARY_NICKNAME}:{footprint_name}")
                    } else {
                        String::new()
                    };
                let updates = symbol_property_updates(
                    &component,
                    b,
                    report.datasheet_url.as_str(),
                    &ds_prop_path,
                    &footprint_ref_for_symbol,
                );
                let updated_block = set_symbol_properties(&renamed_block, &updates)?;
                let library_text = load_library_file(&self.symbols_path)?;
                let updated_library = upsert_symbol(&library_text, &updated_block, &symbol_name)?;
                validate_library_text(&updated_library)?;
                plan_write(
                    &self.symbols_path,
                    updated_library.into_bytes(),
                    &self.root,
                    &mut writes,
                    &mut created_set,
                    &mut modified_set,
                    &mut backups_set,
                );
                report.symbol_imported = true;
                report.symbol_library = SYMBOL_LIB_REL.to_string();
                report.symbol_ref = format!("{LIBRARY_NICKNAME}:{symbol_name}");
                symbol_block_final = Some(updated_block);
            }
        }
        if !report.symbol_imported {
            let has_existing_symbol = existing
                .get("symbol")
                .and_then(Value::as_str)
                .map(|s| !s.is_empty())
                .unwrap_or(false);
            if has_existing_symbol && self.symbols_path.exists() {
                report.symbol_library = SYMBOL_LIB_REL.to_string();
                report.symbol_ref = existing
                    .get("symbol_ref")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("{LIBRARY_NICKNAME}:{symbol_name}"));
            } else if !self.symbols_path.exists() {
                plan_write(
                    &self.symbols_path,
                    new_empty_library().into_bytes(),
                    &self.root,
                    &mut writes,
                    &mut created_set,
                    &mut modified_set,
                    &mut backups_set,
                );
                report.symbol_library = SYMBOL_LIB_REL.to_string();
            } else {
                report.symbol_library = SYMBOL_LIB_REL.to_string();
            }
        }

        // 5) Correspondencia pines/pads y validación 3D.
        if !footprint_text_final.is_empty() {
            let mut warnings = Vec::new();
            if let Some(block) = &symbol_block_final {
                let symbol_pins: BTreeSet<String> =
                    symbol_pin_numbers(block)?.into_iter().collect();
                let pad_numbers: BTreeSet<String> = footprint_pad_numbers(&footprint_text_final)?
                    .into_iter()
                    .collect();
                let missing_pads: Vec<&String> = symbol_pins.difference(&pad_numbers).collect();
                let extra_pads: Vec<&String> = pad_numbers.difference(&symbol_pins).collect();
                if !missing_pads.is_empty() {
                    warnings.push(format!(
                        "El símbolo declara pines sin pad correspondiente en la huella: {}.",
                        missing_pads
                            .iter()
                            .map(|s| s.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                if !extra_pads.is_empty() {
                    warnings.push(format!(
                        "La huella contiene pads no declarados en el símbolo: {}.",
                        extra_pads
                            .iter()
                            .map(|s| s.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                if missing_pads.is_empty() && extra_pads.is_empty() {
                    report.model_checks.push(
                        "OK: los números de pin del símbolo coinciden con los pads de la huella."
                            .to_string(),
                    );
                }
            }
            for warning in warnings {
                if !report.warnings.contains(&warning) {
                    report.warnings.push(warning);
                }
            }
            let model_abs = if model_rel.is_empty() {
                None
            } else {
                Some(self.root.join(&model_rel))
            };
            let model_data = if report.model_imported {
                bundle.and_then(|b| b.model_bytes.as_deref())
            } else {
                None
            };
            let checks = validate_model_against_footprint(
                &footprint_text_final,
                model_abs.as_deref().filter(|p| p.exists()),
                model_data,
            );
            for check in &checks {
                if check.starts_with("AVISO") && !report.warnings.contains(check) {
                    report.warnings.push(check.clone());
                }
            }
            report.model_checks.extend(checks);
        }
        if !model_rel.is_empty() && !report.footprint_imported && footprint_text_final.is_empty() {
            report.warnings.push(
                "El modelo 3D se guardó, pero no hay huella importada a la que asociarlo."
                    .to_string(),
            );
        }
        if model_rel.is_empty() {
            report.warnings.push(
                "No se importó modelo 3D; puedes continuar y añadirlo más tarde.".to_string(),
            );
            report
                .model_checks
                .push("AVISO: sin modelo 3D asociado a la huella.".to_string());
        } else if model_kind(&model_rel) == "step" {
            // La comprobación geométrica ya se añadió si había huella.
        }
        if !report.footprint_imported && footprint_rel.is_empty() {
            report.warnings.push(
                "No se importó huella porque el componente no incluye archivo .kicad_mod."
                    .to_string(),
            );
        }
        if !report.symbol_imported
            && existing
                .get("symbol")
                .and_then(Value::as_str)
                .map(|s| s.is_empty())
                .unwrap_or(true)
        {
            report.warnings.push(
                "No se importó símbolo porque el componente no incluye archivo .kicad_sym. \
                 Descarga el ZIP KiCad de Component Search Engine y adjúntalo antes de importar."
                    .to_string(),
            );
        }
        if !matches!(
            status,
            LifecycleStatus::Active | LifecycleStatus::Preferred | LifecycleStatus::New
        ) {
            let warning = lifecycle_warning(status);
            if !warning.is_empty() && !report.warnings.contains(&warning) {
                report.warnings.push(warning);
            }
        }

        // 6) Tablas de bibliotecas (preservando entradas ajenas).
        let sym_table_path = self.root.join(SYM_TABLE);
        let existing_sym_table = read_optional(&sym_table_path)?;
        let updated_sym_table = update_symbol_table(existing_sym_table.as_deref())?;
        if existing_sym_table.as_deref() != Some(updated_sym_table.as_str()) {
            plan_write(
                &sym_table_path,
                updated_sym_table.into_bytes(),
                &self.root,
                &mut writes,
                &mut created_set,
                &mut modified_set,
                &mut backups_set,
            );
        }
        let fp_table_path = self.root.join(FP_TABLE);
        let existing_fp_table = read_optional(&fp_table_path)?;
        let updated_fp_table = update_footprint_table(existing_fp_table.as_deref())?;
        if existing_fp_table.as_deref() != Some(updated_fp_table.as_str()) {
            plan_write(
                &fp_table_path,
                updated_fp_table.into_bytes(),
                &self.root,
                &mut writes,
                &mut created_set,
                &mut modified_set,
                &mut backups_set,
            );
        }

        // 7) Manifiesto.
        let mut manifest_updated = manifest.clone();
        let entry = manifest_updated
            .get_mut("components")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| KiparThubError::project("Manifiesto con componentes inválidos."))?
            .entry(key.clone())
            .or_insert_with(|| json!({}));
        if !entry.is_object() {
            *entry = json!({});
        }
        let obj = entry.as_object_mut().unwrap();
        let set_str = |o: &mut serde_json::Map<String, Value>, k: &str, v: String| {
            o.insert(k.to_string(), Value::String(v));
        };
        set_str(obj, "mpn", component.mpn.clone());
        set_str(obj, "manufacturer", component.manufacturer.clone());
        set_str(obj, "description", component.description.clone());
        set_str(obj, "provider", component.provider.clone());
        set_str(
            obj,
            "provider_label",
            if component.provider_label.is_empty() {
                component.provider.clone()
            } else {
                component.provider_label.clone()
            },
        );
        set_str(
            obj,
            "provider_part_number",
            component.provider_part_number.clone(),
        );
        set_str(obj, "purchase_url", component.purchase_url.clone());
        set_str(obj, "datasheet_url", report.datasheet_url.clone());
        set_str(obj, "datasheet_local", ds_prop_path.clone());
        if report.datasheet_imported {
            let downloaded_at = if report
                .extras
                .get("datasheet_reused")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                existing
                    .get("datasheet_downloaded_at")
                    .and_then(Value::as_str)
                    .unwrap_or(&imported_at)
                    .to_string()
            } else {
                imported_at.clone()
            };
            set_str(obj, "datasheet_downloaded_at", downloaded_at);
        }
        set_str(obj, "lifecycle", status.as_str().to_string());
        set_str(obj, "lifecycle_label", status_label(status));
        set_str(obj, "lifecycle_raw", component.lifecycle_raw.clone());
        set_str(obj, "lifecycle_source", component.lifecycle_source.clone());
        set_str(
            obj,
            "lifecycle_verified_at",
            component.lifecycle_verified_at.clone(),
        );
        set_str(obj, "price", component.price_summary());
        set_str(obj, "currency", component.currency.clone());
        set_str(
            obj,
            "imported_at",
            existing
                .get("imported_at")
                .and_then(Value::as_str)
                .unwrap_or(&imported_at)
                .to_string(),
        );
        set_str(obj, "updated_at", imported_at.clone());
        obj.insert(
            "stock".to_string(),
            component.stock.map(Value::from).unwrap_or(Value::Null),
        );
        let license_note = if !component.license_note.is_empty() {
            component.license_note.clone()
        } else if let Some(b) = bundle {
            b.license_note.clone()
        } else {
            existing
                .get("license_note")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        set_str(obj, "license_note", license_note);
        let source_url = if !component.source_url.is_empty() {
            component.source_url.clone()
        } else {
            existing
                .get("source_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        set_str(obj, "source_url", source_url);
        let has_symbol = report.symbol_imported
            || existing
                .get("symbol")
                .and_then(Value::as_str)
                .map(|s| !s.is_empty())
                .unwrap_or(false);
        if has_symbol {
            set_str(obj, "symbol", SYMBOL_LIB_REL.to_string());
            set_str(
                obj,
                "symbol_ref",
                if report.symbol_ref.is_empty() {
                    existing
                        .get("symbol_ref")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string()
                } else {
                    report.symbol_ref.clone()
                },
            );
        }
        let has_footprint = report.footprint_imported
            || existing
                .get("footprint")
                .and_then(Value::as_str)
                .map(|s| !s.is_empty())
                .unwrap_or(false);
        if has_footprint {
            set_str(obj, "footprint", footprint_rel.clone());
            set_str(
                obj,
                "footprint_ref",
                if report.footprint_ref.is_empty() {
                    existing
                        .get("footprint_ref")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string()
                } else {
                    report.footprint_ref.clone()
                },
            );
        }
        let has_model = report.model_imported
            || existing
                .get("model")
                .and_then(Value::as_str)
                .map(|s| !s.is_empty())
                .unwrap_or(false);
        if has_model {
            set_str(obj, "model", model_rel.clone());
            let checks_value = if !report.model_checks.is_empty() {
                serde_json::to_value(&report.model_checks).unwrap_or(json!([]))
            } else {
                existing.get("model_checks").cloned().unwrap_or(json!([]))
            };
            obj.insert("model_checks".to_string(), checks_value);
        }
        if !component.alternatives.is_empty() {
            obj.insert(
                "alternatives".to_string(),
                serde_json::to_value(&component.alternatives).unwrap_or(json!([])),
            );
        }
        let mut all_warnings: Vec<String> = existing
            .get("warnings")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for warning in &report.warnings {
            if !all_warnings.contains(warning) {
                all_warnings.push(warning.clone());
            }
        }
        obj.insert("warnings".to_string(), json!(all_warnings));
        manifest_updated["updated_at"] = Value::String(imported_at.clone());

        let manifest_text = format!(
            "{}\n",
            serde_json::to_string_pretty(&manifest_updated).map_err(
                |e| KiparThubError::project(format!("No se pudo serializar el manifiesto: {e}"))
            )?
        );
        plan_write(
            &self.manifest_path,
            manifest_text.into_bytes(),
            &self.root,
            &mut writes,
            &mut created_set,
            &mut modified_set,
            &mut backups_set,
        );

        // 8) AGENTS.md (solo sección gestionada).
        let updated_agents = update_agents_md(&existing_agents, &manifest_updated)?;
        plan_write(
            &agents_path,
            updated_agents.into_bytes(),
            &self.root,
            &mut writes,
            &mut created_set,
            &mut modified_set,
            &mut backups_set,
        );

        report.created_files = created_set.into_iter().collect();
        report.modified_files = modified_set.into_iter().collect();
        report.backups = backups_set.into_iter().collect();
        report
            .extras
            .insert("conflicts".to_string(), json!(conflicts));

        if !options.dry_run {
            for planned in &writes {
                if let Some(parent) = planned.path.parent() {
                    fs::create_dir_all(parent)?;
                }
                backup_once(&planned.path)?;
                write_atomic(&planned.path, &planned.content)?;
            }
            // Asegurar que el directorio de bibliotecas existe aunque no se haya importado CAD.
            if !report.footprint_imported {
                // No forzar la creación de directorios vacíos si no hay recursos.
            }
        }
        Ok(report)
    }
}

/// Construye un componente local a partir de un ZIP/archivos manuales de CSE/SamacSys.
pub fn manual_component_from_bundle(
    bundle: &AssetBundle,
    mpn: &str,
    manufacturer: &str,
    description: &str,
    datasheet_url: &str,
) -> Result<Component> {
    let final_mpn = if !mpn.trim().is_empty() {
        mpn.trim().to_string()
    } else if !bundle.mpn.trim().is_empty() {
        bundle.mpn.trim().to_string()
    } else if !bundle.symbol_name.trim().is_empty() {
        bundle.symbol_name.trim().to_string()
    } else {
        bundle.footprint_name.trim().to_string()
    };
    if final_mpn.is_empty() {
        return Err(KiparThubError::validation(
            "No se pudo determinar la referencia del fabricante (MPN). \
             Indica el MPN manualmente o usa un ZIP de CSE con nombre LIB_<MPN>.zip.",
        ));
    }
    let final_manufacturer = if !manufacturer.trim().is_empty() {
        manufacturer.trim().to_string()
    } else {
        bundle.manufacturer.clone()
    };
    let final_description = if !description.trim().is_empty() {
        description.trim().to_string()
    } else {
        bundle.description.clone()
    };
    let final_datasheet = if !datasheet_url.trim().is_empty() {
        datasheet_url.trim().to_string()
    } else {
        bundle.datasheet_url.clone()
    };
    let purchase_url = bundle
        .raw_symbol_properties
        .get("Buy Link")
        .or_else(|| bundle.raw_symbol_properties.get("ProductDetailUrl"))
        .cloned()
        .unwrap_or_default();
    Ok(Component {
        provider: "cse-manual".to_string(),
        provider_label: "Component Search Engine (manual)".to_string(),
        mpn: final_mpn,
        manufacturer: final_manufacturer,
        description: final_description,
        datasheet_url: final_datasheet,
        purchase_url,
        provider_part_number: String::new(),
        lifecycle: LifecycleStatus::Unknown,
        lifecycle_raw: "Desconocido".to_string(),
        lifecycle_source: "Archivo local sin consulta de ciclo de vida".to_string(),
        lifecycle_verified_at: String::new(),
        lifecycle_notes:
            "Estado desconocido: el paquete manual no incluye información verificable \
                          del ciclo de vida del fabricante."
                .to_string(),
        has_symbol: bundle.has_symbol(),
        has_footprint: bundle.has_footprint(),
        has_3d_model: bundle.has_3d_model(),
        symbol_name: bundle.symbol_name.clone(),
        footprint_name: bundle.footprint_name.clone(),
        license_note: if bundle.license_note.is_empty() {
            "Archivo aportado manualmente por el usuario; verificar licencia en el proveedor de origen."
                .to_string()
        } else {
            bundle.license_note.clone()
        },
        extra: BTreeMap::from([("manual_bundle".to_string(), json!(true))]),
        ..Default::default()
    })
}

fn sha256(data: &[u8]) -> Vec<u8> {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finalize().to_vec()
}

fn read_optional(path: &Path) -> Result<Option<String>> {
    if !path.exists() {
        return Ok(None);
    }
    Ok(Some(fs::read_to_string(path).map_err(|e| {
        KiparThubError::project(format!("No se pudo leer {}: {e}", path.display()))
    })?))
}

fn backup_once(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archivo");
    let backup = path.with_file_name(format!("{file_name}.kiparthub.bak"));
    if !backup.exists() {
        fs::copy(path, &backup)?;
    }
    Ok(())
}

fn write_atomic(path: &Path, content: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archivo");
    let tmp = path.with_file_name(format!("{file_name}.kiparthub.tmp"));
    fs::write(&tmp, content)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

fn plan_write(
    path: &Path,
    content: Vec<u8>,
    root: &Path,
    writes: &mut Vec<PlannedWrite>,
    created: &mut BTreeSet<String>,
    modified: &mut BTreeSet<String>,
    backups: &mut BTreeSet<String>,
) {
    let rel = path
        .strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/");
    if path.exists() {
        modified.insert(rel.clone());
        let backup_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| format!("{n}.kiparthub.bak"))
            .unwrap_or_else(|| "archivo.kiparthub.bak".to_string());
        if !path.with_file_name(&backup_name).exists() {
            let backup_rel = path
                .with_file_name(&backup_name)
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or(backup_name);
            backups.insert(backup_rel);
        }
    } else {
        created.insert(rel);
    }
    // Si ya existe una escritura planificada para la misma ruta, reemplazarla.
    if let Some(existing) = writes.iter_mut().find(|w| w.path == path) {
        existing.content = content;
    } else {
        writes.push(PlannedWrite {
            path: path.to_path_buf(),
            content,
        });
    }
}

fn merge_bundle_metadata(component: &mut Component, bundle: &AssetBundle) {
    if component.mpn.trim().is_empty() && !bundle.mpn.is_empty() {
        component.mpn = bundle.mpn.clone();
    }
    if component.manufacturer.trim().is_empty() && !bundle.manufacturer.is_empty() {
        component.manufacturer = bundle.manufacturer.clone();
    }
    if component.description.trim().is_empty() && !bundle.description.is_empty() {
        component.description = bundle.description.clone();
    }
    if component.datasheet_url.trim().is_empty() && !bundle.datasheet_url.is_empty() {
        component.datasheet_url = bundle.datasheet_url.clone();
    }
    if bundle.has_symbol() {
        component.has_symbol = true;
        component.symbol_name = bundle.symbol_name.clone();
    }
    if bundle.has_footprint() {
        component.has_footprint = true;
        component.footprint_name = bundle.footprint_name.clone();
    }
    if bundle.has_3d_model() {
        component.has_3d_model = true;
    }
    if component.license_note.is_empty() && !bundle.license_note.is_empty() {
        component.license_note = bundle.license_note.clone();
    }
}

fn symbol_property_updates(
    component: &Component,
    bundle: &AssetBundle,
    datasheet_url: &str,
    ds_prop_path: &str,
    footprint_ref: &str,
) -> BTreeMap<String, String> {
    let mut updates = BTreeMap::new();
    if !footprint_ref.is_empty() {
        updates.insert("Footprint".to_string(), footprint_ref.to_string());
    }
    if !datasheet_url.is_empty() {
        updates.insert("Datasheet".to_string(), datasheet_url.to_string());
    } else if !ds_prop_path.is_empty() {
        updates.insert("Datasheet".to_string(), ds_prop_path.to_string());
    }
    if !component.description.is_empty() {
        updates.insert("Description".to_string(), component.description.clone());
    }
    if !component.manufacturer.is_empty() {
        updates.insert("Manufacturer".to_string(), component.manufacturer.clone());
    }
    updates.insert("MPN".to_string(), component.mpn.clone());
    if !component.provider_label.is_empty() || !component.provider.is_empty() {
        updates.insert(
            "Supplier".to_string(),
            if component.provider_label.is_empty() {
                component.provider.clone()
            } else {
                component.provider_label.clone()
            },
        );
    }
    if !component.provider_part_number.is_empty() {
        updates.insert(
            "Supplier Part Number".to_string(),
            component.provider_part_number.clone(),
        );
    }
    if !component.purchase_url.is_empty() {
        updates.insert("Buy Link".to_string(), component.purchase_url.clone());
    }
    updates.insert(
        "Lifecycle Status".to_string(),
        status_label(component.lifecycle),
    );
    if !component.lifecycle_raw.is_empty() {
        updates.insert("Lifecycle Raw".to_string(), component.lifecycle_raw.clone());
    }
    if !component.lifecycle_source.is_empty() {
        updates.insert(
            "Lifecycle Source".to_string(),
            component.lifecycle_source.clone(),
        );
    }
    updates.insert(
        "Lifecycle Verified".to_string(),
        if component.lifecycle_verified_at.is_empty() {
            "No verificada".to_string()
        } else {
            component.lifecycle_verified_at.clone()
        },
    );
    if !ds_prop_path.is_empty() {
        updates.insert("Datasheet Local".to_string(), ds_prop_path.to_string());
    }
    if let Some(stock) = component.stock {
        updates.insert("Stock".to_string(), stock.to_string());
    }
    if !component.price_breaks.is_empty() {
        updates.insert("Price".to_string(), component.price_summary());
    }
    if !component.currency.is_empty() {
        updates.insert("Currency".to_string(), component.currency.clone());
    }
    let license_note = if !component.license_note.is_empty() {
        component.license_note.clone()
    } else {
        bundle.license_note.clone()
    };
    if !license_note.is_empty() {
        updates.insert("License Note".to_string(), license_note);
    }
    updates
}

// Se usa en pruebas y para mantener la API de utilidades de datasheets accesible.
#[allow(dead_code)]
fn _keep_sanitize_segment() -> String {
    sanitize_segment("x", "x")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{read_import_paths, ArchiveLimits};
    use kiparthub_core::models::{FilterOptions, LifecycleStatus};

    const SYMBOL: &str = "(kicad_symbol_lib\n\t(version 20251024)\n\t(symbol \"DEMO\"\n\t\t(property \"Reference\" \"U\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n\t\t(property \"Value\" \"DEMO-1\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n\t\t(property \"Manufacturer_Part_Number\" \"DEMO-1\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n\t\t(property \"Manufacturer_Name\" \"Demo Corp\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n\t\t(symbol \"DEMO_0_1\"\n\t\t\t(rectangle (start 0 0) (end 1 1) (stroke (width 0.1) (type solid)) (fill (type none)))\n\t\t)\n\t\t(symbol \"DEMO_1_1\"\n\t\t\t(pin power_in line (at 0 0 0) (length 1.27) (name \"IN\" (effects (font (size 1.27 1.27)))) (number \"1\" (effects (font (size 1.27 1.27)))))\n\t\t\t(pin power_in line (at 2 0 0) (length 1.27) (name \"OUT\" (effects (font (size 1.27 1.27)))) (number \"2\" (effects (font (size 1.27 1.27)))))\n\t\t)\n\t)\n)\n";
    const FOOTPRINT: &str = "(footprint \"ORIGINAL\"\n\t(pad \"1\" smd rect (at 0 0) (size 1 1))\n\t(pad \"2\" smd rect (at 2 0) (size 1 1))\n\t(model \"${KIPRJMOD}/libraries/3dmodels/OLD.step\"\n\t\t(offset (xyz 0 0 0))\n\t\t(scale (xyz 1 1 1))\n\t\t(rotate (xyz 0 0 0))\n\t)\n)\n";
    const STEP: &str = "ISO-10303-21;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nCARTESIAN_POINT('',(0.0,0.0,0.0));\nCARTESIAN_POINT('',(5.0,3.0,1.0));\nEND-ISO-10303-21;\n";
    const PDF: &[u8] = b"%PDF-1.4\n00000000000000000000000000000000000000000000000000000000000000000000000000000000\n%%EOF\n";

    fn make_bundle() -> AssetBundle {
        let mut entries = BTreeMap::new();
        entries.insert(
            "LIB_DEMO-1/KiCad/demo.kicad_sym".to_string(),
            SYMBOL.as_bytes().to_vec(),
        );
        entries.insert(
            "LIB_DEMO-1/KiCad/demo.kicad_mod".to_string(),
            FOOTPRINT.as_bytes().to_vec(),
        );
        entries.insert(
            "LIB_DEMO-1/3D/demo.step".to_string(),
            STEP.as_bytes().to_vec(),
        );
        entries.insert("LIB_DEMO-1/Datasheet/demo.pdf".to_string(), PDF.to_vec());
        entries.insert("LICENSE.txt".to_string(), b"MIT license".to_vec());
        crate::archive::bundle_from_entries(&entries, "LIB_DEMO-1.zip").unwrap()
    }

    fn project_fixture() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("proyecto");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("proyecto.kicad_pro"), "{}").unwrap();
        fs::write(
            root.join("sym-lib-table"),
            "(sym_lib_table\n\t(version 7)\n\t(lib (name \"MisComponentes\") (type \"KiCad\") (uri \"${KIPRJMOD}/libraries/symbols/MisComponentes.kicad_sym\") (options \"\") (descr \"previa\"))\n)\n",
        )
        .unwrap();
        fs::write(
            root.join("AGENTS.md"),
            "# Proyecto\n\nTexto del usuario que debe conservarse.\n",
        )
        .unwrap();
        (dir, root)
    }

    fn component_from_bundle(bundle: &AssetBundle) -> Component {
        Component {
            provider: "cse-manual".to_string(),
            provider_label: "Component Search Engine (manual)".to_string(),
            mpn: "DEMO-1".to_string(),
            manufacturer: "Demo Corp".to_string(),
            description: "Componente de prueba".to_string(),
            lifecycle: LifecycleStatus::Unknown,
            lifecycle_raw: "Desconocido".to_string(),
            has_symbol: bundle.has_symbol(),
            has_footprint: bundle.has_footprint(),
            has_3d_model: bundle.has_3d_model(),
            ..Default::default()
        }
    }

    #[test]
    fn full_import_preserves_foreign_entries_and_generates_agents() {
        let (_tmp, root) = project_fixture();
        let bundle = make_bundle();
        let component = component_from_bundle(&bundle);
        let importer = ProjectImporter::new(&root).unwrap();
        let report = importer
            .import_component(&component, Some(&bundle), &ImportOptions::interactive())
            .unwrap();
        assert!(report.symbol_imported);
        assert!(report.footprint_imported);
        assert!(report.model_imported);
        assert!(report.datasheet_imported);
        assert!(root.join("libraries/symbols/KiparThub.kicad_sym").exists());
        assert!(root
            .join("libraries/footprints/KiparThub.pretty/DEMO-1.kicad_mod")
            .exists());
        assert!(root.join("libraries/3dmodels/DEMO-1.step").exists());
        assert!(root.join("datasheets/Demo_Corp/DEMO-1.pdf").exists());
        let sym_table = fs::read_to_string(root.join("sym-lib-table")).unwrap();
        assert!(sym_table.contains("MisComponentes"));
        assert!(sym_table.contains("kiparthub"));
        assert!(sym_table.contains("${KIPRJMOD}/libraries/symbols/KiparThub.kicad_sym"));
        let fp_table = fs::read_to_string(root.join("fp-lib-table")).unwrap();
        assert!(fp_table.contains("kiparthub"));
        let fp =
            fs::read_to_string(root.join("libraries/footprints/KiparThub.pretty/DEMO-1.kicad_mod"))
                .unwrap();
        assert!(fp.contains("\"DEMO-1\""));
        assert!(fp.contains("${KIPRJMOD}/libraries/3dmodels/DEMO-1.step"));
        let agents = fs::read_to_string(root.join("AGENTS.md")).unwrap();
        assert!(agents.contains("Texto del usuario que debe conservarse."));
        assert_eq!(agents.matches("<!-- KIPARTHUB-PLUGIN:START -->").count(), 1);
        assert_eq!(agents.matches("<!-- KIPARTHUB-PLUGIN:END -->").count(), 1);
        assert!(agents.contains("DEMO-1"));
        let manifest: Value = serde_json::from_str(
            &fs::read_to_string(root.join(".kiparthub/manifest.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(manifest["components"]["DEMO1"]["mpn"], "DEMO-1");
        assert!(!manifest.to_string().contains("apiKey"));
        // Backup del AGENTS original.
        assert_eq!(
            fs::read_to_string(root.join("AGENTS.md.kiparthub.bak")).unwrap(),
            "# Proyecto\n\nTexto del usuario que debe conservarse.\n"
        );
    }

    #[test]
    fn dry_run_reports_plan_without_writing() {
        let (_tmp, root) = project_fixture();
        let bundle = make_bundle();
        let component = component_from_bundle(&bundle);
        let importer = ProjectImporter::new(&root).unwrap();
        let report = importer
            .preview_import(&component, Some(&bundle), &ImportOptions::interactive())
            .unwrap();
        assert!(report.dry_run);
        assert!(!root.join("sym-lib-table.kiparthub.bak").exists());
        assert!(!root.join("libraries").exists());
        assert!(report
            .created_files
            .iter()
            .any(|f| f.contains("KiparThub.kicad_sym")));
        assert!(report.modified_files.iter().any(|f| f == "sym-lib-table"));
        let agents = fs::read_to_string(root.join("AGENTS.md")).unwrap();
        assert!(!agents.contains("KIPARTHUB-PLUGIN:START"));
    }

    #[test]
    fn reimport_is_idempotent_and_does_not_duplicate() {
        let (_tmp, root) = project_fixture();
        let bundle = make_bundle();
        let component = component_from_bundle(&bundle);
        let importer = ProjectImporter::new(&root).unwrap();
        importer
            .import_component(&component, Some(&bundle), &ImportOptions::interactive())
            .unwrap();
        let report = importer
            .import_component(&component, Some(&bundle), &ImportOptions::interactive())
            .unwrap();
        assert!(report.updated_existing);
        let lib = fs::read_to_string(root.join("libraries/symbols/KiparThub.kicad_sym")).unwrap();
        assert_eq!(lib.matches("(symbol \"DEMO-1\"").count(), 1);
        let agents = fs::read_to_string(root.join("AGENTS.md")).unwrap();
        assert_eq!(agents.matches("<!-- KIPARTHUB-PLUGIN:START -->").count(), 1);
        let table = fs::read_to_string(root.join("sym-lib-table")).unwrap();
        assert_eq!(table.matches("(name \"kiparthub\")").count(), 1);
        let manifest: Value = serde_json::from_str(
            &fs::read_to_string(root.join(".kiparthub/manifest.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(manifest["components"].as_object().unwrap().len(), 1);
    }

    #[test]
    fn confirmation_required_for_nrnd_and_restrictive_license() {
        let (_tmp, root) = project_fixture();
        let bundle = make_bundle();
        let mut component = component_from_bundle(&bundle);
        component.lifecycle = LifecycleStatus::Nrnd;
        let importer = ProjectImporter::new(&root).unwrap();
        let err = importer
            .import_component(&component, Some(&bundle), &ImportOptions::interactive())
            .unwrap_err();
        assert!(matches!(err, KiparThubError::ConfirmationRequired { .. }));
        assert_eq!(err.exit_code(), 3);

        let mut restricted = bundle.clone();
        restricted.license_restricted = true;
        let component = component_from_bundle(&restricted);
        let err = importer
            .import_component(&component, Some(&restricted), &ImportOptions::interactive())
            .unwrap_err();
        assert!(matches!(err, KiparThubError::License(_)));
        assert_eq!(err.exit_code(), 4);

        let report = importer
            .import_component(
                &component,
                Some(&restricted),
                &ImportOptions {
                    allow_restricted_license: true,
                    ..ImportOptions::interactive()
                },
            )
            .unwrap();
        assert!(report.symbol_imported);
    }

    #[test]
    fn malformed_agents_markers_abort_before_writing() {
        let (_tmp, root) = project_fixture();
        fs::write(
            root.join("AGENTS.md"),
            "<!-- TECNOKEY-PLUGIN:START -->\ncontenido sin cierre\n",
        )
        .unwrap();
        let before = fs::read_to_string(root.join("AGENTS.md")).unwrap();
        let bundle = make_bundle();
        let component = component_from_bundle(&bundle);
        let importer = ProjectImporter::new(&root).unwrap();
        let err = importer
            .import_component(&component, Some(&bundle), &ImportOptions::interactive())
            .unwrap_err();
        assert!(err.to_string().contains("marcadores"));
        assert_eq!(fs::read_to_string(root.join("AGENTS.md")).unwrap(), before);
        assert!(!root.join("libraries/symbols/KiparThub.kicad_sym").exists());
    }

    #[test]
    fn reports_pin_pad_mismatch_warning() {
        let (_tmp, root) = project_fixture();
        let mut bundle = make_bundle();
        // Quitar el pad 2 de la huella para simular desajuste.
        bundle.footprint_text =
            "(footprint \"ORIGINAL\"\n\t(pad \"1\" smd rect (at 0 0) (size 1 1))\n)\n".to_string();
        let component = component_from_bundle(&bundle);
        let importer = ProjectImporter::new(&root).unwrap();
        let report = importer
            .import_component(&component, Some(&bundle), &ImportOptions::interactive())
            .unwrap();
        assert!(report
            .warnings
            .iter()
            .any(|w| w.contains("pines sin pad correspondiente")));
    }

    #[test]
    fn project_moved_keeps_portable_paths() {
        let (tmp, root) = project_fixture();
        let bundle = make_bundle();
        let component = component_from_bundle(&bundle);
        let importer = ProjectImporter::new(&root).unwrap();
        importer
            .import_component(&component, Some(&bundle), &ImportOptions::interactive())
            .unwrap();
        let moved = tmp.path().join("otra-carpeta");
        fs::rename(&root, &moved).unwrap();
        let sym_table = fs::read_to_string(moved.join("sym-lib-table")).unwrap();
        let fp_table = fs::read_to_string(moved.join("fp-lib-table")).unwrap();
        assert!(sym_table.contains("${KIPRJMOD}"));
        assert!(!sym_table.contains(tmp.path().to_string_lossy().as_ref()));
        assert!(fp_table.contains("${KIPRJMOD}"));
        let fp = fs::read_to_string(
            moved.join("libraries/footprints/KiparThub.pretty/DEMO-1.kicad_mod"),
        )
        .unwrap();
        assert!(fp.contains("${KIPRJMOD}/libraries/3dmodels/DEMO-1.step"));
    }

    #[test]
    fn invalid_manifest_and_zip_errors_are_clear() {
        let (_tmp, root) = project_fixture();
        fs::create_dir_all(root.join(".kiparthub")).unwrap();
        fs::write(root.join(".kiparthub/manifest.json"), "{broken").unwrap();
        let importer = ProjectImporter::new(&root).unwrap();
        let err = importer.load_manifest().unwrap_err();
        assert!(err.to_string().contains("dañado"));

        let bundle = read_import_paths(&[root.join("no-existe.zip")], &ArchiveLimits::default())
            .unwrap_err();
        assert!(matches!(bundle, KiparThubError::Validation(_)));
    }

    #[test]
    fn metadata_only_import_warns_about_missing_cad() {
        let (_tmp, root) = project_fixture();
        let component = Component {
            provider: "mouser".to_string(),
            mpn: "NE555P".to_string(),
            manufacturer: "Texas Instruments".to_string(),
            lifecycle: LifecycleStatus::Active,
            datasheet_url: String::new(),
            ..Default::default()
        };
        let importer = ProjectImporter::new(&root).unwrap();
        let report = importer
            .import_component(&component, None, &ImportOptions::interactive())
            .unwrap();
        assert!(!report.symbol_imported);
        assert!(!report.footprint_imported);
        assert!(report
            .warnings
            .iter()
            .any(|w| w.contains("No se importó símbolo")));
        assert!(report
            .warnings
            .iter()
            .any(|w| w.contains("No se importó modelo 3D")));
        let _ = FilterOptions::default();
    }
}
