import { afterNextRender, viewChild, ChangeDetectorRef, Component, Injector, OnInit, inject } from '@angular/core';
import { bootstrapApplication } from '@angular/platform-browser';
import { DatePipe, NgTemplateOutlet } from '@angular/common';
import { version } from '../package.json';
import { Backend, DemoMode, NativePlatform } from './backend/backend';
import { provideBackend } from './backend/providers';
import type {
  ArtImportRow, ArtUploadRow, BiosPreview, BiosPreviewRow, Comparison, ComparisonProgress, ComparisonRequest,
  CopyFolderPlan, CopyProgress, CopyReport, ListArt, ListItem, MenuPosition, ReferenceStatus, RemovalPreview,
  Settings, Systems, Theme, TransferArtwork, TransferOptions,
} from './backend/contracts';
import { copySelections, summarize, visibleRows, type ResultFilter, type Row } from './comparison';
import { CompareEndpoint, endpointKinds, isManaged, type EndpointKind } from './compare-endpoints';
import { systemArtwork } from './system-artwork';
import { ManagedLibrary } from './library';
import { SdCards } from './sd-cards';
import { GamerSettings } from './gamer-settings';
import { SaveBackupSettings } from './save-backup-settings';
import { SavesPage } from './saves-page';
import { HelpCenter } from './help-center';
import { configurablePages, defaultHiddenPages, needsLibrary, pages, pageNames, Topic, WorkspacePage } from './help-content';
import { MinuiPage } from './minui-page';
import {
  driveLetter, ejectCard, firmwareOptions, formatCardCapacity,
  type CompareHandoff, type Drive, type Firmware,
} from './cards-shared';
import { RomThumbnail } from './rom-thumbnail';
import { LibraryBrowser } from './library-browser';
import { libraryDisplayDefaults, type LibraryDisplaySettings } from './library-display';
import { ScraperAccountSettings, mediaOptions, providerOptions, regionOptions, scrapeStatusLabels, scraperDefaults,
  type ScrapeCandidate, type ScrapeItem, type ScrapeMedia, type ScrapeOptions, type ScrapeProgress, type ScrapeReport,
  type ScrapeResult, type ScrapeTarget, type ScraperPreferences, type ScreenScraperIssue } from './artwork-scraper';
import { baseName, errorMessage, formatBytes, systemLabel } from './ui-shared';

type LibraryDisplayControl = {
  [K in keyof LibraryDisplaySettings]: {
    key: K;
    label: string;
    options: readonly { value: LibraryDisplaySettings[K]; label: string }[];
  }
}[keyof LibraryDisplaySettings];
const noArtwork = { value: 'none', label: 'None' } as const;
const libraryRomArtOptions = [noArtwork, ...mediaOptions.map(({ id, label }) => ({ value: id, label }))];
const onOffOptions = [{ value: true, label: 'On' }, { value: false, label: 'Off' }] as const;
interface ScrapeRun { target: ScrapeTarget; label: string; options: ScrapeOptions; followUp: boolean; trigger: HTMLElement | null; }
interface ScrapeSetupPrompt {
  title: string;
  message: string;
  hint: string;
  trigger: HTMLElement | null;
  settings: boolean;
  signUp?: boolean;
  linkError?: string;
}

@Component({ selector: 'rom-curator', imports: [DatePipe, NgTemplateOutlet, RomThumbnail, ScraperAccountSettings, ManagedLibrary, LibraryBrowser, SdCards, GamerSettings, SaveBackupSettings, SavesPage, MinuiPage, HelpCenter], templateUrl: './app.html' })
class RomCurator implements OnInit {
  private readonly change = inject(ChangeDetectorRef);
  private readonly injector = inject(Injector);
  private readonly backend = inject(Backend);
  private readonly platform = inject(NativePlatform);
  /** Present only in the web demo build. */
  readonly appVersion = version;
  readonly releaseStage = 'Beta';
  readonly demo = inject(DemoMode, { optional: true });
  readonly resizableWindow = this.platform.resizableWindow;
  settings: Settings = { left: null, hidden_pages: [...defaultHiddenPages], menu_position: 'top', theme: 'retro-vibes', systems_sidebar_width: 380, window_width: 1050, window_height: 760, bios_folder: null, bios_scan: null, profiles: [], devices: {}, library_display: libraryDisplayDefaults };
  readonly libraryDisplayControls: readonly LibraryDisplayControl[] = [
    { key: 'listingArt', label: 'ROM listing art type', options: libraryRomArtOptions },
    { key: 'detailsArt', label: 'ROM Details art type', options: libraryRomArtOptions },
    { key: 'systemArt', label: 'System art type', options: [noArtwork, { value: 'logo', label: 'Logo' }] },
    { key: 'displayNames', label: 'ROM display names', options: [{ value: 'canonical', label: 'Canonical' }] },
    { key: 'artworkFallback', label: 'Artwork fallback', options: onOffOptions },
    { key: 'density', label: 'ROM listing density', options: [
      { value: 'compact', label: 'Compact' }, { value: 'standard', label: 'Standard' },
      { value: 'comfortable', label: 'Comfortable' },
    ] },
    { key: 'rememberLastSystem', label: 'Remember last system', options: onOffOptions },
  ];
  private pendingLibrarySystemSave = Promise.resolve();
  librarySystemError = '';
  readonly themeOptions: readonly { id: Theme; label: string }[] = [
    { id: 'retro-vibes', label: 'Retro Vibes' },
    { id: 'retro-emo', label: 'Retro Emo' },
    { id: 'dark-mode', label: 'Dark Mode' },
    { id: 'nintendo-purple', label: 'Nintendo Purple' },
    { id: 'matrix', label: 'Matrix' },
  ];
  windowWidthInput = '1050';
  windowHeightInput = '760';
  readonly minWindowWidth = 760;
  readonly minWindowHeight = 560;
  readonly maxWindowWidth = 7680;
  readonly maxWindowHeight = 4320;
  private windowResizeTimer: ReturnType<typeof setTimeout> | null = null;
  private windowSizeDraftDirty = false;
  drives: Drive[] = [];
  readonly source = new CompareEndpoint(this.backend, 'source', 'list');
  readonly destination = new CompareEndpoint(this.backend, 'destination', 'card');
  readonly endpoints = [this.source, this.destination];
  readonly endpointKinds = endpointKinds;
  private ejectSide: CompareEndpoint | null = null;
  activeCompareId: number | null = null;
  compareCancelPending = false;
  private nextCompareId = 0;
  /** SD Cards row to focus when the page opens from Compare. */
  cardsFocus: string | null = null;
  /** Card ID preset in the Saves page card filter, e.g. from SD Cards' "View in Saves". */
  savesFocus: string | null = null;
  /** Card ID preselected as the Saves page's restore destination, from SD Cards' "Restore a save…". */
  savesRestore: string | null = null;
  folderChoices = new Map<string, string>();
  systems: Systems = [];
  importSource:string|null=null;
  importEntry:string|null=null;
  page: WorkspacePage | 'help' = 'setup';
  readonly configurablePages = configurablePages;
  readonly defaultHiddenPages = defaultHiddenPages;

  get visiblePages() {
    return pages.filter(page => page === 'settings' || !this.settings.hidden_pages.includes(page));
  }
  readonly pageNames = pageNames;
  readonly needsLibrary = needsLibrary;
  readonly help = viewChild(HelpCenter);
  helpTopic: Topic = 'start';

  showHelp(topic: Topic = 'start') {
    if (this.busy) return;
    if (this.page === 'help') return this.help()?.reset();
    this.confirmDiscard(() => {
      this.helpTopic = topic;
      this.page = 'help';
      this.focusAfterRender('article-title');
    });
  }

