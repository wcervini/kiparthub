# Verificación ejecutada

Fecha: **2026-12-19**. Entorno: Linux (CachyOS/Arch), Rust/Cargo **1.98.1**, Node **24.19.0**,
npm **12.2.3**, KiCad/`kicad-cli` **10.0.9**, WebKitGTK 2.54.5. Las pruebas reales se hicieron en
este entorno; Windows, macOS y GitHub Actions no se ejecutaron en esta sesión.

## 1. Calidad y pruebas Rust

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Resultado:

- `cargo fmt --all -- --check`: correcto.
- `cargo clippy --workspace --all-targets -- -D warnings`: correcto, sin avisos.
- `cargo test --workspace`: **97 pruebas propias, 97 OK, 0 fallos, 0 omitidas**:
  - `kiparthub-cad`: 23 (archivo ZIP/seguridad, `.pretty`, licencias, datasheet, modelos 3D,
    importador completo, dry-run, idempotencia, pines/pads, proyecto movido, manifiesto corrupto,
    vigilancia de Descargas, conversión automática KiCad 5 con/sin `kicad-cli`).
  - `kiparthub-core`: 20 (estados comerciales, filtros, caché, configuración 0600, redacción de URL,
    rate limit, catálogo SQLite/migraciones, limpieza de caché sin borrar importados; cifrado
    AES-GCM, respaldo de clave maestra en archivo 0600, persistencia y actualización de proveedores
    conservando secretos; credenciales globales Mouser/CSE cifradas en SQLite, sincronización con
    proveedores y migración desde `config.json`; migración de directorio heredado
    `tecnokey`→`kiparthub` y renombrado de base de datos).
  - `kiparthub-providers`: 7 (proveedor genérico: mapeo, Basic/API key, filtros de recursos;
    proveedor deshabilitado/seleccionado; Mouser normalizado; DigiKey OAuth2 + búsqueda por
    palabra clave con transporte simulado; DigiKey sin credenciales con error claro; Farnell API
    v1.5 con HTTP simulado: parámetros, mapeo de producto/precio/stock/estado y error claro sin
    API key).
  - `kiparthub-desktop` (backend Tauri): 2 (la biblioteca local refleja la presencia real de
    símbolo, huella, modelo 3D y datasheet en el proyecto; mapeo de resultado de proveedor a
    componente importable con precio, stock y ciclo de vida).
  - `kiparthub-mouser`: 12 (endpoints v1/v2, parseo de precios/stock/encapsulado, clave inválida sin
    fuga, caché sin clave, reintento 503, credenciales ausentes, stock≠activo, cancelación,
    alternativas con fuente/fecha/nota de compatibilidad; BOM: elección de escala por cantidad y
    enriquecimiento con precio/stock/SKU/estado/URL/total; no encontrado y credenciales ausentes).
  - `kiparthub-kicad`: 14 (6 de integración: S-expressions, símbolos/propiedades/pines,
    huellas/modelos, tablas preservando entradas ajenas/CRLF, `AGENTS.md` preservado y marcadores
    dañados; 5 de BOM: lectura de esquemático/subhojas, agrupación y cantidades, CSV con
    comillas/comas/cabeceras en español, precio/moneda/total/Mouser, respaldo y BOM del ejemplo;
    3 de proyecto en blanco: archivos/tablas/biblioteca, rechazo de existentes/nombres inválidos y
    carpeta destino inexistente).
  - `kiparthub-cse`: 10 (búsqueda pública y parseo, descarga con cabecera Basic y `st=4&lt=4` sin
    credenciales en URL, mapeo 401/errores, rechazo de no-ZIP, prueba de cuenta con mock;
    importación BOM: solo añade faltantes, omite existentes sin red y error de cuenta ausente).
  - `kiparthub-cli` (integración): 7 (ayuda/versión/comandos, inspección, dry-run, importación
    completa, reimportación idempotente, validación, historial/biblioteca SQLite, licencia
    restrictiva código 4 y confirmación, configuración 0600 de Mouser y CSE sin exponer secretos,
    BOM desde esquemático y escritura CSV con nuevas columnas, ejemplo).
  - `kiparthub-desktop` y `kiparthub-cli` binarios: compilan con sus pruebas.

## 2. Frontend y aplicación de escritorio

```bash
cd desktop/frontend
npm ci
npm run check
npm run build
cd ../..
cargo build --release -p kiparthub-cli
cd desktop && ./frontend/node_modules/.bin/tauri build --no-bundle
cd desktop && ./frontend/node_modules/.bin/tauri build --bundles deb
```

