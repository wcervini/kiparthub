use std::env;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use kiparthub_kicad::footprint_lib::validate_footprint_text;
use kiparthub_kicad::sexpr::{read_token, root_head, root_open_index, skip_ws};

use crate::archive::AssetBundle;

fn find_in_path(name: &str) -> Option<std::path::PathBuf> {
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

fn upgrade_with_kicad_cli(text: &str, filename: &str) -> Option<String> {
    let cli = find_in_path("kicad-cli")?;
    let tmp = tempfile::tempdir().ok()?;
    let input_dir = tmp.path().join("in");
    // kicad-cli exige que el directorio de salida no exista todavía.
    let output_dir = tmp.path().join("out");
    fs::create_dir_all(&input_dir).ok()?;
    let base = Path::new(filename)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .unwrap_or("footprint.kicad_mod");
    let base = if base.to_lowercase().ends_with(".kicad_mod") {
        base.to_string()
    } else {
        format!("{base}.kicad_mod")
    };
    fs::write(input_dir.join(&base), text).ok()?;
    let mut command = Command::new(cli);
    command
        .arg("fp")
        .arg("upgrade")
        .arg("-o")
        .arg(&output_dir)
        .arg(&input_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait().ok()? {
            Some(status) => {
                if !status.success() {
                    return None;
                }
                break;
            }
            None => {
                if started.elapsed() > Duration::from_secs(30) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
    let out_path = output_dir.join(&base);
    let converted = fs::read_to_string(out_path).ok()?;
    if validate_footprint_text(&converted).is_ok() {
        Some(converted)
    } else {
        None
    }
}

/// Convierte la cabecera legacy de KiCad 5 `(module ...)` a `(footprint ...)`
/// sin tocar el resto del texto. KiCad 6+ acepta esta estructura antigua; si
/// `kicad-cli` está disponible se usa `kicad-cli fp upgrade` para modernizarla.
fn rewrite_module_header(text: &str) -> Option<String> {
    let open = root_open_index(text).ok()?;
    let (head, start, end, _) = read_token(text, skip_ws(text, open + 1)).ok()?;
    if head != "module" {
        return Some(text.to_string());
    }
    let mut output = String::with_capacity(text.len());
    output.push_str(&text[..start]);
    output.push_str("footprint");
    output.push_str(&text[end..]);
    if validate_footprint_text(&output).is_ok() {
        Some(output)
    } else {
        None
    }
}

/// Normaliza una huella KiCad 5 a un formato legible por KiCad actual.
/// Devuelve el texto resultante y mensajes informativos para el informe.
pub fn normalize_legacy_footprint(text: &str, filename: &str) -> (String, Vec<String>) {
    let is_legacy = root_head(text)
        .map(|head| head == "module")
        .unwrap_or(false);
    if !is_legacy {
        return (text.to_string(), Vec::new());
    }
    let mut notices = Vec::new();
    if let Some(converted) = upgrade_with_kicad_cli(text, filename) {
        notices.push(
            "Huella KiCad 5 convertida automáticamente al formato actual con kicad-cli."
                .to_string(),
        );
        return (converted, notices);
    }
    if let Some(converted) = rewrite_module_header(text) {
        notices.push(
            "Huella KiCad 5 convertida automáticamente (cabecera footprint; kicad-cli no disponible \
             o falló). Compatible con KiCad 6+; revisa la huella en KiCad."
                .to_string(),
        );
        return (converted, notices);
    }
    notices.push(
        "No se pudo convertir automáticamente la huella KiCad 5; se conservó el texto original."
            .to_string(),
    );
    (text.to_string(), notices)
}

/// Aplica la conversión a una huella dentro de un AssetBundle antes de importar.
pub fn convert_bundle_footprint(bundle: &mut AssetBundle) {
    if bundle.footprint_text.is_empty() {
        return;
    }
    let filename = if bundle.footprint_name.is_empty() {
        "footprint.kicad_mod".to_string()
    } else {
        format!("{}.kicad_mod", bundle.footprint_name)
    };
    let (converted, notices) = normalize_legacy_footprint(&bundle.footprint_text, &filename);
    if converted != bundle.footprint_text {
        bundle.footprint_text = converted;
    }
    bundle.warnings.extend(notices);
}

#[cfg(test)]
mod tests {
    use super::*;
    use kiparthub_kicad::footprint_lib::footprint_name;

    #[test]
    fn converts_legacy_module_header_or_upgrades_with_kicad_cli() {
        let legacy = "(module \"SOT-23\" (layer F.Cu)\n  (pad 1 smd rect (at 0 0) (size 1 1))\n)\n";
        let (converted, notices) = normalize_legacy_footprint(legacy, "SOT-23.kicad_mod");
        validate_footprint_text(&converted).unwrap();
        assert_eq!(root_head(&converted).unwrap(), "footprint");
        assert_eq!(footprint_name(&converted).unwrap(), "SOT-23");
        assert!(!notices.is_empty());
        assert!(converted.contains("(pad"));
        assert!(converted.contains("smd"));
        assert!(converted.contains("rect"));

        let modern = "(footprint \"X\" (layer F.Cu)\n  (pad 1 smd rect (at 0 0) (size 1 1))\n)\n";
        let (same, notices) = normalize_legacy_footprint(modern, "X.kicad_mod");
        assert_eq!(same, modern);
        assert!(notices.is_empty());
    }
}
