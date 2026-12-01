import { afterNextRender, ChangeDetectorRef, Component, EventEmitter, inject, Injector, Input, OnDestroy, OnInit, Output } from '@angular/core';
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import {
  cardRoles, cardSlots, driveLetter, ejectCard, firmwareOptions, formatBytes, formatCardCapacity, formatCardTime,
  type CardFile, type CardRecord, type CardSaveResult, type CardsOverview, type CardStatus, type CardView,
  type CompareHandoff, type DeviceProfile, type Drive, type FirmwareDetection,
} from './cards-shared';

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

const statusLabels: Record<CardStatus, string> = {
  connected: 'Connected', disconnected: 'Disconnected', unregistered: 'Not registered',
  duplicate: 'Duplicate card ID', identityChanged: 'Identity changed', invalidMarker: 'Unreadable card details',
};

/**
 * SD Cards page: detected and registered cards, card details, identity
 * conflicts, storage, default ROM list, Explorer, eject and the Compare handoff.
 */
@Component({ selector: 'sd-cards', templateUrl: './sd-cards.html' })
export class SdCards implements OnInit, OnDestroy {
  @Input() devices: Record<string, DeviceProfile> = {};
  @Input() lists: ListOption[] = [];
  @Input() hasLibrary = false;
  /** Row to focus when the page opens, e.g. from Compare's "Manage in SD Cards". */
  @Input() focusKey: string | null = null;
  @Output() activity = new EventEmitter<string>();
  /** Card details or registration changed devices or bindings in local settings. */
  @Output() settingsChanged = new EventEmitter<void>();
  @Output() compare = new EventEmitter<CompareHandoff>();
  @Output() importFrom = new EventEmitter<string>();
  @Output() ejected = new EventEmitter<string>();
  private readonly cd = inject(ChangeDetectorRef);
  private readonly injector = inject(Injector);

  readonly firmwareOptions = firmwareOptions;
  readonly cardSlots = cardSlots;
  readonly cardRoles = cardRoles;
  readonly formatCardTime = formatCardTime;
  readonly formatBytes = formatBytes;
  readonly driveLetter = driveLetter;

  overview: CardsOverview | null = null;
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

  get cards() { return this.overview?.cards ?? []; }
  get registeredCount() { return this.cards.filter(card => card.registered).length; }
  get connectedCount() { return this.cards.filter(card => card.drive).length; }

  ngOnInit() { void this.refresh(); }

  async run(label: string, work: () => Promise<void>) {
    if (this.busy) return;
    this.busy = label;
    this.error = '';
    this.notice = '';
    this.activity.emit(label);
    this.cd.markForCheck();
    try { await work(); }
    catch (error) { this.error = String(error); }
    finally { this.busy = ''; this.activity.emit(''); this.cd.markForCheck(); }
  }

  refresh() {
    return this.run('Detecting SD cards…', async () => {
      await this.load();
      const focus = this.focusKey;
      if (focus) {
        this.focusKey = null;
        afterNextRender(() => document.getElementById(this.rowId(focus))?.focus(), { injector: this.injector });
      }
    });
  }

  private async load() {
    const overview = await invoke<CardsOverview>('list_cards');
    this.revokeIcons();
    for (const card of overview.cards) {
      const url = card.drive?.icon ? iconBlobUrl(card.drive.icon) : null;
      if (url) this.icons.set(card.key, url);
    }
    this.overview = overview;
  }

  /** Volume icons as blob URLs; the app's content policy does not allow `data:` images. */
  private readonly icons = new Map<string, string>();
  icon(card: CardView) { return this.icons.get(card.key) ?? null; }
  private revokeIcons() {
    for (const url of this.icons.values()) URL.revokeObjectURL(url);
    this.icons.clear();
  }
  ngOnDestroy() { this.revokeIcons(); }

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
  storageText(card: CardView) {
    const storage = card.storage;
    if (!storage) return 'Storage unknown';
    const prefix = storage.live ? '' : 'Last known: ';
    if (storage.available === null) return `${prefix}${formatCardCapacity(storage.total)} total`;
    return `${prefix}${formatBytes(storage.total - storage.available)} used · ${formatBytes(storage.available)} free of ${formatCardCapacity(storage.total)}`;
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

  setDefaultList(card: CardView, listId: string) {
    if (!card.cardId) return;
    return this.run('Saving default ROM list…', async () => {
      await invoke('set_card_default_list', { cardId: card.cardId, listId: listId || null });
      await this.load();
      this.notice = listId ? 'Default ROM list saved.' : 'Default ROM list cleared.';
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
      const file = await invoke<CardFile>('inspect_card', { root: drive.root, identity: drive.identity });
      const suggested = await invoke<string | null>('resolve_sd_folder', { root: drive.root, identity: drive.identity, fallback: null })
        .catch(() => null);
      this.target = card;
      this.romRootSuggestion = this.relativeToCard(drive, suggested);
      this.cardRevision = file.revision;
      this.cardDialogError = file.error ?? '';
      this.scanResult = null;
      this.scanError = '';
      this.detected.clear();
      this.registering = file.status === 'missing' || (file.status === 'valid' && !card.registered);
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
      const result = await invoke<FirmwareDetection>('detect_card_firmware', { root: drive.root, identity: drive.identity, jobId: job });
      if (this.scanJob !== job || this.cardDraft !== draft) return;
      this.scanResult = result;
      this.prefill(draft, result);
    } catch (error) {
      if (this.scanJob === job) this.scanError = String(error);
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
      await invoke<boolean>('cancel_firmware_scan', { jobId: job });
    } catch (error) {
      this.scanCancelPending = false;
      this.scanError = `Could not cancel the scan. ${String(error)}`;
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
      const folder = await open({ directory: true, multiple: false, defaultPath: drive.root, title: 'Choose the ROM folder on this card' });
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
    return this.run('Saving card details…', async () => {
      if (registering && this.original !== null && JSON.stringify(record) === this.original) {
        // Re-registering unchanged details only links the card to this PC; nothing is written.
        await invoke('accept_card_identity', { root: drive.root, identity: drive.identity });
        dialog.close();
        await this.finishWrite(null, 'Card registered on this PC.');
        return;
      }
      const result = await invoke<CardSaveResult>('save_card_metadata', {
        root: drive.root, identity: drive.identity, record, expectedRevision: this.cardRevision,
      });
      dialog.close();
      await this.finishWrite(result.warning, registering ? 'Card registered and its details verified.' : 'Card details saved and verified.');
    });
  }

  private async finishWrite(warning: string | null, success: string) {
    const warnings = warning ? [warning] : [];
    this.settingsChanged.emit();
    try { await this.load(); }
    catch (error) { warnings.push(`The card list could not be refreshed: ${String(error)} Use Refresh to reload it.`); }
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
      await invoke('accept_card_identity', { root: drive.root, identity: drive.identity });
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
      const result = await invoke<CardSaveResult>('assign_new_card_id', { root: drive.root, identity: drive.identity });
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
    if (dialog.returnValue !== 'forget' || !card?.cardId) return;
    void this.run('Forgetting card…', async () => {
      await invoke('forget_card', { cardId: card.cardId });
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
      await invoke('open_card_in_explorer', { root: drive.root, identity: drive.identity });
    });
  }

  eject(card: CardView, dialog: HTMLDialogElement, allowReader = false) {
    const drive = card.drive;
    if (!drive) return;
    return this.run('Ejecting SD card…', async () => {
      const result = await ejectCard(drive, allowReader);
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
