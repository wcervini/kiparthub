use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use kiparthub_cad::archive::{read_import_paths, ArchiveLimits, BundleSummary};
use kiparthub_cad::datasheet::DatasheetResult;
use kiparthub_cad::downloads::{project_cse_download_dir, DownloadCandidate, DownloadWatcher};
use kiparthub_cad::importer::{manual_component_from_bundle, ImportOptions, ProjectImporter};
use kiparthub_cad::validate::{
    validate_3d as validate_3d_files, validate_project as validate_project_files,
};
use kiparthub_core::cache::Cache;
use kiparthub_core::catalog::Catalog;
use kiparthub_core::config::{cache_dir, catalog_path, config_dir, data_dir, Config};
use kiparthub_core::filters::apply_filters;
use kiparthub_core::models::{
    normalize_mpn_key, Component, FilterOptions, ImportRecord, ImportReport, LifecycleStatus,
    PriceBreak, ProjectSummary, SearchOutcome,
};
use kiparthub_core::providers::{ProviderInput, ProviderView};
use kiparthub_core::{APP_NAME, VERSION};
use kiparthub_cse::bom_import::import_missing_bom_components;
use kiparthub_cse::{component_from_cse_part, info as cse_info_fn, CsePart, CseProvider};
use kiparthub_kicad::bom::{
    detect_schematic, generate_bom as generate_bom_document, read_bom_csv, write_bom_csv, BomRow,
};
use kiparthub_kicad::footprint_lib::{get_pads, sanitize_footprint_name};
use kiparthub_kicad::project::{
    kicad_tools, project_info, resolve_project_root, ProjectInfo, FOOTPRINT_LIB_REL,
    LEGACY_FOOTPRINT_LIB_REL, LEGACY_MANIFEST_REL, LEGACY_SYMBOL_LIB_REL, MANIFEST_REL,
    SYMBOL_LIB_REL,
};
use kiparthub_kicad::symbol_lib::{
    extract_first_symbol, extract_symbol_blocks, symbol_pin_details, SymbolPin,
};
use kiparthub_mouser::bom_lookup::enrich_bom_rows;
use kiparthub_mouser::MouserProvider;
use kiparthub_providers::{
    search_providers, ProviderSearchRequest, ProviderSearchResponse, ProviderSearchResult,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::State;

mod library_resources;

#[derive(Default)]
struct AppState {
    cancels: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    downloads: Arc<Mutex<DownloadWatcher>>,
}

#[derive(Debug, Clone, Serialize)]
struct AppInfo {
    name: String,
    version: String,
    platform: String,
    config_dir: String,
    cache_dir: String,
    data_dir: String,
    catalog_path: String,
    kicad_cli_path: String,
    kicad_path: String,
    cse: kiparthub_cse::CseInfo,
}

fn open_catalog() -> Option<Catalog> {
    Catalog::open(&catalog_path()).ok()
}

fn default_downloads_dir() -> PathBuf {
    for name in ["KIPARTHUB_DOWNLOADS_DIR", "TECNOKEY_DOWNLOADS_DIR"] {
        if let Some(dir) = std::env::var_os(name) {
            if !dir.is_empty() {
                return PathBuf::from(dir);
            }
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let downloads = home.join("Downloads");
    if downloads.is_dir() {
        downloads
    } else if home.join("Descargas").is_dir() {
        home.join("Descargas")
    } else {
        downloads
    }
}

#[tauri::command]
fn app_info() -> AppInfo {
    let (cli, kicad) = kicad_tools();
    AppInfo {
        name: APP_NAME.to_string(),
        version: VERSION.to_string(),
        platform: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        config_dir: config_dir().to_string_lossy().to_string(),
        cache_dir: cache_dir().to_string_lossy().to_string(),
        data_dir: data_dir().to_string_lossy().to_string(),
        catalog_path: catalog_path().to_string_lossy().to_string(),
        kicad_cli_path: cli
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
        kicad_path: kicad
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default(),
        cse: cse_info_fn(),
    }
}

fn load_config_migrated() -> Result<Config, String> {
    let mut config = Config::load().map_err(|e| e.to_string())?;
    let _ = config.migrate_legacy_credentials();
    Ok(config)
}

#[tauri::command]
fn config_status() -> Result<Value, String> {
    let config = load_config_migrated()?;
    Ok(json!({
        "name": APP_NAME,
        "version": VERSION,
        "config_path": config.config_path.to_string_lossy(),
        "config_dir": config_dir().to_string_lossy(),
        "cache_dir": cache_dir().to_string_lossy(),
        "data_dir": data_dir().to_string_lossy(),
        "catalog_path": catalog_path().to_string_lossy(),
        "api_key_configured": !config.mouser_api_key.is_empty(),
        "api_key_source": config.key_source.label(),
        "cse_configured": config.has_cse_credentials(),
        "cse_email": if config.has_cse_credentials() { config.cse_email.clone() } else { String::new() },
        "cse_credential_source": config.cse_credential_source.label(),
        "cache_enabled": config.cache_enabled,
        "cache_ttl_seconds": config.cache_ttl_seconds,
        "request_timeout_seconds": config.request_timeout_seconds,
        "max_download_mb": config.max_download_mb,
        "downloads_dir": default_downloads_dir().to_string_lossy(),
    }))
}

#[tauri::command]
fn save_api_key(key: String) -> Result<Value, String> {
    if key.trim().is_empty() {
        return Err("La clave de API no puede estar vacía.".to_string());
    }
    let mut config = Config::load().map_err(|e| e.to_string())?;
    let source = config.save_api_key(&key).map_err(|e| e.to_string())?;
    Ok(json!({"ok": true, "source": source.label()}))
}

#[tauri::command]
fn clear_api_key() -> Result<Value, String> {
    let mut config = Config::load().map_err(|e| e.to_string())?;
    config.save_api_key("").map_err(|e| e.to_string())?;
    Ok(json!({"ok": true}))
}

#[tauri::command]
fn clear_cache() -> Result<Value, String> {
    let cache = Cache::from_default_dir(600, true);
    let removed_files = cache.clear();
    let removed_rows = open_catalog()
        .and_then(|catalog| catalog.clear_consulted_cache().ok())
        .unwrap_or(0);
    Ok(json!({
        "ok": true,
        "removed_cache_files": removed_files,
        "removed_consulted_components": removed_rows,
        "note": "No se borraron proyectos ni recursos importados."
    }))
}

#[tauri::command]
fn cse_credentials_status() -> Result<Value, String> {
    let config = load_config_migrated()?;
    Ok(json!({
        "configured": config.has_cse_credentials(),
        "email": if config.has_cse_credentials() { config.cse_email.clone() } else { String::new() },
        "source": config.cse_credential_source.label(),
    }))
}

#[tauri::command]
fn save_cse_credentials(email: String, password: String) -> Result<Value, String> {
    let mut config = Config::load().map_err(|e| e.to_string())?;
    let source = config
        .save_cse_credentials(&email, &password)
        .map_err(|e| e.to_string())?;
    Ok(json!({"ok": true, "source": source.label(), "email": config.cse_email}))
}

#[tauri::command]
fn clear_cse_credentials() -> Result<Value, String> {
    let mut config = Config::load().map_err(|e| e.to_string())?;
    config.clear_cse_credentials().map_err(|e| e.to_string())?;
    Ok(json!({"ok": true}))
}

#[tauri::command]
async fn test_cse_connection() -> Result<kiparthub_cse::CseTestResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = Config::load().map_err(|e| e.to_string())?;
        let (email, password) = config
            .require_cse_credentials()
            .map_err(|e| e.to_string())?;
        let max_bytes = config.max_download_mb.max(1) * 1024 * 1024;
        let provider = CseProvider::new();
        provider
            .test_credentials(&email, &password, max_bytes)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Error interno al probar CSE: {e}"))?
}

#[tauri::command]
async fn cse_search(query: String) -> Result<Vec<CsePart>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let provider = CseProvider::new();
        provider.search_parts(&query).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Error interno al buscar en CSE: {e}"))?
}

#[tauri::command]
async fn cse_download(part: CsePart, project: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let project_root = resolve_project_root(Path::new(&project)).map_err(|e| e.to_string())?;
        let config = Config::load().map_err(|e| e.to_string())?;
        let (email, password) = config
            .require_cse_credentials()
            .map_err(|e| e.to_string())?;
        let max_bytes = config.max_download_mb.max(1) * 1024 * 1024;
        let provider = CseProvider::new();
        let destination = project_cse_download_dir(&project_root).map_err(|e| e.to_string())?;
        let result = provider
            .download_to_file(
                &part.part_id,
                &part.mpn,
                &email,
                &password,
                &destination,
                max_bytes,
            )
            .map_err(|e| e.to_string())?;
        let mut component = component_from_cse_part(&part);
        component.has_symbol = result.summary.has_symbol;
        component.has_footprint = result.summary.has_footprint;
        component.has_3d_model = result.summary.has_3d_model;
        if component.mpn.is_empty() {
            component.mpn = result.summary.mpn.clone();
        }
        if component.manufacturer.is_empty() {
            component.manufacturer = result.summary.manufacturer.clone();
        }
        if component.description.is_empty() {
            component.description = result.summary.description.clone();
        }
        if component.datasheet_url.is_empty() {
            component.datasheet_url = result.summary.datasheet_url.clone();
        }
        Ok(json!({
            "path": result.path,
            "file_name": result.file_name,
            "summary": result.summary,
            "component": component,
        }))
    })
    .await
    .map_err(|e| format!("Error interno al descargar de CSE: {e}"))?
}

