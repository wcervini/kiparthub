# KiparThub Desktop — Documentación en español

[English](README.md) | **Español**

Aplicación de escritorio independiente, escrita en **Rust** con **Tauri 2**, **Svelte 5** y
**TypeScript**, para buscar componentes electrónicos en múltiples proveedores (**Mouser**,
**DigiKey**, **Farnell / Newark / element14 API v1.5** y **Component Search Engine / SamacSys**),
revisar su estado comercial,
descargar datasheets e importar recursos CAD (símbolos, huellas, modelos 3D) a proyectos **KiCad**
sin instalar plugins en KiCad.

La interfaz está en español. Incluye una CLI (`kiparthub`), catálogo local SQLite y gestión portable
de bibliotecas mediante `${KIPRJMOD}`.

> **Migración desde TecnoKey:** los identificadores de ejecución son ahora KiparThub:
> directorios de configuración/datos/caché `~/.config/kiparthub`, `~/.local/share/kiparthub` y
> `~/.cache/kiparthub`, base `kiparthub.db`, variables `KIPARTHUB_*`, servicio keyring
> `kiparthub-desktop`, apodo de biblioteca KiCad `kiparthub` con `KiparThub.kicad_sym` /
> `KiparThub.pretty`, `.kiparthub/manifest.json`, copias `.kiparthub.bak` y marcadores
> `KIPARTHUB-PLUGIN`. Los directorios `tecnokey`/`tecnokey.db` existentes se migran automáticamente
> al primer arranque; las variables de entorno, keyring y proyectos KiCad heredados con
> `tecnokey` / `TecnoKey.*` / `TECNOKEY-PLUGIN` siguen siendo legibles por compatibilidad.

> Versión **2.1.0**. Verificado en Linux (CachyOS/Arch) con Rust 1.98.1, Node 24.19.0 y
> KiCad 10.0.9. Las pruebas realmente ejecutadas y sus resultados están en
> [`docs/VERIFICACION.md`](docs/VERIFICACION.md).

## Características

- Búsqueda en la **API oficial de Mouser** (v1/v2): referencia de fabricante, referencia Mouser,
  palabra clave y fabricante; precios y escalas, stock, plazo de entrega, encapsulado, enlaces,
  datasheet y estado comercial.
- Estados comerciales normalizados: activo, recomendado, nuevo, NRND, última compra (LTB), EOL,
  obsoleto, descatalogado y desconocido; conserva el valor original del proveedor. El stock nunca
  se usa para deducir que un componente está activo.
- Alternativas sugeridas por Mouser verificadas como activas, con diferencias, fuente y fecha, y
  aviso de revisar compatibilidad eléctrica y mecánica.
- **Component Search Engine / SamacSys**: búsqueda en el catálogo público, guardado seguro de la
  cuenta CSE y descarga autenticada del ZIP KiCad con el mismo flujo del Library Loader oficial
  (`st=4&lt=4` para KiCad, HTTP Basic); también permite importación manual y vigilancia opcional
  de Descargas desactivada por defecto con confirmación antes de importar.
- **Conversión automática KiCad 5**: las huellas legacy `(module ...)` se convierten con
  `kicad-cli fp upgrade` cuando está disponible o, si no, se actualiza la cabecera a
  `(footprint ...)`; las bibliotecas `.lib` legadas se convierten con `kicad-cli sym upgrade`.
- Importación segura a proyectos KiCad: vista previa de archivos a crear/modificar, conflictos,
  copias `.kiparthub.bak`, escrituras atómicas, reimportación idempotente y rutas `${KIPRJMOD}`.
- Símbolos `.kicad_sym`, huellas `.kicad_mod`/`.pretty`, modelos STEP/STP/WRL, datasheets PDF,
  tablas `sym-lib-table`/`fp-lib-table` y `AGENTS.md` con sección gestionada y marcadores.
- Descarga y validación de datasheets por fabricante y referencia; si falla, conserva la URL para
  reintentar.
- Validación de modelos 3D (formato, escala, rotación, desplazamiento y dimensiones STEP
  aproximadas frente a los pads) y avisos de correspondencia entre pines del símbolo y pads.
- Catálogo local SQLite con migraciones, historial de importaciones, proyectos recientes y
  biblioteca local por proyecto.
- **Crear proyecto KiCad en blanco** desde Inicio o con `kiparthub project create`: genera una
  carpeta nueva con `.kicad_pro`, `.kicad_sch`, `.kicad_pcb`, `sym-lib-table`, `fp-lib-table`, la
  biblioteca local `kiparthub` (símbolos, huellas y modelos 3D), manifiesto y `AGENTS.md`, sin
  sobrescribir carpetas existentes.
- **Farnell / Newark / element14 API v1.5**: proveedor nativo con la API oficial Product Search de
  Element14 (`https://api.element14.com/catalog/products`, `versionNumber=1.5`, `term=any:…`,
  `storeInfo.id`, `resultsSettings.responseGroup=large`, `callInfo.responseDataFormat=JSON` y
  `callInfo.apiKey`). Mapea MPN, marca, descripción, SKU, datasheet, URL de producto, precio por
  escala de cantidad, stock y estado comercial; la API key y la tienda se guardan cifradas en
  SQLite y se redactan en URLs/errores.
