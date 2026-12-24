# KiparThub Desktop

**English** | [Español](README.es.md)

Standalone desktop application built with **Rust**, **Tauri 2**, **Svelte 5** and **TypeScript**.
It searches electronic components across multiple providers (**Mouser**, **DigiKey**, **Farnell /
Newark / element14 API v1.5** and **Component Search Engine / SamacSys**), checks lifecycle
status, manages encrypted credentials, downloads datasheets and imports CAD resources (symbols,
footprints, 3D models) into **KiCad** projects without installing KiCad plugins.

The UI is currently in Spanish. The project ships a CLI (`kiparthub`), a local SQLite catalog and
portable KiCad libraries using `${KIPRJMOD}`.

> **Migration from TecnoKey:** runtime identifiers are now KiparThub: config/data/cache
> directories `~/.config/kiparthub`, `~/.local/share/kiparthub` and `~/.cache/kiparthub`,
> database `kiparthub.db`, `KIPARTHUB_*` environment variables, keyring service
> `kiparthub-desktop`, KiCad library nickname `kiparthub` with `KiparThub.kicad_sym` /
> `KiparThub.pretty`, `.kiparthub/manifest.json`, `.kiparthub.bak` backups and
> `KIPARTHUB-PLUGIN` markers. Existing `tecnokey` data directories/`tecnokey.db` are migrated
> automatically on first start; legacy environment variables, keyring entries and KiCad projects
> using `tecnokey` / `TecnoKey.*` / `TECNOKEY-PLUGIN` remain readable for compatibility.

> Version **2.1.0**. Verified on Linux (CachyOS/Arch) with Rust 1.98.1, Node 24.19.0 and
> KiCad 10.0.9. Executed tests and actual results are recorded in
> [`docs/VERIFICACION.md`](docs/VERIFICACION.md).

## Features

- **Mouser API** (v1/v2): manufacturer part number, Mouser part number, keyword and manufacturer
  search; price breaks, stock, lead time, package, links, datasheet and lifecycle status.
- Normalized lifecycle states: active, preferred, new, NRND, last-time-buy, EOL, obsolete,
  discontinued and unknown; the provider's original value is preserved. Stock is never used to
  infer that a part is active.
- Suggested Mouser alternatives verified as active, with differences, source, date and a warning
  to review electrical and mechanical compatibility.
- **Component Search Engine / SamacSys:** public catalog search, secure CSE account storage and
  authenticated KiCad ZIP download using the official Library Loader flow (`st=4&lt=4` for KiCad,
  HTTP Basic); manual import and optional Downloads watcher disabled by default are also available.
- **Automatic KiCad 5 conversion:** legacy `(module ...)` footprints are converted with
  `kicad-cli fp upgrade` when available or by rewriting the header to `(footprint ...)`; legacy
  `.lib` symbol libraries use `kicad-cli sym upgrade`.
- Safe KiCad project import: preview of files to create/modify, conflicts, `.kiparthub.bak`
  backups, atomic writes, idempotent re-import and `${KIPRJMOD}` paths.
- `.kicad_sym` symbols, `.kicad_mod`/`.pretty` footprints, STEP/STP/WRL 3D models, PDF datasheets,
  `sym-lib-table`/`fp-lib-table` library tables and `AGENTS.md` with a managed section and markers.
- Datasheet download and validation by manufacturer and part number; on failure, the original URL
  is kept for retry.
- 3D model validation (format, scale, rotation, offset and approximate STEP dimensions against
  pads) and symbol-pin-to-pad consistency warnings.
- Local SQLite catalog with migrations, import history, recent projects and per-project local
  library.
- **Create blank KiCad project** from Home or with `kiparthub project create`: creates a new folder
  with `.kicad_pro`, `.kicad_sch`, `.kicad_pcb`, `sym-lib-table`, `fp-lib-table`, the local
  `kiparthub` library (symbols, footprints and 3D models), manifest and `AGENTS.md`, without
  overwriting existing folders.
- **Farnell / Newark / element14 API v1.5:** native provider using the official Element14 Product
  Search API (`https://api.element14.com/catalog/products`, `versionNumber=1.5`, `term=any:…`,
  `storeInfo.id`, `resultsSettings.responseGroup=large`, `callInfo.responseDataFormat=JSON` and
  `callInfo.apiKey`). Maps MPN, brand, description, SKU, datasheet, product URL, quantity-tier
  price, stock and lifecycle status; API key and store ID are stored encrypted in SQLite with
  redaction in URLs/errors.