#[tauri::command]
fn recent_projects(limit: usize) -> Result<Vec<ProjectSummary>, String> {
    let catalog = Catalog::open(&catalog_path()).map_err(|e| e.to_string())?;
    catalog.recent_projects(limit).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_project(path: String) -> Result<ProjectInfo, String> {
    let root = resolve_project_root(Path::new(&path)).map_err(|e| e.to_string())?;
    let info = project_info(&root).map_err(|e| e.to_string())?;
    if let Some(catalog) = open_catalog() {
        let _ = catalog.touch_project(&info.path, &info.name);
    }
    Ok(info)
}

#[tauri::command]
fn create_blank_project(parent: String, name: String) -> Result<ProjectInfo, String> {
    let info = kiparthub_kicad::blank_project::create_blank_project(Path::new(&parent), &name)
        .map_err(|e| e.to_string())?;
    if let Some(catalog) = open_catalog() {
        let _ = catalog.touch_project(&info.path, &info.name);
    }
    Ok(info)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct SearchRequest {
    query: String,
    manufacturer: String,
    mode: String,
    limit: usize,
    active_only: bool,
    include_obsolete: bool,
    required_resources: Vec<String>,
    require_stock: bool,
    sort_by: String,
    request_id: String,
}

impl Default for SearchRequest {
    fn default() -> Self {
        Self {
            query: String::new(),
            manufacturer: String::new(),
            mode: "auto".to_string(),
            limit: 25,
            active_only: true,
            include_obsolete: false,
            required_resources: Vec::new(),
            require_stock: false,
            sort_by: "relevance".to_string(),
            request_id: String::new(),
        }
    }
}

#[tauri::command]
async fn search_components(
    request: SearchRequest,
    state: State<'_, AppState>,
) -> Result<SearchOutcome, String> {
    let cancels = state.cancels.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let config = Config::load().map_err(|e| e.to_string())?;
        let provider = MouserProvider::new(config);
        let flag = Arc::new(AtomicBool::new(false));
        if !request.request_id.is_empty() {
            cancels
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(request.request_id.clone(), flag.clone());
        }
        let result = provider.search_with_cancel(
            &request.query,
            &request.manufacturer,
            &request.mode,
            request.limit,
            Some(flag),
        );
        if !request.request_id.is_empty() {
            cancels
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&request.request_id);
        }
        let components = result.map_err(|e| e.to_string())?;
        let from_cache = provider.last_search_from_cache();
        if let Some(catalog) = open_catalog() {
            for c in &components {
                let _ = catalog.upsert_component(c);
            }
        }
        let filters = FilterOptions {
            active_only: request.active_only,
            include_obsolete: request.include_obsolete,
            required_resources: request
                .required_resources
                .into_iter()
                .collect::<BTreeSet<_>>(),
            require_stock: request.require_stock,
            sort_by: request.sort_by,
        };
        Ok::<SearchOutcome, String>(apply_filters(
            components, &filters, "mouser", "", from_cache,
        ))
    })
    .await
    .map_err(|e| format!("Error interno al buscar: {e}"))?
}

#[tauri::command]
fn cancel_search(request_id: String, state: State<'_, AppState>) -> bool {
    let guard = state.cancels.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(flag) = guard.get(&request_id) {
        flag.store(true, Ordering::Relaxed);
        true
    } else {
        false
    }
}

