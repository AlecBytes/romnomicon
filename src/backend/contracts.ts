/**
 * Request and response shapes exchanged with the backend. Every backend
 * implementation (desktop Tauri today, the browser demo later) produces and
 * accepts exactly these shapes. Types that already live beside the UI that
 * owns them are imported rather than duplicated.
 */
import type { ScrapeItem, ScrapeMedia, ScraperPreferences } from '../artwork-scraper';
import type { DeviceProfile, Firmware } from '../cards-shared';
import type { Capabilities } from '../compare-endpoints';
import type { Row } from '../comparison';
import type { LibraryDisplaySettings } from '../library-display';

// ----- Settings and lists -----

export interface ListItem extends ScrapeItem { artwork?: string; artworkTypes?: ScrapeMedia[]; }
export type ListArt = ScrapeMedia | 'none';
export interface Profile { artworkType?: ListArt; id: string; name: string; entries?: string[]; items?: ListItem[]; }
export type MenuPosition = 'top' | 'left' | 'right';
export type Theme = 'retro-vibes' | 'retro-emo' | 'dark-mode' | 'nintendo-purple' | 'matrix';
export interface Settings {
  left: string | null; menu_position: MenuPosition; hidden_pages: string[]; theme: Theme; systems_sidebar_width: number;
  window_width: number; window_height: number; bios_folder: string | null; bios_scan: BiosScan | null;
  profiles: Profile[]; devices: Record<string, DeviceProfile>; scraper?: ScraperPreferences;
  library_display: LibraryDisplaySettings;
}
/** `[id, name, extensions]` for every supported system. */
export type Systems = [string, string, string[]][];
export interface ReferenceStatus {
  info: {
    provider: string; snapshot: string; homepage: string; terms: string; license: string; records: number;
    systems: string[]; sources: { provider: string; homepage: string; terms: string; snapshot: string }[];
  } | null;
  error: string | null;
}

// ----- Managed library -----

export interface LibraryLocation { root: string; volume: string; }
export interface ImportItem {
  source: string; path: string; system: string; status: string; duplicate: boolean; detected: string;
  parts: { path: string; hashes: { size: number }; existing: boolean }[];
  artwork: { source: string; kind: string; size: number }[];
}
export interface ImportPlan {
  id: string; items: ImportItem[]; issues: string[]; unmapped: string[]; bytes: number; largest: number;
  free: number; datasets: Record<string, string>;
}
export interface ImportReport { imported: number; duplicates: number; issues: string[]; }
export interface DeletePreview { root: string; rom_files: number; metadata_files: number; bytes: number; kept: string[]; token: string; }
export interface LibraryArtworkRow { id: string; listing: string | null; details: string | null; }
export type MaintenanceAction = 'scan' | 'verify' | 'backup' | 'rebuild';

// ----- Artwork -----

export type TransferArtwork = ListArt | 'firmware-default' | 'use-list-setting';
export interface ResolvedTransferArtwork { kind: ScrapeMedia | null; appFallback: boolean; }
export interface ArtReview {
  identity: string; profileId: string; firmware: Firmware | null; choice: TransferArtwork;
  resolved: ResolvedTransferArtwork;
}
export interface ArtImportRow { item: ScrapeItem; kind: ScrapeMedia; candidates: string[]; issue: string | null; }
export interface ArtImportChoice { item: ScrapeItem; kind: ScrapeMedia; path: string; }
export interface ArtApproval { index: number; kind: ScrapeMedia; destination: string; digest: number[]; }
export interface ArtUploadRow {
  index: number; rom: string; status: string; destination: string | null; message?: string; approval: ArtApproval | null;
}

// ----- Compare, copy and removal -----

/** The typed endpoint the backend resolves and validates. */
export type EndpointRequest =
  | { kind: 'library' }
  | { kind: 'list'; profileId: string }
  | { kind: 'directory'; path: string | null }
  | { kind: 'card'; root: string | undefined; identity: string | undefined; fallback: string | null; folder: string | null };
export interface Comparison {
  session: string; capabilities: Capabilities; rows: Row[]; issues: string[]; transferArtwork: ResolvedTransferArtwork;
}
export type ComparisonProgress =
  | { phase: 'scan-source' | 'scan-destination' }
  | { phase: 'match-names'; checked: number; total: number };
/** Identifies the comparison session that copy, BIOS, artwork and removal commands act on. */
export interface ComparisonRequest { session: string; artworkFirmware: Firmware | null; transferArtwork: TransferArtwork; }
export interface CopySelection { index: number; direction: 'to-card'; }
export interface BiosOptions { firmware: Firmware | ''; genericFolder: string | null; }
export interface TransferOptions {
  selections: CopySelection[]; destinations: Record<string, string>;
  existingDestinations?: string[];
  bios: BiosOptions | null;
  biosPlanId: string | null; artworkOnly?: boolean; artApproval?: ArtApproval[]; artReview?: ArtReview;
  /** Upload the reviewed BIOS proposal (which may cover the selected ROMs) without copying ROMs. */
  biosOnly?: boolean;
}
export type TransferRequest = ComparisonRequest & TransferOptions;
export interface CopyReport {
  copied: number; bios_copied: number; artwork_copied: number; artwork_issues: string[]; issues: string[];
  cancelled: boolean; cardWarning: string | null;
}
export interface CopyProgress { checked: number; total: number; current: string; }
export interface CopyFolderPlan {
  key: string; direction: 'to-card'; system: string; label: string; candidates: string[]; proposed: string | null;
  createOptions: string[];
}
export interface RemovalPreview { files: { path: string; bytes: number }[]; totalBytes: number; }
export interface RemovalReport { removed: number; issues: string[]; }

// ----- BIOS -----

export interface BiosInventory { files: { path: string; systems: string[] }[]; issues: string[]; }
export interface BiosScan { scanned_at_ms: number; inventory: BiosInventory; }
export interface BiosPreviewRow {
  system: string;
  destination: string | null;
  source: string | null;
  status: 'ready' | 'present' | 'missing' | 'conflict' | 'no-mapping';
  detail: string | null;
}
export interface BiosPreview { id: string; folder: string; rows: BiosPreviewRow[]; issues: string[]; }