- **Provider manager:** add/edit/delete providers (Mouser, CSE, DigiKey, Farnell/Element14 or
  generic) with URL, username, email, password and API key; stored in SQLite with password/API
  key encrypted using AES-256-GCM and a master key in the OS credential store or a 0600 file.
  Each provider declares capabilities: datasheet, footprint, 3D model and pinout. DigiKey uses
  OAuth2 (`client_credentials`): Client ID in `username`, Client Secret in `password` (or API
  key). Farnell uses the API key in `api_key` (or `password` fallback) and the store ID in
  `username` (default `es.farnell.com`).
- **Unified provider search:** provider combo (including “All providers”), resource filters
  (datasheet/footprint/3D/pinout), results showing which provider has the part, and automatic BOM
  updates when a BOM exists (price, stock, SKU, status, availability, URL and datasheet). Results
  can be **selected/deselected by provider or by individual item** and **imported into the open
  project**: CSE downloads its KiCad ZIP (symbol/footprint/3D), while Mouser/DigiKey/Farnell/generic
  import available metadata and datasheets; when the same MPN appears in several selected
  providers, CSE is preferred. Before import/update, choose datasheet, symbol, footprint and 3D
  resources individually or use the all, datasheet-only and CAD-only presets.
- The local library view scans all project symbol/footprint libraries and discovers STEP/STP/WRL
  models by MPN, including resources not yet listed in the KiparThub manifest.
- **BOM generator/editor:** reads components from the KiCad schematic (including hierarchical
  sheets), groups equivalent references, computes quantities, includes unit price/currency/total,
  queries Mouser for quantity-tier prices, stock, SKU, lifecycle status, availability and URL,
  allows editing rows in the app and saving/loading an editable CSV (`BOM.csv`). Includes an
  **add missing components** action that reads the schematic, skips components already present and
  downloads/imports the rest from CSE.
- Desktop UI with light/dark theme, responsive layout, search progress and cancellation, footprint
  pad and symbol pin preview, and a button to open the project in KiCad.
- Full CLI with JSON output, `--dry-run` and documented exit codes.

## Architecture

```
.
├── Cargo.toml                  # Cargo workspace
├── crates/
│   ├── kiparthub-core/          # models, lifecycle, errors, config, HTTP, cache, SQLite
│   ├── kiparthub-mouser/        # Mouser v1/v2 client, rate limit, alternatives
│   ├── kiparthub-cse/           # CSE public catalog, authenticated KiCad ZIP download, fallback
│   ├── kiparthub-providers/     # unified Mouser/CSE/DigiKey/Farnell/generic search and filters
│   ├── kiparthub-kicad/         # S-expressions, symbols, footprints, tables, project, AGENTS.md, BOM
│   ├── kiparthub-cad/           # safe ZIP reading, datasheets, 3D models, importer, validation
│   └── kiparthub-cli/           # package for the `kiparthub` CLI binary (clap)
├── desktop/
│   ├── frontend/               # Svelte 5 + TypeScript + Vite
│   └── src-tauri/              # Tauri 2 backend and packaging configuration
├── examples/                   # example KiCad project and ZIP fixture
├── docs/                       # providers, verification and migration record
├── packaging/                  # .desktop launcher
├── scripts/                    # Linux and local Arch packaging
└── .github/workflows/ci.yml    # formatting, clippy, tests, builds and artifacts
```

Key responsibilities:

- **`kiparthub-core`**: shared types (`Component`, `PriceBreak`, `Alternative`, `ImportReport`),
  `LifecycleStatus`, configuration with `keyring`/0600 file, HTTP client with
  timeouts/retries/redaction/cancellation, JSON cache, rate limiter and SQLite catalog.
- **`kiparthub-mouser`**: consumes only documented Mouser fields; never logs the API key.
- **`kiparthub-kicad`**: edits KiCad text while preserving the rest of the file byte for byte;
  updates only the `kiparthub` entry in library tables and only the block between `AGENTS.md`
  markers.
- **`kiparthub-cad`**: all-or-nothing import planned in memory, configurable ZIP limits
  (`ArchiveLimits`), datasheets, 3D validation, pin/pad checks, manifest and backups.
- **`kiparthub-providers`**: unified search over providers stored in SQLite; Mouser, CSE, DigiKey
  Product Information V4 (OAuth2 `client_credentials` +
  `POST /products/v4/search/keyword`), Farnell/Element14 Product Search API v1.5 and generic
  URL/JSON providers (placeholders `{query}`, `{api_key}`, `{username}`, `{email}`; HTTP Basic
  and/or `X-API-Key` header). Returns normalized results with provider, price, stock, SKU, status
  and datasheet/footprint/3D/pinout availability.
- **`kiparthub-cse`**: uses the public search catalog and the authenticated download endpoint of
  the official Library Loader (credentials only in the HTTP Basic header, never in URLs); no
  scraping or CAPTCHA/authentication bypass. If the account or service is unavailable, manual ZIP
  import remains available.
