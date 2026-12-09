import { ChangeDetectorRef, Component, EventEmitter, inject, Input, OnInit, Output } from '@angular/core';
import { Backend, NativePlatform } from './backend/backend';
import type { ListItem, Systems } from './backend/contracts';
import { formatSize, type SaveBackupSession, type SaveBackupSummary, type EntryOutcome, type SessionStatus } from './backend/save-backup';
import type { RomMatch, SaveKind } from './backend/save-discovery';
import type {
  RestoreAction, RestoreFileOutcome, RestoreMode, RestoreStatus, SaveRestorePreview, SaveRestoreProgress, SaveRestoreReport, SaveRestoreSummary,
} from './backend/save-restore';
import {
  MAX_SAVE_LABEL, MAX_SAVE_NOTE, type LibraryRom, type SaveExportReport, type SaveLine, type SaveLineDetail, type SaveRemovalPreview,
  type SavesCard, type SavesGamer, type SavesOverview, type SaveVersion,
} from './backend/saves-library';
import { cardSlots, firmwareOptions, formatCardTime, type CardView } from './cards-shared';
import { gamerBadge } from './gamers-shared';
import { RomThumbnail } from './rom-thumbnail';
import {
  activeFilterCount, buildActivity, buildGames, emptyActivityFilters, emptySavesFilters, filterActivity, filterLines, gameKey, groupHistories,
  lineSystem, type ActivityFilters, type ActivityItem, type ActivityKind, type HistoryGroup, type SaveGame, type SavesFilters, type SavesSort,
} from './saves-browser';
import { errorMessage } from './ui-shared';

const kindLabels: Record<SaveKind, string> = {
  save: 'Save', rtc: 'Clock', state: 'State', statePreview: 'State preview', stateDisc: 'Disc note',
};
const statusLabels: Record<SessionStatus, string> = { complete: 'Complete', partial: 'Partial', interrupted: 'Interrupted' };
const activityKindLabels: Record<ActivityKind, string> = {
  backup: 'Manual backup', automatic: 'Automatic backup', preRestore: 'Pre-restore backup', restore: 'Restore',
};
const confidenceLabels: Record<RomMatch['confidence'], string> = { high: 'High', medium: 'Medium', low: 'Low', none: 'None' };
const outcomeLabels: Record<EntryOutcome, string> = {
  new: 'New', changed: 'Changed', unchanged: 'Unchanged', failed: 'Failed', missing: 'Missing from the card',
  notSelected: 'Not selected', notCopied: 'Not copied',
};
const EXPORT_PICKER = 'Choose where to export the save';

const restoreModeLabels: Record<RestoreMode, string> = {
  sameLine: 'Back to the same card, profile and save folder',
  sameFormat: 'The same game on another card, in the same save format',
};
const restoreActionLabels: Record<RestoreAction, string> = { add: 'Add', replace: 'Replace', unchanged: 'Unchanged' };
const restoreOutcomeLabels: Record<RestoreFileOutcome, string> = {
  written: 'Written', unchanged: 'Unchanged', rolledBack: 'Put back', notWritten: 'Not written', failed: 'Failed',
};
const restoreStatusLabels: Record<RestoreStatus | 'incomplete', string> = {
  restored: 'Restored', unchanged: 'Unchanged', rolledBack: 'Rolled back', failed: 'Failed', incomplete: 'Incomplete',
};
const restorePhaseLabels: Record<SaveRestoreProgress['phase'], string> = {
  backup: 'Backing up the files that will be replaced', restore: 'Writing files to the card', rollback: 'Putting files back as they were',
};

/** A destination card choice in the restore dialog; unusable cards stay listed with the reason. */
export interface RestoreCardOption { card: CardView; cardId: string; name: string; reason: string | null; }

/** Destination choices: registered cards and connected unregistered ones, usable only when registered and connected. */
export function restoreCardOptions(cards: CardView[]): RestoreCardOption[] {
  return cards
    .filter(card => card.registered || card.drive)
    .map(card => {
      const name = card.record?.name || card.drive?.label || card.drive?.name || 'Unnamed card';
      let reason: string | null = null;
      if (!card.registered || !card.cardId) reason = 'not registered';
      else if (card.status === 'disconnected' || !card.drive) reason = 'not connected';
      else if (card.status !== 'connected') reason = 'needs attention on SD Cards';
      return { card, cardId: card.cardId ?? '', name, reason };
    })
    .sort((a, b) => Number(!!a.reason) - Number(!!b.reason) || a.name.localeCompare(b.name));
}

const stemOf = (path: string) => {
  const name = path.slice(Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1);
  return name.lastIndexOf('.') > 0 ? name.slice(0, name.lastIndexOf('.')) : name;
};

