/**
 * Reviewed save restoration (`preview_save_restore`, `run_save_restore`). These
 * shapes mirror `core::saves::restore` in the Rust core. A restore writes one
 * saved version (its primary file and companions, as one group) to a connected,
 * registered card. The backend owns the plan, resolves every destination path
 * from the card's validated save rule and ROM identity, backs up anything it
 * replaces into the destination gamer's history first, and rolls back the group
 * on failure. Paths are card-relative.
 */
import type { CardSlot, Firmware } from '../cards-shared';
import type { BackupGamer, GamerSource, SourceCard } from './save-backup';
import type { RomIdentity, SaveKind } from './save-discovery';

/**
 * `sameLine`: back to the card, profile and path the version came from.
 * `sameFormat`: a battery save to another card holding the same verified ROM, with the same save format.
 */
export type RestoreMode = 'sameLine' | 'sameFormat';
export type RestoreAction = 'add' | 'replace' | 'unchanged';

/** One compatibility check the backend made, shown as evidence in the review. */
export interface RestoreEvidence { label: string; ok: boolean; }

export interface RestoreFilePlan {
  role: 'primary' | 'companion';
  kind: SaveKind;
  /** The file's path on the source card when it was backed up. */
  sourcePath: string;
  sha256: string;
  size: number;
  /** Destination card-relative path, resolved by the backend. */
  target: string;
  action: RestoreAction;
  existingSize: number | null;
  existingSha256: string | null;
  existingModifiedMs: number | null;
}

/** A file on the destination for the same game that the restore leaves unchanged. */
export interface RestoreRelatedFile { path: string; kind: SaveKind; slot: string | null; autoSlot: boolean; }

export interface RestoreSource {
  gamer: BackupGamer; card: SourceCard; path: string; kind: SaveKind; slot: string | null; title: string;
  capturedAt: string; romIdentity: RomIdentity | null;
}

export interface RestoreDestination {
  cardId: string; cardName: string; device: string | null; firmware: Firmware | null; firmwareVersion: string | null;
  slot: CardSlot | null; gamer: BackupGamer; gamerSource: GamerSource;
  /** The destination gamer differs from the save's gamer; the run needs `crossGamerConfirmed`. */
  crossGamer: boolean;
  ruleLabel: string | null;
  /** The destination ROM the save belongs to, when one was identified. */
  romPath: string | null;
  romIdentity: RomIdentity | null;
}

export interface SaveRestorePreview {
  /** `null` when `blocked`: nothing can be restored and no plan was kept. */
  planId: string | null;
  lineId: string;
  sessionId: string;
  source: RestoreSource;
  destination: RestoreDestination;
  mode: RestoreMode | null;
  /** Why the restore cannot run (incompatible, unverified, unsafe); export remains possible. */
  blocked: string | null;
  evidence: RestoreEvidence[];
  files: RestoreFilePlan[];
  related: RestoreRelatedFile[];
  /** Card paths backed up into the destination gamer's history before anything is replaced. */
  preRestoreBackup: string[];
  risks: string[];
  /** Free space on the destination card, when Windows reports it. */
  availableBytes: number | null;
}

export interface SaveRestoreProgress { phase: 'backup' | 'restore' | 'rollback'; done: number; total: number; path: string | null; }

/**
 * `restored`: every planned file is in place; `unchanged`: nothing needed writing;
 * `rolledBack`: a failure or cancellation undid every write; `failed`: some writes could not be undone.
 */
export type RestoreStatus = 'restored' | 'unchanged' | 'rolledBack' | 'failed';
export type RestoreFileOutcome = 'written' | 'unchanged' | 'rolledBack' | 'notWritten' | 'failed';

export interface SaveRestoreReport {
  id: string;
  status: RestoreStatus;
  files: { target: string; action: RestoreAction; outcome: RestoreFileOutcome; message: string | null }[];
  /** The destination gamer's session holding the replaced files, if anything was replaced. */
  preRestoreSession: string | null;
  message: string | null;
}

/** A restore recorded in the library. `incomplete`: it started writing but never recorded a result. */
export interface SaveRestoreSummary {
  id: string;
  /** The destination gamer, who owns the record and the pre-restore backup. */
  gamerId: string;
  sourceGamerId: string;
  /** The restored line and version. */
  lineId: string;
  sessionId: string;
  title: string;
  card: SourceCard;
  mode: RestoreMode;
  startedAt: string;
  finishedAt: string | null;
  status: RestoreStatus | 'incomplete';
  preRestoreSession: string | null;
  files: number;
}