- **Gestor de proveedores**: formulario para añadir/editar proveedores (Mouser, CSE, DigiKey,
  Farnell/Element14 o genérico) con URL, username, email, password y API key; se guardan en SQLite
  con contraseña/API key cifradas (AES-256-GCM, clave maestra en el gestor de credenciales del
  sistema o archivo 0600). Cada proveedor declara capacidades: datasheet, huella, modelo 3D y
  pinout. DigiKey usa OAuth2 (`client_credentials`): Client ID en `username` y Client Secret en
  `password` (o API key). Farnell usa la API key en `api_key` (o `password` como respaldo) y el
  store ID en `username` (por defecto `es.farnell.com`).
- **Buscador unificado**: combo de proveedor (incluido «Todos los proveedores»), filtros por
  recurso disponible (datasheet/huella/3D/pinout), listado indicando qué proveedor dispone del
  componente y actualización automática de la BOM si existe (precio, stock, SKU, estado,
  disponibilidad, URL y datasheet). En los resultados se pueden **seleccionar/deseleccionar
  proveedores completos o elementos individuales** e **importar los seleccionados al proyecto
  abierto**: CSE descarga el ZIP KiCad (símbolo/huella/3D), y Mouser/DigiKey/Farnell/genérico
  importan metadatos y datasheet disponible; si el mismo MPN está en varios proveedores se prioriza
  CSE. Antes de importar o actualizar se pueden elegir datasheet, símbolo, huella y 3D por separado,
  o usar los ajustes rápidos de todo, solo datasheet y solo CAD.
- La biblioteca local recorre todas las bibliotecas de símbolos/huellas del proyecto y detecta
  modelos STEP/STP/WRL por MPN, incluso recursos aún no registrados en el manifiesto KiparThub.
- **Generador/editor de BOM**: lee los componentes del esquemático KiCad (incluidas subhojas),
  agrupa referencias equivalentes, calcula cantidades, incorpora precio unitario/moneda/total,
  consulta Mouser para obtener precio por escala, stock, SKU, estado comercial, disponibilidad y
  URL, permite editar las filas en la app y guardar/cargar un CSV editable (`BOM.csv`).
  Incluye un botón para **añadir al proyecto los componentes que falten** leyendo el esquemático
  (omite los ya presentes y descarga/importa los demás desde CSE).
- Interfaz de escritorio en español con tema claro/oscuro, adaptable, con progreso y cancelación
  de búsquedas, vista previa de pads y pines, y opción de abrir el proyecto en KiCad.
- CLI completa con salida JSON, `--dry-run` y códigos de salida documentados.

## Arquitectura

```
.
├── Cargo.toml                  # workspace Cargo
├── crates/
│   ├── kiparthub-core/          # modelos, estado comercial, errores, config, HTTP, caché, SQLite
│   ├── kiparthub-mouser/        # cliente Mouser v1/v2, rate limit, alternativas
│   ├── kiparthub-cse/           # catálogo público CSE, descarga autenticada ZIP KiCad y fallback manual
│   ├── kiparthub-providers/     # búsqueda unificada Mouser/CSE/DigiKey/Farnell/genérico y filtros
│   ├── kiparthub-kicad/         # S-expressions, símbolos, huellas, tablas, proyecto, AGENTS.md, BOM
│   ├── kiparthub-cad/           # ZIP seguro, datasheets, modelos 3D, importador, validación
│   └── kiparthub-cli/           # paquete del binario `kiparthub` (clap)
├── desktop/
│   ├── frontend/               # Svelte 5 + TypeScript + Vite
│   └── src-tauri/              # backend Tauri 2 y configuración de empaquetado
├── examples/                   # proyecto KiCad de ejemplo y fixture ZIP
├── docs/                       # proveedores, verificación y registro de migración
├── packaging/                  # lanzador .desktop
├── scripts/                    # empaquetado Linux y Arch local
└── .github/workflows/ci.yml    # formato, clippy, pruebas, builds y artefactos
```

Responsabilidades clave:

- **`kiparthub-core`**: tipos compartidos (`Component`, `PriceBreak`, `Alternative`,
  `ImportReport`), `LifecycleStatus`, configuración con `keyring`/archivo 0600, cliente HTTP con
  timeouts/reintentos/redacción/cancelación, caché JSON, limitador de peticiones y catálogo SQLite.
- **`kiparthub-mouser`**: solo consume campos documentados de Mouser; nunca registra la clave.
- **`kiparthub-kicad`**: edita texto KiCad preservando el resto del archivo byte a byte; actualiza
  solo la entrada `kiparthub` de las tablas y solo el bloque entre marcadores de `AGENTS.md`.
- **`kiparthub-cad`**: importación todo-o-nada planificada en memoria, límites ZIP configurables
  (`ArchiveLimits`), datasheets, validación 3D, pines/pads, manifiesto y copias de seguridad.
- **`kiparthub-providers`**: búsqueda unificada sobre proveedores configurados en SQLite; Mouser,
  CSE, DigiKey Product Information V4 (OAuth2 `client_credentials` + `POST /products/v4/search/keyword`),
  Farnell/Element14 Product Search API v1.5 y proveedores genéricos por URL/JSON (placeholders
  `{query}`, `{api_key}`, `{username}`, `{email}`; autenticación HTTP Basic y/o cabecera
  `X-API-Key`). Devuelve resultados normalizados con proveedor, precio, stock, SKU, estado y
  disponibilidad de datasheet/huella/3D/pinout.
- **`kiparthub-cse`**: usa el catálogo público de búsqueda y el endpoint autenticado de descarga
  del Library Loader oficial (credenciales solo en cabecera HTTP Basic, nunca en URLs); no hace
  scraping ni elude CAPTCHA/autenticación. Si la cuenta o el servicio no están disponibles, se
  mantiene la importación manual del ZIP.
