import { Backend } from '../backend/backend';
import type { ArgsOf, CallArgs, CommandName, ResultOf } from '../backend/commands';
import type { ScrapeResult } from '../artwork-scraper';
import type {
  ArtUploadRow, BiosPreviewRow, Comparison, DeletePreview, EndpointRequest, ImportPlan, LibraryLocation, ListItem, ResolvedTransferArtwork, Settings,
  TransferArtwork,
} from '../backend/contracts';
import type { CardFile, CardRecord, CardView, Drive, Firmware, FirmwareDetection } from '../cards-shared';
import type { FolderClassification } from '../compare-endpoints';
import type { Row } from '../comparison';
import type { LibraryStatus } from '../library-shared';
import { libraryDisplayDefaults } from '../library-display';
import { artReference, artworkPacket, fetchArt, referenceEntry } from './demo-artwork';
import { compareInventories, compareList, Inventory, type CompareOutcome, type SideItem } from './demo-compare';
import { DemoGamers } from './demo-gamers';
import { DemoMinui, layoutFolderFor } from './demo-minui';
import { DemoSaveAutomation } from './demo-save-automation';
import { DemoSaveBackups } from './demo-save-backups';
import { DemoSavesLibrary } from './demo-saves-library';
import { DemoSaveRestore } from './demo-save-restore';
import {
  DemoState, nameKey, nowIso, systemById, systemCatalogue, systemIds,
  type DemoCard, type DemoDirectory, type DemoEntry, type DemoFile,
} from './demo-state';
import type { SeedImportFile } from './seed-types';
import { stem } from '../ui-shared';

type Handler<K extends CommandName> = (args: ArgsOf<K>) => ResultOf<K> | Promise<ResultOf<K>>;
/** Every command must have a simulation; a missing one is a compile error. */
type Handlers = { [K in CommandName]: Handler<K> };

export interface DemoTiming {
  /** Delay before every command resolves, so busy states are visible. */
  latencyMs: number;
  /** Delay between progress steps of longer jobs. */
  stepMs: number;
}
export const defaultTiming: DemoTiming = { latencyMs: 120, stepMs: 45 };

/** Same allowed range as the desktop window settings. */
const WINDOW = { minWidth: 760, minHeight: 560, maxWidth: 7680, maxHeight: 4320, width: 1050, height: 760 };
const FIRMWARE_ARTWORK_DEFAULTS: [Firmware, 'boxArt'][] = [['allium', 'boxArt'], ['tortos', 'boxArt']];
/** The local BIOS folder the scenario's picker answers with. */
const BIOS_FOLDER = 'C:\\Demo\\BIOS';

// BIOS placement, ported from rules() and system_bios_folder() in core/src/bios.rs.
type Choice = [reference: string, filename: string];
const BIOS_FOLDERS: Record<Exclude<Firmware, 'generic'>, string> = { onion: 'BIOS', allium: 'BIOS', minui: 'Bios', tortos: 'Bios', adam: 'bios' };
const ONE = (name: string, filename = name): Choice[] => [[name, filename]];
function biosRules(firmware: Firmware, system: string): Choice[][] {
  if (firmware === 'tortos') return system === 'gba' ? [ONE('gba_bios.bin')] : system === 'pcecd' ? [ONE('syscard3.pce')] : [];
  switch (system) {
    case 'fds': return firmware === 'minui' ? [ONE('disksys.rom')] : [];
    case 'pokemini': return firmware === 'minui' ? [ONE('bios.min')] : [];
    case 'sgb': return firmware === 'minui' ? [ONE('sgb_bios.bin', 'sgb.bios')] : [];
    case 'gb': return [ONE('gb_bios.bin')];
    case 'gbc': return [ONE('gbc_bios.bin')];
    case 'gba': return [ONE('gba_bios.bin')];
    case 'pcecd': return [ONE('syscard3.pce')];
    case 'segacd': return [ONE('bios_CD_U.bin'), ONE('bios_CD_E.bin'), ONE('bios_CD_J.bin')];
    case 'psx':
      if (firmware === 'onion') return [[['psxonpsp660.bin', 'PSXONPSP660.bin'], ['scph101.bin', 'scph101.bin'], ['scph7001.bin', 'scph7001.bin'], ['scph5501.bin', 'scph5501.bin'], ['scph1001.bin', 'scph1001.bin']]];
      if (firmware === 'adam') return [ONE('scph1001.bin', 'SCPH1001.BIN')];
      if (firmware === 'minui') return [ONE('psxonpsp660.bin')];
      return [[['psxonpsp660.bin', 'psxonpsp660.bin'], ['scph5501.bin', 'scph5501.bin'], ['scph5500.bin', 'scph5500.bin'], ['scph5502.bin', 'scph5502.bin']]];
    default: return [];
  }
}
const MINUI_BIOS_SUBFOLDERS: Record<string, string> = { gb: 'GB', gbc: 'GBC', gba: 'GBA', segacd: 'MD', psx: 'PS', pcecd: 'PCE', fds: 'FC', pokemini: 'PKM', sgb: 'SGB' };
function systemBiosFolder(firmware: Firmware, root: string, system: string) {
  const subfolder = firmware === 'minui' ? MINUI_BIOS_SUBFOLDERS[system] : undefined;
  return subfolder ? `${root}/${subfolder}` : root;
}

/** The active comparison. Copy, artwork and removal refer to it by ID and row index. */
interface Session {
  id: string;
  source: EndpointRequest;
  destination: EndpointRequest;
  items: ListItem[];
  rows: Row[];
  entries: (DemoEntry | null)[];
  listId: string | null;
  /** Card destination of a list or library source. */
  managedCard: DemoCard | null;
  firmware: Firmware | null;
  resolved: ResolvedTransferArtwork;
}

interface Job { cancelled: boolean; }

/** Rejects like a Tauri command: with a plain message string. */
function fail(message: string): never {
  throw message;
}

const titleOf = (system: string) => systemById.get(system)?.label ?? system;

const navigationKey = 'romnomicon.demo.hiddenPages';

/**
 * Browser-only backend for the web demo. Every command acts on an in-memory
 * `DemoState` built from the JSON seed. Only menu visibility uses browser storage. Commands without a simulation reject explicitly.
 */
export class DemoBackend extends Backend {
  private session: Session | null = null;
  private readonly jobs = new Map<string, Job>();
  private importPlan: { plan: ImportPlan; files: { root: string; file: SeedImportFile }[] } | null = null;
  private deleteToken: string | null = null;
  private readonly biosPlans = new Map<string, { session: string; card: DemoCard; rows: BiosPreviewRow[] }>();
  private readonly gamers: DemoGamers;
  private readonly saveBackups: DemoSaveBackups;
  private readonly savesLibrary: DemoSavesLibrary;
  private readonly saveRestore: DemoSaveRestore;
  private readonly automation: DemoSaveAutomation;
  private readonly minui: DemoMinui;

  constructor(
    readonly state = new DemoState(),
    private readonly timing: DemoTiming = defaultTiming,
    private readonly fetcher: typeof fetch = (input, init) => fetch(input, init),
  ) {
    super();
    try {
      const saved = JSON.parse(localStorage.getItem(navigationKey) ?? 'null');
      if (Array.isArray(saved)) state.settings.hidden_pages = saved.filter(id => typeof id === 'string');
    } catch { /* Storage unavailable or invalid. Keep seed defaults. */ }
    this.gamers = new DemoGamers(state);
    this.saveBackups = new DemoSaveBackups(state, this.gamers);
    this.savesLibrary = new DemoSavesLibrary(state, this.gamers);
    this.saveRestore = new DemoSaveRestore(state, this.gamers, this.saveBackups, this.savesLibrary);
    this.minui = new DemoMinui(state);
    this.automation = new DemoSaveAutomation(state, this.gamers, this.saveBackups, this.savesLibrary, {
      pause: ms => this.pause(ms),
      stepMs: () => this.timing.stepMs,
      busy: () => this.running('backup') || this.running('restore') || this.running('maintenance'),
      startJob: (kind, id) => {
        const { job, done } = this.startJob(kind, id);
        return { cancelled: () => job.cancelled, done };
      },
    });
  }

  /** `DemoMode.setCardConnected`: simulates removing or inserting a registered card. */
  async setCardConnected(cardId: string, connected: boolean) {
    await this.pause(this.timing.latencyMs);
    this.automation.setConnected(cardId, connected);
    if (!connected) this.dropSessionsFor(this.state.cardById(cardId));
  }