- **Desktop**: `desktop/src-tauri/src/lib.rs` exposes Tauri commands;
  `desktop/frontend/src/App.svelte` implements the UI.

## Requirements

- **Rust** 1.92 or newer (tested with 1.98.1) and Cargo.
- **Node.js** 22.12+ (tested with 24.19.0) and npm for the frontend.
- **Linux (Arch/CachyOS):** typical Tauri/WebKitGTK dependencies (for example `base-devel`,
  `rust`, `nodejs`, `npm`, `gtk3`, `webkit2gtk-4.1`, `librsvg`, `openssl`, `curl`, `wget`, `file`,
  `dbus`; exact package names may vary). On Debian/Ubuntu:
  `build-essential curl wget file libssl-dev libdbus-1-dev libgtk-3-dev libwebkit2gtk-4.1-dev
  libayatana-appindicator3-dev librsvg2-dev`. System credential-store access requires a desktop
  session with Secret Service/Keychain/Credential Manager active.
- **KiCad (optional):** `kicad` and `kicad-cli` are detected in `PATH`. They are not required for
  searching, cataloging or preparing files; they are used to open the project/3D viewer and
  validate libraries.
- Python and KiCad plugins are not required.

## Installation

### From locally generated Linux packages

```bash
# CLI + desktop app in a tar.gz (generated with scripts/package-linux.sh)
tar -xzf dist/linux/kiparthub-desktop-2.1.0-linux-x86_64-unknown-linux-gnu.tar.gz
install -Dm755 kiparthub-desktop-2.1.0/bin/kiparthub ~/.local/bin/kiparthub
install -Dm755 kiparthub-desktop-2.1.0/bin/kiparthub-desktop ~/.local/bin/kiparthub-desktop
install -Dm644 packaging/com.kiparthub.desktop.desktop ~/.local/share/applications/
install -Dm644 desktop/src-tauri/icons/128x128.png ~/.local/share/icons/hicolor/128x128/apps/kiparthub-desktop.png

# Local Arch/CachyOS package (generated with scripts/package-arch.sh)
sudo pacman -U dist/arch/kiparthub-desktop-bin-2.1.0-1-x86_64.pkg.tar.zst

# Debian/Ubuntu package generated by Tauri
sudo dpkg -i "target/release/bundle/deb/KiparThub Desktop_2.1.0_amd64.deb"
```

### CLI from source

```bash
cargo install --path crates/kiparthub-cli
kiparthub --version
```

### Desktop app from source

```bash
cd desktop/frontend && npm ci && npm run build && cd ../..
# Release binary with embedded frontend (no installers)
cd desktop && ./frontend/node_modules/.bin/tauri build --no-bundle && cd ..
./target/release/kiparthub-desktop
# or from the desktop directory:
cd desktop && ./frontend/node_modules/.bin/tauri dev
```

## Building

```bash
# Frontend
cd desktop/frontend
npm ci
npm run check     # svelte-check
npm run build
cd ../..

# Backend, CLI and tests
cargo build --release -p kiparthub-cli
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings

# Release desktop binary with embedded frontend (no installers)
cd desktop && ./frontend/node_modules/.bin/tauri build --no-bundle

# Tauri installers/bundles only when explicitly requested
cd desktop && ./frontend/node_modules/.bin/tauri build --bundles deb
```

The compiled frontend is embedded into the desktop binary through `frontendDist`
(`desktop/frontend/dist`) **only when Tauri's `custom-protocol` feature is enabled**, which
`tauri build --no-bundle` does (or `cargo build --release -p kiparthub-desktop --features
tauri/custom-protocol`). **Do not run `cargo build --release -p kiparthub-desktop` alone**: in
Tauri 2 it builds without that feature, so the window tries to load `devUrl`
(`http://localhost:1420`) and shows a blank page with `Could not connect to localhost: Connection
refused`. For development with reload use `tauri dev`.

## Desktop app usage

1. **Home:** open a project by folder or `.kicad_pro`, view recent projects, create a **blank KiCad
   project** with a name and destination folder (base KiCad files and the local `kiparthub` library),
   and validate the project structure.
2. **Search:** enter a part number or keyword, optional manufacturer, mode and limit (1–50). Filter
   by lifecycle status, stock, datasheet and CAD resources; sort by relevance, status,
   availability or resources. Hidden-result notices are shown. Cancel stops the current search.
3. **Details:** package, stock, price breaks, lead time, links, technical attributes, status
   source/date and verified alternatives. Mouser Search API does not provide CAD; prepare the
   import and attach a CSE ZIP if available.
