use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use kiparthub_core::models::{normalize_mpn_key, Component};
use kiparthub_kicad::agents_md::update_agents_md;
use kiparthub_kicad::footprint_lib::get_models;
use kiparthub_kicad::project::{
    resolve_project_root, FOOTPRINT_LIB_REL, LEGACY_FOOTPRINT_LIB_REL, LEGACY_MANIFEST_REL,
    LEGACY_SYMBOL_LIB_REL, MANIFEST_REL, MODELS_DIR_REL, SYMBOL_LIB_REL,
};
use kiparthub_kicad::sexpr::{parse_sexpr, SExpr};
use kiparthub_kicad::symbol_lib::{extract_symbol_blocks, remove_symbol};
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, Default)]
pub struct ComponentUsage {
    pub schematic: bool,
    pub pcb: bool,
}

#[derive(Debug)]
pub struct ProjectDesignIndex {
    schematics: Vec<SExpr>,
    boards: Vec<SExpr>,
}

#[derive(Debug, Serialize)]
pub struct DeleteReport {
    pub mpn: String,
    pub removed_resources: Vec<String>,
    pub component_removed: bool,
    pub preserved_shared_resources: Vec<String>,
}

pub fn scan_project_design(project: &Path) -> Result<ProjectDesignIndex, String> {
    let root = resolve_project_root(project).map_err(|error| error.to_string())?;
    let mut files = Vec::new();
    collect_design_files(&root, &mut files)?;
    let mut schematics = Vec::new();
    let mut boards = Vec::new();
    for path in files {
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("No se pudo revisar {}: {error}", path.display()))?;
        let tree = parse_sexpr(&text).map_err(|error| {
            format!(
                "No se puede verificar el uso de componentes en {}: {error}",
                path.display()
            )
        })?;
        match path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "kicad_sch" => schematics.push(tree),
            "kicad_pcb" => boards.push(tree),
            _ => {}
        }
    }
    Ok(ProjectDesignIndex { schematics, boards })
}

fn collect_design_files(directory: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(directory)
        .map_err(|error| format!("No se pudo revisar {}: {error}", directory.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("No se pudo revisar una ruta del proyecto: {error}"))?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)
            .map_err(|error| format!("No se pudo inspeccionar {}: {error}", path.display()))?;
        if metadata.file_type().is_symlink() {
            let design_file = path
                .extension()
                .and_then(|extension| extension.to_str())
                .map(|extension| {
                    matches!(
                        extension.to_ascii_lowercase().as_str(),
                        "kicad_sch" | "kicad_pcb"
                    )
                })
                .unwrap_or(false);
            if design_file || path.is_dir() {
                return Err(format!(
                    "No se puede verificar el uso: hay un enlace simbólico en {}.",
                    path.display()
                ));
            }
            continue;
        }
        if metadata.is_dir() {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if matches!(name, ".git" | "target" | "node_modules") {
                continue;
            }
            collect_design_files(&path, out)?;
        } else if metadata.is_file()
            && path
                .extension()
                .and_then(|extension| extension.to_str())
                .map(|extension| {
                    matches!(
                        extension.to_ascii_lowercase().as_str(),
                        "kicad_sch" | "kicad_pcb"
                    )
                })
                .unwrap_or(false)
        {
            out.push(path);
        }
    }
    Ok(())
}

pub fn component_usage(index: &ProjectDesignIndex, component: &Component) -> ComponentUsage {
    let symbol_names = component_names(component, true);
    let footprint_names = component_names(component, false);
    let mpn_names = candidate_names([
        component.mpn.as_str(),
        component.provider_part_number.as_str(),
    ]);
    ComponentUsage {
        schematic: index.schematics.iter().any(|tree| {
            contains_instance(tree, "symbol", Some("lib_id"), &symbol_names, &mpn_names)
        }),
        pcb: index
            .boards
            .iter()
            .any(|tree| contains_instance(tree, "footprint", None, &footprint_names, &mpn_names)),
    }
}