#[tauri::command]
async fn find_alternatives(
    component: Component,
    limit: usize,
    request_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<Vec<kiparthub_core::models::Alternative>, String> {
    let cancels = state.cancels.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let config = Config::load().map_err(|e| e.to_string())?;
        let provider = MouserProvider::new(config);
        let flag = Arc::new(AtomicBool::new(false));
        if let Some(id) = &request_id {
            cancels
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.clone(), flag.clone());
        }
        let result = provider.find_alternatives_with_cancel(&component, limit, Some(flag));
        if let Some(id) = &request_id {
            cancels.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        }
        result.map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Error interno al buscar alternativas: {e}"))?
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ImportRequest {
    project: String,
    paths: Vec<String>,
    mpn: String,
    manufacturer: String,
    description: String,
    datasheet_url: String,
    component: Option<Component>,
    allow_unadvised: bool,
    allow_restricted_license: bool,
    resources: ImportResourceSelection,
    dry_run: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ImportResourceSelection {
    datasheet: bool,
    symbol: bool,
    footprint: bool,
    model3d: bool,
}

impl Default for ImportResourceSelection {
    fn default() -> Self {
        Self {
            datasheet: true,
            symbol: true,
            footprint: true,
            model3d: true,
        }
    }
}

fn apply_import_resource_selection(
    bundle: &mut kiparthub_cad::archive::AssetBundle,
    resources: &ImportResourceSelection,
) {
    if !resources.symbol {
        bundle.symbol_text.clear();
        bundle.symbol_name.clear();
    }
    if !resources.footprint {
        bundle.footprint_text.clear();
        bundle.footprint_name.clear();
    }
    if !resources.model3d {
        bundle.model_bytes = None;
        bundle.model_filename.clear();
    }
    if !resources.datasheet {
        bundle.datasheet_bytes = None;
        bundle.datasheet_filename.clear();
    }
}

fn import_request_default_download() -> bool {
    true
}

fn build_import_component(
    request: &ImportRequest,
    bundle: Option<&kiparthub_cad::archive::AssetBundle>,
) -> Result<Component, String> {
    if let Some(component) = &request.component {
        return Ok(component.clone());
    }
    let bundle =
        bundle.ok_or_else(|| "Selecciona un ZIP o archivos CAD para importar.".to_string())?;
    manual_component_from_bundle(
        bundle,
        &request.mpn,
        &request.manufacturer,
        &request.description,
        &request.datasheet_url,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn import_component(request: ImportRequest) -> Result<ImportReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let owner = if request.project.trim().is_empty() {
            return Err("Selecciona un proyecto KiCad de destino.".to_string());
        } else {
            PathBuf::from(&request.project)
        };
        let paths: Vec<PathBuf> = request.paths.iter().map(PathBuf::from).collect();
        let bundle = if paths.is_empty() {
            None
        } else {
            let mut bundle =
                read_import_paths(&paths, &ArchiveLimits::default()).map_err(|e| e.to_string())?;
            apply_import_resource_selection(&mut bundle, &request.resources);
            Some(bundle)
        };
        if request.component.is_none() && bundle.is_none() {
            return Err("No hay componente ni archivos CAD que importar.".to_string());
        }
        let component = build_import_component(&request, bundle.as_ref())?;
        let importer = ProjectImporter::new(&owner).map_err(|e| e.to_string())?;
        let options = ImportOptions {
            allow_unadvised: request.allow_unadvised,
            allow_restricted_license: request.allow_restricted_license,
            download_datasheets: request.resources.datasheet,
            dry_run: request.dry_run,
        };
        let report = importer
            .import_component(&component, bundle.as_ref(), &options)
            .map_err(|e| e.to_string())?;
        if !request.dry_run {
            record_import_in_catalog(&component, &report);
        }
        Ok(report)
    })
    .await
    .map_err(|e| format!("Error interno al importar: {e}"))?
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportDatasheetOnlyRequest {
    project: String,
    url: String,
    manufacturer: String,
    mpn: String,
}

#[tauri::command]
async fn import_datasheet_only(
    request: ImportDatasheetOnlyRequest,
) -> Result<DatasheetResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if request.project.trim().is_empty() {
            return Err("Abre un proyecto KiCad antes de importar el datasheet.".to_string());
        }
        if request.mpn.trim().is_empty() {
            return Err("El resultado no tiene una referencia MPN válida.".to_string());
        }
        let root = resolve_project_root(Path::new(&request.project)).map_err(|e| e.to_string())?;
        let config = Config::load().map_err(|e| e.to_string())?;
        let importer = ProjectImporter::new(&root)
            .map_err(|e| e.to_string())?
            .with_download_limit(config.max_download_mb);
        let result = importer
            .import_datasheet_only(&request.url, &request.manufacturer, &request.mpn)
            .map_err(|e| e.to_string())?;
        if !result.ok {
            return Err(result.error);
        }
        Ok(result)
    })
    .await
    .map_err(|e| format!("Error interno al importar el datasheet: {e}"))?
}

#[derive(Debug, Clone, Serialize)]
struct PadPreview {
    number: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    angle: f64,
}

#[derive(Debug, Clone, Serialize, Default)]
struct CadPreview {
    pins: Vec<SymbolPin>,
    pads: Vec<PadPreview>,
    symbol_name: String,
    footprint_name: String,
}

#[tauri::command]
fn preview_cad(paths: Vec<String>) -> Result<CadPreview, String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let bundle = read_import_paths(&paths, &ArchiveLimits::default()).map_err(|e| e.to_string())?;
    let mut preview = CadPreview {
        symbol_name: bundle.symbol_name.clone(),
        footprint_name: bundle.footprint_name.clone(),
        ..Default::default()
    };
    if !bundle.symbol_text.is_empty() {
        if let Ok((_, block)) = extract_first_symbol(&bundle.symbol_text) {
            preview.pins = symbol_pin_details(&block).unwrap_or_default();
        }
    }
    if !bundle.footprint_text.is_empty() {
        preview.pads = get_pads(&bundle.footprint_text)
            .unwrap_or_default()
            .into_iter()
            .map(|p| PadPreview {
                number: p.number,
                x: p.x,
                y: p.y,
                width: p.width,
                height: p.height,
                angle: p.angle,
            })
            .collect();
    }
    Ok(preview)
}

#[tauri::command]
fn inspect_cad(paths: Vec<String>) -> Result<BundleSummary, String> {
    let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let bundle = read_import_paths(&paths, &ArchiveLimits::default()).map_err(|e| e.to_string())?;
    Ok(bundle.summary())
}

#[tauri::command]
fn providers_list() -> Result<Vec<ProviderView>, String> {
    let catalog = Catalog::open(&catalog_path()).map_err(|e| e.to_string())?;
    Ok(catalog
        .list_providers()
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|provider| provider.to_view())
        .collect())
}

#[tauri::command]
fn provider_save(input: ProviderInput) -> Result<ProviderView, String> {
    let catalog = Catalog::open(&catalog_path()).map_err(|e| e.to_string())?;
    catalog
        .save_provider(&input)
        .map(|provider| provider.to_view())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn provider_delete(id: i64) -> Result<Value, String> {
    let catalog = Catalog::open(&catalog_path()).map_err(|e| e.to_string())?;
    let deleted = catalog.delete_provider(id).map_err(|e| e.to_string())?;
    Ok(json!({ "ok": deleted }))
}

#[tauri::command]
async fn providers_search(
    request: ProviderSearchRequest,
) -> Result<ProviderSearchResponse, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let catalog = Catalog::open(&catalog_path()).map_err(|e| e.to_string())?;
        let providers = catalog.list_providers().map_err(|e| e.to_string())?;
        Ok(search_providers(&providers, &request))
    })
    .await
    .map_err(|e| format!("Error interno al buscar en proveedores: {e}"))?
}

