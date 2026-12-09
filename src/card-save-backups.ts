import { ChangeDetectorRef, Component, EventEmitter, inject, Input, OnChanges, Output, SimpleChanges } from '@angular/core';
import { Backend } from './backend/backend';
import {
  formatSize, type EntryOutcome, type SaveBackupHistory, type SaveBackupPreview, type SaveBackupProgress, type SaveBackupSession,
  type SaveBackupSummary, type SessionEntry, type SessionStatus,
} from './backend/save-backup';
import type { SaveDiscovery, SaveDiscoveryStatus, SaveFile, SaveKind } from './backend/save-discovery';
import { formatCardTime, type CardView } from './cards-shared';
import { gamerBadge, type Gamer } from './gamers-shared';
import { errorMessage } from './ui-shared';

/** One save or state slot: a primary file and its companions, selected together. */
export interface SaveGroup {
  id: string; primary: SaveFile; files: SaveFile[]; family: 'save' | 'state'; size: number; selected: boolean;
}

type Step = 'gamer' | 'finding' | 'review' | 'running' | 'report' | 'failed';

const kindLabels: Record<SaveKind, string> = {
  save: 'Save', rtc: 'Clock', state: 'State', statePreview: 'Preview', stateDisc: 'Disc note',
};

const statusLabels: Record<SessionStatus, string> = { complete: 'Complete', partial: 'Partial', interrupted: 'Interrupted' };

const discoveryMessages: Record<Exclude<SaveDiscoveryStatus, 'scanned'>, string> = {
  noSaveFolders: 'None of the save folders this firmware uses exist on the card yet.',
  inaccessible: 'The card\'s save folders could not be read safely. See the issues below.',
  unsupported: 'No save layout is verified for this card\'s firmware yet, so its saves cannot be backed up.',
  unknownFirmware: 'The card has no firmware in its details. Edit the card details and choose its firmware first.',
  needsConfiguration: 'This firmware keeps its save folders in RetroArch settings, which backups cannot read yet.',
};

/** Groups discovered files by save group. Inactive firmware profiles start unselected. */
export function saveGroups(discovery: SaveDiscovery): SaveGroup[] {
  const groups = new Map<string, SaveFile[]>();
  for (const file of discovery.files) groups.set(file.group, [...groups.get(file.group) ?? [], file]);
  return [...groups.entries()].map(([id, files]) => {
    const primary = files.find(file => file.primary) ?? files[0];
    const family = primary.kind === 'save' || primary.kind === 'rtc' ? 'save' : 'state';
    return {
      id, primary, files, family, size: files.reduce((sum, file) => sum + file.size, 0),
      selected: primary.subprofile !== 'inactive',
    } satisfies SaveGroup;
  }).sort((a, b) => a.family.localeCompare(b.family) || a.primary.name.localeCompare(b.primary.name) || a.id.localeCompare(b.id));
}

/**
 * The Save backups section of a card's workspace: recent sessions from this
 * card and the reviewed manual backup dialog (gamer, review, progress, report).
 * Backups only read the card; they write to the library's Saves folder.
 */
@Component({ selector: 'card-save-backups', templateUrl: './card-save-backups.html' })
export class CardSaveBackups implements OnChanges {
  @Input({ required: true }) card!: CardView;
  /** Every gamer of the active library, archived ones included (for history names). */
  @Input() gamers: Gamer[] = [];
  /** A managed library is open and its Saves catalog is usable. */
  @Input() usable = false;
  /** Why gamers are unavailable, when `usable` is false. */
  @Input() problem = '';
  /** Another card job is running. */
  @Input() disabled = false;
  /** Changes when an automatic backup of this card finishes, so the history reloads. */
  @Input() refreshKey = '';
  @Output() activity = new EventEmitter<string>();
  /** Open this card's history on the Saves page. */
  @Output() viewSaves = new EventEmitter<string>();
  /** Open the Saves page with this card preselected as the restore destination. */
  @Output() restoreSave = new EventEmitter<string>();

  private readonly backend = inject(Backend);
  private readonly cd = inject(ChangeDetectorRef);

  readonly formatSize = formatSize;
  readonly formatCardTime = formatCardTime;
  readonly gamerBadge = gamerBadge;

