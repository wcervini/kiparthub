//! Creación de un proyecto KiCad en blanco con sus archivos base y la
//! biblioteca local de KiparThub asociada mediante `${KIPRJMOD}`.

use std::fs;
use std::path::{Path, PathBuf};

use kiparthub_core::models::now_iso;
use kiparthub_core::{KiparThubError, Result};
use serde_json::json;

use crate::agents_md::write_agents_md;
use crate::lib_tables::{update_footprint_table, update_symbol_table};
use crate::project::{
    project_info, ProjectInfo, FOOTPRINT_LIB_REL, FP_TABLE, MANIFEST_REL, MODELS_DIR_REL,
    SYMBOL_LIB_REL, SYM_TABLE,
};
use crate::symbol_lib::{new_empty_library, write_library_file};

const MAX_PROJECT_NAME_CHARS: usize = 100;

fn new_uuid_v4() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes)
        .map_err(|e| KiparThubError::project(format!("No se pudo generar un UUID: {e}")))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

/// Valida y normaliza el nombre de un proyecto nuevo. Se rechazan rutas,
/// caracteres no permitidos y nombres reservados para evitar ambigüedades.
pub fn validate_project_name(raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(KiparThubError::validation(
            "El nombre del proyecto es obligatorio.",
        ));
    }
    if name.chars().count() > MAX_PROJECT_NAME_CHARS {
        return Err(KiparThubError::validation(format!(
            "El nombre del proyecto no puede superar {MAX_PROJECT_NAME_CHARS} caracteres."
        )));
    }
    if name == "." || name == ".." || name.starts_with('.') || name.ends_with('.') {
        return Err(KiparThubError::validation(
            "El nombre del proyecto no puede empezar ni terminar por punto.",
        ));
    }
    if name.chars().any(|c| {
        c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    }) {
        return Err(KiparThubError::validation(
            "El nombre del proyecto contiene caracteres no permitidos (/, \\, :, *, ?, \", <, > o |).",
        ));
    }
    let upper = name.to_uppercase();
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if reserved.contains(&upper.as_str()) {
        return Err(KiparThubError::validation(format!(
            "El nombre «{name}» está reservado por el sistema; elige otro."
        )));
    }
    Ok(name.to_string())
}

fn kicad_pro_json(name: &str) -> Result<String> {
    let value = json!({
        "board": { "design_settings": {} },
        "boards": [],
        "cvpcb": {},
        "libraries": {
            "pinned_footprint_libs": [],
            "pinned_symbol_libs": []
        },
        "meta": {
            "filename": format!("{name}.kicad_pro"),
            "version": 3
        },
        "net_settings": {},
        "pcbnew": {},
        "schematic": {},
        "sheets": [],
        "text_variables": {}
    });
    let mut text = serde_json::to_string_pretty(&value)
        .map_err(|e| KiparThubError::project(format!("No se pudo generar el proyecto: {e}")))?;
    text.push('\n');
    Ok(text)
}

fn kicad_sch_blank(root_uuid: &str) -> String {
    format!(
        "(kicad_sch\n\t(version 20260306)\n\t(generator \"eeschema\")\n\t(generator_version \"10.0\")\n\t(uuid \"{root_uuid}\")\n\t(paper \"A4\")\n\t(lib_symbols)\n\t(sheet_instances\n\t\t(path \"/\"\n\t\t\t(page \"1\")\n\t\t)\n\t)\n)\n"
    )
}

