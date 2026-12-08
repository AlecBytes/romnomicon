/**
 * Pure view logic for the Saves page: filtering history lines, grouping them
 * into games, ordering the histories of one game, and the unified Activity feed
 * of backup sessions and restores. Nothing here changes history identity: every
 * history line keeps its own ID and is only grouped visually.
 */
import type { SaveKind } from './backend/save-discovery';
import type { SaveBackupSummary, SessionPurpose } from './backend/save-backup';
import type { SaveRestoreSummary } from './backend/save-restore';
import type { LibraryRom, SaveLine, SavesGamer, SavesOverview } from './backend/saves-library';

export type SaveTypeFilter = '' | 'saves' | 'states';
export type SaveMatchFilter = '' | 'matched' | 'unmatched' | 'associated';
export type SavesSort = 'title' | 'recent';

/** Filters behind the Filters control, plus the always-visible search. The gamer switcher is separate. */
export interface SavesFilters { query: string; system: string; card: string; type: SaveTypeFilter; match: SaveMatchFilter; }

export const emptySavesFilters = (): SavesFilters => ({ query: '', system: '', card: '', type: '', match: '' });

/** Filters behind the Filters control that are set (the search is counted separately). */
export function activeFilterCount(filters: SavesFilters) {
  return [filters.system, filters.card, filters.type, filters.match].filter(Boolean).length;
}

/** The system a line belongs to: its library ROM, verified identity or the firmware's folder. */
export function lineSystem(line: SaveLine) {
  return line.libraryRom?.system ?? line.romIdentity?.system ?? line.system ?? '';
}

/**
 * Lines of one game share this key: the library ROM (verified or associated by the owner), else the verified ROM
 * identity. Unmatched and ambiguous lines are never merged by title: each is its own entry.
 */
export function gameKey(line: SaveLine) {
  if (line.libraryRom) return `rom:${line.libraryRom.system}/${line.libraryRom.path}`.toLowerCase();
  if (line.romIdentity) return `id:${line.romIdentity.system}|${line.romIdentity.sha1}`.toLowerCase();
  return `line:${line.id}`;
}

export function isStateKind(kind: SaveKind) {
  return kind === 'state' || kind === 'statePreview' || kind === 'stateDisc';
}

/** Applies the gamer switcher and filters; text search covers title, detected name, path, card and gamer. */
export function filterLines(overview: SavesOverview, gamerId: string, filters: SavesFilters): SaveLine[] {
  const query = filters.query.trim().toLowerCase();
  const cards = new Map(overview.cards.map(card => [card.cardId, card.name]));
  const gamers = new Map(overview.gamers.map(gamer => [gamer.id, gamer.name]));
  return overview.lines.filter(line => {
    if (gamerId && line.gamerId !== gamerId) return false;
    if (filters.system && lineSystem(line) !== filters.system) return false;
    if (filters.card && line.cardId !== filters.card) return false;
    if (filters.type === 'saves' && isStateKind(line.kind)) return false;
    if (filters.type === 'states' && !isStateKind(line.kind)) return false;
    if (filters.match === 'matched' && !line.romIdentity) return false;
    if (filters.match === 'unmatched' && (line.romIdentity || line.association)) return false;
    if (filters.match === 'associated' && !line.association) return false;
    if (!query) return true;
    return [line.title, line.name, line.path, cards.get(line.cardId) ?? '', gamers.get(line.gamerId) ?? '']
      .some(text => text.toLowerCase().includes(query));
  });
}

/** One entry of the game list: the visible history lines that share a trustworthy identity. */
export interface SaveGame {
  key: string;
  title: string;
  system: string;
  art: string | null;
  /** Visible lines, newest first. */
  lines: SaveLine[];
  /** Gamers with a visible line, in first-seen order. */
  gamerIds: string[];
  latestMs: number;
  /** No verified or associated ROM: a single unmatched (or ambiguous) history. */
  unmatched: boolean;
  missing: number;
}