  openPage(page: WorkspacePage) {
    if (this.busy || (needsLibrary(page) && !this.settings.left)) return;
    switch (page) {
      case 'setup': return this.pickLibrary();
      case 'library': return this.showLibrary();
      case 'cards': return this.showCards();
      case 'saves': return this.showSaves();
      case 'compare': return this.showCompare();
      case 'lists': return this.showLists();
      case 'art': return this.showArtworkLibrary();
      case 'bios': return this.showBios();
      case 'minui': return this.showMinui();
      case 'settings': return this.showSettings();
    }
  }
  librarySystem: string | null = null;
  listArtwork: ListArt = 'boxArt';
  private savedListArtwork: ListArt = 'boxArt';
  artCatalogue: ListItem[] = [];
  artSystem = '';
  artQuery = '';
  artSelection = new Set<string>();
  artImport: ArtImportRow[] | null = null;
  artImportChoices = new Map<number, string>();
  artReview: { rows: ArtUploadRow[]; kind: ScrapeMedia | null; submit: () => Promise<void>; canSubmit: boolean } | null = null;
  readonly cardArtLabels: Record<string, string> = {
    ready: 'Ready to upload', present: 'Already on card', 'missing-local': 'Missing locally',
    conflict: 'Artwork conflict', available: 'Available for ROM upload', 'review-rom': 'Review ROM match',
  };
  readonly systemsSidebarMinWidth = 260;
  readonly systemsSidebarMaxWidth = 560;
  sidebarDragWidth: number | null = null;
  private readonly listEditorMinWidth = 280;
  private readonly sidebarResizeHandleWidth = 10;
  private sidebarResizePointer: number | null = null;
  private sidebarResizeStartX: number | null = null;
  selectedId = '';
  busy = '';
  error = '';
  notice = '';
  comparison: Comparison | null = null;
  compareProgress: ComparisonProgress | null = null;
  resultsBusy = false;
  copyReport: CopyReport | null = null;
  copyProgress: CopyProgress | null = null;
  removalPreview: RemovalPreview | null = null;
  activeCopyId: number | null = null;
  copyCancelPending = false;
  private nextCopyId = 0;
  query = '';
  resultFilter: ResultFilter = 'differences';
  romResultsOpen = false;
  biosResultsOpen = false;
  expandedReview = new Set<number>();
  collapsedSystems = new Set<string>();
  readonly systemArtwork = systemArtwork;
  readonly failedArtwork = new Set<string>();
  listId: string | null = null;
  name = '';
  listQuery = '';
  activeSystem = '';
  catalogue: ListItem[] = [];
  draft = new Map<string, ListItem>();
  readonly mediaOptions = mediaOptions;
  readonly providerOptions = providerOptions;
  readonly regionOptions = regionOptions;
  readonly scrapeStatusLabels = scrapeStatusLabels;
  scraperDraft: ScraperPreferences = { ...scraperDefaults };
  scraperApiConfigured: boolean | null = null;
  scrapeMediaOverride: ScrapeMedia | null = null;
  scrapeMissingOnly = false;
  scrapeReplace = false;
  scrapeProgress: ScrapeProgress | null = null;
  scrapeReport: ScrapeReport | null = null;
  scrapeResults: ScrapeResult[] = [];
  scrapeDetailsOpen = false;
  scrapeShowAllResults = false;
  private scrapeRunOptions: ScrapeOptions | null = null;
  pendingScrape: ScrapeRun | null = null;
  scrapeSetupPrompt: ScrapeSetupPrompt | null = null;
  activeScrapeId: string | null = null;
  scrapeCancelPending = false;
  private savedName = '';
  private savedKeys = new Set<string>();
  private discardAction: (() => void) | null = null;
  includeBios = false;
  transferArtwork: TransferArtwork = 'firmware-default';
  private firmwareArtworkDefaults = new Map<Firmware, ScrapeMedia>();
  private transferRevision = 0;
  firmware: Firmware | '' = '';
  genericBiosFolder: string | null = null;
  biosPreview: BiosPreview | null = null;
  biosReview: BiosPreview | null = null;
  /** A ROM copy waiting on the review of the BIOS its ROMs need. */
  biosWithCopy: { request: ReturnType<RomCurator['comparisonRequest']>; transfer: TransferOptions; cardExtras: boolean } | null = null;
  biosPreviewError = '';
  biosChecking = false;
  folderReview: { rowIndex?: number; plans: CopyFolderPlan[]; destinations: Map<string, string>; existingDestinations: Set<string> } | null = null;
  folderReviewErrors = new Map<string, string>();
  readonly firmwareOptions = firmwareOptions;
  readonly biosStatus: Record<BiosPreviewRow['status'], string> = {
    ready: 'Ready to copy', present: 'Already present', missing: 'Missing locally',
    conflict: 'Conflict', 'no-mapping': 'No mapping',
  };

  readonly resultFilters: readonly { id: ResultFilter; label: string }[] = [
    { id: 'differences', label: 'Differences' },
    { id: 'only-a', label: 'Only in source' },
    { id: 'only-b', label: 'Only in destination' },
    { id: 'needs-review', label: 'Needs review' },
    { id: 'all', label: 'All' }
  ];

  loaded=false;
  ngOnInit() {
    if (this.resizableWindow) {
      void this.platform.onWindowResized(() => this.scheduleWindowSizeSave())
        .catch(error => { this.error = errorMessage(error); this.change.markForCheck(); });
    }
    void this.loadApp();
  }

  /** Loads settings, systems and drives. Setup and Library offer it again after a failure. */
  loadApp() {
    return this.perform('Loading lists…', async () => {
      const [settings, systems, drives, artworkDefaults] = await Promise.all([
        this.backend.call('dashboard'),
        this.backend.call('system_options'),
        this.backend.call('list_drives'),
        this.backend.call('firmware_artwork_defaults'),
      ]);
      this.settings = settings;
      this.systems = systems;
      this.drives = drives;
      this.firmwareArtworkDefaults = new Map(artworkDefaults);
      this.selectedId = this.settings.profiles[0]?.id ?? '';
      this.syncWindowSizeInputs();
      this.page = this.settings.left ? 'library' : 'setup';
      this.normalizeEndpoints();
      this.loaded=true;
    });
  }

  async perform(label: string, work: () => Promise<void>, resultsActivity = false) {
    if (this.busy) return;
    this.busy = label;
    this.resultsBusy = resultsActivity;
    this.error = '';
    this.notice = '';
    this.change.markForCheck();
    try { await work(); }
    catch (error) { this.error = errorMessage(error); }
    finally { this.busy = ''; this.resultsBusy = false; this.change.markForCheck(); }
  }

  get profile() { return this.settings.profiles.find(item => item.id === this.selectedId); }
  get compareBlocker() {
    for (const side of this.endpoints) {
      const issue = side.blocker(!!this.settings.left);
      if (issue) return issue;
      if (side.kind === 'list' && !this.profile) return 'Choose or create a ROM list.';
    }
    const unresolved = this.unresolvedFolders.length;
    if (unresolved) return `Map or ignore ${unresolved} unrecognized ROM ${unresolved === 1 ? 'folder' : 'folders'}.`;
    return '';
  }
  get unresolvedFolders() {
    return [...new Map(this.endpoints.flatMap(side => side.unresolved).map(folder => [folder.name, folder])).values()];
  }
  /** Artwork, BIOS and transfer options apply to a library or list source going to a card. */
  get cardOptionsApply() { return isManaged(this.source.kind) && this.destination.kind === 'card'; }

  endpointLabel(side: CompareEndpoint) {
    if (side.kind === 'list') return this.profile?.name ?? 'ROM list';
    if (side.kind === 'library') return 'Managed library';
    if (side.kind === 'directory') return side.directory?.replace(/[\\/]+$/, '').split(/[\\/]/).at(-1) || 'Directory';
    return side.drive ? this.driveDisplay(side.drive) : 'SD card';
  }

  /** Where Setup's reviewed import can read from, and which rows it can import. */
  get importPlan(): { root: string; label: string; rows: 'only-a' | 'only-b' | null } | null {
    const { source, destination } = this;
    const label = (side: CompareEndpoint) => side.kind === 'card' ? 'Import from SD' : 'Import from directory';
    if (destination.kind === 'library' && !isManaged(source.kind) && source.path) {
      return { root: source.path, label: label(source), rows: 'only-a' };
    }
    if (isManaged(source.kind) && destination.path) return { root: destination.path, label: label(destination), rows: 'only-b' };
    const card = [destination, source].find(side => side.kind === 'card' && side.path);
    return card ? { root: card.path!, label: 'Import from SD', rows: null } : null;
  }

  importRow(row: Row) {
    const plan = this.importPlan;
    if (plan?.rows) this.pickLibrary(plan.root, plan.rows === 'only-a' ? row.left[0] : row.right[0]);
  }

  get totals() { return summarize(this.comparison?.rows ?? []); }
  get biosInventory() { return this.settings.bios_scan?.inventory; }
  get biosGroups() {
    const files = (this.biosInventory?.files ?? []).flatMap(file => (file.systems.length ? file.systems : ['unidentified'])
      .map(system => ({ system, path: file.path, filename: file.path.split('/').at(-1) ?? file.path })));
    return this.groups(files, file => file.filename)
      .sort((a, b) => Number(a.id === 'unidentified') - Number(b.id === 'unidentified'));
  }
  get biosReady() { return this.biosPreview?.rows.filter(row => row.status === 'ready').length ?? 0; }
  get biosReviewReady() { return this.biosReview?.rows.filter(row => row.status === 'ready').length ?? 0; }
  get biosAttention() { return this.biosPreview?.rows.filter(row => row.status !== 'ready' && row.status !== 'present').length ?? 0; }
  biosStatusLabel(status: BiosPreviewRow['status']) { return this.biosStatus[status]; }
  get firmwareFolder() { return this.firmwareOptions.find(option => option.id === this.firmware)?.folder ?? ''; }
  get biosSetupIssue() {
    if (!this.settings.bios_folder) return 'Choose a local folder on the BIOS page.';
    if (!this.firmware) return 'Choose the SD card firmware.';
    if (this.firmware === 'generic' && !this.genericBiosFolder) return 'Choose an existing BIOS folder on the selected card.';
    return '';
  }

  private groups<T extends {system: string; path: string}>(items: T[], sortBy: (item: T) => string = item => item.path) {
    const groups = new Map<string, T[]>();
    for (const item of items) {
      const group = groups.get(item.system) ?? [];
      group.push(item);
      groups.set(item.system, group);
    }
    return Array.from(groups, ([id, entries]) => ({id, label: this.label(id), entries: entries.sort((a, b) => sortBy(a).localeCompare(sortBy(b)) || a.path.localeCompare(b.path))}))
      .sort((a, b) => a.label.localeCompare(b.label));
  }

  get resultGroups() {
    return this.groups(visibleRows(this.comparison?.rows ?? [], this.resultFilter, this.query, id => this.label(id)), row => row.filename);
  }

  toggleReview(index: number) {
    if (this.expandedReview.has(index)) this.expandedReview.delete(index);
    else this.expandedReview.add(index);
  }

  toggleSystem(id: string) {
    if (this.collapsedSystems.has(id)) this.collapsedSystems.delete(id);
    else this.collapsedSystems.add(id);
  }

  get allSystemsCollapsed() {
    const rows = this.comparison?.rows ?? [];
    return rows.length > 0 && rows.every(row => this.collapsedSystems.has(row.system));
  }

