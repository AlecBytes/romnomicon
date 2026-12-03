/**
 * Simulated manual save backups for the web demo, mirroring
 * `core/src/saves/backup.rs` and the backup commands in `src-tauri/src/saves.rs`.
 * Histories live in memory, keyed by library root and gamer like the desktop
 * `Saves/<gamer>` folders, and reset with the seed. Contents are fictional: a
 * file's "hash" is derived from its card, path, size and time, so identical runs
 * report unchanged files. Nothing is read from or written to any disk.
 */
import type { SaveDiscovery, SaveDiscoveryRequest, SaveFile } from '../backend/save-discovery';
import type {
  BackupGamer, EntryOutcome, GamerSource, SaveBackupHistory, SaveBackupPreview, SaveBackupProgress, SaveBackupSession,
  SaveBackupSummary, SessionCounts, SessionEntry, SourceCard,
} from '../backend/save-backup';
import type { SaveRestoreSummary } from '../backend/save-restore';
import type { Gamer } from '../gamers-shared';
import type { DemoGamers } from './demo-gamers';
import { checkDemoSaveRequest, demoSaveDiscovery } from './demo-saves';
import { nowIso, type DemoCard, type DemoState } from './demo-state';

/** One owner edit (`Saves/<gamer>/edits/<uuid>.json` on the desktop); see `demo-saves-library.ts`. */
export interface DemoSaveEdit {
  id: string; at: string; atMs: number;
  change:
    | { type: 'note'; line: string; session: string; label: string | null; note: string | null; pinned: boolean }
    | { type: 'associate'; line: string; rom: { system: string; path: string } | null }
    | { type: 'remove'; line: string; sessions: string[]; reason?: 'retention' };
}

/**
 * One gamer's simulated `Saves/<gamer>` folder: blobs, session manifests, append-only owner edits and restore
 * records (`restores/<id>.json` plus its result; a record without a result reads as `incomplete`).
 */
export interface DemoGamerSaves { blobs: Set<string>; sessions: SaveBackupSession[]; edits: DemoSaveEdit[]; restores: SaveRestoreSummary[]; }

/** Start order of restore records (start times have one-second resolution), so the newest lists first. */
export const restoreOrder = new WeakMap<SaveRestoreSummary, number>();

/** Free space reported for the virtual library drive. */
export const DEMO_LIBRARY_FREE_BYTES = 412_000_000_000;

interface Plan {
  id: string; cardId: string; libraryId: string; gamerId: string; gamerSource: GamerSource; card: SourceCard; discovery: SaveDiscovery;
}

/** Hooks the backend provides so a run can pause, report progress and be cancelled. */
export interface DemoRunHooks {
  step: () => Promise<void>;
  cancelled: () => boolean;
  progress: (update: SaveBackupProgress) => void;
  /** Why a cancelled run stopped, when it was not the owner's cancellation. */
  stopReason?: () => string | null;
}

function fail(message: string): never {
  throw message;
}

/** A deterministic, clearly fictional 64-hex "content hash". */
export function fakeHash(text: string) {
  let out = '';
  for (let round = 0; round < 8; round++) {
    let hash = 0x811c9dc5 ^ round;
    for (let i = 0; i < text.length; i++) hash = Math.imul(hash ^ text.charCodeAt(i), 0x01000193) >>> 0;
    out += hash.toString(16).padStart(8, '0');
  }
  return out;
}

export const lineage = (cardId: string, profile: string | null, path: string) => `${cardId}|${profile ?? '-'}|${path.toLowerCase()}`;

export function summary(session: SaveBackupSession): SaveBackupSummary {
  const { id, gamerId, gamerSource, card, startedAt, finishedAt, status, interruption, counts, bytesCopied } = session;
  return {
    id, gamerId, gamerSource, card, startedAt, finishedAt, status, interruption, counts, bytesCopied, warnings: session.warnings.length,
    purpose: session.purpose ?? 'backup', restore: session.restore ?? null,
  };
}

