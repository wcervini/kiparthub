use std::f64::consts::PI;

use kiparthub_core::{KiparThubError, Result};

use crate::sexpr::{
    check_balanced, child_blocks, find_matching_paren, parse_sexpr_value, quote_sexpr, read_token,
    root_open_index, skip_ws, SExpr,
};

#[derive(Debug, Clone, PartialEq)]
pub struct ModelRef {
    pub path: String,
    pub offset: (f64, f64, f64),
    pub scale: (f64, f64, f64),
    pub rotate: (f64, f64, f64),
    pub block_start: usize,
    pub block_end: usize,
    pub path_start: usize,
    pub path_end: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PadInfo {
    pub number: String,
    pub kind: String,
    pub shape: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub angle: f64,
}

impl PadInfo {
    /// Aproximación conservadora con la rotación del pad.
    pub fn bounds(&self) -> (f64, f64, f64, f64) {
        let theta = self.angle.to_radians();
        let (c, s) = (theta.cos().abs(), theta.sin().abs());
        let half_w = (self.width * c + self.height * s) / 2.0;
        let half_h = (self.width * s + self.height * c) / 2.0;
        (
            self.x - half_w,
            self.y - half_h,
            self.x + half_w,
            self.y + half_h,
        )
    }
}

pub fn validate_footprint_text(text: &str) -> Result<()> {
    check_balanced(text)?;
    let open_index = root_open_index(text)?;
    let (head, _, _, _) = read_token(text, skip_ws(text, open_index + 1))?;
    // KiCad 5 y algunos paquetes SamacSys usan la cabecera legacy `module`.
    if head != "footprint" && head != "module" {
        return Err(KiparThubError::validation(format!(
            "El archivo no es una huella KiCad (cabecera: {head}; se esperaba footprint o module)."
        )));
    }
    Ok(())
}

pub fn footprint_name(text: &str) -> Result<String> {
    validate_footprint_text(text)?;
    let open_index = root_open_index(text)?;
    let (_, _, _, pos) = read_token(text, open_index + 1)?;
    let (name, _, _, _) = read_token(text, skip_ws(text, pos))?;
    Ok(name)
}

pub fn rename_footprint(text: &str, new_name: &str) -> Result<String> {
    validate_footprint_text(text)?;
    let open_index = root_open_index(text)?;
    let (_, _, _, pos) = read_token(text, open_index + 1)?;
    let (_, start, end, _) = read_token(text, skip_ws(text, pos))?;
    let mut output = String::with_capacity(text.len() + new_name.len());
    output.push_str(&text[..start]);
    output.push_str(&quote_sexpr(new_name));
    output.push_str(&text[end..]);
    Ok(output)
}

pub fn sanitize_footprint_name(value: &str) -> String {
    let cleaned: String = value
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
    let cleaned = cleaned.trim_matches(|c| c == '.' || c == '_');
    let truncated: String = cleaned.chars().take(100).collect();
    if truncated.is_empty() {
        "Huella".to_string()
    } else {
        truncated
    }
}

fn xyz_value(node: Option<&SExpr>) -> (f64, f64, f64) {
    let Some(items) = node.and_then(SExpr::as_list) else {
        return (0.0, 0.0, 0.0);
    };
    if items.len() < 4 {
        return (0.0, 0.0, 0.0);
    }
    let parse = |i: usize| items[i].as_atom().and_then(|s| s.parse::<f64>().ok());
    match (parse(1), parse(2), parse(3)) {
        (Some(x), Some(y), Some(z)) => (x, y, z),
        _ => (0.0, 0.0, 0.0),
    }
}

fn find_child<'a>(items: &'a [SExpr], head: &str) -> Option<&'a [SExpr]> {
    items.iter().find_map(|item| {
        let list = item.as_list()?;
        if list.first().and_then(SExpr::as_atom) == Some(head) {
            Some(list)
        } else {
            None
        }
    })
}

pub fn get_pads(text: &str) -> Result<Vec<PadInfo>> {
    validate_footprint_text(text)?;
    let open_index = root_open_index(text)?;
    let mut pads = Vec::new();
    for block in child_blocks(text, open_index)? {
        if block.head != "pad" {
            continue;
        }
        let Ok(tree) = parse_sexpr_value(block.raw(text)) else {
            continue;
        };
        if tree.len() < 4 {
            continue;
        }
        let number = tree[1].as_atom().unwrap_or("").to_string();
        let kind = tree[2].as_atom().unwrap_or("").to_string();
        let shape = tree[3].as_atom().unwrap_or("").to_string();
        let Some(at) = find_child(&tree, "at") else {
            continue;
        };
        let Some(size) = find_child(&tree, "size") else {
            continue;
        };
        if at.len() < 3 || size.len() < 3 {
            continue;
        }
        let parse = |node: &SExpr| node.as_atom().and_then(|s| s.parse::<f64>().ok());
        let (Some(x), Some(y), Some(width), Some(height)) = (
            parse(&at[1]),
            parse(&at[2]),
            parse(&size[1]),
            parse(&size[2]),
        ) else {
            continue;
        };
        let angle = at.get(3).and_then(parse).unwrap_or(0.0);
        pads.push(PadInfo {
            number,
            kind,
            shape,
            x,
            y,
            width,
            height,
            angle,
        });
    }
    Ok(pads)
}