/** Groups visible lines into games, sorted by title or by the newest capture. */
export function buildGames(lines: SaveLine[], art: (rom: LibraryRom | null) => string | null, sort: SavesSort): SaveGame[] {
  const games = new Map<string, SaveGame>();
  for (const line of lines) {
    const key = gameKey(line);
    let game = games.get(key);
    if (!game) {
      game = {
        key, title: line.title, system: lineSystem(line), art: art(line.libraryRom), lines: [], gamerIds: [], latestMs: 0,
        unmatched: !line.libraryRom && !line.romIdentity, missing: 0,
      };
      games.set(key, game);
    }
    game.lines.push(line);
    if (!game.gamerIds.includes(line.gamerId)) game.gamerIds.push(line.gamerId);
    game.latestMs = Math.max(game.latestMs, line.latest.capturedMs);
    if (line.missing) game.missing++;
    if (!game.art) game.art = art(line.libraryRom);
  }
  const list = [...games.values()];
  for (const game of list) game.lines.sort((a, b) => b.latest.capturedMs - a.latest.capturedMs);
  const byTitle = (a: SaveGame, b: SaveGame) => a.title.localeCompare(b.title) || a.key.localeCompare(b.key);
  return list.sort(sort === 'recent' ? (a, b) => b.latestMs - a.latestMs || byTitle(a, b) : byTitle);
}

/** A game's histories for one gamer. Each line keeps its own identity. */
export interface HistoryGroup { gamer: SavesGamer; lines: SaveLine[]; }

/** Groups a game's visible lines by gamer in catalog order; lines stay newest first. Unknown gamers come last. */
export function groupHistories(gamers: SavesGamer[], game: SaveGame): HistoryGroup[] {
  const known = gamers.flatMap(gamer => {
    const lines = game.lines.filter(line => line.gamerId === gamer.id);
    return lines.length ? [{ gamer, lines }] : [];
  });
  const listed = new Set(gamers.map(gamer => gamer.id));
  const unknown = [...new Set(game.lines.filter(line => !listed.has(line.gamerId)).map(line => line.gamerId))].map(id => ({
    gamer: { id, name: 'Unknown gamer', color: null, avatar: null, archived: false },
    lines: game.lines.filter(line => line.gamerId === id),
  }));
  return [...known, ...unknown];
}

// ----- Activity -----

export type ActivityKind = SessionPurpose | 'restore';
export type ActivityKindFilter = '' | ActivityKind;
export type ActivityStatusFilter = '' | 'attention' | 'ok';
export interface ActivityFilters { kind: ActivityKindFilter; gamer: string; card: string; status: ActivityStatusFilter; }

export const emptyActivityFilters = (): ActivityFilters => ({ kind: '', gamer: '', card: '', status: '' });

/** One row of the Activity feed: a backup session or a recorded restore. */
export type ActivityItem =
  | { type: 'session'; id: string; kind: SessionPurpose; at: string; ms: number; gamerIds: string[]; cardId: string; attention: boolean; session: SaveBackupSummary; }
  | { type: 'restore'; id: string; kind: 'restore'; at: string; ms: number; gamerIds: string[]; cardId: string; attention: boolean; restore: SaveRestoreSummary; };

const timeOf = (iso: string) => {
  const ms = Date.parse(iso);
  return Number.isNaN(ms) ? 0 : ms;
};

/** Whether a restore needs a look: it did not finish as restored or unchanged. */
export function restoreNeedsAttention(restore: SaveRestoreSummary) {
  return restore.status === 'rolledBack' || restore.status === 'failed' || restore.status === 'incomplete';
}

/** Backup sessions and restores, newest first. A restore involves both its source and destination gamer. */
export function buildActivity(overview: Pick<SavesOverview, 'sessions' | 'restores'>): ActivityItem[] {
  const sessions: ActivityItem[] = overview.sessions.map(session => ({
    type: 'session', id: `session:${session.id}`, kind: session.purpose, at: session.finishedAt, ms: timeOf(session.finishedAt),
    gamerIds: [session.gamerId], cardId: session.card.cardId, attention: session.status !== 'complete', session,
  }));
  const restores: ActivityItem[] = overview.restores.map(restore => ({
    type: 'restore', id: `restore:${restore.id}`, kind: 'restore', at: restore.startedAt, ms: timeOf(restore.startedAt),
    gamerIds: restore.sourceGamerId === restore.gamerId ? [restore.gamerId] : [restore.gamerId, restore.sourceGamerId],
    cardId: restore.card.cardId, attention: restoreNeedsAttention(restore), restore,
  }));
  return [...sessions, ...restores].sort((a, b) => b.ms - a.ms || a.id.localeCompare(b.id));
}

export function filterActivity(items: ActivityItem[], filters: ActivityFilters): ActivityItem[] {
  return items.filter(item => {
    if (filters.kind && item.kind !== filters.kind) return false;
    if (filters.gamer && !item.gamerIds.includes(filters.gamer)) return false;
    if (filters.card && item.cardId !== filters.card) return false;
    if (filters.status === 'attention' && !item.attention) return false;
    if (filters.status === 'ok' && item.attention) return false;
    return true;
  });
}
