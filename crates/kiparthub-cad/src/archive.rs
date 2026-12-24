use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use kiparthub_core::{KiparThubError, Result};
use kiparthub_kicad::footprint_lib::{footprint_name, validate_footprint_text};
use kiparthub_kicad::symbol_lib::{
    extract_first_symbol, extract_symbol_blocks, symbol_properties, validate_library_text,
};
use serde::{Deserialize, Serialize};

use crate::datasheet::validate_pdf_bytes;
use crate::model3d::{model_kind, validate_model_bytes};

pub const MAX_ARCHIVE_TOTAL: u64 = 300 * 1024 * 1024;
pub const MAX_ENTRY_SIZE: u64 = 120 * 1024 * 1024;
pub const MAX_ZIP_ENTRIES: usize = 5000;
pub const MAX_COMPRESSION_RATIO: u64 = 200;
pub const RESTRICTIVE_LICENSE_PHRASES: [&str; 7] = [
    "evaluation only",
    "non-commercial",
    "noncommercial",
    "not for commercial",
    "no comercial",
    "solo evaluación",
    "solo evaluacion",
];

#[derive(Debug, Clone, Copy)]
pub struct ArchiveLimits {
    pub max_entries: usize,
    pub max_entry_size: u64,
    pub max_total_size: u64,
    pub max_compression_ratio: u64,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_entries: MAX_ZIP_ENTRIES,
            max_entry_size: MAX_ENTRY_SIZE,
            max_total_size: MAX_ARCHIVE_TOTAL,
            max_compression_ratio: MAX_COMPRESSION_RATIO,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AssetBundle {
    pub symbol_text: String,
    pub symbol_name: String,
    pub raw_symbol_properties: BTreeMap<String, String>,
    pub footprint_text: String,
    pub footprint_name: String,
    pub model_bytes: Option<Vec<u8>>,
    pub model_filename: String,
    pub datasheet_bytes: Option<Vec<u8>>,
    pub datasheet_filename: String,
    pub datasheet_url: String,
    pub mpn: String,
    pub manufacturer: String,
    pub description: String,
    pub license_note: String,
    pub license_restricted: bool,
    pub license_files: Vec<String>,
    pub source_files: Vec<String>,
    pub warnings: Vec<String>,
}

impl AssetBundle {
    pub fn has_symbol(&self) -> bool {
        !self.symbol_text.is_empty()
    }
    pub fn has_footprint(&self) -> bool {
        !self.footprint_text.is_empty()
    }
    pub fn has_3d_model(&self) -> bool {
        self.model_bytes.is_some() && !self.model_filename.is_empty()
    }
    pub fn has_datasheet(&self) -> bool {
        self.datasheet_bytes.is_some() || !self.datasheet_url.is_empty()
    }