4. **Component Search Engine:** search the public CSE catalog, select a part and click **Download
   KiCad ZIP and import** (requires saved CSE account and an open project). KiparThub downloads
   the authenticated ZIP, validates its resources, automatically converts KiCad 5 footprints and
   opens the import preview.
5. **Import:** review detected resources, footprint pad preview, symbol pin list, license, warnings
   and conflicts. Click **Refresh preview**, then **Import into project**. Files to create/modify
   and `.kiparthub.bak` backups are shown; undesirable lifecycle states and restrictive licenses
   require explicit confirmation.
6. **BOM:** click **Generate BOM from schematic** to read `.kicad_sch` components (hierarchical
   sheets included), group equivalent references and compute quantities. The editable table
   includes references, quantity, value, footprint, manufacturer, MPN, **unit price, currency,
   total**, **Mouser (availability, stock, SKU, status, URL)**, description, datasheet and
   supplier; rows can be added/removed, an existing CSV loaded and the CSV saved (default
   `BOM.csv` in the project, with `.kiparthub.bak` backup). **Query Mouser (price/stock/URL)** looks
   up each row by SKU or MPN and fills the quantity tier price, stock, status, availability, SKU
   and URL. **Totalize** recalculates each line total (quantity × unit price) and the
   **Component total** box shows sums per currency; editing quantity or price marks totals stale
   until **Totalize** is clicked. **Add missing components (CSE)** reads the BOM/schematic, skips
   parts already in the project and downloads/imports the rest from Component Search Engine.
   Editing the BOM does not modify the schematic or PCB.
7. **Library:** imported project components, project validation, footprint/3D validation and
   opening the project in KiCad or its folder.
8. **History:** imports recorded in SQLite.
9. **Providers:** form to create/edit/delete providers (name, type, URL, username, email, password,
   API key, enabled and datasheet/footprint/3D/pinout capabilities). Secrets are encrypted in
   SQLite and never shown when editing (leaving a field blank keeps the current value). Below is
   the **Provider search** with provider combo (“All providers” included), resource filters and
   per-provider results table; if a BOM exists in the project (`BOM.csv`) or is loaded in the app,
   the matching row is automatically updated with the best result (price, stock, SKU, status,
   availability, URL and datasheet). The results table has provider checkboxes
   (select/deselect all importable items) and per-result checkboxes; **Import selected** downloads
   and imports the CSE KiCad ZIP or the available metadata/datasheet from other providers into the
   open project, showing per-item results. When an MPN appears in several selected providers it is
   imported once and the provider with downloadable CAD is preferred.
10. **Settings:** Mouser key, Component Search Engine account (email/password), config/cache/data
    paths, clear cache (does not delete project resources) and KiCad status.
11. **Close app:** ✕ button in the top bar closes KiparThub Desktop.
12. **Downloads watcher** (optional, disabled by default): polls the chosen folder; only notifies
    about compatible ZIPs that remain stable across two polls and asks for confirmation before
    opening the import.

## CLI usage

```bash
kiparthub --help
kiparthub --version

# Search (Mouser)
kiparthub search NE555P --provider mouser
kiparthub search "LDO 3.3V" --manufacturer "Texas Instruments" --mode keyword
kiparthub search NE555P --show-warnings --require datasheet --stock --sort lifecycle
kiparthub search NE555P --json
kiparthub search 2N7002P --provider cse   # public Component Search Engine catalog
kiparthub cse search 2N7002P --json

# CSE account and authenticated KiCad ZIP download
printf 'TU_CONTRASEÑA_CSE' | kiparthub config set-cse --email usuario@example.com
kiparthub cse test
kiparthub cse download 423264 --project /ruta/proyecto --mpn 2N7002P --no-download
kiparthub cse download 423264 --project /ruta/proyecto --mpn 2N7002P --dry-run --json
kiparthub config clear-cse

# Search and import a result (1-based index), attaching a CAD ZIP
kiparthub import NE555P --project ~/mi-proyecto --cad ~/Descargas/LIB_NE555P.zip
kiparthub import NE555P --project ~/mi-proyecto --show-warnings --index 1 --confirm
kiparthub import LM358 --project ~/mi-proyecto --dry-run --json

# Manual import of ZIP, loose files or .pretty folder
kiparthub import-file examples/fixtures/LIB_DEMO-REG-3V3.zip --project examples/proyecto-ejemplo --dry-run
kiparthub import-file examples/fixtures/LIB_DEMO-REG-3V3.zip --project /ruta/proyecto
kiparthub import-file huella.kicad_mod simbolo.kicad_sym --project /ruta/proyecto --mpn MI-REF

# BOM from schematic (KiCad-compatible CSV)
kiparthub bom --project ~/mi-proyecto --output BOM.csv
kiparthub bom --project ~/mi-proyecto --schematic ~/mi-proyecto/mi-proyecto.kicad_sch --json
kiparthub bom --project ~/mi-proyecto --lookup-mouser --output BOM.csv

# Validation
kiparthub validate-project --project ~/mi-proyecto --json
kiparthub validate-3d huella.kicad_mod --model modelo.step --json

# Inspection, catalog and history
kiparthub component inspect examples/fixtures/LIB_DEMO-REG-3V3.zip --json
kiparthub project list
kiparthub project create --parent ~/proyectos --name MiProyecto --json
kiparthub project components --project ~/mi-proyecto
kiparthub history --limit 20

# Configuration and cache (credentials encrypted in global SQLite)
kiparthub config status
printf 'TU_CLAVE' | kiparthub config set-key          # encrypted in SQLite
kiparthub config set-key --key TU_CLAVE               # non-interactive alternative
kiparthub config set-cse --email usuario@example.com  # password via stdin or --password
kiparthub config clear-key
kiparthub config clear-cse
kiparthub config clear-cache

# Open the compiled desktop binary
kiparthub desktop
```

### Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success |
| `1` | General error (network, provider, validation, project, configuration) |
| `2` | Invalid index/range in `import` |
| `3` | Confirmation required for undesirable lifecycle status (`--confirm`) |
| `4` | Restrictive license (`--allow-restricted-license`) |

### Command compatibility

The CLI keeps the main commands and options of the historical KiparThub/KiparThub CLI (`search`,
`import`, `import-file`, `validate-project`, `validate-3d`, `config`, `--json`, `--dry-run`,
`--confirm`, `--allow-restricted-license`, environment variables and exit codes) and adds
`component inspect`, `project list`, `project create`, `project components`, `history`,
`config set-key|clear-key|clear-cache|set-cse|clear-cse`, `cse search|test|download` and `desktop`.
`kiparthub search --provider cse` performs the public CSE catalog search; to download the
authenticated KiCad ZIP use `kiparthub cse download` or the desktop UI.

`validate-project` accepts both the legacy datasheet layout
`datasheets/<Manufacturer>/<Part>/<file>.pdf` and the current
`datasheets/<Manufacturer>/<Part>.pdf`.

## Mouser and Component Search Engine credentials

Mouser API key lookup order:

1. Environment variables `KIPARTHUB_MOUSER_API_KEY`, `MOUSER_API_KEY` (or legacy alias
   `MOUSER_APY_KEY`).
2. **Global SQLite database** (`~/.local/share/kiparthub/kiparthub.db` or
   `$KIPARTHUB_DATA_DIR/kiparthub.db`), `app_credentials` table, value encrypted with AES-256-GCM.
   This is the primary storage when saving from Settings, Providers or the CLI.
3. Read-compatibility fallback: OS credential store (`keyring`) and `config.json` with `0600`
   permissions (existing credentials are automatically migrated to SQLite on app startup or
   `config status` and removed from the file/keyring).

Credentials stored in SQLite are synchronized with the seeded `Mouser` and `Component Search
Engine` providers in the `providers` table. Passwords/API keys are never shown in the UI, CLI, logs,
manifests or cache.

`KIPARTHUB_CONFIG_DIR`, `KIPARTHUB_CACHE_DIR` and `KIPARTHUB_DATA_DIR` isolate those paths (useful for
tests). `config.example.json` shows the supported non-secret options:

```json
{
  "cache_enabled": true,
  "cache_ttl_seconds": 600,
  "request_timeout_seconds": 20,
  "max_download_mb": 80
}
```

**Component Search Engine** account (for authenticated KiCad ZIP downloads):

- Configure in **Settings → Component Search Engine account** or with
  `kiparthub config set-cse --email …` (password read from stdin unless `--password` is passed).
- Lookup order: `KIPARTHUB_CSE_EMAIL`/`KIPARTHUB_CSE_PASSWORD` (or `CSE_EMAIL`/`CSE_PASSWORD`)
  environment variables, encrypted global SQLite database, OS credential store and finally
  `config.json` with `0600` permissions (automatically migrated to SQLite).
- The password only travels in the HTTP Basic header to the download endpoint; it never appears in
  URLs or error messages.

Request a Search API key at <https://www.mouser.com/api-search/>. Mouser limits are 50
results/call, 30 calls/minute and 1000/day; KiparThub enforces the 50-result limit, a 30/min limiter
and expiring cache.

The key is never written in plain text to source code, Git, SQLite, cache, manifests, `AGENTS.md`,
KiCad projects, error messages or displayed URLs (redacted as `apiKey=***`).