/**
 * The Saves page: a game-first browser of the library's save history, with a
 * gamer switcher, and an Activity feed of backup sessions and restores. Everything shown comes from committed backups; owner edits (labels,
 * notes, pins, associations, removals from history) are append-only and never
 * change stored copies. Only a reviewed, confirmed restore writes to a card; the
 * backend owns its plan and backs up anything it replaces first.
 */
@Component({ selector: 'saves-page', imports: [RomThumbnail], templateUrl: './saves-page.html' })
export class SavesPage implements OnInit {
  /** The active library's ROM folder (`settings.left`), for artwork and association choices. */
  @Input() libraryFolder: string | null = null;
  @Input() systems: Systems = [];
  /** Card ID to preset in the card filter, e.g. from SD Cards' "View in Saves". */
  @Input() focusCard: string | null = null;
  /** Card ID to preselect as the restore destination, from SD Cards' "Restore a save…". */
  @Input() restoreCard: string | null = null;
  @Output() openCard = new EventEmitter<string>();
  @Output() activity = new EventEmitter<string>();

  private readonly backend = inject(Backend);
  private readonly platform = inject(NativePlatform);
  private readonly cd = inject(ChangeDetectorRef);

  readonly formatSize = formatSize;
  readonly formatCardTime = formatCardTime;
  readonly gamerBadge = gamerBadge;
  readonly maxLabel = MAX_SAVE_LABEL;
  readonly maxNote = MAX_SAVE_NOTE;

  overview: SavesOverview | null = null;
  loading = false;
  error = '';
  notice = '';
  catalogue: ListItem[] = [];
  private artByPath = new Map<string, string>();

  view: 'browse' | 'activity' = 'browse';
  /** The gamer switcher: '' shows every gamer's histories. */
  gamerFilter = '';
  filters: SavesFilters = emptySavesFilters();
  filtersOpen = false;
  sort: SavesSort = 'title';
  games: SaveGame[] = [];
  visibleCount = 0;

  activityFilters: ActivityFilters = emptyActivityFilters();
  activityItems: ActivityItem[] = [];
  visibleActivity: ActivityItem[] = [];

  /** The selected game; its histories are listed, but none is chosen until the owner selects one. */
  selectedGameKey: string | null = null;
  /** The selected history line. */
  selectedId: string | null = null;
  detail: SaveLineDetail | null = null;
  detailError = '';
  detailBusy = false;
  selectedVersions = new Set<string>();

  // Dialog state
  noteTarget: SaveVersion | null = null;
  noteLabel = '';
  noteText = '';
  notePinned = false;
  dialogError = '';
  working = false;
  exportTarget: SaveVersion | null = null;
  exportCompanions = true;
  exportReport: SaveExportReport | null = null;
  sessionView: SaveBackupSession | null = null;
  associateStep: 'choose' | 'review' = 'choose';
  associateQuery = '';
  associateSystem = '';
  associateChoice = '';
  removal: SaveRemovalPreview | null = null;

  // Restore dialog state
  restoreStep: 'choose' | 'reviewing' | 'review' | 'running' | 'report' | 'failed' = 'choose';
  restoreLine: SaveLine | null = null;
  restoreTarget: SaveVersion | null = null;
  restoreCards: RestoreCardOption[] | null = null;
  restoreCardsError = '';
  restoreCardId = '';
  restoreGamerId = '';
  restorePreview: SaveRestorePreview | null = null;
  restoreCrossConfirmed = false;
  restoreConfirmed = false;
  restoreProgress: SaveRestoreProgress | null = null;
  restoreReport: SaveRestoreReport | null = null;
  restoreError = '';
  restoreCancelPending = false;
  private restoreJob: number | null = null;
  private nextRestoreJob = 0;

  ngOnInit() {
    if (this.focusCard) { this.filters.card = this.focusCard; this.filtersOpen = true; }
    void this.load();
    if (this.restoreCard) void this.loadRestoreCards();
  }

  // ----- Loading -----

  /** Numbers loads so only the newest one updates the page when two overlap. */
  private loadRequest = 0;

  async load() {
    const request = ++this.loadRequest;
    this.loading = true;
    this.error = '';
    this.activity.emit('Reading save history…');
    this.cd.markForCheck();
    try {
      const [overview, catalogue] = await Promise.all([
        this.backend.call('list_saves'),
        this.libraryFolder ? this.backend.call('catalogue', { folder: this.libraryFolder }).catch(() => [] as ListItem[]) : Promise.resolve([]),
      ]);
      if (request !== this.loadRequest) return;
      this.overview = overview;
      this.catalogue = catalogue;
      this.artByPath = new Map(catalogue.filter(item => item.artwork).map(item => [`${item.system}/${item.path}`.toLowerCase(), item.artwork!]));
      if (this.filters.card && !overview.cards.some(card => card.cardId === this.filters.card)) {
        this.notice = 'No backups from this card yet. Showing every card.';
        this.filters.card = '';
      }
      this.activityItems = buildActivity(overview);
      this.recompute();
    } catch (error) {
      if (request === this.loadRequest) this.error = errorMessage(error);
    } finally {
      if (request === this.loadRequest) {
        this.loading = false;
        this.activity.emit('');
      }
      this.cd.markForCheck();
    }
  }

