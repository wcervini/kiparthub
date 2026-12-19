use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use kiparthub_core::{KiparThubError, Result};
use serde::{Deserialize, Serialize};

use crate::sexpr::{
    check_balanced, child_blocks, find_matching_paren, parse_sexpr_value, quote_sexpr, read_token,
    root_head, root_open_index, skip_ws, SExpr,
};

pub const KICAD_SYMBOL_LIB_VERSION: &str = "20251024";

pub fn new_empty_library() -> String {
    format!(
        "(kicad_symbol_lib\n\t(version {KICAD_SYMBOL_LIB_VERSION})\n\t(generator \"tecnokey\")\n\t(generator_version \"1.0\")\n)\n"
    )
}

pub fn validate_library_text(text: &str) -> Result<()> {
    check_balanced(text)?;
    let head = root_head(text)?;
    if head != "kicad_symbol_lib" {
        return Err(KiparThubError::validation(format!(
            "El archivo de símbolos no es una biblioteca kicad_symbol_lib (cabecera: {head})."
        )));
    }
    Ok(())
}

pub fn extract_symbol_blocks(text: &str) -> Result<Vec<(String, String)>> {
    let open_index = root_open_index(text)?;
    let mut result = Vec::new();
    for block in child_blocks(text, open_index)? {
        if block.head == "symbol" && !block.name.is_empty() {
            result.push((block.name.clone(), block.raw(text).to_string()));
        }
    }
    Ok(result)
}

pub fn symbol_names(text: &str) -> Result<Vec<String>> {
    Ok(extract_symbol_blocks(text)?
        .into_iter()
        .map(|(name, _)| name)
        .collect())
}

pub fn extract_first_symbol(source_text: &str) -> Result<(String, String)> {
    validate_library_text(source_text)?;
    let blocks = extract_symbol_blocks(source_text)?;
    blocks.into_iter().next().ok_or_else(|| {
        KiparThubError::validation("La biblioteca importada no contiene ningún símbolo.")
    })
}

pub fn symbol_name_from_block(block_text: &str) -> Result<String> {
    let open_index = root_open_index(block_text)?;
    let (_, _, _, pos) = read_token(block_text, open_index + 1)?;
    let (value, _, _, _) = read_token(block_text, skip_ws(block_text, pos))?;
    Ok(value)
}

fn replace_symbol_name_token(block_text: &str, old_name: &str, new_name: &str) -> Result<String> {
    let open_index = root_open_index(block_text)?;
    let close = find_matching_paren(block_text, open_index)?;
    let (_, _, _, pos) = read_token(block_text, open_index + 1)?;
    let (_, start, end, _) = read_token(block_text, skip_ws(block_text, pos))?;
    let mut edits: Vec<(usize, usize, String)> = vec![(start, end, quote_sexpr(new_name))];

    let mut index = open_index + 1;
    while index < close {
        index = skip_ws(block_text, index);
        if index >= close {
            break;
        }
        if block_text.as_bytes()[index] != b'(' {
            let (_, _, _, next) = read_token(block_text, index)?;
            index = next;
            continue;
        }
        let child_end = find_matching_paren(block_text, index)? + 1;
        if let Ok((head, _, _, nxt)) = read_token(block_text, skip_ws(block_text, index + 1)) {
            if head == "symbol" {
                if let Ok((value, s, e, _)) = read_token(block_text, skip_ws(block_text, nxt)) {
                    if !old_name.is_empty() && value.starts_with(&format!("{old_name}_")) {
                        let suffix = &value[old_name.len()..];
                        edits.push((s, e, quote_sexpr(&format!("{new_name}{suffix}"))));
                    }
                }
            }
        }
        index = child_end;
    }
    edits.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut output = block_text.to_string();
    for (s, e, replacement) in edits {
        output.replace_range(s..e, &replacement);
    }
    Ok(output)
}

pub fn rename_symbol(block_text: &str, new_name: &str) -> Result<(String, String)> {
    let old_name = symbol_name_from_block(block_text)?;
    if old_name.is_empty() {
        return Err(KiparThubError::validation("El símbolo no tiene nombre."));
    }
    if old_name == new_name {
        return Ok((block_text.to_string(), old_name));
    }
    Ok((
        replace_symbol_name_token(block_text, &old_name, new_name)?,
        old_name,
    ))
}

pub fn symbol_properties(block_text: &str) -> Result<BTreeMap<String, String>> {
    let open_index = root_open_index(block_text)?;
    let mut props = BTreeMap::new();
    for block in child_blocks(block_text, open_index)? {
        if block.head != "property" {
            continue;
        }
        let tokens = parse_sexpr_value(block.raw(block_text))?;
        if tokens.len() >= 3 {
            if let (Some(name), Some(value)) = (tokens[1].as_atom(), tokens[2].as_atom()) {
                props.insert(name.to_string(), value.to_string());
            }
        }
    }
    Ok(props)
}