fn component_names(component: &Component, symbol: bool) -> HashSet<String> {
    let primary = if symbol {
        component.symbol_name.as_str()
    } else {
        component.footprint_name.as_str()
    };
    candidate_names([
        primary,
        component.mpn.as_str(),
        component.provider_part_number.as_str(),
    ])
}

fn candidate_names<'a>(values: impl IntoIterator<Item = &'a str>) -> HashSet<String> {
    values
        .into_iter()
        .filter(|value| !value.trim().is_empty())
        .map(normalize_mpn_key)
        .collect()
}

fn matches_name(value: &str, candidates: &HashSet<String>) -> bool {
    let tail = value.rsplit(':').next().unwrap_or(value);
    candidates.contains(&normalize_mpn_key(tail))
}

fn contains_instance(
    tree: &SExpr,
    instance_head: &str,
    id_head: Option<&str>,
    names: &HashSet<String>,
    mpn_names: &HashSet<String>,
) -> bool {
    let Some(items) = tree.as_list() else {
        return false;
    };
    let head = items.first().and_then(SExpr::as_atom).unwrap_or("");
    if head == instance_head {
        let id_match = id_head
            .and_then(|field| list_child_value(items, field))
            .is_some_and(|value| matches_name(value, names));
        let direct_match = id_head.is_none()
            && items
                .get(1)
                .and_then(SExpr::as_atom)
                .is_some_and(|value| matches_name(value, names));
        let is_placed_instance = id_head
            .map(|field| list_child_value(items, field).is_some())
            .unwrap_or(direct_match);
        let mpn_match = is_placed_instance && contains_mpn_property(tree, mpn_names);
        if id_match || direct_match || mpn_match {
            return true;
        }
    }
    items
        .iter()
        .any(|item| contains_instance(item, instance_head, id_head, names, mpn_names))
}

fn list_child_value<'a>(items: &'a [SExpr], head: &str) -> Option<&'a str> {
    items.iter().find_map(|item| {
        let list = item.as_list()?;
        (list.first().and_then(SExpr::as_atom) == Some(head))
            .then(|| list.get(1).and_then(SExpr::as_atom))
            .flatten()
    })
}

fn contains_mpn_property(tree: &SExpr, mpn_names: &HashSet<String>) -> bool {
    let Some(items) = tree.as_list() else {
        return false;
    };
    if items.first().and_then(SExpr::as_atom) == Some("property")
        && items.get(1).and_then(SExpr::as_atom) == Some("MPN")
        && items
            .get(2)
            .and_then(SExpr::as_atom)
            .is_some_and(|value| matches_name(value, mpn_names))
    {
        return true;
    }
    items
        .iter()
        .any(|item| contains_mpn_property(item, mpn_names))
}