  toggleAllSystems() {
    const expand = this.allSystemsCollapsed;
    for (const { system } of this.comparison?.rows ?? []) {
      if (expand) this.collapsedSystems.delete(system);
      else this.collapsedSystems.add(system);
    }
  }

  get listGroups() {
    const items = new Map(this.catalogue.map(item => [this.key(item), item]));
    const byPath = new Map(this.catalogue.map(item => [`${item.system}/${item.path}`, item]));
    for (const [key, item] of this.draft) items.set(key, {
      ...item,
      artwork: items.get(key)?.artwork ?? byPath.get(`${item.system}/${item.path}`)?.artwork,
      artworkTypes: items.get(key)?.artworkTypes,
    });
    return this.groups([...items.values()], item => this.filename(item.path)).map(group => ({
      ...group,
      selected: group.entries.filter(item => this.draft.has(this.key(item))).length
    }));
  }

  currentListGroup(groups: RomCurator['listGroups']) {
    return groups.find(group => group.id === this.activeSystem) ?? groups.at(0);
  }

  filterSystem(items: ListItem[]) {
    const term = this.listQuery.trim().toLowerCase();
    if (!term) return items;
    return items.filter(item => [item.path, item.pcHint ?? ''].some(path => path.toLowerCase().includes(term)));
  }

  get scraperPreferences() { return this.settings.scraper ?? scraperDefaults; }
  get scrapeMedia() { return this.scrapeMediaOverride ?? this.scraperPreferences.media; }
  get hasScrapeCatalogue() { return this.page === 'art' && !!this.settings.left; }
  get scrapeSelected() { return this.artCatalogue.filter(item => this.artSelection.has(this.key(item))); }
  get artSystems() { return this.groups(this.artCatalogue, item => this.filename(item.path)); }
  get artRows() {
    const query = this.artQuery.trim().toLowerCase();
    return (this.artSystems.find(group => group.id === this.artSystem)?.entries ?? []).filter(item =>
      (!this.scrapeMissingOnly || !item.artworkTypes?.includes(this.scrapeMedia)) &&
      (!query || [item.path, item.pcHint ?? ''].some(name => name.toLowerCase().includes(query))));
  }
  get artworkReady() { return this.comparison?.rows.filter(row => row.cardArt?.status === 'ready').length ?? 0; }
  get artImportReady() { return [...this.artImportChoices.values()].some(Boolean); }
  selectVisibleArt() { for (const item of this.artRows) this.toggleArt(item, true); }
  mediaLabel(kind: ListArt) { return this.mediaOptions.find(media => media.id === kind)?.label ?? 'No artwork'; }

  get transferArtworkHint() {
    const result = this.comparison?.transferArtwork;
    if (this.transferArtwork === 'use-list-setting') {
      if (!this.profile) return '';
      const kind = result ? result.kind ?? 'none' : this.profile.artworkType ?? 'boxArt';
      return kind === 'none' ? 'No artwork' : `Using ${this.mediaLabel(kind)}`;
    }
    if (this.transferArtwork === 'firmware-default') {
      const preferred = this.firmware ? this.firmwareArtworkDefaults.get(this.firmware) : undefined;
      const kind = result?.kind ?? preferred ?? 'boxArt';
      const fallback = result?.appFallback ?? !preferred;
      return `Using ${this.mediaLabel(kind)}${fallback ? ' · app fallback' : ''}`;
    }
    return '';
  }
  toggleArt(item: ListItem, checked: boolean) {
    if (checked) this.artSelection.add(this.key(item));
    else this.artSelection.delete(this.key(item));
  }
  private async loadArt() {
    this.artCatalogue = this.settings.left ? await this.backend.call('art_catalogue', { media: this.scrapeMedia }) : [];
    if (!this.artSystems.some(group => group.id === this.artSystem)) this.artSystem = this.artSystems[0]?.id ?? '';
  }
  selectArtMedia(media: ScrapeMedia) {
    this.scrapeMediaOverride = media;
    return this.perform('Loading artwork…', () => this.loadArt());
  }
  reviewImport(dialog: HTMLDialogElement) {
    const library = this.settings.left;
    if (!library) return;
    return this.perform('Finding local artwork…', async () => {
      const rows = await this.backend.call('preview_art_import', { library });
      this.artImport = rows;
      this.artImportChoices = new Map(rows.flatMap((row, index) => row.candidates.length === 1 ? [[index, row.candidates[0]] as const] : []));
      dialog.returnValue = '';
      dialog.showModal();
    });
  }
  closeImport(dialog: HTMLDialogElement) {
    const rows = this.artImport;
    this.artImport = null;
    const library = this.settings.left;
    if (!rows || !library || dialog.returnValue !== 'import') return;
    const choices = [...this.artImportChoices].filter(([, path]) => !!path).map(([index, path]) => ({
      item: rows[index].item, kind: rows[index].kind, path,
    }));
    return this.perform('Importing artwork…', async () => {
      const report = await this.backend.call('import_artwork', { library, choices });
      this.notice = 'Imported ' + report.imported + ' images.';
      if (report.imported) this.comparison = null;
      if (report.issues.length) this.error = report.issues.join(' ');
      await this.loadArt();
    });
  }
  get scrapeFailed() { return this.scrapeResults.filter(result => result.status === 'failed'); }
  get scrapeReviewCount() { return this.scrapeResults.filter(result => result.status === 'review').length; }
  get visibleScrapeResults() {
    return this.scrapeShowAllResults ? this.scrapeResults : this.scrapeResults.filter(result =>
      result.status !== 'downloaded' && result.status !== 'skipped');
  }


  saveScraperSettings(event: Event) {
    event.preventDefault();
    if (this.scraperApiConfigured === null) return;
    return this.perform('Saving artwork preferences…', async () => {
      const previousMedia = this.scraperPreferences.media;
      const fallback = this.scraperApiConfigured === true && this.scraperDraft.fallback;
      this.settings = await this.backend.call('update_scraper_settings', { scraper: { ...this.scraperDraft, fallback } });
      this.scraperDraft = { ...this.scraperPreferences };
      if (previousMedia !== this.scraperPreferences.media) this.scrapeMediaOverride = null;
      this.clearScrapeResults();
      this.notice = 'Artwork preferences saved.';
    });
  }

  scrapeItems(items: ListItem[], label: string) {
    if (items.length) this.requestScrape({ scope: 'items', items: items.map(({ system, path, pcHint }) => ({ system, path, pcHint })) }, label);
  }

  async requestScrape(target: ScrapeTarget, label: string, options?: ScrapeOptions, candidate?: ScrapeCandidate) {
    if (this.busy || !this.hasScrapeCatalogue || this.scrapeSetupPrompt || this.pendingScrape) return;
    const trigger = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const run = { target, label, options: options ?? { media: this.scrapeMedia, replace: this.scrapeReplace }, followUp: !!options, trigger };
    const { provider, fallback } = this.scraperPreferences;
    const { media } = run.options;
    const libretroSupportsType = media === 'boxArt' || media === 'screenshot' || media === 'titleScreen';
    const needsScreenScraper = candidate ? candidate.provider === 'ScreenScraper' : !libretroSupportsType || provider === 'screenscraper';
    if (needsScreenScraper && !candidate && provider === 'libretro' && !fallback) {
      this.openScrapeSetup({
        title: 'Artwork type unavailable', message: `Libretro does not support ${this.mediaLabel(media)}.`,
        hint: 'Choose another artwork type or enable ScreenScraper in Settings.', trigger, settings: true,
      });
      return;
    } else if (needsScreenScraper) {
      let configured: boolean | undefined;
      await this.perform('Checking ScreenScraper setup…', async () => {
        configured = await this.backend.call('scraper_api_configured');
      });
      if (configured === undefined || !this.hasScrapeCatalogue) return;
      if (!configured) {
        this.openScreenScraperIssue('apiSetupMissing', trigger);
        return;
      }
    }
    if (run.options.replace) {
      this.pendingScrape = run;
      this.scrapeReplace = false;
      const dialog = document.getElementById('scrape-replace') as HTMLDialogElement;
      dialog.returnValue = '';
      dialog.showModal();
    } else {
      void this.runScrape(run);
    }
  }

  private openScreenScraperIssue(issue: ScreenScraperIssue, trigger: HTMLElement | null) {
    const { provider, fallback } = this.scraperPreferences;
    const libretroEnabled = provider !== 'screenscraper' || (fallback && issue !== 'apiSetupMissing');
    const hint = libretroEnabled
      ? 'Libretro can scrape 2D box art, screenshots, and title screens without ScreenScraper.'
      : 'Your provider setting requires ScreenScraper for every artwork type.';
    const apiIssue = issue === 'apiSetupMissing' || issue === 'apiCredentialsRejected';
    const personal = issue === 'personalAccount';
    const messages: Record<ScreenScraperIssue, string> = {
      apiSetupMissing: 'ROMnomicon’s ScreenScraper API credentials are missing or incomplete. Check the local .env file.',
      apiCredentialsRejected: 'ScreenScraper rejected ROMnomicon’s API credentials. Check the local .env file.',
      personalAccount: 'ScreenScraper could not verify your personal account. Update or disconnect it in Settings.',
      signInFailed: 'ScreenScraper did not identify which credentials failed. Check the API setup and any saved personal login.',
    };
    this.openScrapeSetup({
      title: apiIssue ? 'ScreenScraper API setup required' : personal ? 'ScreenScraper personal account issue' : 'ScreenScraper sign-in failed',
      message: messages[issue], hint, trigger, settings: !apiIssue, signUp: personal,
    });
  }

