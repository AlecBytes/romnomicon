import type { EndpointRequest } from '../backend/contracts';
import type { Progress } from '../library-shared';
import { DemoBackend } from './demo-backend';
import { DemoState } from './demo-state';

const instant = { latencyMs: 0, stepMs: 0 };
const ROMS = 'E:\\ROMnomicon Library\\Roms';
const backend = (timing = instant) => new DemoBackend(new DemoState(), timing, (async () => new Response(new Uint8Array([0x89, 1]))) as typeof fetch);

describe('DemoBackend Setup simulation', () => {
  it('imports reviewed new finds after mapping an unknown folder', async () => {
    const demo = backend();
    const updates: (string | Progress)[] = [];
    const first = await demo.call('preview_library_import', { roots: ['C:\\Demo\\New Finds'], art: true, progress: update => updates.push(update) });
    expect(first.unmapped).toEqual(['Pocket Misc']);
    expect(first.items).toHaveLength(6);
    expect(first.items.filter(item => item.duplicate)).toHaveLength(3);
    expect(updates.some(update => typeof update !== 'string' && update.phase === 'fingerprint')).toBe(true);

    await demo.call('save_folder_mapping', { folder: 'Pocket Misc', system: 'gbc' });
    const plan = await demo.call('preview_library_import', { roots: ['C:\\Demo\\New Finds'], art: true, progress: () => {} });
    expect(plan.unmapped).toEqual([]);
    expect(plan.items.map(item => item.path)).toContain('gbc/Shantae (USA).gbc');

    const selected = plan.items.flatMap((item, index) => !item.duplicate || item.path.startsWith('n64/') ? [index] : []);
    const report = await demo.call('execute_library_import', { id: plan.id, selected, progress: () => {} });
    expect(report).toEqual({ imported: 4, duplicates: 1, issues: [] });
    const status = await demo.call('library_status');
    expect(status.records).toHaveLength(372);
    expect(status.records.some(record => record.path === 'gb/Tetris (World) (Rev 1).gb')).toBe(true);
    await expect(demo.call('execute_library_import', { id: plan.id, selected, progress: () => {} })).rejects.toBe('Review the import again.');
  });

  it('refuses sources that overlap the library', async () => {
    await expect(backend().call('preview_library_import', { roots: [`${ROMS}\\gb`], art: false, progress: () => {} }))
      .rejects.toMatch(/overlaps the managed library/);
  });

  it('cancels an import scan', async () => {
    const demo = backend({ latencyMs: 0, stepMs: 2 });
    const scan = demo.call('preview_library_import', {
      roots: ['C:\\Demo\\New Finds'], art: false,
      progress: () => { void demo.call('cancel_library_job'); },
    });
    await expect(scan).rejects.toBe('Job cancelled. Completed files are preserved.');
  });

  it('creates a new empty library and can reopen the sample library', async () => {
    const demo = backend();
    const location = await demo.call('preview_library_creation', { parent: 'E:\\', name: 'Fresh Library' });
    expect(location.root).toBe('E:\\Fresh Library');
    await expect(demo.call('preview_library_creation', { parent: 'E:\\', name: 'ROMnomicon Library' })).rejects.toMatch(/already exists/);
    await demo.call('create_library', { parent: 'E:\\', name: 'Fresh Library', expected: location });
    expect((await demo.call('library_status')).records).toEqual([]);
    const settings = await demo.call('dashboard');
    expect(settings.left).toBe('E:\\Fresh Library\\Roms');
    expect(settings.profiles).toEqual([]);
    await demo.call('activate_library', { folder: 'E:\\ROMnomicon Library' });
    expect((await demo.call('library_status')).records).toHaveLength(368);
    expect((await demo.call('dashboard')).profiles).toHaveLength(6);
    await expect(demo.call('activate_library', { folder: 'E:\\Nowhere' })).rejects.toMatch(/No managed library/);
  });

  it('deletes the library only with the reviewed token', async () => {
    const demo = backend();
    const preview = await demo.call('library_delete_preview');
    expect(preview.rom_files).toBeGreaterThanOrEqual(368);
    await expect(demo.call('delete_library', { token: 'other' })).rejects.toMatch(/Review what will be deleted/);
    await demo.call('delete_library', { token: preview.token });
    expect((await demo.call('dashboard')).left).toBeNull();
    expect((await demo.call('library_status')).binding).toBeNull();
    await expect(demo.call('catalogue', { folder: ROMS })).rejects.toMatch(/managed library/);
  });

  it('runs maintenance with progress and rebuilds without lists', async () => {
    const demo = backend();
    const messages: unknown[] = [];
    expect(await demo.call('library_maintenance', { action: 'verify', progress: update => messages.push(update) })).toEqual([]);
    expect(messages.length).toBeGreaterThan(0);
    expect((await demo.call('library_maintenance', { action: 'backup', progress: () => {} }))[0]).toMatch(/^Snapshot saved to E:\\ROMnomicon Library/);
    await demo.call('library_maintenance', { action: 'rebuild', progress: () => {} });
    expect((await demo.call('dashboard')).profiles).toEqual([]);
  });
});

