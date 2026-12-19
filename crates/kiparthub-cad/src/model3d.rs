use std::fs;
use std::path::Path;

use kiparthub_core::Result;
use kiparthub_kicad::footprint_lib::{get_models, get_pads, pad_bounds};
use regex::Regex;

pub fn model_kind(filename: &str) -> &'static str {
    let lower = filename.to_lowercase();
    if lower.ends_with(".step") || lower.ends_with(".stp") {
        "step"
    } else if lower.ends_with(".wrl") {
        "wrl"
    } else {
        ""
    }
}

/// Valida que el contenido sea STEP o VRML reconocible.
pub fn validate_model_bytes(data: &[u8], filename: &str) -> (bool, Vec<String>) {
    let mut messages = Vec::new();
    let kind = model_kind(filename);
    if data.is_empty() {
        return (
            false,
            vec!["El archivo del modelo 3D está vacío.".to_string()],
        );
    }
    let text = String::from_utf8_lossy(data);
    match kind {
        "step" => {
            let head_end = text.len().min(4096);
            if !text[..head_end].contains("ISO-10303-21") {
                return (
                    false,
                    vec!["El archivo STEP no contiene la cabecera ISO-10303-21.".to_string()],
                );
            }
            let tail_start = text.len().saturating_sub(8192);
            if !text[tail_start..].contains("END-ISO-10303-21") {
                return (
                    false,
                    vec!["El archivo STEP no contiene el cierre END-ISO-10303-21.".to_string()],
                );
            }
            let schema_end = text.len().min(8192);
            if !text[..schema_end].contains("FILE_SCHEMA") {
                messages.push(
                    "Aviso: el STEP no declara FILE_SCHEMA; se importará igualmente.".to_string(),
                );
            }
            (true, messages)
        }
        "wrl" => {
            let head_end = text.len().min(4096);
            if !text[..head_end].contains("#VRML") {
                return (
                    false,
                    vec!["El archivo VRML no contiene la cabecera #VRML.".to_string()],
                );
            }
            (true, messages)
        }
        _ => {
            let ext = Path::new(filename)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| format!(".{e}"))
                .unwrap_or_else(|| "(sin extensión)".to_string());
            (
                false,
                vec![format!("Extensión de modelo 3D no admitida: {ext}.")],
            )
        }
    }
}

/// Estimación heurística de dimensiones STEP a partir de CARTESIAN_POINT.
/// No sustituye una inspección CAD.
pub fn step_bounds_mm(data: &[u8]) -> Option<(f64, f64, f64)> {
    let text = String::from_utf8_lossy(data);
    let pattern = Regex::new(
        r"CARTESIAN_POINT\s*\(\s*'[^']*'\s*,\s*\(\s*([-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)\s*,\s*([-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)\s*,\s*([-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)\s*\)\s*\)",
    )
    .ok()?;
    let mut points = Vec::new();
    for captures in pattern.captures_iter(&text) {
        let parse = |i: usize| captures.get(i).and_then(|m| m.as_str().parse::<f64>().ok());
        if let (Some(x), Some(y), Some(z)) = (parse(1), parse(2), parse(3)) {
            points.push((x, y, z));
        }
    }
    if points.is_empty() {
        return None;
    }
    let mut xs: Vec<f64> = points.iter().map(|p| p.0).collect();
    let mut ys: Vec<f64> = points.iter().map(|p| p.1).collect();
    let mut zs: Vec<f64> = points.iter().map(|p| p.2).collect();
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    ys.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    zs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let factor = if text.contains("SI_UNIT(.MILLI.,.METRE.)") {
        1.0
    } else if text.contains("SI_UNIT($,.METRE.)") {
        1000.0
    } else {
        1.0
    };
    Some((
        (xs[xs.len() - 1] - xs[0]) * factor,
        (ys[ys.len() - 1] - ys[0]) * factor,
        (zs[zs.len() - 1] - zs[0]) * factor,
    ))
}

