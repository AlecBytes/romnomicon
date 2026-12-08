/**
 * The Saves page for the web demo, mirroring `core::saves::history` and the
 * Saves page commands in `src-tauri/src/saves.rs`. Everything is derived from
 * the in-memory session manifests plus append-only owner edits kept beside them
 * (like `Saves/<gamer>/edits`). Manifests and blobs are never changed. Exports
 * are simulated: the demo remembers which names it "wrote" to each folder so a
 * repeat export is refused, and nothing touches a real disk. Restore records
 * (`Saves/<gamer>/restores`) are listed here; `demo-save-restore.ts` writes them.
 */
import type { SaveBackupSession, SessionEntry } from '../backend/save-backup';
import type { SaveRestoreSummary } from '../backend/save-restore';
import {
  MAX_SAVE_LABEL, MAX_SAVE_NOTE, type LibraryRom, type SaveCompanion, type SaveExportReport, type SaveLine, type SaveLineDetail,
  type SaveRemovalPreview, type SavesCard, type SavesOverview, type SaveVersion, type SaveVersionEdit,
} from '../backend/saves-library';
import type { Gamer } from '../gamers-shared';
import type { DemoGamers } from './demo-gamers';
import { lineage, restoreOrder, summary, type DemoGamerSaves, type DemoSaveEdit } from './demo-save-backups';
import { nowIso, type DemoState } from './demo-state';

function fail(message: string): never {
  throw message;
}

