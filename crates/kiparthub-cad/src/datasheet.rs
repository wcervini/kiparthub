use std::fs;
use std::path::{Path, PathBuf};

use kiparthub_core::http::HttpClient;
use kiparthub_core::{KiparThubError, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DatasheetResult {
    pub ok: bool,
    pub relative_path: String,
    pub property_path: String,
    #[serde(skip)]
    pub absolute_path: Option<PathBuf>,
    pub filename: String,
    pub error: String,
    pub reused: bool,
}

pub fn sanitize_segment(value: &str, fallback: &str) -> String {
    let cleaned: String = value
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '_' | '+' | '@' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches(|c| c == '.' || c == '_');
    let truncated: String = cleaned.chars().take(100).collect();
    if truncated.is_empty() {
        fallback.to_string()
    } else {
        truncated
    }
}

/// Valida que los bytes sean un PDF reconocible (cabecera y marcador de cierre).
pub fn validate_pdf_bytes(data: &[u8]) -> std::result::Result<(), String> {
    if data.is_empty() {
        return Err("El PDF está vacío.".to_string());
    }
    if data.len() < 64 {
        return Err("El archivo es demasiado pequeño para ser un PDF válido.".to_string());
    }
    let head = &data[..data.len().min(1024)];
    if !head.windows(5).any(|w| w == b"%PDF-") {
        return Err("El archivo descargado no comienza con la cabecera %PDF-.".to_string());
    }
    let tail_start = data.len().saturating_sub(4096);
    let tail = &data[tail_start..];
    if !tail.windows(5).any(|w| w == b"%%EOF") {
        return Err("El PDF no contiene el marcador de cierre %%EOF.".to_string());
    }
    Ok(())
}

pub fn datasheet_dir(project_dir: &Path, manufacturer: &str) -> PathBuf {
    project_dir
        .join("datasheets")
        .join(sanitize_segment(manufacturer, "fabricante_desconocido"))
}

/// Devuelve la ruta objetivo `datasheets/<fabricante>/<referencia>.pdf`.
pub fn datasheet_target(project_dir: &Path, manufacturer: &str, mpn: &str) -> PathBuf {
    datasheet_dir(project_dir, manufacturer)
        .join(format!("{}.pdf", sanitize_segment(mpn, "componente")))
}

/// Busca un PDF válido existente en la ruta nueva o en la estructura heredada
/// `datasheets/<fabricante>/<referencia>/*.pdf`.
pub fn find_existing_pdf_for(project_dir: &Path, manufacturer: &str, mpn: &str) -> Option<PathBuf> {
    let target = datasheet_target(project_dir, manufacturer, mpn);
    if is_valid_pdf_file(&target) {
        return Some(target);
    }
    let legacy_dir =
        datasheet_dir(project_dir, manufacturer).join(sanitize_segment(mpn, "componente"));
    find_existing_pdf(&legacy_dir)
}

pub fn find_existing_pdf(directory: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(directory).ok()?;
    let mut candidates: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("pdf"))
                .unwrap_or(false)
        })
        .collect();
    candidates.sort();
    candidates.into_iter().find(|p| is_valid_pdf_file(p))
}

fn is_valid_pdf_file(path: &Path) -> bool {
    fs::read(path)
        .map(|data| validate_pdf_bytes(&data).is_ok())
        .unwrap_or(false)
}

fn result_from_path(path: &Path, project_dir: &Path, reused: bool) -> Result<DatasheetResult> {
    let rel = path
        .canonicalize()
        .ok()
        .and_then(|abs| {
            project_dir
                .canonicalize()
                .ok()
                .and_then(|root| abs.strip_prefix(root).ok().map(Path::to_path_buf))
        })
        .unwrap_or_else(|| path.strip_prefix(project_dir).unwrap_or(path).to_path_buf());
    let rel_posix = rel.to_string_lossy().replace('\\', "/");
    Ok(DatasheetResult {
        ok: true,
        property_path: format!("${{KIPRJMOD}}/{rel_posix}"),
        relative_path: rel_posix,
        absolute_path: Some(path.to_path_buf()),
        filename: path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string(),
        error: String::new(),
        reused,
    })
}

