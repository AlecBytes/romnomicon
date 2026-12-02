import { ChangeDetectorRef, Component, EventEmitter, inject, Input, OnInit, Output } from '@angular/core';
import { Backend, NativePlatform } from './backend/backend';
import type { ListItem, Systems } from './backend/contracts';
import { formatSize, type SaveBackupSession, type SaveBackupSummary, type EntryOutcome, type SessionStatus } from './backend/save-backup';
import type { RomMatch, SaveKind } from './backend/save-discovery';
import {
  MAX_SAVE_LABEL, MAX_SAVE_NOTE, type LibraryRom, type SaveExportReport, type SaveLine, type SaveLineDetail, type SaveRemovalPreview,
  type SavesCard, type SavesGamer, type SavesOverview, type SaveVersion,
} from './backend/saves-library';
import { cardSlots, firmwareOptions, formatCardTime } from './cards-shared';
import { gamerBadge } from './gamers-shared';
import { RomThumbnail } from './rom-thumbnail';

export type SaveTypeFilter = '' | 'saves' | 'states';
export type SaveMatchFilter = '' | 'matched' | 'unmatched' | 'associated';

export interface SavesFilters {
  query: string; gamer: string; system: string; card: string; type: SaveTypeFilter; match: SaveMatchFilter;
}

export interface SaveGame { key: string; title: string; art: string | null; lines: SaveLine[]; }
export interface SaveSystemGroup { id: string; label: string; games: SaveGame[]; }
export interface SaveGamerGroup { gamer: SavesGamer; systems: SaveSystemGroup[]; count: number; }

const kindLabels: Record<SaveKind, string> = {
  save: 'Save', rtc: 'Clock', state: 'State', statePreview: 'State preview', stateDisc: 'Disc note',
};
const statusLabels: Record<SessionStatus, string> = { complete: 'Complete', partial: 'Partial', interrupted: 'Interrupted' };
const confidenceLabels: Record<RomMatch['confidence'], string> = { high: 'High', medium: 'Medium', low: 'Low', none: 'None' };
const outcomeLabels: Record<EntryOutcome, string> = {
  new: 'New', changed: 'Changed', unchanged: 'Unchanged', failed: 'Failed', missing: 'Missing from the card',
  notSelected: 'Not selected', notCopied: 'Not copied',
};
const EXPORT_PICKER = 'Choose where to export the save';

const stemOf = (path: string) => {
  const name = path.slice(Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1);
  return name.lastIndexOf('.') > 0 ? name.slice(0, name.lastIndexOf('.')) : name;
};

/** The system a line belongs to: its library ROM, verified identity or the firmware's folder. */
export function lineSystem(line: SaveLine) {
  return line.libraryRom?.system ?? line.romIdentity?.system ?? line.system ?? '';
}

/** Lines of one game share this key: the library ROM, else the verified ROM, else the system and title. */
export function gameKey(line: SaveLine) {
  if (line.libraryRom) return `rom:${line.libraryRom.system}/${line.libraryRom.path}`.toLowerCase();
  if (line.romIdentity) return `id:${line.romIdentity.system}|${line.romIdentity.sha1}`.toLowerCase();
  return `name:${lineSystem(line)}|${line.title}`.toLowerCase();
}

export function isStateKind(kind: SaveKind) {
  return kind === 'state' || kind === 'statePreview' || kind === 'stateDisc';
}

/** Applies the Saves page filters; text search covers title, detected name, path, card and gamer. */
export function filterLines(overview: SavesOverview, filters: SavesFilters): SaveLine[] {
  const query = filters.query.trim().toLowerCase();
  const cards = new Map(overview.cards.map(card => [card.cardId, card.name]));
  const gamers = new Map(overview.gamers.map(gamer => [gamer.id, gamer.name]));
  return overview.lines.filter(line => {
    if (filters.gamer && line.gamerId !== filters.gamer) return false;
    if (filters.system && lineSystem(line) !== filters.system) return false;
    if (filters.card && line.cardId !== filters.card) return false;
    if (filters.type === 'saves' && isStateKind(line.kind)) return false;
    if (filters.type === 'states' && !isStateKind(line.kind)) return false;
    if (filters.match === 'matched' && !line.romIdentity) return false;
    if (filters.match === 'unmatched' && (line.romIdentity || line.association)) return false;
    if (filters.match === 'associated' && !line.association) return false;
    if (!query) return true;
    return [line.title, line.name, line.path, cards.get(line.cardId) ?? '', gamers.get(line.gamerId) ?? '']
      .some(text => text.toLowerCase().includes(query));
  });
}

/** Groups lines by gamer (catalog order), then system and game; each card or profile stays its own line. */
export function groupLines(overview: SavesOverview, lines: SaveLine[], systemLabel: (id: string) => string,
  art: (rom: LibraryRom | null) => string | null): SaveGamerGroup[] {
  return overview.gamers.flatMap(gamer => {
    const own = lines.filter(line => line.gamerId === gamer.id);
    if (!own.length) return [];
    const systems = new Map<string, Map<string, SaveGame>>();
    for (const line of own) {
      const system = lineSystem(line);
      const games = systems.get(system) ?? new Map<string, SaveGame>();
      systems.set(system, games);
      const key = gameKey(line);
      const game = games.get(key) ?? { key, title: line.title, art: art(line.libraryRom), lines: [] };
      game.lines.push(line);
      games.set(key, game);
    }
    const groups = [...systems.entries()].map(([id, games]) => ({
      id, label: id ? systemLabel(id) : 'Unknown system',
      games: [...games.values()].sort((a, b) => a.title.localeCompare(b.title)),
    })).sort((a, b) => a.label.localeCompare(b.label));
    return [{ gamer, systems: groups, count: own.length }];
  });
}