/// Devuelve los números de pin declarados en un símbolo KiCad.
pub fn symbol_pin_numbers(block_text: &str) -> Result<Vec<String>> {
    let open_index = root_open_index(block_text)?;
    let mut pins = Vec::new();
    fn walk(text: &str, open: usize, pins: &mut Vec<String>) -> Result<()> {
        for block in child_blocks(text, open)? {
            if block.head == "pin" {
                // (pin power_in line (at ...) (length ...) (name ...) (number "1" ...))
                for sub in child_blocks(text, block.start)? {
                    if sub.head == "number" {
                        let tokens = parse_sexpr_value(sub.raw(text))?;
                        if let Some(value) = tokens.get(1).and_then(SExpr::as_atom) {
                            if !pins.contains(&value.to_string()) {
                                pins.push(value.to_string());
                            }
                        }
                    }
                }
            } else if matches!(block.head.as_str(), "symbol" | "unit") {
                // Recorrer subunidades del símbolo.
                walk(text, block.start, pins)?;
            }
        }
        Ok(())
    }
    walk(block_text, open_index, &mut pins)?;
    Ok(pins)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SymbolPin {
    pub number: String,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub angle: f64,
    pub length: f64,
}

/// Extrae la geometría básica de los pines declarados en el símbolo para la
/// vista previa (sin inventar pines ni conexiones).
pub fn symbol_pin_details(block_text: &str) -> Result<Vec<SymbolPin>> {
    let open_index = root_open_index(block_text)?;
    let mut pins = Vec::new();
    fn walk(text: &str, open: usize, pins: &mut Vec<SymbolPin>) -> Result<()> {
        for block in child_blocks(text, open)? {
            if block.head == "pin" {
                let tokens = parse_sexpr_value(block.raw(text))?;
                if let SExpr::List(items) = SExpr::List(tokens.clone()) {
                    let mut pin = SymbolPin {
                        length: 2.54,
                        ..Default::default()
                    };
                    for item in &items {
                        let Some(list) = item.as_list() else {
                            continue;
                        };
                        let head = list.first().and_then(SExpr::as_atom);
                        let num = |i: usize| list.get(i).and_then(SExpr::as_atom);
                        match head {
                            Some("at") => {
                                pin.x = num(1).and_then(|s| s.parse().ok()).unwrap_or(0.0);
                                pin.y = num(2).and_then(|s| s.parse().ok()).unwrap_or(0.0);
                                pin.angle = num(3).and_then(|s| s.parse().ok()).unwrap_or(0.0);
                            }
                            Some("length") => {
                                pin.length = num(1).and_then(|s| s.parse().ok()).unwrap_or(2.54);
                            }
                            Some("name") => {
                                pin.name = num(1).unwrap_or("").to_string();
                            }
                            Some("number") => {
                                pin.number = num(1).unwrap_or("").to_string();
                            }
                            _ => {}
                        }
                    }
                    if !pin.number.is_empty() || !pin.name.is_empty() {
                        pins.push(pin);
                    }
                }
            } else if matches!(block.head.as_str(), "symbol" | "unit") {
                walk(text, block.start, pins)?;
            }
        }
        Ok(())
    }
    walk(block_text, open_index, &mut pins)?;
    Ok(pins)
}

fn property_block(name: &str, value: &str, hidden: bool, indent: &str) -> String {
    let hide_line = if hidden {
        format!("{indent}\t(hide yes)\n")
    } else {
        String::new()
    };
    format!(
        "{indent}(property {} {}\n{indent}\t(at 0 0 0)\n{indent}\t(show_name no)\n{indent}\t(do_not_autoplace no)\n{hide_line}{indent}\t(effects\n{indent}\t\t(font\n{indent}\t\t\t(size 1.27 1.27)\n{indent}\t\t)\n{indent}\t)\n{indent})",
        quote_sexpr(name),
        quote_sexpr(value)
    )
}

/// Actualiza o añade propiedades de nivel superior del símbolo preservando el resto.
pub fn set_symbol_properties(
    block_text: &str,
    updates: &BTreeMap<String, String>,
) -> Result<String> {
    let open_index = root_open_index(block_text)?;
    let close = find_matching_paren(block_text, open_index)?;

    let mut existing: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut index = open_index + 1;
    while index < close {
        index = skip_ws(block_text, index);
        if index >= close {
            break;
        }
        if block_text.as_bytes()[index] != b'(' {
            let (_, _, _, next) = read_token(block_text, index)?;
            index = next;
            continue;
        }
        let end = find_matching_paren(block_text, index)? + 1;
        if let Ok((head, _, _, nxt)) = read_token(block_text, skip_ws(block_text, index + 1)) {
            if head == "property" {
                if let Ok((name, _, _, nxt2)) = read_token(block_text, skip_ws(block_text, nxt)) {
                    if let Ok((_, vs, ve, _)) = read_token(block_text, skip_ws(block_text, nxt2)) {
                        existing.insert(name, (vs, ve));
                    }
                }
            }
        }
        index = end;
    }

    let mut pending: BTreeMap<String, String> = updates.clone();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for (name, (vs, ve)) in &existing {
        if let Some(value) = pending.remove(name) {
            edits.push((*vs, *ve, quote_sexpr(&value)));
        }
    }
    edits.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut output = block_text.to_string();
    for (s, e, replacement) in edits {
        output.replace_range(s..e, &replacement);
    }
    if pending.is_empty() {
        return Ok(output);
    }

    let open_index = root_open_index(&output)?;
    let close = find_matching_paren(&output, open_index)?;
    let mut last_end: Option<usize> = None;
    let mut indent = "\t\t".to_string();
    let mut index = open_index + 1;
    while index < close {
        index = skip_ws(&output, index);
        if index >= close {
            break;
        }
        if output.as_bytes()[index] != b'(' {
            let (_, _, _, next) = read_token(&output, index)?;
            index = next;
            continue;
        }
        let end = find_matching_paren(&output, index)? + 1;
        if let Ok((head, _, _, _)) = read_token(&output, skip_ws(&output, index + 1)) {
            if head == "property" {
                last_end = Some(end);
                let line_start = output[..index].rfind('\n').map(|p| p + 1).unwrap_or(0);
                let candidate = &output[line_start..index];
                if candidate.trim().is_empty() {
                    indent = candidate.to_string();
                }
            }
        }
        index = end;
    }
    let insert_at = if let Some(end) = last_end {
        end
    } else {
        let (_, _, _, pos) = read_token(&output, open_index + 1)?;
        let (_, _, name_end, _) = read_token(&output, skip_ws(&output, pos))?;
        name_end
    };
    let mut chunks = String::new();
    for (name, value) in pending {
        chunks.push('\n');
        chunks.push_str(&property_block(&name, &value, true, &indent));
    }
    output.insert_str(insert_at, &chunks);
    Ok(output)
}

fn indent_block(block_text: &str, prefix: &str) -> String {
    let stripped = block_text.trim_matches('\n');
    let lines: Vec<&str> = stripped.lines().collect();
    let common = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    lines
        .iter()
        .map(|line| {
            format!(
                "{prefix}{}",
                if line.len() >= common {
                    &line[common..]
                } else {
                    line.trim_start()
                }
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Añade un símbolo o reemplaza otro con el mismo nombre.
pub fn upsert_symbol(text: &str, block_text: &str, name: &str) -> Result<String> {
    let base = if text.trim().is_empty() {
        new_empty_library()
    } else {
        text.to_string()
    };
    validate_library_text(&base)?;
    let open_index = root_open_index(&base)?;
    let close = find_matching_paren(&base, open_index)?;
    let pretty = indent_block(block_text, "\t");
    for block in child_blocks(&base, open_index)? {
        if block.head == "symbol" && block.name == name {
            let mut out = String::with_capacity(base.len() + pretty.len());
            out.push_str(&base[..block.start]);
            out.push_str(&pretty);
            out.push_str(&base[block.end..]);
            return Ok(out);
        }
    }
    let mut out = String::with_capacity(base.len() + pretty.len() + 4);
    out.push_str(&base[..close]);
    out.push('\n');
    out.push_str(&pretty);
    out.push('\n');
    out.push_str(&base[close..]);
    Ok(out)
}

pub fn remove_symbol(text: &str, name: &str) -> Result<(String, bool)> {
    if text.trim().is_empty() {
        return Ok((text.to_string(), false));
    }
    validate_library_text(text)?;
    let open_index = root_open_index(text)?;
    for block in child_blocks(text, open_index)? {
        if block.head == "symbol" && block.name == name {
            let mut start = block.start;
            while start > 0 && matches!(text.as_bytes()[start - 1], b'\t' | b' ') {
                start -= 1;
            }
            if start > 0 && text.as_bytes()[start - 1] == b'\n' {
                start -= 1;
            }
            return Ok((format!("{}{}", &text[..start], &text[block.end..]), true));
        }
    }
    Ok((text.to_string(), false))
}

pub fn load_library_file(path: &Path) -> Result<String> {
    if !path.exists() {
        return Ok(new_empty_library());
    }
    let text = fs::read_to_string(path).map_err(|e| {
        KiparThubError::validation(format!("No se pudo leer {}: {e}", path.display()))
    })?;
    validate_library_text(&text)?;
    Ok(text)
}

pub fn write_library_file(path: &Path, text: &str) -> Result<()> {
    validate_library_text(text)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp_path = std::path::PathBuf::from(tmp);
    let content = if text.ends_with('\n') {
        text.to_string()
    } else {
        format!("{text}\n")
    };
    fs::write(&tmp_path, content)?;
    fs::rename(tmp_path, path)?;
    Ok(())
}

pub fn sanitize_symbol_name(value: &str) -> String {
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
    let truncated: String = cleaned.chars().take(120).collect();
    if truncated.is_empty() {
        "Componente".to_string()
    } else {
        truncated
    }
}
