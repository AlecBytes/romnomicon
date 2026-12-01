import catalogueJson from '../../core/src/system-folders.json';
import librarySeedJson from './seed/library.json';
import scenarioSeedJson from './seed/scenario.json';
import type { CardRecord, DeviceProfile, FirmwareDetection } from '../cards-shared';
import type { Profile, ReferenceStatus, Settings } from '../backend/contracts';
import { assertValidSeed } from './seed-validate';
import type { LibrarySeed, LibrarySeedEntry, ScenarioSeed, SeedFile, SeedVolume } from './seed-types';

export interface SystemDefinition {
  id: string; label: string; preferredFolder: string; aliases: string[]; tags?: string[]; extensions?: string[];
}
export const systemCatalogue: SystemDefinition[] = (catalogueJson as { systems: SystemDefinition[] }).systems;
export const systemIds: ReadonlySet<string> = new Set(systemCatalogue.map(system => system.id));
export const systemById = new Map(systemCatalogue.map(system => [system.id, system]));

/** A library entry with the parts the simulation needs precomputed. */
export interface DemoEntry extends LibrarySeedEntry {
  system: string;
  /** Path below the system folder, as used in lists and comparisons. */
  item: string;
  /** Total bytes of the entry's files. */
  bytes: number;
}

/** A ROM on a virtual card or directory. */
export interface DemoFile { system: string; item: string; bytes: number; art: boolean; entry: DemoEntry | null; }

export interface DemoCard {
  key: string;
  volume: SeedVolume | null;
  /** Whether the card is currently inserted. A card with a volume starts mounted. */
  mounted: boolean;
  capacity: number;
  reservedBytes: number;
  /** System ID → existing ROM folder name on the card. */
  folders: Record<string, string>;
  record: CardRecord | null;
  /** Changes whenever `card.json` is written; mirrors the backend revision hash. */
  revision: string | null;
  registered: boolean;
  registeredAt: string | null;
  lastSeenAt: string | null;
  lastAvailable: number | null;
  defaultList: string | null;
  firmware: FirmwareDetection | null;
  files: DemoFile[];
}

export interface DemoDirectory { path: string; folders: Record<string, string>; files: DemoFile[]; }

export interface DemoSeed { library: LibrarySeed; scenario: ScenarioSeed; }

export const defaultSeed: DemoSeed = {
  library: librarySeedJson as unknown as LibrarySeed,
  scenario: scenarioSeedJson as unknown as ScenarioSeed,
};

/** Key used to match ROMs: canonical system plus the filename, regardless of subfolder. */
export function nameKey(system: string, item: string) {
  return `${system}|${item.slice(item.lastIndexOf('/') + 1).toLowerCase()}`;
}

export function splitPath(path: string) {
  const slash = path.indexOf('/');
  return { system: path.slice(0, slash), item: path.slice(slash + 1) };
}

export function nowIso() {
  return new Date().toISOString().replace(/\.\d+Z$/, 'Z');
}

/**
 * The complete simulated world. It is rebuilt from the seed on construction and
 * on `reset()`, and never persisted, so every page load and tab starts fresh.
 */
export class DemoState {
  entries: DemoEntry[] = [];
  entriesById = new Map<string, DemoEntry>();
  entriesByPath = new Map<string, DemoEntry>();
  library!: { id: string; root: string; scannedAt: number } | null;
  settings!: Omit<Settings, 'left' | 'profiles' | 'devices'>;
  devices: Record<string, DeviceProfile> = {};
  lists: Profile[] = [];
  cards: DemoCard[] = [];
  directories: DemoDirectory[] = [];
  pickers: Record<string, string | string[]> = {};
  referenceStatus!: ReferenceStatus;
  lastSystems = new Map<string, string>();
  private revisionCounter = 0;

  constructor(private readonly seed: DemoSeed = defaultSeed) {
    assertValidSeed(seed.library, seed.scenario, systemIds);
    this.reset();
  }