#[tauri::command]
async fn farnell_search(query: String) -> Result<Vec<ProviderSearchResult>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let catalog = Catalog::open(&catalog_path()).map_err(|e| e.to_string())?;
        let providers = catalog.list_providers().map_err(|e| e.to_string())?;
        let provider = providers
            .iter()
            .find(|provider| provider.kind.eq_ignore_ascii_case("farnell") && provider.enabled)
            .or_else(|| {
                providers
                    .iter()
                    .find(|provider| provider.kind.eq_ignore_ascii_case("farnell"))
            })
            .cloned()
            .ok_or_else(|| {
                "No hay proveedor Farnell configurado. Añádelo en Proveedores.".to_string()
            })?;
        if !provider.enabled {
            return Err("El proveedor Farnell está deshabilitado en Proveedores.".to_string());
        }
        let request = ProviderSearchRequest {
            query,
            provider_id: Some(provider.id),
            ..Default::default()
        };
        let response = search_providers(std::slice::from_ref(&provider), &request);
        if response.results.is_empty() {
            if let Some(error) = response.provider_errors.first() {
                return Err(error.clone());
            }
        }
        Ok(response.results)
    })
    .await
    .map_err(|e| format!("Error interno al buscar en Farnell: {e}"))?
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ProviderImportRequest {
    project: String,
    items: Vec<ProviderSearchResult>,
    allow_unadvised: bool,
    allow_restricted_license: bool,
    resources: ImportResourceSelection,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProviderImportItemResult {
    pub provider_name: String,
    pub mpn: String,
    /// importado | omitido | error
    pub status: String,
    pub message: String,
    pub symbol_imported: bool,
    pub footprint_imported: bool,
    pub model_imported: bool,
    pub datasheet_imported: bool,
    pub symbol_ref: String,
    pub footprint_ref: String,
    pub model_path: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProviderImportSummary {
    pub imported: usize,
    pub skipped: usize,
    pub failed: usize,
    pub results: Vec<ProviderImportItemResult>,
    pub warnings: Vec<String>,
}

fn record_import_in_catalog(component: &Component, report: &ImportReport) {
    if let Some(catalog) = open_catalog() {
        let _ = catalog.mark_imported(component);
        let _ = catalog.record_import(&ImportRecord {
            component_key: component.key(),
            mpn: component.mpn.clone(),
            manufacturer: component.manufacturer.clone(),
            project_dir: report.project_dir.clone(),
            imported_at: report.imported_at.clone(),
            provider: component.provider.clone(),
            lifecycle: component.lifecycle,
            report: report.clone(),
            ..Default::default()
        });
        let _ = catalog.touch_project(&report.project_dir, &report.mpn);
    }
}

fn component_from_provider_result(result: &ProviderSearchResult) -> Component {
    let kind = result.provider_kind.trim().to_lowercase();
    let provider = if kind.is_empty() {
        "generic".to_string()
    } else {
        kind
    };
    let price_breaks = result
        .unit_price
        .map(|price| {
            vec![PriceBreak {
                quantity: 1,
                price: Some(price),
                currency: result.currency.clone(),
                price_text: result.price_text.clone(),
            }]
        })
        .unwrap_or_default();
    Component {
        provider: provider.clone(),
        provider_label: if result.provider_name.trim().is_empty() {
            provider
        } else {
            result.provider_name.clone()
        },
        mpn: result.mpn.clone(),
        manufacturer: result.manufacturer.clone(),
        description: result.description.clone(),
        datasheet_url: result.datasheet_url.clone(),
        purchase_url: result.product_url.clone(),
        provider_part_number: result.sku.clone(),
        lifecycle: LifecycleStatus::from_str_lossy(&result.lifecycle),
        lifecycle_raw: if result.lifecycle.is_empty() {
            result.lifecycle_label.clone()
        } else {
            result.lifecycle.clone()
        },
        lifecycle_source: result.provider_name.clone(),
        lifecycle_verified_at: String::new(),
        stock: result.stock,
        currency: result.currency.clone(),
        price_breaks,
        has_symbol: false,
        has_footprint: false,
        has_3d_model: false,
        source_url: result.source_url.clone(),
        license_note: format!(
            "Metadatos/datasheet obtenidos del proveedor {} mediante KiparThub Desktop. \
             Verifica la licencia del fabricante antes de redistribuir.",
            result.provider_name
        ),
        ..Default::default()
    }
}

fn provider_import_result_from_report(
    provider_name: &str,
    mpn: &str,
    report: &ImportReport,
) -> ProviderImportItemResult {
    let mut parts: Vec<&str> = Vec::new();
    if report.symbol_imported {
        parts.push("símbolo");
    }
    if report.footprint_imported {
        parts.push("huella");
    }
    if report.model_imported {
        parts.push("modelo 3D");
    }
    if report.datasheet_imported {
        parts.push("datasheet");
    }
    let message = if parts.is_empty() {
        "Metadatos importados (sin archivos CAD ni datasheet descargables).".to_string()
    } else {
        format!("Importado al proyecto: {}.", parts.join(", "))
    };
    ProviderImportItemResult {
        provider_name: provider_name.to_string(),
        mpn: mpn.to_string(),
        status: "importado".to_string(),
        message,
        symbol_imported: report.symbol_imported,
        footprint_imported: report.footprint_imported,
        model_imported: report.model_imported,
        datasheet_imported: report.datasheet_imported,
        symbol_ref: report.symbol_ref.clone(),
        footprint_ref: report.footprint_ref.clone(),
        model_path: report.model_path.clone(),
        warnings: report.warnings.clone(),
    }
}

fn provider_import_error(
    result: &ProviderSearchResult,
    message: impl Into<String>,
) -> ProviderImportItemResult {
    ProviderImportItemResult {
        provider_name: result.provider_name.clone(),
        mpn: result.mpn.clone(),
        status: "error".to_string(),
        message: message.into(),
        ..Default::default()
    }
}

#[tauri::command]
async fn providers_import(request: ProviderImportRequest) -> Result<ProviderImportSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if request.project.trim().is_empty() {
            return Err("Abre un proyecto KiCad antes de importar resultados.".to_string());
        }
        let root = resolve_project_root(Path::new(&request.project)).map_err(|e| e.to_string())?;
        let importer = ProjectImporter::new(&root).map_err(|e| e.to_string())?;
        let config = Config::load().map_err(|e| e.to_string())?;
        let max_bytes = config.max_download_mb.max(1) * 1024 * 1024;
        let cse_destination = project_cse_download_dir(&root).map_err(|error| error.to_string())?;
        let cse_provider = CseProvider::new();
        let cse_credentials: Result<(String, String), String> = config
            .require_cse_credentials()
            .map_err(|error| error.to_string());
        let options = ImportOptions {
            allow_unadvised: request.allow_unadvised,
            allow_restricted_license: request.allow_restricted_license,
            download_datasheets: request.resources.datasheet,
            dry_run: false,
        };
        let mut summary = ProviderImportSummary::default();
        // Priorizar CSE (aporta ZIP KiCad con CAD) si el mismo MPN viene de varios proveedores.
        let mut ordered: Vec<&ProviderSearchResult> = request.items.iter().collect();
        ordered.sort_by_key(|result| {
            if result.provider_kind.eq_ignore_ascii_case("cse") {
                0
            } else {
                1
            }
        });
        let mut imported_keys: HashMap<String, String> = HashMap::new();
        for result in ordered {
            let key = normalize_mpn_key(&result.mpn);
            if key.is_empty() {
                summary.failed += 1;
                let item = provider_import_error(result, "El resultado no tiene MPN.");
                summary
                    .warnings
                    .push(format!("{}: {}", result.provider_name, item.message));
                summary.results.push(item);
                continue;
            }
            if let Some(previous) = imported_keys.get(&key) {
                summary.skipped += 1;
                summary.results.push(ProviderImportItemResult {
                    provider_name: result.provider_name.clone(),
                    mpn: result.mpn.clone(),
                    status: "omitido".to_string(),
                    message: format!(
                        "Ya se importó {previous} con el mismo MPN en esta selección."
                    ),
                    ..Default::default()
                });
                continue;
            }
            let kind = result.provider_kind.trim().to_lowercase();
            let import_outcome: Result<(Component, ImportReport), String> = if kind == "cse" {
                match &cse_credentials {
                    Err(message) => Err(message.clone()),
                    Ok((email, password)) => {
                        let part_id = result.sku.trim();
                        if part_id.is_empty() || !part_id.chars().all(|c| c.is_ascii_digit()) {
                            Err("El resultado CSE no tiene un PartID válido para descargar."
                                .to_string())
                        } else {
                            let part = CsePart {
                                part_id: part_id.to_string(),
                                mpn: result.mpn.clone(),
                                manufacturer: result.manufacturer.clone(),
                                description: result.description.clone(),
                                datasheet_url: result.datasheet_url.clone(),
                                package: String::new(),
                                has_3d_model: result.has_3d_model,
                                pin_count: None,
                                stock: result.stock,
                                quality: None,
                                ecad_url: String::new(),
                                source_url: result.source_url.clone(),
                            };
                            match cse_provider.download_to_file(
                                part_id,
                                &result.mpn,
                                email,
                                password,
                                &cse_destination,
                                max_bytes,
                            ) {
                                Err(error) => Err(format!(
                                    "No se pudo descargar el ZIP KiCad de CSE: {error}"
                                )),
                                Ok(downloaded) => {
                                    let bundle = read_import_paths(
                                        &[PathBuf::from(&downloaded.path)],
                                        &ArchiveLimits::default(),
                                    );
                                    match bundle {
                                        Err(error) => {
                                            Err(format!("ZIP KiCad de CSE inválido: {error}"))
                                        }
                                        Ok(mut bundle) => {
                                            apply_import_resource_selection(
                                                &mut bundle,
                                                &request.resources,
                                            );
                                            let bundle_summary = bundle.summary();
                                            let mut component = component_from_cse_part(&part);
                                            component.provider = "cse".to_string();
                                            component.provider_label =
                                                if result.provider_name.is_empty() {
                                                    "Component Search Engine (SamacSys)".to_string()
                                                } else {
                                                    result.provider_name.clone()
                                                };
                                            component.provider_part_number = part_id.to_string();
                                            component.purchase_url = result.product_url.clone();
                                            component.stock = result.stock;
                                            component.currency = result.currency.clone();
                                            component.datasheet_url =
                                                if result.datasheet_url.is_empty() {
                                                    downloaded.summary.datasheet_url.clone()
                                                } else {
                                                    result.datasheet_url.clone()
                                                };
                                            component.has_symbol = bundle_summary.has_symbol;
                                            component.has_footprint = bundle_summary.has_footprint;
                                            component.has_3d_model = bundle_summary.has_3d_model;
                                            let report = importer
                                                .import_component(
                                                    &component,
                                                    Some(&bundle),
                                                    &options,
                                                )
                                                .map_err(|e| e.to_string())?;
                                            Ok((component, report))
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                let component = component_from_provider_result(result);
                importer
                    .import_component(&component, None, &options)
                    .map_err(|e| e.to_string())
                    .map(|report| (component, report))
            };
            match import_outcome {
                Ok((component, report)) => {
                    record_import_in_catalog(&component, &report);
                    summary.imported += 1;
                    imported_keys.insert(key, format!("{} ({})", result.provider_name, result.mpn));
                    let item = provider_import_result_from_report(
                        &result.provider_name,
                        &result.mpn,
                        &report,
                    );
                    if !item.warnings.is_empty() {
                        summary.warnings.push(format!(
                            "{}: {}",
                            result.mpn,
                            item.warnings.join("; ")
                        ));
                    }
                    summary.results.push(item);
                }
                Err(message) => {
                    summary.failed += 1;
                    summary.warnings.push(format!(
                        "{} ({}): {message}",
                        result.mpn, result.provider_name
                    ));
                    summary.results.push(provider_import_error(result, message));
                }
            }
        }
        Ok(summary)
    })
    .await
    .map_err(|e| format!("Error interno al importar resultados de proveedores: {e}"))?
}

#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn bom_generate(project: String, schematic: Option<String>) -> Result<Value, String> {
    let root = resolve_project_root(Path::new(&project)).map_err(|e| e.to_string())?;
    let schematic_path = match schematic.filter(|s| !s.trim().is_empty()) {
        Some(path) => {
            let candidate = PathBuf::from(path.trim());
            if candidate.is_absolute() {
                candidate
            } else {
                root.join(candidate)
            }
        }
        None => detect_schematic(&root).map_err(|e| e.to_string())?,
    };
    let document = generate_bom_document(&schematic_path).map_err(|e| e.to_string())?;
    let default_output = root.join("BOM.csv").to_string_lossy().to_string();
    Ok(json!({
        "schematic": document.schematic,
        "default_output": default_output,
        "rows": document.rows,
        "warnings": document.warnings,
    }))
}

#[tauri::command]
fn bom_save(project: String, path: Option<String>, rows: Vec<BomRow>) -> Result<Value, String> {
    let root = resolve_project_root(Path::new(&project)).map_err(|e| e.to_string())?;
    let output_path = match path.filter(|p| !p.trim().is_empty()) {
        Some(p) => {
            let candidate = PathBuf::from(p.trim());
            if candidate.is_absolute() {
                candidate
            } else {
                root.join(candidate)
            }
        }
        None => root.join("BOM.csv"),
    };
    write_bom_csv(&output_path, &rows).map_err(|e| e.to_string())?;
    Ok(json!({
        "path": output_path.to_string_lossy(),
        "rows": rows.len(),
    }))
}

#[tauri::command]
async fn bom_import_components(project: String, rows: Vec<BomRow>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let root = resolve_project_root(Path::new(&project)).map_err(|e| e.to_string())?;
        let config = Config::load().map_err(|e| e.to_string())?;
        let provider = CseProvider::new();
        let destination = project_cse_download_dir(&root).map_err(|error| error.to_string())?;
        let max_bytes = config.max_download_mb.max(1) * 1024 * 1024;
        let summary = import_missing_bom_components(
            &provider,
            &rows,
            &root,
            &config.cse_email,
            &config.cse_password,
            max_bytes,
            &destination,
            true,
        )
        .map_err(|e| e.to_string())?;
        serde_json::to_value(summary).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("Error interno al añadir componentes al proyecto: {e}"))?
}

#[tauri::command]
async fn bom_lookup_mouser(rows: Vec<BomRow>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let config = Config::load().map_err(|e| e.to_string())?;
        let provider = MouserProvider::new(config);
        let mut rows = rows;
        let result = enrich_bom_rows(&provider, &mut rows).map_err(|e| e.to_string())?;
        Ok(json!({
            "rows": rows,
            "matched": result.matched,
            "not_found": result.not_found,
            "warnings": result.warnings,
        }))
    })
    .await
    .map_err(|e| format!("Error interno al consultar Mouser: {e}"))?
}

#[tauri::command]
fn bom_load(path: String) -> Result<Value, String> {
    let path = PathBuf::from(path.trim());
    let rows = read_bom_csv(&path).map_err(|e| e.to_string())?;
    Ok(json!({
        "path": path.to_string_lossy(),
        "rows": rows,
    }))
}

#[tauri::command]
fn validate_project(project: String) -> Result<Value, String> {
    let report = validate_project_files(Path::new(&project)).map_err(|e| e.to_string())?;
    serde_json::to_value(report).map_err(|e| e.to_string())
}

#[tauri::command]
fn validate_3d(footprint: String, model: Option<String>) -> Result<Value, String> {
    let checks = validate_3d_files(Path::new(&footprint), model.as_deref().map(Path::new))
        .map_err(|e| e.to_string())?;
    let ok = checks.iter().all(|c| c.ok);
    Ok(json!({"ok": ok, "checks": checks}))
}

fn project_symbol_names(root: &Path) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut paths = vec![root.join(SYMBOL_LIB_REL), root.join(LEGACY_SYMBOL_LIB_REL)];
    if let Ok(entries) = fs::read_dir(root.join("libraries/symbols")) {
        paths.extend(entries.flatten().map(|entry| entry.path()).filter(|path| {
            path.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("kicad_sym"))
                .unwrap_or(false)
        }));
    }
    paths.sort();
    paths.dedup();
    for path in paths {
        if let Ok(text) = fs::read_to_string(path) {
            if let Ok(blocks) = extract_symbol_blocks(&text) {
                for (name, _) in blocks {
                    names.insert(name);
                }
            }
        }
    }
    names
}