/** The fictional content hash of a file on a virtual card: what a restore wrote there, else derived from its details. */
export function demoCardSaveSha(card: DemoCard, file: Pick<SaveFile, 'path' | 'size' | 'modifiedMs'>) {
  return card.saveWrites?.get(file.path.toLowerCase())?.sha256 ?? fakeHash(`${card.record?.cardId}|${file.path}|${file.size}|${file.modifiedMs}`);
}

/** A session entry for a discovered file (`SessionEntry::from_file`). */
export function entry(file: SaveFile, outcome: EntryOutcome): SessionEntry {
  return {
    path: file.path, location: file.location, source: file.source, profile: file.profile, subprofile: file.subprofile,
    kind: file.kind, slot: file.slot, autoSlot: file.autoSlot, name: file.name, core: file.core, tag: file.tag, system: file.system,
    group: file.group, primary: file.primary, romStatus: file.rom.status, romConfidence: file.rom.confidence,
    romPath: file.rom.status === 'matched' && file.rom.candidates.length === 1 ? file.rom.candidates[0].path : null,
    romIdentity: file.rom.identity, size: file.size, modifiedMs: file.modifiedMs, sha256: null, outcome, blobReused: false,
    previousSession: null, message: null,
  };
}

/** Like `expand_selection`: every file of each selected file's group. */
export function expandSelection(discovery: SaveDiscovery, selected: string[]) {
  const known = new Set(discovery.files.map(file => file.path));
  const unknown = selected.find(path => !known.has(path));
  if (unknown) fail(`${unknown} is not part of the reviewed save list. Review the backup again.`);
  const groups = new Set(discovery.files.filter(file => selected.includes(file.path)).map(file => file.group));
  return discovery.files.filter(file => groups.has(file.group));
}

export class DemoSaveBackups {
  private plan: Plan | null = null;
  private lastFinishedMs = 0;

  /** Session end times strictly increase, so sessions finished within one millisecond keep their order. */
  nextFinishedMs() {
    this.lastFinishedMs = Math.max(Date.now(), this.lastFinishedMs + 1);
    return this.lastFinishedMs;
  }

  constructor(private readonly state: DemoState, private readonly gamers: DemoGamers) {}

  reset() {
    this.plan = null;
  }

  /** The active library and its usable gamers, with the desktop's refusals. */
  private library() {
    const library = this.state.library ?? fail('Create or open a managed library first.');
    const overview = this.gamers.overview();
    if (overview.state === 'foreignLibrary') fail('The library\'s Saves catalog belongs to another library. Review it in Settings > Gamers.');
    return { library, gamers: overview.gamers, ready: overview.state === 'ready' };
  }

  /** The gamer's simulated `Saves/<gamer>` folder in the active library, created on first use. */
  store(gamerId: string) {
    const root = this.state.library!.root.toLowerCase();
    let byGamer = this.state.saveBackups.get(root);
    if (!byGamer) this.state.saveBackups.set(root, byGamer = new Map());
    let saves = byGamer.get(gamerId);
    if (!saves) byGamer.set(gamerId, saves = { blobs: new Set(), sessions: [], edits: [], restores: [] });
    return saves;
  }

  private sessions(gamerId: string) {
    const root = this.state.library?.root.toLowerCase() ?? '';
    return this.state.saveBackups.get(root)?.get(gamerId)?.sessions ?? [];
  }

  /** Mirrors `resolve_gamer`: the card's default gamer or an explicit one-time choice. */
  resolveGamer(card: DemoCard, libraryId: string, requested: string | null, gamers: Gamer[]): { gamer: Gamer; source: GamerSource } {
    const assignment = card.gamers[libraryId];
    const fallback = assignment && !assignment.shared ? assignment.gamerId : null;
    const id = requested ?? fallback
      ?? fail(assignment?.shared ? 'This card is shared, so choose who these saves belong to.' : 'This card has no gamer. Choose who these saves belong to.');
    const gamer = gamers.find(item => item.id === id) ?? fail('That gamer no longer exists. Choose another gamer.');
    if (gamer.archived) fail(`${gamer.name} is archived. Restore them in Settings or choose another gamer.`);
    return { gamer, source: fallback === id ? 'assigned' : 'override' };
  }