## Farnell / Newark / element14 (API v1.5)

KiparThub includes a native provider for the official Element14/Farnell/Newark **Product Search
API v1.5** (documented at <https://partner.element14.com/docs>):

- **Configuration:** seeded provider `Farnell` (SQLite migration 5). Base URL
  `https://api.element14.com` (endpoint `/catalog/products`), **API Key** in the API Key field
  (`callInfo.apiKey`; `password` is accepted as fallback), and **store ID** (`storeInfo.id`) in
  the Username field (default `es.farnell.com`; for example `uk.farnell.com`, `de.farnell.com`,
  `www.newark.com`, `au.element14.com`).
- **Request:** `GET /catalog/products` with `versionNumber=1.5`, `term=any:<query>`,
  `storeInfo.id=<store>`, `resultsSettings.offset=0`, `resultsSettings.numberOfResults=15`,
  `resultsSettings.refinements.filters=`, `resultsSettings.responseGroup=large`,
  `callInfo.responseDataFormat=JSON` and `callInfo.apiKey=***` (redacted in errors and logs).
- **Response mapped:** `keywordSearchReturn.products[]` fields
  `translatedManufacturerPartNumber`, `brandName`/`vendorName`, `displayName` /
  `productOverview.description`, `sku`, `datasheets[].url`, `productURL`, `prices[]`
  (`from`/`cost`, choosing the lowest quantity tier), `inv` / `stock.level` and
  `releaseStatusCode`/`productStatus`. Currency is inferred from the store ID (`EUR` for Spanish
  Farnell, `GBP` for UK/CPC, etc.).
- **Capabilities:** prices, stock, product URL, datasheet and lifecycle status; the API does not
  provide symbols, footprints or 3D models, so results import metadata and available datasheets.
- **Desktop panel:** dedicated **Farnell** tab with its own search box, results list, detail view
  (SKU, price, stock, availability, lifecycle, datasheet) and **Import into project** action that
  imports metadata and the available datasheet into the open KiCad project (optional confirmation
  for undesirable lifecycle states).
- **Verification:** covered by mocked HTTP tests (request parameters, API key redaction, product
  and price mapping, clear error without API key). No live Farnell API key was available in this
  environment, so a real API search has not been executed yet.

## Importing from Component Search Engine

Component Search Engine (SamacSys) requires a free account to download models and does not publish
an open REST API for third parties. KiparThub Desktop integrates the same authorized flow as the
official Library Loader:

1. **Component Search Engine** tab (or `kiparthub search --provider cse` / `kiparthub cse search`):
   public catalog search (`alligatorHandler.php`) with MPN, manufacturer, description, package,
   datasheet, 3D availability and `PartID`.
2. With saved CSE account, **Download KiCad ZIP and import** (`kiparthub cse download <PartID>`)
   requests the authenticated KiCad ZIP with HTTP Basic from the Library Loader endpoint
   (`/ga/model.php?st=4&lt=4&partID=…`, KiCad schematic/PCB tool IDs) and saves it in the app data
   folder.
3. The ZIP is validated with the same security rules as manual import, symbol/footprint/STEP/
   datasheet are classified, and the project import preview opens.
4. **Automatic KiCad 5 conversion:** if the footprint uses the legacy `(module ...)` header,
   `kicad-cli fp upgrade` runs when available; otherwise the header is rewritten to
   `(footprint ...)` while preserving the rest of the file (KiCad 6+ compatible). Legacy `.lib`
   libraries use `kicad-cli sym upgrade`. Instruction PDFs such as `How_To_Use_Models.pdf` are
   skipped as datasheets.
5. Manual fallback: open the official site <https://componentsearchengine.com/>, download the
   KiCad ZIP and import it with **Import** / `kiparthub import-file`; the optional Downloads watcher
   (disabled by default) notifies about stable compatible ZIPs and asks for confirmation.

The **Test connection** button in Settings and `kiparthub cse test` verify the account by
downloading and validating a small test KiCad ZIP. The integration does not scrape the website or
bypass CAPTCHA/authentication; it requires a valid user CSE account and acceptance of CSE terms. If
the endpoint or format changes, manual ZIP import remains available.

## KiCad project management

- Blank project creation: from **Home → Create blank KiCad project** or
  `kiparthub project create --parent <folder> --name <name>`. Creates `<folder>/<name>/` with
  `<name>.kicad_pro`, `<name>.kicad_sch`, `<name>.kicad_pcb`, `sym-lib-table`, `fp-lib-table`
  (`kiparthub` entry using `${KIPRJMOD}`), `libraries/symbols/KiparThub.kicad_sym`,
  `libraries/footprints/KiparThub.pretty/`, `libraries/3dmodels/`, `datasheets/`,
  `.kiparthub/manifest.json` and `AGENTS.md`; invalid names and existing folders are rejected.
- Select by folder or `.kicad_pro` file; `.kicad_sch`, `.kicad_pcb`, `sym-lib-table`,
  `fp-lib-table`, `AGENTS.md` and `.kiparthub/manifest.json` are detected.
- Structure created inside the project:

```
project/
├── libraries/
│   ├── symbols/KiparThub.kicad_sym
│   ├── footprints/KiparThub.pretty/<MPN>.kicad_mod
│   └── 3dmodels/<MPN>.step | .stp | .wrl
├── datasheets/<Manufacturer>/<MPN>.pdf
├── sym-lib-table          # "kiparthub" entry using ${KIPRJMOD}
├── fp-lib-table           # "kiparthub" entry using ${KIPRJMOD}
├── AGENTS.md              # managed section between markers
└── .kiparthub/manifest.json
```

- Only the `kiparthub` entry in library tables and the block between `AGENTS.md` markers are
  updated; foreign entries and user text are preserved.
- Before writing, a plan is computed in memory (files to create/modify and conflicts) and shown in
  the UI/CLI (`--dry-run`). Backups use `.kiparthub.bak` and writes are atomic (`.kiparthub.tmp` +
  rename).
- The schematic, PCB and global KiCad libraries are never modified automatically.
- Deduplication uses normalized MPN; re-importing updates without duplicating symbols, footprints,
  tables, `AGENTS.md` sections or manifest entries.
- All project paths use `${KIPRJMOD}`; moving the project keeps it valid.

## Datasheets

- Downloaded from the authorized URL provided by Mouser or a local file.
- HTTP response, size limit (`max_download_mb`), `%PDF-` signature and `%%EOF` end marker are
  validated.
- Stored in `datasheets/<Manufacturer>/<Part>.pdf`; an existing valid PDF is reused (the legacy
  `datasheets/<Manufacturer>/<Part>/<file>.pdf` layout is also recognized).
- The original URL is stored in the manifest, the symbol `Datasheet` property and
  `Datasheet Local` for the portable path; the manifest records the download date.
- If download or validation fails, the URL is preserved and a warning is shown for retry.

## 3D models

- STEP/STP and WRL are accepted; if a ZIP contains both, STEP is preferred.
- Stored in `libraries/3dmodels/` and referenced by footprints with
  `${KIPRJMOD}/libraries/3dmodels/...`.
- Checks: existence, format header/end, portable path, 1:1 scale, rotation multiples of 90°,
  offset relative to pads and approximate STEP dimensions (`CARTESIAN_POINT`). Correct orientation
  can only be confirmed by the user in the KiCad 3D viewer (or a CAD review); KiparThub does not
  claim it.
- A component can be imported without a 3D model with a warning; approximate models are never
  invented or presented as official.
- The UI can open the project in KiCad when installed; KiCad is not required to manage the catalog
  and files.

## KiCad project AGENTS.md

KiparThub creates or updates `AGENTS.md` at the root of the KiCad project, preserving user content
and replacing only this block:

```markdown
<!-- KIPARTHUB-PLUGIN:START -->
...
<!-- KIPARTHUB-PLUGIN:END -->
```

It includes project description, structure, naming conventions, sources and licenses, instructions
and restrictions for modifying KiCad files, update procedure and a catalog with lifecycle status,
sources, datasheets, 3D models, licenses and warnings. If markers are malformed or duplicated, the
operation aborts **before writing** and reports the issue; no credentials are included.

Do not confuse this generated file with the KiparThub repository `AGENTS.md`, which contains
development instructions.

## Tests

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd desktop/frontend && npm run check && npm run build && cd ../..
```

The Rust test suite covers, among others:

- Mouser with simulated HTTP: endpoints, parsing, prices, stock, lifecycle status, stock≠active,
  key errors without leakage, cache, retries, cancellation and alternatives.
- Farnell/Element14 API v1.5 with simulated HTTP: request parameters (`versionNumber=1.5`,
  `term=any:…`, `storeInfo.id`, `responseGroup=large`, JSON, API key), product/price/stock/status
  mapping and clear error without API key.
- KiCad formats: S-expressions, symbols, footprints, tables, pins/pads, `AGENTS.md`.
- Malicious ZIPs (traversal, absolute paths, symlinks, zip bombs, sizes), `.pretty`, restrictive
  licenses.
- Full import, dry-run, backups, preservation, idempotence, moved project, manifest.
- Datasheets (`%PDF`/EOF, dedupe, legacy layout), 3D models (STEP/WRL, scale, rotation, offset).
- Component Search Engine: public search parsing, Basic header and no credentials in URL, 401/error
  mapping, valid/non-ZIP, account test and 0600 configuration.
- Automatic KiCad 5 conversion: legacy `module` footprint with/without `kicad-cli`, real import of
  `LIB_2N7002P.zip` and SVG export with `kicad-cli`.
- Providers: SQLite migrations, AES-256-GCM encrypted secrets, update preserving secrets when
  fields are blank, generic provider with Basic/API key and resource filters, normalized Mouser
  search, DigiKey OAuth2 + keyword search simulated (no real network), disabled/selected provider,
  multi-provider batch import mapping and local library file checks.
- BOM: schematic and sub-sheets, resistor grouping, multi-unit symbols, excluding power/`in_bom
  no` symbols, CSV quoting/commas, backup and atomic write, example project BOM `U1
  DEMO-REG-3V3`.
- CLI: help/version, inspection, dry-run, import, validation, history, SQLite, blank project
  creation, Mouser/CSE credentials encrypted in global SQLite and migration from `config.json`,
  CSE account without leaking the password and exit codes.

`kicad-cli` is used when installed to validate exports; see
[`docs/VERIFICACION.md`](docs/VERIFICACION.md) for commands and actual results.

## Known limitations

- Component Search Engine does not offer a documented public REST API for third parties; KiparThub
  uses the public search and the official Library Loader authenticated endpoint (`st=4&lt=4`).
  These private endpoints may change without notice and real downloads depend on the user's CSE
  account permissions and acceptance of CSE terms. Manual ZIP import is the fallback.
- Mouser Search API does not provide symbols, footprints or 3D models; full CAD requires attaching
  an authorized KiCad ZIP.
- The native Farnell/Newark/element14 API v1.5 provider has only been tested with simulated HTTP
  in this environment (no real API key was available); the API does not provide CAD files and
  currency is inferred from the selected store ID.
- KiCad 5 footprint conversion without `kicad-cli` only rewrites the header to `(footprint ...)`;
  KiCad 10 accepts the legacy structure, but reviewing/validating the footprint in KiCad is
  recommended.
- The Downloads watcher is periodic polling with two stable reads; it may take a few seconds to
  detect a ZIP and does not guarantee detecting replaced files whose size/date did not change.
- The built-in preview shows footprint pads and symbol pin list; it is not a 3D viewer. For 3D,
  opening the project/model in KiCad is offered.
- The STEP dimension heuristic is not a CAD certification; final orientation must be checked in the
  3D viewer.
- Windows and macOS have not been compiled or tested on real hardware; Tauri configuration and CI
  jobs are prepared. Native installers were generated locally on Linux (`.deb`) and the local Arch
  package with `makepkg`.
- AppImage is optional in `scripts/package-linux.sh` and requires `appimagetool`/`linuxdeploy`;
  they were not installed in the verification environment, so no AppImage was generated.
- A real Mouser datasheet download attempt in this environment returned non-PDF content (likely a
  provider/anti-bot page); it was correctly rejected and the URL was preserved.
- Mouser API published limits are 30 calls/minute and 1000/day (50 results per call).

## Security

- API keys and the CSE password are stored encrypted (AES-256-GCM) in the global SQLite database
  (`app_credentials`) or read from environment variables; legacy keyring/`config.json` is still
  readable and automatically migrated to SQLite. They are never stored in plain text in projects,
  SQLite, cache, manifests, `AGENTS.md`, logs or visible URLs. URLs are redacted (`apiKey=***`) and
  the CSE password is only sent in the HTTP Basic header.
- ZIP files are read without extracting to disk: traversal/absolute paths/symlinks are rejected and
  entry count, per-entry size, total size and compression ratio limits are enforced (configurable
  through `ArchiveLimits`).
- Project paths are resolved under the project root; datasheets and models use sanitized names and
  generated paths use `${KIPRJMOD}`.
- Writes use temporary files and atomic rename; existing modified files are backed up once as
  `.kiparthub.bak`.
- Global KiCad libraries, schematics, PCBs and files outside the project are not modified; no
  destructive commands are executed on real projects.
- Download limits and timeout are configurable in `config.json` (`max_download_mb`,
  `request_timeout_seconds`), and network operations have limited retries and cancellation.

## Additional documentation

- [`README.es.md`](README.es.md): Spanish README.
- [`docs/PROVIDERS.md`](docs/PROVIDERS.md): official interfaces, endpoints, fields and limitations.
- [`docs/VERIFICACION.md`](docs/VERIFICACION.md): executed tests, results and limitations.
- [`docs/MIGRACION.md`](docs/MIGRACION.md): parity record and removal of the previous plugin.