Resultado:

- `svelte-check`: **0 errores, 0 avisos**.
- `vite build`: correcto (127 módulos; JS ~104 kB, CSS ~13 kB minificados).
- `cargo build --release -p kiparthub-cli` y `tauri build --no-bundle`: correctos. **Corrección:**
  `cargo build --release -p kiparthub-desktop` sin `--features tauri/custom-protocol` genera un
  binario que intenta cargar `http://localhost:1420` y muestra la ventana en blanco con
  «Could not connect to localhost: Connection refused»; el binario de producción debe compilarse
  con `tauri build --no-bundle` (o con el feature `tauri/custom-protocol`).
- `tauri build --bundles deb`: generó `target/release/bundle/deb/KiparThub Desktop_2.0.0_amd64.deb`
  (5,95 MiB).
- La ventana Tauri no se abrió de forma interactiva para no interferir con el escritorio del
  usuario; se validaron compilación, pruebas del backend y construcción del bundle.
- **Renombrado de binarios y documentación:** los binarios pasan a llamarse `kiparthub` (CLI,
  paquete `kiparthub-cli`) y `kiparthub-desktop` (escritorio, paquete `kiparthub-desktop`,
  producto Tauri `KiparThub Desktop`); se conservan los identificadores internos `kiparthub` por
  compatibilidad. `README.md` es la documentación principal en inglés y `README.es.md` la
  secundaria en español.

## 3. KiCad 10.0.9 y proyecto de ejemplo

```bash
target/debug/kiparthub validate-project --project examples/proyecto-ejemplo
kicad-cli sym export svg -o /tmp/.../svg proyecto/libraries/symbols/KiparThub.kicad_sym
kicad-cli fp export svg -D KIPRJMOD=proyecto -o /tmp/.../fp proyecto/libraries/footprints/KiparThub.pretty
```

Resultado real:

- Proyecto de ejemplo antiguo (estructura de datasheet heredada): validación Rust **rc=0**, con
  símbolo válido (`DEMO-REG-3V3`), huella de 4 pads, modelo STEP con ruta `${KIPRJMOD}`, escala 1:1,
  rotación 0°, desplazamiento compatible y dimensiones 7.00 × 6.50 × 1.70 mm coherentes con los
  pads 8.30 × 6.10 mm, datasheet resoluble y `AGENTS.md` con marcadores válidos.
- Importación del fixture `examples/fixtures/LIB_DEMO-REG-3V3.zip` en carpeta temporal: crea
  símbolo, huella, STEP, PDF en `datasheets/TecnoKey_Demo/DEMO-REG-3V3.pdf`, tablas, manifiesto y
  `AGENTS.md`; `validate-project` **rc=0**; reimportación sin duplicados.
- `kicad-cli sym export svg` y `fp export svg` sobre el proyecto importado: **rc=0** ambos.
- Prueba unitaria de proyecto movido: tablas y huella conservan `${KIPRJMOD}`, sin rutas absolutas;
  `validate-project` resuelve datasheet/modelo tras renombrar la carpeta.
- La validación cruzada de Python sobre el proyecto generado por Rust también fue **rc=0** antes
  de retirar Python del repositorio.

## 4. Mouser real (con credenciales disponibles del usuario)

Comandos ejecutados con la configuración existente `~/.config/kiparthub/config.json` (sin imprimir
la clave; caché y datos aislados en `/tmp/opencode/tecnokey-real`):

```bash
target/release/kiparthub search NE555P --provider mouser --limit 3 --show-warnings --json
target/release/kiparthub search LM358 --provider mouser --limit 10 --show-warnings --json
target/release/kiparthub import LM358 --index 2 --project /tmp/opencode/tecnokey-real/project --show-warnings --json
```

Resultados reales:

- `NE555P`: **rc=0**, 3 resultados reales de Texas Instruments (`NE555P` con stock 59.699 y precio
  desde 0,524 €; `NE555PWRG4` EOL stock 2.766; `NE555PWG4` EOL stock 1.352). `LifecycleStatus`
  vacío se mostró como estado desconocido; el stock no se usó como estado. Mouser devolvió
  `DataSheetUrl` vacío en esos resultados.
- `LM358`: 10 resultados reales; varios con datasheet (`LM358.pdf` en Mouser) y estados variables
  (unknown, EOL, NRND).
