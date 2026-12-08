import type { SaveBackupSummary } from './backend/save-backup';
import type { SaveRestoreSummary } from './backend/save-restore';
import type { SaveLine, SavesGamer, SavesOverview } from './backend/saves-library';
import {
  activeFilterCount, buildActivity, buildGames, emptyActivityFilters, emptySavesFilters, filterActivity, filterLines, gameKey, groupHistories,
} from './saves-browser';

const gamer = (id: string, name: string, archived = false): SavesGamer => ({ id, name, color: null, avatar: null, archived });
const ALEX = gamer('alex', 'Alex'), RILEY = gamer('riley', 'Riley'), LOU = gamer('lou', 'Lou', true);
const card = (cardId: string, name: string, registered = true) =>
  ({ cardId, name, device: null, firmware: null, firmwareVersion: null, slot: null, registered });
const sourceCard = (cardId: string, name: string) => ({ cardId, name, device: null, firmware: null, firmwareVersion: null, slot: null });

function line(id: string, overrides: Partial<SaveLine> = {}): SaveLine {
  return {
    id, gamerId: 'alex', cardId: 'miyoo', profile: null, subprofile: null, path: `Saves/${id}.srm`, kind: 'save', slot: null, autoSlot: false,
    name: id, system: 'gbc', core: null, romStatus: 'unmatched', romConfidence: 'none', romIdentity: null, romPath: null, association: null,
    libraryRom: null, title: id, versions: 1, pinned: 0,
    latest: { sessionId: 's1', capturedAt: '2026-11-01T00:00:00Z', capturedMs: 1, modifiedMs: null, size: 1, sha256: 'x' },
    lastSeenAt: '2026-11-01T00:00:00Z', missing: false, ...overrides,
  };
}

const at = (ms: number) => ({ sessionId: `s${ms}`, capturedAt: new Date(ms).toISOString(), capturedMs: ms, modifiedMs: null, size: 1, sha256: 'x' });
const gold = { system: 'gbc', path: 'Pokemon Gold.gbc' };
const goldIdentity = { system: 'gbc', referenceName: 'Pokemon Gold', sha1: 'aa11', provider: 'No-Intro', snapshot: 'test' };

function overview(lines: SaveLine[], extra: Partial<SavesOverview> = {}): SavesOverview {
  return {
    state: 'ready', gamers: [ALEX, RILEY, LOU], cards: [card('miyoo', 'Miyoo'), card('trimui', 'TrimUI', false), card('retroid', 'Retroid')],
    lines, sessions: [], restores: [], issues: [], ...extra,
  };
}

