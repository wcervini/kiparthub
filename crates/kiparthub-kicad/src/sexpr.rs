use kiparthub_core::{KiparThubError, Result};

/// Bloque hijo directo de una S-expresión, con posiciones en bytes sobre el
/// texto original para poder editar sin reescribir el resto del archivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildBlock {
    pub start: usize,
    pub end: usize,
    pub head: String,
    pub name: String,
}

impl ChildBlock {
    pub fn raw<'a>(&self, text: &'a str) -> &'a str {
        &text[self.start..self.end]
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SExpr {
    Atom(String),
    List(Vec<SExpr>),
}

impl SExpr {
    pub fn as_atom(&self) -> Option<&str> {
        match self {
            Self::Atom(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[SExpr]> {
        match self {
            Self::List(items) => Some(items),
            _ => None,
        }
    }

    pub fn head(&self) -> Option<&str> {
        self.as_list()?.first()?.as_atom()
    }
}

fn is_space_byte(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

pub fn skip_ws(text: &str, mut index: usize) -> usize {
    let bytes = text.as_bytes();
    while index < bytes.len() && is_space_byte(bytes[index]) {
        index += 1;
    }
    index
}

/// Lee un token desde `index`.
/// Devuelve `(valor, inicio, fin, siguiente)`. Las cadenas entrecomilladas se
/// desescapan; inicio/fin abarcan el token completo en el texto original.
pub fn read_token(text: &str, index: usize) -> Result<(String, usize, usize, usize)> {
    let bytes = text.as_bytes();
    if index >= bytes.len() {
        return Err(KiparThubError::validation(
            "Fin de archivo inesperado al leer S-expresión.",
        ));
    }
    let start = index;
    let ch = bytes[index];
    if ch == b'"' {
        let mut i = index + 1;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                b'"' => {
                    let raw = &text[start + 1..i];
                    let mut out = String::with_capacity(raw.len());
                    let mut chars = raw.chars();
                    while let Some(c) = chars.next() {
                        if c == '\\' {
                            match chars.next() {
                                Some('n') => out.push('\n'),
                                Some('r') => out.push('\r'),
                                Some('t') => out.push('\t'),
                                Some('"') => out.push('"'),
                                Some('\\') => out.push('\\'),
                                Some(other) => out.push(other),
                                None => {
                                    return Err(KiparThubError::validation(
                                        "Cadena sin cerrar en S-expresión.",
                                    ))
                                }
                            }
                        } else {
                            out.push(c);
                        }
                    }
                    let end = i + 1;
                    return Ok((out, start, end, end));
                }
                _ => i += 1,
            }
        }
        return Err(KiparThubError::validation(
            "Cadena sin cerrar en S-expresión.",
        ));
    }
    if ch == b'(' || ch == b')' {
        let end = index + 1;
        return Ok((text[start..end].to_string(), start, end, end));
    }
    let mut i = index;
    while i < bytes.len() && !is_space_byte(bytes[i]) && bytes[i] != b'(' && bytes[i] != b')' {
        i += 1;
    }
    Ok((text[start..i].to_string(), start, i, i))
}

/// Devuelve el índice del paréntesis de cierre que casa con `open_index`.
pub fn find_matching_paren(text: &str, open_index: usize) -> Result<usize> {
    let bytes = text.as_bytes();
    if open_index >= bytes.len() || bytes[open_index] != b'(' {
        return Err(KiparThubError::validation(
            "Se esperaba '(' al analizar S-expresión.",
        ));
    }
    let mut depth: i32 = 0;
    let mut index = open_index;
    while index < bytes.len() {
        match bytes[index] {
            b'"' => {
                let (_, _, _, next) = read_token(text, index)?;
                index = next;
                continue;
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(index);
                }
            }
            _ => {}
        }
        index += 1;
    }
    Err(KiparThubError::validation(
        "S-expresión con paréntesis desbalanceados.",
    ))
}

pub fn root_open_index(text: &str) -> Result<usize> {
    let index = skip_ws(text, 0);
    if index >= text.len() || text.as_bytes()[index] != b'(' {
        return Err(KiparThubError::validation(
            "El archivo no comienza con una S-expresión válida.",
        ));
    }
    Ok(index)
}

pub fn root_head(text: &str) -> Result<String> {
    let open_index = root_open_index(text)?;
    let (token, _, _, _) = read_token(text, skip_ws(text, open_index + 1))?;
    Ok(token)
}

pub fn check_balanced(text: &str) -> Result<()> {
    let open_index = root_open_index(text)?;
    find_matching_paren(text, open_index)?;
    Ok(())
}

/// Itera los bloques hijos directos de un paréntesis de apertura.
pub fn child_blocks(text: &str, parent_open: usize) -> Result<Vec<ChildBlock>> {
    let close = find_matching_paren(text, parent_open)?;
    let mut blocks = Vec::new();
    let mut index = parent_open + 1;
    while index < close {
        index = skip_ws(text, index);
        if index >= close {
            break;
        }
        if text.as_bytes()[index] != b'(' {
            let (_, _, _, next) = read_token(text, index)?;
            index = next;
            continue;
        }
        let end = find_matching_paren(text, index)? + 1;
        let mut head = String::new();
        let mut name = String::new();
        if let Ok((tok, _, _, nxt)) = read_token(text, skip_ws(text, index + 1)) {
            head = tok;
            if matches!(
                head.as_str(),
                "symbol" | "property" | "lib" | "model" | "footprint" | "pad" | "effect"
            ) {
                if let Ok((tok2, _, _, _)) = read_token(text, skip_ws(text, nxt)) {
                    name = tok2;
                }
            }
        }
        blocks.push(ChildBlock {
            start: index,
            end,
            head,
            name,
        });
        index = end;
    }
    Ok(blocks)
}

fn tokenize(text: &str) -> Result<Vec<(char, String)>> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        let ch = bytes[index];
        if is_space_byte(ch) {
            index += 1;
            continue;
        }
        if ch == b';' {
            while index < bytes.len() && bytes[index] != b'\r' && bytes[index] != b'\n' {
                index += 1;
            }
            continue;
        }
        if ch == b'(' || ch == b')' {
            tokens.push((ch as char, (ch as char).to_string()));
            index += 1;
            continue;
        }
        let (value, _, _, next) = read_token(text, index)?;
        tokens.push(('a', value));
        index = next;
    }
    Ok(tokens)
}