fn kicad_pcb_blank() -> String {
    [
        "(kicad_pcb",
        "\t(version 20260206)",
        "\t(generator \"pcbnew\")",
        "\t(generator_version \"10.0\")",
        "\t(general",
        "\t\t(thickness 1.6)",
        "\t\t(legacy_teardrops no)",
        "\t)",
        "\t(paper \"A4\")",
        "\t(layers",
        "\t\t(0 \"F.Cu\" signal)",
        "\t\t(2 \"B.Cu\" signal)",
        "\t\t(9 \"F.Adhes\" user \"F.Adhesive\")",
        "\t\t(11 \"B.Adhes\" user \"B.Adhesive\")",
        "\t\t(13 \"F.Paste\" user)",
        "\t\t(15 \"B.Paste\" user)",
        "\t\t(5 \"F.SilkS\" user \"F.Silkscreen\")",
        "\t\t(7 \"B.SilkS\" user \"B.Silkscreen\")",
        "\t\t(1 \"F.Mask\" user)",
        "\t\t(3 \"B.Mask\" user)",
        "\t\t(17 \"Dwgs.User\" user \"User.Drawings\")",
        "\t\t(19 \"Cmts.User\" user \"User.Comments\")",
        "\t\t(21 \"Eco1.User\" user \"User.Eco1\")",
        "\t\t(23 \"Eco2.User\" user \"User.Eco2\")",
        "\t\t(25 \"Edge.Cuts\" user)",
        "\t\t(27 \"Margin\" user)",
        "\t\t(31 \"F.CrtYd\" user \"F.Courtyard\")",
        "\t\t(29 \"B.CrtYd\" user \"B.Courtyard\")",
        "\t\t(35 \"F.Fab\" user)",
        "\t\t(33 \"B.Fab\" user)",
        "\t\t(39 \"User.1\" user)",
        "\t\t(41 \"User.2\" user)",
        "\t\t(43 \"User.3\" user)",
        "\t\t(45 \"User.4\" user)",
        "\t)",
        "\t(setup",
        "\t\t(pad_to_mask_clearance 0)",
        "\t)",
        "\t(embedded_fonts no)",
        ")",
        "",
    ]
    .join("\n")
}

fn write_text(path: &Path, content: &str) -> Result<()> {
    fs::write(path, content).map_err(|e| {
        KiparThubError::project(format!("No se pudo escribir {}: {e}", path.display()))
    })
}

fn build_blank_project(root: &Path, name: &str) -> Result<()> {
    let dirs = [
        root.join("libraries").join("symbols"),
        root.join(FOOTPRINT_LIB_REL),
        root.join(MODELS_DIR_REL),
        root.join("datasheets"),
        root.join(".kiparthub"),
    ];
    for dir in &dirs {
        fs::create_dir_all(dir).map_err(|e| {
            KiparThubError::project(format!(
                "No se pudo crear la carpeta {}: {e}",
                dir.display()
            ))
        })?;
    }

    write_text(
        &root.join(format!("{name}.kicad_pro")),
        &kicad_pro_json(name)?,
    )?;
    write_text(
        &root.join(format!("{name}.kicad_sch")),
        &kicad_sch_blank(&new_uuid_v4()?),
    )?;
    write_text(&root.join(format!("{name}.kicad_pcb")), &kicad_pcb_blank())?;

    let sym_table = update_symbol_table(None)?;
    write_text(&root.join(SYM_TABLE), &sym_table)?;
    let fp_table = update_footprint_table(None)?;
    write_text(&root.join(FP_TABLE), &fp_table)?;

    write_library_file(&root.join(SYMBOL_LIB_REL), &new_empty_library())?;
    // La carpeta .pretty ya se creó vacía; se asegura por si cambia el orden.
    fs::create_dir_all(root.join(FOOTPRINT_LIB_REL))?;

    let manifest = json!({
        "version": 1,
        "components": {},
        "updated_at": now_iso()
    });
    let mut manifest_text = serde_json::to_string_pretty(&manifest)
        .map_err(|e| KiparThubError::project(format!("No se pudo generar el manifiesto: {e}")))?;
    manifest_text.push('\n');
    write_text(&root.join(MANIFEST_REL), &manifest_text)?;

    let initial_agents =
        format!("# {name}\n\nProyecto KiCad en blanco creado con KiparThub Desktop.\n");
    write_text(&root.join("AGENTS.md"), &initial_agents)?;
    write_agents_md(root, &manifest)?;
    Ok(())
}

