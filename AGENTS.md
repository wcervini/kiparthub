# AGENTS.md — KiparThub Desktop

Aplicación de escritorio independiente en **Rust + Tauri 2 + Svelte 5/TypeScript** (interfaz y
mensajes en español) para buscar componentes en múltiples proveedores (Mouser, DigiKey,
Component Search Engine/SamacSys y genéricos), gestionar recursos CAD e importarlos a proyectos
KiCad sin plugins. Binarios: `kiparthub` (CLI) y `kiparthub-desktop` (escritorio). Catálogo local en
SQLite. No depende de Python ni del antiguo plugin IPC/SWIG.

## Arquitectura

- `crates/kiparthub-core`: modelos (`Component`, `PriceBreak`, `Alternative`, `ImportReport`),
  estados comerciales normalizados (`LifecycleStatus`), errores con códigos de salida, configuración
  (`Config`, `keyring`, archivo 0600), cliente HTTP (`ureq` con transporte inyectable), caché JSON,
  limitador de peticiones, filtros/ordenación y catálogo SQLite (`Catalog`, migraciones).
- `crates/kiparthub-mouser`: cliente de la API oficial de Mouser v1/v2, parseo de campos
  documentados, caché sin credenciales, rate limit 30/min, cancelación con `AtomicBool`,
  alternativas activas con diferencias/fuente/fecha y nota de compatibilidad.
- `crates/kiparthub-cse`: búsqueda en el catálogo público de CSE (`alligatorHandler.php`),
  descarga autenticada del ZIP KiCad con HTTP Basic y el endpoint del Library Loader oficial
  (`/ga/model.php?st=4&lt=4&partID=…`), prueba de cuenta y clasificación de ZIP; mantiene apertura
  web e importación manual como respaldo. No hay scraping ni elusión de CAPTCHA/autenticación.
- `crates/kiparthub-kicad`: parser/editor de S-expressions preservando el texto existente,
  `symbol_lib`, `footprint_lib`, `lib_tables`, `project`, `blank_project` (creación de proyecto
  KiCad en blanco con archivos base y biblioteca local asociada), `agents_md`, `bom`. Actualiza solo la
  entrada `kiparthub` de las tablas y solo el bloque entre `<!-- KIPARTHUB-PLUGIN:START -->` y
  `<!-- KIPARTHUB-PLUGIN:END -->`. `bom` lee `.kicad_sch` y subhojas, agrupa componentes por
  Value/Footprint/Manufacturer/MPN/Description/Datasheet/Supplier, calcula cantidades y
  serializa/parsea CSV editable con cabeceras `References,Quantity,Value,Footprint,Manufacturer,
  MPN,Description,Datasheet,Supplier,Unit Price,Currency,Total,Mouser SKU,Mouser Stock,Mouser
  Status,Mouser Available,Mouser URL`. El enriquecimiento Mouser vive en
  `kiparthub-mouser::bom_lookup` (precio según escala de cantidad, stock, SKU, estado, URL) y la
  importación de componentes faltantes del esquemático en `kiparthub-cse::bom_import` (omite los ya
  presentes en proyecto/manifiesto/bibliotecas).
- `crates/kiparthub-providers`: búsqueda unificada sobre `ProviderConfig` de SQLite (Mouser, CSE,
  DigiKey Product Information V4 con OAuth2 `client_credentials`, Farnell/Element14 Product
  Search API v1.5 y genérico por URL/JSON con placeholders y Basic/X-API-Key), filtros por recurso
  y normalización de resultados por proveedor. Los proveedores/secretos cifrados viven en
  `kiparthub-core::providers` y `Catalog` (migración 2, migración 3 que siembra DigiKey y
  migración 5 que siembra Farnell; AES-256-GCM con clave maestra en keyring o archivo 0600).
- `crates/kiparthub-cad`: lectura segura de ZIP (límites `ArchiveLimits`, sin extraer a disco),
  clasificación de recursos, datasheets, validación 3D y pines/pads, importador con plan en
  memoria, escrituras atómicas y copias `.kiparthub.bak`, validación de proyecto y vigilancia de
  Descargas.