describe('Saves browser game grouping', () => {
  it('groups verified and associated lines of one library ROM, across gamers, cards and save types', () => {
    const lines = [
      line('a-miyoo', { libraryRom: gold, romIdentity: goldIdentity, title: 'Pokemon Gold', latest: at(30) }),
      line('a-state', { libraryRom: gold, romIdentity: goldIdentity, title: 'Pokemon Gold', kind: 'state', slot: 'auto', latest: at(10) }),
      line('r-trimui', { gamerId: 'riley', cardId: 'trimui', libraryRom: gold, title: 'Pokemon Gold', association: { rom: gold, at: 'x' }, latest: at(20) }),
    ];
    const games = buildGames(lines, () => null, 'title');
    expect(games).toHaveLength(1);
    expect(games[0].lines.map(item => item.id)).toEqual(['a-miyoo', 'r-trimui', 'a-state']);
    expect(games[0].gamerIds).toEqual(['alex', 'riley']);
    expect(games[0].unmatched).toBe(false);
  });

  it('never merges unmatched or ambiguous lines because their titles look alike', () => {
    const lines = [
      line('one', { title: 'Mario Kart.gba', name: 'Mario Kart.gba', system: 'gba' }),
      line('two', { title: 'Mario Kart.gba', name: 'Mario Kart.gba', system: 'gba', cardId: 'retroid' }),
      line('three', { title: 'Mario Kart.gba', name: 'Mario Kart.gba', system: 'gba', romStatus: 'ambiguous' }),
      line('verified', { title: 'Mario Kart.gba', system: 'gba', libraryRom: { system: 'gba', path: 'Mario Kart.gba' },
        romIdentity: { ...goldIdentity, system: 'gba', sha1: 'bb22' } }),
    ];
    const games = buildGames(lines, () => null, 'title');
    expect(games).toHaveLength(4);
    expect(games.filter(game => game.unmatched)).toHaveLength(3);
    expect(new Set(lines.map(gameKey)).size).toBe(4);
  });

  it('keeps verified identities outside the library apart by hash', () => {
    const a = line('a', { romIdentity: goldIdentity, title: 'Pokemon Gold' });
    const b = line('b', { romIdentity: { ...goldIdentity, sha1: 'cc33' }, title: 'Pokemon Gold' });
    expect(buildGames([a, b], () => null, 'title')).toHaveLength(2);
  });

  it('sorts alphabetically or by the newest capture', () => {
    const lines = [line('b', { title: 'Beta', latest: at(5) }), line('a', { title: 'Alpha', latest: at(1) }), line('c', { title: 'Gamma', latest: at(9) })];
    expect(buildGames(lines, () => null, 'title').map(game => game.title)).toEqual(['Alpha', 'Beta', 'Gamma']);
    expect(buildGames(lines, () => null, 'recent').map(game => game.title)).toEqual(['Gamma', 'Beta', 'Alpha']);
  });

  it('groups a game\'s histories by gamer in catalog order without moving lines between gamers', () => {
    const lines = [
      line('r', { gamerId: 'riley', libraryRom: gold, title: 'Pokemon Gold' }),
      line('l', { gamerId: 'lou', libraryRom: gold, title: 'Pokemon Gold' }),
      line('a', { gamerId: 'alex', libraryRom: gold, title: 'Pokemon Gold' }),
    ];
    const [game] = buildGames(lines, () => null, 'title');
    const groups = groupHistories([ALEX, RILEY, LOU], game);
    expect(groups.map(group => [group.gamer.name, group.lines.map(item => item.id)])).toEqual([['Alex', ['a']], ['Riley', ['r']], ['Lou', ['l']]]);
    expect(groups[2].gamer.archived).toBe(true);
  });
});

describe('Saves browser filters', () => {
  const lines = [
    line('gold', { libraryRom: gold, romIdentity: goldIdentity, title: 'Pokemon Gold', path: 'Saves/Gambatte/Gold.srm' }),
    line('state', { libraryRom: gold, romIdentity: goldIdentity, title: 'Pokemon Gold', kind: 'state' }),
    line('kart', { gamerId: 'riley', cardId: 'trimui', title: 'Kart.gba', system: 'gba' }),
    line('assoc', { gamerId: 'lou', cardId: 'retroid', title: 'Golf', association: { rom: { system: 'gb', path: 'Golf.gb' }, at: 'x' },
      libraryRom: { system: 'gb', path: 'Golf.gb' }, system: 'gb' }),
  ];
  const view = overview(lines);
  const ids = (gamerId: string, filters = {}) => filterLines(view, gamerId, { ...emptySavesFilters(), ...filters }).map(item => item.id);

  it('shows only the selected gamer\'s own histories', () => {
    expect(ids('riley')).toEqual(['kart']);
    expect(ids('lou')).toEqual(['assoc']);
    expect(ids('')).toHaveLength(4);
  });

  it('applies system, card, type and match filters', () => {
    expect(ids('', { system: 'gba' })).toEqual(['kart']);
    expect(ids('', { card: 'trimui' })).toEqual(['kart']);
    expect(ids('', { type: 'states' })).toEqual(['state']);
    expect(ids('', { type: 'saves' })).not.toContain('state');
    expect(ids('', { match: 'matched' })).toEqual(['gold', 'state']);
    expect(ids('', { match: 'unmatched' })).toEqual(['kart']);
    expect(ids('', { match: 'associated' })).toEqual(['assoc']);
  });

  it('searches title, detected name, path, card and gamer', () => {
    expect(ids('', { query: 'gold' })).toEqual(['gold', 'state']);
    expect(ids('', { query: 'gambatte' })).toEqual(['gold']);
    expect(ids('', { query: 'trimui' })).toEqual(['kart']);
    expect(ids('', { query: 'lou' })).toEqual(['assoc']);
    expect(ids('riley', { query: 'gold' })).toEqual([]);
  });

  it('counts active filters behind the Filters control, not the search', () => {
    expect(activeFilterCount({ ...emptySavesFilters(), query: 'x' })).toBe(0);
    expect(activeFilterCount({ ...emptySavesFilters(), card: 'a', type: 'states' })).toBe(2);
  });
});