    pub fn summary(&self) -> BundleSummary {
        BundleSummary {
            has_symbol: self.has_symbol(),
            has_footprint: self.has_footprint(),
            has_3d_model: self.has_3d_model(),
            has_datasheet: self.has_datasheet(),
            symbol_name: self.symbol_name.clone(),
            footprint_name: self.footprint_name.clone(),
            model_filename: self.model_filename.clone(),
            datasheet_filename: self.datasheet_filename.clone(),
            model_bytes: self.model_bytes.as_ref().map(Vec::len).unwrap_or(0),
            datasheet_bytes: self.datasheet_bytes.as_ref().map(Vec::len).unwrap_or(0),
            mpn: self.mpn.clone(),
            manufacturer: self.manufacturer.clone(),
            description: self.description.clone(),
            datasheet_url: self.datasheet_url.clone(),
            license_note: self.license_note.clone(),
            license_restricted: self.license_restricted,
            license_files: self.license_files.clone(),
            source_files: self.source_files.clone(),
            warnings: self.warnings.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BundleSummary {
    pub has_symbol: bool,
    pub has_footprint: bool,
    pub has_3d_model: bool,
    pub has_datasheet: bool,
    pub symbol_name: String,
    pub footprint_name: String,
    pub model_filename: String,
    pub datasheet_filename: String,
    pub model_bytes: usize,
    pub datasheet_bytes: usize,
    pub mpn: String,
    pub manufacturer: String,
    pub description: String,
    pub datasheet_url: String,
    pub license_note: String,
    pub license_restricted: bool,
    pub license_files: Vec<String>,
    pub source_files: Vec<String>,
    pub warnings: Vec<String>,
}

fn normalize_key(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn property_lookup(props: &BTreeMap<String, String>, candidates: &[&str]) -> String {
    let normalized: BTreeMap<String, String> = props
        .iter()
        .map(|(k, v)| (normalize_key(k), v.trim().to_string()))
        .collect();
    for candidate in candidates {
        if let Some(value) = normalized.get(&normalize_key(candidate)) {
            if !value.is_empty() {
                return value.clone();
            }
        }
    }
    String::new()
}

fn apply_symbol_properties(bundle: &mut AssetBundle, block_text: &str) -> Result<()> {
    let props = symbol_properties(block_text)?;
    bundle.raw_symbol_properties.extend(props.clone());
    if bundle.mpn.is_empty() {
        bundle.mpn = property_lookup(
            &props,
            &[
                "Manufacturer_Part_Number",
                "Manufacturer Part Number",
                "ManufacturerPartNumber",
                "MPN",
                "MP",
                "Part Number",
                "Value",
            ],
        );
    }
    if bundle.manufacturer.is_empty() {
        bundle.manufacturer = property_lookup(
            &props,
            &[
                "Manufacturer_Name",
                "Manufacturer Name",
                "Manufacturer",
                "MF",
                "Mfr",
            ],
        );
    }
    if bundle.description.is_empty() {
        bundle.description = property_lookup(&props, &["Description", "Desc", "ki_description"]);
    }
    if bundle.datasheet_url.is_empty() {
        let ds = property_lookup(&props, &["Datasheet", "DatasheetURL", "Datasheet URL"]);
        if ds.to_lowercase().starts_with("http://") || ds.to_lowercase().starts_with("https://") {
            bundle.datasheet_url = ds;
        }
    }
    Ok(())
}

fn wrap_symbol_block(block: &str) -> String {
    format!(
        "(kicad_symbol_lib\n\t(version 20251024)\n\t(generator \"tecnokey\")\n\t(generator_version \"1.0\")\n\t{block}\n)\n"
    )
}

fn run_with_timeout(
    mut command: Command,
    timeout: Duration,
) -> std::result::Result<std::process::Output, String> {
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().map_err(|e| e.to_string()),
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("tiempo de espera agotado".to_string());
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn convert_legacy_library(lib_bytes: &[u8], filename: &str) -> Result<String> {
    let kicad_cli = which::which_in_path("kicad-cli").ok_or_else(|| {
        KiparThubError::validation(
            "El archivo es una biblioteca legada (.lib) y no se encontró kicad-cli para convertirla \
             a .kicad_sym. Exporta el componente en formato KiCad 6+ (.kicad_sym).",
        )
    })?;
    let tmp = tempfile::tempdir()?;
    let base = Path::new(filename)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .unwrap_or("legacy.lib");
    let src = tmp.path().join(base);
    fs::write(&src, lib_bytes)?;
    let out = tmp.path().join("out.kicad_sym");
    let mut command = Command::new(kicad_cli);
    command
        .arg("sym")
        .arg("upgrade")
        .arg("-o")
        .arg(&out)
        .arg(&src);
    let output = run_with_timeout(command, Duration::from_secs(30)).map_err(|e| {
        KiparThubError::validation(format!(
            "No se pudo convertir la biblioteca legada con kicad-cli: {e}"
        ))
    })?;
    if !output.status.success() || !out.exists() {
        let detail = String::from_utf8_lossy(&output.stderr)
            .trim()
            .chars()
            .take(300)
            .collect::<String>();
        let detail = if detail.is_empty() {
            String::from_utf8_lossy(&output.stdout)
                .trim()
                .chars()
                .take(300)
                .collect::<String>()
        } else {
            detail
        };
        return Err(KiparThubError::validation(format!(
            "kicad-cli no pudo convertir la biblioteca legada .lib{}",
            if detail.is_empty() {
                ".".to_string()
            } else {
                format!(": {detail}")
            }
        )));
    }
    let text = fs::read_to_string(&out)?;
    validate_library_text(&text)?;
    Ok(text)
}

fn is_instruction_pdf(file_name: &str) -> bool {
    let lower = file_name.to_lowercase();
    lower.contains("how_to_use")
        || lower.contains("how to use")
        || lower.contains("readme")
        || lower.contains("instructions")
        || lower.contains("instrucciones")
}

fn license_note_from_contents(license_files: &BTreeMap<String, String>) -> (String, bool) {
    if license_files.is_empty() {
        return (String::new(), false);
    }
    let mut notes = Vec::new();
    let mut restricted = false;
    for (name, text) in license_files {
        let snippet: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let snippet: String = snippet.chars().take(500).collect();
        if snippet.is_empty() {
            notes.push(name.clone());
        } else {
            notes.push(format!("{name}: {snippet}"));
        }
        let lowered = text.to_lowercase();
        if RESTRICTIVE_LICENSE_PHRASES
            .iter()
            .any(|p| lowered.contains(p))
        {
            restricted = true;
        }
    }
    (notes.join("; "), restricted)
}

fn choose_model(
    models: &[(String, Vec<u8>)],
    warnings: &mut Vec<String>,
) -> (Option<Vec<u8>>, String) {
    let mut valid: Vec<(u8, String, Vec<u8>)> = Vec::new();
    for (filename, data) in models {
        let kind = model_kind(filename);
        let (ok, messages) = validate_model_bytes(data, filename);
        if !ok {
            for message in messages {
                warnings.push(format!("{filename}: {message}"));
            }
            continue;
        }
        valid.push((
            if kind == "step" { 0 } else { 1 },
            filename.clone(),
            data.clone(),
        ));
    }
    if valid.is_empty() {
        return (None, String::new());
    }
    valid.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    let (_, filename, data) = valid.remove(0);
    let base = Path::new(&filename)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&filename)
        .to_string();
    (Some(data), base)
}

/// Construye un AssetBundle desde un mapa nombre->contenido.
pub fn bundle_from_entries(
    entries: &BTreeMap<String, Vec<u8>>,
    source_label: &str,
) -> Result<AssetBundle> {
    let mut bundle = AssetBundle::default();
    if !source_label.is_empty() {
        bundle.source_files.push(source_label.to_string());
    }
    let mut symbol_candidates: Vec<(String, String)> = Vec::new();
    let mut footprint_candidates: Vec<(String, String)> = Vec::new();
    let mut legacy_candidates: Vec<(String, Vec<u8>)> = Vec::new();
    let mut model_candidates: Vec<(String, Vec<u8>)> = Vec::new();
    let mut pdf_candidates: Vec<(String, Vec<u8>)> = Vec::new();
    let mut license_files: BTreeMap<String, String> = BTreeMap::new();

    for (name, data) in entries {
        let lower = name.to_lowercase();
        let base = Path::new(name)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(name)
            .to_string();
        if lower.starts_with("__macosx/") || lower.contains("/._") || base.starts_with("._") {
            continue;
        }
        if lower.ends_with(".kicad_sym") {
            match String::from_utf8(data.clone()) {
                Ok(text) => {
                    let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_string();
                    match validate_library_text(&text) {
                        Ok(()) => symbol_candidates.push((name.clone(), text)),
                        Err(e) => bundle.warnings.push(format!("Ignorado {name}: {e}")),
                    }
                }
                Err(e) => bundle.warnings.push(format!("Ignorado {name}: {e}")),
            }
        } else if lower.ends_with(".kicad_mod") {
            match String::from_utf8(data.clone()) {
                Ok(text) => {
                    let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_string();
                    match validate_footprint_text(&text) {
                        Ok(()) => footprint_candidates.push((name.clone(), text)),
                        Err(e) => bundle.warnings.push(format!("Ignorado {name}: {e}")),
                    }
                }
                Err(e) => bundle.warnings.push(format!("Ignorado {name}: {e}")),
            }
        } else if lower.ends_with(".step") || lower.ends_with(".stp") || lower.ends_with(".wrl") {
            model_candidates.push((name.clone(), data.clone()));
        } else if lower.ends_with(".pdf") {
            if is_instruction_pdf(&base) {
                // Los ZIP de SamacSys incluyen How_To_Use_Models.pdf; no es un datasheet.
                bundle.warnings.push(format!(
                    "PDF de instrucciones omitido como datasheet: {name}"
                ));
                continue;
            }
            match validate_pdf_bytes(data) {
                Ok(()) => pdf_candidates.push((name.clone(), data.clone())),
                Err(error) => bundle
                    .warnings
                    .push(format!("PDF ignorado {name}: {error}")),
            }
        } else if lower.ends_with(".lib") {
            legacy_candidates.push((name.clone(), data.clone()));
        } else if lower.contains("license")
            || lower.contains("licencia")
            || lower.ends_with("copying")
        {
            let text = String::from_utf8_lossy(data);
            let truncated: String = text.chars().take(4096).collect();
            license_files.insert(base, truncated);
        }
    }

    if let Some((chosen_name, chosen_text)) = symbol_candidates.first() {
        let blocks = extract_symbol_blocks(chosen_text)?;
        if blocks.len() > 1 {
            bundle.warnings.push(format!(
                "La biblioteca {} contiene {} símbolos; se importa el primero.",
                Path::new(chosen_name)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(chosen_name),
                blocks.len()
            ));
        }
        let (name, block) = extract_first_symbol(chosen_text)?;
        bundle.symbol_name = name;
        bundle.symbol_text = wrap_symbol_block(&block);
        apply_symbol_properties(&mut bundle, &block)?;
        bundle.source_files.push(chosen_name.clone());
    } else if let Some((legacy_name, legacy_data)) = legacy_candidates.first() {
        match convert_legacy_library(legacy_data, legacy_name) {
            Ok(converted) => {
                if let Ok((name, block)) = extract_first_symbol(&converted) {
                    bundle.symbol_name = name;
                    bundle.symbol_text = wrap_symbol_block(&block);
                    let _ = apply_symbol_properties(&mut bundle, &block);
                    bundle.source_files.push(legacy_name.clone());
                    bundle.warnings.push(format!(
                        "Biblioteca legada {} convertida a .kicad_sym mediante kicad-cli.",
                        Path::new(legacy_name)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(legacy_name)
                    ));
                }
            }
            Err(e) => bundle.warnings.push(e.to_string()),
        }
    }

    if let Some((chosen_name, chosen_text)) = footprint_candidates.first() {
        let (normalized, notices) =
            crate::legacy::normalize_legacy_footprint(chosen_text, chosen_name);
        bundle.footprint_text = normalized;
        bundle.footprint_name = footprint_name(&bundle.footprint_text)?;
        bundle.warnings.extend(notices);
        bundle.source_files.push(chosen_name.clone());
    }

    let (model_bytes, model_filename) = choose_model(&model_candidates, &mut bundle.warnings);
    bundle.model_bytes = model_bytes;
    bundle.model_filename = model_filename.clone();
    if bundle.model_bytes.is_some() {
        bundle.source_files.push(model_filename);
    }

    if !pdf_candidates.is_empty() {
        let mut chosen: &(String, Vec<u8>) = &pdf_candidates[0];
        if !bundle.mpn.is_empty() {
            let key: String = bundle
                .mpn
                .to_lowercase()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect();
            if !key.is_empty() {
                for candidate in &pdf_candidates {
                    let name = &candidate.0;
                    let base = Path::new(name)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or(name)
                        .to_lowercase();
                    let normalized: String =
                        base.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
                    if normalized.contains(&key) {
                        chosen = candidate;
                        break;
                    }
                }
            }
        }
        bundle.datasheet_bytes = Some(chosen.1.clone());
        bundle.datasheet_filename = Path::new(&chosen.0)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&chosen.0)
            .to_string();
        bundle.source_files.push(chosen.0.clone());
    }

    if bundle.mpn.is_empty() && !source_label.is_empty() {
        if let Some(stem) = Path::new(source_label).file_stem().and_then(|s| s.to_str()) {
            if stem.to_uppercase().starts_with("LIB_") && stem.len() > 4 {
                bundle.mpn = stem[4..].to_string();
            }
        }
    }
    if bundle.mpn.is_empty() && !bundle.footprint_name.is_empty() {
        bundle.mpn = bundle.footprint_name.clone();
    }
    if bundle.mpn.is_empty() && !bundle.symbol_name.is_empty() {
        bundle.mpn = bundle.symbol_name.clone();
    }

    let (license_note, restricted) = license_note_from_contents(&license_files);
    bundle.license_note = license_note;
    bundle.license_restricted = restricted;
    bundle.license_files = license_files.keys().cloned().collect();
    if restricted {
        bundle.warnings.push(
            "El archivo incluye una licencia con restricciones; revisa la licencia antes de importar."
                .to_string(),
        );
    }
    Ok(bundle)
}

type ZipEntries = (BTreeMap<String, Vec<u8>>, Vec<String>);

fn read_zip_entries(path: &Path, limits: &ArchiveLimits) -> Result<ZipEntries> {
    let file = File::open(path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| KiparThubError::validation(format!("El archivo ZIP está dañado: {e}")))?;
    if archive.len() > limits.max_entries {
        return Err(KiparThubError::validation(
            "El ZIP contiene demasiadas entradas.",
        ));
    }
    let mut entries = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut total_declared: u64 = 0;
    let mut total_actual: u64 = 0;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| KiparThubError::validation(format!("El archivo ZIP está dañado: {e}")))?;
        let raw_name = entry
            .name()
            .map_err(|e| {
                KiparThubError::validation(format!(
                    "El nombre de una entrada ZIP no es válido: {e}"
                ))
            })?
            .replace('\\', "/");
        if entry.is_dir() || raw_name.ends_with('/') {
            continue;
        }
        if let Some(mode) = entry.unix_mode() {
            if mode & 0o170000 == 0o120000 {
                warnings.push(format!(
                    "Entrada ZIP (enlace simbólico) ignorada: {raw_name}"
                ));
                continue;
            }
        }
        let absolute = raw_name.starts_with('/')
            || raw_name.chars().nth(1) == Some(':')
            || raw_name.split('/').any(|part| part == "..")
            || raw_name.split('\\').any(|part| part == "..");
        if absolute || entry.enclosed_name().is_none() {
            warnings.push(format!("Entrada ZIP sospechosa ignorada: {raw_name}"));
            continue;
        }
        let declared = entry.size();
        let compressed = entry.compressed_size();
        if declared > limits.max_entry_size {
            warnings.push(format!("Entrada ZIP demasiado grande ignorada: {raw_name}"));
            continue;
        }
        if compressed > 0
            && declared > 1024 * 1024
            && declared / compressed > limits.max_compression_ratio
        {
            warnings.push(format!(
                "Entrada ZIP sospechosa (posible zip bomb) ignorada: {raw_name}"
            ));
            continue;
        }
        total_declared = total_declared.saturating_add(declared);
        if total_declared > limits.max_total_size {
            return Err(KiparThubError::validation(
                "El ZIP supera el tamaño máximo permitido.",
            ));
        }
        let lower = raw_name.to_lowercase();
        if lower.starts_with("__macosx/") || lower.contains("/._") {
            continue;
        }
        let mut data = Vec::new();
        let mut limited = (&mut entry).take(limits.max_entry_size.saturating_add(1));
        limited
            .read_to_end(&mut data)
            .map_err(|e| KiparThubError::validation(format!("El archivo ZIP está dañado: {e}")))?;
        if data.len() as u64 > limits.max_entry_size {
            warnings.push(format!("Entrada ZIP demasiado grande ignorada: {raw_name}"));
            continue;
        }
        total_actual = total_actual.saturating_add(data.len() as u64);
        if total_actual > limits.max_total_size {
            return Err(KiparThubError::validation(
                "El ZIP supera el tamaño máximo permitido.",
            ));
        }
        entries.insert(raw_name, data);
    }
    Ok((entries, warnings))
}

/// Lee un ZIP de CSE/SamacSys o una selección de archivos KiCad sueltos.
pub fn read_import_paths(paths: &[PathBuf], limits: &ArchiveLimits) -> Result<AssetBundle> {
    if paths.is_empty() {
        return Err(KiparThubError::validation(
            "No se seleccionó ningún archivo para importar.",
        ));
    }
    let mut all_entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut source_label = String::new();
    let zip_count = paths
        .iter()
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("zip"))
                .unwrap_or(false)
        })
        .count();
    if zip_count > 0 && paths.len() > 1 {
        return Err(KiparThubError::validation(
            "Selecciona un solo ZIP o varios archivos sueltos, no ambos.",
        ));
    }
    for path in paths {
        if !path.exists() {
            return Err(KiparThubError::validation(format!(
                "No existe el archivo: {}",
                path.display()
            )));
        }
        if path.is_dir() {
            // Soporte para bibliotecas .pretty u otras carpetas de recursos KiCad.
            source_label = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("carpeta")
                .to_string();
            let mut files = Vec::new();
            collect_directory_files(path, path, 0, limits, &mut files)?;
            files.sort();
            let mut total: u64 = 0;
            for file in files {
                let metadata = fs::metadata(&file)?;
                if metadata.len() > limits.max_entry_size {
                    warnings.push(format!(
                        "Archivo demasiado grande ignorado: {}",
                        file.display()
                    ));
                    continue;
                }
                total = total.saturating_add(metadata.len());
                if total > limits.max_total_size {
                    return Err(KiparThubError::validation(
                        "La selección de archivos supera el tamaño máximo permitido.",
                    ));
                }
                let relative = file
                    .strip_prefix(path)
                    .unwrap_or(&file)
                    .to_string_lossy()
                    .replace('\\', "/");
                all_entries.insert(relative, fs::read(&file)?);
            }
            continue;
        }
        if !path.is_file() {
            return Err(KiparThubError::validation(format!(
                "La ruta no es un archivo ni una carpeta: {}",
                path.display()
            )));
        }
        let suffix = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        if suffix == "zip" {
            source_label = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            let (entries, zip_warnings) = read_zip_entries(path, limits)?;
            all_entries.extend(entries);
            warnings.extend(zip_warnings);
        } else {
            source_label = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            let metadata = fs::metadata(path)?;
            if metadata.len() > limits.max_entry_size {
                return Err(KiparThubError::validation(format!(
                    "El archivo {} es demasiado grande.",
                    path.file_name().and_then(|n| n.to_str()).unwrap_or("")
                )));
            }
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            if matches!(
                suffix.as_str(),
                "step"
                    | "stp"
                    | "wrl"
                    | "pdf"
                    | "kicad_sym"
                    | "kicad_mod"
                    | "lib"
                    | "dcm"
                    | "txt"
                    | "md"
                    | "json"
            ) {
                all_entries.insert(name, fs::read(path)?);
            } else {
                warnings.push(format!(
                    "Archivo ignorado por extensión no compatible: {name}"
                ));
            }
        }
    }
    let mut bundle = bundle_from_entries(&all_entries, &source_label)?;
    bundle.warnings = [warnings, bundle.warnings].concat();
    if !(bundle.has_symbol()
        || bundle.has_footprint()
        || bundle.has_3d_model()
        || bundle.has_datasheet())
    {
        let details = if bundle.warnings.is_empty() {
            "no se encontraron archivos KiCad compatibles".to_string()
        } else {
            bundle.warnings.join("; ")
        };
        return Err(KiparThubError::validation(format!(
            "No se pudo extraer ningún recurso del archivo: {details}"
        )));
    }
    Ok(bundle)
}

