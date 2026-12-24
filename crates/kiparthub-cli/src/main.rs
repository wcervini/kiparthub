use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, ExitCode};

use clap::{Parser, Subcommand, ValueEnum};
use kiparthub_cad::archive::{read_import_paths, ArchiveLimits};
use kiparthub_cad::downloads::{project_cse_download_dir, DownloadWatcher};
use kiparthub_cad::importer::{manual_component_from_bundle, ImportOptions, ProjectImporter};
use kiparthub_cad::validate::{validate_3d, validate_project};
use kiparthub_core::cache::Cache;
use kiparthub_core::catalog::Catalog;
use kiparthub_core::config::{cache_dir, catalog_path, config_dir, data_dir, Config};
use kiparthub_core::filters::apply_filters;
use kiparthub_core::lifecycle::{lifecycle_warning, status_label};
use kiparthub_core::models::{now_iso, Component, FilterOptions, ImportRecord, LifecycleStatus};
use kiparthub_core::{KiparThubError, Result, APP_NAME, VERSION};
use kiparthub_cse::{component_from_cse_part, CsePart, CseProvider};
use kiparthub_kicad::bom::{bom_to_csv, detect_schematic, generate_bom, write_bom_csv};
use kiparthub_mouser::bom_lookup::enrich_bom_rows;
use kiparthub_mouser::MouserProvider;
use serde_json::{json, Value};

#[derive(Debug, Parser)]
#[command(
    name = "kiparthub",
    version = VERSION,
    about = "KiparThub Desktop — búsqueda multi-proveedor e importación CAD a proyectos KiCad",
    long_about = "Interfaz de línea de comandos de KiparThub Desktop. \
                  Mensajes en español; códigos de salida: 0 éxito, 1 error general, \
                  2 índice/rango inválido, 3 confirmación requerida, 4 licencia restrictiva."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Clone, ValueEnum)]
enum ProviderArg {
    Mouser,
    Cse,
}

#[derive(Debug, Clone, ValueEnum)]
enum ModeArg {
    Auto,
    Reference,
    Keyword,
}

#[derive(Debug, Clone, ValueEnum)]
enum SortArg {
    Relevance,
    Lifecycle,
    Availability,
    Resources,
}

impl SortArg {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Relevance => "relevance",
            Self::Lifecycle => "lifecycle",
            Self::Availability => "availability",
            Self::Resources => "resources",
        }
    }
}

