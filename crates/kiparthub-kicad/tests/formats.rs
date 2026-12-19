use std::collections::BTreeMap;

use kiparthub_kicad::agents_md::{
    update_agents_md, validate_markers, END_MARKER, LEGACY_END_MARKER, LEGACY_START_MARKER,
    START_MARKER,
};
use kiparthub_kicad::footprint_lib::{
    get_models, get_pads, pad_bounds, rename_footprint, sanitize_footprint_name,
    set_footprint_model, validate_footprint_text,
};
use kiparthub_kicad::lib_tables::{
    update_footprint_table, update_symbol_table, FOOTPRINT_URI, SYMBOL_URI,
};
use kiparthub_kicad::sexpr::{check_balanced, parse_sexpr, quote_sexpr, SExpr};
use kiparthub_kicad::symbol_lib::{
    extract_first_symbol, extract_symbol_blocks, new_empty_library, rename_symbol,
    set_symbol_properties, symbol_pin_numbers, symbol_properties, upsert_symbol,
    validate_library_text,
};
use serde_json::json;

const SYMBOL: &str = "(kicad_symbol_lib\n\t(version 20251024)\n\t(symbol \"OLD\"\n\t\t(property \"Reference\" \"U\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n\t\t(property \"Value\" \"OLD\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n\t\t(symbol \"OLD_0_1\"\n\t\t\t(rectangle (start 0 0) (end 1 1) (stroke (width 0.1) (type solid)) (fill (type none)))\n\t\t)\n\t\t(symbol \"OLD_1_1\"\n\t\t\t(pin power_in line (at 0 0 0) (length 1.27) (name \"IN\" (effects (font (size 1.27 1.27)))) (number \"1\" (effects (font (size 1.27 1.27)))))\n\t\t\t(pin power_in line (at 2 0 0) (length 1.27) (name \"OUT\" (effects (font (size 1.27 1.27)))) (number \"2\" (effects (font (size 1.27 1.27)))))\n\t\t)\n\t)\n)\n";

const FOOTPRINT: &str = "(footprint \"ORIGINAL\"\n\t(pad \"1\" smd rect (at 0 0) (size 1 1))\n\t(pad \"2\" smd rect (at 2 0 90) (size 1 2))\n\t(model \"${KIPRJMOD}/old.step\"\n\t\t(offset (xyz 0 0 0))\n\t\t(scale (xyz 1 1 1))\n\t\t(rotate (xyz 0 0 0))\n\t)\n)\n";

#[test]
fn sexpr_parser_handles_strings_comments_and_quotes() {
    let tree = parse_sexpr("(root ; comentario\n (child \"a \\\"b\\\" c\") ok))").unwrap();
    assert_eq!(
        tree,
        SExpr::List(vec![
            SExpr::Atom("root".into()),
            SExpr::List(vec![
                SExpr::Atom("child".into()),
                SExpr::Atom("a \"b\" c".into()),
            ]),
            SExpr::Atom("ok".into()),
        ])
    );
    assert_eq!(quote_sexpr("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
    assert!(check_balanced("(a (b))").is_ok());
    assert!(check_balanced("(a (b)").is_err());
    assert!(parse_sexpr("").is_err());
}

#[test]
fn symbol_library_rename_properties_and_upsert_preserve_content() {
    validate_library_text(SYMBOL).unwrap();
    let (name, block) = extract_first_symbol(SYMBOL).unwrap();
    assert_eq!(name, "OLD");
    let (renamed, old) = rename_symbol(&block, "NEW-1").unwrap();
    assert_eq!(old, "OLD");
    assert!(renamed.starts_with("(symbol \"NEW-1\""));
    assert!(renamed.contains("(symbol \"NEW-1_0_1\""));
    assert!(renamed.contains("(symbol \"NEW-1_1_1\""));

    let props = symbol_properties(&renamed).unwrap();
    assert_eq!(props.get("Value").unwrap(), "OLD");

    let mut updates = BTreeMap::new();
    updates.insert("Value".into(), "NEW-1".into());
    updates.insert("MPN".into(), "NEW-1".into());
    updates.insert("Manufacturer".into(), "Demo".into());
    let updated = set_symbol_properties(&renamed, &updates).unwrap();
    let props2 = symbol_properties(&updated).unwrap();
    assert_eq!(props2.get("Value").unwrap(), "NEW-1");
    assert_eq!(props2.get("MPN").unwrap(), "NEW-1");
    assert_eq!(props2.get("Manufacturer").unwrap(), "Demo");
    assert!(props2.contains_key("Reference"));

    let pins = symbol_pin_numbers(&updated).unwrap();
    assert_eq!(pins, vec!["1", "2"]);

    let lib = upsert_symbol(&new_empty_library(), &updated, "NEW-1").unwrap();
    validate_library_text(&lib).unwrap();
    let blocks = extract_symbol_blocks(&lib).unwrap();
    assert_eq!(blocks.len(), 1);
    let lib2 = upsert_symbol(&lib, &updated, "NEW-1").unwrap();
    assert_eq!(extract_symbol_blocks(&lib2).unwrap().len(), 1);
}

#[test]
fn footprint_rename_model_and_pad_analysis() {
    validate_footprint_text(FOOTPRINT).unwrap();
    let pads = get_pads(FOOTPRINT).unwrap();
    assert_eq!(pads.len(), 2);
    assert_eq!(pads[0].number, "1");
    assert_eq!(pads[1].angle, 90.0);
    let bounds = pad_bounds(&pads).unwrap();
    assert!(bounds.2 > 2.0);
    let renamed = rename_footprint(FOOTPRINT, "NEW-1").unwrap();
    assert!(renamed.starts_with("(footprint \"NEW-1\""));
    let models = get_models(&renamed).unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].path, "${KIPRJMOD}/old.step");
    let updated =
        set_footprint_model(&renamed, "${KIPRJMOD}/libraries/3dmodels/NEW-1.step").unwrap();
    assert!(updated.contains("${KIPRJMOD}/libraries/3dmodels/NEW-1.step"));
    assert!(updated.contains("(scale (xyz 1 1 1))"));
    let names: Vec<String> = get_pads(&updated)
        .unwrap()
        .into_iter()
        .map(|p| p.number)
        .collect();
    assert_eq!(names, vec!["1", "2"]);
    assert_eq!(sanitize_footprint_name("A/B C"), "A_B_C");
}

