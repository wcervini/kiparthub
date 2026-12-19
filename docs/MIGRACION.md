# Migración de TecnoKey (Python/KiCad) a KiparThub Desktop (Rust/Tauri)

Registro de ejecución de las etapas de migración. Todos los resultados son comprobaciones
ejecutadas en este entorno (Linux CachyOS/Arch, Rust 1.98.1, Node 24.19.0, KiCad 10.0.9);
las limitaciones no verificadas se indican explícitamente en `docs/VERIFICACION.md`.

## Etapa 1 — Análisis del repositorio

- Estado inicial: implementación Python en `src/tecnokey/`, plugin `kicad_plugin/{ipc,swig}`,
  63 pruebas `unittest`, empaquetado `tools/build_packages.py`, ejemplo regenerable.
- Dependencias Python de ejecución: solo biblioteca estándar (`tkinter` para la GUI).
- Instalaciones externas detectadas: plugin SWIG en
  `~/.local/share/kicad/10.0/scripting/plugins/org_tecnokey_componentes` (retirado en etapa 17 con
  respaldo), configuración `~/.config/tecnokey/config.json` (preservada y compatible) y caché
  `~/.cache/tecnokey` (preservada).
- Matriz funcional: ver tabla inferior.

## Matriz de migración (estado final)

| Funcionalidad existente | Implementación Python | Implementación Rust | Pruebas | Estado |
| --- | --- | --- | --- | --- |
| Modelos de componente, precios, alternativas, informes | `models.py` | `kiparthub-core::models` | `kiparthub-core` unitarias, CLI, serialización | Completado |
| Estados comerciales (activo/preferido/nuevo/NRND/LTB/EOL/obsoleto/descatalogado/desconocido) | `lifecycle.py` | `kiparthub-core::lifecycle` | Normalización, stock≠estado, confirmación, etiquetas | Completado |
| Errores de dominio en español y códigos de salida | `errors.py`, `cli.py` | `kiparthub-core::error` | Mensajes, exit codes 0/1/2/3/4 | Completado |
| Configuración, rutas OS, clave 0600 y compatibilidad `config.json` | `config.py` | `kiparthub-core::config` + `keyring` | Env vars, archivo 0600, sin fuga de clave | Completado |
| Caché JSON con caducidad | `cache.py` | `kiparthub-core::cache` | Acierto, expiración, limpieza, sin secretos | Completado |
| Cliente HTTP, reintentos, límites, redacción | `http.py` | `kiparthub-core::http` (ureq/rustls) | Simulado 503, tamaño, cancelación, `apiKey=***` | Completado |
| Catálogo/historial persistente | solo manifiesto | `kiparthub-core::catalog` (SQLite + migraciones) | Migraciones, historial, limpiar sin borrar proyectos | Completado |
| Cliente Mouser v1/v2, parseo, alternativas | `providers/mouser.py` | `kiparthub-mouser` | 9 pruebas simuladas + búsqueda real NE555P/LM358 | Completado |
| CSE búsqueda y descarga autenticada ZIP KiCad | `providers/cse.py` (solo manual) | `kiparthub-cse` (catálogo público + descarga Basic con cuenta) | Búsqueda real, 401 real, mock descarga, ZIP | Completado (descarga autenticada pendiente de validar con cuenta del usuario) |
| S-expression KiCad preservando texto | `sexpr.py`, `symbol_lib.py`, `footprint_lib.py`, `lib_tables.py` | `kiparthub-kicad` | 6 pruebas de formatos, exportación `kicad-cli` | Completado |
| AGENTS.md con marcadores y catálogo | `agents_md.py` | `kiparthub-kicad::agents_md` | Preservación, marcadores dañados/duplicados | Completado |
| Detección de proyecto y manifiesto | `project.py` | `kiparthub-kicad::project` + `kiparthub-cad::importer` | `.kicad_pro`, carpeta, manifiesto inválido | Completado |
| ZIP seguro, `.pretty` y clasificación | `archive.py` | `kiparthub-cad::archive` | Traversal, absolutas, symlinks, ratio zip bomb, tamaños | Completado |
| Datasheets PDF | `datasheet.py` | `kiparthub-cad::datasheet` | Firma/EOF, tamaño, dedupe, PDF heredado, fallo conserva URL | Completado |
| Modelos 3D y validación geométrica | `model3d.py` | `kiparthub-cad::model3d` | STEP/WRL, escala, rotación, offset, dimensiones | Completado |
| Correspondencia pines/pads | inexistente | `kiparthub-cad` + `kiparthub-kicad::symbol_lib` | Aviso de desajuste en importación | Completado |
| Importación, backups, idempotencia, dry-run | `project.py` | `kiparthub-cad::importer` | Preview, conflictos, `.tecnokey.bak`, reimportación, proyecto movido | Completado |
| CLI, JSON, dry-run y comandos nuevos | `cli.py` | `kiparthub-cli` (clap) | 5 pruebas de integración CLI | Completado |
| GUI | `ui/tk_app.py` | Tauri 2 + Svelte 5 + TypeScript | `svelte-check` 0 errores, `vite build`, `cargo check/test`, bundle `.deb` | Completado |
| Plugin IPC/SWIG y Python | `kicad_plugin/`, `src/`, `tools/` | No aplica (app independiente) | Retirado del repo y desinstalado del sistema | Completado |
| Empaquetado | `tools/build_packages.py` | Cargo, scripts Linux/Arch, CI GitHub Actions | Release compilado, tar.gz, `.pkg.tar.zst`, `.deb` | Completado |
| Ejemplo reproducible | `tools/build_example.py` | Ejemplo versionado + validación `kicad-cli` | `validate-project` Rust/Python, exportaciones SVG | Completado |