- `crates/kiparthub-cli`: paquete `kiparthub-cli`, binario `kiparthub` con clap (comandos
  `search`, `import`, `import-file`, `validate-project`, `validate-3d`, `component inspect`,
  `project list|components|create`, `history`, `cse search|test|download`,
  `config set-key|clear-key|set-cse|clear-cse|clear-cache`, `desktop`).
- `desktop/src-tauri`: paquete `kiparthub-desktop` (binario `kiparthub-desktop`), backend Tauri 2
  (`src/lib.rs`) con comandos para UI, catálogo, diálogos, búsqueda cancelable, alternativas,
  preview/importación, descargas y apertura en KiCad.
- `desktop/frontend`: Svelte 5 + TypeScript + Vite; interfaz en español con tema claro/oscuro,
  filtros, detalle, preview de pads/pines, importación con confirmaciones y configuración.

## Desarrollo y comandos

```bash
# Pruebas y calidad (desde la raíz)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p kiparthub-cad importer::tests::full_import_preserves_foreign_entries_and_generates_agents -- --nocapture
cargo test -p kiparthub-cli --test cli

# Frontend
cd desktop/frontend
npm ci
npm run check      # svelte-check
npm run build
cd ../..

# Ejecutar CLI desde el checkout
cargo run -p kiparthub-cli -- --help
cargo run -p kiparthub-cli -- validate-project --project examples/proyecto-ejemplo
cargo run -p kiparthub-cli -- import-file examples/fixtures/LIB_DEMO-REG-3V3.zip --project /tmp/proyecto --dry-run
cargo run -p kiparthub-cli -- cse search 2N7002P --json
cargo run -p kiparthub-cli -- cse test   # requiere cuenta CSE configurada
printf 'TU_CONTRASEÑA_CSE' | cargo run -p kiparthub-cli -- config set-cse --email usuario@example.com
cargo run -p kiparthub-cli -- bom --project examples/proyecto-ejemplo --json
cargo run -p kiparthub-cli -- bom --project examples/proyecto-ejemplo --output /tmp/BOM.csv
cargo run -p kiparthub-cli -- bom --project examples/proyecto-ejemplo --lookup-mouser --json

# Escritorio / instaladores
cargo build --release -p kiparthub-cli
cd desktop && ./frontend/node_modules/.bin/tauri dev              # desarrollo
cd desktop && ./frontend/node_modules/.bin/tauri build --no-bundle # binario release con frontend embebido, sin instaladores
cd desktop && ./frontend/node_modules/.bin/tauri build --bundles deb  # solo bajo petición explícita
./scripts/package-linux.sh    # tar.gz + SHA256SUMS (AppImage solo si appimagetool/linuxdeploy existen)
./scripts/package-arch.sh     # PKGBUILD local para Arch/CachyOS
```

- **Compilar el escritorio correctamente:** usar siempre `tauri build --no-bundle` (o
  `cargo build --release -p kiparthub-desktop --features tauri/custom-protocol`). **No** usar
  `cargo build --release -p kiparthub-desktop` a secas: en Tauri 2 compila sin el feature
  `custom-protocol`, el binario intenta cargar `devUrl` (`http://localhost:1420`) y la ventana
  queda en blanco con «Could not connect to localhost: Connection refused».

- **Instaladores solo bajo petición explícita:** durante el desarrollo iterativo (cambios de
  código, correcciones o mejoras) ejecutar únicamente las comprobaciones y builds necesarios para
  validar (`cargo fmt --check`, `cargo clippy`, `cargo test`, `npm run check`, `npm run build`,
  `cargo build` de depuración/release si hace falta). **No** ejecutar `tauri build --bundles deb`,
  `scripts/package-linux.sh` ni `scripts/package-arch.sh` en cada cambio: generar `.deb`, tar.gz,
  Arch/CachyOS o AppImage solo cuando el usuario lo pida explícitamente.
- **No matar ni reiniciar la app:** el usuario se encarga de cerrar y volver a abrir KiparThub
  Desktop cuando quiera probar cambios. El agente NO debe ejecutar `kill`/`pkill`, ni lanzar la
  aplicación en segundo plano (`setsid`/`nohup`) salvo petición explícita. Tras aplicar cambios,
  ejecutar las comprobaciones y compilar el frontend/binario si corresponde; si la app en ejecución
  impide sobrescribir el binario, informar al usuario para que la cierre.