- **Desktop**: `desktop/src-tauri/src/lib.rs` expone comandos Tauri; `desktop/frontend/src/App.svelte`
  implementa la interfaz.

## Requisitos

- **Rust** 1.92 o superior (probado con 1.98.1) y Cargo.
- **Node.js** 22.12+ (probado con 24.19.0) y npm para el frontend.
- **Linux (Arch/CachyOS)**: dependencias típicas de Tauri/WebKitGTK (por ejemplo `base-devel`,
  `rust`, `nodejs`, `npm`, `gtk3`, `webkit2gtk-4.1`, `librsvg`, `openssl`, `curl`, `wget`, `file`,
  `dbus`; los nombres exactos pueden variar según la versión de los repositorios). En Debian/Ubuntu:
  `build-essential curl wget file libssl-dev libdbus-1-dev libgtk-3-dev libwebkit2gtk-4.1-dev
  libayatana-appindicator3-dev librsvg2-dev`. El acceso al gestor de credenciales del sistema
  requiere una sesión de escritorio con Secret Service/Keychain/Credential Manager activos.
- **KiCad (opcional)**: `kicad` y `kicad-cli` se detectan en `PATH`. No son necesarios para buscar,
  catalogar ni preparar archivos; se usan para abrir el proyecto/visor 3D y validar bibliotecas.
- No se requiere Python ni ningún plugin de KiCad.

## Instalación

### Desde un paquete generado localmente (Linux)

```bash
# CLI + escritorio en un tar.gz (generado con scripts/package-linux.sh)
tar -xzf dist/linux/kiparthub-desktop-2.1.0-linux-x86_64-unknown-linux-gnu.tar.gz
install -Dm755 kiparthub-desktop-2.1.0/bin/kiparthub ~/.local/bin/kiparthub
install -Dm755 kiparthub-desktop-2.1.0/bin/kiparthub-desktop ~/.local/bin/kiparthub-desktop
install -Dm644 packaging/com.kiparthub.desktop.desktop ~/.local/share/applications/
install -Dm644 desktop/src-tauri/icons/128x128.png ~/.local/share/icons/hicolor/128x128/apps/kiparthub-desktop.png

# Paquete Arch/CachyOS local (generado con scripts/package-arch.sh)
sudo pacman -U dist/arch/kiparthub-desktop-bin-2.1.0-1-x86_64.pkg.tar.zst

# Paquete Debian/Ubuntu generado por Tauri
sudo dpkg -i "target/release/bundle/deb/KiparThub Desktop_2.1.0_amd64.deb"
```

### CLI desde el código fuente

```bash
cargo install --path crates/kiparthub-cli
kiparthub --version
```

### Escritorio desde el código fuente

```bash
cd desktop/frontend && npm ci && npm run build && cd ../..
# Binario release con el frontend embebido (sin generar instaladores)
cd desktop && ./frontend/node_modules/.bin/tauri build --no-bundle && cd ..
./target/release/kiparthub-desktop
# o desde el directorio desktop:
cd desktop && ./frontend/node_modules/.bin/tauri dev
```

## Compilación

```bash
# Frontend
cd desktop/frontend
npm ci
npm run check     # svelte-check
npm run build
cd ../..

# Backend, CLI y pruebas
cargo build --release -p kiparthub-cli
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings

# Binario de escritorio release con frontend embebido (sin instaladores)
cd desktop && ./frontend/node_modules/.bin/tauri build --no-bundle

# Instaladores/bundles Tauri solo bajo petición (config en desktop/src-tauri/tauri.conf.json)
cd desktop && ./frontend/node_modules/.bin/tauri build --bundles deb
```

El frontend compilado se embebe en el binario de escritorio mediante `frontendDist`
(`desktop/frontend/dist`) **solo si se activa el feature `custom-protocol` de Tauri**, cosa que
hace `tauri build --no-bundle` (o `cargo build --release -p kiparthub-desktop --features tauri/custom-protocol`).
**No uses `cargo build --release -p kiparthub-desktop` a secas**: en Tauri 2 compila sin ese feature,
la ventana intenta cargar `devUrl` (`http://localhost:1420`) y queda en blanco con
`Could not connect to localhost: Connection refused`. Para desarrollo con recarga se usa
`tauri dev`.

## Uso de la aplicación de escritorio

1. **Inicio**: abre un proyecto por carpeta o por `.kicad_pro`, consulta recientes, crea un
   **proyecto KiCad en blanco** indicando nombre y carpeta destino (con sus archivos KiCad base y
   la biblioteca local `kiparthub` asociada) y valida la estructura del proyecto.
2. **Buscar**: escribe referencia o palabra clave, fabricante opcional, modo y límite (1–50).
   Filtros por estado comercial, stock, datasheet y recursos CAD; ordenación por relevancia,
   estado, disponibilidad o recursos. Muestra avisos de resultados ocultos por los filtros.
   El botón de cancelar detiene la búsqueda en curso.
3. **Detalles**: encapsulado, stock, precio, escalas, plazo de entrega, enlaces, atributos
   técnicos, fuente/fecha del estado y alternativas verificadas. La API de Mouser no entrega CAD;
   prepara la importación y adjunta un ZIP de CSE si lo tienes.
4. **Component Search Engine**: busca en el catálogo público de CSE, selecciona un componente y
   pulsa **Descargar ZIP KiCad e importar** (requiere cuenta CSE guardada y proyecto abierto).
   KiparThub descarga el ZIP autenticado, valida sus recursos, convierte automáticamente huellas
   KiCad 5 y abre la vista previa de importación.