/// Crea una carpeta de proyecto KiCad en blanco dentro de `parent`.
///
/// Incluye `.kicad_pro`, `.kicad_sch`, `.kicad_pcb`, `sym-lib-table`,
/// `fp-lib-table`, biblioteca local de símbolos/huellas/3D, manifiesto y
/// `AGENTS.md`. No sobrescribe carpetas existentes.
pub fn create_blank_project(parent: &Path, name: &str) -> Result<ProjectInfo> {
    let name = validate_project_name(name)?;
    if !parent.exists() {
        return Err(KiparThubError::project(format!(
            "La carpeta destino no existe: {}",
            parent.display()
        )));
    }
    if !parent.is_dir() {
        return Err(KiparThubError::project(format!(
            "La ruta destino no es una carpeta: {}",
            parent.display()
        )));
    }
    let parent: PathBuf = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
    let root = parent.join(&name);
    if root.exists() {
        return Err(KiparThubError::project(format!(
            "Ya existe una carpeta o archivo con el nombre «{name}» en {}.",
            parent.display()
        )));
    }
    fs::create_dir(&root).map_err(|e| {
        KiparThubError::project(format!(
            "No se pudo crear la carpeta del proyecto {}: {e}",
            root.display()
        ))
    })?;
    if let Err(error) = build_blank_project(&root, &name) {
        // La carpeta se acaba de crear en exclusiva; se limpia si falla a medias.
        let _ = fs::remove_dir_all(&root);
        return Err(error);
    }
    project_info(&root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_blank_project_with_kicad_files_and_local_library() {
        let tmp = tempfile::tempdir().unwrap();
        let info = create_blank_project(tmp.path(), "  Mi Proyecto  ").unwrap();
        assert_eq!(info.name, "Mi Proyecto");
        assert!(info.is_kicad_project);
        assert_eq!(info.kicad_pro, "Mi Proyecto.kicad_pro");
        assert_eq!(info.kicad_sch, vec!["Mi Proyecto.kicad_sch".to_string()]);
        assert_eq!(info.kicad_pcb, vec!["Mi Proyecto.kicad_pcb".to_string()]);
        assert!(info.has_sym_table && info.has_fp_table);
        assert!(info.has_agents_md && info.has_manifest);
        assert!(info.symbol_library_exists);
        assert!(info.footprint_library_exists);
        assert!(info.models_dir_exists);
        assert!(info.datasheets_dir_exists);

        let root = PathBuf::from(&info.path);
        let pro = fs::read_to_string(root.join("Mi Proyecto.kicad_pro")).unwrap();
        assert!(pro.contains("\"filename\": \"Mi Proyecto.kicad_pro\""));
        let sch = fs::read_to_string(root.join("Mi Proyecto.kicad_sch")).unwrap();
        assert!(sch.starts_with("(kicad_sch"));
        assert!(sch.contains("(lib_symbols)"));
        assert!(sch.contains("(sheet_instances"));
        let pcb = fs::read_to_string(root.join("Mi Proyecto.kicad_pcb")).unwrap();
        assert!(pcb.starts_with("(kicad_pcb"));
        assert!(pcb.contains("(layers"));

        let sym_table = fs::read_to_string(root.join(SYM_TABLE)).unwrap();
        assert!(sym_table.contains("(name \"kiparthub\")"));
        assert!(sym_table.contains("${KIPRJMOD}/libraries/symbols/KiparThub.kicad_sym"));
        let fp_table = fs::read_to_string(root.join(FP_TABLE)).unwrap();
        assert!(fp_table.contains("(name \"kiparthub\")"));
        assert!(fp_table.contains("${KIPRJMOD}/libraries/footprints/KiparThub.pretty"));

        let symbols = fs::read_to_string(root.join(SYMBOL_LIB_REL)).unwrap();
        assert!(symbols.starts_with("(kicad_symbol_lib"));
        let manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(root.join(MANIFEST_REL)).unwrap()).unwrap();
        assert_eq!(manifest["components"], serde_json::json!({}));
        let agents = fs::read_to_string(root.join("AGENTS.md")).unwrap();
        assert!(agents.contains("<!-- KIPARTHUB-PLUGIN:START -->"));
        assert!(agents.contains("<!-- KIPARTHUB-PLUGIN:END -->"));
    }

    #[test]
    fn refuses_existing_folder_and_invalid_names() {
        let tmp = tempfile::tempdir().unwrap();
        let existing = tmp.path().join("Existente");
        fs::create_dir(&existing).unwrap();
        fs::write(existing.join("nota.txt"), "no tocar").unwrap();
        let err = create_blank_project(tmp.path(), "Existente").unwrap_err();
        assert!(err.to_string().contains("Ya existe"));
        assert_eq!(
            fs::read_to_string(existing.join("nota.txt")).unwrap(),
            "no tocar"
        );
        for bad in [
            "", "   ", "../malo", "a/b", "a\\b", ".oculto", "malo.", "CON", "a:b",
        ] {
            assert!(
                create_blank_project(tmp.path(), bad).is_err(),
                "debía rechazar {bad:?}"
            );
        }
        assert!(!tmp.path().join("malo").exists());
    }

    #[test]
    fn missing_parent_is_reported() {
        let tmp = tempfile::tempdir().unwrap();
        let missing = tmp.path().join("no-existe");
        let err = create_blank_project(&missing, "Proyecto").unwrap_err();
        assert!(err.to_string().contains("no existe"));
    }
}
