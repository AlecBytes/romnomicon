/**
 * Read-only save discovery on a registered SD card (`discover_card_saves`).
 * These shapes mirror `core::saves` in the Rust core. Paths are card-relative.
 * A ROM `identity` is set only when the ROM's bytes matched the reference data;
 * filenames never identify a game across devices.
 */
import type { Firmware } from '../cards-shared';

export type SaveFamily = 'save' | 'state';
export type SaveKind = 'save' | 'rtc' | 'state' | 'statePreview' | 'stateDisc';
export type SaveLayout = 'flat' | 'perCore' | 'perTag' | 'perTagCore' | 'perRomFolder' | 'perContentDir' | 'perContentDirCore';

/** An owner-defined save folder, relative to the card root. Content-folder layouts come from RetroArch settings only. */
export interface CustomSaveMapping {
  id: string;
  root: string;
  type: SaveFamily;
  layout: Exclude<SaveLayout, 'perContentDir' | 'perContentDirCore'>;
  /** A catalog pattern set, such as `retroarch-savefile`. */
  patterns: string;
  system?: string | null;
  core?: string | null;
  exclude?: string[];
}

export interface RetroArchSaveConfig {
  /** Card-relative path of `retroarch.cfg`. */
  config: string;
  /** The card's mount point on the handheld, such as `/mnt/SDCARD`. */
  mountPrefix?: string | null;
  /** Card-relative RetroArch folder that `:` paths refer to. */
  appDir?: string | null;
}

export interface SaveDiscoveryRequest {
  custom: CustomSaveMapping[];
  retroarch: RetroArchSaveConfig | null;
  /** Hash matched cartridge ROMs against the bundled reference data. */
  verifyRoms: boolean;
}

export type SaveDiscoveryStatus = 'scanned' | 'noSaveFolders' | 'inaccessible' | 'unsupported' | 'unknownFirmware' | 'needsConfiguration';

export interface SaveRuleSummary {
  id: string; label: string; firmware: Firmware; catalogVersion: string; verifiedRelease: string;
  releaseVerified: boolean; cardVerified: boolean; sources: string[];
}

export interface SaveLocationReport {
  id: string; source: 'rule' | 'retroArch' | 'custom'; root: string; family: SaveFamily; layout: SaveLayout;
  profile: string | null; subprofile: string | null; state: 'found' | 'missing' | 'unreadable' | 'refused';
  files: number; skipped: number; message: string | null;
}

export interface RomIdentity { system: string; referenceName: string; sha1: string; provider: string; snapshot: string; }

export interface RomMatch {
  status: 'matched' | 'ambiguous' | 'unmatched';
  method: 'fileName' | 'componentFileName' | 'stem' | 'componentStem' | null;
  confidence: 'high' | 'medium' | 'low' | 'none';
  candidates: { path: string; system: string | null }[];
  identity: RomIdentity | null;
  note: string | null;
}

export interface SaveFile {
  path: string; location: string; source: SaveLocationReport['source']; profile: string | null; subprofile: string | null;
  kind: SaveKind; slot: string | null; autoSlot: boolean; name: string; core: string | null; tag: string | null;
  romFolder: string | null; contentFolder: string | null; system: string | null; size: number; modifiedMs: number | null;
  group: string; primary: boolean; rom: RomMatch;
}

export interface RomInventoryReport {
  root: string | null; state: 'scanned' | 'missing' | 'unreadable' | 'notConfigured' | 'notScanned';
  roms: number; verified: boolean; issues: string[];
}

export interface SaveDiscovery {
  status: SaveDiscoveryStatus; catalogVersion: string; rule: SaveRuleSummary | null; locations: SaveLocationReport[];
  files: SaveFile[]; truncated: boolean; romInventory: RomInventoryReport; warnings: string[]; issues: string[];
}

export interface CardSaveDiscovery { cardId: string; cardName: string; volumeIdentity: string; root: string; discovery: SaveDiscovery; }