/// Comprueba ruta, escala, orientación y posición respecto a los pads.
/// Devuelve mensajes legibles con "OK"/"AVISO"; nunca falla por avisos geométricos.
pub fn validate_model_against_footprint(
    footprint_text: &str,
    model_file: Option<&Path>,
    model_data: Option<&[u8]>,
) -> Vec<String> {
    let mut checks = Vec::new();
    let models = match get_models(footprint_text) {
        Ok(m) => m,
        Err(e) => return vec![format!("AVISO: no se pudo analizar la huella: {e}")],
    };
    let pads = get_pads(footprint_text).unwrap_or_default();
    if models.is_empty() {
        checks.push("AVISO: la huella no tiene ningún modelo 3D asociado.".to_string());
        return checks;
    }
    if pads.is_empty() {
        checks.push("AVISO: la huella no contiene pads para comparar el modelo.".to_string());
    }
    let bounds = pad_bounds(&pads);
    let owned_data: Option<Vec<u8>> = model_file.and_then(|p| fs::read(p).ok());
    let data = model_data.or(owned_data.as_deref());

    for model in &models {
        if model.path.contains("${KIPRJMOD}") {
            checks.push("OK: el modelo usa una ruta relativa con ${KIPRJMOD}.".to_string());
        } else {
            checks.push(format!(
                "AVISO: la ruta del modelo no es relativa al proyecto: {}",
                model.path
            ));
        }
        let scale = [model.scale.0, model.scale.1, model.scale.2];
        let rotate = [model.rotate.0, model.rotate.1, model.rotate.2];
        if scale.iter().all(|s| (s - 1.0).abs() <= 1e-6) {
            checks.push("OK: escala del modelo 1:1.".to_string());
        } else {
            checks.push(format!(
                "AVISO: escala del modelo distinta de 1: ({}, {}, {}).",
                num(scale[0]),
                num(scale[1]),
                num(scale[2])
            ));
        }
        if rotate
            .iter()
            .all(|r| (r / 90.0 - (r / 90.0).round()).abs() <= 1e-6)
        {
            checks.push(format!(
                "OK: orientación del modelo en múltiplos de 90° ({}, {}, {}).",
                num(rotate[0]),
                num(rotate[1]),
                num(rotate[2])
            ));
        } else {
            checks.push(format!(
                "AVISO: orientación del modelo no es múltiplo de 90°: ({}, {}, {}). Verificar en el visor 3D.",
                num(rotate[0]), num(rotate[1]), num(rotate[2])
            ));
        }
        if let Some((min_x, min_y, max_x, max_y)) = bounds {
            let width = max_x - min_x;
            let height = max_y - min_y;
            let margin = (0.5 * width.max(height)).max(5.0);
            let (ox, oy, oz) = model.offset;
            if ox >= min_x - margin
                && ox <= max_x + margin
                && oy >= min_y - margin
                && oy <= max_y + margin
            {
                checks.push(format!(
                    "OK: desplazamiento del modelo ({}, {}, {}) mm compatible con los pads.",
                    num(ox),
                    num(oy),
                    num(oz)
                ));
            } else {
                checks.push(format!(
                    "AVISO: el desplazamiento del modelo ({}, {}, {}) mm está alejado de los pads ({}..{}, {}..{}) mm.",
                    num(ox), num(oy), num(oz), num(min_x), num(max_x), num(min_y), num(max_y)
                ));
            }
            if !(-1e-6..=10.0f64.max(0.5 * width.max(height))).contains(&oz) {
                checks.push(format!(
                    "AVISO: altura (offset Z) del modelo inusual: {} mm; comprobar orientación.",
                    num(oz)
                ));
            }
            if let Some(bytes) = data {
                if model_kind(&model.path) == "step" {
                    if let Some((dx, dy, dz)) = step_bounds_mm(bytes) {
                        let dims_txt = format!("{dx:.2} x {dy:.2} x {dz:.2} mm");
                        let pad_max = width.max(height).max(0.1);
                        let model_max = dx.max(dy).max(dz);
                        if model_max > pad_max * 10.0 || model_max < pad_max * 0.05 {
                            checks.push(format!(
                                "AVISO: dimensiones STEP aproximadas ({dims_txt}) muy distintas a los pads ({width:.2} x {height:.2} mm)."
                            ));
                        } else {
                            checks.push(format!(
                                "OK: dimensiones STEP aproximadas ({dims_txt}) coherentes con los pads ({width:.2} x {height:.2} mm)."
                            ));
                        }
                    }
                }
            }
        }
    }
    checks
}

fn num(value: f64) -> String {
    if (value - value.round()).abs() < 1e-9 {
        format!("{}", value.round() as i64)
    } else {
        format!("{value}")
    }
}

pub fn model_filename_for(part_key: &str, extension: &str) -> String {
    let safe: String = part_key
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '+') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = safe.trim_matches(|c| c == '.' || c == '_');
    let safe = if safe.is_empty() { "modelo" } else { safe };
    let ext = extension.to_lowercase();
    let ext = if ext.starts_with('.') {
        ext
    } else {
        format!(".{ext}")
    };
    format!("{safe}{ext}")
}

pub fn validate_step_or_wrl_bytes(data: &[u8], filename: &str) -> Result<bool> {
    let (ok, _messages) = validate_model_bytes(data, filename);
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_step_and_wrl_headers() {
        let step = b"ISO-10303-21;\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN'));\nCARTESIAN_POINT('',(0.0,0.0,0.0));\nCARTESIAN_POINT('',(10.0,5.0,2.0));\nEND-ISO-10303-21;\n";
        let (ok, _) = validate_model_bytes(step, "part.step");
        assert!(ok);
        let dims = step_bounds_mm(step).unwrap();
        assert!((dims.0 - 10.0).abs() < 1e-9);
        assert!((dims.1 - 5.0).abs() < 1e-9);
        assert!((dims.2 - 2.0).abs() < 1e-9);
        let (ok_wrl, _) = validate_model_bytes(b"#VRML V2.0 utf8\n", "part.wrl");
        assert!(ok_wrl);
        let (ok_bad, _) = validate_model_bytes(b"garbage", "part.step");
        assert!(!ok_bad);
    }

    #[test]
    fn reports_warnings_without_failing() {
        let fp = "(footprint \"X\"\n\t(pad \"1\" smd rect (at 0 0) (size 1 1))\n\t(model \"${KIPRJMOD}/libraries/3dmodels/X.step\"\n\t\t(offset (xyz 0 0 0))\n\t\t(scale (xyz 2 2 2))\n\t\t(rotate (xyz 45 0 0))\n\t)\n)";
        let checks = validate_model_against_footprint(fp, None, None);
        assert!(checks
            .iter()
            .any(|c| c.starts_with("OK: el modelo usa una ruta relativa")));
        assert!(checks
            .iter()
            .any(|c| c.contains("escala del modelo distinta")));
        assert!(checks.iter().any(|c| c.contains("no es múltiplo de 90")));
    }
}
