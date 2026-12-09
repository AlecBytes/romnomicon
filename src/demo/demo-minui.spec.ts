import { DemoBackend } from './demo-backend';
import { DemoState } from './demo-state';
import { guessMinuiDevice, minuiCardOptions } from '../minui-page';

const instant = { latencyMs: 0, stepMs: 0 };
const MINI_PLUS = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b01';
const PLUS = 'miyoo-mini-plus';
const FLIP = 'miyoo-mini-flip';

function backend() {
  return new DemoBackend(new DemoState(), instant, (async () => new Response(null, { status: 404 })) as unknown as typeof fetch);
}

async function importKit(demo: DemoBackend) {
  return demo.call('import_minui_kit', { folder: 'C:\\Demo\\MinUI' });
}

describe('demo MinUI setup', () => {
  it('starts with an empty kit and the bundled layout', async () => {
    const { status, summary } = await backend().call('minui_kit_status');
    expect(summary).toBeNull();
    expect(status.release).toBeNull();
    expect(status.config.devices.map(device => device.id)).toEqual([PLUS, FLIP]);
    expect(status.config.folders[0]).toBe('01) Game Boy (GB)');
    expect(status.config.keepTools).toEqual(['Clock', 'Input', 'MinPoke', 'Toggle 560p']);
  });

  it('imports only the scenario folder and needs the release before a card import', async () => {
    const demo = backend();
    await expect(demo.call('import_minui_kit', { folder: 'C:\\Elsewhere' })).rejects.toMatch('No MinUI-<version>-base');
    await expect(demo.call('import_minui_from_card', { cardId: MINI_PLUS })).rejects.toMatch('release first');
    const { status, summary } = await importKit(demo);
    expect(status.release?.version).toBe('MinUI-20251127-1');
    expect(summary?.skipped).toEqual(['Collection Working Ports.txt is empty.']);
    const fromCard = await demo.call('import_minui_from_card', { cardId: MINI_PLUS });
    expect(fromCard.status.card?.paks).toEqual(['MinPoke (miyoomini)']);
  });

  it('adds, rotates and removes boot logos, marking detailed ones unusable on the Mini Flip', async () => {
    const demo = backend();
    const { status } = await demo.call('add_minui_boot_logos', { paths: ['C:\\x\\logo_star.png', 'C:\\x\\logo_photo.jpg', 'C:\\x\\notes.txt'] });
    expect(status.logos.map(logo => logo.name)).toEqual(['logo_star', 'logo_photo']);
    expect(status.logos[0].devices.every(device => device.issue === null)).toBe(true);
    expect(status.logos[1].devices.find(device => device.device === FLIP)?.issue).toContain('Too detailed');
    const rotated = await demo.call('rotate_minui_boot_logo', { id: status.logos[0].id });
    expect(rotated.status.logos[0].rotation).toBe(90);
    const removed = await demo.call('remove_minui_boot_logo', { id: status.logos[1].id });
    expect(removed.status.logos.length).toBe(1);
  });

  it('previews, applies and then keeps an install, tools, boot logo and shortcuts', async () => {
    const demo = backend();
    await expect(demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { action: 'install', device: PLUS } })).rejects.toMatch('Import your MinUI release');
    await importKit(demo);
    const install = await demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { action: 'install', device: PLUS } });
    expect(install.rows.find(row => row.path === 'MinUI.zip')?.kind).toBe('add');
    expect(install.rows.find(row => row.path === 'Tools/miyoomini/Files.pak.disabled')?.detail).toContain('Disabled');
    const steps: number[] = [];
    const report = await demo.call('apply_minui_plan', { planId: install.planId, progress: update => steps.push(update.done) });
    expect(report.files).toBeGreaterThan(0);
    expect(steps.length).toBeGreaterThan(1);
    await expect(demo.call('apply_minui_plan', { planId: install.planId, progress: () => {} })).rejects.toMatch('Preview again');
    const again = await demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { action: 'install', device: PLUS } });
    expect(again.adds).toBe(0);
    expect(again.rows[0]).toEqual({ kind: 'keep', path: '.system/version.txt', detail: 'MinUI-20251127-1 is installed' });

    const tools = await demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { action: 'tools', device: PLUS, keepTools: ['Clock', 'Files'] } });
    expect(tools.rows.filter(row => row.kind === 'rename').map(row => row.path).sort()).toEqual([
      'Tools/miyoomini/Files.pak.disabled → Files.pak',
      'Tools/miyoomini/Input.pak → Input.pak.disabled',
      'Tools/miyoomini/Toggle 560p.pak → Toggle 560p.pak.disabled',
    ]);

    const { status } = await demo.call('add_minui_boot_logos', { paths: ['C:\\x\\logo_star.png'] });
    const logo = await demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { action: 'bootLogo', device: PLUS, logoId: status.logos[0].id } });
    expect(logo.renames).toBe(1);
    await demo.call('apply_minui_plan', { planId: logo.planId, progress: () => {} });

    const shortcuts = await demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { action: 'shortcuts', device: PLUS } });
    expect(shortcuts.rows.map(row => row.path)).toEqual([
      '.userdata/miyoomini/GB-gambatte/minarch.cfg', '.userdata/miyoomini/GBC-gambatte/minarch.cfg', '.userdata/miyoomini/GBA-gpsp/minarch.cfg',
    ]);
  });

  it('lists registered cards and guesses the device from the card details', async () => {
    const demo = backend();
    const options = minuiCardOptions((await demo.call('list_cards')).cards);
    const plus = options.find(option => option.cardId === MINI_PLUS)!;
    expect(plus.reason).toBeNull();
    const { status } = await demo.call('minui_kit_status');
    expect(guessMinuiDevice(status.config.devices, plus.device)).toBe(PLUS);
    expect(guessMinuiDevice(status.config.devices, 'Miyoo Mini Flip')).toBe(FLIP);
    expect(guessMinuiDevice(status.config.devices, 'Anbernic RG35XX Plus')).toBeNull();
  });
});