  /** Restores the seed. Callers cancel running jobs first. */
  reset() {
    const { library, scenario } = structuredClone(this.seed);
    this.entries = library.entries.map(entry => {
      const { system, item } = splitPath(entry.path);
      return { ...entry, system, item, bytes: entry.files.reduce((sum, file) => sum + file.hashes.size, 0) };
    });
    this.entriesById = new Map(this.entries.map(entry => [entry.id, entry]));
    this.entriesByPath = new Map(this.entries.map(entry => [entry.path.toLowerCase(), entry]));
    this.library = scenario.library;
    this.settings = { ...scenario.settings, bios_folder: null, bios_scan: null };
    this.devices = scenario.devices;
    this.lists = scenario.lists.map(list => ({
      id: list.id, name: list.name, artworkType: list.artworkType,
      items: list.items.map(path => {
        const { system, item } = splitPath(path);
        return { system, path: item, pcHint: path };
      }),
    }));
    this.cards = scenario.cards.map(card => ({
      key: card.key, volume: card.volume, mounted: !!card.volume, capacity: card.capacity, reservedBytes: card.reservedBytes,
      folders: { ...card.folders }, record: card.record, revision: card.record ? this.nextRevision() : null,
      registered: card.registered, registeredAt: card.registeredAt, lastSeenAt: card.lastSeenAt, lastAvailable: null,
      defaultList: card.defaultList, firmware: card.firmware, files: card.files.map(file => this.file(file)),
    }));
    for (const card of this.cards) card.lastAvailable = this.available(card);
    this.directories = scenario.directories.map(directory => this.directory(directory.path, directory.files));
    this.pickers = scenario.pickers;
    this.referenceStatus = scenario.referenceStatus;
    this.lastSystems.clear();
  }

  nextRevision() {
    return `demo-revision-${++this.revisionCounter}`;
  }

  /** ROM folder path for a system on a card or directory. */
  romFolder(card: DemoCard) {
    return `${card.volume?.root ?? ''}${(card.record?.romRoot || 'Roms').replaceAll('/', '\\')}`;
  }

  used(card: DemoCard) {
    return card.reservedBytes + card.files.reduce((sum, file) => sum + file.bytes, 0);
  }

  available(card: DemoCard) {
    return Math.max(0, card.capacity - this.used(card));
  }

  /** The mounted card at `root` whose volume identity matches, or a backend-style error. */
  mountedCard(root: string | undefined, identity: string | undefined) {
    const card = this.cards.find(item => item.mounted && item.volume?.root === root);
    if (!card || card.volume?.identity !== identity) throw 'The SD card changed or was removed. Refresh and select it again.';
    return card;
  }

  cardById(cardId: string) {
    return this.cards.find(card => card.record?.cardId === cardId) ?? null;
  }

  directoryAt(path: string) {
    const key = path.replace(/[\\/]+$/, '').toLowerCase();
    let directory = this.directories.find(item => item.path.toLowerCase() === key);
    if (!directory) {
      directory = this.directory(path.replace(/[\\/]+$/, ''), []);
      this.directories.push(directory);
    }
    return directory;
  }

  makeFile(system: string, item: string, bytes: number, art = false): DemoFile {
    return { system, item, bytes, art, entry: this.entriesByPath.get(`${system}/${item}`.toLowerCase()) ?? null };
  }

  private file(seed: SeedFile): DemoFile {
    const { system, item } = splitPath(seed.path);
    const entry = this.entriesByPath.get(seed.path.toLowerCase()) ?? null;
    return { system, item, bytes: entry?.bytes ?? seed.bytes ?? 0, art: !!seed.art, entry };
  }

  private directory(path: string, files: SeedFile[]): DemoDirectory {
    const demoFiles = files.map(file => this.file(file));
    const folders: Record<string, string> = {};
    for (const file of demoFiles) folders[file.system] = file.system;
    return { path, folders, files: demoFiles };
  }
}