  /** Refresh: reload the overview and the selected history. */
  async refresh() {
    await this.load();
    if (this.selectedId) await this.reloadDetail();
  }

  /**
   * Rebuilds the game list and keeps the selection coherent: a history that no longer matches the gamer and
   * filters is deselected (so its restore actions disappear), and the selected game follows its history when an
   * association changes the game it belongs to.
   */
  recompute() {
    if (!this.overview) { this.games = []; this.visibleCount = 0; this.visibleActivity = []; return; }
    if (this.gamerFilter && !this.overview.gamers.some(gamer => gamer.id === this.gamerFilter)) this.gamerFilter = '';
    const lines = filterLines(this.overview, this.gamerFilter, this.filters);
    this.visibleCount = lines.length;
    this.games = buildGames(lines, rom => this.art(rom), this.sort);
    this.visibleActivity = filterActivity(this.activityItems, this.activityFilters);

    const selected = this.selectedId ? lines.find(line => line.id === this.selectedId) : undefined;
    if (selected) this.selectedGameKey = gameKey(selected);
    else if (this.selectedId) this.clearSelection();
    if (this.selectedGameKey && !this.game) this.selectedGameKey = null;
    this.autoSelectSingle();
  }

  /** A game with exactly one visible history has nothing to choose between, so that history opens. */
  private autoSelectSingle() {
    const game = this.game;
    if (game && !this.selectedId && game.lines.length === 1) void this.select(game.lines[0]);
  }

  setGamer(gamerId: string) {
    if (this.gamerFilter === gamerId) return;
    this.gamerFilter = gamerId;
    this.notice = '';
    this.recompute();
  }

  setFilter<K extends keyof SavesFilters>(key: K, value: SavesFilters[K]) {
    this.filters = { ...this.filters, [key]: value };
    this.notice = '';
    this.recompute();
  }

  setSort(sort: SavesSort) {
    this.sort = sort;
    this.recompute();
  }

  /** Clears the search and filters; the gamer switcher is kept. */
  clearFilters() {
    this.filters = emptySavesFilters();
    this.notice = '';
    this.recompute();
  }

  get activeFilters() { return activeFilterCount(this.filters); }
  get filtered() { return !!(this.filters.query.trim() || this.activeFilters); }

  setActivityFilter<K extends keyof ActivityFilters>(key: K, value: ActivityFilters[K]) {
    this.activityFilters = { ...this.activityFilters, [key]: value };
    this.recompute();
  }

  clearActivityFilters() {
    this.activityFilters = emptyActivityFilters();
    this.recompute();
  }

  get activityFiltered() {
    const f = this.activityFilters;
    return !!(f.kind || f.gamer || f.card || f.status);
  }

  get activityAttention() { return this.activityItems.filter(item => item.attention).length; }

  /** Cards in the activity feed, including restore destinations without backups of their own. */
  get activityCards() {
    const cards = new Map<string, string>();
    for (const item of this.activityItems) {
      const card = item.type === 'session' ? item.session.card : item.restore.card;
      if (!cards.has(card.cardId)) cards.set(card.cardId, card.name);
    }
    return [...cards].map(([cardId, name]) => ({ cardId, name, registered: this.isRegistered(cardId) }))
      .sort((a, b) => a.name.localeCompare(b.name));
  }

  /** Tabs: arrow keys, Home and End move between Browse saves and Activity. */
  onTabKeydown(event: KeyboardEvent) {
    const order = ['browse', 'activity'] as const;
    const index = order.indexOf(this.view);
    let next = index;
    if (event.key === 'ArrowRight') next = (index + 1) % order.length;
    else if (event.key === 'ArrowLeft') next = (index + order.length - 1) % order.length;
    else if (event.key === 'Home') next = 0;
    else if (event.key === 'End') next = order.length - 1;
    else return;
    event.preventDefault();
    this.view = order[next];
    this.cd.detectChanges();
    document.getElementById(`saves-tab-${this.view}`)?.focus();
  }

  // ----- Labels -----

