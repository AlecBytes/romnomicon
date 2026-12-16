import { Backend, DemoMode, NativePlatform } from '../backend/backend';
import type { EndpointRequest, TransferOptions } from '../backend/contracts';
import { DemoBackend } from './demo-backend';
import { DemoPlatform } from './demo-platform';
import { provideBackend } from './demo-providers';
import { DemoState, defaultSeed, systemIds } from './demo-state';
import { seedProblems } from './seed-validate';
import type { ScenarioSeed } from './seed-types';

const instant = { latencyMs: 0, stepMs: 0 };
const PNG = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 1, 2, 3]);

function backend(timing = instant) {
  const fetcher = vi.fn(async () => new Response(PNG, { status: 200 })) as unknown as typeof fetch;
  return new DemoBackend(new DemoState(), timing, fetcher);
}

async function onionCard(demo: DemoBackend) {
  const drives = await demo.call('list_drives');
  const drive = drives.find(item => item.label === 'ONION')!;
  const folder = await demo.call('resolve_sd_folder', { root: drive.root, identity: drive.identity, fallback: null });
  const endpoint: EndpointRequest = { kind: 'card', root: drive.root, identity: drive.identity, fallback: null, folder };
  return { drive, endpoint };
}

async function compare(demo: DemoBackend, source: EndpointRequest, destination: EndpointRequest) {
  return demo.call('compare_endpoints', {
    source, destination, jobId: 1, artworkFirmware: 'onion', transferArtwork: 'firmware-default', progress: () => {},
  });
}

const request = (session: string) => ({ session, artworkFirmware: 'onion' as const, transferArtwork: 'firmware-default' as const });

async function storage(demo: DemoBackend, label: string) {
  const overview = await demo.call('list_cards');
  return overview.cards.find(card => card.drive?.label === label)!.storage!;
}

describe('demo seed', () => {
  it('holds the exported library and a valid scenario', () => {
    expect(defaultSeed.library.entries).toHaveLength(368);
    expect(new Set(defaultSeed.library.entries.map(entry => entry.path.split('/')[0])).size).toBe(12);
    expect(seedProblems(defaultSeed.library, defaultSeed.scenario, systemIds)).toEqual([]);
  });

  it('reports broken references and duplicate IDs', () => {
    const scenario = structuredClone(defaultSeed.scenario) as ScenarioSeed;
    scenario.lists[0].items.push('gb/Not A Real Game (World).gb');
    scenario.lists[1].id = scenario.lists[0].id;
    scenario.cards[0].defaultList = 'list-missing';
    scenario.cards[1].files.push({ path: 'gb/Card Only (World).gb' });
    const problems = seedProblems(defaultSeed.library, scenario, systemIds);
    expect(problems.join('\n')).toContain('Not A Real Game');
    expect(problems.join('\n')).toContain('Duplicate list ID');
    expect(problems.join('\n')).toContain('list-missing');
    expect(problems.join('\n')).toContain('needs a positive "bytes" size');
    expect(() => new DemoState({ library: defaultSeed.library, scenario })).toThrow(/demo seed is invalid/);
  });

  it('exposes no personal paths', () => {
    const text = JSON.stringify(defaultSeed);
    expect(text).not.toMatch(/RetroGames|romnomicon-lib|C:\\\\Users|D:\\\\/);
  });
});