  private openScrapeSetup(prompt: ScrapeSetupPrompt) {
    this.scrapeSetupPrompt = prompt;
    afterNextRender(() => {
      const dialog = document.getElementById('scrape-setup') as HTMLDialogElement;
      dialog.returnValue = 'cancel';
      dialog.showModal();
    }, { injector: this.injector });
    this.change.markForCheck();
  }

  async openScreenScraperRegistration(event: Event) {
    event.preventDefault();
    const prompt = this.scrapeSetupPrompt;
    if (!prompt?.signUp) return;
    try {
      await this.backend.call('open_screenscraper_registration');
      prompt.linkError = undefined;
    } catch (error) {
      prompt.linkError = errorMessage(error);
    }
    this.change.markForCheck();
  }

  closeScrapeSetup(dialog: HTMLDialogElement) {
    const prompt = this.scrapeSetupPrompt;
    this.scrapeSetupPrompt = null;
    if (!prompt) return;
    if (dialog.returnValue === 'settings') this.showSettings(true);
    else if (dialog.returnValue === 'change-type') this.focusAfterRender('scrape-media');
    else prompt.trigger?.focus();
  }

  approveScrapeReplace(event: Event) {
    const run = this.pendingScrape;
    this.pendingScrape = null;
    if (run && (event.target as HTMLDialogElement).returnValue === 'replace') return this.runScrape(run);
    return undefined;
  }

  retryScrapeFailures() {
    const items = this.scrapeFailed.map(result => result.item);
    if (items.length && this.scrapeRunOptions) {
      this.requestScrape({ scope: 'items', items }, `${items.length} failed ROM${items.length === 1 ? '' : 's'}`, this.scrapeRunOptions);
    }
  }

  chooseScrapeCandidate(candidate: ScrapeCandidate, item: ScrapeItem) {
    if (this.scrapeRunOptions) {
      this.requestScrape({ scope: 'manual', choiceId: candidate.id }, item.pcHint ?? item.path, this.scrapeRunOptions, candidate);
    }
  }

  private clearScrapeResults() {
    this.scrapeReport = null;
    this.scrapeResults = [];
    this.scrapeRunOptions = null;
    this.scrapeDetailsOpen = false;
    this.scrapeShowAllResults = false;
  }

  private async runScrape(run: ScrapeRun) {
    const library = this.settings.left;
    if (!library || !this.hasScrapeCatalogue) return;
    let issue: ScreenScraperIssue | undefined;
    await this.perform('Scraping artwork…', async () => {
      if (!run.followUp) this.clearScrapeResults();
      this.scrapeRunOptions = run.options;
      const jobId = crypto.randomUUID();
      this.activeScrapeId = jobId;
      const progress = (update: ScrapeProgress) => {
        if (update.jobId !== this.activeScrapeId) return;
        this.scrapeProgress = update;
        this.change.markForCheck();
      };
      let report: ScrapeReport;
      try {
        report = await this.backend.call('scrape_artwork', {
          request: { jobId, library, ...run.target, ...run.options }, progress,
        });
      } finally {
        this.activeScrapeId = null;
        this.scrapeProgress = null;
        this.scrapeCancelPending = false;
      }
      const results = new Map(this.scrapeResults.map(result => [this.key(result.item), result]));
      for (const result of report.results) results.set(this.key(result.item), result);
      this.scrapeResults = [...results.values()];
      this.scrapeReport = report;
      if (!report.cancelled) issue = report.screenScraperIssue;
      if (report.downloaded) {
        this.comparison = null;
        this.busy = 'Refreshing library artwork…';
        this.change.markForCheck();
        try {
          await this.loadArt();
        } catch (error) {
          throw `Artwork was downloaded, but the library view could not refresh. ${errorMessage(error)}`;
        }
      }
    });
    if (issue && this.hasScrapeCatalogue) this.openScreenScraperIssue(issue, run.trigger);
  }

  async cancelScrape() {
    const jobId = this.activeScrapeId;
    if (!jobId || this.scrapeCancelPending) return;
    this.scrapeCancelPending = true;
    this.error = '';
    try {
      const accepted = await this.backend.call('cancel_scrape_artwork', { jobId });
      if (accepted === false && this.activeScrapeId === jobId) {
        this.error = 'Cancel is unavailable for this job right now.';
        this.scrapeCancelPending = false;
      }
    } catch (error) {
      if (this.activeScrapeId === jobId) {
        this.error = errorMessage(error);
        this.scrapeCancelPending = false;
      }
    } finally {
      this.change.markForCheck();
    }
  }

  readonly filename = baseName;

  selectListSystem(system: string) {
    this.activeSystem = system;
    this.listQuery = '';
  }

  get hasUnsavedEdits() {
    return this.name !== this.savedName || this.listArtwork !== this.savedListArtwork ||
      this.draft.size !== this.savedKeys.size || [...this.draft.keys()].some(key => !this.savedKeys.has(key));
  }

  private recordSavedDraft() {
    this.savedName = this.name;
    this.savedListArtwork = this.listArtwork;
    this.savedKeys = new Set(this.draft.keys());
  }

  private confirmDiscard(action: () => void) {
    if (this.page !== 'lists' || !this.hasUnsavedEdits) {
      action();
      return;
    }
    this.discardAction = action;
    const dialog = document.getElementById('discard-dialog') as HTMLDialogElement;
    dialog.returnValue = '';
    dialog.showModal();
  }

  onDiscardDialogClose(event: Event) {
    const action = this.discardAction;
    this.discardAction = null;
    if ((event.target as HTMLDialogElement).returnValue === 'discard') action?.();
  }

  showCompare() {
    if (this.page === 'compare' || this.busy) return;
    this.confirmDiscard(() => {
      this.page = 'compare';
      this.error = '';
      this.notice = '';
      this.focusAfterRender('compare-heading');
    });
  }

  showCards(focus: string | null = null) {
    if (this.page === 'cards' || this.busy) return;
    this.confirmDiscard(() => {
      this.cardsFocus = focus;
      this.page = 'cards';
      this.error = '';
      this.notice = '';
      if (!focus) this.focusAfterRender('cards-heading');
    });
  }

  /** Opens the Saves page, optionally filtered to one card (and preselected as the restore destination). Needs a managed library. */
  showSaves(cardId: string | null = null, restore = false) {
    if ((this.page === 'saves' && !cardId) || this.busy || !this.settings.left) return;
    this.confirmDiscard(() => {
      this.savesFocus = cardId;
      this.savesRestore = restore ? cardId : null;
      this.page = 'saves';
      this.error = '';
      this.notice = '';
      this.focusAfterRender('saves-heading');
    });
  }

  /** SD Cards key for a card selected on Compare. */
  cardKey(side: CompareEndpoint) {
    const drive = side.drive;
    if (!drive) return null;
    return drive.metadata.record && !drive.duplicateId ? drive.metadata.record.cardId : `volume:${drive.identity}`;
  }

  cardIssue(side: CompareEndpoint) {
    const drive = side.drive;
    if (!drive) return '';
    if (drive.duplicateId) return 'This card ID is mounted more than once. Card writes are blocked until it is resolved on SD Cards.';
    if (drive.identityChanged) return 'This card ID was previously associated with a different Windows volume identity. Confirm the card on SD Cards before uploading.';
    if (drive.metadata.status === 'invalid' || drive.metadata.status === 'unsupported') return `${drive.metadata.error ?? 'The card details are unreadable.'} The existing file was preserved.`;
    return '';
  }

  /** Opens Compare with a card and its default list prefilled. Never compares or copies. */
  openCompareFromCard(handoff: CompareHandoff) {
    // Switch pages only once the hand-off runs, never when another job blocks it.
    void this.perform('Opening Compare…', async () => {
      this.page = 'compare';
      this.drives = await this.backend.call('list_drives');
      const drive = this.mountedDrive(handoff);
      if (!drive) throw new Error('The SD card changed or was removed. Select it again.');
      this.destination.kind = 'card';
      this.setDrive(this.destination, drive);
      if (this.settings.left) {
        this.source.kind = 'list';
        // Without a valid default list, leave the choice to the user rather than keep an earlier selection.
        this.select(this.settings.profiles.find(list => list.id === handoff.listId)?.id ?? '');
      }
      await this.destination.resolveCardFolder(drive);
      this.focusAfterRender('compare-heading');
    });
  }

  async cardSettingsChanged() {
    try {
      this.settings = await this.backend.call('dashboard');
      this.drives = await this.backend.call('list_drives');
      for (const side of this.endpoints) {
        const selected = side.drive;
        if (!selected) continue;
        const mounted = this.mountedDrive(selected);
        if (mounted) side.drive = mounted;
        else this.setDrive(side, null);
      }
    } catch { /* SD Cards reports its own refresh state; Compare refreshes on demand. */ }
    this.change.markForCheck();
  }

  showLists() {
    if (this.page !== 'lists') this.openList(this.selectedId);
  }

  showArtworkLibrary() {
    if (this.page === 'art' || this.busy) return;
    this.confirmDiscard(() => {
      void this.perform('Reading library artwork…', async () => {
        this.page = 'art';
        this.artSelection.clear();
        await this.loadArt();
        this.focusAfterRender('artwork-controls-title');
      });
    });
  }

  showBios() {
    if (this.page === 'bios' || this.busy) return;
    this.confirmDiscard(() => {
      this.page = 'bios';
      this.error = '';
      this.notice = '';
      this.focusAfterRender('bios-heading');
    });
  }