  systemLabel(id: string) {
    if (!id) return 'Unknown system';
    return this.systems.find(([system]) => system === id)?.[1] ?? id;
  }
  get systemOptions() {
    const ids = new Set((this.overview?.lines ?? []).map(lineSystem).filter(Boolean));
    return [...ids].map(id => ({ id, label: this.systemLabel(id) })).sort((a, b) => a.label.localeCompare(b.label));
  }
  activityKindLabel(kind: ActivityKind) { return activityKindLabels[kind]; }
  /** A card that was registered at some point and is no longer: it appears in history but not the registry. */
  isRegistered(cardId: string) { return this.card(cardId)?.registered ?? true; }
  art(rom: LibraryRom | null) { return rom ? this.artByPath.get(`${rom.system}/${rom.path}`.toLowerCase()) ?? null : null; }
  gamer(id: string): SavesGamer | null { return this.overview?.gamers.find(gamer => gamer.id === id) ?? null; }
  gamerName(id: string) { return this.gamer(id)?.name ?? 'Unknown gamer'; }
  card(id: string): SavesCard | null { return this.overview?.cards.find(card => card.cardId === id) ?? null; }
  cardName(id: string) { return this.card(id)?.name ?? 'Unknown card'; }
  firmwareLabel(card: { firmware: SavesCard['firmware']; firmwareVersion: string | null }) {
    const label = firmwareOptions.find(option => option.id === card.firmware)?.label ?? 'Not set';
    return card.firmwareVersion ? `${label} ${card.firmwareVersion}` : label;
  }
  slotLabel(slot: SavesCard['slot']) { return cardSlots.find(option => option.id === slot)?.label ?? 'Unknown'; }
  kindLabel(kind: SaveKind) { return kindLabels[kind]; }
  saveSlot(line: { slot: string | null; autoSlot?: boolean }) {
    if (!line.slot) return '';
    return line.autoSlot ? 'auto-resume slot' : `slot ${line.slot}`;
  }
  typeLine(line: { kind: SaveKind; slot: string | null; autoSlot?: boolean }) {
    const slot = this.saveSlot(line);
    return slot ? `${this.kindLabel(line.kind)} · ${slot}` : this.kindLabel(line.kind);
  }
  statusLabel(status: SessionStatus) { return statusLabels[status]; }
  confidenceLabel(confidence: RomMatch['confidence']) { return confidenceLabels[confidence]; }
  outcomeLabel(outcome: EntryOutcome) { return outcomeLabels[outcome]; }
  matchLabel(line: SaveLine) {
    if (line.association) return 'Associated';
    if (line.romIdentity) return 'Verified ROM';
    return line.romStatus === 'ambiguous' ? 'More than one ROM fits' : 'Unmatched';
  }
  matchClass(line: SaveLine) { return line.romIdentity ? 'match' : line.association ? 'present' : 'warn'; }
  gamesLabel(count: number) { return `${count} ${count === 1 ? 'game' : 'games'}`; }
  historiesLabel(count: number) { return `${count} ${count === 1 ? 'history' : 'histories'}`; }
  gamersLabel(count: number) { return `${count} ${count === 1 ? 'gamer' : 'gamers'}`; }
  /** One history's source, as its selector row names it. */
  historyLabel(line: SaveLine) {
    const profile = line.subprofile || line.profile;
    return `${this.cardName(line.cardId)} · ${this.typeLine(line)}${profile ? ` · ${profile} profile` : ''}`;
  }
  modified(ms: number | null) { return ms === null ? 'Unknown' : new Date(ms).toLocaleString(); }
  versionsLabel(count: number) { return `${count} ${count === 1 ? 'version' : 'versions'}`; }
  romFileName(rom: LibraryRom) { return rom.path.slice(rom.path.lastIndexOf('/') + 1); }
  countsLine(session: Pick<SaveBackupSummary, 'counts'>) {
    const { counts } = session;
    const parts: [number, string][] = [
      [counts.new, 'new'], [counts.changed, 'changed'], [counts.unchanged, 'unchanged'], [counts.failed, 'failed'],
      [counts.missing, 'missing'], [counts.notCopied, 'not copied'],
    ];
    return parts.filter(([count]) => count > 0).map(([count, label]) => `${count} ${label}`).join(' · ') || 'No files';
  }
  sessionHeadline(session: SaveBackupSession) {
    switch (session.status) {
      case 'complete': return 'Complete. Every selected file was copied and verified.';
      case 'partial': return 'Partial. Some files could not be copied or the card could not be read in full. Copied files are kept.';
      case 'interrupted': return 'Interrupted. The backup stopped early; files copied before then are kept.';
    }
  }
  sessionEntries(session: SaveBackupSession) {
    return session.entries.filter(entry => entry.outcome !== 'notSelected');
  }

  // ----- Selection and detail -----

  get line(): SaveLine | null { return this.detail?.line ?? null; }

  get game(): SaveGame | null { return this.games.find(game => game.key === this.selectedGameKey) ?? null; }

