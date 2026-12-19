use kiparthub_core::{KiparThubError, Result};

use crate::sexpr::{
    check_balanced, child_blocks, find_matching_paren, parse_sexpr_value, quote_sexpr, root_head,
    root_open_index, SExpr,
};

pub const LIBRARY_NICKNAME: &str = "kiparthub";
pub const SYMBOL_URI: &str = "${KIPRJMOD}/libraries/symbols/KiparThub.kicad_sym";
pub const FOOTPRINT_URI: &str = "${KIPRJMOD}/libraries/footprints/KiparThub.pretty";
pub const LEGACY_LIBRARY_NICKNAME: &str = "tecnokey";
pub const LEGACY_SYMBOL_URI: &str = "${KIPRJMOD}/libraries/symbols/TecnoKey.kicad_sym";
pub const LEGACY_FOOTPRINT_URI: &str = "${KIPRJMOD}/libraries/footprints/TecnoKey.pretty";
pub const SYMBOL_DESCR: &str = "Biblioteca de símbolos gestionada por KiparThub";
pub const FOOTPRINT_DESCR: &str = "Biblioteca de huellas gestionada por KiparThub";

pub fn default_table(kind: &str) -> String {
    format!("({kind}\n\t(version 7)\n)\n")
}

pub fn validate_table_text(text: &str, kind: &str) -> Result<()> {
    check_balanced(text)
        .map_err(|e| KiparThubError::project(format!("La tabla {kind} está corrupta: {e}")))?;
    let head = root_head(text)?;
    if head != kind {
        return Err(KiparThubError::project(format!(
            "El archivo no es una tabla {kind} válida (cabecera encontrada: {head})."
        )));
    }
    Ok(())
}

fn lib_entry_line(name: &str, uri: &str, descr: &str, indent: &str) -> String {
    format!(
        "{indent}(lib (name {}) (type \"KiCad\") (uri {}) (options \"\") (descr {}))",
        quote_sexpr(name),
        quote_sexpr(uri),
        quote_sexpr(descr)
    )
}

fn block_lib_name(raw: &str) -> String {
    let Ok(tree) = parse_sexpr_value(raw) else {
        return String::new();
    };
    for child in tree.iter().skip(1) {
        if let Some(list) = child.as_list() {
            if list.first().and_then(SExpr::as_atom) == Some("name") {
                if let Some(value) = list.get(1).and_then(SExpr::as_atom) {
                    return value.to_string();
                }
            }
        }
    }
    String::new()
}

/// Añade o actualiza una entrada sin tocar las demás.
pub fn update_lib_table(
    text: Option<&str>,
    kind: &str,
    nickname: &str,
    uri: &str,
    descr: &str,
) -> Result<String> {
    if !matches!(kind, "sym_lib_table" | "fp_lib_table") {
        return Err(KiparThubError::validation(
            "kind debe ser sym_lib_table o fp_lib_table",
        ));
    }
    let base = match text {
        Some(t) if !t.trim().is_empty() => t.to_string(),
        _ => default_table(kind),
    };
    validate_table_text(&base, kind)?;
    let nl = if base.contains("\r\n") { "\r\n" } else { "\n" };
    let open_index = root_open_index(&base)?;
    let close = find_matching_paren(&base, open_index)?;
    for block in child_blocks(&base, open_index)? {
        if block.head != "lib" {
            continue;
        }
        if block_lib_name(block.raw(&base)) == nickname {
            let line_start = base[..block.start].rfind('\n').map(|p| p + 1).unwrap_or(0);
            let mut prefix = base[line_start..block.start].to_string();
            if !prefix.trim().is_empty() {
                prefix = "\t".to_string();
            }
            if prefix.is_empty() {
                prefix = "\t".to_string();
            }
            let replacement = lib_entry_line(nickname, uri, descr, &prefix);
            let mut output = String::with_capacity(base.len() + replacement.len());
            output.push_str(&base[..line_start]);
            output.push_str(&replacement);
            output.push_str(&base[block.end..]);
            return Ok(output);
        }
    }
    let entry = lib_entry_line(nickname, uri, descr, "\t");
    let insertion = if close > 0 && base.as_bytes()[close - 1] != b'\n' {
        format!("{nl}{entry}{nl}")
    } else {
        format!("{entry}{nl}")
    };
    let mut output = String::with_capacity(base.len() + insertion.len());
    output.push_str(&base[..close]);
    output.push_str(&insertion);
    output.push_str(&base[close..]);
    Ok(output)
}

pub fn update_symbol_table(text: Option<&str>) -> Result<String> {
    update_lib_table(
        text,
        "sym_lib_table",
        LIBRARY_NICKNAME,
        SYMBOL_URI,
        SYMBOL_DESCR,
    )
}

pub fn update_footprint_table(text: Option<&str>) -> Result<String> {
    update_lib_table(
        text,
        "fp_lib_table",
        LIBRARY_NICKNAME,
        FOOTPRINT_URI,
        FOOTPRINT_DESCR,
    )
}