  showMinui() {
    if (this.page === 'minui' || this.busy) return;
    this.confirmDiscard(() => {
      this.page = 'minui';
      this.error = '';
      this.notice = '';
      this.focusAfterRender('minui-heading');
    });
  }

  referenceStatus: ReferenceStatus | null = null;

  showSettings(openScraperCredentials = false) {
    if (this.page === 'settings' || this.busy) return;
    this.confirmDiscard(() => {
      this.page = 'settings';
      void this.backend.call('reference_status')
        .then(status => { this.referenceStatus = status; this.change.markForCheck(); })
        .catch(error => { this.referenceStatus = { info: null, error: errorMessage(error) }; this.change.markForCheck(); });
      this.scraperDraft = { ...this.scraperPreferences };
      this.scraperApiConfigured = null;
      void this.backend.call('scraper_api_configured')
        .then(configured => { this.scraperApiConfigured = configured; this.change.markForCheck(); })
        .catch(() => { this.scraperApiConfigured = false; this.change.markForCheck(); });
      this.error = '';
      this.notice = '';
      if (openScraperCredentials) {
        afterNextRender(() => {
          const credentials = document.getElementById('screenscraper-credentials') as HTMLDetailsElement | null;
          if (!credentials) return;
          credentials.open = true;
          credentials.querySelector('summary')?.focus();
        }, { injector: this.injector });
      } else {
        this.focusAfterRender('settings-heading');
      }
    });
  }

  togglePage(page: WorkspacePage, input: HTMLInputElement) {
    const show = input.checked;
    // Keep the saved value until the write succeeds, including on errors.
    input.checked = !show;
    return this.saveNavigation(configurablePages.filter(item =>
      item === page ? !show : this.settings.hidden_pages.includes(item)));
  }

  saveNavigation(hiddenPages: string[]) {
    return this.perform('Saving navigation…', async () => {
      this.settings = await this.backend.call('update_navigation', { hiddenPages });
    });
  }

  saveAppearance(menuPosition?: MenuPosition, theme?: Theme) {
    const nextMenuPosition = menuPosition ?? this.settings.menu_position;
    const nextTheme = theme ?? this.settings.theme;
    if (nextMenuPosition === this.settings.menu_position && nextTheme === this.settings.theme) return;
    return this.perform('Saving appearance settings…', async () => {
      this.settings = await this.backend.call('update_appearance', {
        menuPosition: nextMenuPosition,
        theme: nextTheme,
      });
    });
  }

  applyLibraryDisplay(control: LibraryDisplayControl, select: HTMLSelectElement) {
    const value = control.options.find(option => String(option.value) === select.value)?.value;
    const current = this.settings.library_display[control.key];
    select.value = String(current);
    if (value === undefined || value === current) return;
    return this.saveLibraryDisplay({ ...this.settings.library_display, [control.key]: value });
  }

  resetLibraryDisplay() { return this.saveLibraryDisplay(); }

  private saveLibraryDisplay(display?: LibraryDisplaySettings) {
    return this.perform('Saving Library settings…', async () => {
      await this.pendingLibrarySystemSave;
      const library_display = display
        ? await this.backend.call('update_library_display', { display })
        : await this.backend.call('reset_library_display');
      this.settings = { ...this.settings, library_display };
      this.librarySystemError = '';
    });
  }

  get windowSizeInputValid() {
    return this.windowDimensionsValid(Number(this.windowWidthInput), Number(this.windowHeightInput));
  }

  updateWindowWidthInput(value: string) {
    this.windowWidthInput = value;
    this.windowSizeDraftDirty = true;
  }

  updateWindowHeightInput(value: string) {
    this.windowHeightInput = value;
    this.windowSizeDraftDirty = true;
  }

  resetDemo() {
    this.demo?.reset();
  }

  applyWindowSize() {
    if (!this.windowSizeInputValid) return;
    const width = Number(this.windowWidthInput);
    const height = Number(this.windowHeightInput);
    return this.perform('Applying window size…', async () => {
      const saved = await this.backend.call('apply_window_size', { width, height });
      this.mergeWindowSize(saved);
      this.syncWindowSizeInputs();
      this.windowSizeDraftDirty = false;
      this.notice = 'Window size saved.';
    });
  }

  saveCurrentWindowSize() {
    if (this.windowResizeTimer !== null) {
      clearTimeout(this.windowResizeTimer);
      this.windowResizeTimer = null;
    }
    return this.perform('Saving current window size…', async () => {
      const { width, height } = await this.currentWindowSize();
      const saved = await this.backend.call('save_window_size', { width, height });
      this.mergeWindowSize(saved);
      this.syncWindowSizeInputs();
      this.windowSizeDraftDirty = false;
      this.notice = 'Current window size saved.';
    });
  }

  resetWindowSize() {
    return this.perform('Restoring default window size…', async () => {
      const saved = await this.backend.call('reset_window_size');
      this.mergeWindowSize(saved);
      this.syncWindowSizeInputs();
      this.windowSizeDraftDirty = false;
      this.notice = 'Window size reset to default.';
    });
  }

  private scheduleWindowSizeSave() {
    if (this.windowResizeTimer !== null) clearTimeout(this.windowResizeTimer);
    this.windowResizeTimer = setTimeout(() => {
      this.windowResizeTimer = null;
      void this.persistCurrentWindowSize();
    }, 10_000);
  }

  private async persistCurrentWindowSize() {
    try {
      const { width, height } = await this.currentWindowSize();
      if (width === this.settings.window_width && height === this.settings.window_height) return;
      const saved = await this.backend.call('save_window_size', { width, height });
      this.mergeWindowSize(saved);
      if (!this.windowSizeDraftDirty) this.syncWindowSizeInputs();
      this.change.markForCheck();
    } catch (error) {
      this.error = `Unable to save window size: ${errorMessage(error)}`;
      this.change.markForCheck();
    }
  }

  private async currentWindowSize() {
    const { width, height } = await this.platform.windowLogicalSize();
    if (!this.windowDimensionsValid(width, height)) {
      throw new Error('The current window size is outside the allowed range.');
    }
    return { width, height };
  }

  private windowDimensionsValid(width: number, height: number) {
    return Number.isInteger(width) && width >= this.minWindowWidth && width <= this.maxWindowWidth &&
      Number.isInteger(height) && height >= this.minWindowHeight && height <= this.maxWindowHeight;
  }

  private mergeWindowSize(settings: Settings) {
    this.settings = {
      ...this.settings,
      window_width: settings.window_width,
      window_height: settings.window_height,
    };
  }

  private syncWindowSizeInputs() {
    this.windowWidthInput = String(this.settings.window_width);
    this.windowHeightInput = String(this.settings.window_height);
  }

  systemsSidebarMax(workspace: HTMLElement) {
    const available = workspace.clientWidth - this.listEditorMinWidth - this.sidebarResizeHandleWidth;
    return Math.max(this.systemsSidebarMinWidth, Math.min(this.systemsSidebarMaxWidth, available));
  }

  systemsSidebarWidth(workspace: HTMLElement) {
    return this.clampSidebarWidth(this.sidebarDragWidth ?? this.settings.systems_sidebar_width, workspace);
  }

  private clampSidebarWidth(width: number, workspace: HTMLElement) {
    return Math.round(Math.max(this.systemsSidebarMinWidth, Math.min(this.systemsSidebarMax(workspace), width)));
  }

  startSystemsSidebarResize(event: PointerEvent, workspace: HTMLElement) {
    if (this.busy || event.button !== 0) return;
    event.preventDefault();
    this.sidebarResizePointer = event.pointerId;
    this.sidebarResizeStartX = event.clientX;
    this.sidebarDragWidth = this.systemsSidebarWidth(workspace);
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  }

  moveSystemsSidebarResize(event: PointerEvent, workspace: HTMLElement) {
    if (event.pointerId !== this.sidebarResizePointer) return;
    const bounds = workspace.getBoundingClientRect();
    const requestedWidth = event.clientX - bounds.left - workspace.clientLeft;
    this.sidebarDragWidth = this.clampSidebarWidth(requestedWidth, workspace);
  }

  finishSystemsSidebarResize(event: PointerEvent, workspace: HTMLElement) {
    if (event.pointerId !== this.sidebarResizePointer) return;
    this.sidebarResizePointer = null;
    const moved = this.sidebarResizeStartX !== null && event.clientX !== this.sidebarResizeStartX;
    this.sidebarResizeStartX = null;
    if (moved && this.sidebarDragWidth !== null) {
      this.saveSystemsSidebarWidth(this.sidebarDragWidth, workspace);
    } else {
      this.sidebarDragWidth = null;
    }
  }

  cancelSystemsSidebarResize(event: PointerEvent) {
    if (event.pointerId !== this.sidebarResizePointer) return;
    this.sidebarResizePointer = null;
    this.sidebarResizeStartX = null;
    this.sidebarDragWidth = null;
  }

  resizeSystemsSidebarByKeyboard(event: KeyboardEvent, workspace: HTMLElement) {
    if (this.busy) return;
    let width: number;
    const currentWidth = this.systemsSidebarWidth(workspace);
    switch (event.key) {
      case 'ArrowLeft':
        width = currentWidth - 16;
        break;
      case 'ArrowRight':
        width = currentWidth + 16;
        break;
      case 'Home':
        width = this.systemsSidebarMinWidth;
        break;
      case 'End':
        width = this.systemsSidebarMax(workspace);
        break;
      default:
        return;
    }
    event.preventDefault();
    this.saveSystemsSidebarWidth(width, workspace);
  }