  /** Resolves once every automatic backup attempt started so far has finished. */
  automationIdle() {
    return this.automation.idle();
  }

  /** A removed card ends any comparison that uses it, like an eject. */
  private dropSessionsFor(card: DemoCard | null) {
    const root = card?.volume?.root;
    const destination = this.session?.destination;
    const source = this.session?.source;
    if (root && ((destination?.kind === 'card' && destination.root === root) || (source?.kind === 'card' && source.root === root))) this.session = null;
  }

  /** Restores the seed and cancels running jobs. */
  reset() {
    for (const job of this.jobs.values()) job.cancelled = true;
    this.jobs.clear();
    this.session = null;
    this.importPlan = null;
    this.deleteToken = null;
    this.biosPlans.clear();
    this.gamers.reset();
    this.saveBackups.reset();
    this.savesLibrary.reset();
    this.saveRestore.reset();
    this.automation.reset();
    this.minui.reset();
    this.state.reset();
    try { localStorage.removeItem(navigationKey); } catch { /* Storage unavailable. */ }
  }

  async call<K extends CommandName>(command: K, ...[args]: CallArgs<K>): Promise<ResultOf<K>> {
    const handler = this.handlers[command] as Handler<K> | undefined;
    if (!handler) fail(`${command} is not available in the ROMnomicon demo.`);
    // Progress sinks stop receiving updates once the call settles, like the Tauri adapter.
    let live = true;
    let payload = args as ArgsOf<K>;
    if (args && typeof args === 'object') {
      payload = Object.fromEntries(Object.entries(args).map(([key, value]) => [key,
        typeof value === 'function' ? (update: unknown) => { if (live) (value as (update: unknown) => void)(update); } : value,
      ])) as ArgsOf<K>;
    }
    try {
      await this.pause(this.timing.latencyMs);
      const result = await handler(payload);
      return result instanceof ArrayBuffer ? result : structuredClone(result);
    } finally {
      live = false;
    }
  }

  private pause(ms: number) {
    return ms > 0 ? new Promise<void>(resolve => setTimeout(resolve, ms)) : Promise.resolve();
  }

  private startJob(kind: string, id: string | number) {
    const key = `${kind}:${id}`;
    const job: Job = { cancelled: false };
    this.jobs.set(key, job);
    return { job, done: () => { if (this.jobs.get(key) === job) this.jobs.delete(key); } };
  }

  private cancelJob(kind: string, id: string | number) {
    const job = this.jobs.get(`${kind}:${id}`);
    if (!job) return false;
    job.cancelled = true;
    return true;
  }

  private running(kind: string) {
    return [...this.jobs.keys()].some(key => key.startsWith(`${kind}:`));
  }

  // ----- Shared views -----

  private settingsView(): Settings {
    const state = this.state;
    return {
      ...state.settings,
      left: state.library ? `${state.library.root}\\Roms` : null,
      profiles: state.lists,
      devices: state.devices,
    };
  }

  private requireLibrary() {
    return this.state.library ?? fail('Choose or create a managed library on Setup.');
  }

  private cardFile(card: DemoCard): CardFile {
    return card.record
      ? { status: 'valid', record: card.record, revision: card.revision, error: null }
      : { status: 'missing', record: null, revision: null, error: null };
  }

  private drive(card: DemoCard): Drive {
    const volume = card.volume!;
    return {
      root: volume.root, label: volume.label, name: volume.name, capacity: card.capacity, identity: volume.identity,
      metadata: this.cardFile(card), duplicateId: false, identityChanged: false,
    };
  }

  private cardView(card: DemoCard, mounted: boolean): CardView {
    const libraryId = this.state.library?.id;
    const defaultId = libraryId ? card.defaultLists[libraryId] ?? null : null;
    const list = defaultId ? this.state.lists.find(item => item.id === defaultId) : null;
    const status = mounted ? (card.record && card.registered ? 'connected' : 'unregistered') : 'disconnected';
    return {
      key: card.record && (card.registered || !mounted) ? card.record.cardId : `volume:${card.volume?.identity}`,
      cardId: card.record?.cardId ?? null,
      status,
      drive: mounted ? { ...this.drive(card), icon: null } : null,
      record: card.record,
      registered: card.registered,
      registeredAt: card.registeredAt,
      lastSeenAt: card.lastSeenAt,
      lastRoot: card.volume?.root ?? null,
      storage: mounted
        ? { total: card.capacity, available: this.state.available(card), live: true }
        : { total: card.capacity, available: card.lastAvailable, live: false },
      romRootState: !mounted || !card.record ? 'unknown' : card.record.romRoot ? 'ok' : 'none',
      defaultList: card.registered && defaultId
        ? list ? { id: list.id, name: list.name, state: 'ok' } : { id: defaultId, name: null, state: 'missing' }
        : null,
      gamer: this.gamers.cardGamer(card),
    };
  }

  private folderOf(target: DemoCard | DemoDirectory, system: string) {
    return target.folders[system] ?? null;
  }

  private sideItems(target: DemoCard | DemoDirectory): SideItem[] {
    return target.files.map(file => ({
      system: file.system, item: file.item, entry: file.entry,
      display: `${this.folderOf(target, file.system) ?? file.system}/${file.item}`,
    }));
  }

  private libraryInventory() {
    return new Inventory(this.state.entries.map(entry => ({
      system: entry.system, item: entry.item, entry, display: `${entry.system}/${entry.item}`,
    })));
  }

  /** Resolves an endpoint to its inventory and, for writes, its target. */
  private endpoint(request: EndpointRequest, role: 'Source' | 'Destination') {
    if (request.kind === 'library' || request.kind === 'list') {
      this.requireLibrary();
      return { inventory: this.libraryInventory(), target: null, card: null };
    }
    if (request.kind === 'directory') {
      if (!request.path) fail(`${role}: choose a directory.`);
      const directory = this.state.directoryAt(request.path);
      return { inventory: new Inventory(this.sideItems(directory)), target: directory, card: null };
    }
    const card = this.state.mountedCard(request.root, request.identity);
    if (!request.folder) fail(`${role}: choose the ROM folder on the SD card.`);
    return { inventory: new Inventory(this.sideItems(card)), target: card, card };
  }

  private requireSession(id: string) {
    const session = this.session;
    if (!session || session.id !== id) fail('This comparison is out of date. Compare again.');
    return session;
  }

  private destinationTarget(session: Session) {
    const destination = session.destination;
    if (destination.kind === 'card') return this.state.mountedCard(destination.root, destination.identity);
    if (destination.kind === 'directory' && destination.path) return this.state.directoryAt(destination.path);
    return fail('The managed library is read-only in Compare. Import ROMs through Setup.');
  }

  private resolveArtwork(choice: TransferArtwork, firmware: Firmware | null, listId: string | null): ResolvedTransferArtwork {
    if (choice === 'none') return { kind: null, appFallback: false };
    if (choice === 'use-list-setting') {
      const list = this.state.lists.find(item => item.id === listId);
      const kind = list?.artworkType ?? 'boxArt';
      return { kind: kind === 'none' ? null : kind, appFallback: false };
    }
    if (choice === 'firmware-default') {
      const preferred = FIRMWARE_ARTWORK_DEFAULTS.find(([profile]) => profile === firmware)?.[1];
      return { kind: preferred ?? 'boxArt', appFallback: !preferred };
    }
    return { kind: choice, appFallback: false };
  }

  private artDestination(card: DemoCard, firmware: Firmware | null, system: string, item: string) {
    const folder = this.folderOf(card, system) ?? systemById.get(system)?.preferredFolder ?? system;
    const media = firmware === 'minui' ? '.media' : 'Imgs';
    return `${this.state.romFolder(card)}\\${folder}\\${media}\\${stem(item)}.png`;
  }

  /** Card artwork status for one row of a managed source going to a card. */
  private cardArt(session: Session, index: number) {
    const card = session.managedCard;
    const entry = session.entries[index];
    const row = session.rows[index];
    if (!card || !session.resolved.kind || !entry) return undefined;
    if (session.resolved.kind !== 'boxArt' || !entry.artStored) return { status: 'missing-local', destination: null };
    if (row.status === 'matching') {
      const file = card.files.find(item => nameKey(item.system, item.item) === nameKey(row.system, row.path));
      return file?.art
        ? { status: 'present', destination: this.artDestination(card, session.firmware, row.system, file.item) }
        : { status: 'ready', destination: this.artDestination(card, session.firmware, row.system, file?.item ?? row.path) };
    }
    if (row.status === 'only-a') return { status: 'available', destination: null };
    return undefined;
  }