- Importación real de metadatos de `LM358` (Diodes Incorporated, estado desconocido): **rc=0**;
  creó tablas, biblioteca de símbolos vacía válida, manifiesto y `AGENTS.md` con advertencias de
  CAD ausente y estado desconocido; no inventó símbolo/huella/modelo.
- Descarga real del datasheet: Mouser devolvió contenido que no comenzaba con `%PDF-`; KiparThub lo
  rechazó como **«Datasheet inválido»**, conservó la URL original en el manifiesto y registró el
  aviso para reintentar. No se pudo completar una descarga real de PDF en este entorno.
- La salida JSON/err no contenía `apiKey` ni el valor de la clave.

## 5. Paridad Python ↔ Rust (antes de retirar Python)

- Se importó el mismo fixture con la CLI Python y la CLI Rust en carpetas temporales:
  - 16 propiedades de símbolo idénticas (`Reference`, `Value`, `Footprint`, `Datasheet`,
    `Description`, `Manufacturer`, `MPN`, `Supplier`, `Lifecycle Status/Raw/Source/Verified`,
    `Datasheet Local`, `License Note`, etc.).
  - `symbol_ref`/`footprint_ref` `tecnokey:DEMO-REG-3V3`, modelo
    `libraries/3dmodels/DEMO-REG-3V3.step` y manifiesto equivalentes.
  - Diferencia deliberada según el nuevo requisito: datasheet directamente en
    `datasheets/<Fabricante>/<MPN>.pdf`; Rust también localiza y valida la estructura heredada
    `datasheets/<Fabricante>/<MPN>/<archivo>.pdf` del proyecto de ejemplo.
- ZIP real de SamacSys descargado en `~/Descargas/LIB_2N7002P.zip`: importación en proyecto
  temporal con `--no-download` **rc=0**; se importaron símbolo, huella legacy (`module`),
  STEP y URL de datasheet de Nexperia; se omitió `How_To_Use_Models.pdf` como datasheet;
  la huella se convirtió automáticamente con `kicad-cli fp upgrade` al formato actual
  (`version 20260206`, `generator pcbnew`); `validate-project` **rc=0**;
  `kicad-cli sym/fp export svg` **rc=0**.
- Component Search Engine (implementación dentro de la app, no plugin KiCad):
  - Búsqueda pública real `target/release/kiparthub search 2N7002P --provider cse` y
    `cse search 2N7002P --json`: **rc=0**, 10 resultados reales con `PartID`, fabricante,
    datasheet y disponibilidad 3D (p. ej. `2N7002P` Nexperia PartID 423264, `2N7002P,215`
    PartID 647594).
  - Endpoint de descarga KiCad `https://componentsearchengine.com/ga/model.php?st=4&lt=4&partID=…`
    comprobado en vivo con credenciales ficticias: HTTP 401 y mensaje en español
    «Component Search Engine rechazó las credenciales (HTTP 401/403)…», sin incluir la
    contraseña ni el email en la URL/mensaje; la configuración `cse_email`/`cse_password` en
    archivo quedó con permisos 0600 y `config status` no mostró la contraseña.
  - **No se dispuso de una cuenta CSE real en esta sesión**, por lo que no se ejecutó una descarga
    autenticada completa con éxito; el flujo de cabecera Basic, ZIP y errores está cubierto con
    transporte HTTP simulado y el usuario debe validarlo con **Probar conexión** tras guardar su
    cuenta.
  - **Corrección de persistencia de credenciales**: el crate `keyring` no activaba features de
    plataforma por defecto y usaba el almacén simulado en memoria (guardaba y devolvía éxito,
    pero no persistía entre procesos). Se activaron `apple-native`, `windows-native`,
    `sync-secret-service` y `crypto-rust`; comprobado guardando en el gestor del sistema y
    leyendo en un proceso nuevo (`cse_configured=true`, origen «gestor de credenciales del
    sistema»), y borrando después (`cse_configured=false`).
- Estados/filtros/alternativas/caché/errores se portaron con pruebas equivalentes (simuladas).
- Se observó y corrigió un error de orden de retorno de `rename_symbol` durante el desarrollo
  (el primer valor es el bloque renombrado, no el nombre antiguo).

## 6. Distribución

```bash
./scripts/package-linux.sh
./scripts/package-arch.sh
```

- `dist/linux/kiparthub-desktop-2.0.0-linux-x86_64-unknown-linux-gnu.tar.gz` generado con
  `SHA256SUMS.txt`; `appimagetool`/`linuxdeploy` no están instalados, por lo que el AppImage se
  omitió (el script lo soporta si existen).
