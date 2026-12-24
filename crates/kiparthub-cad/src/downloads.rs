use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use kiparthub_core::{KiparThubError, Result};
use kiparthub_kicad::project::resolve_project_root;
use serde::{Deserialize, Serialize};

/// Prepara un directorio seguro para guardar los ZIP CSE dentro del proyecto.
pub fn project_cse_download_dir(project_path: &Path) -> Result<PathBuf> {
    let root = resolve_project_root(project_path)?;
    let mut directory = root;
    for segment in [".kiparthub", "downloads", "cse"] {
        directory.push(segment);
        match fs::symlink_metadata(&directory) {
            Ok(metadata) if metadata.file_type().is_dir() => {}
            Ok(_) => {
                return Err(KiparThubError::validation(format!(
                    "La ruta de descargas del proyecto no es una carpeta segura: {}",
                    directory.display()
                )))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&directory)?;
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(directory)
}

/// Archivo ZIP detectado y estable en la carpeta de Descargas.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DownloadCandidate {
    pub path: String,
    pub file_name: String,
    pub size: u64,
    pub modified_epoch: u64,
    pub mpn_guess: String,
    pub compatible_zip: bool,
}

/// Vigilancia opcional de Descargas: requiere dos lecturas estables del mismo
/// tamaño y fecha de modificación antes de notificar. No importa nada por sí sola.
#[derive(Debug, Default)]
pub struct DownloadWatcher {
    pending: BTreeMap<String, (u64, u64)>,
    reported: BTreeSet<String>,
}

impl DownloadWatcher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn scan(&mut self, directory: &Path) -> Vec<DownloadCandidate> {
        let mut candidates = Vec::new();
        let Ok(entries) = fs::read_dir(directory) else {
            return candidates;
        };
        let mut current: BTreeMap<String, (u64, u64)> = BTreeMap::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if !path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("zip"))
                .unwrap_or(false)
            {
                continue;
            }
            let key = path.to_string_lossy().to_string();
            if self.reported.contains(&key) {
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let modified = metadata
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let signature = (metadata.len(), modified);
            current.insert(key.clone(), signature);
            let stable = self.pending.get(&key) == Some(&signature);
            if !stable {
                self.pending.insert(key, signature);
                continue;
            }
            let compatible = zip_looks_compatible(&path);
            if compatible {
                let file_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                let mpn_guess = guess_mpn_from_filename(&file_name);
                candidates.push(DownloadCandidate {
                    path: key.clone(),
                    file_name,
                    size: metadata.len(),
                    modified_epoch: modified,
                    mpn_guess,
                    compatible_zip: true,
                });
                self.reported.insert(key.clone());
            }
            self.pending.remove(&key);
        }
        // Conservar solo pendientes actuales para no crecer indefinidamente.
        self.pending.retain(|k, _| current.contains_key(k));
        candidates
    }

    pub fn reset_reported(&mut self) {
        self.reported.clear();
        self.pending.clear();
    }
}

pub fn guess_mpn_from_filename(file_name: &str) -> String {
    let stem = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if stem.to_uppercase().starts_with("LIB_") && stem.len() > 4 {
        stem[4..].to_string()
    } else {
        String::new()
    }
}

/// Comprueba ligeramente si el ZIP contiene extensiones CAD compatibles.
pub fn zip_looks_compatible(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return false;
    };
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        let Ok(name) = entry.name() else {
            continue;
        };
        let lower = name.to_lowercase();
        if lower.starts_with("__macosx/") || lower.contains("/._") {
            continue;
        }
        if lower.ends_with(".kicad_sym")
            || lower.ends_with(".kicad_mod")
            || lower.ends_with(".step")
            || lower.ends_with(".stp")
            || lower.ends_with(".wrl")
            || lower.ends_with(".pdf")
        {
            return true;
        }
    }
    false
}

/// Ayuda para probar la vigilancia sin depender del reloj del sistema.
pub fn snapshot_signature(path: &Path) -> Result<(u64, u64)> {
    let metadata = fs::metadata(path)?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok((metadata.len(), modified))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_minimal_zip(path: &Path) {
        let mut writer = zip::ZipWriter::new(File::create(path).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("demo.kicad_sym", options).unwrap();
        writer.write_all(b"x").unwrap();
        writer.finish().unwrap();
    }

    #[test]
    fn watcher_requires_two_stable_scans_and_ignores_non_compatible() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("LIB_NE555P.zip");
        write_minimal_zip(&zip);
        let txt = dir.path().join("notas.zip");
        let mut writer = zip::ZipWriter::new(File::create(&txt).unwrap());
        writer
            .start_file("readme.txt", zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"hola").unwrap();
        writer.finish().unwrap();

        let mut watcher = DownloadWatcher::new();
        let first = watcher.scan(dir.path());
        assert!(first.is_empty());
        let second = watcher.scan(dir.path());
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].mpn_guess, "NE555P");
        assert_eq!(second[0].file_name, "LIB_NE555P.zip");
        let third = watcher.scan(dir.path());
        assert!(
            third.is_empty(),
            "no debe notificar dos veces el mismo archivo"
        );
    }
}