describe('DemoBackend Art simulation', () => {
  it('reveals libretro box art for a system by scraping it', async () => {
    const demo = backend();
    const before = await demo.call('art_catalogue', { media: 'boxArt' });
    expect(before.filter(item => item.system === 'n64' && item.artwork)).toHaveLength(0);
    const report = await demo.call('scrape_artwork', {
      request: { jobId: 'job-1', library: ROMS, scope: 'system', system: 'n64', media: 'boxArt', replace: false }, progress: () => {},
    });
    const n64 = demo.state.entries.filter(entry => entry.system === 'n64');
    expect(report.downloaded).toBe(n64.filter(entry => entry.boxArt).length);
    expect(report.downloaded + report.unmatched).toBe(n64.length);
    expect(report.cancelled).toBe(false);
    const after = await demo.call('art_catalogue', { media: 'boxArt' });
    expect(after.filter(item => item.system === 'n64' && item.artwork)).toHaveLength(report.downloaded);
    const again = await demo.call('scrape_artwork', {
      request: { jobId: 'job-2', library: ROMS, scope: 'system', system: 'n64', media: 'boxArt', replace: false }, progress: () => {},
    });
    expect(again.skipped).toBe(report.downloaded);
  });

  it('only simulates 2D box art and never contacts ScreenScraper', async () => {
    const demo = backend();
    const item = { system: 'n64', path: demo.state.entries.find(entry => entry.system === 'n64')!.item };
    const shots = await demo.call('scrape_artwork', {
      request: { jobId: 'a', library: ROMS, scope: 'items', items: [item], media: 'screenshot', replace: false }, progress: () => {},
    });
    expect(shots.results[0].status).toBe('unmatched');
    await demo.call('update_scraper_settings', { scraper: { provider: 'screenscraper', media: 'boxArt', fallback: false, region: 'rom', regionFallback: false } });
    const blocked = await demo.call('scrape_artwork', {
      request: { jobId: 'b', library: ROMS, scope: 'items', items: [item], media: 'boxArt', replace: false }, progress: () => {},
    });
    expect(blocked.screenScraperIssue).toBe('apiSetupMissing');
    expect(blocked.downloaded).toBe(0);
    await expect(demo.call('save_scraper_account', { credentials: { username: 'u', password: 'p' } })).rejects.toMatch(/disabled in the browser demo/);
    expect(await demo.call('disconnect_scraper_account')).toEqual({ configured: false });
  });

  it('cancels a scrape and keeps what was downloaded', async () => {
    const demo = backend({ latencyMs: 0, stepMs: 2 });
    let seen = 0;
    const report = await demo.call('scrape_artwork', {
      request: { jobId: 'c', library: ROMS, scope: 'system', system: 'n64', media: 'boxArt', replace: false },
      progress: () => { if (++seen === 4) void demo.call('cancel_scrape_artwork', { jobId: 'c' }); },
    });
    expect(report.cancelled).toBe(true);
    expect(report.processed).toBeLessThan(report.queued);
    expect(demo.state.entries.filter(entry => entry.system === 'n64' && entry.artStored)).toHaveLength(report.downloaded);
  });

  it('imports loose library images after review', async () => {
    const demo = backend();
    const rows = await demo.call('preview_art_import', { library: ROMS });
    expect(rows).toHaveLength(4);
    expect(rows.filter(row => row.issue)).toHaveLength(1);
    const choices = rows.map(row => ({ item: row.item, kind: row.kind, path: row.candidates[0] }));
    expect(await demo.call('import_artwork', { library: ROMS, choices })).toEqual({ imported: 4, issues: [] });
    expect(await demo.call('preview_art_import', { library: ROMS })).toEqual([]);
  });
});

