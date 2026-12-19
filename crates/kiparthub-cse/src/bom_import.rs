use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use kiparthub_cad::archive::{read_import_paths, ArchiveLimits};
use kiparthub_cad::importer::{ImportOptions, ProjectImporter};
use kiparthub_core::models::normalize_mpn_key;
use kiparthub_core::{KiparThubError, Result};
use kiparthub_kicad::bom::BomRow;
use kiparthub_kicad::footprint_lib::sanitize_footprint_name;
use kiparthub_kicad::project::{
    FOOTPRINT_LIB_REL, LEGACY_FOOTPRINT_LIB_REL, LEGACY_SYMBOL_LIB_REL, SYMBOL_LIB_REL,
};
use kiparthub_kicad::symbol_lib::symbol_names;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{component_from_cse_part, CsePart, CseProvider};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BomImportRowResult {
    pub references: String,
    pub mpn: String,
    /// importado | ya_existe | sin_mpn | sin_coincidencia | error
    pub status: String,
    pub part_id: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BomImportSummary {
    pub imported: usize,
    pub already_present: usize,
    pub not_found: usize,
    pub skipped: usize,
    pub failed: usize,
    pub results: Vec<BomImportRowResult>,
    pub warnings: Vec<String>,
}

fn row_mpn(row: &BomRow) -> String {
    if !row.mpn.trim().is_empty() {
        row.mpn.trim().to_string()
    } else {
        row.value.trim().to_string()
    }
}

fn entry_matches(entry: &Value, key: &str) -> bool {
    let entry_mpn = entry
        .get("mpn")
        .and_then(Value::as_str)
        .map(normalize_mpn_key)
        .unwrap_or_default();
    entry_mpn == key || normalize_mpn_key(&entry.to_string()) == key
}

/// Comprueba si el componente ya está en el proyecto (manifiesto/local
/// biblioteca KiparThub o biblioteca de símbolos/huellas del proyecto).
fn component_present_in_project(
    project_root: &Path,
    importer: &ProjectImporter,
    mpn: &str,
) -> bool {
    let key = normalize_mpn_key(mpn);
    if key.is_empty() {
        return false;
    }
    if let Ok(manifest) = importer.load_manifest() {
        if let Some(components) = manifest.get("components").and_then(Value::as_object) {
            for (manifest_key, entry) in components {
                if normalize_mpn_key(manifest_key) == key || entry_matches(entry, &key) {
                    let symbol = entry.get("symbol").and_then(Value::as_str).unwrap_or("");
                    let footprint = entry.get("footprint").and_then(Value::as_str).unwrap_or("");
                    let symbol_exists = !symbol.is_empty() && project_root.join(symbol).is_file();
                    let footprint_exists =
                        !footprint.is_empty() && project_root.join(footprint).is_file();
                    if symbol_exists || footprint_exists {
                        return true;
                    }
                }
            }
        }
    }
    let safe = sanitize_footprint_name(mpn);
    for relative in [SYMBOL_LIB_REL, LEGACY_SYMBOL_LIB_REL] {
        let symbol_path = project_root.join(relative);
        if let Ok(symbols) = fs::read_to_string(&symbol_path)
            .map_err(KiparThubError::from)
            .and_then(|text| symbol_names(&text))
        {
            if symbols.iter().any(|name| normalize_mpn_key(name) == key) {
                return true;
            }
        }
    }
    for relative in [FOOTPRINT_LIB_REL, LEGACY_FOOTPRINT_LIB_REL] {
        let footprint_path = project_root
            .join(relative)
            .join(format!("{safe}.kicad_mod"));
        if footprint_path.is_file() {
            return true;
        }
    }
    false
}

fn candidate_matches_row(candidate: &CsePart, row: &BomRow, mpn_key: &str) -> bool {
    let candidate_mpn = normalize_mpn_key(&candidate.mpn);
    let row_mpn = normalize_mpn_key(&row.mpn);
    let row_value = normalize_mpn_key(&row.value);
    let exact = candidate_mpn == mpn_key
        || (!row_mpn.is_empty() && candidate_mpn == row_mpn)
        || (!row_value.is_empty() && candidate_mpn == row_value);
    if !exact {
        return false;
    }
    let manufacturer = row.manufacturer.trim();
    if manufacturer.is_empty() {
        return true;
    }
    candidate
        .manufacturer
        .trim()
        .eq_ignore_ascii_case(manufacturer)
}

/// Añade al proyecto los componentes del esquemático/BOM que aún no estén en
/// el proyecto, buscando coincidencia exacta en CSE y descargando su ZIP KiCad.
/// Las filas ya presentes se omiten sin descargar nada.
#[allow(clippy::too_many_arguments)]
pub fn import_missing_bom_components(
    provider: &CseProvider,
    rows: &[BomRow],
    project_dir: &Path,
    email: &str,
    password: &str,
    max_bytes: usize,
    destination_dir: &Path,
    download_datasheets: bool,
) -> Result<BomImportSummary> {
    let importer = ProjectImporter::new(project_dir)?;
    let project_root = importer.root.clone();
    let mut summary = BomImportSummary::default();
    let mut processed: BTreeSet<String> = BTreeSet::new();

    for row in rows {
        let mpn = row_mpn(row);
        let key = normalize_mpn_key(&mpn);
        if key.is_empty() {
            summary.skipped += 1;
            summary.results.push(BomImportRowResult {
                references: row.references.clone(),
                mpn,
                status: "sin_mpn".to_string(),
                part_id: String::new(),
                message: "La fila no tiene MPN ni valor para identificar el componente."
                    .to_string(),
            });
            continue;
        }
        if component_present_in_project(&project_root, &importer, &mpn) {
            summary.already_present += 1;
            summary.results.push(BomImportRowResult {
                references: row.references.clone(),
                mpn,
                status: "ya_existe".to_string(),
                part_id: String::new(),
                message: "Ya existe en el proyecto; no se modificó.".to_string(),
            });
            continue;
        }
        if processed.contains(&key) {
            summary.already_present += 1;
            summary.results.push(BomImportRowResult {
                references: row.references.clone(),
                mpn,
                status: "ya_existe".to_string(),
                part_id: String::new(),
                message: "Ya procesado en esta misma importación.".to_string(),
            });
            continue;
        }
        if email.trim().is_empty() || password.is_empty() {
            return Err(KiparThubError::CredentialsMissing(
                "Falta la cuenta de Component Search Engine para descargar los componentes que faltan. \
                 Configúrala en Configuración."
                    .to_string(),
            ));
        }
        let query = if !row.mpn.trim().is_empty() {
            row.mpn.trim()
        } else {
            row.value.trim()
        };
        let parts = match provider.search_parts(query) {
            Ok(parts) => parts,
            Err(err) => {
                summary.failed += 1;
                summary.results.push(BomImportRowResult {
                    references: row.references.clone(),
                    mpn: mpn.clone(),
                    status: "error".to_string(),
                    part_id: String::new(),
                    message: err.to_string(),
                });
                summary.warnings.push(format!("{mpn}: {err}"));
                continue;
            }
        };
        let candidate = parts
            .iter()
            .find(|candidate| candidate_matches_row(candidate, row, &key))
            .or_else(|| {
                if parts.len() == 1 && row.manufacturer.trim().is_empty() {
                    parts.first()
                } else {
                    None
                }
            })
            .cloned();
        let Some(candidate) = candidate else {
            summary.not_found += 1;
            summary.results.push(BomImportRowResult {
                references: row.references.clone(),
                mpn: mpn.clone(),
                status: "sin_coincidencia".to_string(),
                part_id: String::new(),
                message: "No se encontró una coincidencia exacta en Component Search Engine."
                    .to_string(),
            });
            summary.warnings.push(format!(
                "{mpn}: sin coincidencia exacta en Component Search Engine."
            ));
            continue;
        };
        processed.insert(key.clone());
        let downloaded = match provider.download_to_file(
            &candidate.part_id,
            if candidate.mpn.is_empty() {
                &mpn
            } else {
                &candidate.mpn
            },
            email,
            password,
            destination_dir,
            max_bytes,
        ) {
            Ok(result) => result,
            Err(err) => {
                summary.failed += 1;
                summary.results.push(BomImportRowResult {
                    references: row.references.clone(),
                    mpn: mpn.clone(),
                    status: "error".to_string(),
                    part_id: candidate.part_id.clone(),
                    message: format!("No se pudo descargar el ZIP KiCad: {err}"),
                });
                summary.warnings.push(format!("{mpn}: {err}"));
                continue;
            }
        };
        let bundle = match read_import_paths(
            &[std::path::PathBuf::from(&downloaded.path)],
            &ArchiveLimits::default(),
        ) {
            Ok(bundle) => bundle,
            Err(err) => {
                summary.failed += 1;
                summary.results.push(BomImportRowResult {
                    references: row.references.clone(),
                    mpn: mpn.clone(),
                    status: "error".to_string(),
                    part_id: candidate.part_id.clone(),
                    message: format!("ZIP KiCad inválido: {err}"),
                });
                summary.warnings.push(format!("{mpn}: {err}"));
                continue;
            }
        };
        let mut part = candidate.clone();
        if row.manufacturer.trim().is_empty() {
            part.manufacturer = bundle.manufacturer.clone();
        }
        if !row.description.trim().is_empty() {
            part.description = row.description.trim().to_string();
        }
        if !row.datasheet.trim().is_empty() {
            part.datasheet_url = row.datasheet.trim().to_string();
        }
        let mut component = component_from_cse_part(&part);
        component.mpn = if candidate.mpn.is_empty() {
            mpn.clone()
        } else {
            candidate.mpn.clone()
        };
        component.has_symbol = bundle.has_symbol();
        component.has_footprint = bundle.has_footprint();
        component.has_3d_model = bundle.has_3d_model();
        let options = ImportOptions {
            allow_unadvised: false,
            allow_restricted_license: false,
            download_datasheets,
            dry_run: false,
        };
        match importer.import_component(&component, Some(&bundle), &options) {
            Ok(report) => {
                summary.imported += 1;
                summary.results.push(BomImportRowResult {
                    references: row.references.clone(),
                    mpn,
                    status: if report.updated_existing {
                        "actualizado".to_string()
                    } else {
                        "importado".to_string()
                    },
                    part_id: candidate.part_id.clone(),
                    message: format!(
                        "Añadido al proyecto: símbolo={}, huella={}, 3D={}, datasheet={}.",
                        if report.symbol_imported { "sí" } else { "no" },
                        if report.footprint_imported {
                            "sí"
                        } else {
                            "no"
                        },
                        if report.model_imported { "sí" } else { "no" },
                        if report.datasheet_imported {
                            "sí"
                        } else {
                            "no"
                        }
                    ),
                });
                for warning in report.warnings {
                    if !summary.warnings.contains(&warning) {
                        summary.warnings.push(warning);
                    }
                }
            }
            Err(err) => {
                summary.failed += 1;
                summary.results.push(BomImportRowResult {
                    references: row.references.clone(),
                    mpn: mpn.clone(),
                    status: "error".to_string(),
                    part_id: candidate.part_id.clone(),
                    message: err.to_string(),
                });
                summary.warnings.push(format!("{mpn}: {err}"));
            }
        }
    }
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, VecDeque};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use kiparthub_core::http::{HttpClient, HttpRequest, HttpResponse, HttpTransport};
    use serde_json::json;

    struct MockTransport {
        responses: Mutex<VecDeque<Result<HttpResponse>>>,
        requests: Mutex<Vec<HttpRequest>>,
    }

    impl MockTransport {
        fn new(responses: Vec<Result<HttpResponse>>) -> Arc<Self> {
            Arc::new(Self {
                responses: Mutex::new(responses.into()),
                requests: Mutex::new(Vec::new()),
            })
        }

        fn requests(&self) -> Vec<HttpRequest> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl HttpTransport for MockTransport {
        fn request(&self, req: &HttpRequest) -> Result<HttpResponse> {
            self.requests.lock().unwrap().push(req.clone());
            let mut responses = self.responses.lock().unwrap();
            responses.pop_front().unwrap_or_else(|| {
                Err(KiparThubError::network(
                    "sin respuesta simulada",
                    None,
                    None,
                ))
            })
        }
    }

    fn setup_project(dir: &Path) {
        fs::create_dir_all(dir.join(".kiparthub")).unwrap();
        fs::write(dir.join("demo.kicad_pro"), "{}").unwrap();
        fs::write(
            dir.join("sym-lib-table"),
            "(sym_lib_table\n\t(version 7)\n\t(lib (name \"Otra\") (type \"KiCad\") (uri \"${KIPRJMOD}/otra.kicad_sym\") (options \"\") (descr \"\"))\n)\n",
        )
        .unwrap();
        fs::write(dir.join("AGENTS.md"), "# Proyecto\n\nTexto propio.\n").unwrap();
        fs::write(
            dir.join(".kiparthub/manifest.json"),
            serde_json::to_string_pretty(&json!({
                "version": 1,
                "components": {
                    "EXISTENTE1": {
                        "mpn": "EXISTENTE-1",
                        "manufacturer": "Demo",
                        "symbol": "libraries/symbols/KiparThub.kicad_sym",
                        "footprint": "libraries/footprints/KiparThub.pretty/EXISTENTE-1.kicad_mod"
                    }
                },
                "updated_at": ""
            }))
            .unwrap(),
        )
        .unwrap();
        fs::create_dir_all(dir.join("libraries/footprints/KiparThub.pretty")).unwrap();
        fs::create_dir_all(dir.join("libraries/symbols")).unwrap();
        fs::write(
            dir.join("libraries/footprints/KiparThub.pretty/EXISTENTE-1.kicad_mod"),
            "(footprint \"EXISTENTE-1\"\n\t(pad \"1\" smd rect (at 0 0) (size 1 1))\n)\n",
        )
        .unwrap();
        fs::write(
            dir.join("libraries/symbols/KiparThub.kicad_sym"),
            "(kicad_symbol_lib\n\t(version 20251024)\n\t(symbol \"EXISTENTE-1\"\n\t\t(property \"Reference\" \"U\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n\t)\n)\n",
        )
        .unwrap();
    }

    fn search_response() -> Result<HttpResponse> {
        let body = json!({
            "parts": [{
                "PartID": 423264,
                "PartNo": "DEMO-REG-3V3",
                "Manuf": "TecnoKey Demo",
                "Desc": "Regulador de ejemplo",
                "Datasheet": "",
                "Has3D": "Y",
                "Package": "SOT-223"
            }]
        });
        Ok(HttpResponse {
            status: 200,
            headers: HashMap::from([("content-type".to_string(), "application/json".to_string())]),
            body: serde_json::to_vec(&body).unwrap(),
            url: "https://eagle.componentsearchengine.com/mock".to_string(),
        })
    }

    fn fixture_zip_response() -> Result<HttpResponse> {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/fixtures/LIB_DEMO-REG-3V3.zip");
        let bytes = fs::read(fixture).unwrap();
        Ok(HttpResponse {
            status: 200,
            headers: HashMap::from([("content-type".to_string(), "application/zip".to_string())]),
            body: bytes,
            url: "https://componentsearchengine.com/ga/model.php".to_string(),
        })
    }

    fn provider_with(responses: Vec<Result<HttpResponse>>) -> (CseProvider, Arc<MockTransport>) {
        let transport = MockTransport::new(responses);
        let http = HttpClient::new(Duration::from_secs(2), 10 * 1024 * 1024)
            .with_transport(transport.clone())
            .with_retries(0, Duration::ZERO);
        (CseProvider::new().with_http(http), transport)
    }

    #[test]
    fn imports_only_missing_components_and_skips_existing_without_network() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("proyecto");
        setup_project(&project);
        let (provider, transport) = provider_with(vec![search_response(), fixture_zip_response()]);
        let rows = vec![
            BomRow {
                references: "U1".into(),
                quantity: 1,
                value: "EXISTENTE-1".into(),
                mpn: "EXISTENTE-1".into(),
                manufacturer: "Demo".into(),
                ..Default::default()
            },
            BomRow {
                references: "U2".into(),
                quantity: 1,
                value: "DEMO-REG-3V3".into(),
                mpn: "DEMO-REG-3V3".into(),
                manufacturer: "TecnoKey Demo".into(),
                ..Default::default()
            },
        ];
        let destination = tmp.path().join("downloads");
        let summary = import_missing_bom_components(
            &provider,
            &rows,
            &project,
            "user@example.com",
            "pass",
            10 * 1024 * 1024,
            &destination,
            false,
        )
        .unwrap();
        assert_eq!(summary.imported, 1);
        assert_eq!(summary.already_present, 1);
        assert_eq!(summary.failed, 0);
        assert_eq!(summary.results[0].status, "ya_existe");
        assert_eq!(summary.results[1].status, "importado");
        assert_eq!(
            transport.requests().len(),
            2,
            "solo busca/descarga el que falta"
        );
        let lib =
            fs::read_to_string(project.join("libraries/symbols/KiparThub.kicad_sym")).unwrap();
        assert!(lib.contains("\"DEMO-REG-3V3\""));
        assert!(lib.contains("\"EXISTENTE-1\""));
        let fp = project.join("libraries/footprints/KiparThub.pretty/DEMO-REG-3V3.kicad_mod");
        assert!(fp.is_file());
        assert!(project
            .join("libraries/3dmodels/DEMO-REG-3V3.step")
            .is_file());
    }

    #[test]
    fn all_present_needs_no_credentials_or_network() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("proyecto");
        setup_project(&project);
        let (provider, transport) = provider_with(vec![]);
        let rows = vec![BomRow {
            references: "U1".into(),
            quantity: 1,
            mpn: "EXISTENTE-1".into(),
            manufacturer: "Demo".into(),
            ..Default::default()
        }];
        let summary = import_missing_bom_components(
            &provider,
            &rows,
            &project,
            "",
            "",
            10 * 1024 * 1024,
            &tmp.path().join("downloads"),
            false,
        )
        .unwrap();
        assert_eq!(summary.already_present, 1);
        assert_eq!(summary.imported, 0);
        assert!(transport.requests().is_empty());
    }

    #[test]
    fn missing_component_without_credentials_returns_clear_error() {
        let tmp = tempfile::tempdir().unwrap();
        let project = tmp.path().join("proyecto");
        setup_project(&project);
        let (provider, _t) = provider_with(vec![]);
        let rows = vec![BomRow {
            references: "U2".into(),
            quantity: 1,
            mpn: "NO-EXISTE".into(),
            ..Default::default()
        }];
        let err = import_missing_bom_components(
            &provider,
            &rows,
            &project,
            "",
            "",
            1024,
            &tmp.path().join("downloads"),
            false,
        )
        .unwrap_err();
        assert!(err
            .to_string()
            .contains("Falta la cuenta de Component Search Engine"));
    }
}
