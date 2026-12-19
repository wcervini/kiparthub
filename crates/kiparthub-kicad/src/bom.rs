use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use kiparthub_core::{KiparThubError, Result};
use serde::{Deserialize, Serialize};

use crate::project::{project_info, resolve_project_root};
use crate::sexpr::{parse_sexpr, SExpr};

pub const BOM_HEADERS: [&str; 17] = [
    "References",
    "Quantity",
    "Value",
    "Footprint",
    "Manufacturer",
    "MPN",
    "Description",
    "Datasheet",
    "Supplier",
    "Unit Price",
    "Currency",
    "Total",
    "Supplier SKU",
    "Supplier Stock",
    "Supplier Status",
    "Supplier Available",
    "Supplier URL",
];

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct BomRow {
    pub references: String,
    pub quantity: u32,
    pub value: String,
    pub footprint: String,
    pub manufacturer: String,
    pub mpn: String,
    pub description: String,
    pub datasheet: String,
    pub supplier: String,
    /// Precio unitario orientativo (se calcula/edita por unidad).
    #[serde(default)]
    pub unit_price: f64,
    #[serde(default)]
    pub currency: String,
    /// Cantidad x precio unitario; se recalcula al guardar.
    #[serde(default)]
    pub total_price: f64,
    #[serde(default)]
    pub supplier_sku: String,
    #[serde(default)]
    pub supplier_stock: Option<i64>,
    #[serde(default)]
    pub supplier_status: String,
    #[serde(default)]
    pub supplier_available: bool,
    #[serde(default)]
    pub supplier_url: String,
}

fn round_price(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    (value * 10_000.0).round() / 10_000.0
}

pub fn recalculate_totals(rows: &mut [BomRow]) {
    for row in rows {
        if !row.unit_price.is_finite() {
            row.unit_price = 0.0;
        }
        row.total_price = round_price(row.quantity as f64 * row.unit_price);
    }
}

pub fn row_total(row: &BomRow) -> f64 {
    round_price(row.quantity as f64 * row.unit_price)
}

fn format_decimal(value: f64) -> String {
    let mut text = format!("{:.4}", round_price(value));
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text.is_empty() || text == "-0" {
        "0".to_string()
    } else {
        text
    }
}

fn parse_price(value: &str) -> f64 {
    let cleaned: String = value
        .trim()
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
        .collect();
    if cleaned.is_empty() {
        return 0.0;
    }
    let normalized = if cleaned.contains(',') && cleaned.contains('.') {
        if cleaned.rfind(',') > cleaned.rfind('.') {
            cleaned.replace('.', "").replace(',', ".")
        } else {
            cleaned.replace(',', "")
        }
    } else if cleaned.contains(',') {
        cleaned.replace(',', ".")
    } else {
        cleaned
    };
    normalized.parse::<f64>().unwrap_or(0.0)
}

fn parse_bool(value: &str) -> bool {
    matches!(
        value.trim().to_lowercase().as_str(),
        "true" | "1" | "yes" | "y" | "si" | "sí" | "disponible" | "available"
    )
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BomDocument {
    pub schematic: String,
    pub rows: Vec<BomRow>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SchematicComponent {
    pub reference: String,
    pub value: String,
    pub footprint: String,
    pub manufacturer: String,
    pub mpn: String,
    pub description: String,
    pub datasheet: String,
    pub supplier: String,
}

fn item_head(item: &SExpr) -> Option<&str> {
    item.as_list()?.first()?.as_atom()
}

fn child_lists<'a>(items: &'a [SExpr], head: &str) -> Vec<&'a [SExpr]> {
    items
        .iter()
        .filter_map(|item| {
            let list = item.as_list()?;
            if list.first().and_then(SExpr::as_atom) == Some(head) {
                Some(list)
            } else {
                None
            }
        })
        .collect()
}

fn first_child_atom(items: &[SExpr], head: &str) -> String {
    items
        .iter()
        .find_map(|item| {
            let list = item.as_list()?;
            if list.first().and_then(SExpr::as_atom) == Some(head) {
                list.get(1).and_then(SExpr::as_atom).map(str::to_string)
            } else {
                None
            }
        })
        .unwrap_or_default()
}