describe('DemoBackend BIOS simulation', () => {
  it('scans the local folder, previews placement and uploads reviewed BIOS files', async () => {
    const demo = backend();
    await expect(demo.call('scan_bios', { folder: null })).rejects.toMatch(/Choose the local BIOS folder/);
    const scan = await demo.call('scan_bios', { folder: 'C:\\Demo\\BIOS' });
    expect(scan.inventory.files.map(file => file.path)).toContain('gb_bios.bin');
    expect((await demo.call('dashboard')).bios_folder).toBe('C:\\Demo\\BIOS');

    const drive = (await demo.call('list_drives')).find(item => item.label === 'ONION')!;
    const folder = await demo.call('resolve_sd_folder', { root: drive.root, identity: drive.identity, fallback: null });
    const card: EndpointRequest = { kind: 'card', root: drive.root, identity: drive.identity, fallback: null, folder };
    const comparison = await demo.call('compare_endpoints', {
      source: { kind: 'list', profileId: 'list-pocket-classics' }, destination: card, jobId: 1,
      artworkFirmware: 'onion', transferArtwork: 'firmware-default', progress: () => {},
    });
    const request = { session: comparison.session, artworkFirmware: 'onion' as const, transferArtwork: 'firmware-default' as const };
    const bios = { firmware: 'onion' as const, genericFolder: null };
    const preview = await demo.call('preview_bios', { request: { ...request, selections: [], bios } });
    const status = (system: string) => preview.rows.filter(row => row.system === system).map(row => row.status);
    expect(preview.folder).toBe('BIOS');
    expect(status('gba')).toEqual(['present']);
    expect(status('gb')).toEqual(['ready']);
    expect(status('gbc')).toEqual(['missing']);
    expect(status('gg')).toEqual(['no-mapping']);

    const report = await demo.call('copy_roms', {
      request: { ...request, selections: [], destinations: {}, existingDestinations: [], bios, biosPlanId: preview.id }, jobId: 4, progress: () => {},
    });
    expect(report.bios_copied).toBe(1);
    const again = await demo.call('preview_bios', { request: { ...request, selections: [], bios } });
    expect(again.rows.find(row => row.system === 'gb')?.status).toBe('present');
    await expect(demo.call('copy_roms', {
      request: { ...request, selections: [], destinations: {}, bios, biosPlanId: preview.id }, jobId: 5, progress: () => {},
    })).rejects.toMatch(/Review the BIOS files again/);
  });

  it('covers ROMs still to be copied and uploads their BIOS on its own or with them', async () => {
    const demo = backend();
    await demo.call('scan_bios', { folder: 'C:\\Demo\\BIOS' });
    const drive = (await demo.call('list_drives')).find(item => item.label === 'ONION')!;
    const folder = await demo.call('resolve_sd_folder', { root: drive.root, identity: drive.identity, fallback: null });
    const comparison = await demo.call('compare_endpoints', {
      source: { kind: 'library' }, destination: { kind: 'card', root: drive.root, identity: drive.identity, fallback: null, folder }, jobId: 1,
      artworkFirmware: 'onion', transferArtwork: 'none', progress: () => {},
    });
    const request = { session: comparison.session, artworkFirmware: 'onion' as const, transferArtwork: 'none' as const };
    const bios = { firmware: 'onion' as const, genericFolder: null };
    const pending = comparison.rows.flatMap((row, index) => row.status === 'only-a' ? [{ index, direction: 'to-card' as const }] : []);
    const psx = pending.filter(selection => comparison.rows[selection.index].system === 'psx');
    expect(psx.length).toBeGreaterThan(0);
    // The card has no PlayStation games, so only the pending ROMs bring in PlayStation BIOS.
    const onCard = await demo.call('preview_bios', { request: { ...request, selections: [], bios } });
    expect(onCard.rows.some(row => row.system === 'psx')).toBe(false);
    const all = await demo.call('preview_bios', { request: { ...request, selections: pending, bios } });
    expect(all.rows.filter(row => row.system === 'psx').map(row => row.status)).toEqual(['ready']);

    const before = pending.length;
    const biosOnly = await demo.call('copy_roms', {
      request: { ...request, selections: pending, destinations: {}, existingDestinations: [], bios, biosPlanId: all.id, biosOnly: true }, jobId: 3, progress: () => {},
    });
    expect([biosOnly.copied, biosOnly.bios_copied > 0]).toEqual([0, true]);
    await expect(demo.call('copy_roms', {
      request: { ...request, selections: pending, destinations: {}, bios: null, biosPlanId: null, biosOnly: true }, jobId: 4, progress: () => {},
    })).rejects.toMatch(/BIOS-only upload/);

    // Copying PlayStation ROMs with their reviewed BIOS writes both in one transfer.
    const again = await demo.call('compare_endpoints', {
      source: { kind: 'library' }, destination: { kind: 'card', root: drive.root, identity: drive.identity, fallback: null, folder }, jobId: 5,
      artworkFirmware: 'onion', transferArtwork: 'none', progress: () => {},
    });
    expect(again.rows.filter(row => row.status === 'only-a').length).toBe(before);
    const one = again.rows.findIndex(row => row.status === 'only-a' && row.system === 'psx');
    const selection = [{ index: one, direction: 'to-card' as const }];
    const plan = await demo.call('preview_bios', { request: { ...request, session: again.session, selections: selection, bios } });
    const report = await demo.call('copy_roms', {
      request: { ...request, session: again.session, selections: selection, destinations: {}, existingDestinations: [], bios, biosPlanId: plan.id }, jobId: 6, progress: () => {},
    });
    expect(report.copied).toBe(1);
  });
});