/// Parsea una S-expresión completa a átomos y listas.
pub fn parse_sexpr(text: &str) -> Result<SExpr> {
    let tokens = tokenize(text)?;
    let mut position = 0usize;

    fn parse_list(tokens: &[(char, String)], position: &mut usize) -> Vec<SExpr> {
        let mut result = Vec::new();
        while *position < tokens.len() {
            let (kind, value) = &tokens[*position];
            *position += 1;
            if *kind == '(' {
                result.push(SExpr::List(parse_list(tokens, position)));
            } else if *kind == ')' {
                return result;
            } else {
                result.push(SExpr::Atom(value.clone()));
            }
        }
        result
    }

    while position < tokens.len() {
        let (kind, _) = &tokens[position];
        if *kind == '(' {
            position += 1;
            return Ok(SExpr::List(parse_list(&tokens, &mut position)));
        }
        position += 1;
    }
    Err(KiparThubError::validation(
        "No se encontró ninguna S-expresión.",
    ))
}

pub fn parse_sexpr_value(text: &str) -> Result<Vec<SExpr>> {
    match parse_sexpr(text)? {
        SExpr::List(items) => Ok(items),
        _ => Err(KiparThubError::validation(
            "La S-expresión no es una lista.",
        )),
    }
}

pub fn quote_sexpr(value: &str) -> String {
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t");
    format!("\"{escaped}\"")
}

pub fn first_child_value(text: &str, parent_open: usize, head: &str) -> Result<String> {
    for block in child_blocks(text, parent_open)? {
        if block.head == head {
            let tokens = parse_sexpr_value(block.raw(text))?;
            return Ok(tokens
                .get(1)
                .and_then(SExpr::as_atom)
                .unwrap_or("")
                .to_string());
        }
    }
    Ok(String::new())
}
