/**
 * Shapes of the demo seed files in `src/demo/seed/`. `library.json` is generated
 * by `tools/demo-seed/export-demo-seed.mjs`; `scenario.json` is edited by hand.
 * See docs/DEMO_DATA.md.
 */
import type { ScraperPreferences } from '../artwork-scraper';
import type { CardRecord, DeviceProfile, FirmwareDetection } from '../cards-shared';
import type { Hashes } from '../library-shared';
import type { LibraryDisplaySettings } from '../library-display';
import type { ListArt, MenuPosition, ReferenceStatus, Theme } from '../backend/contracts';

export interface LibrarySeedEntry {
  /** Stable record ID. */
  id: string;
  /** `system/relative path` of the launch file. */
  path: string;
  status: string;
  hashes: Hashes;
  files: { path: string; hashes: Hashes }[];
  sources: string[];
  evidence: string;
  /** Public libretro-thumbnails URL, loaded at runtime; `null` when none was found. */
  boxArt: string | null;
}

export interface LibrarySeed {
  schemaVersion: 1;
  generatedFrom: string;
  artworkSource: string;
  entries: LibrarySeedEntry[];
}

/** A file on a virtual card or directory: a library entry by path, or a file only found there. */
export interface SeedFile {
  /** `system/relative path`, the same form as library entry paths. */
  path: string;
  /** Size of a file that is not in the library. Library entries use their own sizes. */
  bytes?: number;
  /** Whether matching box art is already present on the card. */
  art?: boolean;
}

export interface SeedVolume { root: string; label: string; name: string; identity: string; }

export interface SeedCard {
  /** Stable scenario key, used in tests and docs. */
  key: string;
  /** Mounted volume, or `null` for a disconnected card. */
  volume: SeedVolume | null;
  capacity: number;
  /** Bytes used by firmware and other non-ROM content. */
  reservedBytes: number;
  /** System ID → ROM folder name on this card. Missing systems use the catalogue's preferred folder. */
  folders: Record<string, string>;
  /** Portable `.romnomicon/card.json` record, or `null` when the card has none. */
  record: CardRecord | null;
  /** Registered in this PC's card list. */
  registered: boolean;
  registeredAt: string | null;
  lastSeenAt: string | null;
  /** List ID used as this card's default ROM list. */
  defaultList: string | null;
  /** Result of an explicit Scan Card, for cards without details. */
  firmware: FirmwareDetection | null;
  files: SeedFile[];
}

export interface SeedDirectory { path: string; files: SeedFile[]; }

export interface SeedList { id: string; name: string; artworkType: ListArt; items: string[]; }

export interface ScenarioSeed {
  schemaVersion: 1;
  library: { id: string; root: string; scannedAt: number };
  settings: {
    menu_position: MenuPosition; theme: Theme; systems_sidebar_width: number;
    window_width: number; window_height: number;
    library_display: LibraryDisplaySettings; scraper: ScraperPreferences;
  };
  devices: Record<string, DeviceProfile>;
  lists: SeedList[];
  cards: SeedCard[];
  directories: SeedDirectory[];
  /** Folder picker title → fictional answer. Card ROM folder pickers answer `<defaultPath>Roms`. */
  pickers: Record<string, string | string[]>;
  referenceStatus: ReferenceStatus;
}