pub fn delete_resources(
    project: &Path,
    requested_mpn: &str,
    resources: &[String],
    requested_symbol: &str,
    requested_footprint: &str,
    provider_part_number: &str,
) -> Result<DeleteReport, String> {
    if resources.is_empty() {
        return Err("Selecciona al menos un recurso para eliminar.".to_string());
    }
    let remove_component = resources.iter().any(|resource| resource == "all");
    let selected: HashSet<&str> = if remove_component {
        HashSet::from(["symbol", "footprint", "model3d", "datasheet"])
    } else {
        resources.iter().map(String::as_str).collect()
    };
    if selected
        .iter()
        .any(|resource| !matches!(*resource, "symbol" | "footprint" | "model3d" | "datasheet"))
    {
        return Err("La selección contiene un recurso desconocido.".to_string());
    }

    let root = resolve_project_root(project).map_err(|error| error.to_string())?;
    let design = scan_project_design(&root)?;
    let manifest_path = if root.join(MANIFEST_REL).is_file() {
        root.join(MANIFEST_REL)
    } else {
        root.join(LEGACY_MANIFEST_REL)
    };
    let has_manifest = manifest_path.is_file();
    let mut manifest: Value = if has_manifest {
        let manifest_text =
            fs::read_to_string(&manifest_path).map_err(|error| error.to_string())?;
        serde_json::from_str(&manifest_text)
            .map_err(|error| format!("El manifiesto del proyecto no es válido: {error}"))?
    } else {
        json!({"components": {}})
    };
    if has_manifest && !manifest.get("components").is_some_and(Value::is_object) {
        return Err("El manifiesto no contiene una lista de componentes válida.".to_string());
    }
    let components = manifest
        .get("components")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let normalized_mpn = normalize_mpn_key(requested_mpn);
    let key = components
        .iter()
        .find(|(key, entry)| {
            let entry_mpn = entry.get("mpn").and_then(Value::as_str).unwrap_or(key);
            normalize_mpn_key(entry_mpn) == normalized_mpn
        })
        .map(|(key, _)| key.clone());
    let entry = key
        .as_ref()
        .and_then(|key| components.get(key))
        .cloned()
        .unwrap_or(Value::Null);
    let mut component: Component = serde_json::from_value(entry.clone()).unwrap_or_default();
    if component.mpn.is_empty() || entry.is_null() {
        component.mpn = requested_mpn.to_string();
    }
    if component.provider_part_number.is_empty() {
        component.provider_part_number = provider_part_number.to_string();
    }
    if component.symbol_name.is_empty() {
        component.symbol_name = manifest_ref_name(&entry, "symbol_ref");
    }
    if component.symbol_name.is_empty() {
        component.symbol_name = requested_symbol.to_string();
    }
    if component.footprint_name.is_empty() {
        component.footprint_name = manifest_ref_name(&entry, "footprint_ref");
    }
    if component.footprint_name.is_empty() {
        component.footprint_name = requested_footprint.to_string();
    }
    let usage = component_usage(&design, &component);
    if usage.schematic || usage.pcb {
        let mut places = Vec::new();
        if usage.schematic {
            places.push("esquemático");
        }
        if usage.pcb {
            places.push("PCB");
        }
        return Err(format!(
            "No se puede borrar {}: está en uso en {}.",
            requested_mpn,
            places.join(" y ")
        ));
    }

    let symbol_name = entry
        .get("symbol_ref")
        .and_then(Value::as_str)
        .and_then(|value| value.rsplit(':').next())
        .filter(|value| !value.is_empty())
        .unwrap_or(&component.symbol_name)
        .to_string();
    let symbol_raw = entry.get("symbol").and_then(Value::as_str).unwrap_or("");
    let symbol_path = if symbol_raw.trim().is_empty() && !symbol_name.is_empty() {
        find_symbol_library(&root, &symbol_name)?
    } else {
        resolve_asset_path(
            &root,
            symbol_raw,
            (!symbol_name.is_empty()).then_some(SYMBOL_LIB_REL),
        )?
    };
    let footprint_name = entry
        .get("footprint_ref")
        .and_then(Value::as_str)
        .and_then(|value| value.rsplit(':').next())
        .filter(|value| !value.is_empty())
        .unwrap_or(&component.footprint_name)
        .to_string();
    let footprint_raw = entry.get("footprint").and_then(Value::as_str).unwrap_or("");
    let footprint_path = if footprint_raw.trim().is_empty() && !footprint_name.is_empty() {
        find_footprint_file(&root, &footprint_name)?
    } else {
        let footprint_fallback = (!footprint_name.is_empty())
            .then(|| format!("{FOOTPRINT_LIB_REL}/{footprint_name}.kicad_mod"));
        resolve_asset_path(&root, footprint_raw, footprint_fallback.as_deref())?
    };
    let model_path = find_model_path(&root, &entry, &component)?;
    let datasheet_path = resolve_asset_path(
        &root,
        entry
            .get("datasheet_local")
            .and_then(Value::as_str)
            .unwrap_or(""),
        None,
    )?;

    let mut writes: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();
    let mut deletes = BTreeSet::new();
    let mut preserved_shared_resources = Vec::new();

    if selected.contains("symbol") {
        if let Some(path) = symbol_path.as_ref() {
            let shared = resource_is_shared(
                &root,
                &components,
                key.as_deref(),
                "symbol",
                path,
                Some(&symbol_name),
            )?;
            if shared {
                preserved_shared_resources.push("símbolo compartido".to_string());
            } else {
                let text = fs::read_to_string(path)
                    .map_err(|error| format!("No se pudo leer el símbolo: {error}"))?;
                let (updated, removed) =
                    remove_symbol(&text, &symbol_name).map_err(|error| error.to_string())?;
                if removed {
                    writes.insert(path.clone(), updated.into_bytes());
                }
            }
        }
    }

    if selected.contains("footprint") {
        if let Some(path) = footprint_path.as_ref() {
            let shared = resource_is_shared(
                &root,
                &components,
                key.as_deref(),
                "footprint",
                path,
                Some(&footprint_name),
            )?;
            if shared {
                preserved_shared_resources.push("huella compartida".to_string());
            } else {
                deletes.insert(path.clone());
            }
        }
    }

    if selected.contains("model3d") {
        if let Some(path) = model_path.as_ref() {
            let shared =
                resource_is_shared(&root, &components, key.as_deref(), "model", path, None)?;
            let referenced_elsewhere =
                model_referenced_elsewhere(&root, path, footprint_path.as_deref())?;
            if shared || referenced_elsewhere {
                preserved_shared_resources.push("modelo 3D compartido".to_string());
            } else {
                deletes.insert(path.clone());
            }
            if !selected.contains("footprint") {
                if let Some(footprint) = footprint_path.as_ref() {
                    if resource_is_shared(
                        &root,
                        &components,
                        key.as_deref(),
                        "footprint",
                        footprint,
                        Some(&footprint_name),
                    )? {
                        preserved_shared_resources
                            .push("referencia 3D de huella compartida".to_string());
                    } else if footprint.is_file() {
                        let text = fs::read_to_string(footprint)
                            .map_err(|error| format!("No se pudo leer la huella: {error}"))?;
                        let updated = remove_model_reference(&root, &text, &entry, path)?;
                        if updated != text {
                            writes.insert(footprint.clone(), updated.into_bytes());
                        }
                    }
                }
            }
        }
    }

    if selected.contains("datasheet") {
        if let Some(path) = datasheet_path.as_ref() {
            let shared = resource_is_shared(
                &root,
                &components,
                key.as_deref(),
                "datasheet_local",
                path,
                None,
            )?;
            if shared {
                preserved_shared_resources.push("datasheet compartido".to_string());
            } else {
                deletes.insert(path.clone());
            }
        }
    }

    if let Some(key) = key.as_deref() {
        if remove_component {
            manifest
                .get_mut("components")
                .and_then(Value::as_object_mut)
                .and_then(|components| components.remove(key));
        } else if let Some(entry) = manifest
            .get_mut("components")
            .and_then(Value::as_object_mut)
            .and_then(|components| components.get_mut(key))
            .and_then(Value::as_object_mut)
        {
            for resource in &selected {
                match *resource {
                    "symbol" => {
                        entry.insert("symbol".to_string(), Value::String(String::new()));
                        entry.insert("symbol_ref".to_string(), Value::String(String::new()));
                    }
                    "footprint" => {
                        entry.insert("footprint".to_string(), Value::String(String::new()));
                        entry.insert("footprint_ref".to_string(), Value::String(String::new()));
                    }
                    "model3d" => {
                        entry.insert("model".to_string(), Value::String(String::new()));
                        entry.insert("model_checks".to_string(), json!([]));
                    }
                    "datasheet" => {
                        entry.insert("datasheet_local".to_string(), Value::String(String::new()));
                    }
                    _ => {}
                }
            }
        }
    }
    if has_manifest && key.is_some() {
        manifest["updated_at"] = Value::String(chrono::Utc::now().to_rfc3339());
        let updated_manifest = format!(
            "{}\n",
            serde_json::to_string_pretty(&manifest).map_err(|error| error.to_string())?
        );
        let agents_path = root.join("AGENTS.md");
        let agents_text = if agents_path.is_file() {
            fs::read_to_string(&agents_path).map_err(|error| error.to_string())?
        } else {
            String::new()
        };
        let updated_agents =
            update_agents_md(&agents_text, &manifest).map_err(|error| error.to_string())?;
        writes.insert(manifest_path.clone(), updated_manifest.into_bytes());
        writes.insert(agents_path.clone(), updated_agents.into_bytes());
    }

    for path in writes.keys().chain(deletes.iter()) {
        create_backup(path)?;
    }
    for (path, content) in writes {
        write_atomic(&path, &content)?;
    }
    for path in &deletes {
        fs::remove_file(path)
            .map_err(|error| format!("No se pudo eliminar {}: {error}", path.display()))?;
    }

    Ok(DeleteReport {
        mpn: requested_mpn.to_string(),
        removed_resources: if remove_component {
            vec!["componente".to_string()]
        } else {
            selected
                .iter()
                .map(|resource| resource_label(resource).to_string())
                .collect()
        },
        component_removed: remove_component,
        preserved_shared_resources,
    })
}

