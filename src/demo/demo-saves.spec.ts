import type { SaveDiscoveryRequest } from '../backend/save-discovery';
import { DemoBackend } from './demo-backend';
import { DemoState } from './demo-state';

const instant = { latencyMs: 0, stepMs: 0 };
const ONION = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b01';
const MINUI = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b02';
const RETROID = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b04';
const plain: SaveDiscoveryRequest = { custom: [], retroarch: null, verifyRoms: false };
const backend = (timing = instant) => new DemoBackend(new DemoState(), timing, (async () => new Response(new Uint8Array([0x89, 1]))) as typeof fetch);

describe('DemoBackend save discovery', () => {
  it('lists fictional Onion saves with profiles, slots, companions and ROM matches', async () => {
    const demo = backend();
    const result = await demo.call('discover_card_saves', { cardId: ONION, request: plain, jobId: 1 });
    expect(result.cardId).toBe(ONION);
    expect(result.root).toBe('F:\\');
    const discovery = result.discovery;
    expect(discovery.status).toBe('scanned');
    expect(discovery.rule).toMatchObject({ id: 'onion', firmware: 'onion', cardVerified: false });
    expect(discovery.files.every(file => file.profile === 'current' && file.subprofile === 'main')).toBe(true);

    const saves = discovery.files.filter(file => file.kind === 'save');
    const matched = saves.filter(file => file.rom.status === 'matched');
    expect(matched.length).toBeGreaterThan(0);
    expect(matched.every(file => file.rom.method === 'stem' && file.rom.confidence === 'low' && file.rom.identity === null)).toBe(true);
    expect(matched[0].rom.candidates[0].path).toMatch(/^Roms\/GB\//);
    expect(saves.some(file => file.rom.status === 'unmatched')).toBe(true);

    const rtc = discovery.files.find(file => file.kind === 'rtc')!;
    expect(rtc.primary).toBe(false);
    expect(discovery.files.find(file => file.kind === 'save' && file.group === rtc.group)?.primary).toBe(true);
    expect(discovery.files.find(file => file.autoSlot)?.slot).toBe('auto');
    expect(discovery.locations.find(location => location.profile === 'guest')?.state).toBe('missing');
    expect(discovery.warnings.some(warning => warning.includes('not yet been checked on a mounted card'))).toBe(true);
  });

  it('flags an unverified MinUI release and matches full filenames', async () => {
    const discovery = (await backend().call('discover_card_saves', { cardId: MINUI, request: plain, jobId: 2 })).discovery;
    expect(discovery.rule?.releaseVerified).toBe(false);
    expect(discovery.warnings[0]).toMatch(/MinUI-20250126-0, so the layout is unverified/);
    const save = discovery.files.find(file => file.kind === 'save')!;
    expect(save.path).toMatch(/^Saves\/GBA\/.+\.gba\.sav$/);
    expect(save.rom).toMatchObject({ status: 'matched', method: 'fileName', confidence: 'medium' });
    const preview = discovery.files.find(file => file.kind === 'statePreview')!;
    expect(discovery.files.find(file => file.kind === 'state')?.group).toBe(preview.group);
  });

  it('reports layouts it cannot read as typed statuses, not empty success', async () => {
    const demo = backend();
    const card = demo.state.cardById(ONION)!;
    card.record = { ...card.record!, firmware: 'generic' };
    expect((await demo.call('discover_card_saves', { cardId: ONION, request: plain, jobId: 3 })).discovery.status).toBe('needsConfiguration');
    card.record = { ...card.record, firmware: 'allium' };
    const unsupported = (await demo.call('discover_card_saves', { cardId: ONION, request: plain, jobId: 4 })).discovery;
    expect([unsupported.status, unsupported.files.length, unsupported.rule]).toEqual(['unsupported', 0, null]);
    card.record = { ...card.record, firmware: null };
    expect((await demo.call('discover_card_saves', { cardId: ONION, request: plain, jobId: 5 })).discovery.status).toBe('unknownFirmware');
  });

  it('rejects unregistered, disconnected and unsimulated requests explicitly', async () => {
    const demo = backend();
    await expect(demo.call('discover_card_saves', { cardId: 'not-registered', request: plain, jobId: 6 })).rejects.toMatch(/Register this card/);
    await expect(demo.call('discover_card_saves', { cardId: RETROID, request: plain, jobId: 7 })).rejects.toMatch(/not connected/);
    const custom: SaveDiscoveryRequest = {
      ...plain, custom: [{ id: 'emu', root: 'Emu/saves', type: 'save', layout: 'flat', patterns: 'retroarch-savefile' }],
    };
    await expect(demo.call('discover_card_saves', { cardId: ONION, request: custom, jobId: 8 })).rejects.toMatch(/not simulated/);
    await expect(demo.call('discover_card_saves', {
      cardId: ONION, request: { ...plain, retroarch: { config: 'RetroArch/retroarch.cfg' } }, jobId: 9,
    })).rejects.toMatch(/not simulated/);
    await expect(demo.call('discover_card_saves', { cardId: ONION, request: { ...plain, verifyRoms: true }, jobId: 10 })).rejects.toMatch(/not simulated/);
  });

  it('cancels a running discovery and ignores unknown jobs', async () => {
    const demo = backend({ latencyMs: 0, stepMs: 5 });
    const running = demo.call('discover_card_saves', { cardId: ONION, request: plain, jobId: 11 });
    await new Promise(resolve => setTimeout(resolve, 1));
    expect(await demo.call('cancel_save_discovery', { jobId: 11 })).toBe(true);
    await expect(running).rejects.toBe('Save discovery cancelled.');
    expect(await demo.call('cancel_save_discovery', { jobId: 99 })).toBe(false);
  });

  it('never changes the card while discovering', async () => {
    const demo = backend();
    const card = demo.state.cardById(ONION)!;
    const before = JSON.stringify({ record: card.record, files: card.files, revision: card.revision });
    await demo.call('discover_card_saves', { cardId: ONION, request: plain, jobId: 12 });
    expect(JSON.stringify({ record: card.record, files: card.files, revision: card.revision })).toBe(before);
    expect(card.record?.lastSyncedAt).toBe(demo.state.cardById(ONION)?.record?.lastSyncedAt);
  });
});