  history: SaveBackupHistory | null = null;
  historyError = '';
  step: Step = 'gamer';
  gamerChoice = '';
  verifyRoms = false;
  preview: SaveBackupPreview | null = null;
  groups: SaveGroup[] = [];
  progress: SaveBackupProgress | null = null;
  report: SaveBackupSession | null = null;
  error = '';
  cancelPending = false;
  private job: number | null = null;
  private nextJob = 0;
  private loadedFor: string | null = null;

  ngOnChanges(changes: SimpleChanges) {
    const key = this.usable && this.card.registered ? this.card.cardId : null;
    if ((changes['card'] || changes['usable']) && key !== this.loadedFor) void this.loadHistory();
    else if (changes['refreshKey'] && !changes['refreshKey'].firstChange && key) void this.loadHistory();
  }

  get assignable() { return this.gamers.filter(gamer => !gamer.archived); }
  /** The card's default gamer: assigned, active and not shared. */
  get defaultGamerId() {
    const gamer = this.card.gamer;
    return gamer?.state === 'ok' && !gamer.shared ? gamer.gamerId : null;
  }
  get defaultGamerName() { return this.gamers.find(gamer => gamer.id === this.defaultGamerId)?.name ?? null; }
  get canBackUp() {
    return this.usable && this.card.registered && this.card.status === 'connected' && !!this.card.drive && this.assignable.length > 0;
  }
  /** Restores need a connected, registered card; the Saves page reviews and runs them. */
  get canRestore() { return this.usable && this.card.registered && this.card.status === 'connected' && !!this.card.drive; }
  get running() { return this.job !== null; }

  gamerName(id: string) { return this.gamers.find(gamer => gamer.id === id)?.name ?? 'Unknown gamer'; }
  statusLabel(status: SessionStatus) { return statusLabels[status]; }
  statusClass(status: SessionStatus) { return status === 'complete' ? 'match' : 'warn'; }
  kindLabel(kind: SaveKind) { return kindLabels[kind]; }
  discoveryMessage(status: SaveDiscoveryStatus) { return status === 'scanned' ? '' : discoveryMessages[status]; }
  /** "3 new · 1 changed · 2 unchanged" for the parts of a session that happened. */
  countsLine(session: Pick<SaveBackupSummary, 'counts'>) {
    const { counts } = session;
    const parts: [number, string][] = [
      [counts.new, 'new'], [counts.changed, 'changed'], [counts.unchanged, 'unchanged'], [counts.failed, 'failed'],
      [counts.missing, 'missing from the card'], [counts.notCopied, 'not copied'],
    ];
    return parts.filter(([count]) => count > 0).map(([count, label]) => `${count} ${label}`).join(' · ') || 'No files';
  }
  romLabel(file: SaveFile) {
    if (file.rom.status === 'matched') {
      const path = file.rom.candidates[0]?.path ?? '';
      return path.slice(path.lastIndexOf('/') + 1);
    }
    return file.rom.status === 'ambiguous' ? 'More than one ROM fits' : 'No matching ROM';
  }
  companions(group: SaveGroup) {
    return group.files.filter(file => file !== group.primary).map(file => this.kindLabel(file.kind)).join(', ');
  }
  slotLabel(file: SaveFile) {
    if (!file.slot) return '';
    return file.autoSlot ? 'auto-resume slot' : `slot ${file.slot}`;
  }

  // ----- Selection -----

  familyGroups(family: 'save' | 'state') { return this.groups.filter(group => group.family === family); }
  familyState(family: 'save' | 'state') {
    const groups = this.familyGroups(family);
    const selected = groups.filter(group => group.selected).length;
    return { all: groups.length > 0 && selected === groups.length, some: selected > 0 && selected < groups.length, count: groups.length };
  }
  setFamily(family: 'save' | 'state', selected: boolean) {
    for (const group of this.familyGroups(family)) group.selected = selected;
  }
  get selectedGroups() { return this.groups.filter(group => group.selected); }
  get selectedBytes() { return this.selectedGroups.reduce((sum, group) => sum + group.size, 0); }
  get selectedFiles() { return this.selectedGroups.reduce((sum, group) => sum + group.files.length, 0); }

  // ----- Report -----

