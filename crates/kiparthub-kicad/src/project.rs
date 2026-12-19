use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use kiparthub_core::{KiparThubError, Result};
use serde::{Deserialize, Serialize};

pub const SYMBOL_LIB_REL: &str = "libraries/symbols/KiparThub.kicad_sym";
pub const FOOTPRINT_LIB_REL: &str = "libraries/footprints/KiparThub.pretty";
pub const MODELS_DIR_REL: &str = "libraries/3dmodels";
pub const MANIFEST_REL: &str = ".kiparthub/manifest.json";
pub const SYM_TABLE: &str = "sym-lib-table";
pub const FP_TABLE: &str = "fp-lib-table";
pub const LEGACY_SYMBOL_LIB_REL: &str = "libraries/symbols/TecnoKey.kicad_sym";
pub const LEGACY_FOOTPRINT_LIB_REL: &str = "libraries/footprints/TecnoKey.pretty";
pub const LEGACY_MANIFEST_REL: &str = ".tecnokey/manifest.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProjectInfo {
    pub path: String,
    pub name: String,
    pub kicad_pro: String,
    pub kicad_sch: Vec<String>,
    pub kicad_pcb: Vec<String>,
    pub has_sym_table: bool,
    pub has_fp_table: bool,
    pub has_agents_md: bool,
    pub has_manifest: bool,
    pub symbol_library_exists: bool,
    pub footprint_library_exists: bool,
    pub models_dir_exists: bool,
    pub datasheets_dir_exists: bool,
    pub kicad_cli_installed: bool,
    pub kicad_installed: bool,
    pub kicad_cli_path: String,
    pub kicad_path: String,
    pub is_kicad_project: bool,
}

pub fn detect_project_dir(explicit: Option<&Path>, board_path: Option<&Path>) -> Result<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(path) = explicit {
        candidates.push(path.to_path_buf());
    }
    if let Some(board) = board_path {
        if board.file_name().is_some() {
            if board.extension().is_some() {
                if let Some(parent) = board.parent() {
                    candidates.push(parent.to_path_buf());
                }
            } else {
                candidates.push(board.to_path_buf());
            }
        }
    }
    for candidate in candidates {
        let mut candidate = candidate;
        if candidate.is_file() {
            if let Some(parent) = candidate.parent() {
                candidate = parent.to_path_buf();
            }
        }
        if candidate.is_dir() {
            let mut current = candidate.clone();
            for _ in 0..3 {
                if has_kicad_pro(&current) {
                    return fs::canonicalize(&current).or(Ok(current));
                }
                if let Some(parent) = current.parent() {
                    if parent == current {
                        break;
                    }
                    current = parent.to_path_buf();
                } else {
                    break;
                }
            }
            return fs::canonicalize(&candidate).or(Ok(candidate));
        }
    }
    Err(KiparThubError::project(
        "No se pudo detectar el proyecto activo. Abre un proyecto KiCad o elige su carpeta.",
    ))
}

fn has_kicad_pro(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|e| {
        e.path()
            .extension()
            .and_then(|x| x.to_str())
            .map(|x| x.eq_ignore_ascii_case("kicad_pro"))
            .unwrap_or(false)
    })
}

fn files_with_extension(dir: &Path, ext: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|x| x.to_str())
                .map(|x| x.eq_ignore_ascii_case(ext))
                .unwrap_or(false)
        {
            out.push(
                path.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string(),
            );
        }
    }
    out.sort();
    out
}

fn find_in_path(name: &str) -> Option<PathBuf> {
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

/// Detecta kicad-cli y el ejecutable de KiCad sin exigirlos.
pub fn kicad_tools() -> (Option<PathBuf>, Option<PathBuf>) {
    let cli = find_in_path("kicad-cli");
    let kicad = find_in_path("kicad")
        .or_else(|| find_in_path("kicad10"))
        .or_else(|| find_in_path("kicad9"));
    (cli, kicad)
}

pub fn project_info(project_path: &Path) -> Result<ProjectInfo> {
    let root = resolve_project_root(project_path)?;
    let pro_files = files_with_extension(&root, "kicad_pro");
    let kicad_pro = pro_files.first().cloned().unwrap_or_default();
    let name = if !kicad_pro.is_empty() {
        Path::new(&kicad_pro)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string()
    } else {
        root.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("proyecto")
            .to_string()
    };
    let (cli, kicad) = kicad_tools();
    Ok(ProjectInfo {
        path: root.to_string_lossy().to_string(),
        name,
        kicad_pro: kicad_pro.clone(),
        kicad_sch: files_with_extension(&root, "kicad_sch"),
        kicad_pcb: files_with_extension(&root, "kicad_pcb"),
        has_sym_table: root.join(SYM_TABLE).is_file(),
        has_fp_table: root.join(FP_TABLE).is_file(),
        has_agents_md: root.join("AGENTS.md").is_file(),
        has_manifest: root.join(MANIFEST_REL).is_file() || root.join(LEGACY_MANIFEST_REL).is_file(),
        symbol_library_exists: root.join(SYMBOL_LIB_REL).is_file()
            || root.join(LEGACY_SYMBOL_LIB_REL).is_file(),
        footprint_library_exists: root.join(FOOTPRINT_LIB_REL).is_dir()
            || root.join(LEGACY_FOOTPRINT_LIB_REL).is_dir(),
        models_dir_exists: root.join(MODELS_DIR_REL).is_dir(),
        datasheets_dir_exists: root.join("datasheets").is_dir(),
        kicad_cli_installed: cli.is_some(),
        kicad_installed: kicad.is_some(),
        kicad_cli_path: cli
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
        kicad_path: kicad
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
        is_kicad_project: !kicad_pro.is_empty(),
    })
}

/// Resuelve la carpeta del proyecto a partir de `.kicad_pro`, carpeta o ruta.
pub fn resolve_project_root(project_path: &Path) -> Result<PathBuf> {
    if !project_path.exists() {
        return Err(KiparThubError::project(format!(
            "El proyecto no existe: {}",
            project_path.display()
        )));
    }
    let mut root = project_path.to_path_buf();
    if root.is_file() {
        if root
            .extension()
            .and_then(|x| x.to_str())
            .map(|x| x.eq_ignore_ascii_case("kicad_pro"))
            .unwrap_or(false)
        {
            root = root
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| root.clone());
        } else {
            return Err(KiparThubError::project(format!(
                "La ruta del proyecto debe ser una carpeta o un archivo .kicad_pro: {}",
                project_path.display()
            )));
        }
    }
    if !root.is_dir() {
        return Err(KiparThubError::project(format!(
            "La ruta del proyecto no es una carpeta: {}",
            root.display()
        )));
    }
    fs::canonicalize(&root).or(Ok(root))
}