pub fn pad_bounds(pads: &[PadInfo]) -> Option<(f64, f64, f64, f64)> {
    let mut iter = pads.iter().map(PadInfo::bounds);
    let first = iter.next()?;
    let mut min_x = first.0;
    let mut min_y = first.1;
    let mut max_x = first.2;
    let mut max_y = first.3;
    for (x0, y0, x1, y1) in iter {
        min_x = min_x.min(x0);
        min_y = min_y.min(y0);
        max_x = max_x.max(x1);
        max_y = max_y.max(y1);
    }
    Some((min_x, min_y, max_x, max_y))
}

pub fn get_models(text: &str) -> Result<Vec<ModelRef>> {
    validate_footprint_text(text)?;
    let open_index = root_open_index(text)?;
    let mut models = Vec::new();
    for block in child_blocks(text, open_index)? {
        if block.head != "model" {
            continue;
        }
        let (_, _, _, pos) = read_token(text, block.start + 1)?;
        let (path, path_start, path_end, _) = read_token(text, skip_ws(text, pos))?;
        let tree = parse_sexpr_value(block.raw(text)).unwrap_or_default();
        let mut offset = (0.0, 0.0, 0.0);
        let mut scale = (1.0, 1.0, 1.0);
        let mut rotate = (0.0, 0.0, 0.0);
        for child in &tree {
            let Some(list) = child.as_list() else {
                continue;
            };
            let head = list.first().and_then(SExpr::as_atom);
            match head {
                // `at` es la forma legacy usada por KiCad 5 / SamacSys en `(model ...)`.
                Some("offset") | Some("at") => offset = xyz_value(list.get(1)),
                Some("scale") => scale = xyz_value(list.get(1)),
                Some("rotate") => rotate = xyz_value(list.get(1)),
                _ => {}
            }
        }
        models.push(ModelRef {
            path,
            offset,
            scale,
            rotate,
            block_start: block.start,
            block_end: block.end,
            path_start,
            path_end,
        });
    }
    Ok(models)
}

/// Asocia el modelo al footprint preservando transformaciones existentes.
pub fn set_footprint_model(text: &str, model_path: &str) -> Result<String> {
    validate_footprint_text(text)?;
    let models = get_models(text)?;
    if let Some(model) = models.first() {
        let mut updated = String::with_capacity(text.len() + model_path.len());
        updated.push_str(&text[..model.path_start]);
        updated.push_str(&quote_sexpr(model_path));
        updated.push_str(&text[model.path_end..]);
        let extra = get_models(&updated)?;
        for other in extra.iter().skip(1).rev() {
            let mut start = other.block_start;
            while start > 0 && matches!(updated.as_bytes()[start - 1], b'\t' | b' ') {
                start -= 1;
            }
            if start > 0 && updated.as_bytes()[start - 1] == b'\n' {
                start -= 1;
            }
            updated.replace_range(start..other.block_end, "");
        }
        return Ok(updated);
    }
    let open_index = root_open_index(text)?;
    let close = find_matching_paren(text, open_index)?;
    let model_block = format!(
        "\n\t(model {}\n\t\t(offset\n\t\t\t(xyz 0 0 0)\n\t\t)\n\t\t(scale\n\t\t\t(xyz 1 1 1)\n\t\t)\n\t\t(rotate\n\t\t\t(xyz 0 0 0)\n\t\t)\n\t)",
        quote_sexpr(model_path)
    );
    let mut output = String::with_capacity(text.len() + model_block.len());
    output.push_str(&text[..close]);
    output.push_str(&model_block);
    output.push_str(&text[close..]);
    Ok(output)
}

pub fn footprint_pad_numbers(text: &str) -> Result<Vec<String>> {
    let mut numbers = Vec::new();
    for pad in get_pads(text)? {
        if !pad.number.is_empty() && !numbers.contains(&pad.number) {
            numbers.push(pad.number);
        }
    }
    Ok(numbers)
}

// Evita warnings por constantes importadas en builds sin tests.
#[allow(dead_code)]
fn _unused_math(_: f64) -> f64 {
    PI
}