#[test]
fn footprint_without_model_gets_model_block_inserted() {
    let fp = "(footprint \"X\"\n\t(pad \"1\" smd rect (at 0 0) (size 1 1))\n)\n";
    let updated = set_footprint_model(fp, "${KIPRJMOD}/libraries/3dmodels/X.step").unwrap();
    validate_footprint_text(&updated).unwrap();
    let models = get_models(&updated).unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].path, "${KIPRJMOD}/libraries/3dmodels/X.step");
}

#[test]
fn library_tables_update_only_tecnokey_and_preserve_foreign_entries() {
    let original = "(sym_lib_table\r\n\t(version 7)\r\n\t(lib (name \"Ajena\") (type \"KiCad\") (uri \"${KIPRJMOD}/ajena.kicad_sym\") (options \"\") (descr \"previa\"))\r\n)\r\n";
    let updated = update_symbol_table(Some(original)).unwrap();
    assert!(updated.contains("(name \"Ajena\")"));
    assert!(updated.contains("(name \"kiparthub\")"));
    assert!(updated.contains(SYMBOL_URI));
    assert!(updated.contains("\r\n"));
    let updated2 = update_symbol_table(Some(&updated)).unwrap();
    assert_eq!(updated2.matches("(name \"kiparthub\")").count(), 1);
    let fp_table = update_footprint_table(None).unwrap();
    assert!(fp_table.contains("fp_lib_table"));
    assert!(fp_table.contains(FOOTPRINT_URI));
    assert!(update_symbol_table(Some("(fp_lib_table\n)")).is_err());
}

#[test]
fn agents_md_preserves_user_text_and_rejects_broken_markers() {
    let manifest = json!({
        "components": {
            "NE555P": {
                "mpn": "NE555P",
                "manufacturer": "Texas Instruments",
                "lifecycle": "active",
                "provider_label": "Mouser",
                "datasheet_local": "${KIPRJMOD}/datasheets/Texas_Instruments/NE555P.pdf",
                "symbol": "libraries/symbols/KiparThub.kicad_sym",
                "footprint": "libraries/footprints/KiparThub.pretty/NE555P.kicad_mod",
                "model": "libraries/3dmodels/NE555P.step",
                "imported_at": "2026-12-18T00:00:00+00:00",
                "lifecycle_source": "Mouser Search API",
                "lifecycle_verified_at": "2026-12-18T00:00:00+00:00",
                "warnings": ["Estado comercial desconocido"]
            }
        }
    });
    let existing = "# Notas\n\nTexto propio del usuario.\n";
    let updated = update_agents_md(existing, &manifest).unwrap();
    assert!(updated.starts_with("# Notas\n\nTexto propio del usuario.\n"));
    assert_eq!(updated.matches(START_MARKER).count(), 1);
    assert_eq!(updated.matches(END_MARKER).count(), 1);
    assert!(updated.contains("NE555P"));
    assert!(updated.contains("Activo"));
    assert!(updated.contains("Procedimiento para actualizar componentes"));
    validate_markers(&updated).unwrap();

    let updated2 = update_agents_md(&updated, &manifest).unwrap();
    assert_eq!(updated2.matches(START_MARKER).count(), 1);

    let duplicate = format!("{START_MARKER}\na\n{END_MARKER}\n{START_MARKER}\nb\n{END_MARKER}\n");
    assert!(update_agents_md(&duplicate, &manifest).is_err());
    let unclosed = format!("{START_MARKER}\nsin cierre\n");
    assert!(update_agents_md(&unclosed, &manifest).is_err());
    let reversed = format!("{END_MARKER}\nx\n{START_MARKER}\n");
    assert!(update_agents_md(&reversed, &manifest).is_err());
    let custom_suffix = format!("texto\n{START_MARKER}\nviejo\n{END_MARKER}\nfinal propio\n");
    let updated3 = update_agents_md(&custom_suffix, &manifest).unwrap();
    assert!(updated3.ends_with("final propio\n"));
    assert!(updated3.starts_with("texto\n"));

    let legacy = format!("texto\n{LEGACY_START_MARKER}\nviejo\n{LEGACY_END_MARKER}\nfinal\n");
    validate_markers(&legacy).unwrap();
    let migrated = update_agents_md(&legacy, &manifest).unwrap();
    assert!(migrated.contains(START_MARKER));
    assert!(migrated.contains(END_MARKER));
    assert!(!migrated.contains(LEGACY_START_MARKER));
    assert!(migrated.ends_with("final\n"));
}