  private removalFiles(session: Session) {
    const card = session.managedCard;
    if (!card || !session.listId) fail('Removal needs a saved ROM list compared with an SD card.');
    const listed = new Set(session.items.map(item => nameKey(item.system, item.path)));
    return card.files
      .filter(file => !listed.has(nameKey(file.system, file.item)))
      .map(file => ({ file, path: `${this.folderOf(card, file.system) ?? file.system}/${file.item}`, bytes: file.bytes }));
  }

  private readonly handlers: Handlers = {
    // ----- Settings, appearance and window -----
    dashboard: () => this.settingsView(),
    system_options: () => systemCatalogue.map(system => [system.id, system.label, system.aliases] as [string, string, string[]]),
    update_navigation: ({ hiddenPages }) => {
      this.state.settings.hidden_pages = [...hiddenPages];
      try { localStorage.setItem(navigationKey, JSON.stringify(hiddenPages)); }
      catch { /* Keep this tab usable when browser storage is blocked. */ }
      return this.settingsView();
    },
    update_appearance: ({ menuPosition, theme }) => {
      this.state.settings.menu_position = menuPosition;
      this.state.settings.theme = theme;
      return this.settingsView();
    },
    update_systems_sidebar_width: ({ width }) => {
      this.state.settings.systems_sidebar_width = Math.min(560, Math.max(260, Math.round(width)));
      return this.settingsView();
    },
    save_window_size: ({ width, height }) => this.windowSize(width, height),
    apply_window_size: ({ width, height }) => this.windowSize(width, height),
    reset_window_size: () => this.windowSize(WINDOW.width, WINDOW.height),
    update_library_display: ({ display }) => {
      this.state.settings.library_display = { ...display };
      return this.state.settings.library_display;
    },
    reset_library_display: () => {
      this.state.settings.library_display = { ...libraryDisplayDefaults };
      return this.state.settings.library_display;
    },
    remember_library_system: ({ libraryId, system }) => {
      if (libraryId !== this.state.library?.id) fail('The active library changed.');
      if (this.state.settings.library_display.rememberLastSystem) this.state.lastSystems.set(libraryId, system);
    },
    reference_status: () => this.state.referenceStatus,
    firmware_artwork_defaults: () => FIRMWARE_ARTWORK_DEFAULTS,
    scraper_api_configured: () => false,
    scraper_account_status: () => ({ configured: false }),

    // ----- Library browsing -----
    library_status: (): LibraryStatus => {
      const library = this.state.library;
      return {
        recoverable: false, retry: [], binding: library ? { root: library.root, id: library.id } : null,
        online: !!library, message: library ? 'Online' : 'Create or open a managed library first.',
        records: library ? this.state.entries.map(entry => ({
          id: entry.id, path: entry.path, status: entry.status, evidence: entry.evidence, available: true,
          sources: entry.sources, hashes: entry.hashes,
          files: entry.files.map(file => ({ path: file.path, hashes: { size: file.hashes.size, sha256: file.hashes.sha256 } })),
        })) : [],
        scanned: library?.scannedAt ?? 0,
        last_system: library ? this.state.lastSystems.get(library.id) ?? null : null,
      };
    },
    library_artwork: ({ libraryId }) => {
      const library = this.requireLibrary();
      if (library.id !== libraryId) fail('The managed library changed. Refresh and try again.');
      const display = this.state.settings.library_display;
      const shows = (kind: string) => kind === 'boxArt' || (display.artworkFallback && kind !== 'none');
      return this.state.entries.map(entry => {
        const reference = entry.artStored ? artReference(entry.id) : null;
        return { id: entry.id, listing: shows(display.listingArt) ? reference : null, details: shows(display.detailsArt) ? reference : null };
      });
    },
    read_rom_artwork: async ({ reference, cursor }) => {
      const id = referenceEntry(reference);
      const entry = id ? this.state.entriesById.get(id) : undefined;
      if (!entry?.boxArt || !entry.artStored || cursor > 0) return artworkPacket(null);
      return artworkPacket(await fetchArt(entry.boxArt, this.fetcher));
    },
    catalogue: ({ folder }) => {
      const library = this.requireLibrary();
      if (folder !== `${library.root}\\Roms`) fail('Select the active managed library.');
      return this.state.entries.map(entry => ({
        system: entry.system, path: entry.item, pcHint: entry.path,
        artwork: entry.artStored ? artReference(entry.id) : undefined,
        artworkTypes: entry.artStored ? ['boxArt' as const] : [],
      }));
    },
    cancel_library_job: () => { this.cancelJob('library', 'active'); },

    // ----- Lists -----
    save_profile: ({ id, name, items, artworkType }) => {
      const trimmed = name.trim();
      if (!trimmed) fail('Enter a list name.');
      if (this.state.lists.some(list => list.id !== id && list.name.toLowerCase() === trimmed.toLowerCase())) {
        fail(`A list named "${trimmed}" already exists.`);
      }
      const clean = items.map(({ system, path, pcHint }) => ({ system, path, pcHint: pcHint ?? `${system}/${path}` }));
      const existing = id ? this.state.lists.find(list => list.id === id) : undefined;
      if (id && !existing) fail('That ROM list no longer exists.');
      if (existing) Object.assign(existing, { name: trimmed, items: clean, artworkType });
      else this.state.lists.push({ id: crypto.randomUUID(), name: trimmed, items: clean, artworkType });
      return existing?.id ?? this.state.lists[this.state.lists.length - 1].id;
    },
    delete_profile: ({ id }) => {
      if (!this.state.lists.some(list => list.id === id)) fail('That ROM list no longer exists.');
      this.state.lists = this.state.lists.filter(list => list.id !== id);
    },

    // ----- SD cards and drives -----
    list_drives: () => this.state.cards.filter(card => card.mounted).map(card => this.drive(card)),
    list_cards: () => {
      const now = nowIso();
      for (const card of this.state.cards) {
        if (card.mounted && card.registered && card.record) {
          card.lastSeenAt = now;
          card.lastAvailable = this.state.available(card);
        }
      }
      const mounted = this.state.cards.filter(card => card.mounted).map(card => this.cardView(card, true));
      const offline = this.state.cards.filter(card => !card.mounted && card.registered && card.record)
        .map(card => this.cardView(card, false))
        .sort((a, b) => (a.record?.name ?? '').toLowerCase().localeCompare((b.record?.name ?? '').toLowerCase()));
      return { cards: [...mounted, ...offline], libraryId: this.state.library?.id ?? null, libraryError: null };
    },
    inspect_card: ({ root, identity }) => this.cardFile(this.state.mountedCard(root, identity)),
    save_card_metadata: ({ root, identity, record, expectedRevision }) => {
      const card = this.state.mountedCard(root, identity);
      if (card.revision !== expectedRevision) fail('The card details changed since you opened them. Close the dialog and open the card again.');
      const saved = this.validRecord(card, record);
      card.record = saved;
      card.revision = this.state.nextRevision();
      this.register(card);
      return { file: this.cardFile(card), warning: null };
    },
    accept_card_identity: ({ root, identity }) => {
      const card = this.state.mountedCard(root, identity);
      if (!card.record) fail('This card has no ROMnomicon details to accept.');
      this.register(card);
    },
    assign_new_card_id: ({ root, identity }) => {
      const card = this.state.mountedCard(root, identity);
      if (!card.record) fail('This card has no ROMnomicon details.');
      card.record = { ...card.record, cardId: crypto.randomUUID() };
      card.gamers = {}; // A new card ID starts unassigned, like a new desktop registry record.
      card.revision = this.state.nextRevision();
      this.register(card);
      return { file: this.cardFile(card), warning: null };
    },
    eject_sd_card: ({ root, identity }) => {
      const card = this.state.mountedCard(root, identity);
      card.lastAvailable = this.state.available(card);
      card.mounted = false;
      const destination = this.session?.destination;
      const source = this.session?.source;
      if ((destination?.kind === 'card' && destination.root === root) || (source?.kind === 'card' && source.root === root)) this.session = null;
      return 'ejected' as const;
    },
    resolve_sd_folder: ({ root, identity }) => this.state.romFolder(this.state.mountedCard(root, identity)),
    open_card_in_explorer: ({ root, identity }) => {
      this.state.mountedCard(root, identity);
      fail('File Explorer is not available in the browser demo. The card contents are simulated.');
    },
    set_card_default_list: ({ cardId, listId }) => {
      const card = this.state.cardById(cardId);
      if (!card?.registered) fail('Register this card on this PC first.');
      const library = this.requireLibrary();
      if (listId && !this.state.lists.some(list => list.id === listId)) fail('That ROM list no longer exists.');
      if (listId) card.defaultLists[library.id] = listId;
      else delete card.defaultLists[library.id];
    },
    forget_card: ({ cardId }) => {
      const card = this.state.cardById(cardId);
      if (!card?.registered) fail('That card is not in this PC\'s card list.');
      Object.assign(card, { registered: false, registeredAt: null, lastSeenAt: null, defaultLists: {}, gamers: {} });
    },

    // ----- Gamers and card gamer assignments -----
    list_gamers: () => this.gamers.overview(),
    create_gamer: ({ draft }) => this.gamers.create(draft),
    update_gamer: ({ id, draft }) => this.gamers.update(id, draft),
    archive_gamer: ({ id }) => this.gamers.setArchived(id, true),
    restore_gamer: ({ id }) => this.gamers.setArchived(id, false),
    preview_saves_reattach: () => this.gamers.previewReattach(),
    reattach_saves: ({ token }) => this.gamers.reattach(token),
    set_card_gamer: ({ cardId, gamerId, shared, autoBackup }) => {
      this.gamers.assign(this.state.cardById(cardId), gamerId, shared, autoBackup);
      // Confirming automatic backups on a connected card counts as its connection.
      if (autoBackup) this.automation.confirmed(cardId);
    },
    detect_card_firmware: async ({ root, identity, jobId }) => {
      const card = this.state.mountedCard(root, identity);
      if (card.registered) fail('This card is already registered on this PC. Its details can be edited instead.');
      const { job, done } = this.startJob('firmware', jobId);
      try {
        for (let step = 0; step < 8; step++) {
          await this.pause(this.timing.stepMs * 2);
          if (job.cancelled) fail('Firmware scan cancelled.');
        }
        return card.firmware ?? this.unknownFirmware(card);
      } finally {
        done();
      }
    },
    cancel_firmware_scan: ({ jobId }) => this.cancelJob('firmware', jobId),
    scan_folder_layout: ({ root, identity }) => this.layout(this.state.mountedCard(root, identity)),

    // ----- Manual save backups (simulated history; nothing touches a disk) -----
    preview_save_backup: async ({ cardId, gamerId, request, jobId }) => {
      if (this.running('backup')) fail('A save backup is already running.');
      const { job, done } = this.startJob('backup', jobId);
      try {
        for (let step = 0; step < 3; step++) {
          await this.pause(this.timing.stepMs);
          if (job.cancelled) fail('Save backup review cancelled.');
        }
        return this.saveBackups.preview(this.state.cardById(cardId), gamerId, request);
      } finally {
        done();
      }
    },
    run_save_backup: async ({ planId, gamerId, selected, jobId, progress }) => {
      if (this.running('backup')) fail('A save backup is already running.');
      const { job, done } = this.startJob('backup', jobId);
      try {
        const session = await this.saveBackups.run(planId, gamerId, selected, {
          step: () => this.pause(this.timing.stepMs), cancelled: () => job.cancelled, progress,
        });
        // A complete manual backup also applies the approved policy when automatic cleanup is on.
        if (session.status === 'complete') this.automation.afterBackup(gamerId);
        return session;
      } finally {
        done();
      }
    },
    cancel_save_backup: ({ jobId }) => this.cancelJob('backup', jobId),
    card_save_backups: ({ cardId }) => this.saveBackups.history(cardId),

    // ----- Saves page (derived from the simulated manifests, append-only edits and restore records) -----
    list_saves: () => this.savesLibrary.overview(),
    save_line: ({ lineId }) => this.savesLibrary.detail(lineId),
    save_session: ({ gamerId, sessionId }) => this.savesLibrary.session(gamerId, sessionId),
    annotate_save_version: ({ lineId, sessionId, edit }) => this.savesLibrary.annotate(lineId, sessionId, edit),
    associate_save: ({ lineId, rom }) => this.savesLibrary.associate(lineId, rom),
    export_save: ({ lineId, sessionId, includeCompanions, destination }) =>
      this.savesLibrary.exportVersion(lineId, sessionId, includeCompanions, destination),
    preview_save_removal: ({ lineId, sessionIds }) => this.savesLibrary.previewRemoval(lineId, sessionIds),
    remove_save_versions: ({ token }) => this.savesLibrary.remove(token),

    // ----- Reviewed save restore (writes only the virtual card's simulated save files) -----
    preview_save_restore: async ({ lineId, sessionId, cardId, gamerId, request, jobId }) => {
      if (this.running('restore')) fail('A save restore is already running.');
      const { job, done } = this.startJob('restore', jobId);
      try {
        for (let step = 0; step < 3; step++) {
          await this.pause(this.timing.stepMs);
          if (job.cancelled) fail('Save restore review cancelled.');
        }
        return this.saveRestore.preview(lineId, sessionId, cardId, gamerId, request);
      } finally {
        done();
      }
    },
    run_save_restore: async ({ planId, confirmGamerId, crossGamerConfirmed, jobId, progress }) => {
      if (this.running('restore')) fail('A save restore is already running.');
      const { job, done } = this.startJob('restore', jobId);
      try {
        return await this.saveRestore.run(planId, confirmGamerId, crossGamerConfirmed, {
          step: () => this.pause(this.timing.stepMs), cancelled: () => job.cancelled, progress,
        });
      } finally {
        done();
      }
    },
    cancel_save_restore: ({ jobId }) => this.cancelJob('restore', jobId),

    // ----- Automatic backups, retention and storage (simulated over the in-memory histories) -----
    save_automation_status: () => this.automation.status(),
    retry_auto_backup: ({ cardId }) => this.automation.retry(cardId),
    retention_policy: () => this.automation.policy(),
    set_retention_policy: ({ policy, cleanupToken }) => this.automation.setPolicy(policy, cleanupToken),
    preview_save_cleanup: ({ policy }) => this.automation.previewCleanup(policy),
    run_save_cleanup: ({ token, jobId, progress }) => this.automation.runCleanup(token, jobId, progress),
    save_storage_report: () => this.automation.storageReport(),
    verify_save_storage: ({ jobId, progress }) => this.automation.verify(jobId, progress),
    cancel_save_maintenance: ({ jobId }) => this.cancelJob('maintenance', jobId),

    // ----- Compare, copy and removal -----
    scan_directory_layout: ({ path }) => this.layout(this.state.directoryAt(path)),
    compare_endpoints: async ({ source, destination, jobId, artworkFirmware, transferArtwork, progress }) => {
      if (destination.kind === 'list') fail('A ROM list can only be a source.');
      if (this.running('compare')) fail('A comparison is already running.');
      this.session = null;
      const { job, done } = this.startJob('compare', jobId);
      const check = () => { if (job.cancelled) fail('Comparison cancelled.'); };
      try {
        progress({ phase: 'scan-source' });
        const left = this.endpoint(source, 'Source');
        await this.pause(this.timing.stepMs * 3);
        check();
        progress({ phase: 'scan-destination' });
        const right = this.endpoint(destination, 'Destination');
        await this.pause(this.timing.stepMs * 3);
        check();
        let listId: string | null = null;
        let outcome: CompareOutcome;
        if (source.kind === 'list') {
          const list = this.state.lists.find(item => item.id === source.profileId) ?? fail('Source: choose a saved ROM list.');
          listId = list.id;
          outcome = compareList(list.items ?? [], left.inventory, right.inventory);
        } else {
          outcome = compareInventories(left.inventory, right.inventory);
        }
        const total = outcome.rows.length;
        for (let checked = 0; checked < total; checked += 128) {
          progress({ phase: 'match-names', checked, total });
          await this.pause(this.timing.stepMs);
          check();
        }
        progress({ phase: 'match-names', checked: total, total });

        const managedCard = (source.kind === 'list' || source.kind === 'library') && right.card ? right.card : null;
        const session: Session = {
          id: crypto.randomUUID(), source, destination, items: outcome.items, rows: outcome.rows, entries: outcome.entries,
          listId, managedCard, firmware: artworkFirmware,
          resolved: managedCard ? this.resolveArtwork(transferArtwork, artworkFirmware, listId) : { kind: null, appFallback: false },
        };
        const blocker = this.transferBlocker(session, left.target, right.target);
        const copy = blocker === null;
        const rows = session.rows.map((row, index) => {
          const entry = session.entries[index];
          const art = this.cardArt(session, index);
          return {
            ...row,
            ...((source.kind === 'list' || source.kind === 'library') && entry?.artStored ? { artwork: artReference(entry.id) } : {}),
            ...(art ? { cardArt: art } : {}),
          };
        });
        this.session = session;
        const comparison: Comparison = {
          session: session.id,
          capabilities: {
            copy, copyBlocker: blocker,
            cardExtras: copy && !!managedCard,
            removal: copy && !!listId && session.items.length > 0 && !!managedCard,
          },
          rows, issues: [], transferArtwork: session.resolved,
        };
        return comparison;
      } finally {
        done();
      }
    },
    cancel_compare: ({ jobId }) => this.cancelJob('compare', jobId),
    preview_copy_folders: ({ request }) => {
      const session = this.requireSession(request.session);
      const target = this.destinationTarget(session);
      this.checkSelections(session, request.selections.map(selection => selection.index));
      const systems = [...new Set(request.selections.map(selection => session.items[selection.index].system))];
      return systems.filter(system => !this.folderOf(target, system)).map(system => {
        const generic = systemById.get(system)?.preferredFolder ?? system;
        const proposed = layoutFolderFor(Object.values(target.folders), system, id => {
          const entry = systemById.get(id);
          return entry ? [entry.label, ...entry.aliases].map(name => name.toLowerCase()) : [];
        }) ?? generic;
        return {
          key: system, direction: 'to-card' as const, system, label: titleOf(system), candidates: [],
          proposed, createOptions: proposed === generic ? [generic] : [proposed, generic],
        };
      });
    },
    preview_art_upload: ({ request }) => {
      const session = this.requireSession(request.session);
      const card = session.managedCard ?? fail('Artwork uploads need a ROM list or library source and an SD card destination.');
      this.state.mountedCard(card.volume?.root, card.volume?.identity);
      this.checkSelections(session, request.selections.map(selection => selection.index));
      const resolved = this.resolveArtwork(request.transferArtwork, request.artworkFirmware, session.listId);
      const review = {
        identity: card.volume!.identity, profileId: session.listId ?? '', firmware: request.artworkFirmware,
        choice: request.transferArtwork, resolved,
      };
      if (!resolved.kind) return { rows: [], review };
      const selected = new Set(request.selections.map(selection => selection.index));
      const rows: ArtUploadRow[] = [];
      session.rows.forEach((row, index) => {
        const entry = session.entries[index];
        const included = selected.has(index) || (request.artworkOnly && row.status === 'matching');
        if (!included || !entry) return;
        const file = card.files.find(item => nameKey(item.system, item.item) === nameKey(row.system, row.path));
        if (file?.art) return;
        if (resolved.kind !== 'boxArt' || !entry.artStored) {
          rows.push({ index, rom: row.path, status: 'missing-local', destination: null, approval: null });
          return;
        }
        const destination = this.artDestination(card, request.artworkFirmware, row.system, row.path);
        rows.push({
          index, rom: row.path, status: 'ready', destination,
          approval: { index, kind: 'boxArt', destination, digest: Array.from({ length: 32 }, (_, i) => (index * 31 + i) % 256) },
        });
      });
      return { rows, review };
    },
    copy_roms: async ({ request, jobId, progress }) => {
      const session = this.requireSession(request.session);
      const target = this.destinationTarget(session);
      this.checkSelections(session, request.selections.map(selection => selection.index));
      if (request.biosOnly && (!request.bios || request.artworkOnly || request.artReview)) fail('A BIOS-only upload needs a reviewed BIOS proposal and nothing else.');
      // A BIOS-only upload's proposal covers the selected ROMs but copies only the BIOS.
      const indexes = request.biosOnly ? [] : request.selections.map(selection => selection.index);
      const card = session.destination.kind === 'card' ? target as DemoCard : null;
      const biosPlan = request.bios ? this.biosPlans.get(request.biosPlanId ?? '') : undefined;
      if (request.bios && (!card || !biosPlan || biosPlan.session !== session.id || biosPlan.card !== card)) fail('Review the BIOS files again before copying.');
      const sourceFiles = indexes.map(index => this.sourceFile(session, index));
      const needed = sourceFiles.reduce((sum, file) => sum + file.bytes, 0);
      if (card && needed > this.state.available(card)) {
        fail(`Not enough free space on the SD card: the selection needs ${needed.toLocaleString()} bytes and ${this.state.available(card).toLocaleString()} are available.`);
      }
      const { job, done } = this.startJob('copy', jobId);
      const approved = new Set((request.artApproval ?? []).map(approval => approval.index));
      let copied = 0;
      let artworkCopied = 0;
      let cancelled = false;
      try {
        for (const [position, index] of indexes.entries()) {
          if (job.cancelled) { cancelled = true; break; }
          const item = session.items[index];
          const folder = this.folderOf(target, item.system) ?? request.destinations[item.system]
            ?? fail(`Review the destination folder for ${titleOf(item.system)} and compare again.`);
          target.folders[item.system] = folder;
          progress({ checked: position, total: indexes.length, current: `${folder}/${item.path}` });
          await this.pause(this.timing.stepMs * 4);
          if (job.cancelled) { cancelled = true; break; }
          const art = card ? approved.has(index) : false;
          target.files.push(this.state.makeFile(item.system, item.path, sourceFiles[position].bytes, art));
          copied++;
          if (art) artworkCopied++;
        }
        if (!cancelled && card) {
          for (const index of approved) {
            if (indexes.includes(index)) continue;
            const row = session.rows[index];
            const file = card.files.find(item => nameKey(item.system, item.item) === nameKey(row.system, row.path));
            if (file && !file.art) { file.art = true; artworkCopied++; }
          }
        }
        let biosCopied = 0;
        for (const row of biosPlan && !cancelled ? biosPlan.rows : []) {
          if (row.status !== 'ready' || !row.destination || card!.bios.includes(row.destination)) continue;
          progress({ checked: copied, total: indexes.length, current: row.destination });
          await this.pause(this.timing.stepMs * 2);
          card!.bios.push(row.destination);
          biosCopied++;
        }
        if (biosPlan) this.biosPlans.delete(request.biosPlanId!);
        progress({ checked: copied, total: indexes.length, current: '' });
        if (card && !cancelled && card.record && (copied || artworkCopied || biosCopied)) {
          card.record = { ...card.record, lastSyncedAt: nowIso() };
          card.revision = this.state.nextRevision();
        }
        return {
          copied, bios_copied: biosCopied, artwork_copied: artworkCopied, artwork_issues: [], issues: [], cancelled, cardWarning: null,
        };
      } finally {
        done();
      }
    },
    cancel_copy: ({ jobId }) => this.cancelJob('copy', jobId),
    preview_removal: ({ request }) => {
      const session = this.requireSession(request.session);
      this.state.mountedCard(session.managedCard?.volume?.root, session.managedCard?.volume?.identity);
      const files = this.removalFiles(session).map(({ path, bytes }) => ({ path, bytes }));
      return { files, totalBytes: files.reduce((sum, file) => sum + file.bytes, 0) };
    },
    remove_unlisted: ({ request, approved }) => {
      const session = this.requireSession(request.session);
      const card = this.state.mountedCard(session.managedCard?.volume?.root, session.managedCard?.volume?.identity);
      const current = this.removalFiles(session);
      const same = current.length === approved.files.length
        && current.every((file, index) => file.path === approved.files[index].path && file.bytes === approved.files[index].bytes);
      if (!same) fail('The SD card changed since the removal preview. Compare again before removing files.');
      const remove = new Set<DemoFile>(current.map(item => item.file));
      card.files = card.files.filter(file => !remove.has(file));
      this.session = null;
      return { removed: remove.size, issues: [] };
    },

    // ----- Setup: library location, import, maintenance and deletion -----
    preview_library_creation: ({ parent, name }) => this.libraryLocation(parent, name),
    create_library: ({ parent, name, expected }) => {
      const location = this.libraryLocation(parent, name);
      if (!expected || expected.root !== location.root) fail('The library location changed. Review it again.');
      this.state.shelveLibrary();
      this.state.library = { id: crypto.randomUUID(), root: location.root, scannedAt: Math.floor(Date.now() / 1000) };
      this.session = null;
      this.importPlan = null;
    },
    activate_library: ({ folder }) => {
      const key = folder.replace(/[\\/]+$/, '').toLowerCase();
      if (this.state.library?.root.toLowerCase() === key) return;
      const shelved = this.state.shelf.get(key) ?? fail(`No managed library was found in ${folder}.`);
      this.state.shelveLibrary();
      this.state.shelf.delete(key);
      this.state.library = shelved.library;
      this.state.lists = shelved.lists;
      this.state.setEntries(shelved.entries);
      this.session = null;
      this.importPlan = null;
    },
    preview_library_import: async ({ roots, art, progress }) => {
      const library = this.requireLibrary();
      if (!roots.length) fail('Add at least one source folder.');
      const libraryRoot = library.root.toLowerCase();
      const files = roots.flatMap(root => {
        const key = root.replace(/[\\/]+$/, '').toLowerCase();
        if (key === libraryRoot || key.startsWith(`${libraryRoot}\\`) || libraryRoot.startsWith(`${key}\\`)) {
          fail(`${root} overlaps the managed library at ${library.root}. Choose a source outside the library.`);
        }
        const source = this.state.importSources.find(item => item.root.toLowerCase() === key);
        return (source?.files ?? []).map(file => ({ root: source!.root, file }));
      });
      const { job, done } = this.startJob('library', 'active');
      const check = () => { if (job.cancelled) fail('Job cancelled. Completed files are preserved.'); };
      try {
        for (const [index, { root, file }] of files.entries()) {
          progress({ phase: 'discover', current: `${root}\\${file.source}`, items_done: index + 1, items_total: 0, bytes_done: 0, bytes_total: 0 });
          await this.pause(this.timing.stepMs * 2);
          check();
        }
        const total = files.reduce((sum, { file }) => sum + file.bytes, 0);
        let hashed = 0;
        for (const [index, { root, file }] of files.entries()) {
          progress({ phase: 'fingerprint', current: `${root}\\${file.source}`, items_done: index, items_total: files.length, bytes_done: hashed, bytes_total: total });
          await this.pause(this.timing.stepMs * 3);
          check();
          hashed += file.bytes;
        }
        const unmapped = [...new Set(files.map(({ file }) => file.folder)
          .filter(folder => !systemIds.has(folder) && !this.state.mappings.has(folder.toLowerCase())))];
        const planned = files.flatMap(({ root, file }) => {
          const system = systemIds.has(file.folder) ? file.folder : this.state.mappings.get(file.folder.toLowerCase());
          if (!system) return [];
          const path = `${system}/${file.name}`;
          const duplicate = this.state.entriesByPath.has(path.toLowerCase());
          const folder = file.source.slice(0, file.source.lastIndexOf('\\'));
          return [{ root, file, item: {
            source: `${root}\\${file.source}`, path, system, status: file.status, duplicate, detected: file.detected,
            parts: [{ path, hashes: { size: file.bytes }, existing: duplicate }],
            artwork: art && file.boxArt ? [{ source: `${root}\\${folder}\\Imgs\\${stem(file.name)}.png`, kind: 'boxArt', size: 184320 }] : [],
          } }];
        });
        const fresh = planned.filter(entry => !entry.item.duplicate);
        const datasets: Record<string, string> = {};
        for (const entry of this.state.entries) {
          if (datasets[entry.system]) continue;
          const dataset = this.evidenceOf(entry).dataset;
          if (typeof dataset === 'string') datasets[entry.system] = dataset;
        }
        const libraryBytes = this.state.entries.reduce((sum, entry) => sum + entry.bytes, 0);
        const plan = {
          id: crypto.randomUUID(), items: planned.map(entry => entry.item), issues: [], unmapped,
          bytes: fresh.reduce((sum, entry) => sum + entry.file.bytes, 0),
          largest: fresh.reduce((max, entry) => Math.max(max, entry.file.bytes), 0),
          free: Math.max(0, 1_000_204_886_016 - libraryBytes), datasets,
        };
        this.importPlan = { plan, files: planned.map(({ root, file }) => ({ root, file })) };
        return plan;
      } finally {
        done();
      }
    },
    execute_library_import: async ({ id, selected, progress }) => {
      const library = this.requireLibrary();
      const pending = this.importPlan;
      if (!pending || pending.plan.id !== id) fail('Review the import again.');
      const indexes = [...new Set(selected)].sort((a, b) => a - b);
      if (indexes.some(index => !pending.plan.items[index])) fail('Review the import again.');
      const { job, done } = this.startJob('library', 'active');
      const total = indexes.reduce((sum, index) => sum + pending.files[index].file.bytes, 0);
      let imported = 0;
      let duplicates = 0;
      let copiedBytes = 0;
      try {
        for (const [position, index] of indexes.entries()) {
          const item = pending.plan.items[index];
          const { file } = pending.files[index];
          progress({ phase: 'import', current: item.path, items_done: position, items_total: indexes.length, bytes_done: copiedBytes, bytes_total: total });
          await this.pause(this.timing.stepMs * 4);
          if (job.cancelled) fail('Job cancelled. Completed files are preserved.');
          copiedBytes += file.bytes;
          if (item.duplicate) { duplicates++; continue; }
          this.state.setEntries([...this.state.entries, this.importedEntry(item.path, item.source, file, item.artwork.length > 0)]
            .sort((a, b) => a.path.localeCompare(b.path)));
          imported++;
        }
        progress({ phase: 'import', current: '', items_done: indexes.length, items_total: indexes.length, bytes_done: total, bytes_total: total });
        library.scannedAt = Math.floor(Date.now() / 1000);
        this.importPlan = null;
        return { imported, duplicates, issues: [] };
      } finally {
        done();
      }
    },
    library_maintenance: async ({ action, progress }) => {
      const library = this.requireLibrary();
      this.importPlan = null;
      const { job, done } = this.startJob('library', 'active');
      try {
        if (action === 'backup') {
          await this.pause(this.timing.stepMs * 6);
          const stamp = new Date().toISOString().slice(0, 19).replace(/[-:T]/g, '');
          return [`Snapshot saved to ${library.root}\\.romnomicon\\backups\\library-${stamp}.db`];
        }
        const verb = action === 'verify' ? 'Verifying' : action === 'rebuild' ? 'Indexing' : 'Checking';
        for (const [index, entry] of this.state.entries.entries()) {
          if (index % 12 === 0) {
            progress(`${verb} ${entry.path}`);
            await this.pause(this.timing.stepMs);
          }
          if (job.cancelled) fail('Job cancelled. Completed files are preserved.');
        }
        library.scannedAt = Math.floor(Date.now() / 1000);
        if (action === 'rebuild') {
          // A rebuilt index starts without saved lists or artwork associations, as on the desktop.
          this.state.lists = [];
          for (const entry of this.state.entries) entry.artStored = false;
          this.session = null;
          return ['Index rebuilt from managed ROM files. The previous database is preserved.'];
        }
        return [];
      } finally {
        done();
      }
    },
    library_delete_preview: () => {
      const library = this.requireLibrary();
      this.deleteToken = crypto.randomUUID();
      return this.deletePreview(library, this.deleteToken);
    },
    delete_library: ({ token }) => {
      const library = this.requireLibrary();
      if (!this.deleteToken || token !== this.deleteToken) fail('Review what will be deleted again.');
      const preview = this.deletePreview(library, token);
      this.deleteToken = null;
      this.state.lastSystems.delete(library.id);
      this.state.library = null;
      this.state.lists = [];
      this.state.setEntries([]);
      this.session = null;
      this.importPlan = null;
      return preview;
    },
    save_folder_mapping: ({ folder, system }) => {
      if (system !== null && !systemIds.has(system)) fail(`Unknown system ${system}.`);
      if (!folder.trim()) fail('Choose a folder to map.');
      this.state.mappings.set(folder.trim().toLowerCase(), system);
    },

    // ----- Art -----
    art_catalogue: ({ media }) => {
      this.requireLibrary();
      return this.state.entries.map(entry => ({
        system: entry.system, path: entry.item, pcHint: entry.path,
        artwork: media === 'boxArt' && entry.artStored ? artReference(entry.id) : undefined,
        artworkTypes: entry.artStored ? ['boxArt' as const] : [],
      }));
    },
    preview_art_import: ({ library }) => {
      this.requireActiveRoms(library);
      return this.state.entries.filter(entry => entry.localImages.length && !entry.artStored).map(entry => ({
        item: { system: entry.system, path: entry.item }, kind: 'boxArt' as const, candidates: entry.localImages,
        issue: entry.localImages.length > 1 ? 'Several images match this ROM. Choose one.' : null,
      }));
    },
    import_artwork: ({ library, choices }) => {
      this.requireActiveRoms(library);
      const issues: string[] = [];
      let imported = 0;
      for (const choice of choices) {
        const entry = this.state.entriesByPath.get(`${choice.item.system}/${choice.item.path}`.toLowerCase());
        if (!entry || !entry.localImages.includes(choice.path)) {
          issues.push(`${choice.item.path}: the image is no longer available.`);
          continue;
        }
        entry.artStored = true;
        entry.localImages = [];
        imported++;
      }
      return { imported, issues };
    },

    // ----- Artwork scraping (simulated; no provider is contacted) -----
    scrape_artwork: async ({ request, progress }) => {
      this.requireActiveRoms(request.library);
      if (this.running('scrape')) fail('An artwork scrape is already running.');
      let targets: DemoEntry[];
      if (request.scope === 'items') {
        targets = request.items.flatMap(item => {
          const entry = this.state.entriesByPath.get(`${item.system}/${item.path}`.toLowerCase());
          return entry ? [entry] : [];
        });
      } else if (request.scope === 'system') {
        targets = this.state.entries.filter(entry => entry.system === request.system);
      } else if (request.scope === 'library') {
        targets = [...this.state.entries];
      } else {
        fail('Choosing a match by hand is not simulated in the browser demo.');
      }
      const counts = { queued: targets.length, processed: 0, downloaded: 0, skipped: 0, unmatched: 0, failed: 0 };
      const results: ScrapeResult[] = [];
      const provider = this.state.settings.scraper?.provider ?? 'automatic';
      const { job, done } = this.startJob('scrape', request.jobId);
      let cancelled = false;
      try {
        for (const entry of targets) {
          if (job.cancelled) { cancelled = true; break; }
          progress({ jobId: request.jobId, ...counts, current: entry.path });
          const item = { system: entry.system, path: entry.item };
          let result: ScrapeResult;
          if (provider === 'screenscraper') {
            result = { item, status: 'failed', message: 'ScreenScraper is not available in the browser demo.' };
          } else if (request.media !== 'boxArt') {
            result = { item, status: 'unmatched', message: 'The demo simulates 2D box art only.' };
          } else if (entry.artStored && !request.replace) {
            result = { item, status: 'skipped', message: 'Artwork is already stored.' };
          } else if (!entry.boxArt) {
            result = { item, status: 'unmatched', message: 'No Libretro box art matches this ROM.' };
          } else {
            await this.pause(this.timing.stepMs * 2);
            if (job.cancelled) { cancelled = true; break; }
            entry.artStored = true;
            entry.localImages = [];
            result = { item, status: 'downloaded', message: 'Downloaded 2D box art.', provider: 'Libretro' };
          }
          results.push(result);
          counts.processed++;
          if (result.status === 'downloaded') counts.downloaded++;
          else if (result.status === 'skipped') counts.skipped++;
          else if (result.status === 'unmatched') counts.unmatched++;
          else counts.failed++;
        }
        progress({ jobId: request.jobId, ...counts });
        return {
          jobId: request.jobId, ...counts, cancelled, results,
          ...(provider === 'screenscraper' && !cancelled ? { screenScraperIssue: 'apiSetupMissing' as const } : {}),
        };
      } finally {
        done();
      }
    },
    cancel_scrape_artwork: ({ jobId }) => this.cancelJob('scrape', jobId),
    update_scraper_settings: ({ scraper }) => {
      this.state.settings.scraper = { ...scraper };
      return this.settingsView();
    },
    open_screenscraper_registration: () =>
      fail('The browser demo does not open other websites. Register at screenscraper.fr if you use the desktop app.'),
    save_scraper_account: () => fail('ScreenScraper accounts are disabled in the browser demo. Nothing was sent or stored.'),
    test_scraper_account: () => fail('No ScreenScraper account can be configured in the browser demo.'),
    disconnect_scraper_account: () => ({ configured: false }),

    // ----- MinUI card setup -----
    minui_kit_status: () => this.minui.kitStatus(),
    import_minui_kit: ({ folder }) => this.minui.importKit(folder),
    set_default_minui_release: ({ version }) => this.minui.setDefaultRelease(version),
    add_minui_boot_logos: ({ paths }) => this.minui.addLogos(paths),
    select_minui_boot_logo: ({ id }) => this.minui.selectLogo(id),
    flip_minui_boot_logo: ({ id }) => this.minui.flipLogo(id),
    remove_minui_boot_logo: ({ id }) => this.minui.removeLogo(id),
    set_minui_image: ({ slot, path }) => this.minui.setImage(slot, path),
    flip_minui_image: ({ slot }) => this.minui.flipImage(slot),
    reset_minui_image: ({ slot }) => this.minui.resetImage(slot),
    use_saved_minui_image: ({ slot, id }) => this.minui.useSavedImage(slot, id),
    remove_saved_minui_image: ({ id }) => this.minui.removeSavedImage(id),
    set_minui_map: ({ key, path }) => this.minui.setMap(key, path),
    reset_minui_map: ({ key }) => this.minui.resetMap(key),
    export_minui_map: ({ key, folder }) => this.minui.exportMap(key, folder),
    set_minui_pak: ({ platform, name, folder }) => this.minui.setPak(platform, name, folder),
    add_minui_pak: ({ platform, folder }) => this.minui.addPak(platform, folder),
    reset_minui_pak: ({ platform, name }) => this.minui.resetPak(platform, name),
    open_minui_export_folder: () => this.minui.openExportFolder(),
    preview_minui_plan: ({ cardId, request }) => this.minui.preview(cardId, request),
    apply_minui_plan: ({ planId, progress }) => this.minui.apply(planId, progress, () => this.pause(this.timing.stepMs)),

    // ----- BIOS -----
    scan_bios: async ({ folder }) => {
      const chosen = folder ?? this.state.settings.bios_folder ?? fail('Choose the local BIOS folder.');
      const library = this.state.library?.root.toLowerCase();
      const key = chosen.replace(/[\\/]+$/, '').toLowerCase();
      if (library && (key === library || key.startsWith(`${library}\\`) || library.startsWith(`${key}\\`))) {
        fail('Choose a local BIOS folder separate from the ROM library.');
      }
      await this.pause(this.timing.stepMs * 4);
      const files = key === BIOS_FOLDER.toLowerCase() ? this.state.bios.files : [];
      const scan = {
        scanned_at_ms: Date.now(),
        inventory: { files: files.map(file => ({ path: file.name, systems: file.systems })), issues: [] },
      };
      this.state.settings.bios_folder = chosen;
      this.state.settings.bios_scan = scan;
      return scan;
    },
    preview_bios: ({ request }) => {
      const session = this.requireSession(request.session);
      const card = session.managedCard ?? fail('BIOS uploads need a ROM list or library source and an SD card destination.');
      this.state.mountedCard(card.volume?.root, card.volume?.identity);
      const options = request.bios ?? fail('Choose the SD card firmware for BIOS placement.');
      if (!options.firmware) fail('Choose the SD card firmware for BIOS placement.');
      if (!this.state.settings.bios_scan) fail('Choose and scan your local BIOS folder on the BIOS page first.');
      const root = card.volume!.root;
      let folder: string;
      if (options.firmware === 'generic') {
        const chosen = options.genericFolder ?? fail('Choose the SD card BIOS folder.');
        if (!chosen.toLowerCase().startsWith(root.toLowerCase())) fail(`Choose a folder on ${root}.`);
        folder = chosen.slice(root.length).replaceAll('\\', '/').replace(/^\/+|\/+$/g, '');
      } else {
        folder = BIOS_FOLDERS[options.firmware];
      }
      const systems = [...new Set([
        ...card.files.map(file => file.system),
        ...request.selections.map(selection => session.items[selection.index]?.system).filter(Boolean),
      ])].sort();
      const local = this.state.settings.bios_scan.inventory.files;
      const rows: BiosPreviewRow[] = [];
      for (const system of systems) {
        const groups = biosRules(options.firmware, system);
        if (!groups.length) {
          rows.push({ system, destination: null, source: null, status: 'no-mapping', detail: null });
          continue;
        }
        const systemFolder = systemBiosFolder(options.firmware, folder, system);
        for (const choices of groups) {
          const present = choices.find(([, filename]) => card.bios.includes(`${systemFolder}/${filename}`));
          const available = choices.find(([name]) => local.some(file => file.path === name && file.systems.includes(system)));
          if (present) rows.push({ system, destination: `${systemFolder}/${present[1]}`, source: null, status: 'present', detail: null });
          else if (available) rows.push({ system, destination: `${systemFolder}/${available[1]}`, source: `${this.state.settings.bios_folder}\\${available[0]}`, status: 'ready', detail: null });
          else rows.push({ system, destination: `${systemFolder}/${choices[0][1]}`, source: null, status: 'missing', detail: null });
        }
      }
      const preview = { id: crypto.randomUUID(), folder, rows, issues: [] };
      this.biosPlans.set(preview.id, { session: session.id, card, rows });
      return preview;
    },
  };

