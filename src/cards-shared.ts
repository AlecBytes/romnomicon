import type { Backend } from './backend/backend';
import type { CardGamer } from './gamers-shared';

/** Card types and helpers shared by the SD Cards and Compare pages. */
export type Firmware = 'onion' | 'allium' | 'minui' | 'tortos' | 'adam' | 'generic';
export type CardSlot = 'int' | 'ext' | 'sd1' | 'sd2' | 'single' | 'unknown';
export type CardRole = 'system' | 'games' | 'system-and-games' | 'saves' | 'backup' | 'test' | 'unknown';
export interface DeviceProfile { name: string; variant: string; }
export interface CardDevice { id: string; name: string; variant: string; }
/** Mirrors `.romnomicon/card.json`; the Rust core validates every read and write. */
export interface CardRecord {
  schemaVersion: 1 | 2; cardId: string; name: string; device: CardDevice | null;
  firmware: Firmware | null; firmwareVersion: string | null; slot: CardSlot; role: CardRole; romRoot: string; notes: string;
  createdAt: string; lastSyncedAt: string | null;
}
/** One firmware signature found by an explicit card scan. */
export interface FirmwareCandidate {
  id: string; label: string; profile: Firmware | null; confidence: 'strong' | 'family';
  version: string | null; evidence: string[]; warnings: string[];
}
/** Result of a read-only card scan. Only a `match` may prefill the firmware. */
export interface FirmwareDetection {
  status: 'match' | 'ambiguous' | 'unknown'; candidates: FirmwareCandidate[]; profile: Firmware | null;
  firmwareVersion: string | null; romRoot: string | null; notes: string[]; issues: string[];
}
export interface CardFile { status: 'missing' | 'valid' | 'invalid' | 'unsupported'; record: CardRecord | null; revision: string | null; error: string | null; }
export interface CardSaveResult { file: CardFile; warning: string | null; }
export interface Drive { root: string; label: string; name: string; capacity: number | null; identity: string; metadata: CardFile; duplicateId: boolean; identityChanged: boolean; }

export type CardStatus = 'connected' | 'disconnected' | 'unregistered' | 'duplicate' | 'identityChanged' | 'invalidMarker';
export type RomRootState = 'none' | 'ok' | 'missing' | 'unknown';
export interface DefaultList { id: string; name: string | null; state: 'ok' | 'missing' | 'archived' | 'unavailable'; }
export interface CardStorage { total: number; available: number | null; live: boolean; }
/** One row of the SD Cards page: a mounted volume, a registered card, or both. */
export interface CardView {
  key: string; cardId: string | null; status: CardStatus; drive: (Drive & { icon: string | null }) | null; record: CardRecord | null;
  registered: boolean; registeredAt: string | null; lastSeenAt: string | null; lastRoot: string | null;
  storage: CardStorage | null; romRootState: RomRootState; defaultList: DefaultList | null;
  /** The active library's gamer assignment; `null` when unassigned or no library is active. */
  gamer: CardGamer | null;
}
export interface CardsOverview { cards: CardView[]; libraryId: string | null; libraryError: string | null; }
/** Compare handoff from the SD Cards page. Never starts a comparison or transfer. */
export interface CompareHandoff { root: string; identity: string; listId: string | null; }

export const firmwareOptions: readonly { id: Firmware; label: string; folder: string }[] = [
  { id: 'onion', label: 'OnionOS', folder: 'BIOS' },
  { id: 'allium', label: 'Allium', folder: 'BIOS' },
  { id: 'minui', label: 'MinUI', folder: 'Bios' },
  { id: 'tortos', label: 'TortOS', folder: 'Bios' },
  { id: 'adam', label: 'Adam Image (external content card)', folder: 'bios' },
  { id: 'generic', label: 'Generic RetroArch', folder: '' },
];
export const cardSlots: readonly { id: CardSlot; label: string }[] = [
  { id: 'unknown', label: 'Unknown' }, { id: 'int', label: 'INT' }, { id: 'ext', label: 'EXT' },
  { id: 'sd1', label: 'SD1' }, { id: 'sd2', label: 'SD2' }, { id: 'single', label: 'Single slot' },
];
export const cardRoles: readonly { id: CardRole; label: string }[] = [
  { id: 'unknown', label: 'Unknown' }, { id: 'system', label: 'System' }, { id: 'games', label: 'Games' },
  { id: 'system-and-games', label: 'System and games' }, { id: 'saves', label: 'Saves' },
  { id: 'backup', label: 'Backup' }, { id: 'test', label: 'Test' },
];

/**
 * Card capacity as printed on the card. Usable space is slightly below the
 * nominal decimal size, so a volume within 10% under a standard size (…, 16GB,
 * 32GB, 64GB, …) shows that size; anything else, such as a partition, shows its
 * actual size.
 */
export function formatCardCapacity(bytes: number): string {
  for (let megabytes = 64; megabytes <= 4 * 1024 * 1024; megabytes *= 2) {
    const nominal = megabytes * 1e6;
    if (bytes <= nominal && bytes >= nominal * 0.9) {
      return megabytes >= 1024 * 1024 ? `${megabytes / (1024 * 1024)}TB`
        : megabytes >= 1024 ? `${megabytes / 1024}GB` : `${megabytes}MB`;
    }
  }
  return formatBytes(bytes);
}

/** Decimal byte size for storage figures, e.g. 12.4GB. */
export function formatBytes(bytes: number): string {
  const gigabytes = bytes / 1e9;
  if (gigabytes >= 1000) return `${Number((gigabytes / 1000).toFixed(1))}TB`;
  if (gigabytes >= 10) return `${Math.round(gigabytes)}GB`;
  if (gigabytes >= 1) return `${Number(gigabytes.toFixed(1))}GB`;
  return `${Math.max(bytes ? 1 : 0, Math.round(bytes / 1e6))}MB`;
}

export function formatCardTime(value: string | null) {
  return value ? new Date(value).toLocaleString() : 'Never';
}

export function driveLetter(root: string) {
  return root.replace(/[\\/]$/, '');
}

/** Requests a native eject; `confirmReader` means a shared multi-slot reader needs confirmation. */
export async function ejectCard(backend: Backend, drive: Drive, allowReader: boolean): Promise<'ejected' | 'confirmReader'> {
  const result = await backend.call('eject_sd_card', {
    root: drive.root, identity: drive.identity, allowReader,
  });
  if (result === 'confirmReader') {
    if (allowReader) throw new Error('The card reader changed. Refresh drives and try again.');
    return result;
  }
  if (result !== 'ejected') throw new Error('Windows did not confirm that the SD card was ejected.');
  return result;
}