fn project_footprint_names(root: &Path) -> HashSet<String> {
    let mut names = HashSet::new();
    let mut dirs = vec![
        root.join(FOOTPRINT_LIB_REL),
        root.join(LEGACY_FOOTPRINT_LIB_REL),
    ];
    if let Ok(entries) = fs::read_dir(root.join("libraries/footprints")) {
        dirs.extend(entries.flatten().map(|entry| entry.path()).filter(|path| {
            path.is_dir()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("pretty"))
                    .unwrap_or(false)
        }));
    }
    dirs.sort();
    dirs.dedup();
    for dir in dirs {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("kicad_mod"))
                    .unwrap_or(false)
                {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        names.insert(stem.to_string());
                    }
                }
            }
        }
    }
    names
}

fn project_model_names(root: &Path) -> HashMap<String, String> {
    let mut names = HashMap::new();
    let dir = root.join("libraries/3dmodels");
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let supported = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| matches!(e.to_ascii_lowercase().as_str(), "step" | "stp" | "wrl"))
                .unwrap_or(false);
            if supported {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    names
                        .entry(normalize_mpn_key(stem))
                        .or_insert_with(|| stem.to_string());
                }
            }
        }
    }
    names
}

fn project_local_resource_names(
    symbol_names: &HashSet<String>,
    footprint_names: &HashSet<String>,
    model_names: &HashMap<String, String>,
) -> HashMap<String, String> {
    let mut names = HashMap::new();
    for name in symbol_names
        .iter()
        .chain(footprint_names.iter())
        .chain(model_names.values())
    {
        names
            .entry(normalize_mpn_key(name))
            .or_insert_with(|| name.clone());
    }
    names
}