impl ModeArg {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Reference => "reference",
            Self::Keyword => "keyword",
        }
    }
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Buscar componentes en un proveedor
    Search {
        query: String,
        #[arg(long, value_enum, default_value_t = ProviderArg::Mouser)]
        provider: ProviderArg,
        #[arg(long, default_value = "")]
        manufacturer: String,
        #[arg(long, value_enum, default_value_t = ModeArg::Auto)]
        mode: ModeArg,
        #[arg(long, default_value_t = 25)]
        limit: usize,
        /// Incluir NRND/EOL/estado desconocido con advertencia
        #[arg(long)]
        show_warnings: bool,
        /// Incluir también obsoletos y descatalogados
        #[arg(long)]
        show_all: bool,
        /// Exigir recursos: datasheet,symbol,footprint,3d_model
        #[arg(long)]
        require: Option<String>,
        #[arg(long)]
        stock: bool,
        #[arg(long, value_enum, default_value_t = SortArg::Relevance)]
        sort: SortArg,
        #[arg(long)]
        json: bool,
    },
    /// Buscar e importar un resultado (índice 1-based)
    Import {
        query: String,
        #[arg(long)]
        project: PathBuf,
        /// ZIP/archivos CAD de CSE/SamacSys para adjuntar
        #[arg(long)]
        cad: Option<PathBuf>,
        #[arg(long, default_value = "")]
        manufacturer: String,
        #[arg(long, value_enum, default_value_t = ModeArg::Auto)]
        mode: ModeArg,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long, default_value_t = 1)]
        index: usize,
        #[arg(long)]
        show_warnings: bool,
        #[arg(long)]
        confirm: bool,
        #[arg(long)]
        allow_restricted_license: bool,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        no_download: bool,
        #[arg(long)]
        json: bool,
    },
    /// Importar un ZIP o archivos KiCad locales (CSE/SamacSys)
    ImportFile {
        paths: Vec<PathBuf>,
        #[arg(long)]
        project: PathBuf,
        #[arg(long, default_value = "")]
        mpn: String,
        #[arg(long, default_value = "")]
        manufacturer: String,
        #[arg(long, default_value = "")]
        description: String,
        #[arg(long, default_value = "")]
        datasheet_url: String,
        /// Confirmar importación desaconsejada o licencia restrictiva
        #[arg(long)]
        confirm: bool,
        #[arg(long)]
        allow_restricted_license: bool,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        no_download: bool,
        #[arg(long)]
        json: bool,
    },
    /// Validar proyecto, rutas portables, tablas y recursos
    ValidateProject {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Generar la lista de materiales (BOM) desde el esquemático KiCad
    Bom {
        #[arg(long)]
        project: PathBuf,
        /// Esquemático .kicad_sch concreto (por defecto el principal del proyecto)
        #[arg(long)]
        schematic: Option<PathBuf>,
        /// Guardar el CSV en esta ruta (si se omite, se imprime por stdout)
        #[arg(long)]
        output: Option<PathBuf>,
        /// Consultar Mouser para añadir SKU, stock, estado, URL y precio unitario
        #[arg(long)]
        lookup_mouser: bool,
        #[arg(long)]
        json: bool,
    },
    /// Validar una huella y un modelo 3D
    #[command(name = "validate-3d")]
    Validate3d {
        footprint: PathBuf,
        #[arg(long)]
        model: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Inspeccionar un ZIP o archivos CAD sin importarlos
    Component {
        #[command(subcommand)]
        command: ComponentCommand,
    },
    /// Proyectos recientes / biblioteca local
    Project {
        #[command(subcommand)]
        command: ProjectCommand,
    },
    /// Historial de importaciones
    History {
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Component Search Engine (búsqueda, descarga KiCad y prueba de cuenta)
    Cse {
        #[command(subcommand)]
        command: CseCommand,
    },
    /// Configuración, clave de API y caché
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Abrir KiparThub Desktop (requiere el binario compilado)
    Desktop,
}

#[derive(Debug, Subcommand)]
enum CseCommand {
    /// Buscar componentes en el catálogo público de Component Search Engine
    Search {
        query: String,
        #[arg(long)]
        json: bool,
    },
    /// Descargar el ZIP KiCad autenticado e importarlo al proyecto
    Download {
        part_id: String,
        #[arg(long)]
        project: PathBuf,
        #[arg(long, default_value = "")]
        mpn: String,
        #[arg(long, default_value = "")]
        manufacturer: String,
        #[arg(long, default_value = "")]
        description: String,
        #[arg(long, default_value = "")]
        datasheet_url: String,
        #[arg(long, default_value = "")]
        package: String,
        #[arg(long)]
        has_3d_model: bool,
        #[arg(long)]
        confirm: bool,
        #[arg(long)]
        allow_restricted_license: bool,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        no_download: bool,
        #[arg(long)]
        json: bool,
    },
    /// Probar que las credenciales CSE descargan un ZIP KiCad válido
    Test {
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ComponentCommand {
    /// Inspeccionar y clasificar un ZIP/archivos CAD
    Inspect {
        paths: Vec<PathBuf>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ProjectCommand {
    /// Listar proyectos recientes
    List {
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Listar componentes importados de un proyecto
    Components {
        #[arg(long)]
        project: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Crear un proyecto KiCad en blanco con su biblioteca local
    Create {
        /// Carpeta destino donde se creará la carpeta del proyecto
        #[arg(long)]
        parent: PathBuf,
        /// Nombre del proyecto y de su carpeta
        #[arg(long)]
        name: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ConfigCommand {
    /// Mostrar rutas y estado de la configuración (sin mostrar la clave)
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Guardar la clave de Mouser en la base de datos global (cifrada)
    SetKey {
        /// Clave (si se omite, se lee de la entrada estándar)
        #[arg(long)]
        key: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Borrar la clave de Mouser configurada
    ClearKey {
        #[arg(long)]
        json: bool,
    },
    /// Guardar la cuenta de Component Search Engine en la base de datos global (cifrada)
    SetCse {
        #[arg(long)]
        email: String,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Borrar la cuenta de Component Search Engine configurada
    ClearCse {
        #[arg(long)]
        json: bool,
    },
    /// Limpiar la caché de consultas y componentes consultados (no borra proyectos)
    ClearCache {
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("Error: {err}");
            ExitCode::from(err.exit_code() as u8)
        }
    }
}

fn run(cli: Cli) -> Result<u8> {
    match cli.command {
        Commands::Search {
            query,
            provider,
            manufacturer,
            mode,
            limit,
            show_warnings,
            show_all,
            require,
            stock,
            sort,
            json,
        } => cmd_search(
            &query,
            provider,
            &manufacturer,
            mode.as_str(),
            limit,
            show_warnings,
            show_all,
            require.as_deref(),
            stock,
            sort.as_str(),
            json,
        ),
        Commands::Import {
            query,
            project,
            cad,
            manufacturer,
            mode,
            limit,
            index,
            show_warnings,
            confirm,
            allow_restricted_license,
            dry_run,
            no_download,
            json,
        } => cmd_import(
            &query,
            &project,
            cad,
            &manufacturer,
            mode.as_str(),
            limit,
            index,
            show_warnings,
            confirm,
            allow_restricted_license,
            dry_run,
            no_download,
            json,
        ),
        Commands::ImportFile {
            paths,
            project,
            mpn,
            manufacturer,
            description,
            datasheet_url,
            confirm,
            allow_restricted_license,
            dry_run,
            no_download,
            json,
        } => cmd_import_file(
            &paths,
            &project,
            &mpn,
            &manufacturer,
            &description,
            &datasheet_url,
            confirm,
            allow_restricted_license,
            dry_run,
            no_download,
            json,
        ),
        Commands::ValidateProject { project, json } => cmd_validate_project(&project, json),
        Commands::Bom {
            project,
            schematic,
            output,
            lookup_mouser,
            json,
        } => cmd_bom(
            &project,
            schematic.as_deref(),
            output.as_deref(),
            lookup_mouser,
            json,
        ),
        Commands::Validate3d {
            footprint,
            model,
            json,
        } => cmd_validate_3d(&footprint, model.as_deref(), json),
        Commands::Component { command } => match command {
            ComponentCommand::Inspect { paths, json } => cmd_inspect(&paths, json),
        },
        Commands::Project { command } => cmd_project(command),
        Commands::History { limit, json } => cmd_history(limit, json),
        Commands::Cse { command } => cmd_cse(command),
        Commands::Config { command } => cmd_config(command),
        Commands::Desktop => cmd_desktop(),
    }
}

fn print_json(value: &Value) -> Result<()> {
    println!(
        "{}",
        serde_json::to_string_pretty(value)
            .map_err(|e| KiparThubError::validation(format!("No se pudo serializar JSON: {e}")))?
    );
    Ok(())
}

fn build_filters(
    show_warnings: bool,
    show_all: bool,
    require: Option<&str>,
    stock: bool,
    sort: &str,
) -> Result<FilterOptions> {
    let mut active_only = true;
    let mut include_obsolete = false;
    if show_warnings || show_all {
        active_only = false;
    }
    if show_all {
        include_obsolete = true;
    }
    let mut required = BTreeSet::new();
    if let Some(list) = require {
        for part in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if !matches!(part, "datasheet" | "symbol" | "footprint" | "3d_model") {
                return Err(KiparThubError::validation(format!(
                    "Recurso desconocido: {part}. Usa: datasheet, footprint, 3d_model, symbol"
                )));
            }
            required.insert(part.to_string());
        }
    }
    Ok(FilterOptions {
        active_only,
        include_obsolete,
        required_resources: required,
        require_stock: stock,
        sort_by: sort.to_string(),
    })
}

fn save_components_to_catalog(components: &[Component]) {
    for component in components {
        if let Ok(catalog) = Catalog::open(&catalog_path()) {
            let _ = catalog.upsert_component(component);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn cmd_search(
    query: &str,
    provider: ProviderArg,
    manufacturer: &str,
    mode: &str,
    limit: usize,
    show_warnings: bool,
    show_all: bool,
    require: Option<&str>,
    stock: bool,
    sort: &str,
    json: bool,
) -> Result<u8> {
    let filters = build_filters(show_warnings, show_all, require, stock, sort)?;
    match provider {
        ProviderArg::Cse => {
            let provider = CseProvider::new();
            let parts = provider.search_parts(query)?;
            if json {
                print_json(&json!({
                    "provider": "cse",
                    "supports_search": true,
                    "total_raw": parts.len(),
                    "results": parts,
                    "note": "La descarga del ZIP KiCad requiere cuenta CSE: usa `kiparthub cse download` o la app."
                }))?;
                return Ok(0);
            }
            if parts.is_empty() {
                println!("No se encontraron componentes en Component Search Engine.");
                return Ok(0);
            }
            for (index, part) in parts.iter().enumerate() {
                println!(
                    "{}. {} — {} [PartID {}]",
                    index + 1,
                    if part.mpn.is_empty() {
                        "(sin MPN)"
                    } else {
                        &part.mpn
                    },
                    if part.manufacturer.is_empty() {
                        "fabricante desconocido"
                    } else {
                        &part.manufacturer
                    },
                    part.part_id
                );
                if !part.description.is_empty() {
                    println!("   {}", part.description);
                }
                println!(
                    "   3D: {} | Datasheet: {}",
                    if part.has_3d_model { "sí" } else { "no" },
                    if part.datasheet_url.is_empty() {
                        "no"
                    } else {
                        &part.datasheet_url
                    }
                );
            }
            println!("Usa `kiparthub cse download <PART_ID> --project <ruta>` con tu cuenta CSE configurada.");
            Ok(0)
        }
        ProviderArg::Mouser => {
            let config = Config::load()?;
            let provider = MouserProvider::new(config);
            let components = provider.search(query, manufacturer, mode, limit)?;
            let from_cache = provider.last_search_from_cache();
            save_components_to_catalog(&components);
            let outcome = apply_filters(components, &filters, "mouser", "", from_cache);
            if json {
                print_json(&serde_json::to_value(&outcome).map_err(|e| {
                    KiparThubError::validation(format!("No se pudo serializar el resultado: {e}"))
                })?)?;
                return Ok(0);
            }
            for notice in &outcome.hidden_notices {
                println!("Aviso: {notice}");
            }
            if outcome.results.is_empty() {
                println!("No se encontraron componentes para los filtros seleccionados.");
                return Ok(0);
            }
            for (index, c) in outcome.results.iter().enumerate() {
                println!(
                    "{}. [{}] {} — {}",
                    index + 1,
                    status_label(c.lifecycle),
                    c.mpn,
                    if c.manufacturer.is_empty() {
                        "fabricante desconocido"
                    } else {
                        &c.manufacturer
                    }
                );
                println!(
                    "   {}",
                    if c.description.is_empty() {
                        "sin descripción"
                    } else {
                        &c.description
                    }
                );
                println!(
                    "   Stock: {} | Precio: {} | Recursos: {}",
                    c.stock
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| "s/d".to_string()),
                    c.price_summary(),
                    c.resources_summary()
                );
                if !c.package_name().is_empty() {
                    println!("   Encapsulado: {}", c.package_name());
                }
                if !c.lead_time.is_empty() {
                    println!("   Plazo de entrega: {}", c.lead_time);
                }
                if c.has_datasheet() {
                    println!("   Datasheet: {}", c.datasheet_url);
                }
                if !c.purchase_url.is_empty() {
                    println!("   Compra: {}", c.purchase_url);
                }
                if !c.suggested_replacements.is_empty() {
                    println!(
                        "   Alternativas sugeridas: {}",
                        c.suggested_replacements.join(", ")
                    );
                }
            }
            if outcome.from_cache {
                println!("(resultados desde caché)");
            }
            Ok(0)
        }
    }
}

fn record_import(
    catalog: &Catalog,
    component: &Component,
    report: &kiparthub_core::models::ImportReport,
) {
    let _ = catalog.mark_imported(component);
    let record = ImportRecord {
        component_key: component.key(),
        mpn: component.mpn.clone(),
        manufacturer: component.manufacturer.clone(),
        project_dir: report.project_dir.clone(),
        imported_at: report.imported_at.clone(),
        provider: component.provider.clone(),
        lifecycle: component.lifecycle,
        report: report.clone(),
        ..Default::default()
    };
    let _ = catalog.record_import(&record);
}

#[allow(clippy::too_many_arguments)]
fn cmd_import(
    query: &str,
    project: &Path,
    cad: Option<PathBuf>,
    manufacturer: &str,
    mode: &str,
    limit: usize,
    index: usize,
    show_warnings: bool,
    confirm: bool,
    allow_restricted_license: bool,
    dry_run: bool,
    no_download: bool,
    json: bool,
) -> Result<u8> {
    let config = Config::load()?;
    let provider = MouserProvider::new(config);
    let components = provider.search(query, manufacturer, mode, limit)?;
    save_components_to_catalog(&components);
    let filters = FilterOptions {
        active_only: !show_warnings,
        include_obsolete: false,
        ..Default::default()
    };
    let outcome = apply_filters(components, &filters, "mouser", "", false);
    if index == 0 || index > outcome.results.len() {
        return Err(KiparThubError::IndexOutOfRange(format!(
            "Índice {index} fuera de rango; hay {} resultado(s) disponibles.",
            outcome.results.len()
        )));
    }
    let mut component = outcome.results[index - 1].clone();
    let bundle = match cad {
        Some(path) => Some(read_import_paths(&[path], &ArchiveLimits::default())?),
        None => None,
    };
    let importer = ProjectImporter::new(project)?;
    let options = ImportOptions {
        allow_unadvised: confirm,
        allow_restricted_license,
        download_datasheets: !no_download,
        dry_run,
    };
    if !confirm && kiparthub_core::lifecycle::requires_confirmation(component.lifecycle) {
        let _ = confirm;
    }
    if let Some(b) = &bundle {
        if component.mpn.trim().is_empty() {
            component.mpn = b.mpn.clone();
        }
        if component.has_symbol || component.has_footprint || component.has_3d_model {
            // Se conservan los recursos detectados por el importador.
        }
    }
    let report = importer.import_component(&component, bundle.as_ref(), &options)?;
    if !dry_run {
        if let Ok(catalog) = Catalog::open(&catalog_path()) {
            record_import(&catalog, &component, &report);
        }
    }
    if json {
        print_json(&serde_json::to_value(&report).map_err(|e| {
            KiparThubError::validation(format!("No se pudo serializar el informe: {e}"))
        })?)?;
    } else {
        println!("{}", report.summary());
    }
    Ok(0)
}

#[allow(clippy::too_many_arguments)]
fn cmd_import_file(
    paths: &[PathBuf],
    project: &Path,
    mpn: &str,
    manufacturer: &str,
    description: &str,
    datasheet_url: &str,
    confirm: bool,
    allow_restricted_license: bool,
    dry_run: bool,
    no_download: bool,
    json: bool,
) -> Result<u8> {
    let bundle = read_import_paths(paths, &ArchiveLimits::default())?;
    let component =
        manual_component_from_bundle(&bundle, mpn, manufacturer, description, datasheet_url)?;
    let importer = ProjectImporter::new(project)?;
    let options = ImportOptions {
        allow_unadvised: confirm,
        allow_restricted_license: allow_restricted_license || confirm,
        download_datasheets: !no_download,
        dry_run,
    };
    let report = importer.import_component(&component, Some(&bundle), &options)?;
    if !dry_run {
        if let Ok(catalog) = Catalog::open(&catalog_path()) {
            record_import(&catalog, &component, &report);
        }
    }
    if json {
        print_json(&serde_json::to_value(&report).map_err(|e| {
            KiparThubError::validation(format!("No se pudo serializar el informe: {e}"))
        })?)?;
    } else {
        println!("{}", report.summary());
    }
    Ok(0)
}

fn cmd_validate_project(project: &Path, json: bool) -> Result<u8> {
    let report = validate_project(project)?;
    if json {
        print_json(&serde_json::to_value(&report).map_err(|e| {
            KiparThubError::validation(format!("No se pudo serializar la validación: {e}"))
        })?)?;
    } else {
        println!("{}", report.text());
    }
    Ok(if report.ok { 0 } else { 1 })
}

fn cmd_bom(
    project: &Path,
    schematic: Option<&Path>,
    output: Option<&Path>,
    lookup_mouser: bool,
    json: bool,
) -> Result<u8> {
    let root = kiparthub_kicad::project::resolve_project_root(project)?;
    let schematic_path = match schematic {
        Some(path) => {
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                root.join(path)
            }
        }
        None => detect_schematic(&root)?,
    };
    let mut document = generate_bom(&schematic_path)?;
    let mut matched = 0usize;
    let mut not_found = 0usize;
    if lookup_mouser {
        let config = Config::load()?;
        let provider = MouserProvider::new(config);
        let result = enrich_bom_rows(&provider, &mut document.rows)?;
        matched = result.matched;
        not_found = result.not_found;
        document.warnings.extend(result.warnings);
    }
    let output_path = output.map(|path| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            root.join(path)
        }
    });
    if let Some(path) = &output_path {
        write_bom_csv(path, &document.rows)?;
    }
    if json {
        let payload = json!({
            "schematic": document.schematic,
            "output": output_path.as_ref().map(|p| p.to_string_lossy().to_string()),
            "count": document.rows.len(),
            "matched_mouser": matched,
            "not_found_mouser": not_found,
            "warnings": document.warnings,
            "rows": document.rows,
        });
        print_json(&payload)?;
    } else if let Some(path) = &output_path {
        println!(
            "BOM guardada en {} ({} línea(s), {} componente(s) agrupado(s)).",
            path.display(),
            document.rows.len(),
            document.rows.iter().map(|r| r.quantity).sum::<u32>()
        );
        if lookup_mouser {
            println!("Mouser: {matched} coincidencia(s), {not_found} sin coincidencia.");
        }
        for warning in &document.warnings {
            eprintln!("Aviso: {warning}");
        }
    } else {
        print!("{}", bom_to_csv(&document.rows));
    }
    Ok(0)
}

fn cmd_validate_3d(footprint: &Path, model: Option<&Path>, json: bool) -> Result<u8> {
    let checks = validate_3d(footprint, model)?;
    let ok = checks.iter().all(|c| c.ok);
    if json {
        print_json(&json!({"ok": ok, "checks": checks}))?;
    } else {
        for check in &checks {
            println!(
                "{}: {}",
                if check.ok { "OK" } else { "ERROR" },
                check.message
            );
        }
    }
    Ok(if ok { 0 } else { 1 })
}

fn cmd_inspect(paths: &[PathBuf], json: bool) -> Result<u8> {
    let bundle = read_import_paths(paths, &ArchiveLimits::default())?;
    let summary = bundle.summary();
    if json {
        print_json(&serde_json::to_value(&summary).map_err(|e| {
            KiparThubError::validation(format!("No se pudo serializar la inspección: {e}"))
        })?)?;
    } else {
        println!(
            "MPN: {}",
            if summary.mpn.is_empty() {
                "desconocido"
            } else {
                &summary.mpn
            }
        );
        println!(
            "Fabricante: {}",
            if summary.manufacturer.is_empty() {
                "desconocido"
            } else {
                &summary.manufacturer
            }
        );
        if !summary.description.is_empty() {
            println!("Descripción: {}", summary.description);
        }
        println!(
            "Recursos: símbolo={} huella={} modelo3D={} datasheet={}",
            if summary.has_symbol { "sí" } else { "no" },
            if summary.has_footprint { "sí" } else { "no" },
            if summary.has_3d_model { "sí" } else { "no" },
            if summary.has_datasheet { "sí" } else { "no" }
        );
        if !summary.symbol_name.is_empty() {
            println!("Símbolo: {}", summary.symbol_name);
        }
        if !summary.footprint_name.is_empty() {
            println!("Huella: {}", summary.footprint_name);
        }
        if !summary.model_filename.is_empty() {
            println!("Modelo 3D: {}", summary.model_filename);
        }
        if !summary.datasheet_filename.is_empty() {
            println!("Datasheet: {}", summary.datasheet_filename);
        }
        if summary.license_restricted {
            println!("Licencia: RESTRINGIDA (requiere confirmación explícita)");
        }
        for warning in &summary.warnings {
            println!("Aviso: {warning}");
        }
    }
    Ok(0)
}

fn cmd_project(command: ProjectCommand) -> Result<u8> {
    match command {
        ProjectCommand::List { limit, json } => {
            let catalog = Catalog::open(&catalog_path())?;
            let projects = catalog.recent_projects(limit)?;
            if json {
                print_json(&serde_json::to_value(&projects).map_err(|e| {
                    KiparThubError::validation(format!("No se pudo serializar: {e}"))
                })?)?;
            } else if projects.is_empty() {
                println!("No hay proyectos recientes.");
            } else {
                for project in projects {
                    println!(
                        "{} — {} ({})",
                        project.name, project.path, project.last_opened_at
                    );
                }
            }
            Ok(0)
        }
        ProjectCommand::Components { project, json } => {
            let root = kiparthub_kicad::project::resolve_project_root(&project)?;
            let catalog = Catalog::open(&catalog_path())?;
            let components = catalog.components_for_project(&root.to_string_lossy())?;
            if json {
                print_json(&serde_json::to_value(&components).map_err(|e| {
                    KiparThubError::validation(format!("No se pudo serializar: {e}"))
                })?)?;
            } else if components.is_empty() {
                println!("Sin componentes importados registrados para este proyecto.");
            } else {
                for c in components {
                    println!(
                        "{} — {} [{}]",
                        c.mpn,
                        if c.manufacturer.is_empty() {
                            "fabricante desconocido"
                        } else {
                            &c.manufacturer
                        },
                        status_label(c.lifecycle)
                    );
                }
            }
            Ok(0)
        }
        ProjectCommand::Create { parent, name, json } => {
            let info = kiparthub_kicad::blank_project::create_blank_project(&parent, &name)?;
            let catalog = Catalog::open(&catalog_path())?;
            let _ = catalog.touch_project(&info.path, &info.name);
            if json {
                print_json(&serde_json::to_value(&info).map_err(|e| {
                    KiparThubError::validation(format!("No se pudo serializar: {e}"))
                })?)?;
            } else {
                println!("Proyecto creado: {} — {}", info.name, info.path);
                println!("  {}", info.kicad_pro);
                for sch in &info.kicad_sch {
                    println!("  {sch}");
                }
                for pcb in &info.kicad_pcb {
                    println!("  {pcb}");
                }
                println!("  sym-lib-table / fp-lib-table con la biblioteca local tecnokey");
            }
            Ok(0)
        }
    }
}

fn cmd_history(limit: usize, json: bool) -> Result<u8> {
    let catalog = Catalog::open(&catalog_path())?;
    let history = catalog.list_history(limit)?;
    if json {
        print_json(&serde_json::to_value(&history).map_err(|e| {
            KiparThubError::validation(format!("No se pudo serializar el historial: {e}"))
        })?)?;
    } else if history.is_empty() {
        println!("Historial vacío.");
    } else {
        for item in history {
            println!(
                "#{} {} — {} [{}] proyecto: {} ({})",
                item.id,
                item.mpn,
                if item.manufacturer.is_empty() {
                    "fabricante desconocido"
                } else {
                    &item.manufacturer
                },
                status_label(item.lifecycle),
                item.project_dir,
                item.imported_at
            );
        }
    }
    Ok(0)
}

fn cmd_cse(command: CseCommand) -> Result<u8> {
    let provider = CseProvider::new();
    match command {
        CseCommand::Search { query, json } => {
            let parts = provider.search_parts(&query)?;
            if json {
                print_json(&json!({"provider": "cse", "query": query, "results": parts}))?;
            } else if parts.is_empty() {
                println!("No se encontraron componentes en Component Search Engine.");
            } else {
                for (index, part) in parts.iter().enumerate() {
                    println!(
                        "{}. {} — {} [PartID {}]",
                        index + 1,
                        if part.mpn.is_empty() {
                            "(sin MPN)"
                        } else {
                            &part.mpn
                        },
                        if part.manufacturer.is_empty() {
                            "fabricante desconocido"
                        } else {
                            &part.manufacturer
                        },
                        part.part_id
                    );
                    if !part.description.is_empty() {
                        println!("   {}", part.description);
                    }
                    println!(
                        "   3D: {} | Datasheet: {}",
                        if part.has_3d_model { "sí" } else { "no" },
                        if part.datasheet_url.is_empty() {
                            "no"
                        } else {
                            &part.datasheet_url
                        }
                    );
                }
            }
            Ok(0)
        }
        CseCommand::Test { json } => {
            let config = Config::load()?;
            let (email, password) = config.require_cse_credentials()?;
            let max_bytes = config.max_download_mb.max(1) * 1024 * 1024;
            let result = provider.test_credentials(&email, &password, max_bytes)?;
            if json {
                print_json(&serde_json::to_value(&result).map_err(|e| {
                    KiparThubError::validation(format!("No se pudo serializar el resultado: {e}"))
                })?)?;
            } else {
                println!("{}", result.message);
            }
            Ok(0)
        }
        CseCommand::Download {
            part_id,
            project,
            mpn,
            manufacturer,
            description,
            datasheet_url,
            package,
            has_3d_model,
            confirm,
            allow_restricted_license,
            dry_run,
            no_download,
            json,
        } => {
            let config = Config::load()?;
            let (email, password) = config.require_cse_credentials()?;
            let max_bytes = config.max_download_mb.max(1) * 1024 * 1024;
            let destination = project_cse_download_dir(&project)?;
            let downloaded = provider.download_to_file(
                &part_id,
                &mpn,
                &email,
                &password,
                &destination,
                max_bytes,
            )?;
            let final_mpn = if !mpn.trim().is_empty() {
                mpn.trim().to_string()
            } else if !downloaded.summary.mpn.is_empty() {
                downloaded.summary.mpn.clone()
            } else {
                part_id.clone()
            };
            let part = CsePart {
                part_id: part_id.clone(),
                mpn: final_mpn,
                manufacturer: if manufacturer.is_empty() {
                    downloaded.summary.manufacturer.clone()
                } else {
                    manufacturer
                },
                description: if description.is_empty() {
                    downloaded.summary.description.clone()
                } else {
                    description
                },
                datasheet_url: if datasheet_url.is_empty() {
                    downloaded.summary.datasheet_url.clone()
                } else {
                    datasheet_url
                },
                package,
                has_3d_model: has_3d_model || downloaded.summary.has_3d_model,
                ..Default::default()
            };
            let mut component = component_from_cse_part(&part);
            component.has_symbol = downloaded.summary.has_symbol;
            component.has_footprint = downloaded.summary.has_footprint;
            component.has_3d_model = downloaded.summary.has_3d_model;
            let bundle = read_import_paths(
                &[PathBuf::from(&downloaded.path)],
                &ArchiveLimits::default(),
            )?;
            let importer = ProjectImporter::new(&project)?;
            let options = ImportOptions {
                allow_unadvised: confirm,
                allow_restricted_license: allow_restricted_license || confirm,
                download_datasheets: !no_download,
                dry_run,
            };
            let report = importer.import_component(&component, Some(&bundle), &options)?;
            if !dry_run {
                if let Ok(catalog) = Catalog::open(&catalog_path()) {
                    record_import(&catalog, &component, &report);
                }
            }
            if json {
                print_json(&serde_json::to_value(&report).map_err(|e| {
                    KiparThubError::validation(format!("No se pudo serializar el informe: {e}"))
                })?)?;
            } else {
                println!("{}", report.summary());
            }
            Ok(0)
        }
    }
}

fn cmd_config(command: ConfigCommand) -> Result<u8> {
    match command {
        ConfigCommand::Status { json } => {
            let mut config = Config::load()?;
            let _ = config.migrate_legacy_credentials();
            let payload = json!({
                "config_dir": config_dir().to_string_lossy(),
                "cache_dir": cache_dir().to_string_lossy(),
                "data_dir": data_dir().to_string_lossy(),
                "config_path": config.config_path.to_string_lossy(),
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
                "version": VERSION,
            });
            if json {
                print_json(&payload)?;
            } else {
                println!("{APP_NAME} {VERSION}");
                println!("Configuración: {}", config.config_path.display());
                println!("Caché: {}", cache_dir().display());
                println!("Datos: {}", data_dir().display());
                println!(
                    "Clave de Mouser configurada: {} ({})",
                    if config.mouser_api_key.is_empty() {
                        "no"
                    } else {
                        "sí"
                    },
                    config.key_source.label()
                );
                println!(
                    "Cuenta de Component Search Engine: {} ({})",
                    if config.has_cse_credentials() {
                        format!("sí, {}", config.cse_email)
                    } else {
                        "no configurada".to_string()
                    },
                    config.cse_credential_source.label()
                );
                println!(
                    "Timeout: {} s | Caché: {} ({} s) | Descarga máx.: {} MB",
                    config.request_timeout_seconds,
                    if config.cache_enabled {
                        "activada"
                    } else {
                        "desactivada"
                    },
                    config.cache_ttl_seconds,
                    config.max_download_mb
                );
                println!("Directorio de datos: {}", data_dir().display());
            }
            Ok(0)
        }
        ConfigCommand::SetKey { key, json } => {
            let value = match key {
                Some(value) => value,
                None => {
                    let mut input = String::new();
                    std::io::stdin().read_to_string(&mut input)?;
                    input.trim().to_string()
                }
            };
            if value.trim().is_empty() {
                return Err(KiparThubError::validation(
                    "La clave de API no puede estar vacía.",
                ));
            }
            let mut config = Config::load()?;
            let source = config.save_api_key(&value)?;
            if json {
                print_json(&json!({"ok": true, "source": source.label()}))?;
            } else {
                println!("Clave de Mouser guardada en: {}", source.label());
            }
            Ok(0)
        }
        ConfigCommand::ClearKey { json } => {
            let mut config = Config::load()?;
            config.save_api_key("")?;
            if json {
                print_json(&json!({"ok": true}))?;
            } else {
                println!("Clave de Mouser eliminada.");
            }
            Ok(0)
        }
        ConfigCommand::SetCse {
            email,
            password,
            json,
        } => {
            let password_value = match password {
                Some(value) => value,
                None => {
                    let mut input = String::new();
                    std::io::stdin().read_to_string(&mut input)?;
                    input.trim_end_matches(['\r', '\n']).to_string()
                }
            };
            let mut config = Config::load()?;
            let source = config.save_cse_credentials(&email, &password_value)?;
            if json {
                print_json(&json!({
                    "ok": true,
                    "source": source.label(),
                    "email": email.trim(),
                }))?;
            } else {
                println!(
                    "Cuenta de Component Search Engine guardada para {} en: {}",
                    email.trim(),
                    source.label()
                );
            }
            Ok(0)
        }
        ConfigCommand::ClearCse { json } => {
            let mut config = Config::load()?;
            config.clear_cse_credentials()?;
            if json {
                print_json(&json!({"ok": true}))?;
            } else {
                println!("Cuenta de Component Search Engine eliminada.");
            }
            Ok(0)
        }
        ConfigCommand::ClearCache { json } => {
            let cache = Cache::from_default_dir(600, true);
            let removed_files = cache.clear();
            let removed_rows = Catalog::open(&catalog_path())?
                .clear_consulted_cache()
                .unwrap_or(0);
            if json {
                print_json(&json!({
                    "ok": true,
                    "removed_cache_files": removed_files,
                    "removed_consulted_components": removed_rows,
                    "note": "No se borraron proyectos ni recursos importados."
                }))?;
            } else {
                println!(
                    "Caché limpiada: {} archivo(s), {} componente(s) consultado(s). No se borraron proyectos ni recursos importados.",
                    removed_files, removed_rows
                );
            }
            Ok(0)
        }
    }
}

fn cmd_desktop() -> Result<u8> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    for var in ["KIPARTHUB_DESKTOP_BIN", "TECNOKEY_DESKTOP_BIN"] {
        if let Ok(bin) = std::env::var(var) {
            if !bin.trim().is_empty() {
                candidates.push(PathBuf::from(bin));
            }
        }
    }
    if let Ok(current) = std::env::current_exe() {
        if let Some(dir) = current.parent() {
            for name in ["kiparthub-desktop", "kiparthub-desktop.exe"] {
                candidates.push(dir.join(name));
            }
            if let Some(parent) = dir.parent() {
                candidates.push(parent.join("release").join("kiparthub-desktop"));
            }
        }
    }
    for candidate in candidates {
        if candidate.is_file() {
            let mut command = ProcessCommand::new(&candidate);
            if let Some(project) = std::env::args().find(|a| a == "--project") {
                let _ = project;
            }
            let status = command.spawn().map_err(|e| {
                KiparThubError::Config(format!("No se pudo abrir KiparThub Desktop: {e}"))
            })?;
            let _ = status.id();
            return Ok(0);
        }
    }
    Err(KiparThubError::Config(
        "No se encontró el ejecutable kiparthub-desktop. Compila con `cargo build --release -p kiparthub-desktop` o define KIPARTHUB_DESKTOP_BIN."
            .to_string(),
    ))
}

// Referencias usadas para mantener funciones públicas disponibles en la CLI.
#[allow(dead_code)]
fn _keep_imports() {
    let _ = DownloadWatcher::new();
    let _ = now_iso();
    let _ = lifecycle_warning(LifecycleStatus::Nrnd);
}
