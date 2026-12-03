/**
 * Manual save backups (`preview_save_backup`, `run_save_backup`,
 * `card_save_backups`). These shapes mirror `core::saves::backup` in the Rust
 * core. A backup is reviewed first; the run acts only on the backend-owned plan
 * the review returned. Paths are card-relative, and the card is never written.
 */
import type { CardSlot, Firmware } from '../cards-shared';
import type { RomIdentity, RomMatch, SaveDiscovery, SaveKind, SaveLocationReport } from './save-discovery';

/** `assigned`: the card's default gamer; `override`: chosen for this backup only. */
export type GamerSource = 'assigned' | 'override';
export interface BackupGamer { id: string; name: string; color: string | null; avatar: string | null; }

/** The card's owner-confirmed details when the backup ran. */
export interface SourceCard {
  cardId: string; name: string; device: string | null; firmware: Firmware | null; firmwareVersion: string | null; slot: CardSlot | null;
}

export interface SaveBackupPreview {
  planId: string; cardId: string; cardName: string; gamer: BackupGamer; gamerSource: GamerSource; discovery: SaveDiscovery;
  /** Free space on the library drive, when Windows reports it. */
  availableBytes: number | null;
  /** This gamer's latest session from this card. */
  lastSession: SaveBackupSummary | null;
}

export interface SaveBackupProgress { done: number; total: number; path: string | null; bytes: number; }

/** `partial`: some files failed or the inventory was incomplete; `interrupted`: stopped early, captured files kept. */
export type SessionStatus = 'complete' | 'partial' | 'interrupted';
export type EntryOutcome = 'new' | 'changed' | 'unchanged' | 'failed' | 'missing' | 'notSelected' | 'notCopied';

export interface SessionCounts {
  new: number; changed: number; unchanged: number; failed: number; missing: number; notSelected: number; notCopied: number;
}

export interface SessionEntry {
  path: string; location: string; source: SaveLocationReport['source']; profile: string | null; subprofile: string | null;
  kind: SaveKind; slot: string | null; autoSlot: boolean; name: string; core: string | null; tag: string | null; system: string | null;
  group: string; primary: boolean; romStatus: RomMatch['status']; romConfidence: RomMatch['confidence']; romPath: string | null;
  romIdentity: RomIdentity | null; size: number | null; modifiedMs: number | null; sha256: string | null; outcome: EntryOutcome;
  blobReused: boolean; previousSession: string | null; message: string | null;
}

export interface SessionRule { id: string; label: string; verifiedRelease: string; releaseVerified: boolean; cardVerified: boolean; }

export interface SaveBackupSession {
  format: string; version: number; id: string; libraryId: string; gamerId: string; gamerSource: GamerSource; card: SourceCard;
  rule: SessionRule | null; catalogVersion: string; startedAt: string; finishedAt: string; finishedMs: number; status: SessionStatus;
  interruption: string | null; counts: SessionCounts; bytesCopied: number; blobsAdded: number; blobsReused: number;
  warnings: string[]; entries: SessionEntry[];
  /** Absent in version 1 manifests (ordinary backups). */
  purpose?: SessionPurpose; restore?: string | null;
}

export interface SaveBackupSummary {
  id: string; gamerId: string; gamerSource: GamerSource; card: SourceCard; startedAt: string; finishedAt: string;
  status: SessionStatus; interruption: string | null; counts: SessionCounts; bytesCopied: number; warnings: number;
  /** `preRestore`: files a restore replaced, captured just before it (session version 2). */
  purpose: SessionPurpose;
  /** The restore that made a pre-restore session. */
  restore: string | null;
}

/** `automatic`: started by the app-running monitor (session version 2). */
export type SessionPurpose = 'backup' | 'automatic' | 'preRestore';

/** Newest first. `issues` lists unreadable or newer session files, which were preserved and skipped. */
export interface SaveBackupHistory { sessions: SaveBackupSummary[]; issues: string[]; }

/** Bytes as B, KB or MB (saves are small; card capacities use `formatBytes`). */
export function formatSize(bytes: number) {
  if (bytes < 1000) return `${bytes} B`;
  if (bytes < 1e6) return `${Number((bytes / 1e3).toFixed(1))} KB`;
  if (bytes < 1e9) return `${Number((bytes / 1e6).toFixed(1))} MB`;
  return `${Number((bytes / 1e9).toFixed(2))} GB`;
}