  private saveSystemsSidebarWidth(width: number, workspace: HTMLElement) {
    const nextWidth = this.clampSidebarWidth(width, workspace);
    this.sidebarDragWidth = nextWidth;
    if (nextWidth === this.systemsSidebarWidth(workspace) &&
      nextWidth === this.settings.systems_sidebar_width) {
      this.sidebarDragWidth = null;
      return;
    }
    void this.perform('Saving Systems panel width…', async () => {
      this.settings = await this.backend.call('update_systems_sidebar_width', { width: nextWidth });
    }).then(() => {
      this.sidebarDragWidth = null;
    });
  }

  scanBios(chooseFolder = false) {
    return this.perform(chooseFolder ? 'Choosing the BIOS folder…' : 'Scanning the local BIOS folder…', async () => {
      const folder = chooseFolder ? await this.platform.chooseFolder({ title: 'Choose the local BIOS folder' }) : null;
      if (chooseFolder && typeof folder !== 'string') return;
      this.busy = 'Scanning the local BIOS folder…';
      this.change.markForCheck();
      const bios_scan = await this.backend.call('scan_bios', { folder });
      this.settings = { ...this.settings, bios_folder: folder ?? this.settings.bios_folder, bios_scan };
      this.invalidateBios();
    });
  }

  toggleBios(enabled: boolean) {
    this.includeBios = enabled;
    this.invalidateBios();
  }

  selectFirmware(firmware: Firmware | '') {
    if (firmware === this.firmware) return;
    this.firmware = firmware;
    this.genericBiosFolder = null;
    this.invalidateTransfer();
  }

  selectTransferArtwork(choice: TransferArtwork) {
    if (choice === this.transferArtwork) return;
    this.transferArtwork = choice;
    this.invalidateTransfer();
  }

  private invalidateTransfer() {
    this.transferRevision++;
    this.comparison = null;
    this.copyReport = null;
    this.artReview = null;
    this.folderReview = null;
    this.folderReviewErrors.clear();
    this.biosReview = null;
    this.biosPreview = null;
    this.biosPreviewError = '';
  }

  pickGenericBiosFolder() {
    return this.perform('Choosing the SD card BIOS folder…', async () => {
      const folder = await this.platform.chooseFolder({ title: 'Choose the SD card BIOS folder', defaultPath: this.destination.drive?.root });
      if (typeof folder === 'string') {
        this.genericBiosFolder = folder;
        this.invalidateBios();
      }
    });
  }

  private invalidateBios() {
    this.biosPreview = null;
    this.biosPreviewError = '';
    if (this.includeBios || this.page === 'compare') this.comparison = null;
  }

  closeMenu(menu: HTMLDetailsElement) {
    menu.open = false;
    menu.querySelector('summary')?.focus();
  }

  changeList(picker: HTMLSelectElement) {
    const id = picker.value;
    picker.value = this.listId ?? '';
    this.openList(id);
  }

  useInCompare() {
    if (!this.listId || this.hasUnsavedEdits || this.busy) return;
    if (this.selectedId !== this.listId) this.select(this.listId);
    if (this.source.kind !== 'list') {
      this.source.kind = 'list';
      this.invalidateTransfer();
    }
    this.showCompare();
  }

  private focusAfterRender(id: string) {
    afterNextRender(() => document.getElementById(id)?.focus(), { injector: this.injector });
  }

  referenceSystems(ids: string[]) {
    return ids.map(id => this.label(id)).join(', ');
  }

  label(system: string) { return systemLabel(this.systems, system); }
  key(item: ListItem) { return (item.pcHint ?? item.system + '/' + item.path).toLowerCase(); }

  private legacy(path: string): ListItem {
    const separator = path.indexOf('/');
    const name = path.slice(0, separator).toLowerCase();
    const system = this.systems.find(([id, , aliases]) => id === name || aliases.includes(name))?.[0] ?? name;
    return { system, path: path.slice(separator + 1), pcHint: path };
  }

  pickLibrary(source:string|null=null,entry:string|null=null) {
    this.confirmDiscard(()=>{this.importEntry=entry;this.importSource=source;this.page='setup';});
  }

  showLibrary(system: string | null = null) {
    if (this.page === 'library' || this.busy || !this.settings.left) return;
    this.confirmDiscard(() => {
      void this.perform('Opening Library…', async () => {
        await this.pendingLibrarySystemSave;
        this.librarySystem = system;
        this.page = 'library';
      });
    });
  }

  rememberLibrarySystem(selection: { libraryId: string; system: string }) {
    this.pendingLibrarySystemSave = this.pendingLibrarySystemSave.then(async () => {
      try {
        await this.backend.call('remember_library_system', selection);
        this.librarySystemError = '';
      } catch (error) {
        this.librarySystemError = `Could not remember the Library system. ${errorMessage(error)}`;
      }
      this.change.markForCheck();
    });
  }

  /** Reloads settings after a library job. Library contents may have changed, so Compare results are dropped. */
  async libraryChanged() {
    await this.pendingLibrarySystemSave;
    const previousLibrary = this.settings.left;
    try {
      this.settings = await this.backend.call('dashboard');
    } catch (error) {
      this.error = `The library changed, but the app could not reload its settings. ${errorMessage(error)}`;
      this.change.markForCheck();
      return;
    }
    if (!this.settings.profiles.some(profile => profile.id === this.selectedId)) {
      this.selectedId = this.settings.profiles[0]?.id ?? '';
    }
    this.normalizeEndpoints();
    this.invalidateTransfer();
    if (this.settings.left !== previousLibrary) {
      this.clearScrapeResults();
      this.artSelection.clear();
    }
    if ((this.page === 'library' || this.page === 'saves') && !this.settings.left) this.page = 'setup';
    this.change.markForCheck();
  }

  /** Without a library, only directories and cards can be compared. */
  private normalizeEndpoints() {
    if (this.settings.left) {
      if (this.source.kind === 'directory' && !this.source.directory) this.source.kind = 'list';
      return;
    }
    if (isManaged(this.source.kind)) this.source.kind = 'directory';
    if (isManaged(this.destination.kind)) this.destination.kind = 'card';
  }

  /** The mounted drive with the same root and volume identity, if it is still there. */
  private mountedDrive(drive: { root: string; identity: string }) {
    return this.drives.find(item => item.root === drive.root && item.identity === drive.identity) ?? null;
  }

  refreshDrives() {
    return this.perform('Refreshing mounted drives…', async () => {
      this.drives = await this.backend.call('list_drives');
      for (const side of this.endpoints) {
        const previous = side.drive;
        if (!previous) continue;
        const mounted = this.mountedDrive(previous);
        const fallback = side.fallback;
        this.setDrive(side, mounted);
        if (mounted && side.kind === 'card') {
          await side.resolveCardFolder(mounted);
          if (side.needsFolder && fallback) await side.resolveCardFolder(mounted, fallback);
        }
      }
      this.invalidateTransfer();
    });
  }

  selectKind(side: CompareEndpoint, kind: EndpointKind) {
    if (kind === side.kind) return;
    side.kind = kind;
    side.layout = [];
    this.folderChoices.clear();
    if (side === this.source && this.transferArtwork === 'use-list-setting') this.transferArtwork = 'firmware-default';
    this.invalidateTransfer();
    return this.perform('Checking ROM folders…', async () => {
      if (kind === 'card' && side.drive) await side.resolveCardFolder(side.drive, side.fallback);
      else await side.scanLayout();
    });
  }

  pickDirectory(side: CompareEndpoint) {
    return this.perform('Choosing a directory…', async () => {
      const folder = await this.platform.chooseFolder({ title: `Choose the ${side.role} directory`, defaultPath: side.directory ?? undefined });
      if (typeof folder !== 'string') return;
      side.directory = folder;
      this.invalidateTransfer();
      await side.scanLayout();
    });
  }

  rescanDirectory(side: CompareEndpoint) {
    return this.perform('Checking ROM folders…', async () => {
      this.invalidateTransfer();
      await side.scanLayout();
    });
  }

  driveDisplay(drive: Drive) {
    const letter = drive.root.replace(/[\\/]$/, '');
    const card = drive.metadata.record;
    const size = drive.capacity ? ` ${formatCardCapacity(drive.capacity)}` : '';
    if (!card) return `${drive.name ? `${drive.name} (${letter})` : letter}${size}`;
    return `${card.name}${card.device?.name ? ` — ${card.device.name}` : ''} (${letter})${size}`;
  }

  ejectSdCard(side: CompareEndpoint, dialog: HTMLDialogElement, allowReader = false) {
    return this.perform('Ejecting SD card…', async () => {
      const drive = side.drive;
      if (!drive) return;
      this.ejectSide = side;
      if (await ejectCard(this.backend, drive, allowReader) === 'confirmReader') {
        dialog.returnValue = '';
        dialog.showModal();
        return;
      }
      await this.cardEjected(drive.root, allowReader);
      const letter = driveLetter(drive.root);
      this.notice = `${drive.name ? drive.name + ' (' + letter + ')' : letter} is safe to remove.`;
    });
  }

  /** Drops an ejected volume from Compare's drive list and selections. */
  async cardEjected(root: string, refresh = true) {
    this.drives = this.drives.filter(item => item.root !== root);
    for (const side of this.endpoints) {
      if (side.drive?.root === root) this.setDrive(side, null);
      if (side.directory?.toLowerCase().startsWith(root.toLowerCase())) {
        side.directory = null;
        if (side.kind === 'directory') side.layout = [];
        this.invalidateTransfer();
      }
    }
    if (refresh) {
      const mounted = await this.backend.call('list_drives').catch(() => this.drives);
      this.drives = mounted.filter(item => item.root !== root);
    }
    this.change.markForCheck();
  }

