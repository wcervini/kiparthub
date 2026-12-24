import { invoke } from '@tauri-apps/api/core';
import { open, save } from '@tauri-apps/plugin-dialog';
import type {
  AppInfo,
  BundleSummary,
  Component,
  ConfigStatus,
  DatasheetImportResult,
  DownloadCandidate,
  ImportDatasheetOnlyRequest,
  ImportRequest,
  ImportRecord,
  ImportReport,
  ProjectInfo,
  ProjectSummary,
  SearchOutcome,
  SearchRequest,
  ValidationReport,
  Alternative,
  CadPreview,
  CsePart,
  CseCredentialsStatus,
  CseTestResult,
  CseDownloadResult,
  BomRow,
  BomGenerateResult,
  BomLookupResult,
  BomImportSummary,
  BomLoadResult,
  BomSaveResult,
  ProviderView,
  ProviderInput,
  ProviderSearchRequest,
  ProviderSearchResponse,
  ProviderSearchResult,
  ProviderImportRequest,
  ProviderImportSummary,
} from './types';

export function invokeSafe<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  return invoke<T>(command, args);
}

export const api = {
  appInfo: () => invokeSafe<AppInfo>('app_info'),
  configStatus: () => invokeSafe<ConfigStatus>('config_status'),
  saveApiKey: (key: string) => invokeSafe<{ ok: boolean; source: string }>('save_api_key', { key }),
  clearApiKey: () => invokeSafe<{ ok: boolean }>('clear_api_key'),
  cseCredentialsStatus: () => invokeSafe<CseCredentialsStatus>('cse_credentials_status'),
  saveCseCredentials: (email: string, password: string) =>
    invokeSafe<{ ok: boolean; source: string; email: string }>('save_cse_credentials', {
      email,
      password,
    }),
  clearCseCredentials: () => invokeSafe<{ ok: boolean }>('clear_cse_credentials'),
  testCseConnection: () => invokeSafe<CseTestResult>('test_cse_connection'),
  cseSearch: (query: string) => invokeSafe<CsePart[]>('cse_search', { query }),
  cseDownload: (part: CsePart, project: string) =>
    invokeSafe<CseDownloadResult>('cse_download', { part, project }),
  providersList: () => invokeSafe<ProviderView[]>('providers_list'),
  providerSave: (input: ProviderInput) =>
    invokeSafe<ProviderView>('provider_save', { input }),
  providerDelete: (id: number) => invokeSafe<{ ok: boolean }>('provider_delete', { id }),
  providersSearch: (request: ProviderSearchRequest) =>
    invokeSafe<ProviderSearchResponse>('providers_search', { request }),
  farnellSearch: (query: string) =>
    invokeSafe<ProviderSearchResult[]>('farnell_search', { query }),
  providersImport: (request: ProviderImportRequest) =>
    invokeSafe<ProviderImportSummary>('providers_import', { request }),
  quitApp: () => invokeSafe<void>('quit_app'),
  clearCache: () =>
    invokeSafe<{ removed_cache_files: number; removed_consulted_components: number; note: string }>(
      'clear_cache',
    ),
  recentProjects: (limit = 12) => invokeSafe<ProjectSummary[]>('recent_projects', { limit }),
  openProject: (path: string) => invokeSafe<ProjectInfo>('open_project', { path }),
  createBlankProject: (parent: string, name: string) =>
    invokeSafe<ProjectInfo>('create_blank_project', { parent, name }),
  searchComponents: (request: SearchRequest) =>
    invokeSafe<SearchOutcome>('search_components', { request }),
  cancelSearch: (requestId: string) =>
    invokeSafe<boolean>('cancel_search', { requestId }),
  findAlternatives: (component: Component, limit = 5, requestId?: string) =>
    invokeSafe<Alternative[]>('find_alternatives', { component, limit, requestId }),
  importComponent: (request: ImportRequest) =>
    invokeSafe<ImportReport>('import_component', { request }),
  importDatasheetOnly: (request: ImportDatasheetOnlyRequest) =>
    invokeSafe<DatasheetImportResult>('import_datasheet_only', { request }),
  inspectCad: (paths: string[]) => invokeSafe<BundleSummary>('inspect_cad', { paths }),
  previewCad: (paths: string[]) => invokeSafe<CadPreview>('preview_cad', { paths }),
  validateProject: (project: string) =>
    invokeSafe<ValidationReport>('validate_project', { project }),
  validate3d: (footprint: string, model?: string) =>
    invokeSafe<{ ok: boolean; checks: { ok: boolean; message: string }[] }>('validate_3d', {
      footprint,
      model: model || null,
    }),
  bomGenerate: (project: string, schematic?: string) =>
    invokeSafe<BomGenerateResult>('bom_generate', {
      project,
      schematic: schematic || null,
    }),
  bomSave: (project: string, path: string | undefined, rows: BomRow[]) =>
    invokeSafe<BomSaveResult>('bom_save', { project, path: path || null, rows }),
  bomLookupMouser: (rows: BomRow[]) =>
    invokeSafe<BomLookupResult>('bom_lookup_mouser', { rows }),
  bomImportComponents: (project: string, rows: BomRow[]) =>
    invokeSafe<BomImportSummary>('bom_import_components', { project, rows }),
  bomLoad: (path: string) => invokeSafe<BomLoadResult>('bom_load', { path }),
  projectComponents: (project: string) =>
    invokeSafe<Component[]>('project_components', { project }),
  deleteLibraryResources: (
    project: string,
    component: Component,
    resources: string[],
  ) =>
    invokeSafe<{
      mpn: string;
      removed_resources: string[];
      component_removed: boolean;
      preserved_shared_resources: string[];
    }>('delete_library_resources', {
      project,
      mpn: component.mpn,
      symbolName: component.symbol_name,
      footprintName: component.footprint_name,
      providerPartNumber: component.provider_part_number,
      resources,
    }),
  history: (limit = 30) => invokeSafe<ImportRecord[]>('history', { limit }),
  scanDownloads: (directory?: string) =>
    invokeSafe<DownloadCandidate[]>('scan_downloads', { directory: directory || null }),
  resetDownloads: () => invokeSafe<void>('reset_downloads'),
  openExternal: (url: string) => invokeSafe<void>('open_external', { url }),
  openPath: (path: string) => invokeSafe<void>('open_path', { path }),
  openKicad: (project: string) => invokeSafe<string>('open_kicad', { project }),
  openCse: (query?: string) => invokeSafe<void>('open_cse', { query: query || null }),
  cseInfo: () =>
    invokeSafe<{
      official_url: string;
      limitation: string;
      authorized_api: boolean;
      library_loader: string;
    }>('cse_info'),
  chooseProjectDirectory: async (): Promise<string | null> => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: 'Seleccionar carpeta del proyecto KiCad',
    });
    return typeof selected === 'string' ? selected : null;
  },
  chooseNewProjectDirectory: async (): Promise<string | null> => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: 'Seleccionar carpeta donde crear el proyecto KiCad',
    });
    return typeof selected === 'string' ? selected : null;
  },
  chooseProjectFile: async (): Promise<string | null> => {
    const selected = await open({
      directory: false,
      multiple: false,
      title: 'Seleccionar archivo .kicad_pro',
      filters: [{ name: 'Proyecto KiCad', extensions: ['kicad_pro'] }],
    });
    return typeof selected === 'string' ? selected : null;
  },
  chooseCadFiles: async (): Promise<string[]> => {
    const selected = await open({
      multiple: true,
      title: 'Seleccionar ZIP o archivos CAD',
      filters: [
        { name: 'Recursos KiCad/CSE', extensions: ['zip', 'kicad_sym', 'kicad_mod', 'step', 'stp', 'wrl', 'pdf', 'lib', 'txt'] },
        { name: 'Todos', extensions: ['*'] },
      ],
    });
    if (Array.isArray(selected)) return selected;
    return typeof selected === 'string' ? [selected] : [];
  },
  chooseDatasheetFolder: async (): Promise<string | null> => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: 'Seleccionar carpeta de Descargas',
    });
    return typeof selected === 'string' ? selected : null;
  },
  chooseSchematicFile: async (): Promise<string | null> => {
    const selected = await open({
      directory: false,
      multiple: false,
      title: 'Seleccionar esquemático KiCad',
      filters: [{ name: 'Esquemático KiCad', extensions: ['kicad_sch'] }],
    });
    return typeof selected === 'string' ? selected : null;
  },
  chooseCsvFile: async (): Promise<string | null> => {
    const selected = await open({
      directory: false,
      multiple: false,
      title: 'Cargar BOM CSV',
      filters: [{ name: 'CSV', extensions: ['csv'] }],
    });
    return typeof selected === 'string' ? selected : null;
  },
  chooseCsvSavePath: async (defaultPath?: string): Promise<string | null> => {
    const selected = await save({
      title: 'Guardar BOM CSV',
      defaultPath: defaultPath || 'BOM.csv',
      filters: [{ name: 'CSV', extensions: ['csv'] }],
    });
    return typeof selected === 'string' ? selected : null;
  },
};
