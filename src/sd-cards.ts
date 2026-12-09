import { afterNextRender, ChangeDetectorRef, Component, ElementRef, EventEmitter, HostListener, inject, Injector, Input, OnDestroy, OnInit, Output } from '@angular/core';
import { Backend, DemoMode, NativePlatform } from './backend/backend';
import type { AutoBackupAttempt, AutoBackupCardStatus, AutoBackupOutcome, SaveAutomationStatus } from './backend/save-automation';
import {
  cardRoles, cardSlots, driveLetter, ejectCard, firmwareOptions, formatBytes, formatCardCapacity, formatCardTime,
  type CardFile, type CardRecord, type CardSaveResult, type CardsOverview, type CardStatus, type CardView,
  type CompareHandoff, type DeviceProfile, type Drive, type FirmwareDetection,
} from './cards-shared';
import { CardSaveBackups } from './card-save-backups';
import { gamerBadge, type Gamer, type GamersOverview } from './gamers-shared';
import { errorMessage } from './ui-shared';

interface ListOption { id: string; name: string; items?: { system: string }[]; }

function iconBlobUrl(dataUrl: string): string | null {
  const match = /^data:(image\/(?:x-icon|png));base64,([A-Za-z0-9+/=]+)$/.exec(dataUrl);
  if (!match) return null;
  try {
    const bytes = Uint8Array.from(atob(match[2]), char => char.charCodeAt(0));
    return URL.createObjectURL(new Blob([bytes], { type: match[1] }));
  } catch {
    return null;
  }
}

type CardGroupId = 'connected' | 'unregistered' | 'disconnected';
interface CardGroup { id: CardGroupId; label: string; cards: CardView[]; }
const groupLabels: Record<CardGroupId, string> = { connected: 'Connected', unregistered: 'Unregistered', disconnected: 'Disconnected' };

/** Storage figures for the selected card; values are null when Windows reported nothing. */
interface StorageFacts { state: 'live' | 'lastKnown' | 'unknown'; used: string | null; free: string | null; total: string | null; percent: number | null; }

/** How often the page refreshes automatic backup status while it is open. */
export const AUTOMATION_POLL_MS = 3000;

const autoStateLabels: Record<AutoBackupCardStatus['state'], string> = {
  idle: 'Waiting for the card to be connected',
  queued: 'Queued until another job finishes',
  running: 'Backing up now…',
  waitingForConnection: 'Done for this connection. Runs again the next time the card is connected.',
};

const autoOutcomeLabels: Record<AutoBackupOutcome, string> = {
  backedUp: 'Backed up', unchanged: 'No changes', partial: 'Partly backed up', interrupted: 'Interrupted', skipped: 'Skipped', failed: 'Failed',
};

const statusLabels: Record<CardStatus, string> = {
  connected: 'Connected', disconnected: 'Disconnected', unregistered: 'Not registered',
  duplicate: 'Duplicate card ID', identityChanged: 'Identity changed', invalidMarker: 'Unreadable card details',
};

/**
 * SD Cards page: a card navigator (search, groups, selection) and one selected-card
 * workspace with details, identity conflicts, storage, default ROM list, Explorer,
 * eject and the Compare handoff. Selection is presentation state only.
 */
@Component({ selector: 'sd-cards', imports: [CardSaveBackups], templateUrl: './sd-cards.html' })
export class SdCards implements OnInit, OnDestroy {
  @Input() devices: Record<string, DeviceProfile> = {};
  @Input() lists: ListOption[] = [];
  @Input() hasLibrary = false;
  /** Card key to select and focus when the page opens, e.g. from Compare's "Manage in SD Cards". */
  @Input() focusKey: string | null = null;
  @Output() activity = new EventEmitter<string>();
  /** Card details or registration changed devices or bindings in local settings. */
  @Output() settingsChanged = new EventEmitter<void>();
  @Output() compare = new EventEmitter<CompareHandoff>();
  @Output() importFrom = new EventEmitter<string>();
  @Output() ejected = new EventEmitter<string>();
  /** Open the Saves page filtered to this card ID. */
  @Output() viewSaves = new EventEmitter<string>();
  /** Open the Saves page filtered to this card ID, with the card preselected as the restore destination. */
  @Output() restoreSaves = new EventEmitter<string>();
  private readonly cd = inject(ChangeDetectorRef);
  private readonly injector = inject(Injector);
  private readonly backend = inject(Backend);
  private readonly platform = inject(NativePlatform);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  /** Present only in the web demo, which can simulate removing and inserting cards. */
  readonly demo = inject(DemoMode, { optional: true });