fn store_pdf_atomic(target: &Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = target.with_extension("pdf.tecnokey.tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, target)?;
    Ok(())
}

pub fn import_datasheet_bytes(
    data: &[u8],
    project_dir: &Path,
    manufacturer: &str,
    mpn: &str,
    filename: Option<&str>,
) -> Result<DatasheetResult> {
    if let Err(error) = validate_pdf_bytes(data) {
        return Ok(DatasheetResult {
            ok: false,
            error,
            ..Default::default()
        });
    }
    if let Some(existing) = find_existing_pdf_for(project_dir, manufacturer, mpn) {
        return result_from_path(&existing, project_dir, true);
    }
    let target = match filename {
        Some(name) if !name.trim().is_empty() => {
            let base = sanitize_segment(name, "datasheet.pdf");
            let base = if base.to_lowercase().ends_with(".pdf") {
                base
            } else {
                format!("{base}.pdf")
            };
            datasheet_dir(project_dir, manufacturer).join(base)
        }
        _ => datasheet_target(project_dir, manufacturer, mpn),
    };
    store_pdf_atomic(&target, data)?;
    result_from_path(&target, project_dir, false)
}

pub fn download_datasheet(
    url: &str,
    project_dir: &Path,
    manufacturer: &str,
    mpn: &str,
    http: &HttpClient,
    max_bytes: Option<usize>,
    dry_run: bool,
) -> Result<DatasheetResult> {
    if url.is_empty() {
        return Ok(DatasheetResult {
            ok: false,
            error: "El componente no tiene URL de datasheet.".to_string(),
            ..Default::default()
        });
    }
    if let Some(existing) = find_existing_pdf_for(project_dir, manufacturer, mpn) {
        return result_from_path(&existing, project_dir, true);
    }
    let target = datasheet_target(project_dir, manufacturer, mpn);
    if dry_run {
        let rel = target
            .strip_prefix(project_dir)
            .unwrap_or(&target)
            .to_string_lossy()
            .replace('\\', "/");
        return Ok(DatasheetResult {
            ok: true,
            property_path: format!("${{KIPRJMOD}}/{rel}"),
            relative_path: rel,
            absolute_path: Some(target),
            filename: sanitize_segment(mpn, "componente") + ".pdf",
            error: String::new(),
            reused: false,
        });
    }
    let response = match http.get_bytes(url, max_bytes) {
        Ok(response) => response,
        Err(err) => {
            let msg = match err {
                KiparThubError::Network { message, .. } => message,
                other => other.to_string(),
            };
            return Ok(DatasheetResult {
                ok: false,
                error: format!("No se pudo descargar el datasheet: {msg}"),
                ..Default::default()
            });
        }
    };
    if let Err(error) = validate_pdf_bytes(&response.body) {
        return Ok(DatasheetResult {
            ok: false,
            error: format!("Datasheet inválido: {error}"),
            ..Default::default()
        });
    }
    store_pdf_atomic(&target, &response.body)?;
    result_from_path(&target, project_dir, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_pdf() -> Vec<u8> {
        let mut data = b"%PDF-1.4\n".to_vec();
        data.extend(std::iter::repeat_n(b'A', 80));
        data.extend_from_slice(b"\n%%EOF\n");
        data
    }

    #[test]
    fn validates_pdf_signature_and_eof() {
        assert!(validate_pdf_bytes(&valid_pdf()).is_ok());
        assert!(validate_pdf_bytes(b"not a pdf").is_err());
        let mut no_eof = valid_pdf();
        no_eof.truncate(20);
        assert!(validate_pdf_bytes(&no_eof).is_err());
    }

    #[test]
    fn organizes_datasheet_by_manufacturer_and_mpn() {
        let dir = tempfile::tempdir().unwrap();
        let result = import_datasheet_bytes(
            &valid_pdf(),
            dir.path(),
            "Texas Instruments",
            "NE555P",
            None,
        )
        .unwrap();
        assert!(result.ok);
        assert_eq!(
            result.relative_path,
            "datasheets/Texas_Instruments/NE555P.pdf"
        );
        assert_eq!(
            result.property_path,
            "${KIPRJMOD}/datasheets/Texas_Instruments/NE555P.pdf"
        );
        let second = import_datasheet_bytes(
            &valid_pdf(),
            dir.path(),
            "Texas Instruments",
            "NE555P",
            None,
        )
        .unwrap();
        assert!(second.reused);
    }

    #[test]
    fn finds_legacy_nested_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir
            .path()
            .join("datasheets/Texas_Instruments/NE555P/NE555P-demo.pdf");
        fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        fs::write(&legacy, valid_pdf()).unwrap();
        let found = find_existing_pdf_for(dir.path(), "Texas Instruments", "NE555P").unwrap();
        assert_eq!(found, legacy);
    }
}