  /** The selected game's histories, grouped by gamer. None of them is "the" correct save. */
  get historyGroups(): HistoryGroup[] {
    const game = this.game;
    return game && this.overview ? groupHistories(this.overview.gamers, game) : [];
  }

  selectGame(game: SaveGame) {
    if (this.selectedGameKey === game.key) return;
    this.selectedGameKey = game.key;
    this.clearSelection();
    this.autoSelectSingle();
  }

  async select(line: SaveLine) {
    if (this.selectedId === line.id && this.detail) return;
    this.selectedId = line.id;
    this.selectedVersions = new Set();
    this.detailError = '';
    this.detail = null;
    await this.reloadDetail();
  }

  /**
   * Shows a history in Browse saves from Activity. Filters that would hide it are cleared, and the gamer switcher
   * moves to its owner, so it is never shown under another gamer.
   */
  showLine(lineId: string) {
    const line = this.overview?.lines.find(item => item.id === lineId);
    if (!line) return;
    this.view = 'browse';
    this.filters = emptySavesFilters();
    this.gamerFilter = line.gamerId;
    this.selectedGameKey = gameKey(line);
    this.recompute();
    void this.select(line);
  }

  /** Shows one gamer's histories from one card in Browse saves, e.g. what a backup session covered. */
  showCardSaves(gamerId: string, cardId: string) {
    this.view = 'browse';
    this.filters = { ...emptySavesFilters(), card: this.overview?.cards.some(card => card.cardId === cardId) ? cardId : '' };
    this.filtersOpen = !!this.filters.card;
    this.gamerFilter = this.overview?.gamers.some(gamer => gamer.id === gamerId) ? gamerId : '';
    this.recompute();
  }

  hasLine(lineId: string) { return this.overview?.lines.some(line => line.id === lineId) ?? false; }

  clearSelection() {
    this.selectedId = null;
    this.detail = null;
    this.detailError = '';
    this.selectedVersions = new Set();
  }

  private async reloadDetail() {
    const id = this.selectedId;
    if (!id) return;
    this.detailBusy = true;
    this.cd.markForCheck();
    try {
      const detail = await this.backend.call('save_line', { lineId: id });
      if (this.selectedId === id) this.apply(detail);
    } catch (error) {
      if (this.selectedId === id) this.detailError = errorMessage(error);
    } finally {
      this.detailBusy = false;
      this.cd.markForCheck();
    }
  }

  /**
   * Updates a line in the overview and shows its fresh detail, unless another
   * line was selected while the request ran.
   */
  private apply(detail: SaveLineDetail) {
    if (detail.line.id === this.selectedId) {
      this.detail = detail;
      const visible = new Set(detail.versions.map(version => version.sessionId));
      this.selectedVersions = new Set([...this.selectedVersions].filter(id => visible.has(id)));
    }
    if (this.overview) {
      this.overview = { ...this.overview, lines: this.overview.lines.map(line => line.id === detail.line.id ? detail.line : line) };
      this.recompute();
    }
  }

  toggleVersion(sessionId: string, checked: boolean) {
    const next = new Set(this.selectedVersions);
    if (checked) next.add(sessionId); else next.delete(sessionId);
    this.selectedVersions = next;
  }

  /** Arrow, Home and End keys move between rows of the same list (games, or one game's histories) in visible order. */
  onRowKeydown(event: KeyboardEvent, scope: string, row: string) {
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
    const target = event.target as HTMLElement;
    const rows = Array.from(target.closest(scope)?.querySelectorAll<HTMLButtonElement>(row) ?? []);
    const index = rows.indexOf(target as HTMLButtonElement);
    if (index < 0) return;
    event.preventDefault();
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? rows.length - 1
      : Math.min(rows.length - 1, Math.max(0, index + (event.key === 'ArrowDown' ? 1 : -1)));
    rows[next].focus();
  }

  openCardPage(cardId: string) {
    if (this.card(cardId)?.registered) this.openCard.emit(cardId);
  }

  // ----- Dialog helpers -----

  private open(dialog: HTMLDialogElement) {
    this.dialogError = '';
    this.working = false;
    dialog.showModal();
  }

  /** Esc cannot close a dialog while its request is running. */
  onDialogCancel(event: Event) {
    if (this.working) event.preventDefault();
  }

  private async act<T>(work: () => Promise<T>): Promise<T | undefined> {
    if (this.working) return undefined;
    this.working = true;
    this.dialogError = '';
    this.cd.markForCheck();
    try {
      return await work();
    } catch (error) {
      this.dialogError = errorMessage(error);
      return undefined;
    } finally {
      this.working = false;
      this.cd.markForCheck();
    }
  }

  // ----- Label, note and pin -----