describe('DemoBackend', () => {
  it('persists only navigation across reloads and clears it on demo reset', async () => {
    const demo = backend();
    expect((await demo.call('dashboard')).hidden_pages).toEqual(['minui']);
    try {
      await demo.call('update_appearance', { menuPosition: 'left', theme: 'matrix' });
      const saved = await demo.call('update_navigation', { hiddenPages: ['bios'] });
      expect(saved.theme).toBe('matrix');
      const reloaded = await backend().call('dashboard');
      expect(reloaded.hidden_pages).toEqual(['bios']);
      expect(reloaded.menu_position).toBe('top');
    } finally {
      demo.reset();
    }
    expect((await backend().call('dashboard')).hidden_pages).toEqual(['minui']);
  });

  it('rejects commands it does not simulate instead of pretending to succeed', async () => {
    const call = backend().call as (command: string, args?: unknown) => Promise<unknown>;
    await expect(call.call(backend(), 'format_drive', {})).rejects.toBe('format_drive is not available in the ROMnomicon demo.');
  });

  it('remembers the Library system only for the active library, like the desktop app', async () => {
    const demo = backend();
    const libraryId = (await demo.call('library_status')).binding!.id;
    await expect(demo.call('remember_library_system', { libraryId: 'another-library', system: 'gb' }))
      .rejects.toBe('The active library changed.');
    await demo.call('remember_library_system', { libraryId, system: 'gb' });
    expect((await demo.call('library_status')).last_system).toBe('gb');
  });

  it('starts with the sample library, lists and settings', async () => {
    const demo = backend();
    const settings = await demo.call('dashboard');
    expect(settings.left).toBe('E:\\ROMnomicon Library\\Roms');
    expect(settings.profiles.map(list => list.name)).toContain('Pocket Classics');
    const status = await demo.call('library_status');
    expect(status.records).toHaveLength(368);
    expect(status.online).toBe(true);
  });

  it('copies list ROMs to a card and the next comparison and storage agree', async () => {
    const demo = backend();
    const { endpoint } = await onionCard(demo);
    const list: EndpointRequest = { kind: 'list', profileId: 'list-pocket-classics' };
    const before = await storage(demo, 'ONION');
    const first = await compare(demo, list, endpoint);
    expect(first.capabilities).toEqual({ copy: true, copyBlocker: null, cardExtras: true, removal: true });
    const selections = first.rows.flatMap((row, index) => row.status === 'only-a' ? [{ index, direction: 'to-card' as const }] : []);
    expect(selections).toHaveLength(6);

    const transfer: TransferOptions = { selections, destinations: {}, bios: null, biosPlanId: null };
    expect(await demo.call('preview_copy_folders', { request: { ...request(first.session), ...transfer } })).toEqual([]);
    const art = await demo.call('preview_art_upload', { request: { ...request(first.session), ...transfer } });
    const artApproval = art.rows.flatMap(row => row.approval ? [row.approval] : []);
    const updates: number[] = [];
    const report = await demo.call('copy_roms', {
      request: { ...request(first.session), ...transfer, artApproval, artReview: art.review }, jobId: 1,
      progress: update => updates.push(update.checked),
    });
    expect(report).toMatchObject({ copied: 6, cancelled: false, issues: [] });
    expect(report.artwork_copied).toBe(artApproval.length);
    expect(updates.length).toBeGreaterThan(0);

    const bytes = selections.reduce((sum, selection) => {
      const row = first.rows[selection.index];
      const entry = demo.state.entries.find(item => item.system === row.system && item.item === row.path)!;
      return sum + entry.bytes;
    }, 0);
    expect((await storage(demo, 'ONION')).available).toBe(before.available! - bytes);
    const second = await compare(demo, list, endpoint);
    expect(second.rows.filter(row => row.status === 'only-a')).toHaveLength(0);
    const card = (await demo.call('list_cards')).cards.find(item => item.drive?.label === 'ONION')!;
    expect(card.record!.lastSyncedAt).not.toBe('2026-11-20T21:04:11Z');
  });

  it('keeps completed files when a copy is cancelled', async () => {
    const demo = backend({ latencyMs: 0, stepMs: 2 });
    const { endpoint } = await onionCard(demo);
    const first = await compare(demo, { kind: 'library' }, endpoint);
    const selections = first.rows.flatMap((row, index) => row.status === 'only-a' ? [{ index, direction: 'to-card' as const }] : []).slice(0, 20);
    const before = demo.state.cards.find(card => card.key === 'onion')!.files.length;
    let cancelled = false;
    const report = await demo.call('copy_roms', {
      request: { ...request(first.session), selections, destinations: { n64: 'N64' }, bios: null, biosPlanId: null }, jobId: 7,
      progress: update => {
        if (update.checked === 2 && !cancelled) { cancelled = true; void demo.call('cancel_copy', { jobId: 7 }); }
      },
    });
    expect(report.cancelled).toBe(true);
    expect(report.copied).toBeGreaterThan(0);
    expect(report.copied).toBeLessThan(selections.length);
    expect(demo.state.cards.find(card => card.key === 'onion')!.files.length).toBe(before + report.copied);
  });

  it('removes only the reviewed unlisted files and frees their space', async () => {
    const demo = backend();
    const { endpoint } = await onionCard(demo);
    const list: EndpointRequest = { kind: 'list', profileId: 'list-pocket-classics' };
    const comparison = await compare(demo, list, endpoint);
    const preview = await demo.call('preview_removal', { request: request(comparison.session) });
    expect(preview.files.map(file => file.path)).toContain('GB/Cloud Sled.gb');
    expect(preview.files).toHaveLength(4);
    const before = await storage(demo, 'ONION');
    const result = await demo.call('remove_unlisted', { request: request(comparison.session), approved: preview });
    expect(result).toEqual({ removed: 4, issues: [] });
    expect((await storage(demo, 'ONION')).available).toBe(before.available! + preview.totalBytes);
    const again = await compare(demo, list, endpoint);
    expect((await demo.call('preview_removal', { request: request(again.session) })).files).toEqual([]);
  });

  it('refuses a removal whose review no longer matches the card', async () => {
    const demo = backend();
    const { endpoint } = await onionCard(demo);
    const comparison = await compare(demo, { kind: 'list', profileId: 'list-pocket-classics' }, endpoint);
    const preview = await demo.call('preview_removal', { request: request(comparison.session) });
    const stale = { ...preview, files: preview.files.slice(1) };
    await expect(demo.call('remove_unlisted', { request: request(comparison.session), approved: stale })).rejects.toMatch(/changed since the removal preview/);
  });

  it('registers a new card after an explicit firmware scan', async () => {
    const demo = backend();
    const drive = (await demo.call('list_drives')).find(item => item.label === 'ALLIUM')!;
    const target = { root: drive.root, identity: drive.identity };
    const file = await demo.call('inspect_card', target);
    expect(file.status).toBe('missing');
    const scan = await demo.call('detect_card_firmware', { ...target, jobId: 1 });
    expect(scan).toMatchObject({ status: 'match', profile: 'allium', firmwareVersion: 'v0.24.0' });
    const saved = await demo.call('save_card_metadata', {
      ...target, expectedRevision: file.revision,
      record: {
        schemaVersion: 2, cardId: '', name: 'Brick - Allium', device: { id: '', name: 'Miyoo Mini', variant: 'Gray' },
        firmware: 'allium', firmwareVersion: scan.firmwareVersion, slot: 'single', role: 'games', romRoot: 'Roms',
        notes: '', createdAt: '', lastSyncedAt: null,
      },
    });
    expect(saved.file.record!.cardId).toMatch(/[0-9a-f-]{36}/);
    const card = (await demo.call('list_cards')).cards.find(item => item.drive?.label === 'ALLIUM')!;
    expect(card.status).toBe('connected');
    const devices = (await demo.call('dashboard')).devices;
    expect(Object.values(devices)).toContainEqual({ name: 'Miyoo Mini', variant: 'Gray' });
    await expect(demo.call('detect_card_firmware', { ...target, jobId: 2 })).rejects.toMatch(/already registered/);
  });

  it('rejects stale card edits', async () => {
    const demo = backend();
    const { drive } = await onionCard(demo);
    const file = await demo.call('inspect_card', { root: drive.root, identity: drive.identity });
    await expect(demo.call('save_card_metadata', {
      root: drive.root, identity: drive.identity, record: file.record!, expectedRevision: 'stale',
    })).rejects.toMatch(/changed since you opened them/);
  });

  it('tracks default lists, including a deleted list', async () => {
    const demo = backend();
    const onion = () => demo.call('list_cards').then(overview => overview.cards.find(card => card.drive?.label === 'ONION')!);
    const cardId = (await onion()).cardId!;
    await demo.call('set_card_default_list', { cardId, listId: 'list-arcade-night' });
    expect((await onion()).defaultList).toEqual({ id: 'list-arcade-night', name: 'Arcade Night', state: 'ok' });
    await demo.call('delete_profile', { id: 'list-arcade-night' });
    expect((await onion()).defaultList?.state).toBe('missing');
    await demo.call('set_card_default_list', { cardId, listId: null });
    expect((await onion()).defaultList).toBeNull();
  });

  it('ejects a card, which then shows as disconnected', async () => {
    const demo = backend();
    const { drive } = await onionCard(demo);
    expect(await demo.call('eject_sd_card', { root: drive.root, identity: drive.identity, allowReader: false })).toBe('ejected');
    expect((await demo.call('list_drives')).map(item => item.label)).not.toContain('ONION');
    const card = (await demo.call('list_cards')).cards.find(item => item.record?.name === 'Miyoo Mini Plus - Main')!;
    expect(card.status).toBe('disconnected');
    expect(card.storage?.live).toBe(false);
  });

  it('asks for a folder when copying a new system to a directory', async () => {
    const demo = backend();
    const directory: EndpointRequest = { kind: 'directory', path: 'C:\\Demo\\Exports\\Handheld Copy' };
    const comparison = await compare(demo, { kind: 'list', profileId: 'list-arcade-night' }, directory);
    expect(comparison.capabilities).toMatchObject({ copy: true, cardExtras: false, removal: false });
    const selections = comparison.rows.flatMap((row, index) => row.status === 'only-a' ? [{ index, direction: 'to-card' as const }] : []);
    const transfer = { selections, destinations: {}, bios: null, biosPlanId: null };
    const plans = await demo.call('preview_copy_folders', { request: { ...request(comparison.session), ...transfer } });
    expect(plans.map(plan => plan.system).sort()).toEqual(['atari2600', 'nes']);
    const destinations = Object.fromEntries(plans.map(plan => [plan.key, plan.proposed!]));
    const report = await demo.call('copy_roms', { request: { ...request(comparison.session), ...transfer, destinations }, jobId: 2, progress: () => {} });
    expect(report.copied).toBe(selections.length);
    expect((await demo.call('scan_directory_layout', { path: 'C:\\Demo\\Exports\\Handheld Copy' })).length).toBe(2);
  });

  it('never copies into the managed library', async () => {
    const demo = backend();
    const { endpoint } = await onionCard(demo);
    const comparison = await compare(demo, endpoint, { kind: 'library' });
    expect(comparison.capabilities.copy).toBe(false);
    expect(comparison.capabilities.copyBlocker).toMatch(/read-only/);
  });

  it('serves local box art as a cursor packet and nothing else', async () => {
    const demo = backend();
    const entry = demo.state.entries.find(item => item.boxArt)!;
    const packet = new Uint8Array(await demo.call('read_rom_artwork', { reference: `demo:${entry.id}`, cursor: 0 }) as ArrayBuffer);
    expect(new DataView(packet.buffer).getUint32(0, true)).toBe(1);
    expect([...packet.subarray(4)]).toEqual([...PNG]);
    expect((await demo.call('read_rom_artwork', { reference: `demo:${entry.id}`, cursor: 1 }) as ArrayBuffer).byteLength).toBe(0);
    expect((await demo.call('read_rom_artwork', { reference: 'C:\\secret.png', cursor: 0 }) as ArrayBuffer).byteLength).toBe(0);
  });

  it('reports comparison progress phases in order', async () => {
    const demo = backend();
    const { endpoint } = await onionCard(demo);
    const updates: { phase: string }[] = [];
    await demo.call('compare_endpoints', {
      source: { kind: 'library' }, destination: endpoint, jobId: 3, artworkFirmware: null, transferArtwork: 'none',
      progress: update => { updates.push(update); },
    });
    expect(updates.slice(0, 2).map(update => update.phase)).toEqual(['scan-source', 'scan-destination']);
    expect(updates.at(-1)).toMatchObject({ phase: 'match-names', checked: 368 + 1 });
  });

  it('reset restores the seed, and separate instances never share changes', async () => {
    const demo = backend();
    const other = backend();
    await demo.call('delete_profile', { id: 'list-pocket-classics' });
    await demo.call('update_appearance', { menuPosition: 'left', theme: 'matrix' });
    expect((await other.call('dashboard')).profiles).toHaveLength(6);
    demo.reset();
    const settings = await demo.call('dashboard');
    expect(settings.profiles).toHaveLength(6);
    expect(settings.theme).toBe('retro-vibes');
  });
});