  reportEntries(outcome: EntryOutcome): SessionEntry[] {
    return this.report?.entries.filter(entry => entry.outcome === outcome) ?? [];
  }
  reportHeadline(session: SaveBackupSession) {
    const name = this.gamerName(session.gamerId);
    switch (session.status) {
      case 'complete': return `Backup complete for ${name}. Every selected file was copied and verified.`;
      case 'partial': return `Backup finished for ${name}, but some files could not be copied. Copied files are kept.`;
      case 'interrupted': return `The backup stopped early. Files copied before then are kept for ${name}.`;
    }
  }

  // ----- History -----

  async loadHistory() {
    const cardId = this.usable && this.card.registered ? this.card.cardId : null;
    this.loadedFor = cardId;
    this.history = null;
    this.historyError = '';
    if (!cardId) return;
    try {
      const history = await this.backend.call('card_save_backups', { cardId });
      if (this.loadedFor === cardId) this.history = history;
    } catch (error) {
      if (this.loadedFor === cardId) this.historyError = errorMessage(error);
    }
    this.cd.markForCheck();
  }

  // ----- Dialog -----

  open(dialog: HTMLDialogElement) {
    if (!this.canBackUp || this.disabled) return;
    this.step = 'gamer';
    this.gamerChoice = this.defaultGamerId ?? '';
    this.preview = null;
    this.groups = [];
    this.progress = null;
    this.report = null;
    this.error = '';
    dialog.showModal();
  }

  /** Esc and the close button cannot dismiss the dialog while a job is running. */
  onCancel(event: Event) {
    if (this.running) event.preventDefault();
  }

  onClose() {
    if (this.running) void this.cancel();
  }

  back() {
    this.step = 'gamer';
    this.preview = null;
    this.groups = [];
    this.error = '';
  }

  private begin(step: Step, label: string) {
    const job = ++this.nextJob;
    this.job = job;
    this.step = step;
    this.error = '';
    this.cancelPending = false;
    this.activity.emit(label);
    this.cd.markForCheck();
    return job;
  }

  private end(job: number) {
    if (this.job === job) {
      this.job = null;
      this.cancelPending = false;
    }
    this.activity.emit('');
    this.cd.markForCheck();
  }

  async find() {
    const cardId = this.card.cardId;
    if (!cardId || !this.gamerChoice || this.running) return;
    const job = this.begin('finding', 'Finding saves on the card…');
    try {
      const preview = await this.backend.call('preview_save_backup', {
        cardId, gamerId: this.gamerChoice, request: { custom: [], retroarch: null, verifyRoms: this.verifyRoms }, jobId: job,
      });
      if (this.job !== job) return;
      this.preview = preview;
      this.groups = saveGroups(preview.discovery);
      this.step = 'review';
    } catch (error) {
      if (this.job === job) {
        this.error = errorMessage(error);
        this.step = 'gamer';
      }
    } finally {
      this.end(job);
    }
  }

  async start() {
    const preview = this.preview;
    const selected = this.selectedGroups.flatMap(group => group.files.map(file => file.path));
    if (!preview || !selected.length || this.running) return;
    const job = this.begin('running', 'Backing up saves…');
    this.progress = { done: 0, total: selected.length, path: null, bytes: 0 };
    try {
      const report = await this.backend.call('run_save_backup', {
        planId: preview.planId, gamerId: preview.gamer.id, selected, jobId: job,
        progress: update => { this.progress = update; this.cd.markForCheck(); },
      });
      if (this.job !== job) return;
      this.report = report;
      this.step = 'report';
    } catch (error) {
      if (this.job === job) {
        this.error = errorMessage(error);
        this.step = 'failed';
      }
    } finally {
      this.end(job);
      void this.loadHistory();
    }
  }

  async cancel() {
    const job = this.job;
    if (job === null || this.cancelPending) return;
    this.cancelPending = true;
    try {
      // False means the job is not running (yet or any more); Cancel stays available.
      const accepted = await this.backend.call('cancel_save_backup', { jobId: job });
      if (!accepted && this.job === job) this.cancelPending = false;
    } catch (error) {
      this.cancelPending = false;
      this.error = `Could not cancel. ${errorMessage(error)}`;
    }
    this.cd.markForCheck();
  }
}