/// Extrae el mapa de propiedades de un símbolo colocado.
fn symbol_properties(items: &[SExpr]) -> BTreeMap<String, String> {
    let mut props = BTreeMap::new();
    for list in child_lists(items, "property") {
        let name = list.get(1).and_then(SExpr::as_atom).unwrap_or("").trim();
        let value = list.get(2).and_then(SExpr::as_atom).unwrap_or("");
        if !name.is_empty() {
            props.insert(name.to_string(), value.to_string());
        }
    }
    props
}

fn normalized_prop(props: &BTreeMap<String, String>, candidates: &[&str]) -> String {
    let normalized: BTreeMap<String, String> = props
        .iter()
        .map(|(k, v)| {
            let key: String = k
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .flat_map(|c| c.to_lowercase())
                .collect();
            (key, v.trim().to_string())
        })
        .collect();
    for candidate in candidates {
        let key: String = candidate
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .flat_map(|c| c.to_lowercase())
            .collect();
        if let Some(value) = normalized.get(&key) {
            if !value.is_empty() {
                return value.clone();
            }
        }
    }
    String::new()
}

/// Busca la referencia anotada en `(instances (project ... (path ... (reference "R1"))))`.
fn instance_reference(items: &[SExpr]) -> String {
    let mut fallback = String::new();
    fn walk(node: &SExpr, fallback: &mut String) -> Option<String> {
        let list = node.as_list()?;
        let head = list.first().and_then(SExpr::as_atom).unwrap_or("");
        if head == "reference" {
            if let Some(reference) = list.get(1).and_then(SExpr::as_atom) {
                let reference = reference.trim();
                if !reference.is_empty() {
                    if !reference.contains('?') {
                        return Some(reference.to_string());
                    }
                    if fallback.is_empty() {
                        *fallback = reference.to_string();
                    }
                }
            }
            return None;
        }
        for child in list.iter().skip(1) {
            if let Some(found) = walk(child, fallback) {
                return Some(found);
            }
        }
        None
    }
    for list in child_lists(items, "instances") {
        for project in list.iter().skip(1) {
            if let Some(found) = walk(project, &mut fallback) {
                return found;
            }
        }
    }
    fallback
}

fn parse_placed_symbol(items: &[SExpr]) -> Option<SchematicComponent> {
    if first_child_atom(items, "in_bom").eq_ignore_ascii_case("no")
        || first_child_atom(items, "exclude_from_bom").eq_ignore_ascii_case("yes")
    {
        return None;
    }
    let props = symbol_properties(items);
    let instance_ref = instance_reference(items);
    let reference = if !instance_ref.trim().is_empty() {
        instance_ref.trim().to_string()
    } else {
        normalized_prop(&props, &["Reference"])
    };
    if reference.is_empty() || reference.starts_with('#') || reference.contains('?') {
        return None;
    }
    let value = normalized_prop(&props, &["Value"]);
    let footprint = normalized_prop(&props, &["Footprint"]);
    let manufacturer = normalized_prop(
        &props,
        &[
            "Manufacturer",
            "Manufacturer_Name",
            "Manufacturer Name",
            "Mfr",
            "MF",
        ],
    );
    let mpn = normalized_prop(
        &props,
        &[
            "MPN",
            "Manufacturer_Part_Number",
            "Manufacturer Part Number",
            "ManufacturerPartNumber",
            "Mouser Part Number",
        ],
    );
    let description = normalized_prop(&props, &["Description", "Desc"]);
    let datasheet = normalized_prop(&props, &["Datasheet", "Datasheet Local", "DatasheetURL"]);
    let supplier = normalized_prop(&props, &["Supplier", "Provider"]);
    Some(SchematicComponent {
        reference,
        value,
        footprint,
        manufacturer,
        mpn,
        description,
        datasheet,
        supplier,
    })
}

fn sheet_file(items: &[SExpr]) -> String {
    let props = symbol_properties(items);
    normalized_prop(&props, &["Sheet file", "Sheetfile", "Sheet File", "File"])
}