fn model_referenced_elsewhere(
    root: &Path,
    target: &Path,
    own_footprint: Option<&Path>,
) -> Result<bool, String> {
    let base = root.join("libraries/footprints");
    let mut files = Vec::new();
    collect_footprint_files(&base, &mut files)?;
    for footprint in files {
        if own_footprint == Some(footprint.as_path()) {
            continue;
        }
        let text = fs::read_to_string(&footprint)
            .map_err(|error| format!("No se pudo inspeccionar {}: {error}", footprint.display()))?;
        for model in get_models(&text).map_err(|error| {
            format!(
                "No se pudieron verificar los modelos en {}: {error}",
                footprint.display()
            )
        })? {
            let normalized = model.path.replace('\\', "/");
            let relative = normalized
                .strip_prefix("${KIPRJMOD}/")
                .unwrap_or(&normalized);
            let candidate = Path::new(relative);
            if candidate.is_absolute()
                || candidate
                    .components()
                    .any(|part| matches!(part, std::path::Component::ParentDir))
            {
                return Err(format!(
                    "No se puede verificar la referencia 3D insegura de {}.",
                    footprint.display()
                ));
            }
            if fs::canonicalize(root.join(candidate))
                .map_err(|error| format!("No se pudo verificar el modelo 3D: {error}"))?
                == target
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn collect_footprint_files(directory: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let metadata = match fs::symlink_metadata(directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "No se pudo inspeccionar {}: {error}",
                directory.display()
            ))
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!(
            "No se puede verificar la biblioteca de huellas: {}",
            directory.display()
        ));
    }
    for item in fs::read_dir(directory).map_err(|error| error.to_string())? {
        let path = item.map_err(|error| error.to_string())?.path();
        let metadata = fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if metadata.file_type().is_symlink() {
            return Err(format!(
                "No se puede verificar una huella enlazada: {}",
                path.display()
            ));
        }
        if metadata.is_dir() {
            collect_footprint_files(&path, out)?;
        } else if metadata.is_file()
            && path.extension().and_then(|value| value.to_str()) == Some("kicad_mod")
        {
            out.push(path);
        }
    }
    Ok(())
}