- `dist/arch/kiparthub-desktop-bin-2.0.0-1-x86_64.pkg.tar.zst` generado con `makepkg` local
  (validado el empaquetado; no se probó instalación en un Arch limpio).
- `.deb` generado por Tauri en `target/release/bundle/deb/`.
- `.github/workflows/ci.yml` preparado para Linux/Windows/macOS; **no ejecutado** en GitHub
  Actions desde este entorno. Windows/macOS no se compilaron.

## 7. Desinstalación del plugin instalado (etapa 17)

- Inventario en `~/.local/share/kicad/10.0/scripting/plugins/org_tecnokey_componentes`:
  `__init__.py`, `icon.png`, `LICENSE`, `lib/tecnokey/*` (incluida UI tkinter) y `__pycache__`;
  todos propiedad de KiparThub. No había instalación IPC ni accesos directos.
- Respaldo: `~/.local/share/kiparthub/backups/org_tecnokey_componentes-swig-1.0.0-2026-12-18.tar.gz`
  y lista `.files.txt`.
- Retirado únicamente ese directorio; el directorio `scripting/plugins` quedó vacío.
  Se preservaron KiCad, otros plugins, proyectos y la configuración/caché del usuario.
- Repositorio sin `src/`, `kicad_plugin/`, `tools/`, `tests/` Python, `pyproject.toml` ni
  referencias ejecutables a Python/IPC/SWIG.

## 7.1 BOM, precios Mouser y componentes faltantes

- BOM y UI: lectura de esquemático/subhojas, agrupación y cantidades, CSV con precio unitario,
  moneda, total por línea, columnas Mouser y cabeceras en español/alias; botón **Totalizar** y
  cuadro **Total de componentes** por moneda; edición en tabla y respaldo `.kiparthub.bak`.
- BOM + Mouser real: sobre una copia temporal del esquemático de ejemplo sustituyendo el MPN por
  `NE555P`/Texas Instruments, `kiparthub bom --lookup-mouser` devolvió una coincidencia real:
  precio 0,524 EUR, total 0,524 EUR, SKU `595-NE555P`, stock 59.699, disponible=true, estado
  «Estado desconocido» y URL de Mouser; el CSV incluyó todas las columnas.
- Añadir faltantes: pruebas con HTTP simulado verifican que los componentes ya presentes en
  manifiesto/bibliotecas se omiten sin red y solo se busca/descarga/importa el faltante; sin
  cuenta CSE y con faltantes devuelve error claro.

## 7.2 Proveedores y cierre de aplicación

- Migración SQLite 2 crea `providers` y siembra Mouser/CSE por defecto; la migración 3 añade
  DigiKey por defecto (capacidad inicial solo datasheet) y la migración 5 añade Farnell
  (`api.element14.com`, tienda `es.farnell.com`). Los secretos se cifran con AES-256-GCM
  (clave maestra en keyring y respaldo en `~/.config/kiparthub/providers.key` 0600) y se comprueba
  que en el archivo SQLite no aparece el texto plano.
- La búsqueda unificada se probó con Mouser simulado, proveedor genérico simulado (cabecera Basic,
  API key en URL, filtros por huella/3D/pinout y proveedor seleccionado/deshabilitado) y DigiKey
  simulado (token OAuth2 en `/v1/oauth2/token`, cabecera `Authorization: Bearer`,
  `X-DIGIKEY-Client-Id`, `POST /products/v4/search/keyword`, precio por escala 1, stock, SKU, URL,
  datasheet y estado). **No se realizó una búsqueda real contra DigiKey** en esta sesión porque no
  se dispuso de Client ID/Client Secret del usuario; el usuario debe guardarlos en Proveedores y
  probar la búsqueda real.
- El botón de cerrar aplicación (`quit_app`) se compila y está conectado en la barra superior; no se
  automatizó el clic en la ventana Tauri.

## 7.3 Creación de proyecto KiCad en blanco

- `kiparthub project create --parent <carpeta> --name <nombre>` crea el proyecto y la prueba de
  integración CLI comprueba los archivos (`.kicad_pro`, `.kicad_sch`, `.kicad_pcb`, tablas,
  biblioteca local, manifiesto y `AGENTS.md`), que `validate-project` devuelva `ok: true` y que
  una segunda creación sobre la misma carpeta falle sin sobrescribir.
