/**
 * The Saves page (`list_saves`, `save_line`, `save_session` and the edit,
 * export and removal commands). These shapes mirror `core::saves::history` in
 * the Rust core. Everything is derived from the committed backup manifests in
 * `Saves/<gamer>/sessions` plus the append-only owner edits in
 * `Saves/<gamer>/edits`; manifests are never rewritten.
 *
 * A save line is one history line: one gamer, source card, firmware profile and
 * card-relative primary file. Companion files (such as a clock file) travel with
 * their save as part of each version. A version is one distinct capture of the
 * line: the session that first stored those contents (`new` or `changed`).
 */
import type { CardSlot, Firmware } from '../cards-shared';
import type { RomIdentity, RomMatch, SaveKind } from './save-discovery';
import type { SaveBackupSummary, SessionStatus, SourceCard } from './save-backup';
import type { SaveRestoreSummary } from './save-restore';

/** A managed library ROM, as `catalogue` lists it (`ListItem` system and path). */
export interface LibraryRom { system: string; path: string; }

/** A gamer as the Saves page shows it; archived gamers keep their history. */
export interface SavesGamer { id: string; name: string; color: string | null; avatar: string | null; archived: boolean; }

/** A source card seen in any session, with its newest recorded details. */
export interface SavesCard {
  cardId: string; name: string; device: string | null; firmware: Firmware | null; firmwareVersion: string | null; slot: CardSlot | null;
  /** Still in this app's card registry; forgotten cards keep their history. */
  registered: boolean;
}

/** The owner's manual ROM choice for an ambiguous or unmatched save. The detected identity is kept. */
export interface SaveAssociation { rom: LibraryRom; at: string; }

export interface SaveLine {
  /** Opaque: `<gamerId>|<cardId>|<profile or ->|<lower-case path>`. */
  id: string;
  gamerId: string;
  cardId: string;
  profile: string | null;
  subprofile: string | null;
  /** Card-relative path of the primary file, as last captured. */
  path: string;
  kind: SaveKind;
  slot: string | null;
  autoSlot: boolean;
  /** The game name the firmware used (a ROM filename or stem). */
  name: string;
  system: string | null;
  core: string | null;
  /** Detection as last captured; never changed by an association. */
  romStatus: RomMatch['status'];
  romConfidence: RomMatch['confidence'];
  romIdentity: RomIdentity | null;
  romPath: string | null;
  association: SaveAssociation | null;
  /** The library ROM this line resolves to (association, else the verified identity), for artwork. */
  libraryRom: LibraryRom | null;
  /** Display title: the associated ROM's name, the reference name, or `name`. */
  title: string;
  versions: number;
  pinned: number;
  /** The newest version. */
  latest: SaveVersionSummary;
  /** The newest session that captured or confirmed this line (an unchanged capture counts). */
  lastSeenAt: string;
  /** The newest session from this card reported the file missing; earlier versions are kept. */
  missing: boolean;
}

export interface SaveVersionSummary {
  sessionId: string; capturedAt: string; capturedMs: number; modifiedMs: number | null; size: number; sha256: string;
}

export interface SaveCompanion { path: string; kind: SaveKind; size: number; sha256: string; }

export interface SaveVersion extends SaveVersionSummary {
  card: SourceCard;
  ruleLabel: string | null;
  kind: SaveKind;
  slot: string | null;
  romConfidence: RomMatch['confidence'];
  sessionStatus: SessionStatus;
  outcome: 'new' | 'changed';
  /** These contents were stored earlier (the save returned to an earlier state). */
  reusedContents: boolean;
  /** The newest session in which the card still held these contents. */
  seenUntil: string;
  companions: SaveCompanion[];
  label: string | null;
  note: string | null;
  pinned: boolean;
  /** The line's newest version; never removable. */
  latest: boolean;
}

export interface SavesOverview {
  /** `noLibrary`: no active library; `noCatalog`: the library has no Saves catalog yet. */
  state: 'ready' | 'noLibrary' | 'noCatalog';
  gamers: SavesGamer[];
  cards: SavesCard[];
  /** Newest lines first. */
  lines: SaveLine[];
  /** Newest first. Pre-restore backups are included (see `SaveBackupSummary.purpose`). */
  sessions: SaveBackupSummary[];
  /** Restores recorded in the library, newest first. */
  restores: SaveRestoreSummary[];
  /** Unreadable, newer or stray session and edit files, which were preserved and skipped. */
  issues: string[];
}

export interface SaveLineDetail {
  line: SaveLine;
  /** Newest first. Versions removed from history are left out. */
  versions: SaveVersion[];
  removed: number;
}

export interface SaveExportReport {
  /** Absolute paths written, in order. */
  written: string[];
  bytes: number;
}

export interface SaveRemovalPreview {
  token: string;
  lineId: string;
  removable: SaveVersion[];
  /** Selected versions that stay, with the reason (latest or pinned). */
  kept: { sessionId: string; reason: 'latest' | 'pinned' }[];
}

export interface SaveVersionEdit { label: string | null; note: string | null; pinned: boolean; }

export const MAX_SAVE_LABEL = 60;
export const MAX_SAVE_NOTE = 1000;