  openNote(version: SaveVersion, dialog: HTMLDialogElement) {
    this.noteTarget = version;
    this.noteLabel = version.label ?? '';
    this.noteText = version.note ?? '';
    this.notePinned = version.pinned;
    this.open(dialog);
  }

  async saveNote(dialog: HTMLDialogElement) {
    const line = this.line, version = this.noteTarget;
    if (!line || !version) return;
    const detail = await this.act(() => this.backend.call('annotate_save_version', {
      lineId: line.id, sessionId: version.sessionId, edit: { label: this.noteLabel || null, note: this.noteText || null, pinned: this.notePinned },
    }));
    if (detail) { this.apply(detail); dialog.close(); }
  }

  async togglePin(version: SaveVersion) {
    const line = this.line;
    if (!line || this.detailBusy) return;
    this.detailBusy = true;
    this.detailError = '';
    try {
      const detail = await this.backend.call('annotate_save_version', {
        lineId: line.id, sessionId: version.sessionId, edit: { label: version.label, note: version.note, pinned: !version.pinned },
      });
      this.apply(detail);
    } catch (error) {
      this.detailError = errorMessage(error);
    } finally {
      this.detailBusy = false;
      this.cd.markForCheck();
    }
  }

  // ----- Export -----

  openExport(version: SaveVersion, dialog: HTMLDialogElement) {
    this.exportTarget = version;
    this.exportCompanions = version.companions.length > 0;
    this.exportReport = null;
    this.open(dialog);
  }

  async chooseAndExport() {
    const line = this.line, version = this.exportTarget;
    if (!line || !version || this.working) return;
    this.dialogError = '';
    const destination = await this.platform.chooseFolder({ title: EXPORT_PICKER });
    if (!destination) return;
    const report = await this.act(() => this.backend.call('export_save', {
      lineId: line.id, sessionId: version.sessionId, includeCompanions: this.exportCompanions && version.companions.length > 0, destination,
    }));
    if (report) this.exportReport = report;
  }

  // ----- Session summary -----

  async openSession(gamerId: string, sessionId: string, dialog: HTMLDialogElement) {
    this.sessionView = null;
    this.open(dialog);
    const session = await this.act(() => this.backend.call('save_session', { gamerId, sessionId }));
    if (session) this.sessionView = session;
  }

  // ----- Association -----

  get associateOptions() {
    const query = this.associateQuery.trim().toLowerCase();
    return this.catalogue
      .filter(item => (!this.associateSystem || item.system === this.associateSystem) && (!query || item.path.toLowerCase().includes(query)))
      .slice(0, 200);
  }
  get associateSystems() {
    return [...new Set(this.catalogue.map(item => item.system))].map(id => ({ id, label: this.systemLabel(id) }))
      .sort((a, b) => a.label.localeCompare(b.label));
  }
  get associateRom(): LibraryRom | null {
    const [system, ...rest] = this.associateChoice.split('/');
    const path = rest.join('/');
    return this.catalogue.some(item => item.system === system && item.path === path) ? { system, path } : null;
  }
  romTitle(rom: LibraryRom) { return stemOf(rom.path); }

  openAssociate(dialog: HTMLDialogElement) {
    const line = this.line;
    if (!line || line.romIdentity) return;
    this.associateStep = 'choose';
    this.associateQuery = '';
    const system = line.system ?? '';
    this.associateSystem = this.catalogue.some(item => item.system === system) ? system : '';
    this.associateChoice = line.association ? `${line.association.rom.system}/${line.association.rom.path}` : '';
    this.open(dialog);
  }

  reviewAssociation() {
    if (this.associateRom) { this.associateStep = 'review'; this.dialogError = ''; }
  }

  async confirmAssociation(dialog: HTMLDialogElement) {
    const line = this.line, rom = this.associateRom;
    if (!line || !rom) return;
    const detail = await this.act(() => this.backend.call('associate_save', { lineId: line.id, rom }));
    if (detail) {
      this.apply(detail);
      dialog.close();
      this.notice = `This save now shows as ${detail.line.title}. The detected name is kept.`
        + (this.selectedId ? '' : ' It no longer matches the current filters.');
    }
  }

  async clearAssociation() {
    const line = this.line;
    if (!line?.association || this.detailBusy) return;
    this.detailBusy = true;
    this.detailError = '';
    try {
      this.apply(await this.backend.call('associate_save', { lineId: line.id, rom: null }));
      this.notice = 'The ROM association was cleared.';
    } catch (error) {
      this.detailError = errorMessage(error);
    } finally {
      this.detailBusy = false;
      this.cd.markForCheck();
    }
  }

  // ----- Restore -----