describe('demo providers', () => {
  it('provide one shared demo backend for Backend and the reset control', () => {
    const providers = provideBackend() as { provide: unknown; useValue: unknown }[];
    const value = (token: unknown) => providers.find(provider => provider.provide === token)?.useValue;
    expect(value(Backend)).toBeInstanceOf(DemoBackend);
    expect(value(DemoBackend)).toBe(value(Backend));
    expect(value(NativePlatform)).toBeInstanceOf(DemoPlatform);
    expect((value(NativePlatform) as DemoPlatform).resizableWindow).toBe(false);
    expect(typeof (value(DemoMode) as DemoMode).reset).toBe('function');
  });
});

describe('DemoPlatform', () => {
  it('answers pickers with fictional folders and cancels unknown ones', async () => {
    const platform = new DemoPlatform(new DemoState());
    expect(await platform.chooseFolder({ title: 'Choose the destination directory' })).toBe('C:\\Demo\\Exports\\Handheld Copy');
    expect(await platform.chooseFolder({ title: 'Choose the ROM folder on this card', defaultPath: 'F:\\' })).toBe('F:\\Roms');
    expect(await platform.chooseFolders({ title: 'Choose ROM source folders' })).toEqual(['C:\\Demo\\New Finds']);
    expect(await platform.chooseFolder({ title: 'Something else' })).toBeNull();
  });
});
