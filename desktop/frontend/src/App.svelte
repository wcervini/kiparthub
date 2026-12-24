<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from './lib/api';
  import type {
    AppInfo,
    BundleSummary,
    Component,
    ConfigStatus,
    DownloadCandidate,
    ImportRecord,
    ImportReport,
    ImportResourceSelection,
    ProjectInfo,
    ProjectSummary,
    SearchOutcome,
    ValidationReport,
    CadPreview,
    CsePart,
    CseTestResult,
    BomRow,
    BomImportSummary,
    ProviderView,
    ProviderInput,
    ProviderSearchResult,
    ProviderImportSummary,
  } from './lib/types';

  type Tab = 'inicio' | 'buscar' | 'cse' | 'farnell' | 'importar' | 'bom' | 'providers' | 'biblioteca' | 'historial' | 'config';
  type ToastKind = 'ok' | 'error' | 'info';

  let theme = $state<'light' | 'dark'>('dark');
  let tab = $state<Tab>('inicio');
  let appInfo = $state<AppInfo | null>(null);
  let config = $state<ConfigStatus | null>(null);
  let toast = $state<{ kind: ToastKind; text: string } | null>(null);
  let busyText = $state('');

  let project = $state<ProjectInfo | null>(null);
  let projectPathInput = $state('');
  let recent = $state<ProjectSummary[]>([]);
  let newProjectName = $state('');
  let newProjectParent = $state('');
  let creatingProject = $state(false);

  let query = $state('');
  let manufacturer = $state('');
  let mode = $state('auto');
  let activeOnly = $state(true);
  let includeObsolete = $state(false);
  let requireStock = $state(false);
  let requireDatasheet = $state(false);
  let requireSymbol = $state(false);
  let requireFootprint = $state(false);
  let require3d = $state(false);
  let sortBy = $state('relevance');
  let limit = $state(25);
  let searching = $state(false);
  let searchRequestId = $state('');
  let results = $state<Component[]>([]);
  let hiddenNotices = $state<string[]>([]);
  let searchMessage = $state('');
  let fromCache = $state(false);
  let totalRaw = $state(0);
  let selected = $state<Component | null>(null);
  let datasheetOnlyBusy = $state(false);
  let alternativesBusy = $state(false);

  let importPaths = $state<string[]>([]);
  let importBundle = $state<BundleSummary | null>(null);
  let cadPreview = $state<CadPreview | null>(null);
  let importReport = $state<ImportReport | null>(null);
  let importComponentData = $state<Component | null>(null);
  let importMpn = $state('');
  let importManufacturer = $state('');
  let importDescription = $state('');
  let importDatasheetUrl = $state('');
  let allowUnadvised = $state(false);
  let allowRestrictedLicense = $state(false);
  let importResources = $state<ImportResourceSelection>({
    datasheet: true,
    symbol: true,
    footprint: true,
    model3d: true,
  });
  let importBusy = $state(false);
  let confirmationNeeded = $state('');

  function selectImportResources(preset: 'all' | 'datasheet' | 'cad' | 'none') {
    importResources = {
      datasheet: preset === 'all' || preset === 'datasheet',
      symbol: preset === 'all' || preset === 'cad',
      footprint: preset === 'all' || preset === 'cad',
      model3d: preset === 'all' || preset === 'cad',
    };
    importReport = null;
  }

  let library = $state<Component[]>([]);
  let librarySelections = $state<Record<string, string[]>>({});
  let deletingLibraryMpn = $state('');
  let validation = $state<ValidationReport | null>(null);
  let validate3dFootprint = $state('');
  let validate3dModel = $state('');
  let validate3dResult = $state<{ ok: boolean; checks: { ok: boolean; message: string }[] } | null>(null);

  let historyItems = $state<ImportRecord[]>([]);
  let apiKeyInput = $state('');
  let configBusy = $state(false);

  let cseEmail = $state('');
  let csePassword = $state('');
  let cseBusy = $state(false);
  let cseQuery = $state('');
  let cseSearching = $state(false);
  let cseResults = $state<CsePart[]>([]);
  let cseSelected = $state<CsePart | null>(null);
  let cseDownloading = $state('');
  let cseTestResult = $state<CseTestResult | null>(null);

  let farnellQuery = $state('');
  let farnellSearching = $state(false);
  let farnellResults = $state<ProviderSearchResult[]>([]);
  let farnellSelected = $state<ProviderSearchResult | null>(null);
  let farnellImporting = $state(false);
  let farnellAllowUnadvised = $state(false);
  let farnellImportMessage = $state('');

  let bomRows = $state<BomRow[]>([]);
  let bomSchematic = $state('');
  let bomSchematicInput = $state('');
  let bomOutputPath = $state('');
  let bomWarnings = $state<string[]>([]);
  let bomBusy = $state(false);
  let bomDirty = $state(false);
  let bomImportSummary = $state<BomImportSummary | null>(null);
  let bomTotalsized = $state<{ currency: string; total: number }[]>([]);
  let bomTotalsStale = $state(false);

  function emptyProviderForm(): ProviderInput {
    return {
      id: null,
      name: '',
      kind: 'mouser',
      url: '',
      username: '',
      email: '',
      password: '',
      api_key: '',
      enabled: true,
      supports_datasheet: true,
      supports_footprint: false,
      supports_3d: false,
      supports_pinout: false,
    };
  }

  let providers = $state<ProviderView[]>([]);
  const farnellProvider = $derived(
    providers.find((provider) => provider.kind.toLowerCase() === 'farnell') ?? null,
  );
  let providerForm = $state<ProviderInput>(emptyProviderForm());
  let providerBusy = $state(false);
  let providerSearchQuery = $state('');
  let providerSearchSelection = $state('all');
  let providerSearchResults = $state<ProviderSearchResult[]>([]);
  let providerSearchErrors = $state<string[]>([]);
  let providerSearching = $state(false);
  let providerNeedDatasheet = $state(false);
  let providerNeedFootprint = $state(false);
  let providerNeed3d = $state(false);
  let providerNeedPinout = $state(false);
  let providerBomMessage = $state('');
  let providerSelectedKeys = $state<string[]>([]);
  let providerImporting = $state(false);
  let providerImportSummary = $state<ProviderImportSummary | null>(null);
  let providerAllowUnadvised = $state(false);
  let providerAllowRestrictedLicense = $state(false);

  interface ProviderImportGroup {
    key: string;
    provider_id: number;
    provider_name: string;
    provider_kind: string;
    total: number;
    importableKeys: string[];
  }

  function providerResultKey(result: ProviderSearchResult): string {
    return [result.provider_id, result.provider_kind, result.mpn, result.sku, result.product_url].join('|');
  }

  function providerResultImportable(result: ProviderSearchResult): boolean {
    if (!result.mpn.trim()) return false;
    if (result.provider_kind.toLowerCase() === 'cse') {
      return result.sku.trim() !== '';
    }
    return true;
  }

  function providerResultImportLabel(result: ProviderSearchResult): string {
    if (result.provider_kind.toLowerCase() === 'cse') {
      return config?.cse_configured ? 'ZIP KiCad + datos' : 'Requiere cuenta CSE';
    }
    if (result.has_datasheet && result.datasheet_url) return 'Metadatos + datasheet';
    return 'Solo metadatos';
  }

  function buildProviderImportGroups(results: ProviderSearchResult[]): ProviderImportGroup[] {
    const map = new Map<string, ProviderImportGroup>();
    for (const result of results) {
      const key = `${result.provider_id}|${result.provider_kind}|${result.provider_name}`;
      let group = map.get(key);
      if (!group) {
        group = {
          key,
          provider_id: result.provider_id,
          provider_name: result.provider_name,
          provider_kind: result.provider_kind,
          total: 0,
          importableKeys: [],
        };
        map.set(key, group);
      }
      group.total += 1;
      if (providerResultImportable(result)) {
        group.importableKeys.push(providerResultKey(result));
      }
    }
    return [...map.values()];
  }

  const providerImportGroups = $derived(buildProviderImportGroups(providerSearchResults));
  const providerSelectedResults = $derived(
    providerSearchResults.filter(
      (result) =>
        providerResultImportable(result) && providerSelectedKeys.includes(providerResultKey(result)),
    ),
  );
  const hasCseProviderResults = $derived(
    providerSearchResults.some((result) => result.provider_kind.toLowerCase() === 'cse'),
  );

  function isProviderGroupSelected(group: ProviderImportGroup): boolean {
    return (
      group.importableKeys.length > 0 &&
      group.importableKeys.every((key) => providerSelectedKeys.includes(key))
    );
  }

  function toggleProviderGroup(group: ProviderImportGroup) {
    if (providerImporting) return;
    if (isProviderGroupSelected(group)) {
      const remove = new Set(group.importableKeys);
      providerSelectedKeys = providerSelectedKeys.filter((key) => !remove.has(key));
    } else {
      const merged = new Set([...providerSelectedKeys, ...group.importableKeys]);
      providerSelectedKeys = [...merged];
    }
  }

  function toggleProviderResult(result: ProviderSearchResult) {
    if (providerImporting || !providerResultImportable(result)) return;
    const key = providerResultKey(result);
    if (providerSelectedKeys.includes(key)) {
      providerSelectedKeys = providerSelectedKeys.filter((item) => item !== key);
    } else {
      providerSelectedKeys = [...providerSelectedKeys, key];
    }
  }

  async function importSelectedProviderResults() {
    if (!project) {
      notify('info', 'Abre un proyecto KiCad en Inicio antes de importar resultados.');
      return;
    }
    if (providerImporting) return;
    const items = providerSearchResults.filter(
      (result) =>
        providerResultImportable(result) && providerSelectedKeys.includes(providerResultKey(result)),
    );
    if (items.length === 0) {
      notify('info', 'Selecciona al menos un resultado importable.');
      return;
    }
    providerImporting = true;
    providerImportSummary = null;
    try {
      const summary = await api.providersImport({
        project: project.path,
        items,
        allowUnadvised: providerAllowUnadvised,
        allowRestrictedLicense: providerAllowRestrictedLicense,
        resources: { ...importResources },
      });
      providerImportSummary = summary;
      if (summary.imported > 0) {
        await Promise.all([refreshBiblioteca(), refreshHistory(), refreshRecent()]);
      }
      const message = `Importación multi-proveedor: ${summary.imported} importado(s), ${summary.skipped} omitido(s), ${summary.failed} error(es).`;
      notify(summary.failed > 0 ? 'error' : summary.imported > 0 ? 'ok' : 'info', message);
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      providerImporting = false;
    }
  }

  const bomTotal = $derived(bomRows.reduce((sum, row) => sum + (Number(row.quantity) || 0), 0));

  function rowTotal(row: BomRow): number {
    return Math.round((Number(row.quantity) || 0) * (Number(row.unit_price) || 0) * 10000) / 10000;
  }

  function bomTotalsByCurrency(rows: BomRow[]): { currency: string; total: number }[] {
    const totals = new Map<string, number>();
    for (const row of rows) {
      const currency = row.currency.trim() || '—';
      totals.set(currency, (totals.get(currency) || 0) + rowTotal(row));
    }
    return [...totals.entries()].map(([currency, total]) => ({ currency, total }));
  }

  function formatAmount(value: number): string {
    if (!Number.isFinite(value)) return '0';
    return value.toFixed(4).replace(/\.?0+$/, '') || '0';
  }

  let watchEnabled = $state(false);
  let watchDir = $state('');
  let downloadAlerts = $state<DownloadCandidate[]>([]);

  $effect(() => {
    if (typeof document !== 'undefined') {
      document.documentElement.dataset.theme = theme;
    }
  });

  $effect(() => {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('kiparthub-theme', theme);
    }
  });

  $effect(() => {
    if (!watchEnabled) return;
    const directory = watchDir || config?.downloads_dir || '';
    const timer = setInterval(() => {
      void pollDownloads(directory);
    }, 2800);
    return () => clearInterval(timer);
  });

  onMount(() => {
    const saved =
      typeof localStorage !== 'undefined'
        ? localStorage.getItem('kiparthub-theme') ?? localStorage.getItem('tecnokey-theme')
        : null;
    if (saved === 'light' || saved === 'dark') {
      theme = saved;
    }
    void loadInitial();
  });

  function notify(kind: ToastKind, text: string) {
    toast = { kind, text };
  }

  function errorText(error: unknown): string {
    if (typeof error === 'string') return error;
    if (error instanceof Error) return error.message;
    if (error && typeof error === 'object') {
      const maybe = error as Record<string, unknown>;
      if (typeof maybe.message === 'string') return maybe.message;
      if (typeof maybe.error === 'string') return maybe.error;
    }
    return String(error);
  }

  async function withBusy<T>(label: string, fn: () => Promise<T>): Promise<T | null> {
    busyText = label;
    try {
      return await fn();
    } catch (error) {
      notify('error', errorText(error));
      return null;
    } finally {
      busyText = '';
    }
  }

  async function loadInitial() {
    const ok = await withBusy('Cargando estado…', async () => {
      const [info, status, projects, providerList] = await Promise.all([
        api.appInfo(),
        api.configStatus(),
        api.recentProjects(),
        api.providersList().catch(() => [] as ProviderView[]),
      ]);
      appInfo = info;
      config = status;
      recent = projects;
      providers = providerList;
      watchDir = status.downloads_dir;
      cseEmail = status.cse_email || '';
      return true;
    });
    if (!ok) notify('error', 'No se pudo cargar la configuración inicial.');
  }

  function toggleTheme() {
    theme = theme === 'dark' ? 'light' : 'dark';
  }

  async function refreshRecent() {
    try {
      recent = await api.recentProjects();
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function refreshHistory() {
    const result = await withBusy('Cargando historial…', () => api.history(40));
    if (result) historyItems = result;
  }

  async function refreshLibrary() {
    if (!project) {
      library = [];
      return;
    }
    const path = project.path;
    try {
      const result = await api.projectComponents(path);
      if (project?.path === path) library = result;
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function refreshProjectInfo() {
    if (!project) return;
    const path = project.path;
    try {
      const info = await api.openProject(path);
      if (project?.path === path) {
        project = info;
        projectPathInput = info.path;
      }
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function refreshBiblioteca() {
    if (!project) {
      library = [];
      validation = null;
      return;
    }
    const path = project.path;
    await Promise.all([refreshLibrary(), refreshProjectInfo()]);
    if (validation && project?.path === path) {
      try {
        const report = await api.validateProject(path);
        if (project?.path === path) validation = report;
      } catch (error) {
        notify('error', errorText(error));
      }
    }
  }

  function setLibraryResource(mpn: string, resource: string, checked: boolean) {
    const current = librarySelections[mpn] ?? [];
    const next = checked
      ? [...new Set([...current.filter((value) => value !== 'all'), resource])]
      : current.filter((value) => value !== resource);
    librarySelections = { ...librarySelections, [mpn]: next };
  }

  async function deleteLibrarySelection(component: Component) {
    const resources = librarySelections[component.mpn] ?? [];
    if (!project || resources.length === 0 || deletingLibraryMpn) return;
    const all = resources.includes('all');
    const prompt = all
      ? `¿Eliminar todos los recursos locales y quitar «${component.mpn}» de la biblioteca del proyecto?`
      : `¿Eliminar ${resources.join(', ')} de «${component.mpn}»?`;
    if (!window.confirm(prompt)) return;
    deletingLibraryMpn = component.mpn;
    try {
      const report = await api.deleteLibraryResources(project.path, component, resources);
      librarySelections = { ...librarySelections, [component.mpn]: [] };
      await refreshLibrary();
      const shared = report.preserved_shared_resources.length
        ? ` Se conservaron: ${report.preserved_shared_resources.join(', ')}.`
        : '';
      notify('ok', `Eliminación completada para ${component.mpn}.${shared}`);
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      deletingLibraryMpn = '';
    }
  }

  function libraryUseReason(component: Component): string {
    const error = component.extra?.usage_check_error;
    if (typeof error === 'string' && error) return `No se pudo verificar el uso; eliminación deshabilitada. ${error}`;
    const places: string[] = [];
    if (component.extra?.used_in_schematic === true) places.push('esquemático');
    if (component.extra?.used_in_pcb === true) places.push('PCB');
    return places.length ? `En uso en ${places.join(' y ')}; eliminación deshabilitada.` : '';
  }

  function libraryDeletionBlocked(component: Component): boolean {
    return (component.extra?.managed_by_manifest !== true
      && component.extra?.deletable_local_resources !== true)
      || typeof component.extra?.usage_check_error === 'string'
      || component.extra?.used_in_schematic === true
      || component.extra?.used_in_pcb === true;
  }

  function applyOpenedProject(info: ProjectInfo) {
    project = info;
    projectPathInput = info.path;
    library = [];
    validation = null;
    validate3dResult = null;
    bomRows = [];
    bomSchematic = '';
    bomSchematicInput = '';
    bomOutputPath = `${info.path}/BOM.csv`;
    bomWarnings = [];
    bomDirty = false;
    bomImportSummary = null;
    bomTotalsized = [];
    bomTotalsStale = false;
  }

  async function openProjectPath(path: string) {
    const trimmed = path.trim();
    if (!trimmed) {
      notify('info', 'Escribe o elige la ruta de un proyecto KiCad.');
      return;
    }
    const info = await withBusy('Abriendo proyecto…', () => api.openProject(trimmed));
    if (!info) return;
    applyOpenedProject(info);
    notify('ok', `Proyecto abierto: ${info.name}`);
    await Promise.all([refreshRecent(), refreshBiblioteca()]);
  }

  async function chooseProject(directory: boolean) {
    try {
      const selectedPath = directory ? await api.chooseProjectDirectory() : await api.chooseProjectFile();
      if (selectedPath) await openProjectPath(selectedPath);
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  function focusCreateProject() {
    tab = 'inicio';
    const input = document.getElementById('new-project-name') as HTMLInputElement | null;
    if (input) {
      input.scrollIntoView({ behavior: 'smooth', block: 'center' });
      input.focus();
    }
  }

  async function chooseNewProjectParent() {
    try {
      const selectedPath = await api.chooseNewProjectDirectory();
      if (selectedPath) newProjectParent = selectedPath;
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function createBlankProject() {
    const name = newProjectName.trim();
    if (!name) {
      notify('info', 'Escribe un nombre para el nuevo proyecto KiCad.');
      return;
    }
    const parent = newProjectParent.trim();
    if (!parent) {
      notify('info', 'Elige o escribe la carpeta destino del nuevo proyecto KiCad.');
      return;
    }
    creatingProject = true;
    try {
      const info = await api.createBlankProject(parent, name);
      applyOpenedProject(info);
      newProjectName = '';
      notify('ok', `Proyecto creado y abierto: ${info.path}`);
      await Promise.all([refreshRecent(), refreshBiblioteca()]);
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      creatingProject = false;
    }
  }

  async function validateProject() {
    if (!project) {
      notify('info', 'Abre primero un proyecto KiCad.');
      return;
    }
    const report = await withBusy('Validando proyecto…', () => api.validateProject(project!.path));
    if (report) {
      validation = report;
      notify(report.ok ? 'ok' : 'error', report.ok ? 'Proyecto válido.' : 'La validación encontró errores.');
    }
  }

  async function openInKicad() {
    if (!project) {
      notify('info', 'Abre primero un proyecto KiCad.');
      return;
    }
    const result = await withBusy('Abriendo KiCad…', () => api.openKicad(project!.path));
    if (result) notify('ok', result);
  }

  async function openFolder() {
    if (!project) return;
    try {
      await api.openPath(project.path);
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function openExternal(url: string) {
    if (!url) return;
    try {
      await api.openExternal(url);
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function openPath(path: string) {
    if (!path) return;
    try {
      await api.openPath(path);
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function runSearch() {
    if (query.trim().length < 2) {
      notify('info', 'Introduce una referencia o palabra clave de al menos 2 caracteres.');
      return;
    }
    if (searching) return;
    searching = true;
    selected = null;
    hiddenNotices = [];
    searchMessage = '';
    searchRequestId = `search-${Date.now()}`;
    const required: string[] = [];
    if (requireDatasheet) required.push('datasheet');
    if (requireSymbol) required.push('symbol');
    if (requireFootprint) required.push('footprint');
    if (require3d) required.push('3d_model');
    try {
      const outcome: SearchOutcome = await api.searchComponents({
        query,
        manufacturer,
        mode,
        limit: Number(limit) || 25,
        activeOnly,
        includeObsolete,
        requiredResources: required,
        requireStock,
        sortBy,
        requestId: searchRequestId,
      });
      results = outcome.results;
      hiddenNotices = outcome.hidden_notices;
      searchMessage = outcome.provider_message;
      fromCache = outcome.from_cache;
      totalRaw = outcome.total_raw;
      if (outcome.results.length === 0) {
        notify('info', 'La búsqueda no devolvió resultados con los filtros actuales.');
      }
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      searching = false;
      searchRequestId = '';
    }
  }

  async function cancelSearch() {
    if (!searchRequestId) return;
    try {
      await api.cancelSearch(searchRequestId);
      notify('info', 'Cancelación solicitada.');
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  function selectComponent(component: Component) {
    selected = { ...component };
  }

  async function importSelectedDatasheetOnly() {
    if (!selected?.datasheet_url || !project || datasheetOnlyBusy) return;
    datasheetOnlyBusy = true;
    try {
      const result = await api.importDatasheetOnly({
        project: project.path,
        url: selected.datasheet_url,
        manufacturer: selected.manufacturer,
        mpn: selected.mpn,
      });
      notify('ok', `Datasheet ${result.reused ? 'reutilizado' : 'importado'}: ${result.relative_path}`);
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      datasheetOnlyBusy = false;
    }
  }

  async function loadAlternatives() {
    if (!selected || alternativesBusy) return;
    if (!selected.suggested_replacements.length) {
      notify('info', 'Mouser no ofreció referencias alternativas para este componente.');
      return;
    }
    alternativesBusy = true;
    const id = `alt-${Date.now()}`;
    try {
      const alts = await api.findAlternatives(selected, 5, id);
      selected = { ...selected, alternatives: alts };
      notify(
        'info',
        alts.length
          ? `Se encontraron ${alts.length} alternativa(s) activa(s). Revisa las diferencias antes de sustituir.`
          : 'No se verificaron alternativas activas para este componente.',
      );
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      alternativesBusy = false;
    }
  }

  function lifecycleLabel(status: string): string {
    const labels: Record<string, string> = {
      active: 'Activo',
      preferred: 'Recomendado para nuevos diseños',
      new: 'Nuevo',
      nrnd: 'NRND',
      last_time_buy: 'Última compra (LTB)',
      eol: 'Fin de vida (EOL)',
      obsolete: 'Obsoleto',
      discontinued: 'Descatalogado',
      unknown: 'Estado desconocido',
    };
    return labels[status] || status;
  }

  function lifecycleClass(status: string): string {
    if (['active', 'preferred', 'new'].includes(status)) return 'badge ok';
    if (['nrnd', 'last_time_buy', 'eol'].includes(status)) return 'badge warn';
    if (['obsolete', 'discontinued'].includes(status)) return 'badge danger';
    return 'badge muted';
  }

  function formatPrice(component: Component): string {
    const first = component.price_breaks[0];
    if (!first) return '—';
    if (first.price_text) return `desde ${first.price_text}`;
    if (first.price !== null) return `desde ${first.price.toFixed(2)} ${first.currency}`;
    return '—';
  }

  function formatDate(value: string): string {
    if (!value) return '—';
    return value.replace('T', ' ').replace('+00:00', ' UTC');
  }

  function packageOf(component: Component): string {
    if (component.package) return component.package;
    return (
      component.attributes['Package / Case'] ||
      component.attributes['Package'] ||
      component.attributes['Supplier Device Package'] ||
      '—'
    );
  }

  function reportConflicts(report: ImportReport): string[] {
    const value = report.extras?.conflicts;
    if (!Array.isArray(value)) return [];
    return value.filter((v): v is string => typeof v === 'string');
  }

  function previewGeometry(preview: CadPreview | null) {
    if (!preview || preview.pads.length === 0) return null;
    const pads = preview.pads;
    const minX = Math.min(...pads.map((p) => p.x - p.width / 2));
    const maxX = Math.max(...pads.map((p) => p.x + p.width / 2));
    const minY = Math.min(...pads.map((p) => p.y - p.height / 2));
    const maxY = Math.max(...pads.map((p) => p.y + p.height / 2));
    const width = Math.max(maxX - minX, 0.1);
    const height = Math.max(maxY - minY, 0.1);
    const cx = (minX + maxX) / 2;
    const cy = (minY + maxY) / 2;
    const scale = Math.min(270 / width, 170 / height);
    return {
      rects: pads.map((p) => ({
        number: p.number,
        x: 150 + (p.x - cx) * scale - (p.width * scale) / 2,
        y: 100 + (p.y - cy) * scale - (p.height * scale) / 2,
        width: Math.max(p.width * scale, 2),
        height: Math.max(p.height * scale, 2),
        angle: p.angle,
        labelX: 150 + (p.x - cx) * scale,
        labelY: 100 + (p.y - cy) * scale + 3,
      })),
    };
  }

  const cadGeometry = $derived(previewGeometry(cadPreview));

  function resourceBadges(component: Component): string[] {
    const badges: string[] = [];
    if (component.has_symbol) badges.push('Símbolo');
    if (component.has_footprint) badges.push('Huella');
    if (component.has_3d_model) badges.push('Modelo 3D');
    if (component.datasheet_url) badges.push('Datasheet');
    return badges;
  }

  function prepareImportFromSelected() {
    if (!selected) return;
    importComponentData = { ...selected };
    importPaths = [];
    importBundle = null;
    cadPreview = null;
    importReport = null;
    importMpn = selected.mpn;
    importManufacturer = selected.manufacturer;
    importDescription = selected.description;
    importDatasheetUrl = selected.datasheet_url;
    allowUnadvised = false;
    allowRestrictedLicense = false;
    confirmationNeeded = '';
    tab = 'importar';
    if (project) void previewImport();
  }

  function startManualImport() {
    importComponentData = null;
    importPaths = [];
    importBundle = null;
    cadPreview = null;
    importReport = null;
    importMpn = '';
    importManufacturer = '';
    importDescription = '';
    importDatasheetUrl = '';
    allowUnadvised = false;
    allowRestrictedLicense = false;
    confirmationNeeded = '';
    tab = 'importar';
  }

  async function addCadPaths(paths: string[]) {
    if (!paths.length) return;
    importPaths = paths;
    importReport = null;
    try {
      const [summary, preview] = await Promise.all([
        api.inspectCad(paths),
        api.previewCad(paths),
      ]);
      importBundle = summary;
      cadPreview = preview;
      if (!importComponentData) {
        if (!importMpn && summary.mpn) importMpn = summary.mpn;
        if (!importManufacturer && summary.manufacturer) importManufacturer = summary.manufacturer;
        if (!importDescription && summary.description) importDescription = summary.description;
        if (!importDatasheetUrl && summary.datasheet_url) importDatasheetUrl = summary.datasheet_url;
      }
      if (project) await previewImport();
    } catch (error) {
      importBundle = null;
      importPaths = [];
      notify('error', errorText(error));
    }
  }

  async function chooseCad() {
    try {
      const paths = await api.chooseCadFiles();
      if (paths.length) await addCadPaths(paths);
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  function removeCadPath(index: number) {
    importPaths = importPaths.filter((_, i) => i !== index);
    if (!importPaths.length) {
      importBundle = null;
      cadPreview = null;
      importReport = null;
    }
  }

  async function previewImport() {
    if (!project) {
      notify('info', 'Abre un proyecto KiCad antes de preparar la importación.');
      return;
    }
    if (!importComponentData && !importPaths.length) {
      notify('info', 'Adjunta un ZIP de CSE/SamacSys o archivos CAD.');
      return;
    }
    importBusy = true;
    try {
      const report = await api.importComponent({
        project: project.path,
        paths: importPaths,
        mpn: importMpn,
        manufacturer: importManufacturer,
        description: importDescription,
        datasheetUrl: importDatasheetUrl,
        component: importComponentData,
        allowUnadvised,
        allowRestrictedLicense,
        resources: { ...importResources },
        dryRun: true,
      });
      importReport = report;
      confirmationNeeded = '';
      if (report.warnings.some((w) => w.toLowerCase().includes('licencia con restricciones'))) {
        confirmationNeeded = 'licencia';
      }
    } catch (error) {
      const message = errorText(error);
      if (message.includes('confirmación explícita')) {
        confirmationNeeded = 'ciclo';
        allowUnadvised = false;
      } else if (message.includes('licencia')) {
        confirmationNeeded = 'licencia';
        allowRestrictedLicense = false;
      }
      importReport = null;
      notify('error', message);
    } finally {
      importBusy = false;
    }
  }

  async function commitImport() {
    if (!project) return;
    if (importBusy) return;
    if (confirmationNeeded === 'ciclo' && !allowUnadvised) {
      notify('info', 'Marca la confirmación explícita para importar un componente desaconsejado.');
      return;
    }
    if (confirmationNeeded === 'licencia' && !allowRestrictedLicense) {
      notify('info', 'Marca la confirmación de licencia restrictiva para continuar.');
      return;
    }
    importBusy = true;
    try {
      const report = await api.importComponent({
        project: project.path,
        paths: importPaths,
        mpn: importMpn,
        manufacturer: importManufacturer,
        description: importDescription,
        datasheetUrl: importDatasheetUrl,
        component: importComponentData,
        allowUnadvised,
        allowRestrictedLicense,
        resources: { ...importResources },
        dryRun: false,
      });
      importReport = report;
      confirmationNeeded = '';
      allowUnadvised = false;
      allowRestrictedLicense = false;
      notify('ok', `Componente ${report.mpn} importado en ${project.name}.`);
      await Promise.all([refreshBiblioteca(), refreshHistory(), refreshRecent()]);
    } catch (error) {
      const message = errorText(error);
      if (message.includes('confirmación explícita')) {
        confirmationNeeded = 'ciclo';
      } else if (message.includes('licencia')) {
        confirmationNeeded = 'licencia';
      }
      notify('error', message);
    } finally {
      importBusy = false;
    }
  }

  async function runValidate3d() {
    if (!validate3dFootprint.trim()) {
      notify('info', 'Indica la ruta de una huella .kicad_mod.');
      return;
    }
    try {
      validate3dResult = await api.validate3d(validate3dFootprint.trim(), validate3dModel.trim() || undefined);
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function saveKey() {
    if (!apiKeyInput.trim()) {
      notify('info', 'Escribe la clave de Mouser.');
      return;
    }
    configBusy = true;
    try {
      const result = await api.saveApiKey(apiKeyInput);
      apiKeyInput = '';
      config = await api.configStatus();
      notify('ok', `Clave guardada en: ${result.source}`);
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      configBusy = false;
    }
  }

  async function clearKey() {
    configBusy = true;
    try {
      await api.clearApiKey();
      config = await api.configStatus();
      notify('ok', 'Clave de Mouser eliminada.');
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      configBusy = false;
    }
  }

  async function clearCache() {
    configBusy = true;
    try {
      const result = await api.clearCache();
      notify(
        'ok',
        `Caché limpiada (${result.removed_cache_files} archivo(s)). ${result.note}`,
      );
      config = await api.configStatus();
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      configBusy = false;
    }
  }

  async function toggleWatcher() {
    watchEnabled = !watchEnabled;
    if (watchEnabled) {
      if (!watchDir && config) watchDir = config.downloads_dir;
      await api.resetDownloads().catch(() => undefined);
      notify('info', 'Vigilancia de Descargas activada. Se pedirá confirmación antes de importar cualquier ZIP.');
    } else {
      notify('info', 'Vigilancia de Descargas desactivada.');
    }
  }

  async function chooseWatchDir() {
    try {
      const dir = await api.chooseDatasheetFolder();
      if (dir) {
        watchDir = dir;
        await api.resetDownloads().catch(() => undefined);
        downloadAlerts = [];
      }
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function pollDownloads(directory: string) {
    try {
      const found = await api.scanDownloads(directory);
      if (found.length) {
        const known = new Set(downloadAlerts.map((a) => a.path));
        downloadAlerts = [...downloadAlerts, ...found.filter((f) => !known.has(f.path))];
      }
    } catch {
      // La vigilancia es opcional; los errores transitorios no deben interrumpir la interfaz.
    }
  }

  async function reviewDownload(candidate: DownloadCandidate) {
    downloadAlerts = downloadAlerts.filter((a) => a.path !== candidate.path);
    startManualImport();
    if (candidate.mpn_guess) importMpn = candidate.mpn_guess;
    await addCadPaths([candidate.path]);
  }

  function dismissDownload(candidate: DownloadCandidate) {
    downloadAlerts = downloadAlerts.filter((a) => a.path !== candidate.path);
  }

  async function openCse() {
    try {
      await api.openCse(query);
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function closeApplication() {
    try {
      await api.quitApp();
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function refreshProviders() {
    try {
      providers = await api.providersList();
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  function resetProviderForm() {
    providerForm = emptyProviderForm();
  }

  function setProviderKind(kind: string) {
    const defaults: Record<string, string> = {
      mouser: 'https://api.mouser.com',
      cse: 'https://componentsearchengine.com',
      digikey: 'https://api.digikey.com',
      farnell: 'https://api.element14.com',
      generic: '',
    };
    const previousDefault = defaults[providerForm.kind] || '';
    providerForm.kind = kind;
    if (!providerForm.url.trim() || providerForm.url.trim() === previousDefault) {
      providerForm.url = defaults[kind] || '';
    }
    if (kind === 'farnell' && !providerForm.username.trim()) {
      providerForm.username = 'es.farnell.com';
    }
  }

  function providerKindLabel(kind: string): string {
    switch (kind) {
      case 'mouser':
        return 'Mouser API';
      case 'cse':
        return 'Component Search Engine (CSE)';
      case 'digikey':
        return 'DigiKey API V4';
      case 'farnell':
        return 'Farnell / Element14 API v1.5';
      default:
        return 'Genérico (URL + JSON)';
    }
  }

  function editProvider(provider: ProviderView) {
    providerForm = {
      id: provider.id,
      name: provider.name,
      kind: provider.kind,
      url: provider.url,
      username: provider.username,
      email: provider.email,
      password: '',
      api_key: '',
      enabled: provider.enabled,
      supports_datasheet: provider.supports_datasheet,
      supports_footprint: provider.supports_footprint,
      supports_3d: provider.supports_3d,
      supports_pinout: provider.supports_pinout,
    };
  }

  async function saveProviderForm() {
    if (!providerForm.name.trim()) {
      notify('info', 'Escribe un nombre para el proveedor.');
      return;
    }
    if (!providerForm.url.trim()) {
      notify('info', 'La URL del proveedor es obligatoria.');
      return;
    }
    providerBusy = true;
    try {
      const saved = await api.providerSave({ ...providerForm });
      await refreshProviders();
      if (providerSearchSelection === String(saved.id)) {
        providerSearchSelection = String(saved.id);
      }
      notify(
        'ok',
        providerForm.id
          ? `Proveedor actualizado: ${saved.name}${providerForm.password || providerForm.api_key ? '' : ' (secretos conservados si estaban vacíos)'}`
          : `Proveedor añadido: ${saved.name}`,
      );
      resetProviderForm();
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      providerBusy = false;
    }
  }

  async function deleteProvider(provider: ProviderView) {
    if (!window.confirm(`¿Eliminar el proveedor «${provider.name}»?`)) return;
    providerBusy = true;
    try {
      await api.providerDelete(provider.id);
      await refreshProviders();
      if (providerSearchSelection === String(provider.id)) {
        providerSearchSelection = 'all';
      }
      if (providerForm.id === provider.id) resetProviderForm();
      notify('ok', `Proveedor eliminado: ${provider.name}`);
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      providerBusy = false;
    }
  }

  function normalizeKey(value: string): string {
    return (value || '').toUpperCase().replace(/[^A-Z0-9]/g, '');
  }

  async function updateBomFromProviderResults(results: ProviderSearchResult[]): Promise<string> {
    if (!project || results.length === 0) return '';
    let loadedFromDisk = false;
    if (bomRows.length === 0) {
      try {
        const loaded = await api.bomLoad(`${project.path}/BOM.csv`);
        bomRows = loaded.rows.map((row) => ({ ...row }));
        bomOutputPath = loaded.path;
        loadedFromDisk = true;
      } catch {
        return '';
      }
    }
    if (bomRows.length === 0) return '';
    let updatedRowsCount = 0;
    const newRows = bomRows.map((row) => {
      const key = normalizeKey(row.mpn || row.value);
      if (!key) return row;
      const candidates = results
        .filter((result) => normalizeKey(result.mpn) === key)
        .sort((a, b) => {
          const aScore = (a.available ? 4 : 0) + (a.unit_price ? 2 : 0) + (a.has_datasheet ? 1 : 0);
          const bScore = (b.available ? 4 : 0) + (b.unit_price ? 2 : 0) + (b.has_datasheet ? 1 : 0);
          return bScore - aScore || a.provider_name.localeCompare(b.provider_name);
        });
      const best = candidates[0];
      if (!best) return row;
      const updated: BomRow = { ...row };
      let changed = false;
      if (best.unit_price !== null && best.unit_price > 0) {
        updated.unit_price = best.unit_price;
        changed = true;
      }
      if (best.currency) {
        updated.currency = best.currency;
      }
      if (updated.supplier !== best.provider_name) {
        updated.supplier = best.provider_name;
        changed = true;
      }
      if (updated.supplier_sku !== best.sku) {
        updated.supplier_sku = best.sku;
        changed = true;
      }
      if (updated.supplier_stock !== best.stock) {
        updated.supplier_stock = best.stock;
        changed = true;
      }
      if (updated.supplier_status !== best.lifecycle_label) {
        updated.supplier_status = best.lifecycle_label;
        changed = true;
      }
      if (updated.supplier_available !== best.available) {
        updated.supplier_available = best.available;
        changed = true;
      }
      const bestUrl = best.product_url || best.source_url;
      if (bestUrl && updated.supplier_url !== bestUrl) {
        updated.supplier_url = bestUrl;
        changed = true;
      }
      if (best.has_datasheet && best.datasheet_url && !updated.datasheet) {
        updated.datasheet = best.datasheet_url;
        changed = true;
      }
      if (!updated.manufacturer && best.manufacturer) {
        updated.manufacturer = best.manufacturer;
        changed = true;
      }
      if (!updated.description && best.description) {
        updated.description = best.description;
        changed = true;
      }
      if (changed) updatedRowsCount += 1;
      return updated;
    });
    if (updatedRowsCount === 0) {
      if (loadedFromDisk) bomRows = [];
      return '';
    }
    bomRows = newRows.map((row) => ({ ...row }));
    bomTotalsStale = true;
    bomDirty = true;
    try {
      const saved = await api.bomSave(project.path, bomOutputPath || undefined, bomRows);
      bomOutputPath = saved.path;
      bomDirty = false;
      refreshBomTotals();
      return `BOM actualizada automáticamente (${updatedRowsCount} línea(s)) en ${saved.path}.`;
    } catch (error) {
      return `BOM actualizada en pantalla (${updatedRowsCount} línea(s)); no se pudo guardar: ${errorText(error)}`;
    }
  }

  async function runProviderSearch() {
    if (providerSearchQuery.trim().length < 2) {
      notify('info', 'Introduce al menos 2 caracteres para buscar.');
      return;
    }
    providerSearching = true;
    providerBomMessage = '';
    providerImportSummary = null;
    providerSelectedKeys = [];
    try {
      const response = await api.providersSearch({
        query: providerSearchQuery.trim(),
        provider_id: providerSearchSelection === 'all' ? null : Number(providerSearchSelection),
        require_datasheet: providerNeedDatasheet,
        require_footprint: providerNeedFootprint,
        require_3d_model: providerNeed3d,
        require_pinout: providerNeedPinout,
      });
      providerSearchResults = response.results;
      providerSearchErrors = response.provider_errors;
      providerSelectedKeys = response.results
        .filter(providerResultImportable)
        .map(providerResultKey);
      providerBomMessage = await updateBomFromProviderResults(response.results);
      const providersCount = new Set(response.results.map((r) => r.provider_name)).size;
      const message = `Búsqueda: ${response.results.length} resultado(s) de ${providersCount} proveedor(es).${response.provider_errors.length ? ' Algunos proveedores devolvieron errores.' : ''}${providerBomMessage ? ` ${providerBomMessage}` : ''}`;
      notify(response.provider_errors.length && response.results.length === 0 ? 'error' : 'ok', message);
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      providerSearching = false;
    }
  }

  async function generateBom() {
    if (!project) {
      notify('info', 'Abre un proyecto KiCad en Inicio antes de generar la BOM.');
      return;
    }
    bomBusy = true;
    try {
      const result = await api.bomGenerate(project.path, bomSchematicInput.trim() || undefined);
      bomRows = result.rows.map((row) => ({ ...row }));
      bomSchematic = result.schematic;
      bomSchematicInput = result.schematic;
      bomOutputPath = result.default_output;
      bomWarnings = result.warnings;
      bomDirty = false;
      bomImportSummary = null;
      refreshBomTotals();
      notify(
        'ok',
        result.rows.length
          ? `BOM generada: ${result.rows.length} línea(s), ${result.rows.reduce((s, r) => s + (Number(r.quantity) || 0), 0)} componente(s).`
          : 'El esquemático no contiene componentes para la BOM.',
      );
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      bomBusy = false;
    }
  }

  async function chooseSchematicAndGenerate() {
    try {
      const path = await api.chooseSchematicFile();
      if (path) {
        bomSchematicInput = path;
        await generateBom();
      }
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function loadBomCsv() {
    try {
      const path = await api.chooseCsvFile();
      if (!path) return;
      bomBusy = true;
      const result = await api.bomLoad(path);
      bomRows = result.rows.map((row) => ({ ...row }));
      bomOutputPath = result.path;
      bomWarnings = [];
      bomDirty = false;
      bomImportSummary = null;
      refreshBomTotals();
      notify('ok', `BOM cargada desde ${result.path} (${result.rows.length} línea(s)).`);
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      bomBusy = false;
    }
  }

  async function saveBomCsv() {
    if (!project) {
      notify('info', 'Abre un proyecto KiCad antes de guardar la BOM.');
      return;
    }
    bomBusy = true;
    try {
      const result = await api.bomSave(project.path, bomOutputPath || undefined, bomRows);
      bomOutputPath = result.path;
      bomDirty = false;
      refreshBomTotals();
      notify('ok', `BOM guardada en ${result.path} (${result.rows} línea(s)).`);
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      bomBusy = false;
    }
  }

  async function chooseBomOutput() {
    try {
      const path = await api.chooseCsvSavePath(bomOutputPath || (project ? `${project.path}/BOM.csv` : 'BOM.csv'));
      if (path) {
        bomOutputPath = path;
        bomDirty = true;
      }
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function lookupMouserBom() {
    if (bomRows.length === 0) {
      notify('info', 'Genera o carga una BOM antes de consultar Mouser.');
      return;
    }
    bomBusy = true;
    try {
      const result = await api.bomLookupMouser(bomRows);
      bomRows = result.rows.map((row) => ({ ...row }));
      bomDirty = true;
      bomTotalsStale = true;
      const combined = new Set([...bomWarnings, ...result.warnings]);
      bomWarnings = [...combined];
      notify(
        result.matched > 0 ? 'ok' : 'info',
        `Mouser: ${result.matched} coincidencia(s), ${result.not_found} sin coincidencia. ${result.warnings.length ? 'Revisa los avisos.' : 'Precio, stock, SKU, estado y URL actualizados.'}`,
      );
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      bomBusy = false;
    }
  }

  async function importBomComponents() {
    if (!project) {
      notify('info', 'Abre un proyecto KiCad antes de añadir componentes.');
      return;
    }
    if (bomRows.length === 0) {
      notify('info', 'Genera o carga una BOM antes de añadir componentes.');
      return;
    }
    bomBusy = true;
    bomImportSummary = null;
    try {
      const summary = await api.bomImportComponents(project.path, bomRows);
      bomImportSummary = summary;
      if (summary.imported > 0) {
        await refreshBiblioteca();
      }
      const message = `Añadidos al proyecto: ${summary.imported}; ya existían: ${summary.already_present}; sin coincidencia: ${summary.not_found}; errores: ${summary.failed}.`;
      notify(summary.failed > 0 ? 'error' : summary.imported > 0 ? 'ok' : 'info', message);
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      bomBusy = false;
    }
  }

  function addBomRow() {
    bomRows = [
      ...bomRows,
      {
        references: '',
        quantity: 1,
        value: '',
        footprint: '',
        manufacturer: '',
        mpn: '',
        description: '',
        datasheet: '',
        supplier: '',
        unit_price: 0,
        currency: 'EUR',
        total_price: 0,
        supplier_sku: '',
        supplier_stock: null,
        supplier_status: '',
        supplier_available: false,
        supplier_url: '',
      },
    ];
    bomDirty = true;
  }

  function removeBomRow(index: number) {
    bomRows = bomRows.filter((_, idx) => idx !== index);
    bomDirty = true;
  }

  function markBomDirty() {
    bomDirty = true;
    bomTotalsStale = true;
  }

  function refreshBomTotals() {
    bomTotalsized = bomTotalsByCurrency(bomRows);
    bomTotalsStale = false;
  }

  function totalizeBom() {
    bomRows = bomRows.map((row) => ({ ...row, total_price: rowTotal(row) }));
    refreshBomTotals();
    bomDirty = true;
    const summary = bomTotalsized.length
      ? bomTotalsized
          .map((item) => `${formatAmount(item.total)} ${item.currency}`)
          .join(' + ')
      : 'sin importes';
    notify('ok', `BOM totalizada: ${summary} (${bomTotal} componente(s)).`);
  }

  async function refreshConfigStatus() {
    try {
      config = await api.configStatus();
      cseEmail = config.cse_email || cseEmail;
    } catch (error) {
      notify('error', errorText(error));
    }
  }

  async function saveCseAccount() {
    if (!cseEmail.trim() || !csePassword) {
      notify('info', 'Escribe el email y la contraseña de Component Search Engine.');
      return;
    }
    cseBusy = true;
    try {
      const result = await api.saveCseCredentials(cseEmail.trim(), csePassword);
      csePassword = '';
      cseTestResult = null;
      await refreshConfigStatus();
      notify('ok', `Cuenta CSE guardada para ${result.email} en: ${result.source}`);
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      cseBusy = false;
    }
  }

  async function clearCseAccount() {
    cseBusy = true;
    try {
      await api.clearCseCredentials();
      cseEmail = '';
      csePassword = '';
      cseResults = [];
      cseSelected = null;
      cseTestResult = null;
      await refreshConfigStatus();
      notify('ok', 'Cuenta de Component Search Engine eliminada.');
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      cseBusy = false;
    }
  }

  async function testCseAccount() {
    cseBusy = true;
    cseTestResult = null;
    try {
      const result = await api.testCseConnection();
      cseTestResult = result;
      notify('ok', result.message);
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      cseBusy = false;
    }
  }

  async function runCseSearch() {
    if (cseQuery.trim().length < 3) {
      notify('info', 'Introduce al menos 3 letras o números para buscar en Component Search Engine.');
      return;
    }
    if (cseSearching) return;
    cseSearching = true;
    cseSelected = null;
    try {
      const results = await api.cseSearch(cseQuery.trim());
      cseResults = results;
      if (!results.length) {
        notify('info', 'Component Search Engine no devolvió resultados para esa búsqueda.');
      }
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      cseSearching = false;
    }
  }

  async function downloadCseAndPrepare(part: CsePart) {
    if (!project) {
      notify('info', 'Abre un proyecto KiCad en Inicio antes de descargar e importar desde CSE.');
      return;
    }
    if (!config?.cse_configured) {
      notify('info', 'Configura tu cuenta de Component Search Engine en Configuración antes de descargar.');
      tab = 'config';
      return;
    }
    cseDownloading = part.part_id;
    try {
      const downloaded = await api.cseDownload(part, project.path);
      importPaths = [downloaded.path];
      importBundle = downloaded.summary;
      importComponentData = downloaded.component;
      importMpn = downloaded.component.mpn || part.mpn;
      importManufacturer = downloaded.component.manufacturer || part.manufacturer;
      importDescription = downloaded.component.description || part.description;
      importDatasheetUrl = downloaded.component.datasheet_url || part.datasheet_url;
      importReport = null;
      allowUnadvised = false;
      allowRestrictedLicense = false;
      confirmationNeeded = '';
      cadPreview = await api.previewCad([downloaded.path]).catch(() => null);
      tab = 'importar';
      await previewImport();
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      cseDownloading = '';
    }
  }

  async function runFarnellSearch() {
    if (farnellQuery.trim().length < 2) {
      notify('info', 'Introduce al menos 2 caracteres para buscar en Farnell.');
      return;
    }
    if (farnellSearching) return;
    farnellSearching = true;
    farnellSelected = null;
    farnellImportMessage = '';
    try {
      const results = await api.farnellSearch(farnellQuery.trim());
      farnellResults = results;
      farnellSelected = results[0] ?? null;
      if (!results.length) {
        notify('info', 'Farnell no devolvió resultados para esa búsqueda.');
      }
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      farnellSearching = false;
    }
  }

  async function importFarnellResult(result: ProviderSearchResult) {
    if (!project) {
      notify('info', 'Abre un proyecto KiCad en Inicio antes de importar desde Farnell.');
      return;
    }
    if (farnellImporting) return;
    farnellImporting = true;
    farnellImportMessage = '';
    try {
      const summary = await api.providersImport({
        project: project.path,
        items: [result],
        allowUnadvised: farnellAllowUnadvised,
        allowRestrictedLicense: false,
        resources: { ...importResources },
      });
      const item = summary.results[0];
      farnellImportMessage = item
        ? `${item.status}: ${item.message}`
        : `Importados: ${summary.imported}; errores: ${summary.failed}.`;
      if (summary.imported > 0) {
        await Promise.all([refreshBiblioteca(), refreshHistory(), refreshRecent()]);
      }
      notify(
        summary.imported > 0 ? 'ok' : 'error',
        `Farnell · ${result.mpn}: ${item?.message ?? 'sin resultado'}`,
      );
    } catch (error) {
      notify('error', errorText(error));
    } finally {
      farnellImporting = false;
    }
  }

  const activeResources = $derived(resourceBadges(selected ?? ({} as Component)));
  const importIsReady = $derived(!!importReport && !!project);
</script>

<div class="app-shell">
  <header class="topbar">
    <div class="brand">
      <span class="brand-mark">TK</span>
      <div>
        <strong>KiparThub Desktop</strong>
        <small>{appInfo ? `v${appInfo.version} · ${appInfo.platform}` : 'Cargando…'}</small>
      </div>
    </div>
    <nav class="nav" aria-label="Navegación principal">
      <button class:active={tab === 'inicio'} onclick={() => (tab = 'inicio')}>Inicio</button>
      <button class:active={tab === 'buscar'} onclick={() => (tab = 'buscar')}>Buscar Mouser</button>
      <button class:active={tab === 'cse'} onclick={() => (tab = 'cse')}>Component Search Engine</button>
      <button class:active={tab === 'farnell'} onclick={() => { tab = 'farnell'; void refreshProviders(); }}>Farnell</button>
      <button class:active={tab === 'importar'} onclick={() => (tab = 'importar')}>Importar</button>
      <button class:active={tab === 'bom'} onclick={() => (tab = 'bom')}>BOM</button>
      <button class:active={tab === 'providers'} onclick={() => { tab = 'providers'; void refreshProviders(); }}>Proveedores</button>
      <button class:active={tab === 'biblioteca'} onclick={() => { tab = 'biblioteca'; void refreshBiblioteca(); }}>Biblioteca</button>
      <button class:active={tab === 'historial'} onclick={() => { tab = 'historial'; void refreshHistory(); }}>Historial</button>
      <button class:active={tab === 'config'} onclick={() => { tab = 'config'; void api.configStatus().then((c) => (config = c)).catch(() => undefined); }}>Configuración</button>
    </nav>
    <div class="top-actions">
      {#if project}
        <span class="project-chip" title={project.path}>📁 {project.name}</span>
      {/if}
      <button class="icon-btn" onclick={toggleTheme} title="Cambiar tema claro/oscuro" aria-label="Cambiar tema">
        {theme === 'dark' ? '☀️' : '🌙'}
      </button>
      <button class="icon-btn close-btn" onclick={closeApplication} title="Cerrar KiparThub Desktop" aria-label="Cerrar aplicación">✕</button>
    </div>
  </header>

  {#if busyText || searching || importBusy || providerImporting || farnellSearching || farnellImporting}
    <div class="progress-bar" role="progressbar" aria-label="Operación en curso">
      <span class="progress-indeterminate"></span>
      <span class="progress-label">
        {busyText ||
          (searching
            ? 'Buscando…'
            : farnellSearching
              ? 'Buscando en Farnell…'
              : providerImporting || farnellImporting
                ? 'Importando…'
                : 'Importando…')}
      </span>
    </div>
  {/if}

  {#if toast}
    <div class="toast {toast.kind}" role="status">
      <span>{toast.text}</span>
      <button onclick={() => (toast = null)} aria-label="Cerrar aviso">✕</button>
    </div>
  {/if}

  <main class="content">
    {#if tab === 'inicio'}
      <section class="hero card">
        <div>
          <h1>Componentes Mouser y CAD de CSE para tus proyectos KiCad</h1>
          <p>
            Busca referencias, revisa el estado comercial, descarga datasheets y mantén bibliotecas
            portables con <code>${'{KIPRJMOD}'}</code> sin instalar plugins en KiCad.
          </p>
          <div class="actions">
            <button class="primary" onclick={() => (tab = 'buscar')}>Buscar componentes</button>
            <button onclick={chooseProject.bind(null, true)}>Abrir proyecto KiCad</button>
            <button onclick={focusCreateProject}>Crear proyecto en blanco</button>
            <button onclick={startManualImport}>Importar archivo CAD</button>
            <button onclick={openCse}>Abrir Component Search Engine</button>
          </div>
        </div>
        {#if project}
          <div class="project-summary">
            <h3>{project.name}</h3>
            <p class="path">{project.path}</p>
            <div class="badges">
              <span class:badge={true} class:muted={!project.is_kicad_project}>
                {project.is_kicad_project ? '.kicad_pro' : 'sin .kicad_pro'}
              </span>
              <span class="badge muted">{project.kicad_sch.length} esquemático(s)</span>
              <span class="badge muted">{project.kicad_pcb.length} placa(s)</span>
              <span class="badge muted">{project.has_manifest ? 'con manifiesto' : 'sin manifiesto'}</span>
            </div>
            <div class="actions">
              <button onclick={() => { tab = 'biblioteca'; void refreshBiblioteca(); }}>Biblioteca local</button>
              <button onclick={validateProject}>Validar proyecto</button>
              <button onclick={openInKicad} disabled={!project.kicad_installed} title={project.kicad_installed ? 'Abrir en KiCad' : 'KiCad no detectado en PATH'}>Abrir en KiCad</button>
              <button onclick={openFolder}>Abrir carpeta</button>
            </div>
            {#if !project.kicad_installed}
              <p class="hint">KiCad no está instalado o no se encontró en PATH; KiparThub sigue gestionando el catálogo y los archivos del proyecto.</p>
            {/if}
          </div>
        {/if}
      </section>

      <div class="grid-2">
        <section class="card">
          <div class="card-head">
            <h2>Crear proyecto KiCad en blanco</h2>
          </div>
          <p class="hint">
            Crea una carpeta nueva con <code>.kicad_pro</code>, <code>.kicad_sch</code>,
            <code>.kicad_pcb</code>, <code>sym-lib-table</code>, <code>fp-lib-table</code>, la biblioteca
            local <code>kiparthub</code> (símbolos, huellas y 3D), manifiesto y <code>AGENTS.md</code>.
            No sobrescribe carpetas existentes.
          </p>
          <label class="field-label" for="new-project-name">Nombre del proyecto</label>
          <input
            id="new-project-name"
            type="text"
            bind:value={newProjectName}
            placeholder="MiProyecto"
            onkeydown={(e) => { if (e.key === 'Enter') void createBlankProject(); }}
          />
          <label class="field-label" for="new-project-parent">Carpeta destino</label>
          <div class="row">
            <input id="new-project-parent" type="text" bind:value={newProjectParent} placeholder="/ruta/donde/crear/el/proyecto" />
            <button onclick={chooseNewProjectParent} disabled={creatingProject}>Elegir carpeta…</button>
          </div>
          <div class="actions">
            <button class="primary" onclick={createBlankProject} disabled={creatingProject}>
              {creatingProject ? 'Creando proyecto…' : 'Crear proyecto en blanco'}
            </button>
          </div>
        </section>

        <section class="card">
          <div class="card-head">
            <h2>Proyecto KiCad</h2>
          </div>
          <label class="field-label" for="project-path">Carpeta del proyecto o archivo .kicad_pro</label>
          <div class="row">
            <input id="project-path" type="text" bind:value={projectPathInput} placeholder="/ruta/al/proyecto" />
            <button class="primary" onclick={() => openProjectPath(projectPathInput)}>Abrir</button>
          </div>
          <div class="actions">
            <button onclick={() => chooseProject(true)}>Elegir carpeta…</button>
            <button onclick={() => chooseProject(false)}>Elegir .kicad_pro…</button>
          </div>
          <p class="hint">
            KiparThub detecta <code>.kicad_pro</code>, <code>.kicad_sch</code>, <code>.kicad_pcb</code>,
            tablas de bibliotecas, <code>AGENTS.md</code> y el manifiesto sin modificar el esquemático ni la placa.
          </p>
          <h3>Proyectos recientes</h3>
          {#if recent.length === 0}
            <p class="empty">Todavía no hay proyectos recientes.</p>
          {:else}
            <ul class="list">
              {#each recent as item (item.path)}
                <li>
                  <button class="link" onclick={() => openProjectPath(item.path)}>
                    <strong>{item.name}</strong>
                    <small>{item.path}</small>
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        </section>

        <section class="card">
          <div class="card-head">
            <h2>Vigilancia de Descargas <span class="badge muted">opcional</span></h2>
          </div>
          <p class="hint">
            Desactivada por defecto. Detecta ZIP compatibles cuando la descarga se estabiliza,
            muestra una notificación y pide confirmación antes de importar. No se descarga nada
            automáticamente de Component Search Engine.
          </p>
          <div class="row">
            <input type="text" bind:value={watchDir} placeholder="Carpeta de Descargas" aria-label="Carpeta de Descargas" />
            <button onclick={chooseWatchDir}>Elegir…</button>
          </div>
          <div class="actions">
            <button class:primary={!watchEnabled} class:active-toggle={watchEnabled} onclick={toggleWatcher}>
              {watchEnabled ? 'Desactivar vigilancia' : 'Activar vigilancia'}
            </button>
            <button onclick={() => { downloadAlerts = []; void api.resetDownloads(); }}>Limpiar avisos</button>
          </div>
          {#if downloadAlerts.length > 0}
            <div class="alert-list">
              {#each downloadAlerts as candidate (candidate.path)}
                <div class="alert-item">
                  <div>
                    <strong>{candidate.file_name}</strong>
                    <small>{candidate.mpn_guess ? `MPN estimado: ${candidate.mpn_guess} · ` : ''}{Math.round(candidate.size / 1024)} KB</small>
                  </div>
                  <div class="actions">
                    <button class="primary" onclick={() => reviewDownload(candidate)}>Revisar e importar</button>
                    <button onclick={() => dismissDownload(candidate)}>Descartar</button>
                  </div>
                </div>
              {/each}
            </div>
          {/if}
          <h3>Component Search Engine</h3>
          <p class="hint">{appInfo?.cse.limitation ?? 'Cargando información del proveedor…'}</p>
          <div class="actions">
            <button class="primary" onclick={() => (tab = 'cse')}>Buscar e importar desde CSE</button>
            <button onclick={openCse}>Abrir web oficial</button>
          </div>
        </section>
      </div>

      {#if validation}
        <section class="card">
          <div class="card-head">
            <h2>Resultado de validación</h2>
            <span class:badge={true} class:ok={validation.ok} class:danger={!validation.ok}>{validation.ok ? 'Válido' : 'Con errores'}</span>
          </div>
          <ul class="checks">
            {#each validation.checks as check}
              <li class:ok={check.ok} class:fail={!check.ok}>{check.ok ? '✓' : '✕'} {check.message}</li>
            {/each}
          </ul>
        </section>
      {/if}
    {:else if tab === 'buscar'}
      <section class="card search-panel">
        <div class="card-head">
          <h2>Buscar componentes en Mouser</h2>
          {#if fromCache}<span class="badge muted">desde caché</span>{/if}
        </div>
        <div class="search-grid">
          <label class="field">
            <span>Referencia o palabra clave</span>
            <input type="text" bind:value={query} placeholder="NE555P, LDO 3.3V…" onkeydown={(e) => { if (e.key === 'Enter') void runSearch(); }} />
          </label>
          <label class="field">
            <span>Fabricante (opcional)</span>
            <input type="text" bind:value={manufacturer} placeholder="Texas Instruments" />
          </label>
          <label class="field">
            <span>Modo</span>
            <select bind:value={mode}>
              <option value="auto">Automático</option>
              <option value="reference">Referencia (MPN/Mouser)</option>
              <option value="keyword">Palabra clave</option>
            </select>
          </label>
          <label class="field">
            <span>Ordenar por</span>
            <select bind:value={sortBy}>
              <option value="relevance">Relevancia</option>
              <option value="lifecycle">Estado comercial</option>
              <option value="availability">Disponibilidad</option>
              <option value="resources">Recursos CAD</option>
            </select>
          </label>
          <label class="field small">
            <span>Límite</span>
            <input type="number" min="1" max="50" bind:value={limit} />
          </label>
        </div>
        <div class="filters">
          <label><input type="checkbox" bind:checked={activeOnly} /> Solo activos (recomendados/nuevos)</label>
          <label><input type="checkbox" bind:checked={includeObsolete} /> Incluir obsoletos/descatalogados</label>
          <label><input type="checkbox" bind:checked={requireStock} /> Con stock en Mouser</label>
          <label><input type="checkbox" bind:checked={requireDatasheet} /> Exigir datasheet</label>
          <label><input type="checkbox" bind:checked={requireSymbol} /> Exigir símbolo</label>
          <label><input type="checkbox" bind:checked={requireFootprint} /> Exigir footprint</label>
          <label><input type="checkbox" bind:checked={require3d} /> Exigir modelo 3D</label>
        </div>
        <div class="actions">
          {#if searching}
            <button class="danger" onclick={cancelSearch}>Cancelar búsqueda</button>
          {:else}
            <button class="primary" onclick={runSearch}>Buscar en Mouser</button>
          {/if}
          <button onclick={openCse}>Buscar en CSE (web oficial)</button>
          {#if !config?.api_key_configured}
            <span class="hint inline">Sin clave de API configurada. Ve a Configuración.</span>
          {/if}
        </div>
        {#if hiddenNotices.length}
          <div class="notices">
            {#each hiddenNotices as notice}<p>⚠️ {notice}</p>{/each}
          </div>
        {/if}
        {#if searchMessage}<p class="hint">{searchMessage}</p>{/if}
      </section>

      <div class="results-layout">
        <section class="card results-card">
          <div class="card-head">
            <h2>Resultados <span class="badge muted">{results.length} de {totalRaw}</span></h2>
          </div>
          {#if searching}
            <div class="empty">Buscando en la API de Mouser…</div>
          {:else if results.length === 0}
            <div class="empty">Sin resultados. Ajusta los filtros o realiza una búsqueda.</div>
          {:else}
            <div class="results-list">
              {#each results as component (component.provider + ':' + component.mpn)}
                <button class="result-row" class:selected={selected?.mpn === component.mpn && selected?.provider_part_number === component.provider_part_number} onclick={() => selectComponent(component)}>
                  <div class="result-main">
                    <span class={lifecycleClass(component.lifecycle)}>{lifecycleLabel(component.lifecycle)}</span>
                    <strong>{component.mpn}</strong>
                    <small>{component.manufacturer || 'Fabricante desconocido'}</small>
                  </div>
                  <p>{component.description || 'Sin descripción'}</p>
                  <div class="result-meta">
                    <span>Stock: {(component.stock ?? component.stock_text) || 's/d'}</span>
                    <span>{formatPrice(component)}</span>
                    <span>{packageOf(component)}</span>
                    {#if component.datasheet_url}<span class="badge ok">Datasheet</span>{/if}
                    {#if !component.has_symbol}<span class="badge muted">CAD manual</span>{/if}
                  </div>
                </button>
              {/each}
            </div>
          {/if}
        </section>

        <section class="card detail-card">
          {#if !selected}
            <div class="empty">Selecciona un resultado para ver sus detalles, precios y alternativas.</div>
          {:else}
            <div class="card-head">
              <div>
                <h2>{selected.mpn}</h2>
                <p class="subtitle">{selected.manufacturer || 'Fabricante desconocido'} · {selected.provider_label || selected.provider}</p>
              </div>
              <span class={lifecycleClass(selected.lifecycle)}>{lifecycleLabel(selected.lifecycle)}</span>
            </div>
            {#if selected.lifecycle_raw}
              <p class="hint">Estado proveedor: {selected.lifecycle_raw} · {selected.lifecycle_source} {#if selected.lifecycle_verified_at}(verificado {formatDate(selected.lifecycle_verified_at)}){/if}</p>
            {/if}
            {#if selected.lifecycle_notes}<p class="hint">{selected.lifecycle_notes}</p>{/if}
            <p>{selected.description || 'Sin descripción'}</p>
            <dl class="facts">
              <div><dt>Referencia Mouser</dt><dd>{selected.provider_part_number || '—'}</dd></div>
              <div><dt>Encapsulado</dt><dd>{packageOf(selected)}</dd></div>
              <div><dt>Stock</dt><dd>{(selected.stock ?? selected.stock_text) || 'No disponible'}</dd></div>
              <div><dt>Precio</dt><dd>{formatPrice(selected)}</dd></div>
              <div><dt>Plazo de entrega</dt><dd>{selected.lead_time || 'No indicado'}</dd></div>
              <div><dt>Categoría</dt><dd>{selected.category || '—'}</dd></div>
              <div><dt>Recursos</dt><dd>{activeResources.length ? activeResources.join(', ') : 'La API de Mouser no entrega CAD'}</dd></div>
            </dl>
            <div class="actions">
              <button class="primary" onclick={prepareImportFromSelected}>Preparar importación</button>
              {#if selected.datasheet_url}
                <button onclick={importSelectedDatasheetOnly} disabled={!project || datasheetOnlyBusy}>
                  {datasheetOnlyBusy ? 'Importando datasheet…' : 'Importar solo datasheet'}
                </button>
              {/if}
              {#if selected.datasheet_url}<button onclick={() => openExternal(selected?.datasheet_url ?? '')}>Abrir datasheet</button>{/if}
              {#if selected.purchase_url}<button onclick={() => openExternal(selected?.purchase_url ?? '')}>Abrir en Mouser</button>{/if}
              <button onclick={openCse}>Buscar en CSE</button>
            </div>
            {#if selected.price_breaks.length}
              <h3>Escalas de precio</h3>
              <table class="data-table">
                <thead><tr><th>Cantidad</th><th>Precio</th><th>Moneda</th></tr></thead>
                <tbody>
                  {#each selected.price_breaks as pb}
                    <tr>
                      <td>{pb.quantity}</td>
                      <td>{pb.price_text || (pb.price !== null ? pb.price.toFixed(4) : '—')}</td>
                      <td>{pb.currency || '—'}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            {/if}
            {#if Object.keys(selected.attributes).length}
              <details>
                <summary>Atributos técnicos ({Object.keys(selected.attributes).length})</summary>
                <table class="data-table">
                  <tbody>
                    {#each Object.entries(selected.attributes) as [key, value]}
                      <tr><th>{key}</th><td>{value}</td></tr>
                    {/each}
                  </tbody>
                </table>
              </details>
            {/if}
            {#if selected.license_note}<p class="hint">{selected.license_note}</p>{/if}
            <h3>Alternativas</h3>
            {#if selected.suggested_replacements.length}
              <p class="hint">Sugerencias del proveedor: {selected.suggested_replacements.join(', ')}</p>
              <button onclick={loadAlternatives} disabled={alternativesBusy}>
                {alternativesBusy ? 'Verificando alternativas…' : 'Verificar alternativas activas'}
              </button>
            {:else}
              <p class="hint">Mouser no ofreció referencias alternativas para este componente.</p>
            {/if}
            {#if selected.alternatives.length}
              <div class="alternatives">
                {#each selected.alternatives as alt}
                  <article class="alternative">
                    <div class="card-head">
                      <strong>{alt.mpn}</strong>
                      <span class={lifecycleClass(alt.lifecycle)}>{lifecycleLabel(alt.lifecycle)}</span>
                    </div>
                    <p>{alt.manufacturer || 'Fabricante desconocido'} · Stock {alt.stock ?? 's/d'} · {alt.price_text || 'precio s/d'}</p>
                    <ul>
                      {#each alt.differences as diff}<li>{diff}</li>{/each}
                    </ul>
                    <p class="hint">{alt.compatibility_note}</p>
                    <p class="hint">Fuente: {alt.source} · verificado: {formatDate(alt.verified_at)}</p>
                  </article>
                {/each}
              </div>
            {/if}
            <p class="hint">Pinout y datos mecánicos completos: consulta el datasheet oficial. KiparThub no inventa pinouts ni modelos oficiales.</p>
          {/if}
        </section>
      </div>
    {:else if tab === 'cse'}
      <section class="card search-panel">
        <div class="card-head">
          <div>
            <h2>Component Search Engine (SamacSys)</h2>
            <p class="hint">Búsqueda en el catálogo público y descarga del ZIP KiCad con tu cuenta CSE usando el mismo flujo del Library Loader oficial.</p>
          </div>
          {#if config?.cse_configured}
            <span class="badge ok">Cuenta: {config.cse_email}</span>
          {:else}
            <button onclick={() => (tab = 'config')}>Configurar cuenta CSE…</button>
          {/if}
        </div>
        <div class="row">
          <input type="text" bind:value={cseQuery} placeholder="2N7002P, NE555P, STM32F103…" aria-label="Buscar en Component Search Engine" onkeydown={(e) => { if (e.key === 'Enter') void runCseSearch(); }} />
          {#if cseSearching}
            <button class="primary" disabled>Buscando…</button>
          {:else}
            <button class="primary" onclick={runCseSearch}>Buscar en CSE</button>
          {/if}
        </div>
        <div class="actions">
          <button onclick={openCse}>Abrir web oficial</button>
          {#if !config?.cse_configured}
            <span class="hint inline">La búsqueda es pública; para descargar el ZIP KiCad configura tu cuenta en Configuración.</span>
          {/if}
        </div>
      </section>

      <div class="results-layout">
        <section class="card results-card">
          <div class="card-head">
            <h2>Resultados CSE <span class="badge muted">{cseResults.length}</span></h2>
          </div>
          {#if cseResults.length === 0}
            <div class="empty">Busca una referencia o palabra clave en Component Search Engine.</div>
          {:else}
            <div class="results-list">
              {#each cseResults as part (part.part_id)}
                <button class="result-row" class:selected={cseSelected?.part_id === part.part_id} onclick={() => (cseSelected = { ...part })}>
                  <div class="result-main">
                    <strong>{part.mpn || '(sin MPN)'}</strong>
                    <small>{part.manufacturer || 'Fabricante desconocido'}</small>
                  </div>
                  <p>{part.description || 'Sin descripción'}</p>
                  <div class="result-meta">
                    <span>PartID: {part.part_id}</span>
                    {#if part.package}<span>{part.package}</span>{/if}
                    {#if part.has_3d_model}<span class="badge ok">3D</span>{/if}
                    {#if part.datasheet_url}<span class="badge ok">Datasheet</span>{/if}
                  </div>
                </button>
              {/each}
            </div>
          {/if}
        </section>

        <section class="card detail-card">
          {#if !cseSelected}
            <div class="empty">Selecciona un resultado CSE para descargar su ZIP KiCad e importarlo al proyecto.</div>
          {:else}
            <div class="card-head">
              <div>
                <h2>{cseSelected.mpn || '(sin MPN)'}</h2>
                <p class="subtitle">{cseSelected.manufacturer || 'Fabricante desconocido'} · Component Search Engine</p>
              </div>
              <span class="badge muted">PartID {cseSelected.part_id}</span>
            </div>
            <p>{cseSelected.description || 'Sin descripción'}</p>
            <dl class="facts">
              <div><dt>Referencia</dt><dd>{cseSelected.mpn || '—'}</dd></div>
              <div><dt>Fabricante</dt><dd>{cseSelected.manufacturer || '—'}</dd></div>
              <div><dt>Encapsulado</dt><dd>{cseSelected.package || '—'}</dd></div>
              <div><dt>Pines</dt><dd>{cseSelected.pin_count ?? '—'}</dd></div>
              <div><dt>Modelo 3D</dt><dd>{cseSelected.has_3d_model ? 'Disponible' : 'No indicado'}</dd></div>
              <div><dt>Stock / calidad</dt><dd>{cseSelected.stock ?? 's/d'} · {cseSelected.quality ?? 's/d'}</dd></div>
            </dl>
            {#if !project}
              <div class="notice warn">Abre un proyecto KiCad en Inicio antes de descargar e importar.</div>
            {/if}
            {#if !config?.cse_configured}
              <div class="notice warn">Configura tu cuenta de Component Search Engine en Configuración para descargar el ZIP KiCad autenticado.</div>
            {/if}
            <div class="actions">
              {#if cseDownloading === cseSelected.part_id}
                <button class="primary" disabled>Descargando ZIP KiCad…</button>
              {:else}
                <button class="primary" onclick={() => cseSelected && downloadCseAndPrepare(cseSelected)} disabled={!project || !config?.cse_configured}>Descargar ZIP KiCad e importar</button>
              {/if}
              {#if cseSelected.datasheet_url}<button onclick={() => openExternal(cseSelected?.datasheet_url ?? '')}>Abrir datasheet</button>{/if}
              <button onclick={() => openExternal(cseSelected?.source_url ?? '')}>Abrir ficha CSE</button>
              {#if cseSelected.ecad_url}<button onclick={() => openExternal(cseSelected?.ecad_url ?? '')}>Abrir modelo CSE</button>{/if}
            </div>
            <p class="hint">
              La descarga se hace con tu cuenta CSE mediante HTTP Basic sobre el endpoint KiCad del Library Loader.
              El ZIP se valida con las mismas reglas de seguridad que la importación manual y las huellas KiCad 5
              se convierten automáticamente a formato actual.
            </p>
          {/if}
        </section>
      </div>
    {:else if tab === 'farnell'}
      <section class="card search-panel">
        <div class="card-head">
          <div>
            <h2>Farnell / Newark / element14 (API v1.5)</h2>
            <p class="hint">
              Búsqueda en la Product Search API v1.5 de Element14 usando el proveedor Farnell configurado
              en Proveedores. Devuelve precios, stock, datasheet y estado comercial; la API no entrega CAD.
            </p>
          </div>
          {#if farnellProvider && farnellProvider.enabled && farnellProvider.has_api_key}
            <span class="badge ok">Farnell · {farnellProvider.username || 'es.farnell.com'}</span>
          {:else}
            <button onclick={() => (tab = 'providers')}>Configurar Farnell…</button>
          {/if}
        </div>
        <div class="row">
          <input
            type="text"
            bind:value={farnellQuery}
            placeholder="2N7002P, NE555P, LM358…"
            aria-label="Buscar en Farnell"
            onkeydown={(e) => { if (e.key === 'Enter') void runFarnellSearch(); }}
          />
          {#if farnellSearching}
            <button class="primary" disabled>Buscando…</button>
          {:else}
            <button class="primary" onclick={runFarnellSearch}>Buscar en Farnell</button>
          {/if}
        </div>
        {#if !farnellProvider}
          <div class="notice warn">No hay proveedor Farnell configurado. Añádelo en Proveedores.</div>
        {:else if !farnellProvider.has_api_key}
          <div class="notice warn">Configura la API Key de Farnell en Proveedores para buscar.</div>
        {:else if !farnellProvider.enabled}
          <div class="notice warn">El proveedor Farnell está deshabilitado en Proveedores.</div>
        {/if}
        <div class="actions">
          <span class="hint inline">API: <code>api.element14.com/catalog/products?versionNumber=1.5</code> · Tienda: <code>{farnellProvider?.username || 'es.farnell.com'}</code></span>
        </div>
      </section>

      <div class="results-layout">
        <section class="card results-card">
          <div class="card-head">
            <h2>Resultados Farnell <span class="badge muted">{farnellResults.length}</span></h2>
          </div>
          {#if farnellResults.length === 0}
            <div class="empty">Busca una referencia o palabra clave en Farnell / Element14.</div>
          {:else}
            <div class="results-list">
              {#each farnellResults as result}
                <button
                  class="result-row"
                  class:selected={farnellSelected !== null && providerResultKey(farnellSelected) === providerResultKey(result)}
                  onclick={() => { farnellSelected = result; farnellImportMessage = ''; }}
                >
                  <div class="result-main">
                    <strong>{result.mpn || '(sin MPN)'}</strong>
                    <small>{result.manufacturer || 'Fabricante desconocido'}</small>
                  </div>
                  <p>{result.description || 'Sin descripción'}</p>
                  <div class="result-meta">
                    {#if result.sku}<span>SKU: {result.sku}</span>{/if}
                    {#if result.unit_price !== null}<span>{result.unit_price} {result.currency}</span>{/if}
                    {#if result.stock !== null}<span>Stock: {result.stock}</span>{/if}
                    <span class:badge={true} class:ok={result.available} class:muted={!result.available}>{result.available ? 'Disponible' : 'No disponible'}</span>
                    {#if result.has_datasheet}<span class="badge ok">Datasheet</span>{/if}
                  </div>
                </button>
              {/each}
            </div>
          {/if}
        </section>

        <section class="card detail-card">
          {#if !farnellSelected}
            <div class="empty">Selecciona un resultado Farnell para ver sus detalles e importarlo al proyecto.</div>
          {:else}
            <div class="card-head">
              <div>
                <h2>{farnellSelected.mpn || '(sin MPN)'}</h2>
                <p class="subtitle">{farnellSelected.manufacturer || 'Fabricante desconocido'} · Farnell / Element14</p>
              </div>
              <span class="badge muted">{farnellSelected.sku || 'sin SKU'}</span>
            </div>
            <p>{farnellSelected.description || 'Sin descripción'}</p>
            <dl class="facts">
              <div><dt>Referencia</dt><dd>{farnellSelected.mpn || '—'}</dd></div>
              <div><dt>Fabricante</dt><dd>{farnellSelected.manufacturer || '—'}</dd></div>
              <div><dt>SKU Farnell</dt><dd>{farnellSelected.sku || '—'}</dd></div>
              <div><dt>Precio</dt><dd>{farnellSelected.unit_price !== null ? `${farnellSelected.unit_price} ${farnellSelected.currency}`.trim() : (farnellSelected.price_text || '—')}</dd></div>
              <div><dt>Stock</dt><dd>{farnellSelected.stock ?? 's/d'}</dd></div>
              <div><dt>Disponibilidad</dt><dd>{farnellSelected.available ? 'Disponible' : 'No disponible'}</dd></div>
              <div><dt>Estado comercial</dt><dd>{farnellSelected.lifecycle_label || '—'}</dd></div>
              <div><dt>Datasheet</dt><dd>{farnellSelected.has_datasheet ? 'Disponible' : 'No indicado'}</dd></div>
            </dl>
            {#if !project}
              <div class="notice warn">Abre un proyecto KiCad en Inicio antes de importar desde Farnell.</div>
            {/if}
            {#if farnellImportMessage}
              <div class="notice">{farnellImportMessage}</div>
            {/if}
            <div class="actions">
              <label><input type="checkbox" bind:checked={farnellAllowUnadvised} disabled={farnellImporting} /> Permitir estados desaconsejados</label>
            </div>
            <div class="actions">
              {#if farnellImporting}
                <button class="primary" disabled>Importando…</button>
              {:else}
                <button class="primary" onclick={() => farnellSelected && importFarnellResult(farnellSelected)} disabled={!project}>Importar al proyecto</button>
              {/if}
              {#if farnellSelected.datasheet_url}
                <button onclick={() => openExternal(farnellSelected?.datasheet_url ?? '')}>Abrir datasheet</button>
              {/if}
              {#if farnellSelected.product_url || farnellSelected.source_url}
                <button onclick={() => openExternal(farnellSelected?.product_url || farnellSelected?.source_url || '')}>Abrir ficha Farnell</button>
              {/if}
            </div>
            <p class="hint">
              Se importan metadatos y, si está disponible, el datasheet descargado desde Farnell.
              La API v1.5 no proporciona símbolos, huellas ni modelos 3D.
            </p>
          {/if}
        </section>
      </div>
    {:else if tab === 'importar'}
      <section class="card">
        <div class="card-head">
          <h2>Importar al proyecto KiCad</h2>
          {#if project}<span class="badge ok">Destino: {project.name}</span>{:else}<span class="badge warn">Sin proyecto seleccionado</span>{/if}
        </div>
        {#if !project}
          <div class="empty">
            Abre un proyecto KiCad desde Inicio antes de importar. Se crearán copias <code>.kiparthub.bak</code>
            y se mostrará una vista previa antes de escribir.
          </div>
        {:else}
          {#if importComponentData}
            <div class="component-source">
              <div>
                <strong>Desde {importComponentData.provider_label || importComponentData.provider || 'proveedor'}: {importComponentData.mpn}</strong>
                <p>{importComponentData.manufacturer} · {lifecycleLabel(importComponentData.lifecycle)}</p>
                <p class="hint">{importComponentData.description}</p>
              </div>
              <div class="actions">
                <button onclick={() => { importComponentData = null; importReport = null; }}>Cambiar a importación manual</button>
              </div>
            </div>
          {:else}
            <div class="form-grid">
              <label class="field"><span>MPN / referencia</span><input type="text" bind:value={importMpn} placeholder="NE555P" /></label>
              <label class="field"><span>Fabricante</span><input type="text" bind:value={importManufacturer} placeholder="Texas Instruments" /></label>
              <label class="field wide"><span>Descripción</span><input type="text" bind:value={importDescription} placeholder="Temporizador…" /></label>
              <label class="field wide"><span>URL del datasheet (opcional)</span><input type="text" bind:value={importDatasheetUrl} placeholder="https://…" /></label>
            </div>
          {/if}

          <h3>Archivos CAD</h3>
          <p class="hint">Acepta ZIP de CSE/SamacSys o archivos sueltos: <code>.kicad_sym</code>, <code>.kicad_mod</code>, <code>.step/.stp/.wrl</code>, <code>.pdf</code>. Se valida el ZIP contra path traversal, enlaces simbólicos, límites de tamaño y zip bombs.</p>
          <div class="actions">
            <button class="primary" onclick={chooseCad}>Adjuntar ZIP/archivos CAD…</button>
            {#if importPaths.length}<button onclick={() => { importPaths = []; importBundle = null; importReport = null; }}>Quitar archivos</button>{/if}
          </div>
          {#if importPaths.length}
            <ul class="file-list">
              {#each importPaths as p, i}
                <li>
                  <span>{p}</span>
                  <button class="small-btn" onclick={() => removeCadPath(i)} aria-label="Quitar archivo">✕</button>
                </li>
              {/each}
            </ul>
          {/if}
          {#if importBundle}
            <div class="bundle-grid">
              <span class:badge={true} class:ok={importBundle.has_symbol} class:muted={!importBundle.has_symbol}>Símbolo: {importBundle.has_symbol ? (importBundle.symbol_name || 'sí') : 'no'}</span>
              <span class:badge={true} class:ok={importBundle.has_footprint} class:muted={!importBundle.has_footprint}>Huella: {importBundle.has_footprint ? (importBundle.footprint_name || 'sí') : 'no'}</span>
              <span class:badge={true} class:ok={importBundle.has_3d_model} class:muted={!importBundle.has_3d_model}>Modelo 3D: {importBundle.has_3d_model ? importBundle.model_filename : 'no'}</span>
              <span class:badge={true} class:ok={importBundle.has_datasheet} class:muted={!importBundle.has_datasheet}>Datasheet: {importBundle.has_datasheet ? (importBundle.datasheet_filename || 'sí') : 'no'}</span>
              {#if importBundle.license_restricted}<span class="badge danger">Licencia restrictiva</span>{/if}
            </div>
            {#if importBundle.license_note}<p class="hint">Licencia: {importBundle.license_note}</p>{/if}
            {#if importBundle.warnings.length}
              <ul class="warnings">
                {#each importBundle.warnings as warning}<li>⚠️ {warning}</li>{/each}
              </ul>
            {/if}
          {/if}
          {#if cadPreview && (cadPreview.pads.length > 0 || cadPreview.pins.length > 0)}
            <div class="cad-preview">
              {#if cadPreview.pads.length > 0 && cadGeometry}
                <div class="preview-box">
                  <h4>Vista previa de huella: {cadPreview.footprint_name || 'sin nombre'} ({cadPreview.pads.length} pads)</h4>
                  <svg viewBox="0 0 300 200" role="img" aria-label="Vista previa de pads de la huella">
                    <rect x="0" y="0" width="300" height="200" rx="8" class="preview-bg" />
                    {#each cadGeometry.rects as pad (pad.number + ':' + pad.x + ':' + pad.y)}
                      <g transform={`rotate(${pad.angle} ${pad.labelX} ${pad.labelY - 3})`}>
                        <rect x={pad.x} y={pad.y} width={pad.width} height={pad.height} rx="1.5" class="preview-pad" />
                        <text x={pad.labelX} y={pad.labelY} text-anchor="middle" class="preview-label">{pad.number}</text>
                      </g>
                    {/each}
                  </svg>
                </div>
              {/if}
              {#if cadPreview.pins.length > 0}
                <div class="preview-box">
                  <h4>Símbolo: {cadPreview.symbol_name || 'sin nombre'} ({cadPreview.pins.length} pines)</h4>
                  <div class="pin-list">
                    {#each cadPreview.pins as pin}
                      <span class="pin-chip"><strong>{pin.number}</strong> {pin.name}</span>
                    {/each}
                  </div>
                  <p class="hint">Vista informativa basada en los pines declarados en el archivo; no sustituye al símbolo en KiCad.</p>
                </div>
              {/if}
            </div>
          {/if}

          <div class="options-row">
            <strong>Recursos que se importarán:</strong>
            <button class="small-btn" onclick={() => selectImportResources('all')} disabled={importBusy}>Todo</button>
            <button class="small-btn" onclick={() => selectImportResources('datasheet')} disabled={importBusy}>Solo datasheet</button>
            <button class="small-btn" onclick={() => selectImportResources('cad')} disabled={importBusy}>Solo CAD</button>
            <button class="small-btn" onclick={() => selectImportResources('none')} disabled={importBusy}>Ninguno</button>
          </div>
          <div class="filters resource-selection">
            <label><input type="checkbox" bind:checked={importResources.datasheet} disabled={importBusy} /> Datasheet</label>
            <label><input type="checkbox" bind:checked={importResources.symbol} disabled={importBusy} /> Símbolo</label>
            <label><input type="checkbox" bind:checked={importResources.footprint} disabled={importBusy} /> Huella</label>
            <label><input type="checkbox" bind:checked={importResources.model3d} disabled={importBusy} /> Modelo 3D</label>
          </div>
          <p class="hint">Al actualizar, los recursos desmarcados se conservan. CSE entrega el ZIP oficial completo, pero KiparThub solo importa los tipos marcados; otros proveedores suelen ofrecer solo datasheet.</p>
          <div class="options-row">
            {#if confirmationNeeded === 'licencia' || allowRestrictedLicense}
              <label class="confirm"><input type="checkbox" bind:checked={allowRestrictedLicense} /> Confirmo revisar la licencia restrictiva y continuar</label>
            {/if}
            {#if confirmationNeeded === 'ciclo' || allowUnadvised}
              <label class="confirm"><input type="checkbox" bind:checked={allowUnadvised} /> Confirmo importar un componente desaconsejado (NRND/EOL/LTB/obsoleto)</label>
            {/if}
          </div>

          <div class="actions">
            <button onclick={previewImport} disabled={importBusy}>Actualizar vista previa</button>
            <button class="primary" onclick={commitImport} disabled={!importIsReady || importBusy}>Importar al proyecto</button>
          </div>

          {#if confirmationNeeded === 'licencia'}
            <div class="notice warn">El paquete incluye una licencia restrictiva. Marca la confirmación de licencia antes de importar.</div>
          {/if}
          {#if confirmationNeeded === 'ciclo'}
            <div class="notice danger">El estado comercial requiere confirmación explícita antes de importar.</div>
          {/if}

          {#if importReport}
            <div class="report">
              <h3>{importReport.dry_run ? 'Vista previa (sin cambios en disco)' : 'Importación completada'}</h3>
              {#if importReport.updated_existing}
                <p class="hint">El componente ya existía: se actualizará sin duplicar entradas.</p>
              {/if}
              {#if reportConflicts(importReport).length}
                <h4>Conflictos detectados</h4>
                <ul class="warnings">
                  {#each reportConflicts(importReport) as conflict}<li>⚠️ {conflict}</li>{/each}
                </ul>
              {/if}
              <div class="bundle-grid">
                <span class:badge={true} class:ok={importReport.symbol_imported} class:muted={!importReport.symbol_imported}>Símbolo</span>
                <span class:badge={true} class:ok={importReport.footprint_imported} class:muted={!importReport.footprint_imported}>Huella</span>
                <span class:badge={true} class:ok={importReport.model_imported} class:muted={!importReport.model_imported}>Modelo 3D</span>
                <span class:badge={true} class:ok={importReport.datasheet_imported} class:muted={!importReport.datasheet_imported}>Datasheet</span>
              </div>
              {#if importReport.created_files.length}
                <h4>Archivos a crear</h4>
                <ul class="file-list plain">{#each importReport.created_files as f}<li>{f}</li>{/each}</ul>
              {/if}
              {#if importReport.modified_files.length}
                <h4>Archivos a modificar</h4>
                <ul class="file-list plain">{#each importReport.modified_files as f}<li>{f}</li>{/each}</ul>
              {/if}
              {#if importReport.backups.length}
                <h4>Copias de seguridad</h4>
                <ul class="file-list plain">{#each importReport.backups as f}<li>{f}</li>{/each}</ul>
              {/if}
              {#if importReport.model_checks.length}
                <h4>Comprobaciones del modelo 3D y pines</h4>
                <ul class="checks">
                  {#each importReport.model_checks as check}<li class:ok={check.startsWith('OK')} class:warn={check.startsWith('AVISO')}>{check}</li>{/each}
                </ul>
              {/if}
              {#if importReport.warnings.length}
                <h4>Advertencias</h4>
                <ul class="warnings">
                  {#each importReport.warnings as warning}<li>⚠️ {warning}</li>{/each}
                </ul>
              {/if}
              {#if importReport.datasheet_local}
                <p class="hint">Datasheet local: <code>{importReport.datasheet_local}</code></p>
              {/if}
            </div>
          {/if}
        {/if}
      </section>
    {:else if tab === 'bom'}
      <section class="card">
        <div class="card-head">
          <div>
            <h2>Lista de materiales (BOM)</h2>
            <p class="hint">Se genera leyendo los componentes del esquemático KiCad, agrupa referencias equivalentes y calcula cantidades. Puedes editar las filas y guardar el CSV en tu proyecto.</p>
          </div>
          {#if project}<span class="badge ok">Proyecto: {project.name}</span>{:else}<span class="badge warn">Sin proyecto</span>{/if}
        </div>
        {#if !project}
          <div class="empty">Abre un proyecto KiCad en Inicio para generar o editar su BOM.</div>
        {:else}
          <div class="form-grid">
            <label class="field wide">
              <span>Esquemático .kicad_sch</span>
              <div class="row">
                <input type="text" bind:value={bomSchematicInput} placeholder="Se detecta automáticamente si lo dejas vacío" />
                <button onclick={chooseSchematicAndGenerate} disabled={bomBusy}>Elegir y generar…</button>
              </div>
            </label>
            <label class="field wide">
              <span>Archivo CSV de salida</span>
              <div class="row">
                <input type="text" bind:value={bomOutputPath} placeholder={`${project.path}/BOM.csv`} />
                <button onclick={chooseBomOutput} disabled={bomBusy}>Elegir destino…</button>
              </div>
            </label>
          </div>
          <div class="actions">
            <button class="primary" onclick={generateBom} disabled={bomBusy}>{bomBusy ? 'Procesando…' : 'Generar BOM desde esquemático'}</button>
            <button onclick={loadBomCsv} disabled={bomBusy}>Cargar CSV…</button>
            <button onclick={saveBomCsv} disabled={bomBusy || bomRows.length === 0}>Guardar BOM CSV</button>
            <button onclick={lookupMouserBom} disabled={bomBusy || bomRows.length === 0}>
              {bomBusy ? 'Consultando…' : 'Consultar Mouser (precio/stock/URL)'}
            </button>
            <button onclick={importBomComponents} disabled={bomBusy || bomRows.length === 0 || !project} title="Busca en Component Search Engine y añade solo los componentes que aún no están en el proyecto">
              {bomBusy ? 'Procesando…' : 'Añadir al proyecto los que falten (CSE)'}
            </button>
            <button onclick={totalizeBom} disabled={bomBusy || bomRows.length === 0}>Totalizar</button>
            <button onclick={addBomRow} disabled={bomBusy}>Añadir fila</button>
            {#if bomDirty}<span class="badge warn">Cambios sin guardar</span>{/if}
          </div>
          {#if bomSchematic}<p class="hint">Origen: <code>{bomSchematic}</code></p>{/if}
          {#if bomWarnings.length}
            <ul class="warnings">
              {#each bomWarnings as warning}<li>⚠️ {warning}</li>{/each}
            </ul>
          {/if}
          {#if bomRows.length === 0}
            <div class="empty">Pulsa «Generar BOM desde esquemático» para leer los componentes o «Cargar CSV…» para editar una BOM existente.</div>
          {:else}
            <div class="bom-table-wrap">
              <table class="data-table bom-table">
                <thead>
                  <tr>
                    <th>Referencias</th>
                    <th>Cantidad</th>
                    <th>Valor</th>
                    <th>Footprint</th>
                    <th>Fabricante</th>
                    <th>MPN</th>
                    <th>Precio unit.</th>
                    <th>Moneda</th>
                    <th>Total</th>
                    <th>Proveedor disponible</th>
                    <th>Stock proveedor</th>
                    <th>SKU proveedor</th>
                    <th>Estado proveedor</th>
                    <th>URL proveedor</th>
                    <th>Descripción</th>
                    <th>Datasheet</th>
                    <th>Proveedor</th>
                    <th></th>
                  </tr>
                </thead>
                <tbody>
                  {#each bomRows as row, i (i)}
                    <tr>
                      <td><input type="text" bind:value={row.references} oninput={markBomDirty} aria-label={`Referencias fila ${i + 1}`} /></td>
                      <td><input type="number" min="0" bind:value={row.quantity} oninput={markBomDirty} aria-label={`Cantidad fila ${i + 1}`} /></td>
                      <td><input type="text" bind:value={row.value} oninput={markBomDirty} aria-label={`Valor fila ${i + 1}`} /></td>
                      <td><input type="text" bind:value={row.footprint} oninput={markBomDirty} aria-label={`Footprint fila ${i + 1}`} /></td>
                      <td><input type="text" bind:value={row.manufacturer} oninput={markBomDirty} aria-label={`Fabricante fila ${i + 1}`} /></td>
                      <td><input type="text" bind:value={row.mpn} oninput={markBomDirty} aria-label={`MPN fila ${i + 1}`} /></td>
                      <td><input type="number" min="0" step="0.0001" bind:value={row.unit_price} oninput={markBomDirty} aria-label={`Precio unitario fila ${i + 1}`} /></td>
                      <td><input type="text" bind:value={row.currency} oninput={markBomDirty} aria-label={`Moneda fila ${i + 1}`} /></td>
                      <td class="bom-total-cell">{formatAmount(rowTotal(row))}</td>
                      <td>
                        {#if row.supplier_status}
                          <span class:badge={true} class:ok={row.supplier_available} class:warn={!row.supplier_available}>
                            {row.supplier_available ? 'Disponible' : 'No disponible'}
                          </span>
                        {:else}
                          <span class="hint">Sin consultar</span>
                        {/if}
                      </td>
                      <td class="bom-total-cell">{row.supplier_stock ?? '—'}</td>
                      <td><input type="text" bind:value={row.supplier_sku} oninput={markBomDirty} aria-label={`SKU proveedor fila ${i + 1}`} /></td>
                      <td class="bom-status-cell">{row.supplier_status || '—'}</td>
                      <td>
                        <div class="row">
                          <input type="text" bind:value={row.supplier_url} oninput={markBomDirty} aria-label={`URL proveedor fila ${i + 1}`} />
                          {#if row.supplier_url}
                            <button class="small-btn" onclick={() => openExternal(row.supplier_url)} title="Abrir URL del proveedor" aria-label="Abrir en Mouser">↗</button>
                          {/if}
                        </div>
                      </td>
                      <td><input type="text" bind:value={row.description} oninput={markBomDirty} aria-label={`Descripción fila ${i + 1}`} /></td>
                      <td><input type="text" bind:value={row.datasheet} oninput={markBomDirty} aria-label={`Datasheet fila ${i + 1}`} /></td>
                      <td><input type="text" bind:value={row.supplier} oninput={markBomDirty} aria-label={`Proveedor fila ${i + 1}`} /></td>
                      <td><button class="small-btn danger" onclick={() => removeBomRow(i)} title="Eliminar fila" aria-label={`Eliminar fila ${i + 1}`}>✕</button></td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
            <div class="bom-total-box">
              <div class="bom-total-head">
                <div>
                  <h3>Total de componentes</h3>
                  <p class="hint">{bomRows.length} línea(s) · {bomTotal} componente(s)</p>
                </div>
                <button class="primary" onclick={totalizeBom} disabled={bomBusy}>Totalizar</button>
              </div>
              {#if bomTotalsStale}
                <div class="notice warn">Hay cambios en precio o cantidad sin totalizar. Pulsa «Totalizar» para actualizar el total.</div>
              {/if}
              <div class="bom-total-values">
                {#if bomTotalsized.length === 0}
                  <span class="hint">Sin importes: edita precio unitario y pulsa «Totalizar».</span>
                {:else}
                  {#each bomTotalsized as item}
                    <div class="bom-total-value">
                      <span>Total {item.currency === '—' ? 'sin moneda' : item.currency}</span>
                      <strong>{formatAmount(item.total)} {item.currency === '—' ? '' : item.currency}</strong>
                    </div>
                  {/each}
                {/if}
              </div>
            </div>
            <div class="bom-summary">
              <span class="hint">El total por línea es Cantidad × Precio unitario; el cuadro superior suma todos los componentes por moneda.</span>
            </div>
            <p class="hint">El precio unitario se toma de la escala de Mouser correspondiente a la cantidad; puedes editarlo a mano. La edición solo modifica la BOM/CSV, no el esquemático ni la placa.</p>
            <p class="hint">«Añadir al proyecto los que falten» lee los MPN/valores de la BOM, omite los que ya existen en el proyecto y descarga/importa los demás desde Component Search Engine usando tu cuenta CSE.</p>
          {/if}
          {#if bomImportSummary}
            <div class="report">
              <h3>Componentes añadidos al proyecto desde el esquemático</h3>
              <div class="badges">
                <span class="badge ok">Importados: {bomImportSummary.imported}</span>
                <span class="badge muted">Ya existían: {bomImportSummary.already_present}</span>
                <span class="badge warn">Sin coincidencia: {bomImportSummary.not_found}</span>
                {#if bomImportSummary.skipped > 0}<span class="badge muted">Omitidos: {bomImportSummary.skipped}</span>{/if}
                {#if bomImportSummary.failed > 0}<span class="badge danger">Errores: {bomImportSummary.failed}</span>{/if}
              </div>
              {#if bomImportSummary.results.length}
                <table class="data-table">
                  <thead><tr><th>Referencias</th><th>MPN</th><th>Estado</th><th>PartID</th><th>Detalle</th></tr></thead>
                  <tbody>
                    {#each bomImportSummary.results as item}
                      <tr>
                        <td>{item.references || '—'}</td>
                        <td>{item.mpn || '—'}</td>
                        <td>{item.status}</td>
                        <td>{item.part_id || '—'}</td>
                        <td>{item.message}</td>
                      </tr>
                    {/each}
                  </tbody>
                </table>
              {/if}
              {#if bomImportSummary.warnings.length}
                <ul class="warnings">
                  {#each bomImportSummary.warnings as warning}<li>⚠️ {warning}</li>{/each}
                </ul>
              {/if}
            </div>
          {/if}
        {/if}
      </section>
    {:else if tab === 'providers'}
      <section class="card">
        <div class="card-head">
          <div>
            <h2>Proveedores de componentes</h2>
            <p class="hint">Los proveedores se guardan en SQLite; la contraseña y la API key se almacenan cifradas (AES-256-GCM) con una clave maestra en el gestor de credenciales del sistema o archivo 0600. Nunca se muestran al editar.</p>
          </div>
          <button onclick={resetProviderForm} disabled={providerBusy}>Nuevo proveedor</button>
        </div>
        <div class="form-grid">
          <label class="field">
            <span>Nombre *</span>
            <input type="text" bind:value={providerForm.name} placeholder="Mouser / DigiKey / Farnell / CSE / Mi proveedor" />
          </label>
          <label class="field">
            <span>Tipo *</span>
            <select value={providerForm.kind} onchange={(e) => setProviderKind(e.currentTarget.value)}>
              <option value="mouser">Mouser API</option>
              <option value="cse">Component Search Engine (CSE)</option>
              <option value="digikey">DigiKey (Product Information V4)</option>
              <option value="farnell">Farnell / Element14 (API v1.5)</option>
              <option value="generic">Genérico (URL + JSON)</option>
            </select>
          </label>
          <label class="field wide">
            <span>URL * {providerForm.kind === 'generic' ? '(puede usar {query}, {api_key}, {username}, {email})' : ''}</span>
            <input type="text" bind:value={providerForm.url} placeholder={providerForm.kind === 'farnell' ? 'https://api.element14.com' : 'https://api.digikey.com'} />
          </label>
          <label class="field">
            <span>{providerForm.kind === 'digikey' ? 'Usuario / Client ID' : providerForm.kind === 'farnell' ? 'Usuario / Tienda (storeInfo.id)' : 'Usuario (username)'}</span>
            <input type="text" bind:value={providerForm.username} placeholder={providerForm.kind === 'digikey' ? 'Client ID de DigiKey' : providerForm.kind === 'farnell' ? 'es.farnell.com / uk.farnell.com / www.newark.com' : 'usuario'} autocomplete="username" />
          </label>
          <label class="field">
            <span>Email</span>
            <input type="text" bind:value={providerForm.email} placeholder="usuario@example.com" />
          </label>
          <label class="field">
            <span>{providerForm.kind === 'digikey' ? 'Contraseña / Client Secret' : providerForm.kind === 'farnell' ? 'Contraseña (respaldo de API Key)' : 'Contraseña'}</span>
            <input type="password" bind:value={providerForm.password} placeholder={providerForm.id ? 'Dejar en blanco para conservar la actual' : (providerForm.kind === 'digikey' ? 'Client Secret' : providerForm.kind === 'farnell' ? 'Opcional si usas API Key' : 'Contraseña')} autocomplete="new-password" />
          </label>
          <label class="field">
            <span>{providerForm.kind === 'digikey' ? 'API Key (respaldo de Client Secret)' : providerForm.kind === 'farnell' ? 'API Key (callInfo.apiKey)' : 'API Key'}</span>
            <input type="password" bind:value={providerForm.api_key} placeholder={providerForm.id ? 'Dejar en blanco para conservar la actual' : providerForm.kind === 'farnell' ? 'API Key de Element14' : 'API key'} autocomplete="off" />
          </label>
        </div>
        {#if providerForm.kind === 'digikey'}
          <p class="hint">DigiKey Product Information V4 usa OAuth2 (<code>client_credentials</code>): guarda el <strong>Client ID</strong> en Usuario y el <strong>Client Secret</strong> en Contraseña (si Contraseña está vacía se usa API Key). URL por defecto: <code>https://api.digikey.com</code>.</p>
        {/if}
        {#if providerForm.kind === 'farnell'}
          <p class="hint">Farnell / Element14 Product Search API <code>v1.5</code>: guarda la <strong>API Key</strong> en API Key (o en Contraseña como respaldo) y el <strong>storeInfo.id</strong> en Usuario (por defecto <code>es.farnell.com</code>; también <code>uk.farnell.com</code>, <code>www.newark.com</code>, etc.). URL base: <code>https://api.element14.com</code>. Devuelve precio, stock y datasheet; no entrega símbolos, huellas ni modelos 3D.</p>
        {/if}
        <div class="filters">
          <label><input type="checkbox" bind:checked={providerForm.enabled} /> Habilitado</label>
          <label><input type="checkbox" bind:checked={providerForm.supports_datasheet} /> Datasheet</label>
          <label><input type="checkbox" bind:checked={providerForm.supports_footprint} /> Huellas</label>
          <label><input type="checkbox" bind:checked={providerForm.supports_3d} /> Modelo 3D</label>
          <label><input type="checkbox" bind:checked={providerForm.supports_pinout} /> Pinout</label>
        </div>
        <div class="actions">
          <button class="primary" onclick={saveProviderForm} disabled={providerBusy}>{providerForm.id ? 'Guardar cambios' : 'Añadir proveedor'}</button>
          {#if providerForm.id}<button onclick={resetProviderForm} disabled={providerBusy}>Cancelar edición</button>{/if}
        </div>
        {#if providers.length === 0}
          <div class="empty">No hay proveedores configurados.</div>
        {:else}
          <table class="data-table">
            <thead><tr><th>Nombre</th><th>Tipo</th><th>URL</th><th>Credenciales</th><th>Capacidades</th><th>Estado</th><th></th></tr></thead>
            <tbody>
              {#each providers as provider (provider.id)}
                <tr>
                  <td><strong>{provider.name}</strong></td>
                  <td>{providerKindLabel(provider.kind)}</td>
                  <td class="path-cell">{provider.url}</td>
                  <td>
                    {#if provider.has_api_key}<span class="badge ok">API key</span>{/if}
                    {#if provider.has_password}<span class="badge ok">Contraseña</span>{/if}
                    {#if !provider.has_api_key && !provider.has_password}<span class="badge muted">Sin secretos</span>{/if}
                  </td>
                  <td>
                    {#if provider.supports_datasheet}<span class="badge muted">Datasheet</span>{/if}
                    {#if provider.supports_footprint}<span class="badge muted">Huella</span>{/if}
                    {#if provider.supports_3d}<span class="badge muted">3D</span>{/if}
                    {#if provider.supports_pinout}<span class="badge muted">Pinout</span>{/if}
                  </td>
                  <td><span class:badge={true} class:ok={provider.enabled} class:muted={!provider.enabled}>{provider.enabled ? 'Habilitado' : 'Deshabilitado'}</span></td>
                  <td>
                    <div class="actions">
                      <button class="small-btn" onclick={() => editProvider(provider)}>Editar</button>
                      <button class="small-btn danger" onclick={() => deleteProvider(provider)}>Eliminar</button>
                    </div>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </section>

      <section class="card">
        <div class="card-head">
          <div>
            <h2>Buscador de componentes y recursos</h2>
            <p class="hint">Busca en un proveedor o en todos. Si existe una BOM en el proyecto (o cargada en la app), se actualiza automáticamente la fila correspondiente con precio, stock, SKU, estado, disponibilidad, URL y datasheet del mejor resultado.</p>
          </div>
        </div>
        <div class="form-grid">
          <label class="field wide">
            <span>Referencia, MPN o palabra clave</span>
            <input type="text" bind:value={providerSearchQuery} placeholder="NE555P, 2N7002P, LM358…" onkeydown={(e) => { if (e.key === 'Enter') void runProviderSearch(); }} />
          </label>
          <label class="field">
            <span>Proveedor</span>
            <select bind:value={providerSearchSelection}>
              <option value="all">Todos los proveedores</option>
              {#each providers as provider (provider.id)}
                <option value={String(provider.id)}>{provider.name}</option>
              {/each}
            </select>
          </label>
        </div>
        <div class="filters">
          <label><input type="checkbox" bind:checked={providerNeedDatasheet} /> Requiere datasheet</label>
          <label><input type="checkbox" bind:checked={providerNeedFootprint} /> Requiere huella</label>
          <label><input type="checkbox" bind:checked={providerNeed3d} /> Requiere modelo 3D</label>
          <label><input type="checkbox" bind:checked={providerNeedPinout} /> Requiere pinout</label>
        </div>
        <div class="actions">
          <button class="primary" onclick={runProviderSearch} disabled={providerSearching}>{providerSearching ? 'Buscando…' : 'Buscar en proveedores'}</button>
          {#if providerBomMessage}<span class="badge ok">{providerBomMessage}</span>{/if}
        </div>
        {#if providerSearchErrors.length}
          <ul class="warnings">
            {#each providerSearchErrors as error}<li>⚠️ {error}</li>{/each}
          </ul>
        {/if}
        {#if providerSearchResults.length === 0}
          <div class="empty">{providerSearching ? 'Consultando proveedores…' : 'Sin resultados todavía. Selecciona un proveedor o «Todos los proveedores» y pulsa Buscar.'}</div>
        {:else}
          <div class="provider-import-bar">
            <div class="options-row">
              <strong>Recursos a importar:</strong>
              <button class="small-btn" onclick={() => selectImportResources('all')} disabled={providerImporting}>Todo</button>
              <button class="small-btn" onclick={() => selectImportResources('datasheet')} disabled={providerImporting}>Solo datasheet</button>
              <button class="small-btn" onclick={() => selectImportResources('cad')} disabled={providerImporting}>Solo CAD</button>
            </div>
            <div class="filters resource-selection">
              <label><input type="checkbox" bind:checked={importResources.datasheet} disabled={providerImporting} /> Datasheet</label>
              <label><input type="checkbox" bind:checked={importResources.symbol} disabled={providerImporting} /> Símbolo</label>
              <label><input type="checkbox" bind:checked={importResources.footprint} disabled={providerImporting} /> Huella</label>
              <label><input type="checkbox" bind:checked={importResources.model3d} disabled={providerImporting} /> Modelo 3D</label>
            </div>
            <p class="hint">Símbolo, huella y 3D requieren un resultado CSE; se descarga el ZIP oficial y solo se importan los tipos marcados. Los demás proveedores normalmente solo entregan metadatos y datasheet.</p>
            <div class="provider-import-groups">
              <span class="field-label">Proveedores a importar:</span>
              {#each providerImportGroups as group (group.key)}
                <label class="provider-import-check">
                  <input
                    type="checkbox"
                    checked={isProviderGroupSelected(group)}
                    disabled={group.importableKeys.length === 0 || providerImporting}
                    onchange={() => toggleProviderGroup(group)}
                  />
                  <span>
                    {group.provider_name}
                    <small>({group.importableKeys.length}/{group.total} importables)</small>
                  </span>
                </label>
              {/each}
            </div>
            <div class="filters">
              <label><input type="checkbox" bind:checked={providerAllowUnadvised} disabled={providerImporting} /> Permitir estados desaconsejados</label>
              <label><input type="checkbox" bind:checked={providerAllowRestrictedLicense} disabled={providerImporting} /> Permitir licencias restrictivas</label>
            </div>
            <div class="actions">
              {#if !project}<span class="badge warn">Sin proyecto abierto</span>{/if}
              {#if hasCseProviderResults && !config?.cse_configured}<span class="badge warn">CSE sin cuenta: los resultados CSE fallarán al descargar</span>{/if}
              <button
                class="primary"
                onclick={importSelectedProviderResults}
                disabled={providerImporting || !project || providerSelectedResults.length === 0}
              >
                {providerImporting ? 'Importando…' : `Importar seleccionados (${providerSelectedResults.length})`}
              </button>
            </div>
          </div>
          <div class="bom-table-wrap">
            <table class="data-table provider-results-table">
              <thead>
                <tr>
                  <th>Importar</th>
                  <th>Proveedor</th>
                  <th>MPN</th>
                  <th>Fabricante</th>
                  <th>Descripción</th>
                  <th>Datasheet</th>
                  <th>Huella</th>
                  <th>3D</th>
                  <th>Pinout</th>
                  <th>Precio</th>
                  <th>Stock</th>
                  <th>Disponible</th>
                  <th>SKU</th>
                  <th>URL</th>
                </tr>
              </thead>
              <tbody>
                {#each providerSearchResults as result}
                  <tr>
                    <td>
                      <input
                        type="checkbox"
                        checked={providerResultImportable(result) && providerSelectedKeys.includes(providerResultKey(result))}
                        disabled={!providerResultImportable(result) || providerImporting}
                        onchange={() => toggleProviderResult(result)}
                        aria-label={`Seleccionar ${result.mpn} de ${result.provider_name}`}
                      />
                      <div><small class="hint">{providerResultImportLabel(result)}</small></div>
                    </td>
                    <td>
                      <strong>{result.provider_name}</strong>
                      <div><span class="badge muted">{providerKindLabel(result.provider_kind)}</span></div>
                    </td>
                    <td><strong>{result.mpn}</strong></td>
                    <td>{result.manufacturer || '—'}</td>
                    <td>{result.description || '—'}</td>
                    <td>
                      {#if result.has_datasheet}
                        <span class="badge ok">Sí</span>
                        {#if result.datasheet_url}<button class="small-btn" onclick={() => openExternal(result.datasheet_url)} title="Abrir datasheet">↗</button>{/if}
                      {:else}<span class="badge muted">No</span>{/if}
                    </td>
                    <td><span class:badge={true} class:ok={result.has_footprint} class:muted={!result.has_footprint}>{result.has_footprint ? 'Sí' : 'No'}</span></td>
                    <td><span class:badge={true} class:ok={result.has_3d_model} class:muted={!result.has_3d_model}>{result.has_3d_model ? 'Sí' : 'No'}</span></td>
                    <td><span class:badge={true} class:ok={result.has_pinout} class:muted={!result.has_pinout}>{result.has_pinout ? 'Sí' : 'No'}</span></td>
                    <td>{result.unit_price !== null ? `${result.unit_price} ${result.currency}`.trim() : (result.price_text || '—')}</td>
                    <td>{result.stock ?? '—'}</td>
                    <td><span class:badge={true} class:ok={result.available} class:warn={!result.available}>{result.available ? 'Disponible' : 'No disponible'}</span></td>
                    <td>{result.sku || '—'}</td>
                    <td>
                      {#if result.product_url || result.source_url}
                        <button class="small-btn" onclick={() => openExternal(result.product_url || result.source_url)} title="Abrir ficha del proveedor">Abrir ↗</button>
                      {/if}
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
          {#if providerImportSummary}
            <h3>Resultado de la importación</h3>
            <p class="hint">
              Importados: {providerImportSummary.imported} · Omitidos: {providerImportSummary.skipped} · Errores: {providerImportSummary.failed}
            </p>
            <ul class="checks">
              {#each providerImportSummary.results as item}
                <li class:ok={item.status === 'importado'} class:warn={item.status === 'omitido'} class:fail={item.status === 'error'}>
                  {item.status === 'importado' ? '✓' : item.status === 'omitido' ? '↷' : '✕'}
                  {item.provider_name} · {item.mpn}: {item.message}
                  {#if item.warnings.length}
                    <small> (avisos: {item.warnings.join('; ')})</small>
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
        {/if}
      </section>
    {:else if tab === 'biblioteca'}
      <section class="card">
        <div class="card-head">
          <h2>Biblioteca local del proyecto</h2>
          {#if project}<button onclick={refreshBiblioteca}>Actualizar</button>{/if}
        </div>
        {#if !project}
          <div class="empty">Abre un proyecto KiCad para consultar su biblioteca gestionada.</div>
        {:else}
          <div class="actions">
            <button onclick={validateProject}>Validar proyecto</button>
            <button onclick={openInKicad} disabled={!project.kicad_installed}>Abrir en KiCad</button>
            <button onclick={openFolder}>Abrir carpeta</button>
          </div>
          {#if library.length === 0}
            <div class="empty">Sin componentes importados en este proyecto.</div>
          {:else}
            <div class="library-grid">
              {#each library as component (component.mpn)}
                {@const deleteBlocked = libraryDeletionBlocked(component)}
                {@const selectedResources = librarySelections[component.mpn] ?? []}
                <article class="library-item">
                  <div class="card-head">
                    <strong>{component.mpn}</strong>
                    <span class={lifecycleClass(component.lifecycle)}>{lifecycleLabel(component.lifecycle)}</span>
                  </div>
                  <p>{component.manufacturer || 'Fabricante desconocido'}</p>
                  <p class="hint">{component.description || 'Sin descripción'}</p>
                  <div class="badges">
                    <span class:badge={true} class:ok={component.has_symbol} class:muted={!component.has_symbol} title={component.symbol_name || 'Sin símbolo en la biblioteca local'}>Símbolo</span>
                    <span class:badge={true} class:ok={component.has_footprint} class:muted={!component.has_footprint} title={component.footprint_name || 'Sin huella en la biblioteca local'}>Huella</span>
                    <span class:badge={true} class:ok={component.has_3d_model} class:muted={!component.has_3d_model}>3D</span>
                    <span
                      class:badge={true}
                      class:ok={component.datasheet_url !== '' || component.extra?.has_local_datasheet === true}
                      class:muted={component.datasheet_url === '' && component.extra?.has_local_datasheet !== true}
                    >Datasheet</span>
                  </div>
                  <div class="library-delete-options" aria-label={`Recursos para eliminar de ${component.mpn}`}>
                    <label>
                      <input
                        type="checkbox"
                        checked={selectedResources.includes('all')}
                        disabled={deleteBlocked || deletingLibraryMpn !== ''}
                        onchange={(event) => {
                          librarySelections = {
                            ...librarySelections,
                            [component.mpn]: event.currentTarget.checked ? ['all'] : [],
                          };
                        }}
                      />
                      Todo (incluye quitar componente)
                    </label>
                    {#each [
                      { key: 'symbol', label: 'Símbolo', present: component.has_symbol },
                      { key: 'footprint', label: 'Huella', present: component.has_footprint },
                      { key: 'model3d', label: '3D', present: component.has_3d_model },
                      { key: 'datasheet', label: 'Datasheet', present: component.extra?.has_local_datasheet === true },
                    ] as resource}
                      <label>
                        <input
                          type="checkbox"
                          checked={selectedResources.includes(resource.key)}
                          disabled={deleteBlocked || !resource.present || selectedResources.includes('all') || deletingLibraryMpn !== ''}
                          onchange={(event) => setLibraryResource(component.mpn, resource.key, event.currentTarget.checked)}
                        />
                        {resource.label}
                      </label>
                    {/each}
                  </div>
                  {#if libraryUseReason(component)}
                    <p class="hint" role="status">{libraryUseReason(component)}</p>
                  {:else if component.extra?.managed_by_manifest !== true && component.extra?.deletable_local_resources === true}
                    <p class="hint">Recursos locales detectados fuera del manifiesto; se eliminarán de la biblioteca del proyecto.</p>
                  {/if}
                  <div class="actions">
                    <button
                      class="danger"
                      disabled={deleteBlocked || selectedResources.length === 0 || deletingLibraryMpn !== ''}
                      onclick={() => deleteLibrarySelection(component)}
                    >
                      {deletingLibraryMpn === component.mpn ? 'Eliminando…' : 'Eliminar selección'}
                    </button>
                  </div>
                  {#if !component.has_symbol && !component.has_footprint && !component.has_3d_model}
                    <p class="hint">Solo metadatos: no hay símbolo, huella ni modelo 3D en la biblioteca local del proyecto.</p>
                  {/if}
                </article>
              {/each}
            </div>
          {/if}
          {#if validation}
            <h3>Validación</h3>
            <ul class="checks">
              {#each validation.checks as check}
                <li class:ok={check.ok} class:fail={!check.ok}>{check.ok ? '✓' : '✕'} {check.message}</li>
              {/each}
            </ul>
          {/if}
          <h3>Validar huella y modelo 3D</h3>
          <div class="form-grid">
            <label class="field wide"><span>Huella .kicad_mod</span><input type="text" bind:value={validate3dFootprint} placeholder="/ruta/KiparThub.pretty/MPN.kicad_mod" /></label>
            <label class="field wide"><span>Modelo 3D (opcional)</span><input type="text" bind:value={validate3dModel} placeholder="/ruta/MPN.step" /></label>
          </div>
          <div class="actions"><button onclick={runValidate3d}>Validar 3D</button></div>
          {#if validate3dResult}
            <ul class="checks">
              {#each validate3dResult.checks as check}
                <li class:ok={check.ok} class:warn={!check.ok && check.message.startsWith('AVISO')} class:fail={!check.ok && !check.message.startsWith('AVISO')}>{check.ok ? '✓' : '⚠'} {check.message}</li>
              {/each}
            </ul>
          {/if}
        {/if}
      </section>
    {:else if tab === 'historial'}
      <section class="card">
        <div class="card-head">
          <h2>Historial de importaciones</h2>
          <button onclick={refreshHistory}>Actualizar</button>
        </div>
        {#if historyItems.length === 0}
          <div class="empty">Todavía no hay importaciones registradas.</div>
        {:else}
          <table class="data-table">
            <thead><tr><th>#</th><th>Referencia</th><th>Fabricante</th><th>Estado</th><th>Proyecto</th><th>Fecha</th><th>Recursos</th></tr></thead>
            <tbody>
              {#each historyItems as item}
                <tr>
                  <td>{item.id}</td>
                  <td><strong>{item.mpn}</strong></td>
                  <td>{item.manufacturer || '—'}</td>
                  <td><span class={lifecycleClass(item.lifecycle)}>{lifecycleLabel(item.lifecycle)}</span></td>
                  <td class="path-cell">{item.project_dir}</td>
                  <td>{formatDate(item.imported_at)}</td>
                  <td>
                    {[item.report.symbol_imported ? 'Símbolo' : '', item.report.footprint_imported ? 'Huella' : '', item.report.model_imported ? '3D' : '', item.report.datasheet_imported ? 'Datasheet' : ''].filter(Boolean).join(', ') || 'solo metadatos'}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </section>
    {:else if tab === 'config'}
      <div class="grid-2">
        <section class="card">
          <div class="card-head"><h2>Clave de API de Mouser</h2></div>
          <p class="hint">
            La clave se guarda de forma global en la base de datos SQLite de KiparThub y cifrada
            (AES-256-GCM, clave maestra en el gestor de credenciales del sistema o archivo 0600).
            Nunca se incluye en proyectos, manifiestos, logs ni URLs visibles.
          </p>
          <div class="status-row">
            <span class:badge={true} class:ok={config?.api_key_configured} class:warn={!config?.api_key_configured}>
              {config?.api_key_configured ? `Clave configurada (${config.api_key_source})` : 'Clave no configurada'}
            </span>
          </div>
          <div class="row">
            <input type="password" bind:value={apiKeyInput} placeholder="Nueva clave de Search API" autocomplete="off" />
            <button class="primary" onclick={saveKey} disabled={configBusy}>Guardar</button>
            <button class="danger" onclick={clearKey} disabled={configBusy}>Borrar clave</button>
          </div>
          <p class="hint">También puedes definir <code>MOUSER_API_KEY</code> o <code>KIPARTHUB_MOUSER_API_KEY</code> en tu entorno; tienen prioridad.</p>
        </section>
        <section class="card">
          <div class="card-head"><h2>Cuenta de Component Search Engine</h2></div>
          <p class="hint">
            Se usa para descargar los ZIP KiCad autenticados de Component Search Engine/SamacSys
            (mismo flujo del Library Loader oficial). El email y la contraseña se guardan de forma
            global en la base de datos SQLite de KiparThub, con la contraseña cifrada (AES-256-GCM).
            Nunca se guardan en proyectos, caché ni logs.
          </p>
          <div class="status-row">
            <span class:badge={true} class:ok={config?.cse_configured} class:warn={!config?.cse_configured}>
              {config?.cse_configured ? `Cuenta configurada: ${config.cse_email} (${config.cse_credential_source})` : 'Cuenta no configurada'}
            </span>
          </div>
          <div class="form-grid">
            <label class="field">
              <span>Email (usuario CSE)</span>
              <input type="text" bind:value={cseEmail} placeholder="usuario@example.com" autocomplete="username" />
            </label>
            <label class="field">
              <span>Contraseña CSE</span>
              <input type="password" bind:value={csePassword} placeholder={config?.cse_configured ? 'Contraseña guardada (no se muestra)' : 'Contraseña'} autocomplete="current-password" />
            </label>
          </div>
          <div class="actions">
            <button class="primary" onclick={saveCseAccount} disabled={cseBusy}>Guardar cuenta CSE</button>
            <button onclick={testCseAccount} disabled={cseBusy || !config?.cse_configured}>Probar conexión</button>
            <button class="danger" onclick={clearCseAccount} disabled={cseBusy}>Borrar cuenta</button>
          </div>
          {#if cseTestResult}
            <div class="notice warn">{cseTestResult.message}</div>
          {/if}
          <p class="hint">
            La contraseña solo se envía en la cabecera HTTP Basic al endpoint de descarga del Library Loader;
            nunca aparece en URLs ni en mensajes de error. También puedes usar <code>KIPARTHUB_CSE_EMAIL</code>
            y <code>KIPARTHUB_CSE_PASSWORD</code>.
          </p>
          <p class="hint">Los ZIP de CSE se guardan en <code>.kiparthub/downloads/cse</code> del proyecto abierto.</p>
        </section>
        <section class="card">
          <div class="card-head"><h2>Caché y rutas</h2></div>
          <dl class="facts">
            <div><dt>Configuración</dt><dd class="path-cell">{config?.config_path || '—'}</dd></div>
            <div><dt>Caché</dt><dd class="path-cell">{config?.cache_dir || '—'}</dd></div>
            <div><dt>Datos y SQLite</dt><dd class="path-cell">{config?.catalog_path || '—'}</dd></div>
            <div><dt>Descargas vigiladas</dt><dd class="path-cell">{config?.downloads_dir || '—'}</dd></div>
            <div><dt>Caché de consultas</dt><dd>{config?.cache_enabled ? `Activada · ${config?.cache_ttl_seconds} s` : 'Desactivada'}</dd></div>
            <div><dt>Timeout</dt><dd>{config?.request_timeout_seconds} s</dd></div>
            <div><dt>Descarga máxima</dt><dd>{config?.max_download_mb} MB</dd></div>
          </dl>
          <div class="actions">
            <button onclick={clearCache} disabled={configBusy}>Limpiar caché</button>
          </div>
          <p class="hint">Limpiar la caché no borra proyectos ni datasheets importados.</p>
        </section>
        <section class="card">
          <div class="card-head"><h2>Component Search Engine / SamacSys</h2></div>
          <p>{appInfo?.cse.limitation}</p>
          <p class="hint">{appInfo?.cse.library_loader}</p>
          <div class="actions">
            <button onclick={openCse}>Abrir web oficial</button>
          </div>
        </section>
        <section class="card">
          <div class="card-head"><h2>KiCad y diagnóstico</h2></div>
          <dl class="facts">
            <div><dt>kicad-cli</dt><dd class="path-cell">{appInfo?.kicad_cli_path || 'No detectado'}</dd></div>
            <div><dt>KiCad</dt><dd class="path-cell">{appInfo?.kicad_path || 'No detectado'}</dd></div>
            <div><dt>Versión</dt><dd>{appInfo?.name} {appInfo?.version}</dd></div>
            <div><dt>Plataforma</dt><dd>{appInfo?.platform}</dd></div>
          </dl>
          <p class="hint">KiCad no es obligatorio para buscar, catalogar ni preparar archivos. Se usa para abrir el visor 3D y validar bibliotecas cuando está instalado.</p>
        </section>
      </div>
    {/if}
  </main>

  <footer class="footer">
    <span>{appInfo ? `${appInfo.name} ${appInfo.version}` : 'KiparThub Desktop'}</span>
    <span>Datos Mouser: uso sujeto a los términos de la API oficial · CSE: descarga con cuenta o importación manual autorizada</span>
  </footer>
</div>
