use std::fs;
use std::path::{Path, PathBuf};

use kiparthub_core::{KiparThubError, Result};
use kiparthub_kicad::agents_md::validate_markers;
use kiparthub_kicad::footprint_lib::{get_models, get_pads, validate_footprint_text};
use kiparthub_kicad::lib_tables::{
    validate_table_text, FOOTPRINT_URI, LEGACY_FOOTPRINT_URI, LEGACY_LIBRARY_NICKNAME,
    LEGACY_SYMBOL_URI, LIBRARY_NICKNAME, SYMBOL_URI,
};
use kiparthub_kicad::project::{
    project_info, resolve_project_root, FP_TABLE, LEGACY_FOOTPRINT_LIB_REL, LEGACY_MANIFEST_REL,
    LEGACY_SYMBOL_LIB_REL, MANIFEST_REL, SYM_TABLE,
};
use kiparthub_kicad::sexpr::{child_blocks, parse_sexpr_value, root_open_index, SExpr};
use kiparthub_kicad::symbol_lib::{extract_symbol_blocks, validate_library_text};
use serde::{Deserialize, Serialize};

use crate::datasheet::validate_pdf_bytes;
use crate::model3d::{model_kind, validate_model_against_footprint, validate_model_bytes};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckResult {
    pub ok: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ValidationReport {
    pub ok: bool,
    pub project: String,
    pub checks: Vec<CheckResult>,
}

impl ValidationReport {
    fn push(&mut self, ok: bool, message: impl Into<String>) {
        self.checks.push(CheckResult {
            ok,
            message: message.into(),
        });
        if !ok {
            self.ok = false;
        }
    }

    pub fn text(&self) -> String {
        let mut lines = Vec::new();
        for check in &self.checks {
            lines.push(format!(
                "{}: {}",
                if check.ok { "OK" } else { "ERROR" },
                check.message
            ));
        }
        lines.join("\n")
    }
}

fn table_has_lib(text: &str, kind: &str, nickname: &str) -> Result<bool> {
    validate_table_text(text, kind)?;
    let open_index = root_open_index(text)?;
    for block in child_blocks(text, open_index)? {
        if block.head != "lib" {
            continue;
        }
        let tokens = parse_sexpr_value(block.raw(text))?;
        for child in tokens.iter().skip(1) {
            if let Some(list) = child.as_list() {
                if list.first().and_then(SExpr::as_atom) == Some("name") {
                    if let Some(value) = list.get(1).and_then(SExpr::as_atom) {
                        if value == nickname {
                            return Ok(true);
                        }
                    }
                }
            }
        }
    }
    Ok(false)
}

fn check_data_file(root: &Path, relative: &str, report: &mut ValidationReport, label: &str) {
    if relative.starts_with("${KIPRJMOD}/") {
        let rel = relative.trim_start_matches("${KIPRJMOD}/");
        let path = root.join(rel);
        if path.exists() {
            report.push(true, format!("{label} resoluble: {relative}"));
        } else {
            report.push(
                false,
                format!("{label} no existe en el proyecto: {relative}"),
            );
        }
    } else if relative.starts_with('/') || relative.contains(":\\") {
        report.push(
            false,
            format!("{label} usa una ruta absoluta en lugar de ${{KIPRJMOD}}: {relative}"),
        );
    } else if !relative.is_empty() {
        let path = root.join(relative);
        if path.exists() {
            report.push(true, format!("{label} relativo resoluble: {relative}"));
        } else {
            report.push(false, format!("{label} no existe: {relative}"));
        }
    }
}

/// Valida estructura, tablas, bibliotecas, recursos 3D, datasheets y AGENTS.md.
pub fn validate_project(project_path: &Path) -> Result<ValidationReport> {
    let root = resolve_project_root(project_path)?;
    let info = project_info(&root)?;
    let mut report = ValidationReport {
        ok: true,
        project: root.to_string_lossy().to_string(),
        checks: Vec::new(),
    };
    if info.kicad_pro.is_empty() {
        report.push(
            true,
            "AVISO: no se encontró .kicad_pro; la carpeta se trata como proyecto genérico.",
        );
    } else {
        report.push(
            true,
            format!("Proyecto KiCad detectado: {}", info.kicad_pro),
        );
    }

    // Tablas de bibliotecas (se acepta la entrada nueva kiparthub o la heredada tecnokey).
    let sym_table_path = root.join(SYM_TABLE);
    if sym_table_path.exists() {
        let text = fs::read_to_string(&sym_table_path)?;
        match table_has_lib(&text, "sym_lib_table", LIBRARY_NICKNAME) {
            Ok(true) => {
                report.push(true, "Tabla sym-lib-table válida con entrada kiparthub.");
                if !text.contains(SYMBOL_URI) {
                    report.push(false, "sym-lib-table no usa la URI portable de KiparThub.");
                }
            }
            Ok(false) => match table_has_lib(&text, "sym_lib_table", LEGACY_LIBRARY_NICKNAME) {
                Ok(true) => {
                    report.push(
                        true,
                        "Tabla sym-lib-table válida con entrada heredada tecnokey.",
                    );
                    if !text.contains(LEGACY_SYMBOL_URI) {
                        report.push(
                            false,
                            "sym-lib-table heredada no usa la URI portable de TecnoKey.",
                        );
                    }
                }
                Ok(false) => report.push(
                    false,
                    "sym-lib-table no contiene la entrada kiparthub ni la heredada tecnokey.",
                ),
                Err(e) => report.push(false, format!("sym-lib-table inválida: {e}")),
            },
            Err(e) => report.push(false, format!("sym-lib-table inválida: {e}")),
        }
    } else {
        report.push(false, "No existe sym-lib-table en el proyecto.");
    }
    let fp_table_path = root.join(FP_TABLE);
    if fp_table_path.exists() {
        let text = fs::read_to_string(&fp_table_path)?;
        match table_has_lib(&text, "fp_lib_table", LIBRARY_NICKNAME) {
            Ok(true) => {
                report.push(true, "Tabla fp-lib-table válida con entrada kiparthub.");
                if !text.contains(FOOTPRINT_URI) {
                    report.push(false, "fp-lib-table no usa la URI portable de KiparThub.");
                }
            }
            Ok(false) => match table_has_lib(&text, "fp_lib_table", LEGACY_LIBRARY_NICKNAME) {
                Ok(true) => {
                    report.push(
                        true,
                        "Tabla fp-lib-table válida con entrada heredada tecnokey.",
                    );
                    if !text.contains(LEGACY_FOOTPRINT_URI) {
                        report.push(
                            false,
                            "fp-lib-table heredada no usa la URI portable de TecnoKey.",
                        );
                    }
                }
                Ok(false) => report.push(
                    false,
                    "fp-lib-table no contiene la entrada kiparthub ni la heredada tecnokey.",
                ),
                Err(e) => report.push(false, format!("fp-lib-table inválida: {e}")),
            },
            Err(e) => report.push(false, format!("fp-lib-table inválida: {e}")),
        }
    } else {
        report.push(false, "No existe fp-lib-table en el proyecto.");
    }

    // Biblioteca de símbolos.
    let symbol_lib = if root.join("libraries/symbols/KiparThub.kicad_sym").exists() {
        root.join("libraries/symbols/KiparThub.kicad_sym")
    } else {
        root.join(LEGACY_SYMBOL_LIB_REL)
    };
    let mut symbol_names = Vec::new();
    if symbol_lib.exists() {
        match fs::read_to_string(&symbol_lib)
            .map_err(KiparThubError::from)
            .and_then(|text| {
                validate_library_text(&text)?;
                extract_symbol_blocks(&text)
            }) {
            Ok(blocks) => {
                symbol_names = blocks.iter().map(|(name, _)| name.clone()).collect();
                report.push(
                    true,
                    format!(
                        "Biblioteca de símbolos válida ({} símbolos: {}).",
                        blocks.len(),
                        symbol_names.join(", ")
                    ),
                );
            }
            Err(e) => report.push(false, format!("Biblioteca de símbolos inválida: {e}")),
        }
    } else {
        report.push(
            false,
            "No existe libraries/symbols/KiparThub.kicad_sym (ni la heredada TecnoKey.kicad_sym).",
        );
    }

    // Huellas y asociaciones 3D.
    let footprints_dir = if root.join("libraries/footprints/KiparThub.pretty").is_dir() {
        root.join("libraries/footprints/KiparThub.pretty")
    } else {
        root.join(LEGACY_FOOTPRINT_LIB_REL)
    };
    let mut footprint_names = Vec::new();
    if footprints_dir.is_dir() {
        let mut files: Vec<PathBuf> = fs::read_dir(&footprints_dir)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("kicad_mod"))
            .collect();
        files.sort();
        if files.is_empty() {
            report.push(true, "Directorio de huellas KiparThub vacío.");
        }
        for path in files {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            footprint_names.push(name.trim_end_matches(".kicad_mod").to_string());
            let text = fs::read_to_string(&path)?;
            match validate_footprint_text(&text).and_then(|_| get_pads(&text)) {
                Ok(pads) => {
                    report.push(true, format!("{} válida ({} pads).", name, pads.len()));
                }
                Err(e) => {
                    report.push(false, format!("Huella {name} inválida: {e}"));
                    continue;
                }
            }
            let models = get_models(&text)?;
            for model in &models {
                if model.path.contains("${KIPRJMOD}") {
                    report.push(
                        true,
                        format!("{name}: modelo con ruta portable {}", model.path),
                    );
                } else {
                    report.push(
                        false,
                        format!("{name}: modelo sin ruta ${{KIPRJMOD}}: {}", model.path),
                    );
                }
                let path_for_model = if let Some(rel) = model.path.strip_prefix("${KIPRJMOD}/") {
                    Some(root.join(rel))
                } else if !model.path.starts_with('/') {
                    Some(root.join(&model.path))
                } else {
                    None
                };
                if let Some(model_path) = path_for_model {
                    if model_path.exists() {
                        let data = fs::read(&model_path)?;
                        let (ok, messages) = validate_model_bytes(&data, &model.path);
                        if ok {
                            report.push(
                                true,
                                format!("{name}: modelo 3D válido ({})", model_path.display()),
                            );
                            for message in messages {
                                report.push(true, format!("{name}: {message}"));
                            }
                        } else {
                            report.push(
                                false,
                                format!("{name}: modelo 3D inválido: {}", messages.join("; ")),
                            );
                        }
                        let checks =
                            validate_model_against_footprint(&text, Some(&model_path), Some(&data));
                        for check in checks {
                            report.push(true, format!("{name}: {check}"));
                        }
                    } else {
                        report.push(false, format!("{name}: falta el modelo 3D {}", model.path));
                    }
                }
            }
        }
    } else {
        report.push(
            false,
            "No existe libraries/footprints/KiparThub.pretty (ni la heredada TecnoKey.pretty).",
        );
    }

    // Manifiesto (nuevo o heredado).
    let manifest_path = if root.join(MANIFEST_REL).exists() {
        root.join(MANIFEST_REL)
    } else if root.join(LEGACY_MANIFEST_REL).exists() {
        root.join(LEGACY_MANIFEST_REL)
    } else {
        root.join(MANIFEST_REL)
    };
    if manifest_path.exists() {
        match fs::read_to_string(&manifest_path)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        {
            Some(value)
                if value
                    .get("components")
                    .map(|c| c.is_object())
                    .unwrap_or(false) =>
            {
                let count = value["components"]
                    .as_object()
                    .map(|o| o.len())
                    .unwrap_or(0);
                report.push(true, format!("Manifiesto válido ({count} componentes)."));
                if let Some(components) = value["components"].as_object() {
                    for (key, entry) in components {
                        let mpn = entry.get("mpn").and_then(|v| v.as_str()).unwrap_or(key);
                        if let Some(ds) = entry.get("datasheet_local").and_then(|v| v.as_str()) {
                            if !ds.is_empty() {
                                check_data_file(
                                    &root,
                                    ds,
                                    &mut report,
                                    &format!("Datasheet de {mpn}"),
                                );
                            }
                        }
                        if let Some(ds_url) = entry.get("datasheet_url").and_then(|v| v.as_str()) {
                            if !ds_url.is_empty()
                                && entry
                                    .get("datasheet_local")
                                    .and_then(|v| v.as_str())
                                    .map(|s| s.is_empty())
                                    .unwrap_or(true)
                            {
                                report.push(
                                    true,
                                    format!("{mpn}: conserva URL de datasheet para reintentar."),
                                );
                            }
                        }
                        if let Some(model) = entry.get("model").and_then(|v| v.as_str()) {
                            if !model.is_empty() {
                                check_data_file(
                                    &root,
                                    &format!("${{KIPRJMOD}}/{model}"),
                                    &mut report,
                                    &format!("Modelo 3D de {mpn}"),
                                );
                            }
                        }
                        for warning in entry
                            .get("warnings")
                            .and_then(|v| v.as_array())
                            .unwrap_or(&vec![])
                        {
                            if let Some(text) = warning.as_str() {
                                report.push(true, format!("{mpn}: AVISO: {text}"));
                            }
                        }
                    }
                }
            }
            Some(_) => report.push(false, "El manifiesto tiene un formato inválido."),
            None => report.push(false, "El manifiesto no contiene JSON válido."),
        }
    } else {
        report.push(
            true,
            "Sin manifiesto (.kiparthub/manifest.json): proyecto aún sin importar.",
        );
    }

    // AGENTS.md.
    let agents_path = root.join("AGENTS.md");
    if agents_path.exists() {
        let text = fs::read_to_string(&agents_path)?;
        match validate_markers(&text) {
            Ok(()) => {
                if text.contains("<!-- KIPARTHUB-PLUGIN:START -->") {
                    report.push(true, "AGENTS.md con marcadores de KiparThub válidos.");
                } else if text.contains("<!-- TECNOKEY-PLUGIN:START -->") {
                    report.push(
                        true,
                        "AGENTS.md con marcadores heredados de TecnoKey válidos.",
                    );
                } else {
                    report.push(true, "AGENTS.md existe sin sección gestionada todavía.");
                }
            }
            Err(e) => report.push(false, format!("AGENTS.md: {e}")),
        }
    } else {
        report.push(true, "Sin AGENTS.md todavía; se creará al importar.");
    }

    if symbol_names.is_empty() && !footprint_names.is_empty() {
        report.push(
            true,
            "Hay huellas sin símbolos correspondientes; revisar importaciones parciales.",
        );
    }
    Ok(report)
}