fn find_symbol_library(root: &Path, symbol_name: &str) -> Result<Option<PathBuf>, String> {
    let mut candidates =
        BTreeSet::from([root.join(SYMBOL_LIB_REL), root.join(LEGACY_SYMBOL_LIB_REL)]);
    for directory in [root.to_path_buf(), root.join("libraries/symbols")] {
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("No se pudieron revisar símbolos locales: {error}")),
        };
        for item in entries {
            let path = item.map_err(|error| error.to_string())?.path();
            if path
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value.eq_ignore_ascii_case("kicad_sym"))
            {
                candidates.insert(path);
            }
        }
    }
    let mut matches = Vec::new();
    for path in candidates {
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(format!(
                    "No se pudo inspeccionar {}: {error}",
                    path.display()
                ))
            }
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            continue;
        }
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("No se pudo leer {}: {error}", path.display()))?;
        let blocks = extract_symbol_blocks(&text)
            .map_err(|error| format!("No se pudo revisar {}: {error}", path.display()))?;
        if blocks.iter().any(|(name, _)| name == symbol_name) {
            let canonical = fs::canonicalize(&path).map_err(|error| error.to_string())?;
            if !canonical.starts_with(root) {
                return Err(format!(
                    "La biblioteca sale del proyecto: {}",
                    path.display()
                ));
            }
            matches.push(canonical);
        }
    }
    matches.sort();
    matches.dedup();
    match matches.as_slice() {
        [] => Ok(None),
        [path] => Ok(Some(path.clone())),
        _ => Err(format!("El símbolo «{symbol_name}» aparece en varias bibliotecas locales; no se puede elegir un archivo seguro.")),
    }
}

