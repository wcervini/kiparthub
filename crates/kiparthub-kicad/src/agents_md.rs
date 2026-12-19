use std::fs;
use std::path::{Path, PathBuf};

use kiparthub_core::lifecycle::status_label;
use kiparthub_core::models::LifecycleStatus;
use kiparthub_core::{KiparThubError, Result};
use serde_json::Value;

pub const START_MARKER: &str = "<!-- KIPARTHUB-PLUGIN:START -->";
pub const END_MARKER: &str = "<!-- KIPARTHUB-PLUGIN:END -->";
pub const LEGACY_START_MARKER: &str = "<!-- TECNOKEY-PLUGIN:START -->";
pub const LEGACY_END_MARKER: &str = "<!-- TECNOKEY-PLUGIN:END -->";

fn markdown_cell(value: Option<&Value>) -> String {
    let text = match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    let cleaned = text.replace(['\r', '\n'], " ").replace('|', "\\|");
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "—".to_string()
    } else {
        trimmed.to_string()
    }
}

fn str_field(entry: &Value, key: &str) -> String {
    entry
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn text_field(entry: &Value, key: &str) -> String {
    match entry.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// Genera el bloque gestionado a partir del manifiesto del proyecto.
pub fn render_managed_section(manifest: &Value) -> String {
    let components = manifest
        .get("components")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut lines: Vec<String> = vec![
        START_MARKER.to_string(),
        "## Componentes y bibliotecas gestionadas por KiparThub".to_string(),
        String::new(),
        "> Sección gestionada automáticamente por KiparThub Desktop.".to_string(),
        "> No editar manualmente entre los marcadores; la aplicación la regenera.".to_string(),
        "> No contiene credenciales ni claves de API.".to_string(),
        String::new(),
        "### Descripción del proyecto".to_string(),
        String::new(),
        "- Proyecto KiCad con componentes importados y bibliotecas locales gestionadas por KiparThub Desktop.".to_string(),
        "- El esquemático y la placa no se modifican automáticamente; KiparThub mantiene símbolos, huellas, modelos 3D, datasheets, tablas de bibliotecas y este catálogo.".to_string(),
        String::new(),
        "### Estructura del proyecto".to_string(),
        String::new(),
        "- `libraries/symbols/KiparThub.kicad_sym`: biblioteca de símbolos del proyecto.".to_string(),
        "- `libraries/footprints/KiparThub.pretty/`: huellas KiCad del proyecto.".to_string(),
        "- `libraries/3dmodels/`: modelos STEP/VRML.".to_string(),
        "- `datasheets/<Fabricante>/<Referencia>.pdf`: datasheets PDF.".to_string(),
        "- `.kiparthub/manifest.json`: inventario y trazabilidad de componentes importados.".to_string(),
        String::new(),
        "### Convenciones de nombres".to_string(),
        String::new(),
        "- Los símbolos y huellas gestionados usan como nombre base la referencia del fabricante (MPN) saneada.".to_string(),
        "- Las bibliotecas se registran con el apodo `kiparthub` en `sym-lib-table` y `fp-lib-table`.".to_string(),
        "- Todas las rutas de proyecto usan `${KIPRJMOD}` para que el proyecto sea trasladable.".to_string(),
        "- Los datasheets se guardan como PDF en `datasheets/<Fabricante>/<Referencia>.pdf`.".to_string(),
        "- Los modelos 3D se guardan en `libraries/3dmodels/` y se enlazan desde la huella con `${KIPRJMOD}`.".to_string(),
        String::new(),
        "### Fuentes y licencias".to_string(),
        String::new(),
        "- Datos comerciales y de ciclo de vida: API de búsqueda de Mouser (cuando hay clave configurada).".to_string(),
        "- Símbolos, huellas y modelos 3D: archivos KiCad proporcionados por Component Search Engine / SamacSys u otra fuente autorizada indicada en el manifiesto.".to_string(),
        "- Solo se importan recursos cuando su licencia lo permite; la nota de licencia de cada componente queda en el manifiesto.".to_string(),
        "- Las credenciales se guardan fuera del proyecto (variables de entorno, gestor de credenciales o configuración de usuario).".to_string(),
        String::new(),
        "### Instrucciones para agentes".to_string(),
        String::new(),
        "- Antes de modificar archivos de KiCad, revisa `.kiparthub/manifest.json` y esta sección.".to_string(),
        "- Para añadir o actualizar componentes usa KiparThub Desktop o la CLI (`kiparthub import`, `kiparthub import-file`) en lugar de editar a mano las bibliotecas.".to_string(),
        "- No elimines entradas ajenas de `sym-lib-table`, `fp-lib-table` ni el contenido de `AGENTS.md` fuera de los marcadores de KiparThub.".to_string(),
        "- No escribas claves de API, tokens ni credenciales en archivos del proyecto.".to_string(),
        "- Conserva las rutas relativas `${KIPRJMOD}`; no las sustituyas por rutas absolutas.".to_string(),
        "- Valida cualquier cambio con `kicad-cli` (por ejemplo `kicad-cli sym export svg` y `kicad-cli fp export svg`) antes de dar por buena una biblioteca.".to_string(),
        String::new(),
        "### Restricciones al modificar archivos KiCad".to_string(),
        String::new(),
        "- No edites `sym-lib-table` ni `fp-lib-table` con reescrituras completas: preserva las entradas existentes.".to_string(),
        "- No cambies la escala, rotación o desplazamiento de un modelo 3D sin comprobarlo en el visor 3D de KiCad.".to_string(),
        "- No sustituyas un datasheet válido por otro duplicado; reutiliza el existente.".to_string(),
        "- Si falta un modelo 3D, la huella puede importarse con advertencia; no inventes modelos aproximados como si fueran oficiales.".to_string(),
        "- No modifiques automáticamente el esquemático ni la placa del proyecto.".to_string(),
        String::new(),
        "### Procedimiento para actualizar componentes".to_string(),
        String::new(),
        "- Reimporta el componente con KiparThub Desktop o `kiparthub import-file`/`kiparthub import`: se actualiza la entrada existente sin duplicar símbolos, huellas, tablas ni secciones.".to_string(),
        "- Si un datasheet falla, se conserva su URL original en el manifiesto para reintentar más adelante.".to_string(),
        "- Antes de sustituir un componente por una alternativa, verifica compatibilidad eléctrica y mecánica en la hoja de datos; KiparThub no certifica sustituciones directas.".to_string(),
        String::new(),
        "### Catálogo de componentes importados".to_string(),
        String::new(),
    ];

    let mut entries: Vec<&Value> = components.values().collect();
    entries.sort_by(|a, b| {
        let key_a = (str_field(a, "mpn"), str_field(a, "manufacturer"));
        let key_b = (str_field(b, "mpn"), str_field(b, "manufacturer"));
        key_a.cmp(&key_b)
    });

    if entries.is_empty() {
        lines.push("_Todavía no hay componentes importados._".to_string());
    } else {
        lines.push("| Referencia | Fabricante | Estado | Proveedor | Datasheet | Símbolo | Huella | Modelo 3D | Importado |".to_string());
        lines.push("| --- | --- | --- | --- | --- | --- | --- | --- | --- |".to_string());
        for entry in &entries {
            let lifecycle = LifecycleStatus::from_str_lossy(&str_field(entry, "lifecycle"));
            let label = status_label(lifecycle);
            let ds_raw = if !str_field(entry, "datasheet_local").is_empty() {
                Some(Value::String(str_field(entry, "datasheet_local")))
            } else if !str_field(entry, "datasheet_url").is_empty() {
                Some(Value::String(str_field(entry, "datasheet_url")))
            } else {
                None
            };
            let ds_cell = markdown_cell(ds_raw.as_ref());
            let row = [
                markdown_cell(entry.get("mpn")),
                markdown_cell(entry.get("manufacturer")),
                markdown_cell(Some(&Value::String(label))),
                markdown_cell(
                    entry
                        .get("provider_label")
                        .filter(|v| v.as_str().map(|s| !s.is_empty()).unwrap_or(false))
                        .or_else(|| entry.get("provider")),
                ),
                ds_cell,
                if !str_field(entry, "symbol").is_empty() {
                    "sí".to_string()
                } else {
                    "no".to_string()
                },
                if !str_field(entry, "footprint").is_empty() {
                    "sí".to_string()
                } else {
                    "no".to_string()
                },
                if !str_field(entry, "model").is_empty() {
                    "sí".to_string()
                } else {
                    "no".to_string()
                },
                markdown_cell(entry.get("imported_at")),
            ];
            lines.push(format!("| {} |", row.join(" | ")));
        }
        lines.push(String::new());
        lines.push("#### Detalle de fuentes, datasheets y modelos 3D".to_string());
        lines.push(String::new());
        for entry in &entries {
            lines.push(format!(
                "- **{}** ({}):",
                markdown_cell(entry.get("mpn")),
                markdown_cell(entry.get("manufacturer"))
            ));
            if !str_field(entry, "description").is_empty() {
                lines.push(format!(
                    "  - Descripción: {}",
                    markdown_cell(entry.get("description"))
                ));
            }
            if !str_field(entry, "purchase_url").is_empty() {
                lines.push(format!("  - Compra: {}", str_field(entry, "purchase_url")));
            }
            if !str_field(entry, "datasheet_url").is_empty() {
                lines.push(format!(
                    "  - Datasheet original: {}",
                    str_field(entry, "datasheet_url")
                ));
            }
            if !str_field(entry, "datasheet_local").is_empty() {
                lines.push(format!(
                    "  - Datasheet local: `{}`",
                    str_field(entry, "datasheet_local")
                ));
            }
            if !str_field(entry, "symbol").is_empty() {
                lines.push(format!("  - Símbolo: `{}`", str_field(entry, "symbol")));
            }
            if !str_field(entry, "footprint").is_empty() {
                lines.push(format!("  - Huella: `{}`", str_field(entry, "footprint")));
            }
            if !str_field(entry, "model").is_empty() {
                lines.push(format!("  - Modelo 3D: `{}`", str_field(entry, "model")));
                if let Some(checks) = entry.get("model_checks").and_then(Value::as_array) {
                    for check in checks {
                        lines.push(format!("    - {}", markdown_cell(Some(check))));
                    }
                }
            }
            if !str_field(entry, "license_note").is_empty() {
                lines.push(format!(
                    "  - Licencia: {}",
                    markdown_cell(entry.get("license_note"))
                ));
            }
            if !str_field(entry, "source_url").is_empty() {
                lines.push(format!("  - Origen: {}", str_field(entry, "source_url")));
            }
            let lifecycle_source = str_field(entry, "lifecycle_source");
            let verified = str_field(entry, "lifecycle_verified_at");
            if !lifecycle_source.is_empty() || !verified.is_empty() {
                lines.push(format!(
                    "  - Estado verificado: {} ({})",
                    if lifecycle_source.is_empty() {
                        "no verificado"
                    } else {
                        &lifecycle_source
                    },
                    if verified.is_empty() {
                        "sin fecha"
                    } else {
                        &verified
                    }
                ));
            }
            if let Some(warnings) = entry.get("warnings").and_then(Value::as_array) {
                for warning in warnings {
                    lines.push(format!("  - Advertencia: {}", markdown_cell(Some(warning))));
                }
            }
        }
    }
    lines.push(END_MARKER.to_string());
    lines.join("\n")
}

/// Conserva el contenido existente y reemplaza solo la sección gestionada.
fn find_marker_pair(
    existing: &str,
    start_marker: &str,
    end_marker: &str,
) -> Result<Option<(usize, usize)>> {
    let start_count = existing.matches(start_marker).count();
    let end_count = existing.matches(end_marker).count();
    if start_count == 0 && end_count == 0 {
        return Ok(None);
    }
    let Some(start) = existing.find(start_marker) else {
        return Err(KiparThubError::project(
            "AGENTS.md contiene marcadores de KiparThub mal formados o duplicados.",
        ));
    };
    let Some(end) = existing.find(end_marker) else {
        return Err(KiparThubError::project(
            "AGENTS.md contiene marcadores de KiparThub mal formados o duplicados.",
        ));
    };
    if start_count != 1 || end_count != 1 || start > end {
        return Err(KiparThubError::project(
            "AGENTS.md contiene marcadores de KiparThub mal formados o duplicados.",
        ));
    }
    Ok(Some((start, end + end_marker.len())))
}

pub fn update_agents_md(existing: &str, manifest: &Value) -> Result<String> {
    let section = render_managed_section(manifest);
    let new_pair = find_marker_pair(existing, START_MARKER, END_MARKER)?;
    let legacy_pair = find_marker_pair(existing, LEGACY_START_MARKER, LEGACY_END_MARKER)?;
    let pair = match (new_pair, legacy_pair) {
        (Some(_), Some(_)) => {
            return Err(KiparThubError::project(
                "AGENTS.md contiene a la vez marcadores nuevos y heredados; \
                 no se modifica para no perder contenido.",
            ))
        }
        (Some(pair), None) | (None, Some(pair)) => Some(pair),
        (None, None) => None,
    };
    let Some((start, end)) = pair else {
        if existing.trim().is_empty() {
            return Ok(format!("{section}\n"));
        }
        return Ok(format!(
            "{}\n\n{section}\n",
            existing.trim_end_matches('\n')
        ));
    };
    let prefix = &existing[..start];
    let mut suffix = existing[end..].to_string();
    if !suffix.is_empty() && !suffix.starts_with('\n') {
        suffix = format!("\n{suffix}");
    }
    Ok(format!("{prefix}{section}{suffix}"))
}

pub fn validate_markers(existing: &str) -> Result<()> {
    let new_pair = find_marker_pair(existing, START_MARKER, END_MARKER)?;
    let legacy_pair = find_marker_pair(existing, LEGACY_START_MARKER, LEGACY_END_MARKER)?;
    if new_pair.is_some() && legacy_pair.is_some() {
        return Err(KiparThubError::project(
            "AGENTS.md contiene a la vez marcadores nuevos y heredados de KiparThub.",
        ));
    }
    Ok(())
}

pub fn write_agents_md(project_dir: &Path, manifest: &Value) -> Result<PathBuf> {
    let path = project_dir.join("AGENTS.md");
    let existing = if path.exists() {
        fs::read_to_string(&path).map_err(|e| {
            KiparThubError::project(format!("No se pudo leer {}: {e}", path.display()))
        })?
    } else {
        String::new()
    };
    let updated = update_agents_md(&existing, manifest)?;
    let tmp = path.with_extension("md.tmp");
    fs::write(&tmp, updated)?;
    fs::rename(tmp, &path)?;
    Ok(path)
}

#[allow(dead_code)]
fn _keep_text_field(_: fn(&Value, &str) -> String) {
    let _ = text_field;
}