fn manifest_project_file(root: &Path, raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let relative = trimmed.strip_prefix("${KIPRJMOD}/").unwrap_or(trimmed);
    if relative.starts_with('/')
        || relative.contains(":\\")
        || relative.split(['/', '\\']).any(|part| part == "..")
    {
        return None;
    }
    let path = root.join(relative);
    path.is_file().then_some(path)
}

fn ref_resource_name(raw: &str) -> String {
    raw.trim()
        .rsplit(':')
        .next()
        .unwrap_or("")
        .trim()
        .to_string()
}

/// Aplica los datos del manifiesto y comprueba la existencia real de los
/// recursos en la biblioteca local del proyecto.
fn apply_manifest_component(
    component: &mut Component,
    entry: &Value,
    manifest_key: &str,
    root: &Path,
    symbol_names: &HashSet<String>,
    footprint_names: &HashSet<String>,
    model_names: &HashMap<String, String>,
) {
    let text = |key: &str| -> String {
        entry
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let set_if_present = |target: &mut String, key: &str| {
        let value = text(key);
        if !value.is_empty() {
            *target = value;
        }
    };
    set_if_present(&mut component.mpn, "mpn");
    if component.mpn.is_empty() {
        component.mpn = manifest_key.to_string();
    }
    set_if_present(&mut component.manufacturer, "manufacturer");
    set_if_present(&mut component.description, "description");
    set_if_present(&mut component.provider, "provider");
    set_if_present(&mut component.provider_label, "provider_label");
    set_if_present(&mut component.provider_part_number, "provider_part_number");
    set_if_present(&mut component.datasheet_url, "datasheet_url");
    set_if_present(&mut component.purchase_url, "purchase_url");
    set_if_present(&mut component.source_url, "source_url");
    set_if_present(&mut component.license_note, "license_note");
    set_if_present(&mut component.currency, "currency");
    if let Some(stock) = entry.get("stock").and_then(Value::as_i64) {
        component.stock = Some(stock);
    }
    let lifecycle = text("lifecycle");
    if !lifecycle.is_empty() {
        component.lifecycle = LifecycleStatus::from_str_lossy(&lifecycle);
    }
    set_if_present(&mut component.lifecycle_raw, "lifecycle_raw");
    set_if_present(&mut component.lifecycle_source, "lifecycle_source");
    set_if_present(
        &mut component.lifecycle_verified_at,
        "lifecycle_verified_at",
    );

    // Símbolo: debe existir el bloque en la biblioteca local actual.
    let symbol_path = text("symbol");
    let symbol_file_ok =
        symbol_path.is_empty() || manifest_project_file(root, &symbol_path).is_some();
    let mut symbol_name = ref_resource_name(&text("symbol_ref"));
    if symbol_name.is_empty() {
        let sanitized = sanitize_footprint_name(&component.mpn);
        if symbol_names.contains(&sanitized) {
            symbol_name = sanitized;
        }
    }
    component.has_symbol =
        symbol_file_ok && !symbol_name.is_empty() && symbol_names.contains(&symbol_name);
    component.symbol_name = if component.has_symbol {
        symbol_name
    } else {
        String::new()
    };

    // Huella: comprobar archivo real en KiparThub.pretty/TecnoKey.pretty (o la ruta del manifiesto).
    let footprint_path = text("footprint");
    let footprint_file_ok = manifest_project_file(root, &footprint_path).is_some();
    let mut footprint_name = ref_resource_name(&text("footprint_ref"));
    if footprint_name.is_empty() && !footprint_path.is_empty() {
        footprint_name = Path::new(&footprint_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
    }
    if footprint_name.is_empty() {
        let sanitized = sanitize_footprint_name(&component.mpn);
        if footprint_names.contains(&sanitized) {
            footprint_name = sanitized;
        }
    }
    component.has_footprint = footprint_file_ok
        || (!footprint_name.is_empty() && footprint_names.contains(&footprint_name));
    component.footprint_name = if component.has_footprint {
        footprint_name
    } else {
        String::new()
    };

    // Modelo 3D y datasheet local.
    let model = text("model");
    component.has_3d_model = manifest_project_file(root, &model).is_some()
        || model_names.contains_key(&normalize_mpn_key(&component.mpn));
    let datasheet_local = text("datasheet_local");
    if manifest_project_file(root, &datasheet_local).is_some() {
        component
            .extra
            .insert("has_local_datasheet".to_string(), Value::Bool(true));
    } else {
        component.extra.remove("has_local_datasheet");
    }
}

#[tauri::command]
fn project_components(project: String) -> Result<Vec<Component>, String> {
    let root = resolve_project_root(Path::new(&project)).map_err(|e| e.to_string())?;
    let root_string = root.to_string_lossy().to_string();
    let catalog_components = open_catalog()
        .and_then(|catalog| catalog.components_for_project(&root_string).ok())
        .unwrap_or_default();
    let mut catalog_by_key: HashMap<String, Component> = catalog_components
        .into_iter()
        .map(|component| (component.key(), component))
        .collect();
    let symbol_names = project_symbol_names(&root);
    let footprint_names = project_footprint_names(&root);
    let model_names = project_model_names(&root);
    let manifest_path = if root.join(MANIFEST_REL).exists() {
        root.join(MANIFEST_REL)
    } else {
        root.join(LEGACY_MANIFEST_REL)
    };
    let mut out = Vec::new();
    if manifest_path.exists() {
        let text = fs::read_to_string(&manifest_path).map_err(|e| e.to_string())?;
        let value: Value =
            serde_json::from_str(&text).map_err(|e| format!("Manifiesto inválido: {e}"))?;
        if let Some(components) = value.get("components").and_then(Value::as_object) {
            for (key, entry) in components {
                let mut component = catalog_by_key
                    .remove(key)
                    .or_else(|| {
                        catalog_by_key
                            .iter()
                            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(key))
                            .map(|(_, component)| component.clone())
                    })
                    .or_else(|| serde_json::from_value(entry.clone()).ok())
                    .unwrap_or_default();
                apply_manifest_component(
                    &mut component,
                    entry,
                    key,
                    &root,
                    &symbol_names,
                    &footprint_names,
                    &model_names,
                );
                component
                    .extra
                    .insert("managed_by_manifest".into(), Value::Bool(true));
                component.extra.insert(
                    "deletable_local_resources".into(),
                    json!(
                        component.has_symbol
                            || component.has_footprint
                            || component.has_3d_model
                            || component.extra.get("has_local_datasheet")
                                == Some(&Value::Bool(true))
                    ),
                );
                for (field, key_name) in [
                    ("_usage_symbol_name", "symbol_ref"),
                    ("_usage_footprint_name", "footprint_ref"),
                ] {
                    let name = entry
                        .get(key_name)
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .rsplit(':')
                        .next()
                        .unwrap_or("");
                    component.extra.insert(field.into(), json!(name));
                }
                out.push(component);
            }
        }
    } else {
        // Sin manifiesto: usar catálogo como respaldo, verificando archivos reales.
        for mut component in catalog_by_key.into_values() {
            let sanitized = sanitize_footprint_name(&component.mpn);
            let symbol_name = if !component.symbol_name.is_empty()
                && symbol_names.contains(&component.symbol_name)
            {
                component.symbol_name.clone()
            } else if symbol_names.contains(&sanitized) {
                sanitized.clone()
            } else {
                String::new()
            };
            component.has_symbol = !symbol_name.is_empty();
            component.symbol_name = symbol_name;
            let footprint_name = if !component.footprint_name.is_empty()
                && footprint_names.contains(&component.footprint_name)
            {
                component.footprint_name.clone()
            } else if footprint_names.contains(&sanitized) {
                sanitized
            } else {
                String::new()
            };
            component.has_footprint = !footprint_name.is_empty();
            component.footprint_name = footprint_name;
            component.has_3d_model = model_names.contains_key(&normalize_mpn_key(&component.mpn));
            component.extra.insert(
                "deletable_local_resources".into(),
                json!(component.has_symbol || component.has_footprint || component.has_3d_model),
            );
            out.push(component);
        }
    }
    let local_resources =
        project_local_resource_names(&symbol_names, &footprint_names, &model_names);
    let mut included: HashSet<String> = out
        .iter()
        .map(|component| normalize_mpn_key(&component.mpn))
        .collect();
    for (key, name) in local_resources {
        if !included.insert(key) {
            continue;
        }
        let mut component = Component {
            mpn: name,
            provider: "local".to_string(),
            provider_label: "Biblioteca local".to_string(),
            ..Default::default()
        };
        let manifest_key = component.mpn.clone();
        apply_manifest_component(
            &mut component,
            &Value::Null,
            &manifest_key,
            &root,
            &symbol_names,
            &footprint_names,
            &model_names,
        );
        component.extra.insert(
            "deletable_local_resources".into(),
            json!(component.has_symbol || component.has_footprint || component.has_3d_model),
        );
        out.push(component);
    }
    match library_resources::scan_project_design(&root) {
        Ok(index) => {
            for component in &mut out {
                let mut usage_component = component.clone();
                if let Some(name) = component
                    .extra
                    .get("_usage_symbol_name")
                    .and_then(Value::as_str)
                {
                    if !name.is_empty() {
                        usage_component.symbol_name = name.to_string();
                    }
                }
                if let Some(name) = component
                    .extra
                    .get("_usage_footprint_name")
                    .and_then(Value::as_str)
                {
                    if !name.is_empty() {
                        usage_component.footprint_name = name.to_string();
                    }
                }
                let usage = library_resources::component_usage(&index, &usage_component);
                component.extra.remove("_usage_symbol_name");
                component.extra.remove("_usage_footprint_name");
                component
                    .extra
                    .insert("used_in_schematic".into(), json!(usage.schematic));
                component
                    .extra
                    .insert("used_in_pcb".into(), json!(usage.pcb));
                component
                    .extra
                    .insert("usage_check_error".into(), Value::Null);
            }
        }
        Err(error) => {
            for component in &mut out {
                component.extra.remove("_usage_symbol_name");
                component.extra.remove("_usage_footprint_name");
                component
                    .extra
                    .insert("used_in_schematic".into(), Value::Bool(false));
                component
                    .extra
                    .insert("used_in_pcb".into(), Value::Bool(false));
                component
                    .extra
                    .insert("usage_check_error".into(), Value::String(error.clone()));
            }
        }
    }
    out.sort_by_key(|a| a.mpn.to_lowercase());
    Ok(out)
}

#[tauri::command]
fn delete_library_resources(
    project: String,
    mpn: String,
    symbol_name: String,
    footprint_name: String,
    provider_part_number: String,
    resources: Vec<String>,
) -> Result<library_resources::DeleteReport, String> {
    library_resources::delete_resources(
        Path::new(&project),
        &mpn,
        &resources,
        &symbol_name,
        &footprint_name,
        &provider_part_number,
    )
}

#[tauri::command]
fn history(limit: usize) -> Result<Vec<ImportRecord>, String> {
    let catalog = Catalog::open(&catalog_path()).map_err(|e| e.to_string())?;
    catalog.list_history(limit).map_err(|e| e.to_string())
}

#[tauri::command]
fn scan_downloads(directory: Option<String>, state: State<'_, AppState>) -> Vec<DownloadCandidate> {
    let dir = directory
        .filter(|d| !d.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(default_downloads_dir);
    let mut watcher = state.downloads.lock().unwrap_or_else(|e| e.into_inner());
    watcher.scan(&dir)
}

#[tauri::command]
fn reset_downloads(state: State<'_, AppState>) {
    let mut watcher = state.downloads.lock().unwrap_or_else(|e| e.into_inner());
    watcher.reset_reported();
}

#[tauri::command]
fn open_external(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Solo se pueden abrir enlaces http o https.".to_string());
    }
    open::that(&url).map_err(|e| format!("No se pudo abrir el enlace: {e}"))
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    let path = PathBuf::from(&path);
    if !path.exists() {
        return Err(format!("La ruta no existe: {}", path.display()));
    }
    open::that(&path).map_err(|e| format!("No se pudo abrir la ruta: {e}"))
}

#[tauri::command]
fn open_kicad(project: String) -> Result<String, String> {
    let root = resolve_project_root(Path::new(&project)).map_err(|e| e.to_string())?;
    let info = project_info(&root).map_err(|e| e.to_string())?;
    let (_, kicad) = kicad_tools();
    let Some(kicad_exe) = kicad else {
        return Err("KiCad no está instalado o no se encontró en PATH. Puedes seguir usando KiparThub para gestionar el catálogo y los archivos del proyecto.".to_string());
    };
    let target = if !info.kicad_pro.is_empty() {
        root.join(&info.kicad_pro)
    } else {
        root.clone()
    };
    Command::new(&kicad_exe)
        .arg(&target)
        .spawn()
        .map_err(|e| format!("No se pudo abrir KiCad: {e}"))?;
    Ok(format!("KiCad abierto con {}", target.display()))
}

#[tauri::command]
fn open_cse(query: Option<String>) -> Result<(), String> {
    let cse = CseProvider::new();
    cse.open_component_page(query.as_deref().unwrap_or(""))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn cse_info() -> kiparthub_cse::CseInfo {
    cse_info_fn()
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            app_info,
            config_status,
            save_api_key,
            clear_api_key,
            cse_credentials_status,
            save_cse_credentials,
            clear_cse_credentials,
            test_cse_connection,
            cse_search,
            cse_download,
            clear_cache,
            recent_projects,
            open_project,
            create_blank_project,
            search_components,
            cancel_search,
            find_alternatives,
            import_component,
            import_datasheet_only,
            inspect_cad,
            preview_cad,
            validate_project,
            validate_3d,
            bom_generate,
            bom_save,
            bom_lookup_mouser,
            bom_import_components,
            bom_load,
            providers_list,
            provider_save,
            provider_delete,
            providers_search,
            farnell_search,
            providers_import,
            quit_app,
            project_components,
            delete_library_resources,
            history,
            scan_downloads,
            reset_downloads,
            open_external,
            open_path,
            open_kicad,
            open_cse,
            cse_info,
        ])
        .run(tauri::generate_context!())
        .expect("error al iniciar KiparThub Desktop");
}