fn collect_schematic_components(
    path: &Path,
    stack: &mut Vec<PathBuf>,
    depth: usize,
    out: &mut Vec<SchematicComponent>,
) -> Result<()> {
    if depth > 16 {
        return Err(KiparThubError::validation(
            "El esquemático tiene demasiados niveles de hojas jerárquicas.",
        ));
    }
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if stack.contains(&canonical) {
        return Ok(());
    }
    let text = fs::read_to_string(path).map_err(|e| {
        KiparThubError::validation(format!(
            "No se pudo leer el esquemático {}: {e}",
            path.display()
        ))
    })?;
    let tree = parse_sexpr(&text)?;
    let root = tree.as_list().ok_or_else(|| {
        KiparThubError::validation("El esquemático no contiene una S-expresión válida.")
    })?;
    if root.first().and_then(SExpr::as_atom) != Some("kicad_sch") {
        return Err(KiparThubError::validation(format!(
            "El archivo {} no es un esquemático KiCad (.kicad_sch).",
            path.display()
        )));
    }
    stack.push(canonical);
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    for item in root.iter().skip(1) {
        let Some(head) = item_head(item) else {
            continue;
        };
        let Some(items) = item.as_list() else {
            continue;
        };
        match head {
            "symbol" => {
                if let Some(component) = parse_placed_symbol(items) {
                    out.push(component);
                }
            }
            "sheet" => {
                let sub = sheet_file(items);
                if !sub.is_empty() {
                    let sub_path = parent.join(&sub);
                    if sub_path.is_file() {
                        collect_schematic_components(&sub_path, stack, depth + 1, out)?;
                    }
                }
            }
            _ => {}
        }
    }
    stack.pop();
    Ok(())
}

/// Lee los componentes colocados en un esquemático KiCad y sus subhojas.
pub fn read_schematic_components(path: &Path) -> Result<Vec<SchematicComponent>> {
    let mut out = Vec::new();
    let mut stack = Vec::new();
    collect_schematic_components(path, &mut stack, 0, &mut out)?;
    // Deduplicar unidades del mismo símbolo (misma referencia).
    let mut by_reference: BTreeMap<String, SchematicComponent> = BTreeMap::new();
    for mut component in out {
        let key = component.reference.clone();
        match by_reference.get_mut(&key) {
            Some(existing) => {
                if existing.value.is_empty() {
                    existing.value = component.value.clone();
                }
                if existing.footprint.is_empty() {
                    existing.footprint = component.footprint.clone();
                }
                if existing.manufacturer.is_empty() {
                    existing.manufacturer = component.manufacturer.clone();
                }
                if existing.mpn.is_empty() {
                    existing.mpn = component.mpn.clone();
                }
                if existing.description.is_empty() {
                    existing.description = component.description.clone();
                }
                if existing.datasheet.is_empty() {
                    existing.datasheet = component.datasheet.clone();
                }
                if existing.supplier.is_empty() {
                    existing.supplier = component.supplier.clone();
                }
            }
            None => {
                // Los campos se conservan tal cual se leyeron.
                component.reference = key.clone();
                by_reference.insert(key, component);
            }
        }
    }
    Ok(by_reference.into_values().collect())
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let mut i = 0usize;
    let mut j = 0usize;
    while i < a_chars.len() && j < b_chars.len() {
        if a_chars[i].is_ascii_digit() && b_chars[j].is_ascii_digit() {
            let si = i;
            let sj = j;
            while i < a_chars.len() && a_chars[i].is_ascii_digit() {
                i += 1;
            }
            while j < b_chars.len() && b_chars[j].is_ascii_digit() {
                j += 1;
            }
            let na: String = a_chars[si..i].iter().collect();
            let nb: String = b_chars[sj..j].iter().collect();
            let va = na.trim_start_matches('0');
            let vb = nb.trim_start_matches('0');
            let ord = va.len().cmp(&vb.len()).then_with(|| va.cmp(vb));
            if ord != std::cmp::Ordering::Equal {
                return ord;
            }
            continue;
        }
        let ca = a_chars[i].to_ascii_lowercase();
        let cb = b_chars[j].to_ascii_lowercase();
        let ord = ca.cmp(&cb);
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
        i += 1;
        j += 1;
    }
    a_chars.len().cmp(&b_chars.len())
}