  onEjectDialogClose(dialog: HTMLDialogElement) {
    if (dialog.returnValue === 'eject' && this.ejectSide) void this.ejectSdCard(this.ejectSide, dialog, true);
  }

  chooseDrive(side: CompareEndpoint, root: string) {
    return this.perform('Checking for a Roms folder…', async () => {
      const drive = this.drives.find(item => item.root === root) ?? null;
      this.setDrive(side, drive);
      if (drive) await side.resolveCardFolder(drive);
    });
  }

  private setDrive(side: CompareEndpoint, drive: Drive | null) {
    const changed = drive?.identity !== side.drive?.identity || drive?.root !== side.drive?.root;
    // Transfer options belong to the destination card and never change its saved settings.
    if (side === this.destination && changed) {
      this.transferArtwork = 'firmware-default';
      this.genericBiosFolder = null;
      this.firmware = drive?.metadata.record?.firmware ?? '';
    }
    side.clearCard();
    side.drive = drive;
    this.folderChoices.clear();
    this.invalidateTransfer();
  }

  setFolderChoice(folder: string, system: string) {
    if (system) this.folderChoices.set(folder, system);
    else this.folderChoices.delete(folder);
  }

  saveFolderMappings() {
    return this.perform('Saving folder mappings…', async () => {
      for (const folder of this.unresolvedFolders) {
        const choice = this.folderChoices.get(folder.name);
        if (!choice) throw new Error(`Choose a system or Not a ROM folder for ${folder.name}.`);
        await this.backend.call('save_folder_mapping', { folder: folder.name, system: choice === '__non_rom__' ? null : choice });
      }
      for (const side of this.endpoints) await side.scanLayout();
      this.folderChoices.clear();
      this.invalidateTransfer();
    });
  }

  pickSdFolder(side: CompareEndpoint) {
    return this.perform('Choosing the SD card ROM folder…', async () => {
      const drive = side.drive;
      if (!drive || !side.needsFolder) return;
      const folder = await this.platform.chooseFolder({ defaultPath: drive.root, title: 'Choose the ROM folder on the SD card' });
      if (typeof folder !== 'string') return;
      await side.resolveCardFolder(drive, folder);
      this.invalidateTransfer();
    });
  }

  select(id: string) {
    if (id !== this.selectedId) this.transferArtwork = 'firmware-default';
    this.selectedId = id;
    this.invalidateTransfer();
  }

  private comparisonRequest(): ComparisonRequest {
    const session = this.comparison?.session;
    if (!session) throw new Error('Compare again.');
    return { session, artworkFirmware: this.firmware || null, transferArtwork: this.transferArtwork };
  }

  private async runComparison() {
    const revision = this.transferRevision;
    this.expandedReview.clear();
    this.biosPreview = null;
    this.biosPreviewError = '';
    this.compareProgress = { phase: 'scan-source' };
    const jobId = ++this.nextCompareId;
    this.activeCompareId = jobId;
    const progress = (update: ComparisonProgress) => {
      this.compareProgress = update;
      this.change.markForCheck();
    };
    this.change.markForCheck();
    try {
      const comparison = await this.backend.call('compare_endpoints', {
        source: this.source.request(this.selectedId), destination: this.destination.request(this.selectedId),
        jobId, artworkFirmware: this.firmware || null, transferArtwork: this.transferArtwork, progress,
      });
      if (revision !== this.transferRevision) return;
      this.comparison = comparison;
    } finally {
      this.compareProgress = null;
      this.activeCompareId = null;
      this.compareCancelPending = false;
    }
    if (this.cardOptionsApply && this.includeBios && !this.biosSetupIssue) {
      this.biosChecking = true;
      this.change.markForCheck();
      try {
        // Cover the ROMs still to be copied as well as those already on the card.
        const selections = copySelections(this.comparison?.rows ?? []);
        const preview = await this.backend.call('preview_bios', { request: { ...this.comparisonRequest(), selections, bios: this.biosOptions } });
        if (revision === this.transferRevision) this.biosPreview = preview;
      } catch (error) {
        if (revision === this.transferRevision) this.biosPreviewError = errorMessage(error);
      } finally {
        this.biosChecking = false;
      }
    }
  }

  async cancelCompare() {
    const jobId = this.activeCompareId;
    if (jobId === null || this.compareCancelPending) return;
    this.compareCancelPending = true;
    try {
      // False means the job is not running (yet or any more); Cancel stays available.
      const accepted = await this.backend.call('cancel_compare', { jobId });
      if (!accepted && this.activeCompareId === jobId) this.compareCancelPending = false;
    } catch (error) {
      this.compareCancelPending = false;
      this.error = `Could not cancel the comparison. ${errorMessage(error)}`;
    } finally {
      this.change.markForCheck();
    }
  }

  private get biosOptions() {
    return this.includeBios && !this.biosSetupIssue
      ? { firmware: this.firmware, genericFolder: this.genericBiosFolder }
      : null;
  }

  reviewBiosUpload(dialog: HTMLDialogElement) {
    if (this.busy || !this.comparison || !this.biosPreview || !this.biosReady) return;
    this.biosReview = this.biosPreview;
    dialog.returnValue = 'cancel';
    dialog.showModal();
  }

  closeBiosReview(dialog: HTMLDialogElement) {
    const plan = this.biosReview;
    const withCopy = this.biosWithCopy;
    this.biosReview = null;
    this.biosWithCopy = null;
    const bios = this.biosOptions;
    if (withCopy) {
      if (dialog.returnValue === 'roms') return this.perform('Copying ROMs…', () => this.continueCopy(withCopy), true);
      if (dialog.returnValue !== 'both' || !plan || !bios) return;
      return this.perform('Copying ROMs and BIOS…', () => this.continueCopy({
        ...withCopy, transfer: { ...withCopy.transfer, bios, biosPlanId: plan.id },
      }), true);
    }
    if (dialog.returnValue !== 'upload' || !this.comparison || !plan || plan !== this.biosPreview || !bios) return;
    // The proposal covers the ROMs still to be copied; this uploads the BIOS alone.
    const selections = copySelections(this.comparison.rows);
    return this.perform('Checking BIOS files for upload…', async () => {
      await this.runTransfer(this.comparisonRequest(), { selections, destinations: {}, existingDestinations: [], bios, biosPlanId: plan.id, biosOnly: true });
    }, true);
  }

  createSuggestedDestination(plan: CopyFolderPlan) {
    if (!plan.proposed || !this.folderReview) return;
    this.folderReview.destinations.set(plan.key, plan.proposed);
    this.folderReview.existingDestinations.delete(plan.key);
    this.folderReviewErrors.delete(plan.key);
  }
  browseDestination(plan: CopyFolderPlan) {
    return this.perform('Choosing a destination folder…', async () => {
      if (!this.folderReview) return;
      const root = this.destination.path;
      if (!root) throw new Error('The destination folder is unavailable. Refresh and compare again.');
      const selected = await this.platform.chooseFolder({ defaultPath: root, title: `Choose an existing ${plan.label} folder` });
      if (typeof selected !== 'string') return;
      this.folderReview.destinations.delete(plan.key);
      this.folderReview.existingDestinations.delete(plan.key);
      const rootPath = root.replace(/[\\/]+$/, '');
      const selectedPath = selected.replace(/[\\/]+$/, '');
      const relative = selectedPath.slice(rootPath.length).replace(/^[\\/]+/, '');
      const isChild = selectedPath.length > rootPath.length
        && selectedPath.slice(0, rootPath.length).toLocaleLowerCase() === rootPath.toLocaleLowerCase()
        && /^[\\/]$/.test(selectedPath[rootPath.length])
        && /^[^\\/]+$/.test(relative);
      if (!isChild) {
        this.folderReviewErrors.set(plan.key, 'Choose a folder directly inside the selected ROM folder.');
        return;
      }
      const folder = relative;
      if (!plan.candidates.some(candidate => candidate.toLocaleLowerCase() === folder.toLocaleLowerCase())) {
        this.folderReviewErrors.set(plan.key, `Choose an existing folder recognized as ${plan.label}.`);
        return;
      }
      this.folderReview.destinations.set(plan.key, folder);
      this.folderReview.existingDestinations.add(plan.key);
      this.folderReviewErrors.delete(plan.key);
    });
  }
  get folderReviewReady() { return !!this.folderReview && this.folderReview.plans.every(plan => this.folderReview!.destinations.get(plan.key)); }
  closeFolderReview(dialog: HTMLDialogElement) {
    const review = this.folderReview;
    this.folderReview = null;
    this.folderReviewErrors.clear();
    if (review && dialog.returnValue === 'copy' && review.plans.every(plan => review.destinations.get(plan.key))) {
      void this.copy(review.rowIndex, Object.fromEntries(review.destinations), [...review.existingDestinations]);
    }
  }

  compare() {
    return this.perform('Comparing ROMs…', async () => {
      this.comparison = null;
      this.copyReport = null;
      this.query = '';
      this.resultFilter = 'differences';
      this.romResultsOpen = false;
      this.biosResultsOpen = false;
      try {
        await this.runComparison();
      } catch (error) {
        if (!errorMessage(error).includes('Comparison cancelled')) throw error;
        this.notice = 'Comparison cancelled.';
        return;
      }
      this.focusAfterRender('comparison-title');
    }, true);
  }