fn find_footprint_file(root: &Path, footprint_name: &str) -> Result<Option<PathBuf>, String> {
    let mut files = Vec::new();
    collect_footprint_files(&root.join("libraries/footprints"), &mut files)?;
    files.push(
        root.join(LEGACY_FOOTPRINT_LIB_REL)
            .join(format!("{footprint_name}.kicad_mod")),
    );
    let mut matches = Vec::new();
    for path in files {
        if path
            .file_stem()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.eq_ignore_ascii_case(footprint_name))
        {
            if let Some(resolved) = resolve_asset_path(
                root,
                &path.strip_prefix(root).unwrap_or(&path).to_string_lossy(),
                None,
            )? {
                matches.push(resolved);
            }
        }
    }
    matches.sort();
    matches.dedup();
    match matches.as_slice() {
        [] => Ok(None),
        [path] => Ok(Some(path.clone())),
        _ => Err(format!("La huella «{footprint_name}» aparece en varias bibliotecas locales; no se puede elegir un archivo seguro.")),
    }
}

fn resource_label(resource: &str) -> &'static str {
    match resource {
        "symbol" => "símbolo",
        "footprint" => "huella",
        "model3d" => "modelo 3D",
        "datasheet" => "datasheet",
        _ => "recurso",
    }
}

fn manifest_ref_name(entry: &Value, field: &str) -> String {
    entry
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or("")
        .rsplit(':')
        .next()
        .unwrap_or("")
        .to_string()
}

fn resolve_asset_path(
    root: &Path,
    raw: &str,
    fallback: Option<&str>,
) -> Result<Option<PathBuf>, String> {
    let raw = if raw.trim().is_empty() {
        fallback.unwrap_or("")
    } else {
        raw.trim()
    };
    if raw.is_empty() {
        return Ok(None);
    }
    let relative = raw.strip_prefix("${KIPRJMOD}/").unwrap_or(raw);
    let relative_path = Path::new(relative);
    if relative_path.is_absolute()
        || relative_path
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir))
    {
        return Err(format!("Ruta de recurso insegura en el manifiesto: {raw}"));
    }
    let candidate = root.join(relative_path);
    let metadata = match fs::symlink_metadata(&candidate) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "No se pudo inspeccionar {}: {error}",
                candidate.display()
            ))
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!(
            "El recurso no es un archivo regular seguro: {}",
            candidate.display()
        ));
    }
    let canonical = fs::canonicalize(&candidate).map_err(|error| error.to_string())?;
    if !canonical.starts_with(root) {
        return Err(format!(
            "El recurso sale de la carpeta del proyecto: {}",
            candidate.display()
        ));
    }
    Ok(Some(canonical))
}

fn find_model_path(
    root: &Path,
    entry: &Value,
    component: &Component,
) -> Result<Option<PathBuf>, String> {
    if let Some(path) = resolve_asset_path(
        root,
        entry.get("model").and_then(Value::as_str).unwrap_or(""),
        None,
    )? {
        return Ok(Some(path));
    }
    let models = root.join(MODELS_DIR_REL);
    if !models.is_dir() {
        return Ok(None);
    }
    let wanted = normalize_mpn_key(&component.mpn);
    for item in fs::read_dir(&models).map_err(|error| error.to_string())? {
        let path = item.map_err(|error| error.to_string())?.path();
        if path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(|extension| {
                matches!(
                    extension.to_ascii_lowercase().as_str(),
                    "step" | "stp" | "wrl"
                )
            })
            .unwrap_or(false)
            && path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| normalize_mpn_key(stem) == wanted)
        {
            return resolve_asset_path(
                root,
                &path.strip_prefix(root).unwrap_or(&path).to_string_lossy(),
                None,
            );
        }
    }
    Ok(None)
}