fn split_references(value: &str) -> Vec<String> {
    value
        .split(',')
        .flat_map(|part| part.split(|c: char| c.is_whitespace()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

type BomGroupKey = (String, String, String, String, String, String, String);

/// Agrupa componentes por campos eléctricos/mecánicos y calcula cantidades.
pub fn group_components(components: Vec<SchematicComponent>) -> Vec<BomRow> {
    let mut groups: BTreeMap<BomGroupKey, Vec<String>> = BTreeMap::new();
    for component in components {
        let key = (
            component.value,
            component.footprint,
            component.manufacturer,
            component.mpn,
            component.description,
            component.datasheet,
            component.supplier,
        );
        groups.entry(key).or_default().push(component.reference);
    }
    let mut rows: Vec<BomRow> = groups
        .into_iter()
        .map(|(key, mut references)| {
            references.sort_by(|a, b| natural_cmp(a, b));
            references.dedup();
            BomRow {
                quantity: references.len() as u32,
                references: references.join(", "),
                value: key.0,
                footprint: key.1,
                manufacturer: key.2,
                mpn: key.3,
                description: key.4,
                datasheet: key.5,
                supplier: key.6,
                ..Default::default()
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        let a_ref = a.references.split(',').next().unwrap_or("").trim();
        let b_ref = b.references.split(',').next().unwrap_or("").trim();
        natural_cmp(a_ref, b_ref).then_with(|| natural_cmp(&a.value, &b.value))
    });
    rows
}

pub fn generate_bom(schematic_path: &Path) -> Result<BomDocument> {
    let components = read_schematic_components(schematic_path)?;
    let mut warnings = Vec::new();
    if components.is_empty() {
        warnings.push(
            "No se encontraron componentes con referencia en el esquemático (se excluyen símbolos de alimentación y marcas #)."
                .to_string(),
        );
    }
    Ok(BomDocument {
        schematic: schematic_path.to_string_lossy().to_string(),
        rows: group_components(components),
        warnings,
    })
}

/// Detecta el esquemático principal del proyecto.
pub fn detect_schematic(project_dir: &Path) -> Result<PathBuf> {
    let root = resolve_project_root(project_dir)?;
    let info = project_info(&root)?;
    let schematics: Vec<String> = info
        .kicad_sch
        .into_iter()
        .filter(|name| !name.to_lowercase().starts_with("_autosave"))
        .collect();
    if schematics.is_empty() {
        return Err(KiparThubError::project(format!(
            "No se encontró ningún archivo .kicad_sch en {}.",
            root.display()
        )));
    }
    let preferred = format!("{}.kicad_sch", info.name);
    if schematics.iter().any(|s| s == &preferred) {
        return Ok(root.join(preferred));
    }
    if schematics.iter().any(|s| s == "proyecto-ejemplo.kicad_sch") {
        return Ok(root.join("proyecto-ejemplo.kicad_sch"));
    }
    Ok(root.join(&schematics[0]))
}

fn csv_escape_field(value: &str) -> String {
    let needs_quote =
        value.contains([',', '"', '\n', '\r']) || value.starts_with(' ') || value.ends_with(' ');
    if needs_quote {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// Serializa las filas BOM a CSV RFC 4180 con cabeceras compatibles con KiCad.
pub fn bom_to_csv(rows: &[BomRow]) -> String {
    let mut out = String::new();
    out.push_str(&BOM_HEADERS.join(","));
    out.push('\n');
    for row in rows {
        let total = row_total(row);
        let stock = row
            .supplier_stock
            .map(|value| value.to_string())
            .unwrap_or_default();
        let fields = [
            row.references.clone(),
            row.quantity.to_string(),
            row.value.clone(),
            row.footprint.clone(),
            row.manufacturer.clone(),
            row.mpn.clone(),
            row.description.clone(),
            row.datasheet.clone(),
            row.supplier.clone(),
            format_decimal(row.unit_price),
            row.currency.clone(),
            format_decimal(total),
            row.supplier_sku.clone(),
            stock,
            row.supplier_status.clone(),
            if row.supplier_available {
                "true".to_string()
            } else {
                "false".to_string()
            },
            row.supplier_url.clone(),
        ];
        out.push_str(
            &fields
                .iter()
                .map(|f| csv_escape_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push('\n');
    }
    out
}

fn parse_csv_records(text: &str) -> Result<Vec<Vec<String>>> {
    let chars: Vec<char> = text.chars().collect();
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut i = 0usize;
    let mut record_has_content = false;
    while i < chars.len() {
        let ch = chars[i];
        if in_quotes {
            if ch == '"' {
                if chars.get(i + 1) == Some(&'"') {
                    field.push('"');
                    i += 2;
                    continue;
                }
                in_quotes = false;
                i += 1;
            } else {
                field.push(ch);
                i += 1;
            }
            continue;
        }
        match ch {
            '"' if field.is_empty() => {
                in_quotes = true;
                record_has_content = true;
                i += 1;
            }
            ',' => {
                record.push(std::mem::take(&mut field));
                record_has_content = true;
                i += 1;
            }
            '\r' => {
                if chars.get(i + 1) == Some(&'\n') {
                    i += 1;
                }
                record.push(std::mem::take(&mut field));
                if record_has_content && record.iter().any(|f| !f.trim().is_empty()) {
                    records.push(std::mem::take(&mut record));
                } else {
                    record.clear();
                }
                record_has_content = false;
                i += 1;
            }
            '\n' => {
                record.push(std::mem::take(&mut field));
                if record_has_content && record.iter().any(|f| !f.trim().is_empty()) {
                    records.push(std::mem::take(&mut record));
                } else {
                    record.clear();
                }
                record_has_content = false;
                i += 1;
            }
            other => {
                field.push(other);
                record_has_content = true;
                i += 1;
            }
        }
    }
    if in_quotes {
        return Err(KiparThubError::validation(
            "El CSV contiene una comilla sin cerrar.",
        ));
    }
    if !field.is_empty() || !record.is_empty() || record_has_content {
        record.push(field);
        if record.iter().any(|f| !f.trim().is_empty()) {
            records.push(record);
        }
    }
    Ok(records)
}

fn normalize_header(value: &str) -> String {
    value
        .trim()
        .trim_matches('\u{feff}')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Parsea un CSV de BOM editable (acepta cabeceras en inglés/español y alias habituales).
pub fn bom_from_csv(text: &str) -> Result<Vec<BomRow>> {
    let records = parse_csv_records(text)?;
    if records.is_empty() {
        return Ok(Vec::new());
    }
    let header = &records[0];
    let index_for = |aliases: &[&str]| -> Option<usize> {
        header.iter().position(|h| {
            let norm = normalize_header(h);
            aliases.iter().any(|a| normalize_header(a) == norm)
        })
    };
    let idx_references = index_for(&[
        "References",
        "Reference",
        "Refs",
        "Ref",
        "Designator",
        "Designators",
        "Referencias",
        "Referencia",
    ]);
    let idx_quantity = index_for(&["Quantity", "Qty", "Cantidad", "Cant"]);
    let idx_value = index_for(&["Value", "Valor", "Val"]);
    let idx_footprint = index_for(&[
        "Footprint",
        "Footprints",
        "Huella",
        "Encapsulado",
        "Package",
    ]);
    let idx_manufacturer = index_for(&["Manufacturer", "Mfr", "Fabricante"]);
    let idx_mpn = index_for(&[
        "MPN",
        "ManufacturerPartNumber",
        "Manufacturer Part Number",
        "PartNumber",
    ]);
    let idx_description = index_for(&["Description", "Desc", "Descripcion", "Descripción"]);
    let idx_datasheet = index_for(&["Datasheet", "DatasheetURL", "HojaDeDatos"]);
    let idx_supplier = index_for(&["Supplier", "Proveedor"]);
    let idx_unit_price = index_for(&[
        "Unit Price",
        "UnitPrice",
        "Precio",
        "Precio Unitario",
        "PrecioUnitario",
    ]);
    let idx_currency = index_for(&["Currency", "Moneda"]);
    let idx_total = index_for(&["Total", "TotalPrice", "Total Price", "Importe"]);
    let idx_supplier_sku = index_for(&[
        "Supplier SKU",
        "SupplierSKU",
        "Mouser SKU",
        "MouserSKU",
        "Mouser Part Number",
        "MouserPartNumber",
        "Supplier Part Number",
        "SKU",
    ]);
    let idx_supplier_stock = index_for(&[
        "Supplier Stock",
        "SupplierStock",
        "Mouser Stock",
        "MouserStock",
        "Stock",
    ]);
    let idx_supplier_status = index_for(&[
        "Supplier Status",
        "SupplierStatus",
        "Mouser Status",
        "MouserStatus",
        "Lifecycle",
        "Estado",
        "Estado Mouser",
    ]);
    let idx_supplier_available = index_for(&[
        "Supplier Available",
        "SupplierAvailable",
        "Mouser Available",
        "MouserAvailable",
        "Disponible",
        "Available",
    ]);
    let idx_supplier_url = index_for(&[
        "Supplier URL",
        "SupplierURL",
        "Mouser URL",
        "MouserURL",
        "Mouser Url",
        "URL Mouser",
        "URL",
    ]);

    if idx_references.is_none() && idx_value.is_none() && idx_footprint.is_none() {
        return Err(KiparThubError::validation(
            "El CSV no parece una BOM: faltan columnas como References, Value o Footprint.",
        ));
    }
    let cell = |record: &[String], idx: Option<usize>| -> String {
        idx.and_then(|i| record.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    let mut rows = Vec::new();
    for record in records.iter().skip(1) {
        let references = cell(record, idx_references);
        let value = cell(record, idx_value);
        let footprint = cell(record, idx_footprint);
        let manufacturer = cell(record, idx_manufacturer);
        let mpn = cell(record, idx_mpn);
        let description = cell(record, idx_description);
        let datasheet = cell(record, idx_datasheet);
        let supplier = cell(record, idx_supplier);
        let unit_price_raw = cell(record, idx_unit_price);
        let total_raw = cell(record, idx_total);
        let supplier_sku = cell(record, idx_supplier_sku);
        let supplier_stock = {
            let raw = cell(record, idx_supplier_stock);
            if raw.is_empty() {
                None
            } else {
                raw.chars()
                    .filter(|c| c.is_ascii_digit() || *c == '-')
                    .collect::<String>()
                    .parse::<i64>()
                    .ok()
            }
        };
        let supplier_status = cell(record, idx_supplier_status);
        let supplier_available = parse_bool(&cell(record, idx_supplier_available));
        let supplier_url = cell(record, idx_supplier_url);
        if references.is_empty()
            && value.is_empty()
            && footprint.is_empty()
            && manufacturer.is_empty()
            && mpn.is_empty()
            && description.is_empty()
            && datasheet.is_empty()
            && supplier.is_empty()
            && unit_price_raw.is_empty()
            && total_raw.is_empty()
            && supplier_sku.is_empty()
            && supplier_url.is_empty()
        {
            continue;
        }
        let quantity_text = cell(record, idx_quantity);
        let quantity = if quantity_text.is_empty() {
            let count = split_references(&references).len() as u32;
            count.max(1)
        } else {
            quantity_text
                .parse::<u32>()
                .unwrap_or_else(|_| split_references(&references).len().max(1) as u32)
        };
        let mut unit_price = parse_price(&unit_price_raw);
        if unit_price == 0.0 && !total_raw.is_empty() && quantity > 0 {
            unit_price = parse_price(&total_raw) / quantity as f64;
        }
        rows.push(BomRow {
            references,
            quantity,
            value,
            footprint,
            manufacturer,
            mpn,
            description,
            datasheet,
            supplier,
            unit_price: round_price(unit_price),
            currency: cell(record, idx_currency),
            total_price: 0.0,
            supplier_sku,
            supplier_stock,
            supplier_status,
            supplier_available,
            supplier_url,
        });
    }
    recalculate_totals(&mut rows);
    Ok(rows)
}

/// Escribe la BOM en CSV de forma atómica, con respaldo `.kiparthub.bak` si ya existía.
pub fn write_bom_csv(path: &Path, rows: &[BomRow]) -> Result<()> {
    let mut rows = rows.to_vec();
    recalculate_totals(&mut rows);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if path.exists() {
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("BOM.csv");
        let backup = path.with_file_name(format!("{file_name}.kiparthub.bak"));
        if !backup.exists() {
            fs::copy(path, &backup)?;
        }
    }
    let tmp = path.with_extension("csv.kiparthub.tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(bom_to_csv(&rows).as_bytes())?;
    file.flush()?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn read_bom_csv(path: &Path) -> Result<Vec<BomRow>> {
    let text = fs::read_to_string(path).map_err(|e| {
        KiparThubError::validation(format!("No se pudo leer el CSV {}: {e}", path.display()))
    })?;
    bom_from_csv(&text)
}

/// Lista las referencias únicas de una fila (útil para UI/estadísticas).
pub fn row_reference_set(row: &BomRow) -> BTreeSet<String> {
    split_references(&row.references).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMATIC_MAIN: &str = r##"(kicad_sch
  (version 20260306)
  (generator "eeschema")
  (uuid "root-uuid")
  (lib_symbols
    (symbol "Device:R"
      (property "Reference" "R" (at 0 0 0))
      (property "Value" "10k" (at 0 0 0))
    )
  )
  (symbol
    (lib_id "Device:R")
    (at 10 10 0)
    (unit 1)
    (in_bom yes)
    (dnp no)
    (uuid "sym-r1")
    (property "Reference" "R1" (at 0 0 0))
    (property "Value" "10k" (at 0 0 0))
    (property "Footprint" "Resistor_SMD:R_0603_1608Metric" (at 0 0 0))
    (property "Datasheet" "~" (at 0 0 0))
    (property "Manufacturer" "Yageo" (at 0 0 0))
    (property "MPN" "RC0603FR-0710KL" (at 0 0 0))
    (property "Description" "Resistencia 10k 1%" (at 0 0 0))
  )
  (symbol
    (lib_id "Device:R")
    (at 20 10 0)
    (unit 1)
    (in_bom yes)
    (uuid "sym-r2")
    (property "Reference" "R2" (at 0 0 0))
    (property "Value" "10k" (at 0 0 0))
    (property "Footprint" "Resistor_SMD:R_0603_1608Metric" (at 0 0 0))
    (property "Datasheet" "~" (at 0 0 0))
    (property "Manufacturer" "Yageo" (at 0 0 0))
    (property "MPN" "RC0603FR-0710KL" (at 0 0 0))
    (property "Description" "Resistencia 10k 1%" (at 0 0 0))
  )
  (symbol
    (lib_id "Device:R")
    (at 30 10 0)
    (unit 1)
    (in_bom no)
    (uuid "sym-r3")
    (property "Reference" "R3" (at 0 0 0))
    (property "Value" "10k" (at 0 0 0))
    (property "Footprint" "Resistor_SMD:R_0603_1608Metric" (at 0 0 0))
  )
  (symbol
    (lib_id "power:GND")
    (at 0 0 0)
    (in_bom yes)
    (uuid "sym-pwr")
    (property "Reference" "#PWR01" (at 0 0 0))
    (property "Value" "GND" (at 0 0 0))
  )
  (symbol
    (lib_id "Amplifier_Operational:LM358")
    (at 40 10 0)
    (unit 1)
    (in_bom yes)
    (uuid "sym-u1a")
    (property "Reference" "U1" (at 0 0 0))
    (property "Value" "LM358" (at 0 0 0))
    (property "Footprint" "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm" (at 0 0 0))
    (instances
      (project "demo"
        (path "/root-uuid"
          (reference "U1")
          (unit 1)
        )
      )
    )
  )
  (symbol
    (lib_id "Amplifier_Operational:LM358")
    (at 50 10 0)
    (unit 2)
    (in_bom yes)
    (uuid "sym-u1b")
    (property "Reference" "U1" (at 0 0 0))
    (property "Value" "LM358" (at 0 0 0))
    (property "Footprint" "Package_SO:SOIC-8_3.9x4.9mm_P1.27mm" (at 0 0 0))
    (instances
      (project "demo"
        (path "/root-uuid"
          (reference "U1")
          (unit 2)
        )
      )
    )
  )
  (sheet
    (at 100 100)
    (uuid "sheet-uuid")
    (property "Sheetname" "Fuente" (at 0 0 0))
    (property "Sheet file" "fuente.kicad_sch" (at 0 0 0))
  )
  (sheet_instances
    (path "/" (page "1"))
  )
)
"##;

    const SCHEMATIC_SUB: &str = r##"(kicad_sch
  (version 20260306)
  (generator "eeschema")
  (uuid "sub-uuid")
  (symbol
    (lib_id "Device:C")
    (at 10 10 0)
    (unit 1)
    (in_bom yes)
    (uuid "sym-c1")
    (property "Reference" "C1" (at 0 0 0))
    (property "Value" "100nF" (at 0 0 0))
    (property "Footprint" "Capacitor_SMD:C_0603_1608Metric" (at 0 0 0))
    (property "Description" "Condensador 100n" (at 0 0 0))
  )
)
"##;

    #[test]
    fn reads_symbols_groups_quantities_and_skips_power_and_excluded() {
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("demo.kicad_sch");
        fs::write(&main, SCHEMATIC_MAIN).unwrap();
        fs::write(dir.path().join("fuente.kicad_sch"), SCHEMATIC_SUB).unwrap();
        let doc = generate_bom(&main).unwrap();
        assert_eq!(doc.rows.len(), 3);
        let resistors = doc
            .rows
            .iter()
            .find(|r| r.value == "10k")
            .expect("fila de resistencias");
        assert_eq!(resistors.quantity, 2);
        assert_eq!(resistors.references, "R1, R2");
        assert_eq!(resistors.mpn, "RC0603FR-0710KL");
        assert!(!doc.rows.iter().any(|r| r.references.contains("R3")));
        assert!(!doc.rows.iter().any(|r| r.references.contains("#PWR")));
        let opamp = doc
            .rows
            .iter()
            .find(|r| r.value == "LM358")
            .expect("fila del amplificador");
        assert_eq!(
            opamp.quantity, 1,
            "unidades del mismo símbolo cuentan una vez"
        );
        assert_eq!(opamp.references, "U1");
        let cap = doc
            .rows
            .iter()
            .find(|r| r.value == "100nF")
            .expect("componente de subhoja");
        assert_eq!(cap.references, "C1");
        assert_eq!(cap.quantity, 1);
    }

    #[test]
    fn csv_roundtrip_and_editable_headers_with_quotes_and_commas() {
        let rows = vec![BomRow {
            references: "R1, R2".into(),
            quantity: 2,
            value: "10k, 1%".into(),
            footprint: "R_0603".into(),
            manufacturer: "Yageo".into(),
            mpn: "RC0603".into(),
            description: "Resistencia \"10k\"".into(),
            datasheet: "https://example.test/r.pdf".into(),
            supplier: "Mouser".into(),
            unit_price: 0.524,
            currency: "EUR".into(),
            total_price: 1.048,
            supplier_sku: "595-RC0603".into(),
            supplier_stock: Some(1500),
            supplier_status: "Activo".into(),
            supplier_available: true,
            supplier_url: "https://www.mouser.es/ProductDetail/595-RC0603".into(),
        }];
        let csv = bom_to_csv(&rows);
        assert!(csv.starts_with(
            "References,Quantity,Value,Footprint,Manufacturer,MPN,Description,Datasheet,Supplier,Unit Price,Currency,Total,Supplier SKU,Supplier Stock,Supplier Status,Supplier Available,Supplier URL\n"
        ));
        let parsed = bom_from_csv(&csv).unwrap();
        assert_eq!(parsed, rows);
        assert_eq!(parsed[0].total_price, 1.048);
        assert!(csv.contains(",0.524,EUR,1.048,595-RC0603,1500,Activo,true,"));

        let edited = "Referencia;Cantidad;Valor;Huella;Fabricante;MPN;Descripcion;Datasheet;Proveedor\nR1, R2;2;10k;R_0603;Yageo;RC0603;\"Res, 10k\";;Mouser\n";
        // El separador es coma; probamos cabeceras en español y comillas con coma.
        let edited_comma = "Referencia,Cantidad,Valor,Huella,Fabricante,MPN,Descripcion,Datasheet,Proveedor\n\"R1, R2\",2,10k,R_0603,Yageo,RC0603,\"Res, 10k\",,Mouser\n";
        let parsed_es = bom_from_csv(edited_comma).unwrap();
        assert_eq!(parsed_es[0].references, "R1, R2");
        assert_eq!(parsed_es[0].quantity, 2);
        assert_eq!(parsed_es[0].description, "Res, 10k");
        let _ = edited;
    }

    #[test]
    fn write_csv_is_atomic_and_creates_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("BOM.csv");
        let rows = vec![BomRow {
            references: "U1".into(),
            quantity: 1,
            value: "NE555P".into(),
            ..Default::default()
        }];
        write_bom_csv(&path, &rows).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("NE555P"));
        write_bom_csv(&path, &rows).unwrap();
        assert!(dir.path().join("BOM.csv.kiparthub.bak").exists());
        assert_eq!(read_bom_csv(&path).unwrap(), rows);
    }

    #[test]
    fn example_project_bom_contains_u1() {
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/proyecto-ejemplo");
        let sch = detect_schematic(&example).unwrap();
        let doc = generate_bom(&sch).unwrap();
        let row = doc
            .rows
            .iter()
            .find(|r| r.references.contains("U1"))
            .expect("U1 en ejemplo");
        assert_eq!(row.quantity, 1);
        assert_eq!(row.value, "DEMO-REG-3V3");
        assert_eq!(row.manufacturer, "TecnoKey Demo");
        assert_eq!(row.mpn, "DEMO-REG-3V3");
    }

    #[test]
    fn csv_invalid_without_bom_columns_is_rejected() {
        assert!(bom_from_csv("foo,bar\n1,2\n").is_err());
        assert!(bom_from_csv("References,Quantity\n\"R1,2\n").is_err());
    }
}