  get restoreGamers() { return (this.overview?.gamers ?? []).filter(gamer => !gamer.archived); }
  get restoreOption(): RestoreCardOption | null { return this.restoreCards?.find(option => option.cardId === this.restoreCardId) ?? null; }
  /** The card's default gamer for restores: assigned, active and not shared. */
  restoreDefaultGamer(option: RestoreCardOption | null) {
    const gamer = option?.card.gamer;
    return gamer?.state === 'ok' && !gamer.shared && gamer.gamerId && this.restoreGamers.some(item => item.id === gamer.gamerId) ? gamer.gamerId : null;
  }
  /** The destination banner after SD Cards' "Restore a save…". */
  get restoreDestinationName() {
    return this.restoreCard ? this.restoreCards?.find(option => option.cardId === this.restoreCard)?.name ?? null : null;
  }
  get restoreRunning() { return this.restoreJob !== null; }
  get canRunRestore() {
    const preview = this.restorePreview;
    return !!preview?.planId && !preview.blocked && this.restoreConfirmed && (!preview.destination.crossGamer || this.restoreCrossConfirmed);
  }
  restoreModeLabel(mode: RestoreMode | null) { return mode ? restoreModeLabels[mode] : 'Not available'; }
  restoreActionLabel(action: RestoreAction) { return restoreActionLabels[action]; }
  restoreOutcomeLabel(outcome: RestoreFileOutcome) { return restoreOutcomeLabels[outcome]; }
  restoreStatusLabel(status: RestoreStatus | 'incomplete') { return restoreStatusLabels[status]; }
  restorePhaseLabel(phase: SaveRestoreProgress['phase']) { return restorePhaseLabels[phase]; }
  restoreStatusClass(status: RestoreStatus | 'incomplete') { return status === 'restored' ? 'match' : status === 'unchanged' ? 'present' : 'warn'; }
  restoreHeadline(report: SaveRestoreReport, preview: SaveRestorePreview) {
    const card = preview.destination.cardName, gamer = preview.destination.gamer.name;
    switch (report.status) {
      case 'restored': return `Restored to ${card} for ${gamer}. Every file was written and verified.`;
      case 'unchanged': return `Nothing needed writing: ${card} already holds this version.`;
      case 'rolledBack': return 'The restore was undone. Every file it wrote was put back as it was.';
      case 'failed': return 'The restore failed, and some files could not be put back.';
    }
  }
  restoreModeShort(mode: RestoreMode) { return mode === 'sameLine' ? 'same card' : 'another card'; }
  isPreRestore(sessionId: string) { return this.overview?.sessions.some(session => session.id === sessionId && session.purpose === 'preRestore') ?? false; }
  isAutomatic(sessionId: string) { return this.overview?.sessions.some(session => session.id === sessionId && session.purpose === 'automatic') ?? false; }

  private async loadRestoreCards() {
    this.restoreCardsError = '';
    try {
      this.restoreCards = restoreCardOptions((await this.backend.call('list_cards')).cards);
    } catch (error) {
      this.restoreCards = [];
      this.restoreCardsError = errorMessage(error);
    }
    this.cd.markForCheck();
  }

  private focusIn(dialog: HTMLDialogElement, selector: string) {
    this.cd.detectChanges();
    setTimeout(() => dialog.querySelector<HTMLElement>(selector)?.focus());
  }

  async openRestore(version: SaveVersion, dialog: HTMLDialogElement) {
    const line = this.line;
    if (!line) return;
    this.restoreLine = line;
    this.restoreTarget = version;
    this.restoreStep = 'choose';
    this.restorePreview = null;
    this.restoreReport = null;
    this.restoreProgress = null;
    this.restoreError = '';
    this.restoreCardId = '';
    this.restoreGamerId = '';
    this.restoreCards = null;
    dialog.showModal();
    await this.loadRestoreCards();
    const usable = (id: string | null) => this.restoreCards?.find(option => option.cardId === id && !option.reason)?.cardId;
    this.restoreCardId = usable(this.restoreCard) ?? usable(line.cardId) ?? '';
    this.restoreGamerId = this.restoreDefaultGamer(this.restoreOption) ?? '';
    this.cd.markForCheck();
  }

  chooseRestoreCard(cardId: string) {
    this.restoreCardId = cardId;
    this.restoreGamerId = this.restoreDefaultGamer(this.restoreOption) ?? '';
    this.restoreError = '';
  }

  onRestoreCancel(event: Event) {
    if (this.restoreRunning) event.preventDefault();
  }

  onRestoreClose() {
    if (this.restoreRunning) void this.cancelRestore();
  }

  restoreBack(dialog: HTMLDialogElement) {
    this.restoreStep = 'choose';
    this.restorePreview = null;
    this.restoreError = '';
    this.focusIn(dialog, '#restore-card');
  }