const baseName = (path: string) => path.slice(Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\')) + 1);
const stemOf = (path: string) => {
  const name = baseName(path);
  return name.lastIndexOf('.') > 0 ? name.slice(0, name.lastIndexOf('.')) : name;
};

/** A version while it is being derived: the entry and session that started it. */
interface Building {
  entry: SessionEntry; session: SaveBackupSession; seenUntil: string; companions: SaveCompanion[]; reused: boolean; outcome: 'new' | 'changed';
}

/** One derived line with its full (unfiltered) version list, oldest first. */
interface Derived {
  key: string; gamerId: string; cardId: string; newest: SessionEntry; lastSeenAt: string; missing: boolean; versions: Building[];
}

/** One line's versions for retention: `hidden` versions were removed from the history earlier. */
export interface RetentionLine {
  key: string; lineId: string; title: string;
  versions: { session: SaveBackupSession; entry: SessionEntry; companions: string[]; latest: boolean; pinned: boolean; hidden: boolean }[];
}

interface Folded {
  notes: Map<string, { label: string | null; note: string | null; pinned: boolean }>;
  associations: Map<string, { rom: LibraryRom; at: string } | null>;
  removed: Map<string, Set<string>>;
}

export class DemoSavesLibrary {
  /** The latest removal review; one-time and bound to its line and removable sessions. */
  private removal: { token: string; lineId: string; gamerId: string; key: string; sessions: string[] } | null = null;

  constructor(private readonly state: DemoState, private readonly gamers: DemoGamers) {}

  reset() {
    this.removal = null;
  }

  // ----- Store and catalog -----

  /** `null` without a library or catalog (empty Saves page states); refuses a foreign catalog like `backup::history`. */
  private catalog(): { gamers: Gamer[] } | 'noLibrary' | 'noCatalog' {
    if (!this.state.library) return 'noLibrary';
    const overview = this.gamers.overview();
    if (overview.state === 'foreignLibrary') fail('The library\'s Saves catalog belongs to another library. Review it in Settings > Gamers.');
    if (overview.state !== 'ready') return 'noCatalog';
    return { gamers: overview.gamers };
  }

  /** The catalog for an edit: active library, ready catalog. */
  private writable() {
    const catalog = this.catalog();
    if (catalog === 'noLibrary') fail('Create or open a managed library first.');
    if (catalog === 'noCatalog') fail('This library has no Saves catalog yet.');
    return catalog;
  }

  private store(gamerId: string): DemoGamerSaves | null {
    return this.state.saveBackups.get(this.state.library!.root.toLowerCase())?.get(gamerId) ?? null;
  }

  // ----- Derivation -----

  private fold(store: DemoGamerSaves | null): Folded {
    const folded: Folded = { notes: new Map(), associations: new Map(), removed: new Map() };
    const edits = [...store?.edits ?? []].sort((a, b) => a.atMs - b.atMs || a.id.localeCompare(b.id));
    for (const edit of edits) {
      const change = edit.change;
      if (change.type === 'note') {
        folded.notes.set(`${change.line}#${change.session}`, { label: change.label, note: change.note, pinned: change.pinned });
      } else if (change.type === 'associate') {
        folded.associations.set(change.line, change.rom ? { rom: { ...change.rom }, at: edit.at } : null);
      } else {
        const set = folded.removed.get(change.line) ?? new Set<string>();
        for (const id of change.sessions) set.add(id);
        folded.removed.set(change.line, set);
      }
    }
    return folded;
  }

  private derive(gamerId: string, store: DemoGamerSaves | null): Derived[] {
    const sessions = [...store?.sessions ?? []].sort((a, b) => a.finishedMs - b.finishedMs || a.id.localeCompare(b.id));
    const lines = new Map<string, Derived & { shas: Set<string> }>();
    for (const session of sessions) {
      const captured = session.entries.filter(entry => entry.sha256);
      const primaryGroups = new Set(captured.filter(entry => entry.primary).map(entry => entry.group));
      for (const entry of captured) {
        if (!entry.primary && primaryGroups.has(entry.group)) continue;
        const key = lineage(session.card.cardId, entry.profile, entry.path);
        let line = lines.get(key);
        if (!line) {
          line = { key, gamerId, cardId: session.card.cardId, newest: entry, lastSeenAt: session.finishedAt, missing: false, versions: [], shas: new Set() };
          lines.set(key, line);
        }
        const current = line.versions.at(-1);
        if (!current || current.entry.sha256 !== entry.sha256) {
          const companions = entry.primary
            ? captured.filter(other => !other.primary && other.group === entry.group)
              .map(other => ({ path: other.path, kind: other.kind, size: other.size ?? 0, sha256: other.sha256! }))
            : [];
          line.versions.push({
            entry, session, seenUntil: session.finishedAt, companions, outcome: current ? 'changed' : 'new',
            reused: line.shas.has(entry.sha256!) || (entry.blobReused && entry.outcome === 'changed'),
          });
          line.shas.add(entry.sha256!);
        } else {
          current.seenUntil = session.finishedAt;
        }
        if (entry.primary || !line.newest.primary) line.newest = entry;
        line.lastSeenAt = session.finishedAt;
      }
    }
    for (const line of lines.values()) {
      // The newest session from this card that mentions the line decides whether it is missing.
      for (const session of [...sessions].reverse()) {
        if (session.card.cardId !== line.cardId) continue;
        const mention = session.entries.find(entry => lineage(session.card.cardId, entry.profile, entry.path) === line.key);
        if (mention) { line.missing = mention.outcome === 'missing'; break; }
      }
    }
    return [...lines.values()];
  }

  private libraryRom(line: Derived, association: { rom: LibraryRom } | null): LibraryRom | null {
    if (association) return association.rom;
    const identity = line.newest.romIdentity;
    if (!identity) return null;
    const entry = this.state.entries.find(item => item.system === identity.system && stemOf(item.item) === identity.referenceName);
    return entry ? { system: entry.system, path: entry.item } : null;
  }

  private version(build: Building, line: Derived, folded: Folded, latestId: string): SaveVersion {
    const { entry, session } = build;
    const note = folded.notes.get(`${line.key}#${session.id}`);
    return {
      sessionId: session.id, capturedAt: session.finishedAt, capturedMs: session.finishedMs, modifiedMs: entry.modifiedMs,
      size: entry.size ?? 0, sha256: entry.sha256!, card: session.card, ruleLabel: session.rule?.label ?? null, kind: entry.kind,
      slot: entry.slot, romConfidence: entry.romConfidence, sessionStatus: session.status, outcome: build.outcome,
      reusedContents: build.reused, seenUntil: build.seenUntil, companions: build.companions.map(item => ({ ...item })),
      label: note?.label ?? null, note: note?.note ?? null, pinned: note?.pinned ?? false, latest: session.id === latestId,
    };
  }

  /** The line's visible versions (newest first) and its wire shape. */
  private shape(line: Derived, folded: Folded): { line: SaveLine; versions: SaveVersion[]; removed: number } {
    const newest = line.versions.at(-1)!;
    const removed = folded.removed.get(line.key) ?? new Set<string>();
    const latestId = newest.session.id;
    const visible = line.versions.filter(build => build.session.id === latestId || !removed.has(build.session.id));
    const versions = visible.map(build => this.version(build, line, folded, latestId)).reverse();
    const association = folded.associations.get(line.key) ?? null;
    const entry = line.newest;
    const latest = versions[0];
    return {
      versions,
      removed: line.versions.length - visible.length,
      line: {
        id: `${line.gamerId}|${line.key}`, gamerId: line.gamerId, cardId: line.cardId, profile: entry.profile, subprofile: entry.subprofile,
        path: entry.path, kind: entry.kind, slot: entry.slot, autoSlot: entry.autoSlot, name: entry.name, system: entry.system, core: entry.core,
        romStatus: entry.romStatus, romConfidence: entry.romConfidence, romIdentity: entry.romIdentity, romPath: entry.romPath,
        association, libraryRom: this.libraryRom(line, association),
        title: association ? stemOf(association.rom.path) : entry.romIdentity?.referenceName ?? entry.name,
        versions: versions.length, pinned: versions.filter(version => version.pinned).length,
        latest: {
          sessionId: latest.sessionId, capturedAt: latest.capturedAt, capturedMs: latest.capturedMs, modifiedMs: latest.modifiedMs,
          size: latest.size, sha256: latest.sha256,
        },
        lastSeenAt: line.lastSeenAt, missing: line.missing,
      },
    };
  }

  overview(): SavesOverview {
    const catalog = this.catalog();
    if (typeof catalog === 'string') return { state: catalog, gamers: [], cards: [], lines: [], sessions: [], restores: [], issues: [] };
    const lines: SaveLine[] = [];
    const sessions: SaveBackupSession[] = [];
    const restores: SaveRestoreSummary[] = [];
    for (const gamer of catalog.gamers) {
      const store = this.store(gamer.id);
      const folded = this.fold(store);
      for (const line of this.derive(gamer.id, store)) lines.push(this.shape(line, folded).line);
      sessions.push(...store?.sessions ?? []);
      restores.push(...store?.restores ?? []);
    }
    restores.sort((a, b) => b.startedAt.localeCompare(a.startedAt) || (restoreOrder.get(b) ?? 0) - (restoreOrder.get(a) ?? 0));
    sessions.sort((a, b) => b.finishedMs - a.finishedMs || b.id.localeCompare(a.id));
    const cards = new Map<string, SavesCard>();
    for (const session of sessions) {
      if (cards.has(session.card.cardId)) continue;
      cards.set(session.card.cardId, { ...session.card, registered: !!this.state.cardById(session.card.cardId)?.registered });
    }
    lines.sort((a, b) => b.latest.capturedMs - a.latest.capturedMs || a.title.localeCompare(b.title));
    return {
      state: 'ready',
      gamers: catalog.gamers.map(({ id, name, color, avatar, archived }) => ({ id, name, color, avatar, archived })),
      cards: [...cards.values()], lines, sessions: sessions.map(summary), restores: structuredClone(restores), issues: [],
    };
  }

  /** The line, version and captured entries a restore of `sessionId` would write (`history::restore_source`). */
  restoreSource(lineId: string, sessionId: string) {
    const found = this.find(lineId);
    const version = this.visible(found, sessionId);
    const build = found.line.versions.find(item => item.session.id === sessionId)!;
    const companions = build.session.entries.filter(item => !item.primary && item.sha256 && item.group === build.entry.group && build.entry.primary);
    return {
      gamerId: found.gamerId, line: this.shape(found.line, found.folded).line, version, session: build.session, entry: build.entry, companions,
    };
  }

  /** Resolves a wire line ID against the active catalog. */
  private find(lineId: string) {
    const catalog = this.writable();
    const split = lineId.indexOf('|');
    const gamerId = split > 0 ? lineId.slice(0, split) : '';
    const key = lineId.slice(split + 1);
    if (!catalog.gamers.some(gamer => gamer.id === gamerId)) fail('That gamer is not in this library\'s Saves catalog.');
    const store = this.store(gamerId);
    const line = this.derive(gamerId, store).find(item => item.key === key) ?? fail('That save is not in this library\'s history.');
    return { gamerId, key, store: store!, line, folded: this.fold(store) };
  }

  detail(lineId: string): SaveLineDetail {
    const { line, folded } = this.find(lineId);
    return this.shape(line, folded);
  }

  session(gamerId: string, sessionId: string): SaveBackupSession {
    const catalog = this.writable();
    if (!catalog.gamers.some(gamer => gamer.id === gamerId)) fail('That gamer is not in this library\'s Saves catalog.');
    const session = this.store(gamerId)?.sessions.find(item => item.id === sessionId) ?? fail('That backup session is not in this gamer\'s history.');
    return structuredClone(session);
  }

  // ----- Retention (see `demo-save-automation.ts`) -----

  /**
   * Every history line of one gamer with all of its versions, oldest first, including versions hidden by a
   * removal. Reads the store directly, so it also works for archived gamers.
   */
  retentionLines(gamerId: string): RetentionLine[] {
    const store = this.store(gamerId);
    const folded = this.fold(store);
    return this.derive(gamerId, store).map(line => {
      const removed = folded.removed.get(line.key) ?? new Set<string>();
      const latestId = line.versions.at(-1)!.session.id;
      return {
        key: line.key, lineId: `${gamerId}|${line.key}`, title: this.shape(line, folded).line.title,
        versions: line.versions.map(build => ({
          session: build.session, entry: build.entry, companions: build.companions.map(item => item.sha256),
          latest: build.session.id === latestId, pinned: folded.notes.get(`${line.key}#${build.session.id}`)?.pinned ?? false,
          hidden: build.session.id !== latestId && removed.has(build.session.id),
        })),
      };
    });
  }

  /** Appends one retention removal (`"reason": "retention"`); hidden versions read exactly like manual removals. */
  removeForRetention(gamerId: string, key: string, sessions: string[]) {
    const store = this.store(gamerId) ?? fail('That gamer has no saves history.');
    this.append(store, { type: 'remove', line: key, sessions: [...sessions], reason: 'retention' });
  }

  // ----- Edits (append-only) -----

  private append(store: DemoGamerSaves, change: DemoSaveEdit['change']) {
    const last = store.edits.reduce((max, edit) => Math.max(max, edit.atMs), 0);
    store.edits.push({ id: crypto.randomUUID(), at: nowIso(), atMs: Math.max(Date.now(), last + 1), change });
  }

  private visible(found: ReturnType<DemoSavesLibrary['find']>, sessionId: string) {
    const shaped = this.shape(found.line, found.folded);
    return shaped.versions.find(version => version.sessionId === sessionId) ?? fail('That version is not in this save\'s history.');
  }

  annotate(lineId: string, sessionId: string, edit: SaveVersionEdit): SaveLineDetail {
    const found = this.find(lineId);
    this.visible(found, sessionId);
    const label = edit.label?.trim() || null;
    const note = edit.note?.trim() || null;
    if (label && [...label].length > MAX_SAVE_LABEL) fail(`Keep the label to ${MAX_SAVE_LABEL} characters or fewer.`);
    if (note && [...note].length > MAX_SAVE_NOTE) fail(`Keep the note to ${MAX_SAVE_NOTE} characters or fewer.`);
    this.append(found.store, { type: 'note', line: found.key, session: sessionId, label, note, pinned: !!edit.pinned });
    return this.detail(lineId);
  }

  associate(lineId: string, rom: LibraryRom | null): SaveLineDetail {
    const found = this.find(lineId);
    if (found.line.newest.romIdentity) fail('This save already matches a verified ROM.');
    if (rom) {
      const entry = this.state.entries.find(item => item.system === rom.system && item.item === rom.path)
        ?? fail('That ROM is not available in the active library.');
      this.append(found.store, { type: 'associate', line: found.key, rom: { system: entry.system, path: entry.item } });
    } else {
      if (!found.folded.associations.get(found.key)) fail('This save has no ROM association to clear.');
      this.append(found.store, { type: 'associate', line: found.key, rom: null });
    }
    return this.detail(lineId);
  }

  // ----- Export (simulated; never overwrites) -----

  exportVersion(lineId: string, sessionId: string, includeCompanions: boolean, destination: string): SaveExportReport {
    const found = this.find(lineId);
    const version = this.visible(found, sessionId);
    const folder = destination.trim().replace(/[\\/]+$/, '');
    if (!/^[A-Za-z]:\\/.test(folder + '\\') || folder.length < 2) fail('Choose an existing folder to export to.');
    const root = this.state.library!.root.replace(/[\\/]+$/, '').toLowerCase();
    const target = folder.toLowerCase();
    if (target === root || target.startsWith(`${root}\\`)) fail('Choose a folder outside the managed library.');
    const build = found.line.versions.find(item => item.session.id === sessionId)!;
    const files = [{ name: baseName(build.entry.path), size: version.size }];
    if (includeCompanions) files.push(...version.companions.map(item => ({ name: baseName(item.path), size: item.size })));
    const written = this.state.saveExports.get(target) ?? new Set<string>();
    const existing = files.filter(file => written.has(file.name.toLowerCase())).map(file => file.name);
    if (existing.length) {
      fail(`The folder already has ${existing.join(', ')}. Choose another folder or move those files; nothing was exported.`);
    }
    for (const file of files) written.add(file.name.toLowerCase());
    this.state.saveExports.set(target, written);
    return { written: files.map(file => `${folder}\\${file.name}`), bytes: files.reduce((sum, file) => sum + file.size, 0) };
  }

  // ----- Removal from history (tombstones only) -----

  previewRemoval(lineId: string, sessionIds: string[]): SaveRemovalPreview {
    const found = this.find(lineId);
    const ids = [...new Set(sessionIds)];
    if (!ids.length) fail('Choose at least one version to remove.');
    const versions = ids.map(id => this.visible(found, id));
    const kept: SaveRemovalPreview['kept'] = [];
    const removable: SaveVersion[] = [];
    for (const version of versions) {
      if (version.latest) kept.push({ sessionId: version.sessionId, reason: 'latest' });
      else if (version.pinned) kept.push({ sessionId: version.sessionId, reason: 'pinned' });
      else removable.push(version);
    }
    const token = crypto.randomUUID();
    this.removal = { token, lineId, gamerId: found.gamerId, key: found.key, sessions: removable.map(version => version.sessionId) };
    return { token, lineId, removable, kept };
  }

  remove(token: string): SaveLineDetail {
    const review = this.removal?.token === token ? this.removal : fail('Review the removal again.');
    this.removal = null;
    const found = this.find(review.lineId);
    const versions = this.shape(found.line, found.folded).versions;
    const stale = !review.sessions.length || review.sessions.some(id => {
      const version = versions.find(item => item.sessionId === id);
      return !version || version.latest || version.pinned;
    });
    if (stale) fail('Review the removal again.');
    this.append(found.store, { type: 'remove', line: found.key, sessions: [...review.sessions] });
    return this.detail(review.lineId);
  }
}