fn collect_directory_files(
    root: &Path,
    directory: &Path,
    depth: usize,
    limits: &ArchiveLimits,
    out: &mut Vec<PathBuf>,
) -> Result<()> {
    if depth > 8 {
        return Err(KiparThubError::validation(
            "La carpeta contiene demasiados niveles de subdirectorios.",
        ));
    }
    let mut entries: Vec<_> = fs::read_dir(directory)?
        .flatten()
        .map(|e| e.path())
        .collect();
    entries.sort();
    for entry in entries {
        let metadata = fs::symlink_metadata(&entry)?;
        if metadata.file_type().is_symlink() {
            continue;
        }
        if metadata.is_dir() {
            collect_directory_files(root, &entry, depth + 1, limits, out)?;
        } else if metadata.is_file() {
            if out.len() >= limits.max_entries {
                return Err(KiparThubError::validation(
                    "La carpeta contiene demasiados archivos.",
                ));
            }
            let suffix = entry
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            if matches!(
                suffix.as_str(),
                "kicad_sym"
                    | "kicad_mod"
                    | "step"
                    | "stp"
                    | "wrl"
                    | "pdf"
                    | "lib"
                    | "dcm"
                    | "txt"
                    | "md"
                    | "json"
            ) {
                out.push(entry);
            } else {
                let _ = root;
            }
        }
    }
    Ok(())
}