5. **Importar**: revisa recursos detectados, vista previa de pads de la huella, lista de pines del
   símbolo, licencia, advertencias y conflictos. Pulsa **Actualizar vista previa** y luego
   **Importar al proyecto**. Se muestran los archivos a crear, modificar y las copias
   `.kiparthub.bak`; los estados desaconsejados y licencias restrictivas requieren confirmación
   explícita.
6. **BOM**: pulsa **Generar BOM desde esquemático** para leer los componentes del `.kicad_sch`
   (también sigue hojas jerárquicas), agrupar referencias equivalentes y calcular cantidades.
   La tabla editable incluye referencias, cantidad, valor, footprint, fabricante, MPN, **precio
   unitario, moneda, total**, **Mouser (disponible, stock, SKU, estado, URL)**, descripción,
   datasheet y proveedor; permite añadir/eliminar filas, cargar un CSV existente y guardar el CSV
   (por defecto `BOM.csv` en el proyecto, con respaldo `.kiparthub.bak`). El botón **Consultar
   Mouser (precio/stock/URL)** busca cada fila por SKU o MPN y rellena la escala de precio según
   la cantidad, stock, estado, disponibilidad, SKU y URL. **Totalizar** recalcula el total por
   línea (cantidad × precio unitario) y el cuadro **Total de componentes** muestra la suma por
   moneda; si editas cantidad o precio aparece un aviso de totales desactualizados hasta pulsar
   **Totalizar**. **Añadir al proyecto los que falten (CSE)** lee la BOM/esquemático, omite los
   componentes que ya están en el proyecto y descarga/importa los faltantes desde Component
   Search Engine. Editar la BOM no modifica el esquemático ni la placa.
7. **Biblioteca**: componentes importados del proyecto, validación del proyecto, validación de
   una huella/modelo 3D y apertura del proyecto en KiCad o de su carpeta.
8. **Historial**: importaciones registradas en SQLite.
9. **Proveedores**: formulario para crear/editar/eliminar proveedores (nombre, tipo, URL,
   username, email, contraseña, API key, habilitado y capacidades datasheet/huella/3D/pinout).
   Los secretos se almacenan cifrados en SQLite y no se muestran al editar (dejar vacío conserva el
   valor actual). Debajo incluye el **Buscador de proveedores** con combo de proveedor
   («Todos los proveedores» incluido), filtros por recurso y tabla de resultados por proveedor;
   si existe una BOM en el proyecto (`BOM.csv`) o cargada en la app, se actualiza automáticamente
   la fila correspondiente con el mejor resultado (precio, stock, SKU, estado, disponibilidad, URL
   y datasheet). Sobre la tabla hay casillas por proveedor (seleccionar/deseleccionar todos sus
   elementos importables) y una casilla por resultado; **Importar seleccionados** descarga e
   importa al proyecto abierto el ZIP KiCad de CSE o los metadatos/datasheet disponibles de los
   demás proveedores, mostrando el resultado por elemento. Si un MPN aparece en varios proveedores
   seleccionados se importa una vez y se prioriza el proveedor con CAD descargable.
10. **Configuración**: clave de Mouser, cuenta de Component Search Engine (email/contraseña),
    rutas de configuración/caché/datos, limpiar caché (no borra recursos de proyectos) y estado de
    KiCad.
11. **Cerrar aplicación**: botón ✕ en la barra superior para cerrar KiparThub Desktop.
12. **Vigilancia de Descargas** (opcional, desactivada por defecto): al activarla sondea la carpeta
   elegida; solo notifica ZIP compatibles que permanecen estables en dos sondeos y pide
   confirmación antes de abrir la importación.

## Uso de la CLI

```bash
kiparthub --help
kiparthub --version

# Búsqueda (Mouser)
kiparthub search NE555P --provider mouser
kiparthub search "LDO 3.3V" --manufacturer "Texas Instruments" --mode keyword
kiparthub search NE555P --show-warnings --require datasheet --stock --sort lifecycle
kiparthub search NE555P --json
kiparthub search 2N7002P --provider cse   # búsqueda pública en Component Search Engine
kiparthub cse search 2N7002P --json

# Cuenta CSE y descarga autenticada del ZIP KiCad
printf 'TU_CONTRASEÑA_CSE' | kiparthub config set-cse --email usuario@example.com
kiparthub cse test
kiparthub cse download 423264 --project /ruta/proyecto --mpn 2N7002P --no-download
kiparthub cse download 423264 --project /ruta/proyecto --mpn 2N7002P --dry-run --json
kiparthub config clear-cse

# Buscar e importar un resultado (índice 1-based), adjuntando un ZIP CAD
kiparthub import NE555P --project ~/mi-proyecto --cad ~/Descargas/LIB_NE555P.zip
kiparthub import NE555P --project ~/mi-proyecto --show-warnings --index 1 --confirm
kiparthub import LM358 --project ~/mi-proyecto --dry-run --json

# Importación manual de ZIP, archivos sueltos o carpeta .pretty
kiparthub import-file examples/fixtures/LIB_DEMO-REG-3V3.zip --project examples/proyecto-ejemplo --dry-run
kiparthub import-file examples/fixtures/LIB_DEMO-REG-3V3.zip --project /ruta/proyecto
kiparthub import-file huella.kicad_mod simbolo.kicad_sym --project /ruta/proyecto --mpn MI-REF

# BOM desde el esquemático (CSV compatible con KiCad)
kiparthub bom --project ~/mi-proyecto --output BOM.csv
kiparthub bom --project ~/mi-proyecto --schematic ~/mi-proyecto/mi-proyecto.kicad_sch --json
kiparthub bom --project ~/mi-proyecto --lookup-mouser --output BOM.csv

# Validación
kiparthub validate-project --project ~/mi-proyecto --json
kiparthub validate-3d huella.kicad_mod --model modelo.step --json

# Inspección, catálogo e historial
kiparthub component inspect examples/fixtures/LIB_DEMO-REG-3V3.zip --json
kiparthub project list
kiparthub project create --parent ~/proyectos --name MiProyecto --json
kiparthub project components --project ~/mi-proyecto
kiparthub history --limit 20

# Configuración y caché (credenciales cifradas en SQLite global)
kiparthub config status
printf 'TU_CLAVE' | kiparthub config set-key          # guarda cifrada en SQLite
kiparthub config set-key --key TU_CLAVE               # alternativa no interactiva
kiparthub config set-cse --email usuario@example.com  # contraseña por stdin o --password
kiparthub config clear-key
kiparthub config clear-cse
kiparthub config clear-cache

# Abrir el binario de escritorio compilado
kiparthub desktop
```