  /** The card's owner-confirmed details, as recorded in sessions. */
  source(card: DemoCard): SourceCard {
    const record = card.record!;
    return {
      cardId: record.cardId, name: record.name, device: record.device?.name ?? null, firmware: record.firmware,
      firmwareVersion: record.firmwareVersion, slot: record.slot,
    };
  }

  preview(card: DemoCard | null, gamerId: string | null, request: SaveDiscoveryRequest): SaveBackupPreview {
    const { library, gamers } = this.library();
    if (!card?.registered || !card.record) fail('Register this card on this PC before backing up its saves.');
    const { gamer, source } = this.resolveGamer(card, library.id, gamerId, gamers);
    if (!card.mounted || !card.volume) fail('This card is not connected. Insert it and refresh the card list.');
    checkDemoSaveRequest(request);
    const discovery = demoSaveDiscovery(card);
    const cardId = card.record.cardId;
    const last = [...this.sessions(gamer.id)].reverse().find(session => session.card.cardId === cardId);
    const planId = crypto.randomUUID();
    this.plan = { id: planId, cardId, libraryId: library.id, gamerId: gamer.id, gamerSource: source, card: this.source(card), discovery };
    const backupGamer: BackupGamer = { id: gamer.id, name: gamer.name, color: gamer.color, avatar: gamer.avatar };
    return {
      planId, cardId, cardName: card.record.name, gamer: backupGamer, gamerSource: source, discovery,
      availableBytes: DEMO_LIBRARY_FREE_BYTES, lastSession: last ? summary(last) : null,
    };
  }

  /** Mirrors `take_plan` and `back_up`. */
  async run(planId: string, gamerId: string, selected: string[], hooks: DemoRunHooks): Promise<SaveBackupSession> {
    const plan = this.plan?.id === planId ? this.plan : fail('This backup review is no longer current. Review the backup again.');
    this.plan = null;
    const card = this.state.cardById(plan.cardId);
    if (plan.gamerId !== gamerId) fail('The confirmed gamer does not match the review. Review the backup again.');
    const { library, gamers } = this.library();
    if (library.id !== plan.libraryId) fail('The active library changed. Review the backup again.');
    if (!card?.mounted || card.record?.cardId !== plan.cardId) fail('The card or its details changed since the review. Review the backup again.');
    const gamer = gamers.find(item => item.id === gamerId) ?? fail('That gamer is not in this library. Choose another gamer.');
    if (gamer.archived) fail(`${gamer.name} is archived. Restore them in Settings or choose another gamer.`);
    if (!selected.length) fail('Choose at least one save to back up.');
    return this.capture(plan, card, gamerId, expandSelection(plan.discovery, selected), hooks, 'backup');
  }

  /**
   * Mirrors the automatic path of `back_up` (gamer source `assigned`, purpose `automatic`): the caller has
   * checked eligibility and chose the files of the card's active profiles. `hooks.stopReason` says why a run ended early.
   */
  async runAutomatic(card: DemoCard, gamerId: string, discovery: SaveDiscovery, included: SaveFile[], hooks: DemoRunHooks): Promise<SaveBackupSession> {
    const plan: Plan = {
      id: crypto.randomUUID(), cardId: card.record!.cardId, libraryId: this.state.library!.id, gamerId, gamerSource: 'assigned',
      card: this.source(card), discovery,
    };
    return this.capture(plan, card, gamerId, included, hooks, 'automatic');
  }