#[allow(dead_code)]
fn _keep_import_default() -> bool {
    import_request_default_download()
}

#[cfg(test)]
mod project_library_tests {
    use super::*;
    use serde_json::json;

    fn test_root(tag: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "kiparthub-project-library-{tag}-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn provider_search_result_maps_to_importable_component() {
        let result = ProviderSearchResult {
            provider_id: 7,
            provider_name: "DigiKey".to_string(),
            provider_kind: "digikey".to_string(),
            mpn: "NE555P".to_string(),
            manufacturer: "Texas Instruments".to_string(),
            description: "Temporizador".to_string(),
            datasheet_url: "https://example.test/ne555.pdf".to_string(),
            product_url: "https://example.test/ne555p".to_string(),
            sku: "296-17005-5-ND".to_string(),
            price_text: "0.52 EUR".to_string(),
            unit_price: Some(0.52),
            currency: "EUR".to_string(),
            stock: Some(1500),
            available: true,
            lifecycle: "active".to_string(),
            lifecycle_label: "Activo".to_string(),
            has_datasheet: true,
            ..Default::default()
        };
        let component = component_from_provider_result(&result);
        assert_eq!(component.provider, "digikey");
        assert_eq!(component.provider_label, "DigiKey");
        assert_eq!(component.mpn, "NE555P");
        assert_eq!(component.provider_part_number, "296-17005-5-ND");
        assert_eq!(component.datasheet_url, "https://example.test/ne555.pdf");
        assert_eq!(component.stock, Some(1500));
        assert_eq!(component.lifecycle, LifecycleStatus::Active);
        assert_eq!(component.price_breaks.len(), 1);
        assert_eq!(component.price_breaks[0].quantity, 1);
        assert_eq!(component.price_breaks[0].price, Some(0.52));
        assert!(!component.has_symbol && !component.has_footprint && !component.has_3d_model);
    }