### Códigos de salida

| Código | Significado |
| --- | --- |
| `0` | Éxito |
| `1` | Error general (red, proveedor, validación, proyecto, configuración) |
| `2` | Índice/rango inválido en `import` |
| `3` | Confirmación requerida para estado comercial desaconsejado (`--confirm`) |
| `4` | Licencia restrictiva (`--allow-restricted-license`) |

### Compatibilidad de comandos

La CLI mantiene los comandos y opciones principales de la CLI histórica de KiparThub
(`search`, `import`, `import-file`, `validate-project`, `validate-3d`, `config`, `--json`,
`--dry-run`, `--confirm`, `--allow-restricted-license`, variables de entorno y códigos de salida),
y añade `component inspect`, `project list`, `project components`, `history`,
`config set-key|clear-key|clear-cache|set-cse|clear-cse`, `cse search|test|download` y `desktop`.
`kiparthub search --provider cse` realiza la búsqueda pública del catálogo CSE; para descargar el
ZIP KiCad autenticado usa `kiparthub cse download` o la interfaz de escritorio.

`validate-project` acepta tanto la estructura de datasheets heredada
`datasheets/<Fabricante>/<Referencia>/<archivo>.pdf` como la nueva
`datasheets/<Fabricante>/<Referencia>.pdf`.

## Configuración de Mouser y Component Search Engine

Orden de lectura de la clave de Mouser:

1. Variables de entorno `KIPARTHUB_MOUSER_API_KEY`, `MOUSER_API_KEY` (o el alias histórico
   `MOUSER_APY_KEY`).
2. **Base de datos SQLite global** (`~/.local/share/kiparthub/kiparthub.db` o `$KIPARTHUB_DATA_DIR/kiparthub.db`),
   tabla `app_credentials`, valor cifrado con AES-256-GCM. Es el almacenamiento principal al
   guardar desde Configuración, la pestaña Proveedores o la CLI.
3. Compatibilidad de lectura: gestor de credenciales del SO (`keyring`) y `config.json` con
   permisos `0600` (si existen credenciales antiguas se migran automáticamente a SQLite al iniciar
   la app o ejecutar `config status`, y se eliminan del archivo/keyring).

Las credenciales guardadas en SQLite se sincronizan con los proveedores sembrados `Mouser` y
`Component Search Engine` de la tabla `providers`. La contraseña/API key nunca se muestra en la
interfaz, CLI, logs, manifiestos ni caché.

`KIPARTHUB_CONFIG_DIR`, `KIPARTHUB_CACHE_DIR` y `KIPARTHUB_DATA_DIR` permiten aislar esas rutas
(útil en pruebas). `config.example.json` muestra las opciones no secretas admitidas:

```json
{
  "cache_enabled": true,
  "cache_ttl_seconds": 600,
  "request_timeout_seconds": 20,
  "max_download_mb": 80
}
```

Cuenta de **Component Search Engine** (para descargar ZIP KiCad autenticados):

- Se configura en **Configuración → Cuenta de Component Search Engine** o con
  `kiparthub config set-cse --email …` (la contraseña se lee por stdin si no se pasa `--password`).
- Orden de lectura: variables `KIPARTHUB_CSE_EMAIL`/`KIPARTHUB_CSE_PASSWORD` (o `CSE_EMAIL`/`CSE_PASSWORD`),
  base de datos SQLite global (cifrada), gestor de credenciales del sistema operativo y, como
  último recurso, `config.json` con permisos `0600` (migrado automáticamente a SQLite).
- La contraseña solo viaja en la cabecera HTTP Basic al endpoint de descarga; nunca se incluye en
  URLs ni en mensajes de error.

Solicita una clave de Search API en <https://www.mouser.com/api-search/>. Los límites de Mouser
son 50 resultados/llamada, 30 llamadas/minuto y 1000/día; KiparThub aplica el máximo de 50, un
limitador de 30/min y caché con caducidad.

La clave nunca se escribe en texto plano en el código fuente, Git, SQLite, caché, manifiestos, `AGENTS.md`,
proyectos KiCad, mensajes de error ni URLs mostradas (se redactan como `apiKey=***`).

## Farnell / Newark / element14 (API v1.5)

