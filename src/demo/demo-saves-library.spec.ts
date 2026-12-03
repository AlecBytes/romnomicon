import type { SaveDiscoveryRequest } from '../backend/save-discovery';
import { DemoBackend } from './demo-backend';
import { FORGOTTEN_CARDS, RETROID_CARD, SEED_GAMERS } from './demo-saves-seed';
import { DemoState } from './demo-state';

const instant = { latencyMs: 0, stepMs: 0 };
const { alex: ALEX, riley: RILEY, lou: LOU } = SEED_GAMERS;
const SAM = '3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c03';
const ONION = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b01';
const GOLD = 'Pokemon - Gold Version (USA, Europe) (SGB Enhanced) (GB Compatible)';
const KART = 'Mario Kart SC (Fan Translation).gba';
const plain: SaveDiscoveryRequest = { custom: [], retroarch: null, verifyRoms: false };
const backend = () => new DemoBackend(new DemoState(), instant, (async () => new Response(null, { status: 404 })) as unknown as typeof fetch);

async function line(demo: DemoBackend, gamerId: string, cardId: string, title: string, kind = 'save') {
  const overview = await demo.call('list_saves');
  const found = overview.lines.find(item => item.gamerId === gamerId && item.cardId === cardId && item.title === title && item.kind === kind);
  if (!found) throw new Error(`No ${kind} line for ${title}`);
  return found;
}