/// Valida una huella suelta y opcionalmente un modelo 3D.
pub fn validate_3d(footprint_path: &Path, model_path: Option<&Path>) -> Result<Vec<CheckResult>> {
    if !footprint_path.exists() {
        return Err(KiparThubError::validation(format!(
            "No existe la huella: {}",
            footprint_path.display()
        )));
    }
    let text = fs::read_to_string(footprint_path)?;
    validate_footprint_text(&text)?;
    let mut checks = Vec::new();
    let pads = get_pads(&text)?;
    checks.push(CheckResult {
        ok: true,
        message: format!("Huella válida con {} pads.", pads.len()),
    });
    if let Some(model_path) = model_path {
        if !model_path.exists() {
            return Err(KiparThubError::validation(format!(
                "No existe el modelo 3D: {}",
                model_path.display()
            )));
        }
        let data = fs::read(model_path)?;
        let filename = model_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("modelo.step");
        let (ok, messages) = validate_model_bytes(&data, filename);
        checks.push(CheckResult {
            ok,
            message: if ok {
                format!("Modelo 3D válido ({filename}).")
            } else {
                format!("Modelo 3D inválido: {}", messages.join("; "))
            },
        });
        for message in messages {
            if !ok {
                checks.push(CheckResult { ok: false, message });
            } else {
                checks.push(CheckResult { ok: true, message });
            }
        }
        let model_checks = validate_model_against_footprint(&text, Some(model_path), Some(&data));
        for check in model_checks {
            checks.push(CheckResult {
                ok: !check.starts_with("AVISO"),
                message: check,
            });
        }
    } else {
        let model_checks = validate_model_against_footprint(&text, None, None);
        for check in model_checks {
            checks.push(CheckResult {
                ok: !check.starts_with("AVISO"),
                message: check,
            });
        }
    }
    Ok(checks)
}

#[allow(dead_code)]
fn _keep_model_kind() -> &'static str {
    model_kind("x.step")
}

#[allow(dead_code)]
fn _keep_datasheet_validator() -> std::result::Result<(), String> {
    validate_pdf_bytes(b"")
}