  private async capture(plan: Plan, card: DemoCard, gamerId: string, included: SaveFile[], hooks: DemoRunHooks, purpose: 'backup' | 'automatic'): Promise<SaveBackupSession> {
    const startedAt = nowIso();
    const store = this.store(gamerId);
    const latest = new Map<string, { entry: SessionEntry; session: SaveBackupSession }>();
    for (const session of store.sessions) {
      for (const item of session.entries) {
        if (item.sha256) latest.set(lineage(session.card.cardId, item.profile, item.path), { entry: item, session });
      }
    }
    const entries: SessionEntry[] = [];
    let interruption: string | null = null;
    let bytesCopied = 0, blobsAdded = 0, blobsReused = 0, copied = 0;
    for (const [index, file] of included.entries()) {
      const item = entry(file, 'notCopied');
      if (interruption === null) {
        hooks.progress({ done: index, total: included.length, path: file.path, bytes: bytesCopied });
        await hooks.step();
        if (hooks.cancelled()) {
          interruption = hooks.stopReason?.() ?? 'Save backup cancelled.';
        } else {
          const previous = latest.get(lineage(plan.cardId, file.profile, file.path));
          const sha = demoCardSaveSha(card, file);
          const reused = store.blobs.has(sha);
          store.blobs.add(sha);
          copied++;
          if (reused) blobsReused++; else { blobsAdded++; bytesCopied += file.size; }
          Object.assign(item, {
            sha256: sha, blobReused: reused, previousSession: previous?.session.id ?? null,
            outcome: !previous ? 'new' : previous.entry.sha256 === sha ? 'unchanged' : 'changed',
          });
        }
      }
      entries.push(item);
    }
    hooks.progress({ done: included.length, total: included.length, path: null, bytes: bytesCopied });
    if (copied === 0 && interruption) fail(`${interruption} Nothing was backed up.`);

    const includedPaths = new Set(included.map(file => file.path));
    for (const file of plan.discovery.files.filter(item => !includedPaths.has(item.path))) {
      const item = entry(file, 'notSelected');
      item.previousSession = latest.get(lineage(plan.cardId, file.profile, file.path))?.session.id ?? null;
      entries.push(item);
    }
    const scanned = new Set(plan.discovery.locations.filter(location => location.state === 'found').map(location => location.id));
    const present = new Set(plan.discovery.files.map(file => lineage(plan.cardId, file.profile, file.path)));
    for (const [line, { entry: before, session }] of latest) {
      if (session.card.cardId !== plan.cardId || present.has(line) || !scanned.has(before.location)) continue;
      entries.push({
        ...before, size: null, modifiedMs: null, sha256: null, outcome: 'missing', blobReused: false, previousSession: session.id,
        message: 'No longer on the card. Earlier versions are kept.',
      });
    }
    const counts: SessionCounts = { new: 0, changed: 0, unchanged: 0, failed: 0, missing: 0, notSelected: 0, notCopied: 0 };
    for (const item of entries) counts[item.outcome]++;
    const session: SaveBackupSession = {
      format: 'ROMnomicon-SaveSession', version: purpose === 'automatic' ? 2 : 1, id: crypto.randomUUID(), libraryId: plan.libraryId, gamerId,
      gamerSource: plan.gamerSource, card: plan.card,
      rule: plan.discovery.rule && {
        id: plan.discovery.rule.id, label: plan.discovery.rule.label, verifiedRelease: plan.discovery.rule.verifiedRelease,
        releaseVerified: plan.discovery.rule.releaseVerified, cardVerified: plan.discovery.rule.cardVerified,
      },
      catalogVersion: plan.discovery.catalogVersion, startedAt, finishedAt: nowIso(), finishedMs: this.nextFinishedMs(),
      status: interruption ? 'interrupted' : counts.failed || plan.discovery.truncated ? 'partial' : 'complete',
      interruption, counts, bytesCopied, blobsAdded, blobsReused, warnings: [...plan.discovery.warnings], entries,
      ...(purpose === 'automatic' ? { purpose, restore: null } : {}),
    };
    store.sessions.push(session);
    return session;
  }

  history(cardId: string): SaveBackupHistory {
    const { gamers, ready } = this.library();
    if (!ready) return { sessions: [], issues: [] };
    const sessions = gamers
      .flatMap(gamer => this.sessions(gamer.id))
      .filter(session => session.card.cardId === cardId)
      .sort((a, b) => b.finishedMs - a.finishedMs || b.id.localeCompare(a.id))
      .map(summary);
    return { sessions, issues: [] };
  }
}