  readonly firmwareOptions = firmwareOptions;
  readonly cardSlots = cardSlots;
  readonly cardRoles = cardRoles;
  readonly formatCardTime = formatCardTime;
  readonly formatBytes = formatBytes;
  readonly driveLetter = driveLetter;
  readonly gamerBadge = gamerBadge;

  overview: CardsOverview | null = null;
  /** Automatic backup status, refreshed every few seconds while the page is open. */
  automation: SaveAutomationStatus | null = null;
  private pollTimer: ReturnType<typeof setInterval> | null = null;
  private polling = false;
  private destroyed = false;
  /** The active library's gamers; `null` without a library. */
  gamers: GamersOverview | null = null;
  /** Gamer chosen in the details dialog; applied after the card details save. */
  cardGamerChoice = '';
  busy = '';
  error = '';
  notice = '';
  /** Card whose details editor, new-ID, eject or forget dialog is open. */
  target: CardView | null = null;
  cardDraft: CardRecord | null = null;
  cardDeviceChoice = '';
  cardRevision: string | null = null;
  cardDialogError = '';
  romRootSuggestion: string | null = null;
  /** Registration of a card without details starts by choosing Scan Card or Manual Registration. */
  registrationStep: 'choose' | 'scanning' | 'form' = 'form';
  scanResult: FirmwareDetection | null = null;
  scanError = '';
  /** Form fields prefilled by the scan, marked until the owner changes them. */
  detected = new Set<'firmware' | 'firmwareVersion' | 'romRoot'>();
  /** True while registering a card that is not registered on this PC. */
  registering = false;
  /** The card's existing details, to tell an unchanged re-registration from an edit. */
  original: string | null = null;
  private scanJob: number | null = null;
  private nextScanJob = 0;
  scanCancelPending = false;

  /** Navigator search text; filters rows but never changes the remembered selection. */
  search = '';
  /** Key of the selected card. Reconciled after each reload by key, then by validated volume identity. */
  selectedKey: string | null = null;
  /** Windows volume identity of the selected card while it was mounted. */
  private selectedIdentity: string | null = null;
  menuOpen = false;

  get cards() { return this.overview?.cards ?? []; }
  get registeredCount() { return this.cards.filter(card => card.registered).length; }
  get connectedCount() { return this.cards.filter(card => card.drive).length; }

  get filtered() {
    const query = this.search.trim().toLowerCase();
    if (!query) return this.cards;
    return this.cards.filter(card => [
      this.title(card), card.record ? this.device(card) : '', card.record ? this.firmware(card) : '',
      card.drive ? driveLetter(card.drive.root) : '', this.statusLabel(card), card.gamer?.name ?? '',
    ].some(text => text.toLowerCase().includes(query)));
  }

  /** Visible cards grouped as Connected, Unregistered and Disconnected; empty groups are omitted. */
  get groups(): CardGroup[] {
    const groups: Record<CardGroupId, CardView[]> = { connected: [], unregistered: [], disconnected: [] };
    for (const card of this.filtered) groups[this.groupOf(card)].push(card);
    return (Object.keys(groups) as CardGroupId[])
      .filter(id => groups[id].length)
      .map(id => ({ id, label: groupLabels[id], cards: groups[id] }));
  }

  private groupOf(card: CardView): CardGroupId {
    return !card.drive ? 'disconnected' : card.registered ? 'connected' : 'unregistered';
  }

  /** The remembered card if visible, otherwise the first visible connected, then mounted, then offline card. */
  get selected(): CardView | null {
    const visible = this.filtered;
    return visible.find(card => card.key === this.selectedKey)
      ?? visible.find(card => card.status === 'connected')
      ?? visible.find(card => card.drive)
      ?? visible[0]
      ?? null;
  }

  select(card: CardView) {
    this.selectedKey = card.key;
    this.selectedIdentity = card.drive?.identity ?? null;
    this.menuOpen = false;
  }

  /** Arrow, Home and End keys move focus between navigator rows in visible order. */
  onRowKeydown(event: KeyboardEvent) {
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
    const rows = Array.from(this.host.nativeElement.querySelectorAll<HTMLButtonElement>('.card-nav-row'));
    const index = rows.indexOf(event.target as HTMLButtonElement);
    if (index < 0) return;
    event.preventDefault();
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? rows.length - 1
      : Math.min(rows.length - 1, Math.max(0, index + (event.key === 'ArrowDown' ? 1 : -1)));
    rows[next].focus();
  }

  // ----- Overflow menu -----

  /** Edit details is offered only for a healthy registered card, as before the redesign. */
  canEdit(card: CardView) { return this.canEditDetails(card) && card.status === 'connected'; }
  hasMenu(card: CardView) { return this.canEdit(card) || !!card.drive || card.registered; }