KiparThub incluye un proveedor nativo para la **Product Search API v1.5** oficial de
Element14/Farnell/Newark (documentación en <https://partner.element14.com/docs>):

- **Configuración:** proveedor sembrado `Farnell` (migración SQLite 5). URL base
  `https://api.element14.com` (endpoint `/catalog/products`), **API Key** en el campo API Key
  (`callInfo.apiKey`; se admite `password` como respaldo) y **store ID** (`storeInfo.id`) en el
  campo Usuario (por defecto `es.farnell.com`; por ejemplo `uk.farnell.com`, `de.farnell.com`,
  `www.newark.com`, `au.element14.com`).
- **Petición:** `GET /catalog/products` con `versionNumber=1.5`, `term=any:<consulta>`,
  `storeInfo.id=<tienda>`, `resultsSettings.offset=0`, `resultsSettings.numberOfResults=15`,
  `resultsSettings.refinements.filters=`, `resultsSettings.responseGroup=large`,
  `callInfo.responseDataFormat=JSON` y `callInfo.apiKey=***` (redactada en errores y logs).
- **Respuesta mapeada:** `keywordSearchReturn.products[]` con
  `translatedManufacturerPartNumber`, `brandName`/`vendorName`, `displayName` /
  `productOverview.description`, `sku`, `datasheets[].url`, `productURL`, `prices[]`
  (`from`/`cost`, eligiendo la escala de menor cantidad), `inv` / `stock.level` y
  `releaseStatusCode`/`productStatus`. La moneda se deduce de la tienda (`EUR` para Farnell
  España, `GBP` para UK/CPC, etc.).
- **Capacidades:** precios, stock, URL de producto, datasheet y estado comercial; la API no
  entrega símbolos, huellas ni modelos 3D, por lo que los resultados importan metadatos y
  datasheets disponibles.
- **Panel de escritorio:** pestaña dedicada **Farnell** con buscador propio, listado de resultados,
  detalle (SKU, precio, stock, disponibilidad, estado comercial, datasheet) y acción **Importar al
  proyecto** que importa metadatos y el datasheet disponible al proyecto KiCad abierto (con
  confirmación opcional para estados comerciales desaconsejados).
- **Verificación:** cubierta con pruebas HTTP simuladas (parámetros de petición, redacción de la
  API key, mapeo de producto/precio y error claro sin API key). No se dispuso de una API key real
  de Farnell en este entorno, por lo que no se ha ejecutado todavía una búsqueda real.

## Importación desde Component Search Engine

Component Search Engine (SamacSys) requiere una cuenta gratuita para descargar modelos y no
publica una API REST abierta para terceros. KiparThub Desktop integra el mismo flujo autorizado del
Library Loader oficial:

1. Pestaña **Component Search Engine** (o `kiparthub search --provider cse` / `kiparthub cse search`):
   búsqueda en el catálogo público (`alligatorHandler.php`), con MPN, fabricante, descripción,
   encapsulado, datasheet, disponibilidad de 3D y `PartID`.
2. Con la cuenta CSE guardada, **Descargar ZIP KiCad e importar** (`kiparthub cse download <PartID>`)
   solicita el ZIP KiCad autenticado con HTTP Basic al endpoint del Library Loader
   (`/ga/model.php?st=4&lt=4&partID=…`, identificadores KiCad de esquema PCB) y lo guarda en la
   carpeta de datos de la aplicación.
3. El ZIP se valida con las mismas reglas de seguridad que la importación manual, se clasifican
   símbolo/huella/STEP/datasheet y se abre la vista previa de importación al proyecto.
4. **Conversión automática KiCad 5:** si la huella tiene la cabecera legacy `(module ...)`, se
   ejecuta `kicad-cli fp upgrade` cuando está disponible; si no, se reescribe la cabecera a
   `(footprint ...)` manteniendo el resto del archivo (compatible con KiCad 6+). Las bibliotecas
   `.lib` legadas se convierten con `kicad-cli sym upgrade`. Los PDF de instrucciones como
   `How_To_Use_Models.pdf` se omiten como datasheet.
5. Alternativa manual: abrir la web oficial <https://componentsearchengine.com/>, descargar el ZIP
   KiCad e importarlo con **Importar** / `kiparthub import-file`; la vigilancia opcional de
   Descargas (desactivada por defecto) notifica ZIP compatibles estables y pide confirmación.

El botón **Probar conexión** de Configuración y `kiparthub cse test` verifican la cuenta descargando
un ZIP KiCad de prueba y validándolo. La integración no hace scraping de la web ni elude
CAPTCHA/autenticación; requiere que el usuario tenga una cuenta CSE válida y acepte sus términos.
Si el endpoint o el formato cambian, la importación manual del ZIP sigue disponible.

## Gestión de proyectos KiCad

- Creación de proyecto en blanco: desde **Inicio → Crear proyecto KiCad en blanco** o con
  `kiparthub project create --parent <carpeta> --name <nombre>`. Crea `<carpeta>/<nombre>/` con
  `<nombre>.kicad_pro`, `<nombre>.kicad_sch`, `<nombre>.kicad_pcb`, `sym-lib-table`,
  `fp-lib-table` (entrada `kiparthub` con `${KIPRJMOD}`), `libraries/symbols/KiparThub.kicad_sym`,
  `libraries/footprints/KiparThub.pretty/`, `libraries/3dmodels/`, `datasheets/`,
  `.kiparthub/manifest.json` y `AGENTS.md`; rechaza nombres inválidos y carpetas existentes.

- Selección por carpeta o por archivo `.kicad_pro`; se detectan `.kicad_sch`, `.kicad_pcb`,
  `sym-lib-table`, `fp-lib-table`, `AGENTS.md` y `.kiparthub/manifest.json`.
- Estructura creada dentro del proyecto:

```
proyecto/
├── libraries/
│   ├── symbols/KiparThub.kicad_sym
│   ├── footprints/KiparThub.pretty/<MPN>.kicad_mod
│   └── 3dmodels/<MPN>.step | .stp | .wrl
├── datasheets/<Fabricante>/<MPN>.pdf
├── sym-lib-table          # entrada "kiparthub" con ${KIPRJMOD}
├── fp-lib-table           # entrada "kiparthub" con ${KIPRJMOD}
├── AGENTS.md              # sección gestionada entre marcadores
└── .kiparthub/manifest.json
```

- Solo se actualiza la entrada `kiparthub` en las tablas y el bloque entre marcadores de
  `AGENTS.md`; las entradas ajenas y el texto del usuario se conservan.
- Antes de escribir se calcula un plan en memoria (archivos a crear/modificar y conflictos) y se
  muestra en la interfaz/CLI (`--dry-run`). Las copias de archivos existentes usan
  `.kiparthub.bak` y las escrituras son atómicas (`.kiparthub.tmp` + renombrado).
- No se modifica automáticamente el esquemático ni la placa ni bibliotecas globales de KiCad.
- La deduplicación usa el MPN normalizado; reimportar actualiza sin duplicar símbolos, huellas,
  tablas, secciones de `AGENTS.md` ni manifiesto.
- Todas las rutas de proyecto usan `${KIPRJMOD}`; mover el proyecto conserva la validez.

## Datasheets

- Se descargan desde la URL autorizada proporcionada por Mouser o el archivo local.
- Se valida respuesta HTTP, límite de tamaño (`max_download_mb`), firma `%PDF-` y cierre `%%EOF`.
- Se organizan en `datasheets/<Fabricante>/<Referencia>.pdf`; si ya existe un PDF válido se
  reutiliza sin duplicar (también se reconoce la estructura heredada
  `datasheets/<Fabricante>/<Referencia>/<archivo>.pdf`).
- Se conserva la URL original en el manifiesto, la propiedad `Datasheet` del símbolo y
  `Datasheet Local` para la ruta portable; el manifiesto registra la fecha de descarga.
- Si la descarga o validación falla, se conserva la URL y se muestra un aviso para reintentar.

## Modelos 3D

- Se aceptan STEP/STP y WRL; si el ZIP trae ambos se prioriza STEP.
- Se guardan en `libraries/3dmodels/` y la huella los referencia con
  `${KIPRJMOD}/libraries/3dmodels/...`.
- Comprobaciones: existencia, cabecera/cierre de formato, ruta portable, escala 1:1, rotación en
  múltiplos de 90°, desplazamiento frente a los pads y dimensiones STEP aproximadas
  (`CARTESIAN_POINT`). La orientación correcta solo puede confirmarla el usuario en el visor 3D
  de KiCad (o con una revisión CAD); KiparThub no lo afirma.
- Puede importarse un componente sin modelo 3D con advertencia; no se inventan modelos aproximados
  ni se presentan como oficiales.
- La interfaz permite abrir el proyecto en KiCad si está instalado; KiCad no es obligatorio para
  gestionar el catálogo y los archivos.

## AGENTS.md del proyecto KiCad

KiparThub genera o actualiza `AGENTS.md` en la raíz del proyecto KiCad, preservando el contenido
del usuario y reemplazando solo el bloque:

```markdown
<!-- KIPARTHUB-PLUGIN:START -->
...
<!-- KIPARTHUB-PLUGIN:END -->
```

Incluye descripción del proyecto, estructura, convenciones de nombres, fuentes y licencias,
instrucciones y restricciones para modificar archivos KiCad, procedimiento de actualización y
catálogo con estado comercial, fuentes, datasheets, modelos 3D, licencias y advertencias.
Si los marcadores están dañados o duplicados, la operación se aborta **antes de escribir** y se
informa del problema; no se incluyen credenciales.

No confundir este archivo generado con el `AGENTS.md` del repositorio de KiparThub, que contiene
instrucciones de desarrollo.

## Pruebas

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd desktop/frontend && npm run check && npm run build && cd ../..
```

La batería Rust cubre, entre otros:

- Mouser con HTTP simulado: endpoints, parseo, precios, stock, estado comercial, stock≠activo,
  errores de clave sin fuga, caché, reintentos, cancelación y alternativas.
- Farnell/Element14 API v1.5 con HTTP simulado: parámetros (`versionNumber=1.5`, `term=any:…`,
  `storeInfo.id`, `responseGroup=large`, JSON, API key), mapeo de producto/precio/stock/estado y
  error claro sin API key.
- Formatos KiCad: S-expressions, símbolos, huellas, tablas, pines/pads, `AGENTS.md`.
- ZIP maliciosos (traversal, absolutas, symlinks, zip bombs, tamaños), `.pretty`, licencias
  restrictivas.
- Importación completa, dry-run, backups, preservación, idempotencia, proyecto movido, manifiesto.
- Datasheets (firma/EOF, dedupe, heredado), modelos 3D (STEP/WRL, escala, rotación, offset).
- Component Search Engine: parseo de búsqueda pública, cabecera Basic y ausencia de credenciales
  en URL, mapeo de 401/errores, ZIP válido/no ZIP, prueba de cuenta y configuración 0600.
- Conversión automática KiCad 5: huella legacy `module` con/sin `kicad-cli`, importación real del
  ZIP `LIB_2N7002P.zip` y exportación SVG con `kicad-cli`.
- Proveedores: migración SQLite, secretos cifrados AES-256-GCM, actualización conservando secretos
  al dejar campos vacíos, búsqueda genérica con Basic/API key y filtros de recursos, búsqueda
  Mouser normalizada, DigiKey con OAuth2 + búsqueda por palabra clave simulados (sin red real) y
  proveedor deshabilitado/seleccionado.
- BOM: lectura de esquemático y subhojas, agrupación de resistencias, unidades múltiples del mismo
  símbolo, exclusión de símbolos de alimentación/`in_bom no`, CSV con comillas/comas, respaldo y
  escritura atómica, y BOM del proyecto de ejemplo `U1 DEMO-REG-3V3`.
- CLI: ayuda/versión, inspección, dry-run, importación, validación, historial, SQLite, creación de
  proyecto en blanco, credenciales Mouser/CSE cifradas en SQLite global y migración desde
  `config.json`, cuenta CSE sin fugar la contraseña y códigos de salida.

`kicad-cli` se usa cuando está instalado para validar exportaciones; ver
[`docs/VERIFICACION.md`](docs/VERIFICACION.md) para comandos y resultados reales de esta entrega.

## Limitaciones conocidas

- Component Search Engine no ofrece una API REST pública documentada para terceros; KiparThub usa
  la búsqueda pública y el endpoint autenticado del Library Loader oficial (`st=4&lt=4`). Estos
  endpoints privados pueden cambiar sin aviso y la descarga real depende de que la cuenta CSE del
  usuario tenga permisos y acepte los términos de CSE. La importación manual del ZIP es el respaldo.
- La API de búsqueda de Mouser no entrega símbolos, huellas ni modelos 3D; para CAD completo hay
  que adjuntar un ZIP KiCad autorizado.
- El proveedor nativo Farnell/Newark/element14 API v1.5 solo se ha probado con HTTP simulado en
  este entorno (no se dispuso de una API key real); la API no entrega archivos CAD y la moneda se
  deduce de la tienda seleccionada.
- La conversión KiCad 5 de huellas sin `kicad-cli` reescribe solo la cabecera a `(footprint ...)`;
  KiCad 10 acepta la estructura legacy, pero se recomienda revisar/validar la huella en KiCad.
- La vigilancia de Descargas es un sondeo periódico con dos lecturas estables; puede tardar unos
  segundos en detectar un ZIP y no garantiza detectar archivos reemplazados sin cambiar tamaño/fecha.
- La vista previa integrada muestra pads de huella y lista de pines del símbolo; no es un visor 3D.
  Para el 3D integrado se ofrece abrir el proyecto/modelo en KiCad.
- La heurística de dimensiones STEP no es una certificación CAD; la orientación final debe
  revisarse en el visor 3D.
- No se ha compilado ni probado en Windows ni macOS en hardware real; la configuración Tauri y
  los jobs de CI están preparados. Los instaladores nativos solo se generaron localmente en Linux
  (`.deb`) y el paquete Arch local con `makepkg`.
- El AppImage es opcional en `scripts/package-linux.sh` y requiere `appimagetool`/`linuxdeploy`;
  no estaban instalados en el entorno de verificación, por lo que no se generó.
- La descarga real del datasheet de Mouser probada en este entorno devolvió contenido no PDF
  (probable página de proveedor/anti-bot); se rechazó correctamente y se conservó la URL.
- La API de Mouser tiene límites publicados de 30 llamadas/minuto y 1000/día (50 resultados por
  llamada).

## Seguridad

- Las claves de API y la contraseña CSE se guardan cifradas (AES-256-GCM) en la base de datos
  SQLite global (`app_credentials`) o se leen de variables de entorno; se mantiene lectura
  compatible de keyring/`config.json` antiguos, que se migran a SQLite. Nunca se guardan en texto
  plano en proyectos, SQLite, caché, manifiestos, `AGENTS.md`, logs ni URLs visibles. Las URLs se
  redactan (`apiKey=***`) y la contraseña CSE solo se envía en la cabecera HTTP Basic.
- Los ZIP se leen sin extraer a disco: se rechazan traversal/absolutas/symlinks, se aplican límites
  de entradas, tamaño por entrada, tamaño total y ratio de compresión (configurables mediante
  `ArchiveLimits`).
- Las rutas de proyecto se resuelven bajo la raíz del proyecto; los datasheets y modelos se
  guardan con nombres saneados y las rutas generadas usan `${KIPRJMOD}`.
- Las escrituras usan archivos temporales y renombrado atómico; los archivos existentes que se
  modifican se respaldan una vez como `.kiparthub.bak`.
- No se modifican bibliotecas globales de KiCad, esquemáticos, placas ni archivos ajenos al
  proyecto; no se ejecutan comandos destructivos sobre proyectos reales.
- Los límites de descarga y timeout son configurables en `config.json` (`max_download_mb`,
  `request_timeout_seconds`), y las operaciones de red tienen reintentos limitados y cancelación.

## Documentación adicional

- [`docs/PROVIDERS.md`](docs/PROVIDERS.md): interfaces oficiales, endpoints, campos y limitaciones.
- [`docs/VERIFICACION.md`](docs/VERIFICACION.md): pruebas ejecutadas, resultados y limitaciones.
- [`docs/MIGRACION.md`](docs/MIGRACION.md): registro de paridad y retirada del plugin anterior.