    #[test]
    fn tauri_requests_accept_the_svelte_contract_field_names() {
        let search: SearchRequest = serde_json::from_value(json!({
            "query": "NE555P",
            "activeOnly": false,
            "includeObsolete": true,
            "requiredResources": ["datasheet"],
            "requireStock": true,
            "sortBy": "stock",
            "requestId": "search-1"
        }))
        .unwrap();
        assert_eq!(search.query, "NE555P");
        assert!(!search.active_only);
        assert!(search.include_obsolete);
        assert_eq!(search.required_resources, vec!["datasheet"]);
        assert!(search.require_stock);
        assert_eq!(search.sort_by, "stock");
        assert_eq!(search.request_id, "search-1");

        let import: ImportRequest = serde_json::from_value(json!({
            "project": "/tmp/proyecto",
            "paths": [],
            "datasheetUrl": "https://example.test/part.pdf",
            "component": null,
            "allowUnadvised": true,
            "allowRestrictedLicense": true,
            "resources": {
                "datasheet": false,
                "symbol": true,
                "footprint": false,
                "model3d": true
            },
            "dryRun": true
        }))
        .unwrap();
        assert_eq!(import.datasheet_url, "https://example.test/part.pdf");
        assert!(import.allow_unadvised);
        assert!(import.allow_restricted_license);
        assert!(!import.resources.datasheet);
        assert!(import.resources.symbol);
        assert!(!import.resources.footprint);
        assert!(import.resources.model3d);
        assert!(import.dry_run);

        let datasheet: ImportDatasheetOnlyRequest = serde_json::from_value(json!({
            "project": "/tmp/proyecto",
            "url": "https://example.test/part.pdf",
            "manufacturer": "Demo",
            "mpn": "AB123"
        }))
        .unwrap();
        assert_eq!(datasheet.mpn, "AB123");
    }

    #[test]
    fn manifest_component_flags_reflect_actual_project_files() {
        let root = test_root("present");
        fs::create_dir_all(root.join("libraries/symbols")).unwrap();
        fs::create_dir_all(root.join("libraries/footprints/KiparThub.pretty")).unwrap();
        fs::create_dir_all(root.join("libraries/3dmodels")).unwrap();
        fs::create_dir_all(root.join("datasheets/Demo")).unwrap();
        fs::write(
            root.join("libraries/symbols/KiparThub.kicad_sym"),
            "(kicad_symbol_lib\n\t(version 20251024)\n\t(symbol \"PART1\"\n\t\t(property \"Reference\" \"U\" (at 0 0 0) (effects (font (size 1.27 1.27))))\n\t)\n)\n",
        )
        .unwrap();
        fs::write(
            root.join("libraries/footprints/KiparThub.pretty/PART1.kicad_mod"),
            "(footprint \"PART1\" (layer \"F.Cu\"))\n",
        )
        .unwrap();
        fs::write(
            root.join("libraries/3dmodels/PART1.step"),
            "ISO-10303-21;\n",
        )
        .unwrap();
        fs::write(root.join("datasheets/Demo/PART1.pdf"), b"%PDF-1.4\n").unwrap();
        let symbol_names = project_symbol_names(&root);
        let footprint_names = project_footprint_names(&root);
        let entry = json!({
            "mpn": "PART1",
            "manufacturer": "Demo",
            "symbol": "libraries/symbols/KiparThub.kicad_sym",
            "symbol_ref": "kiparthub:PART1",
            "footprint": "libraries/footprints/KiparThub.pretty/PART1.kicad_mod",
            "footprint_ref": "kiparthub:PART1",
            "model": "",
            "datasheet_local": "${KIPRJMOD}/datasheets/Demo/PART1.pdf"
        });
        let mut component = Component {
            mpn: "PART1".to_string(),
            ..Default::default()
        };
        apply_manifest_component(
            &mut component,
            &entry,
            "PART1",
            &root,
            &symbol_names,
            &footprint_names,
            &project_model_names(&root),
        );
        assert!(component.has_symbol);
        assert_eq!(component.symbol_name, "PART1");
        assert!(component.has_footprint);
        assert_eq!(component.footprint_name, "PART1");
        assert!(component.has_3d_model);
        assert_eq!(
            component.extra.get("has_local_datasheet"),
            Some(&Value::Bool(true))
        );
        assert_eq!(component.manufacturer, "Demo");

        // Si los archivos desaparecen, los distintivos deben reflejar la ausencia real.
        fs::remove_file(root.join("libraries/3dmodels/PART1.step")).unwrap();
        fs::remove_file(root.join("libraries/footprints/KiparThub.pretty/PART1.kicad_mod"))
            .unwrap();
        fs::remove_file(root.join("datasheets/Demo/PART1.pdf")).unwrap();
        let missing_entry = json!({
            "mpn": "PART1",
            "manufacturer": "Demo",
            "symbol": "libraries/symbols/KiparThub.kicad_sym",
            "symbol_ref": "kiparthub:NOEXISTE",
            "footprint": "libraries/footprints/KiparThub.pretty/NOEXISTE.kicad_mod",
            "footprint_ref": "kiparthub:NOEXISTE",
            "model": "libraries/3dmodels/NOEXISTE.step",
            "datasheet_local": "${KIPRJMOD}/datasheets/Demo/NOEXISTE.pdf"
        });
        let footprint_names = project_footprint_names(&root);
        let mut component = Component {
            mpn: "PART1".to_string(),
            ..Default::default()
        };
        apply_manifest_component(
            &mut component,
            &missing_entry,
            "PART1",
            &root,
            &symbol_names,
            &footprint_names,
            &project_model_names(&root),
        );
        assert!(!component.has_symbol);
        assert!(component.symbol_name.is_empty());
        assert!(!component.has_footprint);
        assert!(component.footprint_name.is_empty());
        assert!(!component.has_3d_model);
        assert!(!component.extra.contains_key("has_local_datasheet"));
        let _ = fs::remove_dir_all(&root);
    }
}