- Con KiCad 10.0.9 instalado, la prueba ejecuta `kicad-cli sch export svg` y
  `kicad-cli pcb export stats` sobre el proyecto generado y ambos terminan correctamente.
- El botón y formulario de Inicio (`create_blank_project`) se validan con `svelte-check`,
  compilación del frontend y compilación del backend Tauri; no se automatizó el clic en la ventana.

## 7.4 Credenciales globales Mouser/CSE en SQLite

- Migración SQLite 4 crea `app_credentials`; la clave de Mouser y el email/contraseña de CSE se
  guardan cifrados con AES-256-GCM y se sincronizan con los proveedores sembrados `Mouser` y
  `Component Search Engine`.
- Las pruebas de `kiparthub-core` y la integración CLI comprueban que los secretos no aparecen en
  texto plano en `kiparthub.db`, que `config.json` ya no recibe secretos nuevos, que `config
  status` informa del origen «base de datos SQLite global (cifrada)» y que un `config.json`
  heredado se migra a SQLite eliminando sus claves antiguas (con `KIPARTHUB_DISABLE_KEYRING=1` en
  pruebas para no tocar el keyring del usuario).
- Las variables de entorno siguen teniendo prioridad y se mantiene lectura compatible de
  keyring/`config.json`; no se ejecutó una prueba real de Mouser/CSE en esta sesión.

## 7.5 Sincronización de la biblioteca local con el proyecto abierto

- `project_components` conserva las entradas del manifiesto, las enriquece con el catálogo y
  comprueba archivos reales. También recorre todas las bibliotecas locales `*.kicad_sym` y
  `*.pretty/*.kicad_mod`, y detecta modelos STEP/STP/WRL por MPN aunque falte la ruta en el
  manifiesto. Los componentes que solo aportan metadatos siguen mostrando sus distintivos atenuados.
- La pestaña Biblioteca refresca al entrar y con **Actualizar** tanto los componentes como
  `project_info` y la validación visible; al abrir otro proyecto se limpia la lista anterior.
- En `Custom_Keyb` el manifiesto contiene tres entradas; la vista suma recursos de las bibliotecas
  `Custom_Keyb`, `TecnoKey` y `KiparThub` aunque algunos no estén declarados en el manifiesto.

## 7.6 Importación desde la búsqueda multi-proveedor

- La tabla de resultados de **Proveedores → Buscador** permite seleccionar/deseleccionar cada
  proveedor (casilla de grupo que marca todos sus resultados importables) y cada elemento
  individual; los resultados importables se preseleccionan al buscar.
- **Importar seleccionados** ejecuta `providers_import`: CSE descarga el ZIP KiCad autenticado y lo
  importa con símbolo/huella/3D/datasheet; Mouser, DigiKey y genéricos importan metadatos y el
  datasheet disponible mediante `ProjectImporter`. Se respetan las confirmaciones de estados
  desaconsejados y licencias restrictivas mediante casillas opcionales. Si un MPN coincide en
  varios proveedores seleccionados se prioriza CSE y se omiten los duplicados.
- Verificación: `cargo test --workspace` 94 OK (incluye mapeo de resultado de proveedor a
  componente), `clippy` limpio, `svelte-check` 0 errores y binario release compilado con
  `tauri build --no-bundle`. La descarga real de CSE sigue pendiente de validar con la cuenta del
  usuario; las pruebas usan transporte simulado.

## 7.7 Proveedor Farnell / Element14 API v1.5

- Proveedor nativo `farnell` sembrado en SQLite (migración 5) con URL base
  `https://api.element14.com`, tienda por defecto `es.farnell.com`, API Key cifrada en
  `providers.api_key` (respaldo en `password`) y `storeInfo.id` en `username`.
- Petición verificada con HTTP simulado: `versionNumber=1.5`, `term=any:<consulta>`,
  `storeInfo.id`, `resultsSettings.responseGroup=large`, `callInfo.responseDataFormat=JSON` y
  `callInfo.apiKey`; la redacción de `callInfo.apiKey` en URLs/errores está cubierta en
  `kiparthub-core`.
- Mapeo verificado con respuesta JSON de ejemplo: MPN, marca, descripción, SKU, datasheet,
  `productURL`, precio por escala (`from`/`cost`), stock (`inv`), estado (`releaseStatusCode`) y
  moneda deducida de la tienda. Sin API key devuelve error claro.