## Etapas 2–13 — Implementación

- Workspace Cargo con `kiparthub-core`, `kiparthub-mouser`, `kiparthub-cse`, `kiparthub-kicad`,
  `kiparthub-cad`, `kiparthub-cli` y `desktop/src-tauri`; frontend Svelte 5 en `desktop/frontend`.
- Dependencias estables elegidas: Tauri 2.13, Svelte 5.61, Vite 8.4, TypeScript 5.9,
  ureq 2.12 (rustls), rusqlite 0.32 (SQLite embebido), zip 2.6, keyring 3.6, clap 4.6.
- Mouser: endpoints v1/v2, pagos/cantidades, `Errors[]`, redacción de clave, rate limit 30/min,
  caché sin credenciales, cancelación con `AtomicBool`, alternativas verificadas activas con
  fuente/fecha y nota de revisión eléctrica/mecánica.
- CSE: catálogo público de búsqueda y descarga autenticada del ZIP KiCad mediante el flujo del
  Library Loader oficial (HTTP Basic, `st=4&lt=4`), cuenta en keyring/archivo 0600 y conversión
  automática de huellas KiCad 5; importación manual y vigilancia opcional de Descargas como
  respaldo.
- Importación: plan previo en memoria, escrituras atómicas, copias `.tecnokey.bak`, preservación
  de entradas ajenas y texto de `AGENTS.md`, avisos de pines/pads, modelos 3D y datos ausentes.
- Catálogo SQLite con migración v1, historial, proyectos recientes y limpieza de caché sin tocar
  recursos de proyectos.

## Etapa 14 y 20 — Pruebas y validación

- `cargo fmt --all -- --check`: correcto.
- `cargo clippy --workspace --all-targets -- -D warnings`: correcto.
- `cargo test --workspace`: 97 pruebas propias pasan (23 cad, 20 core, 12 mouser, 10 cse, 7
  providers, 14 kicad, 9 integración CLI, 2 backend Tauri); ver `docs/VERIFICACION.md` para
  salida real.
