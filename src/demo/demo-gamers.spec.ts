import { DemoBackend } from './demo-backend';
import { DemoState, defaultSeed, systemIds } from './demo-state';
import { seedProblems } from './seed-validate';
import type { ScenarioSeed } from './seed-types';

const instant = { latencyMs: 0, stepMs: 0 };
const RILEY = '3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c02';
const SAM = '3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c03';
const LOU = '3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c04';
const ONION = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b01';
const MINUI = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b02';
const RETROID = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b04';

function backend() {
  return new DemoBackend(new DemoState(), instant, (async () => new Response(null, { status: 404 })) as unknown as typeof fetch);
}

async function card(demo: DemoBackend, cardId: string) {
  const overview = await demo.call('list_cards');
  return overview.cards.find(item => item.cardId === cardId)!;
}

describe('demo gamers', () => {
  it('seeds fictional family profiles and their card assignments', async () => {
    const demo = backend();
    const overview = await demo.call('list_gamers');
    expect(overview.state).toBe('ready');
    expect(overview.gamers.map(gamer => [gamer.name, gamer.archived])).toEqual([
      ['Alex', false], ['Riley', false], ['Sam', false], ['Grandpa Lou', true],
    ]);
    expect((await card(demo, ONION)).gamer).toMatchObject({ gamerId: RILEY, name: 'Riley', state: 'ok', autoBackup: 'off' });
    expect((await card(demo, MINUI)).gamer).toMatchObject({ gamerId: null, state: 'none', shared: true });
    // A disconnected card keeps its assignment and shows the archived gamer clearly.
    const retroid = await card(demo, RETROID);
    expect(retroid.status).toBe('disconnected');
    expect(retroid.gamer).toMatchObject({ gamerId: LOU, state: 'archived', name: 'Grandpa Lou' });
    const unregistered = (await demo.call('list_cards')).cards.find(item => item.status === 'unregistered')!;
    expect(unregistered.gamer).toBeNull();
  });

  it('creates, renames and archives gamers with stable IDs and no deletion', async () => {
    const demo = backend();
    const created = await demo.call('create_gamer', { draft: { name: '  Jordan ', color: '#41A6F6', avatar: '🐢' } });
    const jordan = created.gamers.find(gamer => gamer.name === 'Jordan')!;
    expect(jordan.color).toBe('#41a6f6');
    await expect(demo.call('create_gamer', { draft: { name: 'jordan', color: null, avatar: null } })).rejects.toMatch('already exists');
    await expect(demo.call('create_gamer', { draft: { name: 'grandpa lou', color: null, avatar: null } })).rejects.toMatch('archived');
    await expect(demo.call('create_gamer', { draft: { name: '   ', color: null, avatar: null } })).rejects.toMatch('Enter a gamer name');
    await expect(demo.call('create_gamer', { draft: { name: 'Casey', color: 'blue', avatar: null } })).rejects.toMatch('#RRGGBB');
    const renamed = await demo.call('update_gamer', { id: jordan.id, draft: { name: 'Jordan B', color: null, avatar: null } });
    expect(renamed.gamers.find(gamer => gamer.id === jordan.id)?.name).toBe('Jordan B');
    const archived = await demo.call('archive_gamer', { id: jordan.id });
    expect(archived.gamers.find(gamer => gamer.id === jordan.id)).toMatchObject({ archived: true, name: 'Jordan B' });
    await expect(demo.call('update_gamer', { id: jordan.id, draft: { name: 'X', color: null, avatar: null } })).rejects.toMatch('Restore');
    const restored = await demo.call('restore_gamer', { id: LOU });
    expect(restored.gamers.find(gamer => gamer.id === LOU)?.archived).toBe(false);
  });

  it('assigns gamers without substitution and confirms automatic backups separately', async () => {
    const demo = backend();
    await expect(demo.call('set_card_gamer', { cardId: ONION, gamerId: LOU, shared: false, autoBackup: false })).rejects.toMatch('archived');
    await expect(demo.call('set_card_gamer', { cardId: ONION, gamerId: 'not-a-gamer', shared: false, autoBackup: false })).rejects.toMatch('no longer exists');
    await expect(demo.call('set_card_gamer', { cardId: ONION, gamerId: SAM, shared: false, autoBackup: true })).rejects.toMatch('Assign the gamer first');
    expect((await card(demo, ONION)).gamer?.gamerId).toBe(RILEY);
    await demo.call('set_card_gamer', { cardId: ONION, gamerId: RILEY, shared: false, autoBackup: true });
    expect((await card(demo, ONION)).gamer?.autoBackup).toBe('ready');
    // Reassignment resets automatic backups; multiple cards may share one gamer.
    await demo.call('set_card_gamer', { cardId: ONION, gamerId: SAM, shared: false, autoBackup: false });
    await demo.call('set_card_gamer', { cardId: RETROID, gamerId: SAM, shared: false, autoBackup: false });
    expect((await card(demo, ONION)).gamer).toMatchObject({ gamerId: SAM, autoBackup: 'off' });
    expect((await card(demo, RETROID)).gamer).toMatchObject({ gamerId: SAM, state: 'ok' });
    await expect(demo.call('set_card_gamer', { cardId: MINUI, gamerId: SAM, shared: true, autoBackup: true })).rejects.toMatch('Shared cards');
    await demo.call('set_card_gamer', { cardId: ONION, gamerId: null, shared: false, autoBackup: false });
    expect((await card(demo, ONION)).gamer).toBeNull();
  });

  it('archiving keeps assignments but turns their automatic backups off', async () => {
    const demo = backend();
    await demo.call('set_card_gamer', { cardId: ONION, gamerId: RILEY, shared: false, autoBackup: true });
    await demo.call('archive_gamer', { id: RILEY });
    expect((await card(demo, ONION)).gamer).toMatchObject({ gamerId: RILEY, state: 'archived', autoBackup: 'off' });
    await demo.call('restore_gamer', { id: RILEY });
    expect((await card(demo, ONION)).gamer).toMatchObject({ state: 'ok', autoBackup: 'off' });
  });

  it('forgetting a card drops its assignment, so registering again starts unassigned', async () => {
    const demo = backend();
    await demo.call('forget_card', { cardId: ONION });
    await expect(demo.call('set_card_gamer', { cardId: ONION, gamerId: RILEY, shared: false, autoBackup: false })).rejects.toMatch('Register');
    const drive = (await demo.call('list_drives')).find(item => item.label === 'ONION')!;
    await demo.call('accept_card_identity', { root: drive.root, identity: drive.identity });
    expect((await card(demo, ONION)).gamer).toBeNull();
    // Gamers themselves are untouched.
    expect((await demo.call('list_gamers')).gamers).toHaveLength(4);
  });

  it('keeps assignments per library and never attaches another library\'s Saves silently', async () => {
    const demo = backend();
    const seeded = demo.state.library!;
    const location = await demo.call('preview_library_creation', { parent: 'E:\\', name: 'Second Library' });
    await demo.call('create_library', { parent: 'E:\\', name: 'Second Library', expected: location });
    expect((await demo.call('list_gamers')).state).toBe('missing');
    expect((await card(demo, ONION)).gamer).toBeNull();
    await expect(demo.call('set_card_gamer', { cardId: ONION, gamerId: RILEY, shared: false, autoBackup: false })).rejects.toMatch('no longer exists');
    await demo.call('activate_library', { folder: seeded.root });
    expect((await card(demo, ONION)).gamer?.gamerId).toBe(RILEY);

    // A Saves catalog owned by another library is hidden until a reviewed reattachment.
    demo.state.gamerCatalogs.get(seeded.root.toLowerCase())!.libraryId = 'b7a1c2d3-0000-4000-8000-000000000001';
    const foreign = await demo.call('list_gamers');
    expect(foreign).toMatchObject({ state: 'foreignLibrary', gamers: [], owner: 'b7a1c2d3-0000-4000-8000-000000000001' });
    expect((await card(demo, ONION)).gamer?.state).toBe('unavailable');
    await expect(demo.call('create_gamer', { draft: { name: 'Pat', color: null, avatar: null } })).rejects.toMatch('another library');
    const preview = await demo.call('preview_saves_reattach');
    expect(preview).toMatchObject({ gamers: 3, archived: 1 });
    await expect(demo.call('reattach_saves', { token: 'stale' })).rejects.toMatch('changed');
    const reattached = await demo.call('reattach_saves', { token: preview.token });
    expect(reattached.state).toBe('ready');
    expect(reattached.gamers.find(gamer => gamer.id === RILEY)?.name).toBe('Riley');
  });

  it('reset restores the seeded gamers and assignments', async () => {
    const demo = backend();
    await demo.call('create_gamer', { draft: { name: 'Pat', color: null, avatar: null } });
    await demo.call('set_card_gamer', { cardId: ONION, gamerId: null, shared: false, autoBackup: false });
    demo.reset();
    expect((await demo.call('list_gamers')).gamers.map(gamer => gamer.name)).toEqual(['Alex', 'Riley', 'Sam', 'Grandpa Lou']);
    expect((await card(demo, ONION)).gamer?.gamerId).toBe(RILEY);
  });

  it('validates seeded gamers and assignments', () => {
    const scenario = structuredClone(defaultSeed.scenario) as ScenarioSeed;
    scenario.gamers[1].id = scenario.gamers[0].id;
    scenario.gamers[2].name = 'alex';
    scenario.cards[0].gamer = { gamerId: 'missing-gamer' };
    scenario.cards[3].gamer = { gamerId: LOU, autoBackup: true };
    scenario.cards[2].gamer = { gamerId: null };
    const problems = seedProblems(defaultSeed.library, scenario, systemIds);
    expect(problems).toEqual(expect.arrayContaining([
      expect.stringContaining('Duplicate gamer ID'),
      expect.stringContaining('More than one gamer is named "alex"'),
      expect.stringContaining('gamer missing-gamer does not exist'),
      expect.stringContaining('allows automatic backups'),
      expect.stringContaining('is not registered'),
    ]));
  });
});
