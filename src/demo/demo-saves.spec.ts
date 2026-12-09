import type { SaveDiscoveryRequest } from '../backend/save-discovery';
import { DemoBackend } from './demo-backend';
import { checkDemoSaveRequest, demoSaveDiscovery } from './demo-saves';
import { DemoState } from './demo-state';

const instant = { latencyMs: 0, stepMs: 0 };
const ONION = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b01';
const MINUI = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b02';
const plain: SaveDiscoveryRequest = { custom: [], retroarch: null, verifyRoms: false };
const backend = () => new DemoBackend(new DemoState(), instant, (async () => new Response(new Uint8Array([0x89, 1]))) as typeof fetch);
const discover = (demo: DemoBackend, cardId: string) => demoSaveDiscovery(demo.state.cardById(cardId)!);

function refusal(request: SaveDiscoveryRequest): string | null {
  try {
    checkDemoSaveRequest(request);
    return null;
  } catch (error) {
    return String(error);
  }
}

describe('Demo save discovery', () => {
  it('lists fictional Onion saves with profiles, slots, companions and ROM matches', () => {
    const discovery = discover(backend(), ONION);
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

  it('flags an unverified MinUI release and matches full filenames', () => {
    const discovery = discover(backend(), MINUI);
    expect(discovery.rule?.releaseVerified).toBe(false);
    expect(discovery.warnings[0]).toMatch(/MinUI-20250126-0, so the layout is unverified/);
    const save = discovery.files.find(file => file.kind === 'save')!;
    expect(save.path).toMatch(/^Saves\/GBA\/.+\.gba\.sav$/);
    expect(save.rom).toMatchObject({ status: 'matched', method: 'fileName', confidence: 'medium' });
    const preview = discovery.files.find(file => file.kind === 'statePreview')!;
    expect(discovery.files.find(file => file.kind === 'state')?.group).toBe(preview.group);
  });

  it('reports layouts it cannot read as typed statuses, not empty success', () => {
    const demo = backend();
    const card = demo.state.cardById(ONION)!;
    card.record = { ...card.record!, firmware: 'generic' };
    expect(discover(demo, ONION).status).toBe('needsConfiguration');
    card.record = { ...card.record, firmware: 'allium' };
    const unsupported = discover(demo, ONION);
    expect([unsupported.status, unsupported.files.length, unsupported.rule]).toEqual(['unsupported', 0, null]);
    card.record = { ...card.record, firmware: null };
    expect(discover(demo, ONION).status).toBe('unknownFirmware');
  });

  it('rejects unsimulated requests explicitly', () => {
    expect(refusal(plain)).toBeNull();
    const custom: SaveDiscoveryRequest = {
      ...plain, custom: [{ id: 'emu', root: 'Emu/saves', type: 'save', layout: 'flat', patterns: 'retroarch-savefile' }],
    };
    expect(refusal(custom)).toMatch(/not simulated/);
    expect(refusal({ ...plain, retroarch: { config: 'RetroArch/retroarch.cfg' } })).toMatch(/not simulated/);
    expect(refusal({ ...plain, verifyRoms: true })).toMatch(/not simulated/);
  });

  it('never changes the card while discovering', () => {
    const demo = backend();
    const card = demo.state.cardById(ONION)!;
    const before = JSON.stringify({ record: card.record, files: card.files, revision: card.revision });
    discover(demo, ONION);
    expect(JSON.stringify({ record: card.record, files: card.files, revision: card.revision })).toBe(before);
  });
});