- **Panel de escritorio Farnell:** pestaña dedicada con buscador (`farnell_search` usa el proveedor
  Farnell habilitado de SQLite), listado de resultados, ficha de detalle e importación al proyecto
  abierto mediante `providers_import` (metadatos + datasheet, con confirmación opcional de estados
  desaconsejados). Validado con `svelte-check` y compilación del frontend/backend; el clic en la UI
  no se automatizó.
- **No se ejecutó una búsqueda real contra la API de Farnell** porque no se dispuso de una API key
  en el entorno; la API no entrega CAD (solo metadatos/datasheet).

## 7.8 Rebranding completo a KiparThub

- **Datos y configuración:** directorios `~/.config/kiparthub`, `~/.local/share/kiparthub` y
  `~/.cache/kiparthub`, base `kiparthub.db`, variables `KIPARTHUB_*`, servicio keyring
  `kiparthub-desktop` y `providers.key` en el nuevo directorio de configuración.
- **Compatibilidad:** al primer arranque se copia el directorio heredado `tecnokey` al nuevo
  `kiparthub` y se renombra `tecnokey.db` a `kiparthub.db` si el nuevo no existe; las variables
  `TECNOKEY_*`, el keyring `tecnokey-desktop` y `config.json` siguen siendo legibles como respaldo.
- **KiCad:** nombres nuevos `KiparThub.kicad_sym`, `KiparThub.pretty`, `.kiparthub/manifest.json`,
  copias `.kiparthub.bak`/`.kiparthub.tmp`, apodo de biblioteca `kiparthub` y marcadores
  `KIPARTHUB-PLUGIN`. Los proyectos heredados con `tecnokey`, `TecnoKey.*`, `.tecnokey/manifest.json`
  y `TECNOKEY-PLUGIN` se siguen leyendo/validando y el bloque `AGENTS.md` se migra al actualizarlo.
- **Código:** crates renombrados a `kiparthub-core`, `kiparthub-mouser`, `kiparthub-cse`,
  `kiparthub-providers`, `kiparthub-kicad`, `kiparthub-cad` y `kiparthub-cli`; el tipo de error
  pasa a `KiparThubError`. El fixture `examples/proyecto-ejemplo` se conserva en formato heredado
  para probar compatibilidad.
- Verificado con 97 pruebas, `clippy` limpio, `svelte-check` 0 errores y binarios release
  reconstruidos. La migración automática de los directorios reales del usuario se ejecutará al
  arrancar el nuevo binario.

## 8. Limitaciones honestas de esta verificación

- No se ejecutó la interfaz Tauri de forma interactiva ni se automatizó clic en la ventana; se
  validó la compilación del frontend/backend y el bundle.
- Windows/macOS no se compilaron ni probaron en hardware real; solo hay configuración y CI.
- GitHub Actions no se ejecutó en remoto.
- AppImage no se generó por falta de `appimagetool`/`linuxdeploy`.
- No se completó una descarga real de datasheet PDF (el proveedor devolvió contenido no PDF);
  el comportamiento de fallo/reintento y la validación PDF están cubiertos con datos simulados.
- La vigilancia de Descargas es un sondeo por estabilidad de tamaño/fecha, no un inotify nativo.
- La descarga autenticada real de CSE no se completó por no disponer de la cuenta del usuario en
  la sesión; los endpoints privados del Library Loader pueden cambiar sin aviso. La importación
  manual del ZIP sigue siendo el respaldo.
- La conversión KiCad 5 sin `kicad-cli` instalado reescribe la cabecera a `(footprint ...)`;
  KiCad 10 la acepta (comprobado con exportación SVG), pero no moderniza todos los tokens legacy.
- Las comprobaciones 3D son heurísticas (STEP/VRML, escala, rotación, offset, dimensiones
  aproximadas); la orientación final debe revisarse en KiCad.

## 9. Versión 2.1.0 (2026-12-24)

- Búsqueda unificada con contratos tipados Svelte↔Tauri y selección de recursos a importar:
  datasheet, símbolo, huella y modelo 3D. CSE descarga su ZIP oficial y solo KiparThub copia los
  tipos seleccionados; los recursos desmarcados de componentes existentes se conservan.
- Biblioteca local ampliada para descubrir recursos en todas las bibliotecas del proyecto, incluidos
  archivos no presentes en el manifiesto, y reconocer modelos por MPN.
- Verificado en Linux: `cargo fmt --all -- --check`, `cargo check -p kiparthub-desktop`,
  `npm run check` (cero errores/avisos), `npm run build`, `git diff --check` y
  `tauri build --no-bundle`. No se ejecutó `cargo test` en esta actualización.