  copy(rowIndex?: number, approvedDestinations?: Record<string, string>, existingDestinations: string[] = []) {
    return this.perform('Checking folders for copying…', async () => {
      const revision = this.transferRevision;
      const capabilities = this.comparison?.capabilities;
      const selections = copySelections(this.comparison?.rows ?? [], rowIndex);
      if (!capabilities?.copy || !selections.length) return;
      const request = this.comparisonRequest();
      if (!approvedDestinations) {
        const plans = await this.backend.call('preview_copy_folders', {
          request: { ...request, selections, bios: null, biosPlanId: null, destinations: {} },
        });
        if (revision !== this.transferRevision) return;
        if (plans.length) {
          const destinations = new Map<string, string>();
          this.folderReviewErrors.clear();
          this.folderReview = { rowIndex, plans, destinations, existingDestinations: new Set() };
          const dialog = document.getElementById('folder-review') as HTMLDialogElement;
          dialog.returnValue = 'cancel';
          dialog.showModal();
          return;
        }
      }
      const transfer: TransferOptions = { selections, destinations: approvedDestinations ?? {}, existingDestinations, bios: null, biosPlanId: null };
      const pending = { request, transfer, cardExtras: capabilities.cardExtras };
      // BIOS the copied ROMs need is reviewed now and copied in the same transfer.
      const bios = this.biosOptions;
      if (capabilities.cardExtras && this.cardOptionsApply && this.includeBios && bios && !this.biosSetupIssue) {
        const plan = await this.backend.call('preview_bios', { request: { ...request, selections, bios } });
        if (revision !== this.transferRevision) return;
        if (plan.rows.some(row => row.status === 'ready')) {
          this.biosWithCopy = pending;
          this.biosReview = plan;
          const dialog = document.getElementById('bios-review') as HTMLDialogElement;
          dialog.returnValue = 'cancel';
          dialog.showModal();
          return;
        }
      }
      await this.continueCopy(pending);
    }, true);
  }

  private continueCopy({ request, transfer, cardExtras }: NonNullable<RomCurator['biosWithCopy']>) {
    return cardExtras ? this.prepareArtUpload(request, transfer) : this.runTransfer(request, transfer);
  }

  uploadArtwork() {
    if (!this.artworkReady) return;
    return this.perform('Preparing artwork upload…', () => this.prepareArtUpload(this.comparisonRequest(), {
      selections: [], destinations: {}, bios: null, biosPlanId: null, artworkOnly: true,
    }), true);
  }

  private async prepareArtUpload(request: ReturnType<RomCurator['comparisonRequest']>, transfer: TransferOptions) {
    const revision = this.transferRevision;
    const { rows, review } = await this.backend.call(
      'preview_art_upload', { request: { ...request, ...transfer } },
    );
    if (revision !== this.transferRevision) return;
    const artApproval = rows.flatMap(row => row.approval ? [row.approval] : []);
    const reviewed = { ...transfer, artReview: review, artApproval };
    if (!rows.length && !transfer.artworkOnly) return this.runTransfer(request, reviewed);
    this.artReview = {
      rows, kind: review.resolved.kind, canSubmit: !transfer.artworkOnly || artApproval.length > 0,
      submit: () => this.runTransfer(request, reviewed),
    };
    const dialog = document.getElementById('art-transfer-review') as HTMLDialogElement;
    dialog.returnValue = '';
    dialog.showModal();
  }

  closeArtUpload(dialog: HTMLDialogElement) {
    const review = this.artReview;
    this.artReview = null;
    if (review?.canSubmit && dialog.returnValue === 'copy') return this.perform('Uploading reviewed files…', review.submit, true);
    return undefined;
  }

  private async runTransfer(request: ReturnType<RomCurator['comparisonRequest']>, transfer: TransferOptions) {
    this.copyReport = null;
    const jobId = ++this.nextCopyId;
    this.activeCopyId = jobId;
    const progress = (update: CopyProgress) => {
      this.copyProgress = update;
      this.change.markForCheck();
    };
    try {
      this.copyReport = await this.backend.call('copy_roms', { request: { ...request, ...transfer }, jobId, progress });
    } catch (error) {
      this.comparison = null;
      this.focusAfterRender('comparison-title');
      throw `Copy could not finish. ${errorMessage(error)} Check the source and destination and compare again before retrying.`;
    } finally {
      this.activeCopyId = null;
      this.copyProgress = null;
      this.copyCancelPending = false;
    }

    this.error = '';
    if (this.copyReport.cancelled || this.copyReport.issues.length) {
      this.comparison = null;
      this.focusAfterRender('comparison-title');
      return;
    }
    this.busy = 'Refreshing comparison…';
    this.change.markForCheck();
    try {
      await this.runComparison();
    } catch (error) {
      this.comparison = null;
      throw `Copy finished, but Compare could not refresh. ${errorMessage(error)} Refresh drives if needed, then compare again.`;
    } finally {
      this.focusAfterRender('comparison-title');
    }
  }

  async cancelCopy() {
    const jobId = this.activeCopyId;
    if (jobId === null || this.copyCancelPending) return;
    this.copyCancelPending = true;
    this.error = '';
    try {
      const accepted = await this.backend.call('cancel_copy', { jobId });
      if (this.activeCopyId === jobId && !accepted) {
        this.copyCancelPending = false;
        this.error = 'Cancel is unavailable for this copy right now. Try again if the transfer is still active.';
      }
    } catch (error) {
      if (this.activeCopyId === jobId) {
        this.copyCancelPending = false;
        this.error = `Could not request cancellation. ${errorMessage(error)} Try Cancel again and keep the SD card connected.`;
      }
    } finally {
      this.change.markForCheck();
    }
  }

  previewRemoval(dialog: HTMLDialogElement) {
    return this.perform('Checking the card for unlisted ROMs…', async () => {
      this.removalPreview = await this.backend.call('preview_removal', { request: this.comparisonRequest() });
      dialog.returnValue = '';
      dialog.showModal();
    }, true);
  }

  onRemovalDialogClose(event: Event) {
    const approved = this.removalPreview;
    this.removalPreview = null;
    if ((event.target as HTMLDialogElement).returnValue !== 'remove' || !approved?.files.length) return;
    return this.perform('Removing reviewed files from the SD card…', async () => {
      const request = this.comparisonRequest();
      this.comparison = null;
      this.copyReport = null;
      try {
        const result = await this.backend.call('remove_unlisted', { request, approved });
        this.notice = `${result.removed} ${result.removed === 1 ? 'file' : 'files'} removed from the SD card.`;
        if (result.issues.length) throw `Removal stopped. ${result.issues.join(' ')} Compare again before retrying.`;
        this.busy = 'Refreshing comparison…';
        await this.runComparison();
      } finally {
        this.focusAfterRender('comparison-title');
      }
    }, true);
  }

  readonly formatBytes = formatBytes;

  openList(id?: string) {
    this.confirmDiscard(() => {
      void this.perform('Reading the local library…', () => this.loadList(id));
    });
  }

  private async loadList(id?: string) {
    const list = this.settings.profiles.find(item => item.id === id);
    this.page = 'lists';
    this.listId = list?.id ?? null;
    this.name = list?.name ?? '';
    this.listArtwork = list?.artworkType ?? 'boxArt';
    this.listQuery = '';
    this.catalogue = [];
    const items = list?.items ?? (list?.entries ?? []).map(path => this.legacy(path));
    this.draft = new Map(items.map(item => [this.key(item), item]));
    this.activeSystem = this.listGroups[0]?.id ?? '';
    this.recordSavedDraft();
    try {
      const folder = this.settings.left;
      if (folder) {
        this.catalogue = await this.backend.call('catalogue', { folder });
      }
    } finally {
      this.focusAfterRender('name');
    }
  }

  get savedListName() {
    return this.settings.profiles.find(item => item.id === this.listId)?.name;
  }

  confirmDelete(dialog: HTMLDialogElement) {
    if (this.busy || !this.listId) return;
    dialog.returnValue = '';
    dialog.showModal();
  }

  onDeleteDialogClose(event: Event) {
    const id = this.listId;
    if (!id || (event.target as HTMLDialogElement).returnValue !== 'delete') return;
    return this.perform('Archiving list…', async () => {
      await this.backend.call('delete_profile', { id });
      const profiles = this.settings.profiles.filter(list => list.id !== id);
      this.settings = { ...this.settings, profiles };
      if (this.selectedId === id) this.select(profiles[0]?.id ?? '');
      this.notice = 'List archived in this library.';
      await this.loadList(this.selectedId);
    });
  }

  toggle(item: ListItem, checked: boolean) {
    const key = this.key(item);
    if (checked) this.draft.set(key, item);
    else this.draft.delete(key);
    this.notice = '';
  }

  setSystemSelection(items: ListItem[], checked: boolean) {
    for (const item of items) this.toggle(item, checked);
  }

  save() {
    if (!this.name.trim()) return;
    return this.perform('Saving list…', async () => {
      const name = this.name.trim();
      const items = [...this.draft.values()].map(({ system, path, pcHint }) => ({ system, path, pcHint }));
      const id = await this.backend.call('save_profile', { id: this.listId, name, items, artworkType: this.listArtwork });
      const profile = { id, name, items, artworkType: this.listArtwork };
      const profiles = this.settings.profiles;
      this.settings = { ...this.settings, profiles: profiles.some(list => list.id === id)
        ? profiles.map(list => list.id === id ? profile : list) : [...profiles, profile] };
      this.listId = id;
      this.name = name;
      this.recordSavedDraft();
      if (this.selectedId === id) this.select(id);
      this.notice = 'List saved.';
      this.focusAfterRender('use-in-compare');
    });
  }
}

bootstrapApplication(RomCurator, { providers: [provideBackend()] }).catch(error => {
  const root = document.querySelector('rom-curator');
  if (root) root.textContent = errorMessage(error);
});