  toggleMenu() {
    if (this.menuOpen) { this.closeMenu(); return; }
    this.menuOpen = true;
    afterNextRender(() => this.menuItems()[0]?.focus(), { injector: this.injector });
  }

  /**
   * Closes the menu. Menu items call this before their action so focus is back on the
   * trigger and a dialog opened by the action restores focus to a live control.
   */
  closeMenu(returnFocus = true) {
    if (!this.menuOpen) return;
    this.menuOpen = false;
    if (returnFocus) this.host.nativeElement.querySelector<HTMLElement>('.card-menu-trigger')?.focus();
  }

  private menuItems() {
    return Array.from(this.host.nativeElement.querySelectorAll<HTMLButtonElement>('.card-menu [role="menuitem"]:not(:disabled)'));
  }

  onMenuKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); this.closeMenu(); return; }
    if (event.key === 'Tab') { this.closeMenu(false); return; }
    if (!['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(event.key)) return;
    const items = this.menuItems();
    if (!items.length) return;
    event.preventDefault();
    const index = items.indexOf(document.activeElement as HTMLButtonElement);
    const next = event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1
      : (index + (event.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length;
    items[next].focus();
  }

  @HostListener('document:click', ['$event'])
  onDocumentClick(event: MouseEvent) {
    if (this.menuOpen && !(event.target as Element | null)?.closest('.card-menu-wrap')) this.closeMenu(false);
  }

  ngOnInit() {
    void this.refresh();
    this.pollTimer = setInterval(() => void this.pollAutomation(), AUTOMATION_POLL_MS);
  }

  /** Runs one page job at a time. Resolves to whether the job ran and succeeded. */
  async run(label: string, work: () => Promise<void>): Promise<boolean> {
    if (this.busy) return false;
    this.busy = label;
    this.error = '';
    this.notice = '';
    this.activity.emit(label);
    this.cd.markForCheck();
    try { await work(); return true; }
    catch (error) { this.error = errorMessage(error); return false; }
    finally { this.busy = ''; this.activity.emit(''); this.cd.markForCheck(); }
  }

  refresh() {
    return this.run('Detecting SD cards…', async () => {
      await this.load();
      const focus = this.focusKey;
      if (focus) {
        this.focusKey = null;
        const card = this.cards.find(item => item.key === focus);
        if (card) { this.search = ''; this.select(card); }
        afterNextRender(() => document.getElementById(this.rowId(focus))?.focus(), { injector: this.injector });
      }
    });
  }

  private async load() {
    const [overview, gamers] = await Promise.all([
      this.backend.call('list_cards'),
      this.hasLibrary ? this.backend.call('list_gamers').catch((error): GamersOverview => ({
        libraryId: null, state: 'unavailable', gamers: [], owner: null, error: errorMessage(error), warning: null,
      })) : Promise.resolve(null),
    ]);
    this.gamers = gamers;
    void this.pollAutomation();
    this.revokeIcons();
    for (const card of overview.cards) {
      const url = card.drive?.icon ? iconBlobUrl(card.drive.icon) : null;
      if (url) this.icons.set(card.key, url);
    }
    this.overview = overview;
    this.menuOpen = false;
    this.reconcileSelection(overview.cards);
  }

  /**
   * Keeps the selection on the same card after a reload. A changed key (registration
   * or a new card ID) is followed only through the backend-reported volume identity,
   * never by name, position or drive letter; otherwise the fallback selection applies.
   */
  private reconcileSelection(cards: CardView[]) {
    const kept = cards.find(card => card.key === this.selectedKey)
      ?? (this.selectedIdentity ? cards.find(card => card.drive?.identity === this.selectedIdentity) : undefined);
    this.selectedKey = kept?.key ?? null;
    this.selectedIdentity = kept?.drive?.identity ?? null;
  }

  /** Volume icons as blob URLs; the app's content policy does not allow `data:` images. */
  private readonly icons = new Map<string, string>();
  icon(card: CardView) { return this.icons.get(card.key) ?? null; }
  private revokeIcons() {
    for (const url of this.icons.values()) URL.revokeObjectURL(url);
    this.icons.clear();
  }
  ngOnDestroy() {
    this.destroyed = true;
    this.revokeIcons();
    if (this.pollTimer !== null) clearInterval(this.pollTimer);
    this.pollTimer = null;
  }

  rowId(key: string) { return 'card-' + key.replace(/[^A-Za-z0-9_-]/g, '_'); }
  statusLabel(card: CardView) { return statusLabels[card.status]; }
  statusClass(card: CardView) {
    return card.status === 'connected' ? 'match'
      : card.status === 'disconnected' || card.status === 'unregistered' ? '' : 'warn';
  }
  title(card: CardView) {
    return card.record?.name || card.drive?.name || card.drive?.label || (card.drive ? driveLetter(card.drive.root) : 'Registered card');
  }
  device(card: CardView) {
    const device = card.record?.device;
    return device ? `${device.name}${device.variant ? ` (${device.variant})` : ''}` : 'Not set';
  }
  firmware(card: CardView) {
    const label = firmwareOptions.find(option => option.id === card.record?.firmware)?.label ?? 'Not set';
    return card.record?.firmwareVersion ? `${label} (${card.record.firmwareVersion})` : label;
  }
  slot(card: CardView) {
    return cardSlots.find(option => option.id === card.record?.slot)?.label ?? 'Unknown';
  }
  role(card: CardView) {
    return cardRoles.find(option => option.id === card.record?.role)?.label ?? 'Unknown';
  }
  capacity(card: CardView) { return card.storage ? formatCardCapacity(card.storage.total) : ''; }
  usedPercent(card: CardView) {
    const storage = card.storage;
    if (!storage || storage.available === null || !storage.total) return null;
    return Math.round(((storage.total - storage.available) / storage.total) * 100);
  }
  storageFacts(card: CardView): StorageFacts {
    const storage = card.storage;
    if (!storage) return { state: 'unknown', used: null, free: null, total: null, percent: null };
    const available = storage.available;
    return {
      state: storage.live ? 'live' : 'lastKnown',
      used: available === null ? null : formatBytes(storage.total - available),
      free: available === null ? null : formatBytes(available),
      total: formatCardCapacity(storage.total),
      percent: this.usedPercent(card),
    };
  }
  /** Navigator subtitle: firmware and live drive letter, or the last-seen date while offline. */
  rowSubtitle(card: CardView) {
    if (!card.drive) return card.lastSeenAt ? `Last seen ${new Date(card.lastSeenAt).toLocaleDateString()}` : 'Not seen on this PC yet';
    const firmware = card.record?.firmware ? this.profileLabel(card.record.firmware) : '';
    return [firmware, driveLetter(card.drive.root)].filter(Boolean).join(' · ');
  }
  defaultListValue(card: CardView) { return card.defaultList?.state === 'ok' ? card.defaultList.id : ''; }
  /** "N ROMs in N systems" for the card's valid default list, otherwise empty. */
  defaultListSummary(card: CardView) {
    const list = this.lists.find(option => option.id === this.defaultListValue(card));
    if (!list) return '';
    const items = list.items ?? [];
    const systems = new Set(items.map(item => item.system)).size;
    return `${items.length.toLocaleString()} ${items.length === 1 ? 'ROM' : 'ROMs'} in ${systems} ${systems === 1 ? 'system' : 'systems'}`;
  }
  defaultListWarning(card: CardView) {
    const list = card.defaultList;
    if (!list || list.state === 'ok') return '';
    if (list.state === 'archived') return `The default list${list.name ? ` “${list.name}”` : ''} was deleted. Choose another list or clear it.`;
    if (list.state === 'missing') return 'The default list no longer exists in this library. Choose another list or clear it.';
    return 'The library is unavailable, so the default list could not be checked.';
  }
  canEditDetails(card: CardView) {
    return !!card.drive && (card.status === 'connected' || card.status === 'unregistered' && card.drive.metadata.status === 'missing');
  }

  // ----- Default list -----

  async setDefaultList(card: CardView, select: HTMLSelectElement) {
    const cardId = card.cardId;
    if (!cardId) return;
    const listId = select.value;
    const saved = await this.run('Saving default ROM list…', async () => {
      await this.backend.call('set_card_default_list', { cardId, listId: listId || null });
      await this.load();
      this.notice = listId ? 'Default ROM list saved.' : 'Default ROM list cleared.';
    });
    // A refused choice leaves the bound value unchanged, so Angular would not reset the control.
    if (!saved) select.value = this.defaultListValue(card);
  }

  // ----- Gamer assignment -----

  /** Active gamers that can be assigned. */
  get assignableGamers(): Gamer[] { return this.gamers?.gamers.filter(gamer => !gamer.archived) ?? []; }
  /** Gamers can be assigned when the active library's Saves catalog is ready or not created yet. */
  get gamersUsable() { return this.gamers?.state === 'ready' || this.gamers?.state === 'missing'; }
  /** Relays a save backup's activity label to the app without blocking this page's own jobs. */
  backupActivity(label: string) { this.activity.emit(label); }
  gamersProblem() {
    const gamers = this.gamers;
    if (!gamers) return '';
    if (gamers.state === 'foreignLibrary') return "The library's Saves catalog belongs to another library. Review it in Settings > Gamers.";
    return gamers.error ? `Gamers are unavailable: ${gamers.error}` : 'Gamers are unavailable.';
  }
  gamerValue(card: CardView) { return card.gamer?.state === 'ok' ? card.gamer.gamerId ?? '' : ''; }
  gamerWarning(card: CardView) {
    const gamer = card.gamer;
    if (!gamer) return '';
    switch (gamer.state) {
      case 'archived': return `${gamer.name ?? 'The assigned gamer'} is archived. Restore them in Settings or choose another gamer.`;
      case 'missing': return 'The assigned gamer no longer exists in this library. Choose another gamer or clear the assignment.';
      case 'unavailable': return "The library's Saves catalog is unavailable, so the assigned gamer could not be checked.";
      default: return '';
    }
  }
  autoBackupNote(card: CardView) {
    switch (card.gamer?.autoBackup) {
      case 'needsConfirmation': return 'The card identity changed since automatic backups were allowed. Confirm them again to keep them on.';
      case 'blocked': return 'Automatic backups are blocked until the card identity and gamer are valid.';
      default: return '';
    }
  }
  canAutoBackup(card: CardView) {
    return card.gamer?.state === 'ok' && !card.gamer.shared && card.status !== 'duplicate' && card.status !== 'identityChanged';
  }

  private async assignGamer(card: CardView, gamerId: string | null, shared: boolean, autoBackup: boolean, success: string) {
    const cardId = card.cardId;
    if (!cardId) return false;
    return this.run('Saving gamer assignment…', async () => {
      await this.backend.call('set_card_gamer', { cardId, gamerId, shared, autoBackup });
      await this.load();
      this.notice = success;
    });
  }

  /** The gamer select's value for the stored assignment, including an archived or missing gamer. */
  private gamerSelectValue(card: CardView) {
    return card.gamer?.gamerId && card.gamer.state !== 'ok' ? '__current__' : this.gamerValue(card);
  }

  async setGamer(card: CardView, select: HTMLSelectElement) {
    const gamerId = select.value;
    const name = this.assignableGamers.find(gamer => gamer.id === gamerId)?.name;
    const reset = !!card.gamer && card.gamer.autoBackup !== 'off' && (card.gamer.gamerId ?? '') !== gamerId;
    const saved = await this.assignGamer(card, gamerId || null, card.gamer?.shared ?? false, false,
      (name ? `${name} is now this card's gamer.` : 'The card is now unassigned.')
      + (reset ? ' Automatic backups were turned off; allow them again to confirm the new gamer.' : ''));
    if (!saved) select.value = this.gamerSelectValue(card);
  }

  async setShared(card: CardView, checkbox: HTMLInputElement) {
    const shared = checkbox.checked;
    // Keep the current gamer even when archived or missing; the backend refuses those instead of dropping them.
    const gamerId = card.gamer?.gamerId ?? null;
    const saved = await this.assignGamer(card, gamerId, shared, false,
      shared ? 'This card is marked as shared. Backups from it are manual only.' : 'This card is no longer marked as shared.');
    if (!saved) checkbox.checked = !shared;
  }

  /** Allows or stops automatic backups; `checkbox` is reset when the change is refused. */
  async setAutoBackup(card: CardView, enabled: boolean, checkbox?: HTMLInputElement) {
    const gamerId = card.gamer?.gamerId ?? null;
    const saved = await this.assignGamer(card, gamerId, false, enabled,
      enabled ? `Automatic backups are allowed for ${card.gamer?.name ?? 'this gamer'} on this card.` : 'Automatic backups are off for this card.');
    if (!saved && checkbox) checkbox.checked = !enabled;
  }

  // ----- Automatic backups -----

  /** Refreshes automatic backup status quietly; failures leave the last status in place. */
  async pollAutomation() {
    if (!this.hasLibrary || this.polling || this.destroyed) return;
    this.polling = true;
    try {
      this.automation = await this.backend.call('save_automation_status');
    } catch {
      // The next poll tries again; nothing on the page depends on it.
    } finally {
      this.polling = false;
      this.cd.markForCheck();
    }
  }

  autoStatus(card: CardView): AutoBackupCardStatus | null {
    return this.automation?.cards.find(item => item.cardId === card.cardId) ?? null;
  }
  autoStateLabel(status: AutoBackupCardStatus, card: CardView) {
    if (status.state === 'idle' && card.drive) return 'Ready for the next connection';
    return autoStateLabels[status.state];
  }
  autoOutcomeLabel(attempt: AutoBackupAttempt) { return autoOutcomeLabels[attempt.outcome]; }
  autoOutcomeClass(attempt: AutoBackupAttempt) {
    return attempt.outcome === 'backedUp' || attempt.outcome === 'unchanged' ? 'match' : attempt.outcome === 'skipped' ? '' : 'warn';
  }
  /** Changes when a new attempt finishes, so the card's backup history reloads. */
  autoRefreshKey(card: CardView) { return this.autoStatus(card)?.lastAttempt?.at ?? ''; }
  canBackUpNow(card: CardView) {
    const state = this.autoStatus(card)?.state;
    return card.gamer?.autoBackup === 'ready' && card.status === 'connected' && !!card.drive && state !== 'queued' && state !== 'running';
  }

  backUpNow(card: CardView) {
    const cardId = card.cardId;
    if (!cardId) return;
    return this.run('Starting an automatic backup…', async () => {
      this.automation = await this.backend.call('retry_auto_backup', { cardId });
      this.notice = `An automatic backup of ${this.title(card)} started. Its status updates here.`;
    });
  }

  /** Demo only: simulates removing or inserting the card, then moves focus to the opposite control. */
  simulateConnection(card: CardView, connected: boolean) {
    const cardId = card.cardId;
    const demo = this.demo;
    if (!cardId || !demo) return;
    return this.run(connected ? 'Inserting the card…' : 'Removing the card…', async () => {
      await demo.setCardConnected(cardId, connected);
      await this.load();
      this.notice = connected
        ? `${this.title(card)} was inserted (simulated).${card.gamer?.autoBackup === 'ready' ? ' An automatic backup starts.' : ''}`
        : `${this.title(card)} was removed (simulated).`;
      afterNextRender(() => document.getElementById('demo-connection-toggle')?.focus(), { injector: this.injector });
    });
  }

  // ----- Card details -----

  get cardDeviceOptions() {
    const options = Object.entries(this.devices).map(([id, profile]) => ({ id, ...profile }));
    const device = this.cardDraft?.device;
    if (device?.id && !options.some(option => option.id === device.id)) {
      options.push({ id: device.id, name: device.name || 'Imported device', variant: device.variant });
    }
    return options.sort((left, right) => `${left.name} ${left.variant}`.localeCompare(`${right.name} ${right.variant}`));
  }

  chooseCardDevice(choice: string) {
    const card = this.cardDraft;
    if (!card) return;
    this.cardDeviceChoice = choice;
    if (!choice) { card.device = null; return; }
    if (choice === '__new__') { card.device = { id: '', name: '', variant: '' }; return; }
    const profile = this.devices[choice]
      ?? (card.device?.id === choice ? { name: card.device.name, variant: card.device.variant } : null);
    if (profile) card.device = { id: choice, name: profile.name, variant: profile.variant };
  }

  private relativeToCard(drive: Drive, folder: string | null) {
    if (!folder || !folder.toLowerCase().startsWith(drive.root.toLowerCase())) return null;
    return folder.slice(drive.root.length).replace(/\\/g, '/').replace(/^\/+|\/+$/g, '');
  }

  openDetails(card: CardView, dialog: HTMLDialogElement) {
    const drive = card.drive;
    if (!drive) return;
    return this.run('Reading card details…', async () => {
      const file = await this.backend.call('inspect_card', { root: drive.root, identity: drive.identity });
      const suggested = await this.backend.call('resolve_sd_folder', { root: drive.root, identity: drive.identity, fallback: null })
        .catch(() => null);
      this.target = card;
      this.romRootSuggestion = this.relativeToCard(drive, suggested);
      this.cardRevision = file.revision;
      this.cardDialogError = file.error ?? '';
      this.scanResult = null;
      this.scanError = '';
      this.detected.clear();
      this.registering = file.status === 'missing' || (file.status === 'valid' && !card.registered);
      // Registration never restores an earlier assignment; editing shows the current one.
      this.cardGamerChoice = this.registering ? '' : this.gamerValue(card);
      this.registrationStep = this.registering ? 'choose' : 'form';
      this.original = file.status === 'valid' ? JSON.stringify(file.record) : null;
      if (file.status === 'valid' && file.record) {
        this.cardDraft = {
          ...file.record, firmwareVersion: file.record.firmwareVersion ?? null,
          device: file.record.device ? { ...file.record.device } : null,
        };
        this.cardDeviceChoice = file.record.device?.id ?? '';
      } else if (file.status === 'missing') {
        this.cardDraft = {
          schemaVersion: 2, cardId: '', name: drive.name.trim(), device: null, firmware: null, firmwareVersion: null,
          slot: 'unknown', role: 'unknown', romRoot: this.romRootSuggestion ?? '', notes: '',
          createdAt: '', lastSyncedAt: null,
        };
        this.cardDeviceChoice = '';
      } else {
        this.cardDraft = null;
        this.cardDeviceChoice = '';
      }
      dialog.showModal();
    });
  }

  manualRegistration() {
    this.registrationStep = 'form';
  }

  /** Read-only firmware scan, started only by the owner while registering. */
  async scanCard() {
    const drive = this.target?.drive;
    const draft = this.cardDraft;
    if (!drive || !draft || this.busy || this.registrationStep !== 'choose') return;
    const job = ++this.nextScanJob;
    this.scanJob = job;
    this.registrationStep = 'scanning';
    this.scanResult = null;
    this.scanError = '';
    this.busy = 'Scanning the card…';
    this.activity.emit(this.busy);
    this.cd.markForCheck();
    try {
      const result = await this.backend.call('detect_card_firmware', { root: drive.root, identity: drive.identity, jobId: job });
      if (this.scanJob !== job || this.cardDraft !== draft) return;
      this.scanResult = result;
      this.prefill(draft, result);
    } catch (error) {
      if (this.scanJob === job) this.scanError = errorMessage(error);
    } finally {
      if (this.scanJob === job) {
        this.scanJob = null;
        this.scanCancelPending = false;
        this.registrationStep = 'form';
        this.busy = '';
        this.activity.emit('');
      }
      this.cd.markForCheck();
    }
  }

  private prefill(draft: CardRecord, result: FirmwareDetection) {
    this.detected.clear();
    if (result.status !== 'match') return;
    if (result.profile) {
      draft.firmware = result.profile;
      this.detected.add('firmware');
    }
    if (result.firmwareVersion) {
      draft.firmwareVersion = result.firmwareVersion;
      this.detected.add('firmwareVersion');
    }
    if (result.romRoot) {
      draft.romRoot = result.romRoot;
      this.detected.add('romRoot');
    }
  }

  async cancelScan() {
    const job = this.scanJob;
    if (job === null || this.scanCancelPending) return;
    this.scanCancelPending = true;
    try {
      // False means the job is not running (yet or any more); Cancel stays available.
      const accepted = await this.backend.call('cancel_firmware_scan', { jobId: job });
      if (!accepted && this.scanJob === job) this.scanCancelPending = false;
    } catch (error) {
      this.scanCancelPending = false;
      this.scanError = `Could not cancel the scan. ${errorMessage(error)}`;
    }
    this.cd.markForCheck();
  }

  /** Closing the dialog during a scan cancels it; nothing is registered. */
  onDetailsClose() {
    if (this.scanJob !== null) void this.cancelScan();
  }

  edited(field: 'firmware' | 'firmwareVersion' | 'romRoot') {
    this.detected.delete(field);
  }

  /** A card-relative folder as a Windows path from the card root, e.g. `\Roms`. */
  cardPath(relative: string) {
    return '\\' + relative.replace(/\//g, '\\');
  }

  profileLabel(profile: string | null) {
    return firmwareOptions.find(option => option.id === profile)?.label ?? 'Not set';
  }

  scanHeadline(result: FirmwareDetection) {
    if (result.status === 'match') return `Found ${result.candidates[0]?.label ?? 'a known firmware'}. Check the prefilled fields before registering.`;
    if (result.status === 'ambiguous') return 'The scan found evidence that does not identify one supported firmware, so nothing was selected. Choose the details manually.';
    return 'No known firmware was found. Enter the details manually.';
  }

  browseRomRoot() {
    const drive = this.target?.drive;
    const card = this.cardDraft;
    if (!drive || !card) return;
    return this.run('Choosing the ROM folder…', async () => {
      const folder = await this.platform.chooseFolder({ defaultPath: drive.root, title: 'Choose the ROM folder on this card' });
      if (typeof folder !== 'string') return;
      const relative = this.relativeToCard(drive, folder);
      if (relative === null) throw new Error(`Choose a folder on ${driveLetter(drive.root)}.`);
      card.romRoot = relative;
      this.edited('romRoot');
    });
  }

  saveDetails(dialog: HTMLDialogElement) {
    const drive = this.target?.drive;
    const record = this.cardDraft;
    if (!drive || !record) return;
    const registering = this.registering;
    const card = this.target;
    const gamerId = this.cardGamerChoice;
    const gamerChanged = this.gamersUsable && gamerId !== (registering || !card ? '' : this.gamerValue(card));
    return this.run('Saving card details…', async () => {
      if (registering && this.original !== null && JSON.stringify(record) === this.original) {
        // Re-registering unchanged details only links the card to this PC; nothing is written.
        await this.backend.call('accept_card_identity', { root: drive.root, identity: drive.identity });
        dialog.close();
        await this.finishWrite(await this.applyDialogGamer(record.cardId, gamerId, gamerChanged, card), 'Card registered on this PC.');
        return;
      }
      const result = await this.backend.call('save_card_metadata', {
        root: drive.root, identity: drive.identity, record, expectedRevision: this.cardRevision,
      });
      dialog.close();
      const assigned = await this.applyDialogGamer(result.file.record?.cardId ?? record.cardId, gamerId, gamerChanged, card);
      await this.finishWrite([result.warning, assigned].filter(Boolean).join(' ') || null,
        registering ? 'Card registered and its details verified.' : 'Card details saved and verified.');
    });
  }

  /** Applies the dialog's gamer choice after the card details saved; returns a warning on failure. */
  private async applyDialogGamer(cardId: string, gamerId: string, changed: boolean, card: CardView | null): Promise<string | null> {
    if (!changed || !cardId) return null;
    try {
      await this.backend.call('set_card_gamer', { cardId, gamerId: gamerId || null, shared: card?.gamer?.shared ?? false, autoBackup: false });
      return null;
    } catch (error) {
      return `The card details were saved, but the gamer could not be assigned: ${errorMessage(error)} Choose the gamer on the card page to retry.`;
    }
  }

  private async finishWrite(warning: string | null, success: string) {
    const warnings = warning ? [warning] : [];
    this.settingsChanged.emit();
    try { await this.load(); }
    catch (error) { warnings.push(`The card list could not be refreshed: ${errorMessage(error)} Use Refresh to reload it.`); }
    this.notice = warnings.length ? `${success} Warning: ${warnings.join(' ')}` : success;
  }

  // ----- Registration and identity -----

  register(card: CardView, detailsDialog: HTMLDialogElement) {
    const drive = card.drive;
    if (!drive) return;
    return this.openDetails(card, detailsDialog);
  }

  acceptIdentity(card: CardView, success = 'This Windows volume identity is now associated with the card.') {
    const drive = card.drive;
    if (!drive) return;
    return this.run('Confirming card identity…', async () => {
      await this.backend.call('accept_card_identity', { root: drive.root, identity: drive.identity });
      await this.finishWrite(null, success);
    });
  }

  confirmNewId(card: CardView, dialog: HTMLDialogElement) {
    this.target = card;
    dialog.showModal();
  }

  assignNewId(dialog: HTMLDialogElement) {
    const drive = this.target?.drive;
    if (!drive) return;
    return this.run('Assigning a new card ID…', async () => {
      const result = await this.backend.call('assign_new_card_id', { root: drive.root, identity: drive.identity });
      dialog.close();
      await this.finishWrite(result.warning, 'A new unique card ID was saved and verified.');
    });
  }

  // ----- Forget -----

  confirmForget(card: CardView, dialog: HTMLDialogElement) {
    this.target = card;
    dialog.returnValue = '';
    dialog.showModal();
  }

  onForgetClose(dialog: HTMLDialogElement) {
    const card = this.target;
    const cardId = card?.cardId;
    if (dialog.returnValue !== 'forget' || !card || !cardId) return;
    void this.run('Forgetting card…', async () => {
      await this.backend.call('forget_card', { cardId });
      this.settingsChanged.emit();
      await this.load();
      this.notice = `${this.title(card)} was removed from this PC's card list. Its ROMs and card details were not changed.`;
    });
  }

  // ----- Explorer, eject, Compare, import -----

  openInExplorer(card: CardView) {
    const drive = card.drive;
    if (!drive) return;
    return this.run('Opening File Explorer…', async () => {
      await this.backend.call('open_card_in_explorer', { root: drive.root, identity: drive.identity });
    });
  }

  eject(card: CardView, dialog: HTMLDialogElement, allowReader = false) {
    const drive = card.drive;
    if (!drive) return;
    return this.run('Ejecting SD card…', async () => {
      const result = await ejectCard(this.backend, drive, allowReader);
      if (result === 'confirmReader') {
        this.target = card;
        dialog.returnValue = '';
        dialog.showModal();
        return;
      }
      this.ejected.emit(drive.root);
      const letter = driveLetter(drive.root);
      try { await this.load(); } catch { /* the notice below is still accurate */ }
      this.notice = `${this.title(card)} (${letter}) is safe to remove.`;
    });
  }

  onEjectClose(dialog: HTMLDialogElement) {
    if (dialog.returnValue === 'eject' && this.target) void this.eject(this.target, dialog, true);
  }

  openCompare(card: CardView) {
    const drive = card.drive;
    if (!drive || this.busy) return;
    this.compare.emit({ root: drive.root, identity: drive.identity, listId: card.defaultList?.state === 'ok' ? card.defaultList.id : null });
  }

  importFromCard(card: CardView) {
    if (card.drive && !this.busy) this.importFrom.emit(card.drive.root);
  }
}