pub fn read_import_source(path: &Path) -> Result<AssetBundle> {
    read_import_paths(&[path.to_path_buf()], &ArchiveLimits::default())
}

pub fn enforce_license(bundle: &AssetBundle, allow_restricted_license: bool) -> Result<()> {
    if bundle.license_restricted && !allow_restricted_license {
        return Err(KiparThubError::License(
            "La licencia incluida en el paquete parece restrictiva. \
             Revisa los términos y vuelve a intentarlo con confirmación explícita."
                .to_string(),
        ));
    }
    Ok(())
}

// Ayuda a localizar kicad-cli sin añadir otra dependencia externa.
mod which {
    use std::env;
    use std::path::PathBuf;

    pub fn which_in_path(name: &str) -> Option<PathBuf> {
        let path_var = env::var_os("PATH")?;
        for dir in env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
            #[cfg(windows)]
            {
                let exe = dir.join(format!("{name}.exe"));
                if exe.is_file() {
                    return Some(exe);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const SYMBOL: &str = "(kicad_symbol_lib\n\t(version 20251024)\n\t(symbol \"DEMO\"\n\t\t(property \"Reference\" \"U\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n\t\t(property \"Value\" \"DEMO\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n\t\t(property \"Manufacturer_Part_Number\" \"DEMO-1\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n\t\t(property \"Manufacturer_Name\" \"Demo Corp\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n\t)\n)\n";
    const FOOTPRINT: &str = "(footprint \"ORIGINAL\"\n\t(pad \"1\" smd rect (at 0 0) (size 1 1))\n\t(pad \"2\" smd rect (at 2 0) (size 1 1))\n)\n";
    const STEP: &str = "ISO-10303-21;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nCARTESIAN_POINT('',(0.0,0.0,0.0));\nCARTESIAN_POINT('',(5.0,3.0,1.0));\nEND-ISO-10303-21;\n";
    const PDF: &[u8] = b"%PDF-1.4\n00000000000000000000000000000000000000000000000000000000000000000000000000000000\n%%EOF\n";

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let mut writer = zip::ZipWriter::new(File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in entries {
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn extracts_classifies_and_prefers_step_over_wrl() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("LIB_DEMO-1.zip");
        write_zip(
            &zip_path,
            &[
                ("LIB_DEMO-1/KiCad/demo.kicad_sym", SYMBOL.as_bytes()),
                ("LIB_DEMO-1/KiCad/demo.kicad_mod", FOOTPRINT.as_bytes()),
                ("LIB_DEMO-1/3D/demo.wrl", b"#VRML V2.0 utf8\n"),
                ("LIB_DEMO-1/3D/demo.step", STEP.as_bytes()),
                ("LIB_DEMO-1/Datasheet/demo.pdf", PDF),
                ("LIB_DEMO-1/LICENSE.txt", b"MIT license"),
            ],
        );
        let bundle = read_import_paths(&[zip_path], &ArchiveLimits::default()).unwrap();
        assert!(bundle.has_symbol());
        assert!(bundle.has_footprint());
        assert!(bundle.has_3d_model());
        assert!(bundle.has_datasheet());
        assert_eq!(bundle.model_filename, "demo.step");
        assert_eq!(bundle.mpn, "DEMO-1");
        assert_eq!(bundle.manufacturer, "Demo Corp");
        assert_eq!(bundle.symbol_name, "DEMO");
        assert_eq!(bundle.footprint_name, "ORIGINAL");
        assert!(!bundle.license_restricted);
    }

    #[test]
    fn rejects_path_traversal_and_absolute_entries() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("evil.zip");
        write_zip(
            &zip_path,
            &[
                ("../evil.kicad_sym", SYMBOL.as_bytes()),
                ("/abs/evil.kicad_mod", FOOTPRINT.as_bytes()),
                ("ok/demo.step", STEP.as_bytes()),
            ],
        );
        let bundle = read_import_paths(&[zip_path], &ArchiveLimits::default()).unwrap();
        assert!(bundle.has_3d_model());
        assert!(!bundle.has_symbol());
        assert!(!bundle.has_footprint());
        assert!(bundle.warnings.iter().any(|w| w.contains("sospechosa")));
        assert!(!dir.path().join("../evil.kicad_sym").exists());
        assert!(!dir.path().join("evil.kicad_sym").exists());
    }

    #[test]
    fn rejects_excessive_sizes_and_compression_ratio() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("big.zip");
        write_zip(
            &zip_path,
            &[
                ("big/zeros.kicad_sym", &vec![b'A'; 2 * 1024 * 1024]),
                ("ok/demo.step", STEP.as_bytes()),
            ],
        );
        let limits = ArchiveLimits {
            max_compression_ratio: 10,
            ..Default::default()
        };
        let bundle = read_import_paths(std::slice::from_ref(&zip_path), &limits).unwrap();
        assert!(!bundle.has_symbol());
        assert!(bundle.warnings.iter().any(|w| w.contains("zip bomb")));

        let tiny = ArchiveLimits {
            max_entry_size: 10,
            ..Default::default()
        };
        let err = read_import_paths(&[zip_path], &tiny).unwrap_err();
        assert!(matches!(err, KiparThubError::Validation(_)));
    }

    #[test]
    fn restrictive_license_requires_explicit_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("restricted.zip");
        write_zip(
            &zip_path,
            &[
                ("demo.kicad_sym", SYMBOL.as_bytes()),
                ("LICENSE.txt", b"For evaluation only, non-commercial use"),
            ],
        );
        let bundle = read_import_paths(&[zip_path], &ArchiveLimits::default()).unwrap();
        assert!(bundle.license_restricted);
        assert!(matches!(
            enforce_license(&bundle, false),
            Err(KiparThubError::License(_))
        ));
        assert!(enforce_license(&bundle, true).is_ok());
    }

    #[test]
    fn imports_pretty_directory_and_loose_files() {
        let dir = tempfile::tempdir().unwrap();
        let pretty = dir.path().join("TecnoKey.pretty");
        fs::create_dir_all(&pretty).unwrap();
        fs::write(pretty.join("DEMO-1.kicad_mod"), FOOTPRINT).unwrap();
        let symbol_file = dir.path().join("DEMO-1.kicad_sym");
        fs::write(&symbol_file, SYMBOL).unwrap();
        let bundle = read_import_paths(&[pretty, symbol_file], &ArchiveLimits::default()).unwrap();
        assert!(bundle.has_footprint());
        assert!(bundle.has_symbol());
        assert_eq!(bundle.footprint_name, "ORIGINAL");
        assert_eq!(bundle.symbol_name, "DEMO");
    }

    #[test]
    fn accepts_legacy_module_footprint_and_skips_instruction_pdf() {
        let legacy_fp = "(module \"SOT-23\" (layer F.Cu)\n  (pad 1 smd rect (at 0 0) (size 1 1))\n  (model 2N7002P.stp (at (xyz 0 0 0)) (scale (xyz 1 1 1)) (rotate (xyz 0 0 0)))\n)\n";
        let symbol = "(kicad_symbol_lib (version 20211014)\n  (symbol \"2N7002P\"\n    (property \"Reference\" \"Q\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n    (property \"Value\" \"2N7002P\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n    (property \"Datasheet\" \"https://example.test/2N7002P.pdf\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n    (property \"Manufacturer_Name\" \"Nexperia\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n    (property \"Manufacturer_Part_Number\" \"2N7002P\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n  )\n)\n";
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("LIB_2N7002P.zip");
        write_zip(
            &zip_path,
            &[
                ("2N7002P/KiCad/2N7002P.kicad_sym", symbol.as_bytes()),
                ("2N7002P/KiCad/SOT-23.kicad_mod", legacy_fp.as_bytes()),
                ("2N7002P/3D/2N7002P.stp", STEP.as_bytes()),
                ("2N7002P/How_To_Use_Models.pdf", PDF),
            ],
        );
        let bundle = read_import_paths(&[zip_path], &ArchiveLimits::default()).unwrap();
        assert!(bundle.has_symbol());
        assert!(bundle.has_footprint());
        assert!(bundle.has_3d_model());
        assert!(bundle.datasheet_bytes.is_none());
        assert_eq!(bundle.datasheet_url, "https://example.test/2N7002P.pdf");
        assert_eq!(bundle.model_filename, "2N7002P.stp");
        assert!(bundle.warnings.iter().any(|w| w.contains("instrucciones")));
    }

    #[test]
    fn malformed_zip_returns_spanish_validation_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.zip");
        fs::write(&path, b"not a zip").unwrap();
        let err = read_import_paths(&[path], &ArchiveLimits::default()).unwrap_err();
        assert!(err.to_string().contains("ZIP está dañado"));
    }
}