- Tauri ejecuta `beforeBuildCommand`/`beforeDevCommand` con cwd `desktop/frontend`; los comandos
  son `npm run build`/`npm run dev`. El CLI de Tauri se invoca desde `desktop/` (no desde
  `desktop/frontend/`).
- `tauri build --no-bundle` compila el frontend (`beforeBuildCommand`) y embebe
  `desktop/frontend/dist` en `target/release/kiparthub-desktop` con `custom-protocol`; para
  desarrollo con servidor Vite se usa `tauri dev` (`devUrl` en
  `desktop/src-tauri/tauri.conf.json`).
- La versión `2.0.0` aparece en `Cargo.toml` (workspace), `desktop/src-tauri/tauri.conf.json` y
  `desktop/frontend/package.json`; mantenerlas sincronizadas.
- Las pruebas no deben hacer peticiones reales a Mouser ni usar configuración/caché del usuario:
  usar transporte simulado (`HttpTransport`) y aislar con `KIPARTHUB_CONFIG_DIR`,
  `KIPARTHUB_CACHE_DIR`, `KIPARTHUB_DATA_DIR`.
- `cargo test --workspace` incluye pruebas del backend Tauri (compila, sin abrir ventana). El
  frontend se valida con `npm run check`/`npm run build`.
- Las pruebas de kicad-cli se ejecutan si `kicad-cli` está instalado; el ejemplo se valida con
  `kiparthub validate-project --project examples/proyecto-ejemplo`.
- No ejecutar `tools/build_example.py` (ya no existe) ni scripts que regeneren `examples/`; el
  proyecto de ejemplo versionado es un fixture de validación.

## Convenciones

- **Idioma:** todo texto visible (UI, errores, CLI, docs, mensajes de validación) en español.
  El README principal es `README.md` en inglés y la versión secundaria es `README.es.md` en
  español. Mantener los códigos de salida de la CLI: `0` éxito, `1` error general, `2` índice
  fuera de rango, `3` confirmación requerida, `4` licencia restrictiva.
- **Rust:** edition 2021, `thiserror` para errores, `serde`/`serde_json`, sin dependencias de
  ejecución innecesarias. `cargo fmt` y `cargo clippy --workspace --all-targets -- -D warnings`
  deben pasar sin avisos.
- **Svelte 5:** usar runes (`$state`, `$derived`, `$effect`), TypeScript estricto, textos en
  español y componentes accesibles. `npm run check` debe quedar en 0 errores/avisos.
- **KiCad:** no reescribir bibliotecas/tablas completas; conservar texto y entradas ajenas;
  preservar CRLF si existe; rutas siempre `${KIPRJMOD}` o relativas; no modificar automáticamente
  `.kicad_sch` ni `.kicad_pcb`.
- **Importador:** validar marcadores de `AGENTS.md`, estado comercial y licencia **antes** de
  escribir; calcular todas las escrituras en memoria y aplicarlas con temporal + rename y backup
  `.kiparthub.bak`. Reimportar debe ser idempotente. `rename_symbol` devuelve `(bloque_nuevo,
  nombre_antiguo)`.
- **SQLite:** añadir cambios de esquema como nuevas entradas al array `MIGRATIONS` de
  `kiparthub-core::catalog`; no editar migraciones ya publicadas. Limpiar caché no debe borrar
  proyectos ni componentes importados. La tabla `providers` (migración 2) guarda
  nombre/tipo/url/username/email/capacidades y secretos cifrados; nunca exponer `password` ni
  `api_key` en `ProviderView` ni en logs.
- **Manifiesto/AGENTS.md:** `examples/proyecto-ejemplo/AGENTS.md` es un fixture heredado
  (formato `tecnokey`/`TECNOKEY-PLUGIN`) que se conserva para probar compatibilidad de lectura y
  migración; en proyectos nuevos se generan marcadores `KIPARTHUB-PLUGIN`. No confundirlo con este
  archivo del repositorio. Los `.tecnokey.bak` del ejemplo son copias heredadas esperadas.

## Seguridad