describe('Saves activity feed', () => {
  const session = (id: string, finishedAt: string, extra: Partial<SaveBackupSummary> = {}): SaveBackupSummary => ({
    id, gamerId: 'alex', gamerSource: 'assigned', card: sourceCard('miyoo', 'Miyoo'), startedAt: finishedAt, finishedAt, status: 'complete',
    interruption: null, counts: { new: 1, changed: 0, unchanged: 0, failed: 0, missing: 0, notSelected: 0, notCopied: 0 }, bytesCopied: 1,
    warnings: 0, purpose: 'backup', restore: null, ...extra,
  });
  const restore = (id: string, startedAt: string, extra: Partial<SaveRestoreSummary> = {}): SaveRestoreSummary => ({
    id, gamerId: 'riley', sourceGamerId: 'alex', lineId: 'line', sessionId: 's', title: 'Gold', card: sourceCard('main', 'Main'), mode: 'sameFormat',
    startedAt, finishedAt: startedAt, status: 'restored', preRestoreSession: null, files: 1, ...extra,
  });
  const items = buildActivity({
    sessions: [
      session('auto', '2026-11-05T00:00:00Z', { purpose: 'automatic' }),
      session('partial', '2026-11-03T00:00:00Z', { status: 'partial', warnings: 2 }),
      session('pre', '2026-11-04T00:00:01Z', { purpose: 'preRestore', gamerId: 'riley', card: sourceCard('main', 'Main') }),
    ],
    restores: [restore('done', '2026-11-04T00:00:00Z'), restore('lost', '2026-11-01T00:00:00Z', { status: 'incomplete', gamerId: 'alex' })],
  });

  it('merges sessions and restores newest first', () => {
    expect(items.map(item => item.id)).toEqual(['session:auto', 'session:pre', 'restore:done', 'session:partial', 'restore:lost']);
    expect(items.map(item => item.kind)).toEqual(['automatic', 'preRestore', 'restore', 'backup', 'restore']);
  });

  it('marks partial, interrupted, failed and incomplete operations for attention', () => {
    expect(items.filter(item => item.attention).map(item => item.id)).toEqual(['session:partial', 'restore:lost']);
  });

  it('filters by type, gamer, card and status', () => {
    const ids = (filters = {}) => filterActivity(items, { ...emptyActivityFilters(), ...filters }).map(item => item.id);
    expect(ids({ kind: 'restore' })).toEqual(['restore:done', 'restore:lost']);
    expect(ids({ kind: 'preRestore' })).toEqual(['session:pre']);
    // A cross-gamer restore involves both gamers.
    expect(ids({ gamer: 'riley' })).toEqual(['session:pre', 'restore:done']);
    expect(ids({ gamer: 'alex' })).toContain('restore:done');
    expect(ids({ card: 'main' })).toEqual(['session:pre', 'restore:done', 'restore:lost']);
    expect(ids({ status: 'attention' })).toEqual(['session:partial', 'restore:lost']);
    expect(ids({ status: 'ok' })).toHaveLength(3);
  });
});