- Frontend: `npm run check` (svelte-check) 0 errores/0 avisos; `npm run build` correcto.
- `cargo build --release -p kiparthub-cli -p kiparthub-desktop`: correcto.
- `tauri build --bundles deb`: `.deb` generado (5,95 MiB).
- Validación cruzada: `validate-project` Rust sobre el proyecto Python = OK;
  `validate-project` Python sobre proyecto generado por Rust = OK.
- Prueba real Mouser con clave de usuario existente: búsqueda `NE555P` y `LM358` con resultados
  reales; importación de metadatos `LM358` OK; descarga de datasheet devolvió contenido no PDF,
  validado y rechazado conservando URL (comportamiento esperado ante fallo de proveedor).
- `kicad-cli 10.0.9` exportó símbolo y huella del proyecto importado a SVG (rc=0).

## Etapa 15 — Distribución

- CI: `.github/workflows/ci.yml` con formato, clippy, pruebas, compilación CLI/escritorio,
  instaladores Tauri y artefactos con `SHA256SUMS.txt` para Linux/Windows/macOS. El workflow
  no se ha ejecutado en GitHub Actions desde este entorno local.
- Linux local: `scripts/package-linux.sh` genera tar.gz y suma SHA256 (AppImage solo si existen
  `appimagetool`/`linuxdeploy`, no instalados aquí); `scripts/package-arch.sh` generó
  `dist/arch/kiparthub-desktop-bin-2.0.0-1-x86_64.pkg.tar.zst` con `makepkg`. El `.deb` de Tauri
  quedó en `target/release/bundle/deb/`.
- Windows/macOS: configuración Tauri y jobs de CI preparados; no compilados ni probados en
  hardware real en esta sesión.

## Etapa 16 — Paridad

- Mismo fixture `examples/fixtures/LIB_DEMO-REG-3V3.zip` importado con Python y Rust:
  - Propiedades del símbolo: idénticas (16 propiedades).
  - `symbol_ref`/`footprint_ref` `tecnokey:DEMO-REG-3V3`, modelo `libraries/3dmodels/DEMO-REG-3V3.step`,
    manifiesto y tablas equivalentes.
  - Única diferencia deliberada: datasheet en `datasheets/<Fabricante>/<MPN>.pdf` (nuevo requisito)
    frente a `datasheets/<Fabricante>/<MPN>/<archivo>.pdf` antiguo; el validador Rust reconoce
    ambas estructuras y el proyecto de ejemplo antiguo valida sin cambios.
- Funcionalidades que dejan de ser necesarias: plugin IPC/SWIG, paquetes PCM y GUI tkinter.

## Etapa 17 — Desinstalación del plugin y limpieza

- Inventario verificado en `~/.local/share/kicad/10.0/scripting/plugins/org_tecnokey_componentes`:
  `__init__.py`, `icon.png`, `LICENSE` y copia de `lib/tecnokey/*` (incluido `ui/tk_app.py`);
  todos los archivos pertenecían al plugin de TecnoKey. No se encontró instalación IPC ni
  accesos directos.
- Respaldo previo: `~/.local/share/tecnokey/backups/org_tecnokey_componentes-swig-1.0.0-2026-12-18.tar.gz`
  con lista de archivos `.files.txt`.
- Retirado únicamente ese directorio; se preservaron KiCad, otros plugins, proyectos y
  `~/.config/tecnokey/config.json` / `~/.cache/tecnokey` como compatibilidad de configuración.
- Repositorio: eliminados `src/`, `kicad_plugin/`, `tools/`, `tests/` Python, `pyproject.toml`,
  `resources/` y `dist/` antiguo; sin referencias a Python/IPC/SWIG en el código ejecutable.

## Etapa 18 y 19 — Documentación final

- `README.md` reescrito como documentación de una aplicación Rust independiente.
- `AGENTS.md` reescrito con arquitectura, comandos y seguridad del proyecto Rust.
- `docs/PROVIDERS.md` y `docs/VERIFICACION.md` actualizados a Rust/Tauri.