describe('DemoBackend Saves page', () => {
  it('derives independent lines per gamer, card and file from the seeded history', async () => {
    const demo = backend();
    const overview = await demo.call('list_saves');
    expect(overview.state).toBe('ready');
    expect(overview.gamers.map(gamer => [gamer.name, gamer.archived])).toContainEqual(['Grandpa Lou', true]);
    expect(overview.lines.every(item => item.id.startsWith(`${item.gamerId}|`))).toBe(true);
    // Newest first.
    const times = overview.lines.map(item => item.latest.capturedMs);
    expect(times).toEqual([...times].sort((a, b) => b - a));
    expect(overview.lines.some(item => item.gamerId === SAM)).toBe(false);
    expect(overview.lines.filter(item => item.gamerId === LOU).length).toBe(2);

    // The same game: two lines for Alex (two cards) and an independent one for Riley.
    const gold = overview.lines.filter(item => item.title === GOLD && item.kind === 'save');
    expect(gold.map(item => [item.gamerId, item.cardId]).sort()).toEqual([
      [ALEX, FORGOTTEN_CARDS.oldMiyoo], [ALEX, RETROID_CARD], [RILEY, FORGOTTEN_CARDS.trimui],
    ].sort());
    expect(new Set(gold.map(item => item.latest.sha256)).size).toBe(3);
    expect(gold.every(item => item.libraryRom?.system === 'gbc')).toBe(true);

    const cards = new Map(overview.cards.map(card => [card.cardId, card]));
    expect(cards.get(FORGOTTEN_CARDS.oldMiyoo)?.registered).toBe(false);
    expect(cards.get(RETROID_CARD)).toMatchObject({ registered: true, name: 'Retroid Pocket - Archive' });
    expect(cards.has(ONION)).toBe(false);
    expect(overview.sessions.map(session => session.status)).toEqual(expect.arrayContaining(['complete', 'partial', 'interrupted']));
  });

  it('builds versions with companions, returning contents, missing files and session status', async () => {
    const demo = backend();
    const gold = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, GOLD);
    const detail = await demo.call('save_line', { lineId: gold.id });
    expect(detail.versions.map(version => version.outcome)).toEqual(['changed', 'changed', 'changed', 'new']);
    expect(detail.versions.map(version => version.reusedContents)).toEqual([false, true, false, false]);
    expect(detail.versions[0]).toMatchObject({ latest: true, sessionStatus: 'partial' });
    expect(detail.versions.every(version => version.companions.length === 1 && version.companions[0].kind === 'rtc')).toBe(true);
    expect(gold.versions).toBe(4);
    expect(detail.removed).toBe(0);
    // An unchanged capture extends the version it confirmed.
    const zelda = await demo.call('save_line', { lineId: (await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, 'Legend of Zelda, The - Link\'s Awakening DX (USA, Europe) (Rev 2) (SGB Enhanced) (GB Compatible)')).id });
    expect(zelda.versions.length).toBe(2);
    expect(zelda.versions[1].seenUntil).not.toBe(zelda.versions[1].capturedAt);
    expect(zelda.line.missing).toBe(false);

    const metroid = await line(demo, ALEX, RETROID_CARD, 'Super Metroid (Japan, USA) (En,Ja)');
    expect(metroid.missing).toBe(true);
    const state = (await demo.call('list_saves')).lines.find(item => item.gamerId === RILEY && item.kind === 'state')!;
    const stateDetail = await demo.call('save_line', { lineId: state.id });
    expect(stateDetail.versions[0].companions.map(item => item.kind)).toEqual(['statePreview']);
  });

  it('folds labels, notes and pins in order and validates them', async () => {
    const demo = backend();
    const gold = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, GOLD);
    const oldest = (await demo.call('save_line', { lineId: gold.id })).versions.at(-1)!.sessionId;
    await demo.call('annotate_save_version', { lineId: gold.id, sessionId: oldest, edit: { label: ' Before the Elite Four ', note: 'first', pinned: true } });
    const after = await demo.call('annotate_save_version', { lineId: gold.id, sessionId: oldest, edit: { label: 'Before the Elite Four', note: '  ', pinned: true } });
    expect(after.versions.at(-1)).toMatchObject({ label: 'Before the Elite Four', note: null, pinned: true });
    expect(after.line.pinned).toBe(1);
    await expect(demo.call('annotate_save_version', { lineId: gold.id, sessionId: oldest, edit: { label: 'x'.repeat(61), note: null, pinned: false } }))
      .rejects.toMatch(/60 characters or fewer/);
    await expect(demo.call('annotate_save_version', { lineId: gold.id, sessionId: oldest, edit: { label: null, note: 'x'.repeat(1001), pinned: false } }))
      .rejects.toMatch(/1000 characters or fewer/);
    await expect(demo.call('annotate_save_version', { lineId: gold.id, sessionId: 'nope', edit: { label: null, note: null, pinned: false } }))
      .rejects.toBe('That version is not in this save\'s history.');
    // Archived gamers keep editable history.
    const golf = (await demo.call('list_saves')).lines.find(item => item.gamerId === LOU)!;
    await expect(demo.call('annotate_save_version', { lineId: golf.id, sessionId: golf.latest.sessionId, edit: { label: 'Lou', note: null, pinned: false } }))
      .resolves.toBeTruthy();
  });

  it('associates only unmatched lines with a library ROM and keeps the detected name', async () => {
    const demo = backend();
    const kart = await line(demo, RILEY, FORGOTTEN_CARDS.trimui, KART);
    expect(kart).toMatchObject({ romIdentity: null, libraryRom: null, association: null });
    const rom = { system: 'gba', path: 'Mario Kart - Super Circuit (USA).gba' };
    const detail = await demo.call('associate_save', { lineId: kart.id, rom });
    expect(detail.line).toMatchObject({ name: KART, title: 'Mario Kart - Super Circuit (USA)', libraryRom: rom, association: { rom } });
    const cleared = await demo.call('associate_save', { lineId: kart.id, rom: null });
    expect(cleared.line).toMatchObject({ title: KART, association: null, libraryRom: null });
    await expect(demo.call('associate_save', { lineId: kart.id, rom: null })).rejects.toMatch(/no ROM association/);
    await expect(demo.call('associate_save', { lineId: kart.id, rom: { system: 'gba', path: 'Not In Library.gba' } })).rejects.toMatch(/not available in the active library/);
    const gold = await line(demo, ALEX, RETROID_CARD, GOLD);
    await expect(demo.call('associate_save', { lineId: gold.id, rom })).rejects.toBe('This save already matches a verified ROM.');
  });

  it('exports a version with or without companions and refuses existing names, writing nothing', async () => {
    const demo = backend();
    const gold = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, GOLD);
    const sessionId = gold.latest.sessionId;
    const destination = 'C:\\Demo\\Save exports';
    const report = await demo.call('export_save', { lineId: gold.id, sessionId, includeCompanions: true, destination });
    expect(report.written).toEqual([`${destination}\\${GOLD}.srm`, `${destination}\\${GOLD}.rtc`]);
    expect(report.bytes).toBe(32_768 + 48);
    await expect(demo.call('export_save', { lineId: gold.id, sessionId, includeCompanions: false, destination: `${destination}\\` }))
      .rejects.toMatch(/already has .*nothing was exported/);
    // Riley's Gold save has a different file name, so it can go to the same folder.
    const riley = await line(demo, RILEY, FORGOTTEN_CARDS.trimui, GOLD);
    await expect(demo.call('export_save', { lineId: riley.id, sessionId: riley.latest.sessionId, includeCompanions: true, destination }))
      .resolves.toMatchObject({ written: [`${destination}\\${GOLD}.gbc.sav`] });
    await expect(demo.call('export_save', { lineId: gold.id, sessionId, includeCompanions: false, destination: 'E:\\ROMnomicon Library\\Saves' }))
      .rejects.toMatch(/outside the managed library/);
    await expect(demo.call('export_save', { lineId: gold.id, sessionId, includeCompanions: false, destination: 'relative' })).rejects.toMatch(/existing folder/);
  });

  it('removes reviewed historical versions only, keeping the latest and pinned ones', async () => {
    const demo = backend();
    const gold = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, GOLD);
    const versions = (await demo.call('save_line', { lineId: gold.id })).versions.map(version => version.sessionId);
    await demo.call('annotate_save_version', { lineId: gold.id, sessionId: versions[1], edit: { label: null, note: null, pinned: true } });
    const preview = await demo.call('preview_save_removal', { lineId: gold.id, sessionIds: versions });
    expect(preview.kept).toEqual([{ sessionId: versions[0], reason: 'latest' }, { sessionId: versions[1], reason: 'pinned' }]);
    expect(preview.removable.map(version => version.sessionId)).toEqual(versions.slice(2));
    const detail = await demo.call('remove_save_versions', { token: preview.token });
    expect(detail.versions.map(version => version.sessionId)).toEqual(versions.slice(0, 2));
    expect(detail.removed).toBe(2);
    expect(detail.line.versions).toBe(2);
    await expect(demo.call('remove_save_versions', { token: preview.token })).rejects.toBe('Review the removal again.');

    // A version pinned after the review makes the review stale.
    const zelda = (await demo.call('list_saves')).lines.find(item => item.gamerId === ALEX && item.title.startsWith('Legend of Zelda'))!;
    const older = (await demo.call('save_line', { lineId: zelda.id })).versions[1].sessionId;
    const second = await demo.call('preview_save_removal', { lineId: zelda.id, sessionIds: [older] });
    await demo.call('annotate_save_version', { lineId: zelda.id, sessionId: older, edit: { label: null, note: null, pinned: true } });
    await expect(demo.call('remove_save_versions', { token: second.token })).rejects.toBe('Review the removal again.');
    // Only the latest selected: nothing removable.
    const latestOnly = await demo.call('preview_save_removal', { lineId: zelda.id, sessionIds: [zelda.latest.sessionId] });
    expect(latestOnly.removable).toEqual([]);
    await expect(demo.call('remove_save_versions', { token: latestOnly.token })).rejects.toBe('Review the removal again.');
  });

  it('lists sessions in full, reflects new backups and reports library and catalog states', async () => {
    const demo = backend();
    const overview = await demo.call('list_saves');
    const partial = overview.sessions.find(session => session.status === 'partial')!;
    const session = await demo.call('save_session', { gamerId: partial.gamerId, sessionId: partial.id });
    expect(session.counts.failed).toBe(1);
    expect(session.warnings.length).toBe(2);
    await expect(demo.call('save_session', { gamerId: partial.gamerId, sessionId: 'missing' })).rejects.toMatch(/not in this gamer/);

    // A real demo backup appears as a new line for Riley.
    const preview = await demo.call('preview_save_backup', { cardId: ONION, gamerId: null, request: plain, jobId: 1 });
    await demo.call('run_save_backup', { planId: preview.planId, gamerId: RILEY, selected: [preview.discovery.files[0].path], jobId: 2, progress: () => {} });
    const after = await demo.call('list_saves');
    expect(after.lines.filter(item => item.cardId === ONION).length).toBeGreaterThan(0);
    expect(after.cards.find(card => card.cardId === ONION)?.registered).toBe(true);

    demo.state.shelveLibrary();
    expect((await demo.call('list_saves')).state).toBe('noLibrary');
    await expect(demo.call('save_line', { lineId: after.lines[0].id })).rejects.toMatch(/library first/);
    const empty = new DemoBackend(new DemoState(), instant);
    empty.state.gamerCatalogs.clear();
    expect(await empty.call('list_saves')).toEqual({ state: 'noCatalog', gamers: [], cards: [], lines: [], sessions: [], restores: [], issues: [] });
  });

  it('reset restores the seeded history and drops edits and exports', async () => {
    const demo = backend();
    const kart = await line(demo, RILEY, FORGOTTEN_CARDS.trimui, KART);
    await demo.call('associate_save', { lineId: kart.id, rom: { system: 'gba', path: 'Mario Kart - Super Circuit (USA).gba' } });
    const destination = 'C:\\Demo\\Save exports';
    await demo.call('export_save', { lineId: kart.id, sessionId: kart.latest.sessionId, includeCompanions: false, destination });
    const before = await demo.call('list_saves');
    demo.reset();
    const after = await demo.call('list_saves');
    expect(after.lines.length).toBe(before.lines.length);
    expect(after.lines.find(item => item.id === kart.id)?.association).toBeNull();
    await expect(demo.call('export_save', { lineId: kart.id, sessionId: kart.latest.sessionId, includeCompanions: false, destination })).resolves.toBeTruthy();
  });
});
