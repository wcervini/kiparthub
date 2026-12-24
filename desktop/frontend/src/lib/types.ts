export type LifecycleStatus =
  | 'active'
  | 'preferred'
  | 'new'
  | 'nrnd'
  | 'last_time_buy'
  | 'eol'
  | 'obsolete'
  | 'discontinued'
  | 'unknown';

export interface PriceBreak {
  quantity: number;
  price: number | null;
  currency: string;
  price_text: string;
}

export interface Alternative {
  mpn: string;
  manufacturer: string;
  description: string;
  lifecycle: LifecycleStatus;
  lifecycle_raw: string;
  stock: number | null;
  price_text: string;
  differences: string[];
  source: string;
  verified_at: string;
  compatibility_note: string;
}

export interface Component {
  provider: string;
  provider_label: string;
  mpn: string;
  manufacturer: string;
  description: string;
  datasheet_url: string;
  purchase_url: string;
  image_url: string;
  provider_part_number: string;
  lifecycle: LifecycleStatus;
  lifecycle_raw: string;
  lifecycle_source: string;
  lifecycle_verified_at: string;
  lifecycle_notes: string;
  stock: number | null;
  stock_text: string;
  price_breaks: PriceBreak[];
  currency: string;
  category: string;
  attributes: Record<string, string>;
  suggested_replacements: string[];
  alternatives: Alternative[];
  has_symbol: boolean;
  has_footprint: boolean;
  has_3d_model: boolean;
  symbol_name: string;
  footprint_name: string;
  source_url: string;
  license_note: string;
  lead_time: string;
  package: string;
  extra: Record<string, unknown>;
}

export interface SearchOutcome {
  results: Component[];
  hidden_notices: string[];
  total_raw: number;
  provider: string;
  provider_message: string;
  from_cache: boolean;
}

/** Petición serializada que cruza el comando Tauri `search_components`. */
export interface SearchRequest {
  query: string;
  manufacturer: string;
  mode: string;
  limit: number;
  activeOnly: boolean;
  includeObsolete: boolean;
  requiredResources: string[];
  requireStock: boolean;
  sortBy: string;
  requestId: string;
}

/** Petición serializada que cruza el comando Tauri `import_component`. */
export interface ImportResourceSelection {
  datasheet: boolean;
  symbol: boolean;
  footprint: boolean;
  model3d: boolean;
}

export interface ImportRequest {
  project: string;
  paths: string[];
  mpn: string;
  manufacturer: string;
  description: string;
  datasheetUrl: string;
  component: Component | null;
  allowUnadvised: boolean;
  allowRestrictedLicense: boolean;
  resources: ImportResourceSelection;
  dryRun: boolean;
}

/** Petición para importar solo el datasheet mediante Tauri. */
export interface ImportDatasheetOnlyRequest {
  project: string;
  url: string;
  manufacturer: string;
  mpn: string;
}

/** Respuesta serializada por el contrato de descarga de datasheet. */
export interface DatasheetImportResult {
  ok: boolean;
  relative_path: string;
  property_path: string;
  filename: string;
  error: string;
  reused: boolean;
}

export interface ImportReport {
  component_key: string;
  mpn: string;
  manufacturer: string;
  project_dir: string;
  imported_at: string;
  symbol_imported: boolean;
  footprint_imported: boolean;
  model_imported: boolean;
  datasheet_imported: boolean;
  updated_existing: boolean;
  datasheet_url: string;
  datasheet_local: string;
  symbol_library: string;
  footprint_library: string;
  footprint_ref: string;
  symbol_ref: string;
  model_path: string;
  warnings: string[];
  errors: string[];
  model_checks: string[];
  extras: Record<string, unknown>;
  dry_run: boolean;
  created_files: string[];
  modified_files: string[];
  backups: string[];
}

export interface BundleSummary {
  has_symbol: boolean;
  has_footprint: boolean;
  has_3d_model: boolean;
  has_datasheet: boolean;
  symbol_name: string;
  footprint_name: string;
  model_filename: string;
  datasheet_filename: string;
  model_bytes: number;
  datasheet_bytes: number;
  mpn: string;
  manufacturer: string;
  description: string;
  datasheet_url: string;
  license_note: string;
  license_restricted: boolean;
  license_files: string[];
  source_files: string[];
  warnings: string[];
}

export interface ProjectInfo {
  path: string;
  name: string;
  kicad_pro: string;
  kicad_sch: string[];
  kicad_pcb: string[];
  has_sym_table: boolean;
  has_fp_table: boolean;
  has_agents_md: boolean;
  has_manifest: boolean;
  symbol_library_exists: boolean;
  footprint_library_exists: boolean;
  models_dir_exists: boolean;
  datasheets_dir_exists: boolean;
  kicad_cli_installed: boolean;
  kicad_installed: boolean;
  kicad_cli_path: string;
  kicad_path: string;
  is_kicad_project: boolean;
}

export interface ProjectSummary {
  path: string;
  name: string;
  last_opened_at: string;
}

export interface ImportRecord {
  id: number;
  component_key: string;
  mpn: string;
  manufacturer: string;
  project_dir: string;
  imported_at: string;
  provider: string;
  lifecycle: LifecycleStatus;
  report: ImportReport;
}