fn resource_is_shared(
    root: &Path,
    components: &serde_json::Map<String, Value>,
    current_key: Option<&str>,
    field: &str,
    target: &Path,
    name: Option<&str>,
) -> Result<bool, String> {
    for (key, entry) in components {
        if current_key == Some(key.as_str()) {
            continue;
        }
        if let Some(name) = name {
            let field_name = if field == "symbol" {
                "symbol_ref"
            } else {
                "footprint_ref"
            };
            if entry
                .get(field_name)
                .and_then(Value::as_str)
                .and_then(|value| value.rsplit(':').next())
                .is_some_and(|value| normalize_mpn_key(value) == normalize_mpn_key(name))
            {
                let fallback = match field {
                    "symbol" => Some(SYMBOL_LIB_REL.to_string()),
                    "footprint" => Some(format!("{FOOTPRINT_LIB_REL}/{name}.kicad_mod")),
                    _ => None,
                };
                let other = resolve_asset_path(
                    root,
                    entry.get(field).and_then(Value::as_str).unwrap_or(""),
                    fallback.as_deref(),
                )?;
                if other.as_deref() == Some(target) {
                    return Ok(true);
                }
            }
        } else if let Some(other) = resolve_asset_path(
            root,
            entry.get(field).and_then(Value::as_str).unwrap_or(""),
            None,
        )? {
            if other == target {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn remove_model_reference(
    root: &Path,
    text: &str,
    entry: &Value,
    model_path: &Path,
) -> Result<String, String> {
    let models = get_models(text).map_err(|error| error.to_string())?;
    let mut ranges: Vec<(usize, usize)> = models
        .into_iter()
        .filter(|model| {
            let normalized = model.path.replace('\\', "/");
            let manifest_model = entry
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("")
                .replace('\\', "/");
            if !manifest_model.is_empty() && normalized == manifest_model {
                return true;
            }
            let relative = normalized
                .strip_prefix("${KIPRJMOD}/")
                .unwrap_or(&normalized);
            let candidate = Path::new(relative);
            if candidate.is_absolute()
                || candidate
                    .components()
                    .any(|part| matches!(part, std::path::Component::ParentDir))
            {
                return false;
            }
            fs::canonicalize(root.join(candidate)).ok().as_deref() == Some(model_path)
        })
        .map(|model| (model.block_start, model.block_end))
        .collect();
    ranges.sort_by_key(|range| std::cmp::Reverse(range.0));
    let mut updated = text.to_string();
    for (start, end) in ranges {
        let mut start = start;
        while start > 0 && matches!(updated.as_bytes()[start - 1], b' ' | b'\t') {
            start -= 1;
        }
        if start > 0 && updated.as_bytes()[start - 1] == b'\n' {
            start -= 1;
        }
        updated.replace_range(start..end, "");
    }
    Ok(updated)
}

fn create_backup(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Ok(());
    }
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("archivo");
    let mut backup = path.with_file_name(format!("{name}.kiparthub.bak"));
    let mut index = 1;
    while backup.exists() {
        backup = path.with_file_name(format!("{name}.kiparthub.{index}.bak"));
        index += 1;
    }
    fs::copy(path, &backup).map_err(|error| {
        format!(
            "No se pudo crear copia de seguridad de {}: {error}",
            path.display()
        )
    })?;
    Ok(())
}

fn write_atomic(path: &Path, content: &[u8]) -> Result<(), String> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("archivo");
    let tmp = path.with_file_name(format!("{name}.kiparthub.tmp"));
    fs::write(&tmp, content)
        .map_err(|error| format!("No se pudo preparar {}: {error}", path.display()))?;
    fs::rename(&tmp, path).map_err(|error| {
        let _ = fs::remove_file(&tmp);
        format!("No se pudo actualizar {}: {error}", path.display())
    })?;
    Ok(())
}