- Nunca escribir claves API/tokens/contraseñas en texto plano en código, Git, SQLite, caché,
  manifiestos, `AGENTS.md`, proyectos KiCad, logs ni URLs mostradas. Redactar `apiKey=***`; no
  imprimir credenciales en mensajes de error ni de configuración. Las credenciales globales de
  Mouser (`mouser_api_key`) y CSE (`cse_email`, `cse_password`) se guardan cifradas con AES-256-GCM
  en SQLite (tabla `app_credentials`, migración 4), sincronizadas con los proveedores sembrados
  `Mouser`/`Component Search Engine`; las variables `KIPARTHUB_MOUSER_API_KEY`, `MOUSER_API_KEY`,
  `MOUSER_APY_KEY`, `KIPARTHUB_CSE_EMAIL`/`KIPARTHUB_CSE_PASSWORD` (`CSE_*`) tienen prioridad. Se
  mantiene lectura compatible de keyring/`config.json` (0600) y migración automática a SQLite. La
  contraseña CSE solo viaja en la cabecera HTTP Basic, nunca en la URL.
- En la conversión KiCad 5, `kicad-cli fp upgrade` requiere que el directorio de salida no exista;
  si `kicad-cli` no está disponible se reescribe la cabecera `(module ...)` a `(footprint ...)`
  sin tocar el resto. No convertir símbolos a mano si `.kicad_sym` ya es S-expression válido.
- Validar todo archivo externo: límites de entradas/tamaño/ratio de compresión, rechazo de
  traversal, rutas absolutas y symlinks; nombres saneados; no extraer ZIP a disco.
- Preservar bibliotecas globales, entradas ajenas, proyectos del usuario y archivos de propiedad
  incierta; respaldar antes de modificar; evitar operaciones destructivas sobre proyectos reales.
- Mantener compatibilidad de lectura con `config.json` existente y con datasheets en la estructura
  heredada `datasheets/<Fabricante>/<Referencia>/<archivo>.pdf`.

## Integraciones

- **Mouser:** solo campos del Swagger oficial (`api.mouser.com/api/docs/V1|V2`), endpoints v1/v2
  documentados; la API de búsqueda no entrega símbolos/huellas/3D. No inventar respuestas ni
  deducir estado comercial del stock.
- **CSE/SamacSys:** búsqueda pública y descarga autenticada mediante el flujo del Library Loader
  oficial observado (`st=4&lt=4`, HTTP Basic); no añadir scraping, elusión de
  autenticación/CAPTCHA ni endpoints inventados. La descarga manual del ZIP y la vigilancia
  opcional de Descargas (desactivada por defecto, dos sondeos estables y confirmación) son el
  respaldo. Probar la lógica con `HttpTransport` simulado; no usar credenciales reales en tests.
- **KiCad:** detectar `kicad`/`kicad-cli` en `PATH`; no exigirlos para el catálogo/importación.
  No afirmar orientación 3D correcta sin verificación; la heurística STEP no sustituye revisión CAD.

## Documentación

- Mantener `README.md` en inglés como idioma principal y `README.es.md` en español como secundario;
  el resto de la documentación (`docs/PROVIDERS.md`, `docs/VERIFICACION.md`, `docs/MIGRACION.md`)
  se mantiene en español.
- Todos los identificadores de la app usan KiparThub (`kiparthub`): crates, binarios, directorios
  `~/.config/kiparthub`, `~/.local/share/kiparthub`, `~/.cache/kiparthub`, `kiparthub.db`,
  variables `KIPARTHUB_*`, servicio keyring `kiparthub-desktop`, apodo KiCad `kiparthub`,
  `KiparThub.kicad_sym`/`KiparThub.pretty`, `.kiparthub/manifest.json`, `.kiparthub.bak` y
  marcadores `KIPARTHUB-PLUGIN`. Se mantiene compatibilidad de lectura/migración para datos,
  variables de entorno, keyring y proyectos KiCad heredados con `tecnokey`/`TecnoKey.*`/
  `TECNOKEY-PLUGIN`.
- Distinguir siempre el `AGENTS.md` del repositorio del `AGENTS.md` generado dentro de proyectos
  KiCad (marcadores de KiparThub / `KIPARTHUB-PLUGIN`).
- No afirmar que Windows/macOS/AppImage/CI están validados si no se han compilado o probado
  realmente; registrar resultados reales en `docs/VERIFICACION.md`.