/**
 * The Saves page: the library's save history across gamers, cards and
 * sessions. Everything shown comes from committed backups; owner edits (labels,
 * notes, pins, associations, removals from history) are append-only and never
 * change stored copies. Nothing here writes to a card; restore arrives later.
 */
@Component({ selector: 'saves-page', imports: [RomThumbnail], templateUrl: './saves-page.html' })
export class SavesPage implements OnInit {
  /** The active library's ROM folder (`settings.left`), for artwork and association choices. */
  @Input() libraryFolder: string | null = null;
  @Input() systems: Systems = [];
  /** Card ID to preset in the card filter, e.g. from SD Cards' "View in Saves". */
  @Input() focusCard: string | null = null;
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

  view: 'saves' | 'sessions' = 'saves';
  filters: SavesFilters = { query: '', gamer: '', system: '', card: '', type: '', match: '' };
  groups: SaveGamerGroup[] = [];
  visibleCount = 0;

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

  ngOnInit() {
    if (this.focusCard) this.filters.card = this.focusCard;
    void this.load();
  }

  // ----- Loading -----

  async load() {
    this.loading = true;
    this.error = '';
    this.activity.emit('Reading save history…');
    this.cd.markForCheck();
    try {
      const [overview, catalogue] = await Promise.all([
        this.backend.call('list_saves'),
        this.libraryFolder ? this.backend.call('catalogue', { folder: this.libraryFolder }).catch(() => [] as ListItem[]) : Promise.resolve([]),
      ]);
      this.overview = overview;
      this.catalogue = catalogue;
      this.artByPath = new Map(catalogue.filter(item => item.artwork).map(item => [`${item.system}/${item.path}`.toLowerCase(), item.artwork!]));
      if (this.filters.card && !overview.cards.some(card => card.cardId === this.filters.card)) {
        this.notice = 'No backups from this card yet. Showing every card.';
        this.filters.card = '';
      }
      this.recompute();
      if (this.selectedId && !overview.lines.some(line => line.id === this.selectedId)) this.clearSelection();
    } catch (error) {
      this.error = String(error);
    } finally {
      this.loading = false;
      this.activity.emit('');
      this.cd.markForCheck();
    }
  }

  recompute() {
    if (!this.overview) { this.groups = []; this.visibleCount = 0; return; }
    const lines = filterLines(this.overview, this.filters);
    this.visibleCount = lines.length;
    this.groups = groupLines(this.overview, lines, id => this.systemLabel(id), rom => this.art(rom));
  }

  setFilter<K extends keyof SavesFilters>(key: K, value: SavesFilters[K]) {
    this.filters = { ...this.filters, [key]: value };
    this.notice = '';
    this.recompute();
  }

  clearFilters() {
    this.filters = { query: '', gamer: '', system: '', card: '', type: '', match: '' };
    this.notice = '';
    this.recompute();
  }

  get filtered() {
    const f = this.filters;
    return !!(f.query.trim() || f.gamer || f.system || f.card || f.type || f.match);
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

  /** Other history lines of the same game (any gamer, card or profile). None of them is "the" correct save. */
  get related(): SaveLine[] {
    const line = this.line;
    if (!line || !this.overview) return [];
    const key = gameKey(line);
    return this.overview.lines.filter(other => other.id !== line.id && gameKey(other) === key);
  }

  async select(line: SaveLine) {
    if (this.selectedId === line.id && this.detail) return;
    this.selectedId = line.id;
    this.selectedVersions = new Set();
    this.detailError = '';
    this.detail = null;
    await this.reloadDetail();
  }

  selectById(id: string) {
    const line = this.overview?.lines.find(item => item.id === id);
    if (line) void this.select(line);
  }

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
      if (this.selectedId === id) this.detailError = String(error);
    } finally {
      this.detailBusy = false;
      this.cd.markForCheck();
    }
  }

  /** Shows a fresh detail and updates its line in the overview. */
  private apply(detail: SaveLineDetail) {
    this.detail = detail;
    const visible = new Set(detail.versions.map(version => version.sessionId));
    this.selectedVersions = new Set([...this.selectedVersions].filter(id => visible.has(id)));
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

  /** Arrow, Home and End keys move between save rows in visible order. */
  onRowKeydown(event: KeyboardEvent) {
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
    const target = event.target as HTMLElement;
    const rows = Array.from(target.closest('.saves-navigator')?.querySelectorAll<HTMLButtonElement>('.save-line-row') ?? []);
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
      this.dialogError = String(error);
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
      this.detailError = String(error);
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
      this.notice = `This save now shows as ${detail.line.title}. The detected name is kept.`;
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
      this.detailError = String(error);
    } finally {
      this.detailBusy = false;
      this.cd.markForCheck();
    }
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
