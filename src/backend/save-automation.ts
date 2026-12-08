/**
 * Automatic save backups, retention and storage maintenance
 * (`save_automation_status`, `retention_policy`, `preview_save_cleanup`, …).
 * These shapes mirror `core::saves::retention` and the desktop monitor in
 * `src-tauri/src/saves_automation.rs`. Automatic backups run only while the app
 * is open, only for cards whose owner confirmed them (`CardGamer.autoBackup`
 * is `ready`), and never restore or write to a card. Retention only removes
 * historical versions; the latest and pinned versions are always kept, and
 * stored contents are deleted only when no kept version references them.
 */

/** Per-library retention for historical versions of each history line. */
export interface RetentionPolicy {
  /** Versions kept per line, counting the latest; `null` keeps every version. */
  maxVersions: number | null;
  /** Historical versions older than this many days are removed; `null` has no age limit. */
  maxAgeDays: number | null;
  /** Apply the policy after each complete backup. Turning it on needs a cleanup preview of this policy. */
  autoCleanup: boolean;
}

export const DEFAULT_RETENTION: RetentionPolicy = { maxVersions: 20, maxAgeDays: null, autoCleanup: false };
export const MIN_RETENTION_VERSIONS = 1;
export const MAX_RETENTION_VERSIONS = 1000;
export const MAX_RETENTION_DAYS = 36500;

/**
 * `backedUp`: a complete session with new or changed files; `unchanged`: a complete session with nothing new;
 * `partial`/`interrupted`: the session's own status; `skipped`: not eligible (see `reason`); `failed`: an error before any session.
 */
export type AutoBackupOutcome = 'backedUp' | 'unchanged' | 'partial' | 'interrupted' | 'skipped' | 'failed';

export interface AutoBackupAttempt {
  at: string;
  outcome: AutoBackupOutcome;
  reason: string | null;
  sessionId: string | null;
  gamerId: string | null;
}

export interface AutoBackupCardStatus {
  cardId: string;
  cardName: string;
  /** The owner's opt-in (`CardGamer.autoBackup !== 'off'`). */
  enabled: boolean;
  /**
   * `idle`: nothing pending; `queued`: waiting for another card or library job to finish;
   * `running`: backing up now; `waitingForConnection`: handled for this connection, runs again on the next.
   */
  state: 'idle' | 'queued' | 'running' | 'waitingForConnection';
  lastAttempt: AutoBackupAttempt | null;
  /** The newest attempt that committed a complete session (`backedUp` or `unchanged`). */
  lastSuccess: AutoBackupAttempt | null;
}

export interface SaveAutomationStatus {
  /** `paused`: no active library, or its Saves catalog is not ready. */
  monitor: 'running' | 'paused';
  pauseReason: string | null;
  libraryId: string | null;
  /** Registered cards with an opt-in or a recorded attempt for the active library. */
  cards: AutoBackupCardStatus[];
  /** The newest automatic cleanup after a backup, if any ran this session. */
  lastCleanup: SaveCleanupReport | null;
}

export type CleanupReason = 'count' | 'age' | 'removed';

export interface CleanupVersion {
  gamerId: string; lineId: string; sessionId: string; title: string; cardName: string; capturedAt: string;
  size: number; reason: CleanupReason;
}

export interface SaveCleanupPreview {
  /** `null` when there is nothing to remove. */
  token: string | null;
  policy: RetentionPolicy;
  /** Versions that would leave the history (at most 500 listed; see `versionCount`). */
  versions: CleanupVersion[];
  versionCount: number;
  /** Stored contents no kept version references, including leftovers of interrupted backups. */
  blobs: number;
  bytes: number;
  /** Versions kept although over a limit, because they are pinned or the line's latest. */
  keptPinned: number;
  keptLatest: number;
  /** Versions whose companion files are incomplete in storage; they are kept and flagged. */
  incomplete: { lineId: string; sessionId: string; title: string; message: string }[];
}

export interface SaveCleanupProgress { phase: 'versions' | 'contents'; done: number; total: number; }

export interface SaveCleanupReport {
  at: string;
  versionsRemoved: number;
  blobsDeleted: number;
  bytesFreed: number;
  issues: string[];
}

export interface SaveStorageGamer {
  gamerId: string; name: string; archived: boolean;
  sessions: number; versions: number; blobs: number; bytes: number;
  /** Stored contents no session references (left by interrupted backups); cleanup removes them. */
  unreferencedBlobs: number; unreferencedBytes: number;
}

export interface SaveStorageReport { gamers: SaveStorageGamer[]; totalBytes: number; issues: string[]; }

export interface SaveIntegrityProgress { done: number; total: number; }

export interface SaveIntegrityReport {
  checked: number;
  /** Stored contents whose bytes no longer match their name. */
  damaged: { gamerId: string; sha256: string; lineIds: string[] }[];
  /** Contents a visible version needs that are not stored. */
  missing: { gamerId: string; sha256: string; lineIds: string[] }[];
  unreferenced: number;
  issues: string[];
}