  // ----- Helpers used by the handlers -----

  private requireActiveRoms(folder: string) {
    const library = this.requireLibrary();
    if (folder !== `${library.root}\\Roms`) fail('Select the active managed library.');
    return library;
  }

  /** Validates a new library location: a named child of the chosen parent folder. */
  private libraryLocation(parent: string, name: string): LibraryLocation {
    const trimmed = name.trim();
    if (!trimmed || /[<>:"/\\|?*]/.test(trimmed) || /^\.+$/.test(trimmed)) {
      fail('Enter a folder name without \\ / : * ? " < > |.');
    }
    if (!/^[A-Z]:\\/i.test(parent)) fail('Choose a folder on a local drive.');
    const root = `${parent.replace(/[\\/]+$/, '')}\\${trimmed}`;
    const key = root.toLowerCase();
    if (this.state.library?.root.toLowerCase() === key || this.state.shelf.has(key)) {
      fail(`${root} already exists. Choose a new folder name.`);
    }
    return { root, volume: 'demo-volume-library' };
  }

  private deletePreview(library: { root: string }, token: string): DeletePreview {
    return {
      root: library.root,
      rom_files: this.state.entries.reduce((sum, entry) => sum + entry.files.length, 0),
      metadata_files: 3 + this.state.lists.length + this.state.entries.filter(entry => entry.artStored).length,
      bytes: this.state.entries.reduce((sum, entry) => sum + entry.bytes, 0),
      kept: [`${library.root}\\README.txt`],
      token,
    };
  }

  private evidenceOf(entry: DemoEntry): Record<string, unknown> {
    try { return JSON.parse(entry.evidence) as Record<string, unknown>; } catch { return {}; }
  }

  /** A library entry for an imported demo file. Hashes are simulated and marked as such in the evidence. */
  private importedEntry(path: string, source: string, file: SeedImportFile, withArt: boolean): DemoEntry {
    const digest = (seed: string, length: number) => {
      let hash = 2166136261;
      let out = '';
      while (out.length < length) {
        for (const char of seed + out.length) hash = Math.imul(hash ^ char.charCodeAt(0), 16777619) >>> 0;
        out += hash.toString(16).padStart(8, '0');
      }
      return out.slice(0, length);
    };
    const hashes = { size: file.bytes, crc: digest(path, 8), md5: digest(`md5${path}`, 32), sha1: digest(`sha1${path}`, 40), sha256: digest(`sha256${path}`, 64) };
    const { system, item } = { system: path.slice(0, path.indexOf('/')), item: path.slice(path.indexOf('/') + 1) };
    const reference = this.state.referenceStatus.info;
    const evidence = {
      candidates: file.status === 'identified' ? [{ filename: file.name, strongHash: true }] : [],
      dataset: file.status === 'identified' ? `${reference?.provider ?? 'No-Intro'} (demo)` : null,
      simulated: true,
      reference: reference ? { provider: reference.provider, snapshot: reference.snapshot } : null,
      system,
    };
    return {
      id: crypto.randomUUID(), path, status: file.status, hashes, files: [{ path, hashes }], sources: [source],
      evidence: JSON.stringify(evidence), boxArt: file.boxArt, system, item, bytes: file.bytes,
      artStored: withArt && !!file.boxArt, localImages: [],
    };
  }
  private windowSize(width: number, height: number) {
    if (!Number.isInteger(width) || !Number.isInteger(height) || width < WINDOW.minWidth || height < WINDOW.minHeight
      || width > WINDOW.maxWidth || height > WINDOW.maxHeight) {
      fail('The window size is outside the allowed range.');
    }
    this.state.settings.window_width = width;
    this.state.settings.window_height = height;
    return this.settingsView();
  }

  private register(card: DemoCard) {
    const now = nowIso();
    card.registered = true;
    card.registeredAt ??= now;
    card.lastSeenAt = now;
  }

  private validRecord(card: DemoCard, record: CardRecord): CardRecord {
    const name = record.name.trim();
    if (!name) fail('Enter a card name.');
    if (name.length > 64) fail('The card name is too long.');
    if (/^[\\/]|\.\.|:/.test(record.romRoot)) fail('The ROM folder must be a folder on this card.');
    let device = record.device;
    if (device) {
      const deviceName = device.name.trim();
      if (!deviceName) fail('Enter the handheld name or choose No handheld.');
      if (!device.id) device = { id: `device-${crypto.randomUUID()}`, name: deviceName, variant: device.variant.trim() };
      if (!this.state.devices[device.id]) this.state.devices[device.id] = { name: device.name, variant: device.variant };
    }
    const existing = card.record;
    return {
      ...record, schemaVersion: 2, name, device,
      cardId: existing?.cardId ?? crypto.randomUUID(),
      createdAt: existing?.createdAt ?? nowIso(),
      lastSyncedAt: existing?.lastSyncedAt ?? null,
    };
  }

  private unknownFirmware(card: DemoCard): FirmwareDetection {
    return {
      status: 'unknown', candidates: [], profile: null, firmwareVersion: null,
      romRoot: card.files.length ? 'Roms' : null, notes: [], issues: [],
    };
  }

  private layout(target: DemoCard | DemoDirectory): FolderClassification[] {
    return Object.entries(target.folders)
      .map(([system, name]) => ({
        name, system, status: 'recognized' as const,
        romLikeFiles: target.files.filter(file => file.system === system).length,
      }))
      .sort((a, b) => a.name.localeCompare(b.name));
  }

  private checkSelections(session: Session, indexes: number[]) {
    for (const index of indexes) {
      if (session.rows[index]?.status !== 'only-a') fail('Only ROMs found only in the source can be copied. Compare again.');
    }
  }

  private transferBlocker(session: Session, source: DemoCard | DemoDirectory | null, destination: DemoCard | DemoDirectory | null) {
    if (session.destination.kind === 'library') return 'The managed library is read-only in Compare. Import ROMs through Setup.';
    if (source && source === destination) return 'The source and destination are the same folder.';
    return null;
  }

  /** The bytes a selected row copies, read from its source side. */
  private sourceFile(session: Session, index: number) {
    const item = session.items[index];
    const source = session.source;
    if (source.kind === 'list' || source.kind === 'library') {
      const entry = session.entries[index] ?? fail(`${item.path} is no longer in the library. Compare again.`);
      return { bytes: entry.bytes };
    }
    const target = source.kind === 'card' ? this.state.mountedCard(source.root, source.identity) : this.state.directoryAt(source.path ?? '');
    const file = target.files.find(candidate => nameKey(candidate.system, candidate.item) === nameKey(item.system, item.path))
      ?? fail(`${item.path} is no longer in the source. Compare again.`);
    return { bytes: file.bytes };
  }
}