export interface ConfigStatus {
  name: string;
  version: string;
  config_path: string;
  config_dir: string;
  cache_dir: string;
  data_dir: string;
  catalog_path: string;
  api_key_configured: boolean;
  api_key_source: string;
  cse_configured: boolean;
  cse_email: string;
  cse_credential_source: string;
  cache_enabled: boolean;
  cache_ttl_seconds: number;
  request_timeout_seconds: number;
  max_download_mb: number;
  downloads_dir: string;
}

export interface AppInfo {
  name: string;
  version: string;
  platform: string;
  config_dir: string;
  cache_dir: string;
  data_dir: string;
  catalog_path: string;
  kicad_cli_path: string;
  kicad_path: string;
  cse: {
    official_url: string;
    limitation: string;
    authorized_api: boolean;
    library_loader: string;
  };
}

export interface DownloadCandidate {
  path: string;
  file_name: string;
  size: number;
  modified_epoch: number;
  mpn_guess: string;
  compatible_zip: boolean;
}

export interface CheckResult {
  ok: boolean;
  message: string;
}

export interface ValidationReport {
  ok: boolean;
  project: string;
  checks: CheckResult[];
}

export interface SymbolPin {
  number: string;
  name: string;
  x: number;
  y: number;
  angle: number;
  length: number;
}

export interface PadPreview {
  number: string;
  x: number;
  y: number;
  width: number;
  height: number;
  angle: number;
}

export interface CadPreview {
  pins: SymbolPin[];
  pads: PadPreview[];
  symbol_name: string;
  footprint_name: string;
}

export interface CsePart {
  part_id: string;
  mpn: string;
  manufacturer: string;
  description: string;
  datasheet_url: string;
  package: string;
  has_3d_model: boolean;
  pin_count: number | null;
  stock: number | null;
  quality: number | null;
  ecad_url: string;
  source_url: string;
}

export interface CseCredentialsStatus {
  configured: boolean;
  email: string;
  source: string;
}

export interface CseTestResult {
  ok: boolean;
  message: string;
  part_id: string;
  mpn: string;
  downloaded_bytes: number;
}

export interface CseDownloadResult {
  path: string;
  file_name: string;
  summary: BundleSummary;
  component: Component;
}

export interface BomRow {
  references: string;
  quantity: number;
  value: string;
  footprint: string;
  manufacturer: string;
  mpn: string;
  description: string;
  datasheet: string;
  supplier: string;
  unit_price: number;
  currency: string;
  total_price: number;
  supplier_sku: string;
  supplier_stock: number | null;
  supplier_status: string;
  supplier_available: boolean;
  supplier_url: string;
}

export interface BomGenerateResult {
  schematic: string;
  default_output: string;
  rows: BomRow[];
  warnings: string[];
}

export interface BomLookupResult {
  rows: BomRow[];
  matched: number;
  not_found: number;
  warnings: string[];
}

export interface BomImportRowResult {
  references: string;
  mpn: string;
  status: string;
  part_id: string;
  message: string;
}

export interface BomImportSummary {
  imported: number;
  already_present: number;
  not_found: number;
  skipped: number;
  failed: number;
  results: BomImportRowResult[];
  warnings: string[];
}

export interface ProviderView {
  id: number;
  name: string;
  kind: string;
  url: string;
  username: string;
  email: string;
  has_password: boolean;
  has_api_key: boolean;
  enabled: boolean;
  supports_datasheet: boolean;
  supports_footprint: boolean;
  supports_3d: boolean;
  supports_pinout: boolean;
}

export interface ProviderInput {
  id: number | null;
  name: string;
  kind: string;
  url: string;
  username: string;
  email: string;
  password: string;
  api_key: string;
  enabled: boolean;
  supports_datasheet: boolean;
  supports_footprint: boolean;
  supports_3d: boolean;
  supports_pinout: boolean;
}

export interface ProviderSearchRequest {
  query: string;
  provider_id: number | null;
  require_datasheet: boolean;
  require_footprint: boolean;
  require_3d_model: boolean;
  require_pinout: boolean;
}

export interface ProviderSearchResult {
  provider_id: number;
  provider_name: string;
  provider_kind: string;
  mpn: string;
  manufacturer: string;
  description: string;
  datasheet_url: string;
  product_url: string;
  sku: string;
  price_text: string;
  unit_price: number | null;
  currency: string;
  stock: number | null;
  available: boolean;
  lifecycle: string;
  lifecycle_label: string;
  has_datasheet: boolean;
  has_footprint: boolean;
  has_3d_model: boolean;
  has_pinout: boolean;
  source_url: string;
}

export interface ProviderSearchResponse {
  query: string;
  results: ProviderSearchResult[];
  provider_errors: string[];
}

export interface ProviderImportRequest {
  project: string;
  items: ProviderSearchResult[];
  allowUnadvised: boolean;
  allowRestrictedLicense: boolean;
  resources: ImportResourceSelection;
}

export interface ProviderImportItemResult {
  provider_name: string;
  mpn: string;
  status: string;
  message: string;
  symbol_imported: boolean;
  footprint_imported: boolean;
  model_imported: boolean;
  datasheet_imported: boolean;
  symbol_ref: string;
  footprint_ref: string;
  model_path: string;
  warnings: string[];
}

export interface ProviderImportSummary {
  imported: number;
  skipped: number;
  failed: number;
  results: ProviderImportItemResult[];
  warnings: string[];
}

export interface BomLoadResult {
  path: string;
  rows: BomRow[];
}

export interface BomSaveResult {
  path: string;
  rows: number;
}