  private beginRestore(step: 'reviewing' | 'running', label: string) {
    const job = ++this.nextRestoreJob;
    this.restoreJob = job;
    this.restoreStep = step;
    this.restoreError = '';
    this.restoreCancelPending = false;
    this.activity.emit(label);
    this.cd.markForCheck();
    return job;
  }

  private endRestore(job: number) {
    if (this.restoreJob === job) {
      this.restoreJob = null;
      this.restoreCancelPending = false;
    }
    this.activity.emit('');
    this.cd.markForCheck();
  }

  async reviewRestore(dialog: HTMLDialogElement) {
    const line = this.restoreLine, version = this.restoreTarget;
    if (!line || !version || !this.restoreCardId || !this.restoreGamerId || this.restoreRunning) return;
    const job = this.beginRestore('reviewing', 'Reviewing the restore…');
    try {
      const preview = await this.backend.call('preview_save_restore', {
        lineId: line.id, sessionId: version.sessionId, cardId: this.restoreCardId, gamerId: this.restoreGamerId,
        request: { custom: [], retroarch: null, verifyRoms: false }, jobId: job,
      });
      if (this.restoreJob !== job) return;
      this.restorePreview = preview;
      this.restoreCrossConfirmed = false;
      this.restoreConfirmed = false;
      this.restoreStep = 'review';
      this.focusIn(dialog, '#restore-review-title');
    } catch (error) {
      if (this.restoreJob === job) {
        this.restoreError = errorMessage(error);
        this.restoreStep = 'choose';
      }
    } finally {
      this.endRestore(job);
    }
  }

  async runRestore(dialog: HTMLDialogElement) {
    const preview = this.restorePreview;
    if (!preview?.planId || !this.canRunRestore || this.restoreRunning) return;
    const job = this.beginRestore('running', 'Restoring the save…');
    this.restoreProgress = null;
    try {
      const report = await this.backend.call('run_save_restore', {
        planId: preview.planId, confirmGamerId: preview.destination.gamer.id, crossGamerConfirmed: this.restoreCrossConfirmed, jobId: job,
        progress: update => { this.restoreProgress = update; this.cd.markForCheck(); },
      });
      if (this.restoreJob !== job) return;
      this.restoreReport = report;
      this.restoreStep = 'report';
      this.focusIn(dialog, '#restore-report-status');
    } catch (error) {
      if (this.restoreJob === job) {
        this.restoreError = errorMessage(error);
        this.restoreStep = 'failed';
        this.focusIn(dialog, '#restore-failed-status');
      }
    } finally {
      this.endRestore(job);
      void this.refresh();
    }
  }

  async cancelRestore() {
    const job = this.restoreJob;
    if (job === null || this.restoreCancelPending) return;
    this.restoreCancelPending = true;
    try {
      // False means the job is not running (yet or any more); Cancel stays available.
      const accepted = await this.backend.call('cancel_save_restore', { jobId: job });
      if (!accepted && this.restoreJob === job) this.restoreCancelPending = false;
    } catch (error) {
      this.restoreCancelPending = false;
      this.restoreError = `Could not cancel. ${errorMessage(error)}`;
    }
    this.cd.markForCheck();
  }

  /** A blocked restore offers export of the same version instead. */
  exportInstead(restoreDialog: HTMLDialogElement, exportDialog: HTMLDialogElement) {
    const version = this.restoreTarget;
    restoreDialog.close();
    if (version && this.line?.id === this.restoreLine?.id) this.openExport(version, exportDialog);
  }

  /** Opens the session that holds the files a restore replaced. */
  viewPreRestore(gamerId: string, sessionId: string, sessionDialog: HTMLDialogElement, from?: HTMLDialogElement) {
    from?.close();
    void this.openSession(gamerId, sessionId, sessionDialog);
  }

  // ----- Removal from history -----

  async openRemoval(dialog: HTMLDialogElement) {
    const line = this.line;
    if (!line || !this.selectedVersions.size) return;
    this.removal = null;
    this.open(dialog);
    const preview = await this.act(() => this.backend.call('preview_save_removal', { lineId: line.id, sessionIds: [...this.selectedVersions] }));
    if (preview) this.removal = preview;
  }

  version(sessionId: string) { return this.detail?.versions.find(version => version.sessionId === sessionId) ?? null; }

  async confirmRemoval(dialog: HTMLDialogElement) {
    const preview = this.removal;
    if (!preview?.removable.length) return;
    const detail = await this.act(() => this.backend.call('remove_save_versions', { token: preview.token }));
    if (detail) {
      this.selectedVersions = new Set();
      this.apply(detail);
      dialog.close();
      const count = preview.removable.length;
      this.notice = `${count} ${count === 1 ? 'version was' : 'versions were'} removed from this history. Stored copies stay in the library until retention cleanup.`;
    }
  }

  onRemovalClose() {
    this.removal = null;
  }
}
