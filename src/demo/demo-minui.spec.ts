import { DemoBackend } from './demo-backend';
import { DemoState } from './demo-state';
import { layoutFolderFor } from './demo-minui';
import { blobUrl, guessMinuiDevice, minuiCardOptions } from '../minui-page';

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
  it('suggests layout folders in Compare only for cards that follow the layout', () => {
    const names = (system: string) => ({ sega32x: ['sega 32x'], segacd: ['sega cd'], atari2600: ['atari 2600'] }[system] ?? []);
    const layoutCard = ['01) Game Boy (GB)', '05) Sega Genesis (MD)'];
    expect(layoutFolderFor(layoutCard, 'sega32x', names)).toBe('09) Sega 32X (MD)');
    expect(layoutFolderFor(layoutCard, 'segacd', names)).toBe('10) Sega CD (MD)');
    expect(layoutFolderFor(layoutCard, 'atari2600', names)).toBeNull();
    expect(layoutFolderFor(['GB', 'Sega Genesis (MD)'], 'sega32x', names)).toBeNull();
  });

  it('starts with the built-in defaults, no release and the bundled layout', async () => {
    const { status, summary } = await backend().call('minui_kit_status');
    expect(summary).toBeNull();
    expect(status.release).toBeNull();
    expect(status.releases).toEqual([]);
    expect(status.config.devices.map(device => device.id)).toEqual([PLUS, FLIP]);
    expect(status.config.folders[0]).toBe('01) Game Boy (GB)');
    expect(status.config.keepTools).toEqual(['Clock', 'Input', 'Toggle 560p']);
    expect(status.menu.map(image => [image.slot, image.source])).toEqual([['menu/Collections.png', 'default'], ['menu/Recently Played.png', 'default']]);
    expect(status.systems.length).toBe(status.config.folders.length);
    expect(status.systems.every(image => image.source === 'default' && image.thumbnail)).toBe(true);
    expect(status.maps.filter(map => map.source === 'default').map(map => map.key)).toEqual(['nes', 'snes', 'sony playstation 1']);
    expect(status.maps.find(map => map.key === 'game boy')).toMatchObject({ source: 'none', entries: 0 });
    expect(status.paks).toEqual([]);
  });

  it('imports releases; the newest becomes the default and an older one can be chosen', async () => {
    const demo = backend();
    await expect(demo.call('import_minui_kit', { folder: 'C:\\Elsewhere' })).rejects.toMatch('No MinUI-<version>-base');
    const { status, summary } = await importKit(demo);
    expect(status.release?.version).toBe('MinUI-20251127-1');
    expect(status.menu[0].source).toBe('folder');
    expect(summary?.skipped).toEqual(['Collection Working Ports.txt is empty.']);
    const next = await demo.call('import_minui_kit', { folder: 'C:\\Demo\\MinUI-next' });
    expect(next.status.releases.map(release => release.version)).toEqual(['MinUI-20251127-1', 'MinUI-20260301-1']);
    expect(next.status.release?.version).toBe('MinUI-20260301-1');
    const older = await demo.call('set_default_minui_release', { version: 'MinUI-20251127-1' });
    expect(older.status.release?.version).toBe('MinUI-20251127-1');
    await expect(demo.call('set_default_minui_release', { version: 'MinUI-1' })).rejects.toMatch('not in the kit');
  });

  it('uploads, saves and resets map.txt files', async () => {
    const demo = backend();
    await expect(demo.call('export_minui_map', { key: 'game boy', folder: 'C:\\Saved' })).rejects.toMatch('no map.txt');
    await expect(demo.call('set_minui_map', { key: 'game boy', path: 'C:\\x\\gb.png' })).rejects.toMatch('does not look like a map.txt');
    await expect(demo.call('set_minui_map', { key: 'nintendo 64', path: 'C:\\x\\map.txt' })).rejects.toMatch('not in the layout');
    const { status } = await demo.call('set_minui_map', { key: 'game boy', path: 'C:\\x\\Game Boy map.txt' });
    expect(status.maps.find(map => map.key === 'game boy')).toMatchObject({ source: 'custom', sourceName: 'Game Boy map.txt' });
    expect(await demo.call('export_minui_map', { key: 'game boy', folder: 'C:\\Saved' })).toBe('C:\\Saved\\Game Boy map.txt');
    await expect(demo.call('export_minui_map', { key: 'game boy', folder: 'C:\\Saved' })).rejects.toMatch('already exists');
    expect(await demo.call('export_minui_map', { key: 'nes', folder: 'C:\\Saved' })).toBe('C:\\Saved\\NES map.txt');
    const reset = await demo.call('reset_minui_map', { key: 'game boy' });
    expect(reset.status.maps.find(map => map.key === 'game boy')?.source).toBe('none');
    await expect(demo.call('reset_minui_map', { key: 'game boy' })).rejects.toMatch('already the default');
  });

  it('loads a new version of an added tool', async () => {
    const demo = backend();
    await demo.call('add_minui_pak', { platform: 'miyoomini', folder: 'C:\\x\\Retro Clock.pak' });
    await expect(demo.call('set_minui_pak', { platform: 'miyoomini', name: 'Retro Clock', folder: 'C:\\Downloads' })).rejects.toMatch('Retro Clock.pak folder');
    await expect(demo.call('set_minui_pak', { platform: 'miyoomini', name: 'Clock', folder: 'C:\\x\\Clock.pak' })).rejects.toMatch('not in the kit');
    const { status } = await demo.call('set_minui_pak', { platform: 'miyoomini', name: 'Retro Clock', folder: 'C:\\Downloads\\v2\\Retro Clock.pak' });
    expect(status.paks[0]).toMatchObject({ name: 'Retro Clock', bundled: false, source: 'custom', sourceName: 'Retro Clock.pak' });
  });

  it('adds other tools, installs them and removes them', async () => {
    const demo = backend();
    await importKit(demo);
    await expect(demo.call('add_minui_pak', { platform: 'miyoomini', folder: 'C:/x/Retro Clock' })).rejects.toMatch('.pak folder');
    await expect(demo.call('add_minui_pak', { platform: 'miyoomini', folder: 'C:/x/Clock.pak' })).rejects.toMatch('comes with MinUI');
    const { status, summary } = await demo.call('add_minui_pak', { platform: 'miyoomini', folder: 'C:/x/Retro Clock.pak' });
    expect(summary?.imported).toEqual(['Retro Clock']);
    expect(status.paks.map(pak => [pak.name, pak.bundled, pak.source])).toEqual([['Retro Clock', false, 'custom']]);
    await expect(demo.call('add_minui_pak', { platform: 'miyoomini', folder: 'C:/y/Retro Clock.pak' })).rejects.toMatch('already in the kit');
    const install = await demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { action: 'install', device: PLUS, keepTools: ['Retro Clock'] } });
    expect(install.rows.find(row => row.path === 'Tools/miyoomini/Retro Clock.pak')?.detail).toBe('Enabled');
    const removed = await demo.call('reset_minui_pak', { platform: 'miyoomini', name: 'Retro Clock' });
    expect(removed.status.paks).toEqual([]);
  });

  it('keeps chosen menu images to use again', async () => {
    const demo = backend();
    await demo.call('set_minui_image', { slot: 'menu/Collections.png', path: 'C:/x/first.png' });
    await demo.call('set_minui_image', { slot: 'menu/Recently Played.png', path: 'C:/x/second.png' });
    await demo.call('set_minui_image', { slot: 'menu/Collections.png', path: 'C:/y/first.png' });
    const { status } = await demo.call('set_minui_image', { slot: 'system/nes', path: 'C:/x/nes.png' });
    expect(status.savedImages.map(image => image.name)).toEqual(['second.png', 'first.png']);
    await demo.call('reset_minui_image', { slot: 'menu/Collections.png' });
    const used = await demo.call('use_saved_minui_image', { slot: 'menu/Collections.png', id: status.savedImages[0].id });
    expect(used.status.menu[0]).toMatchObject({ source: 'custom', sourceName: 'second.png' });
    await expect(demo.call('use_saved_minui_image', { slot: 'system/nes', id: status.savedImages[0].id })).rejects.toMatch('for the menu images');
    const removed = await demo.call('remove_saved_minui_image', { id: status.savedImages[0].id });
    expect(removed.status.savedImages.map(image => image.name)).toEqual(['first.png']);
    await expect(demo.call('remove_saved_minui_image', { id: status.savedImages[0].id })).rejects.toMatch('no longer in the kit');
  });

  it('refuses to open folders in the web demo', async () => {
    const demo = backend();
    await expect(demo.call('open_minui_export_folder')).rejects.toMatch('Save a map.txt copy first');
    await demo.call('export_minui_map', { key: 'nes', folder: 'C:/Saved' });
    await expect(demo.call('open_minui_export_folder')).rejects.toMatch('not available in the web demo');
  });

  it('adds, flips and removes boot logos for both devices', async () => {
    const demo = backend();
    const { status } = await demo.call('add_minui_boot_logos', { paths: ['C:\\x\\logo_star.png', 'C:\\x\\logo_photo.jpg', 'C:\\x\\notes.txt'] });
    expect(status.logos.map(logo => logo.name)).toEqual(['logo_star', 'logo_photo']);
    expect(status.logos.every(logo => logo.devices.length === 2 && logo.devices.every(device => device.issue === null))).toBe(true);
    expect(status.selectedLogoId).toBe(status.logos[0].id);
    await demo.call('select_minui_boot_logo', { id: status.logos[1].id });
    expect((await demo.call('minui_kit_status')).status.selectedLogoId).toBe(status.logos[1].id);
    await expect(demo.call('select_minui_boot_logo', { id: 'missing' })).rejects.toThrow();
    const flipped = await demo.call('flip_minui_boot_logo', { id: status.logos[0].id });
    expect(flipped.status.logos[0].flipped).toBe(true);
    expect(flipped.status.logos[0].thumbnail).not.toBe(status.logos[0].thumbnail);
    const removed = await demo.call('remove_minui_boot_logo', { id: status.logos[1].id });
    expect(removed.status.logos.length).toBe(1);
    expect(removed.status.selectedLogoId).toBeNull();
  });

  it('previews, applies and then keeps an install, tools, boot logo and shortcuts', async () => {
    const demo = backend();
    await expect(demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { action: 'install', device: PLUS } })).rejects.toMatch('Import your MinUI release');
    await importKit(demo);
    const install = await demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { action: 'install', device: PLUS } });
    expect(install.rows.find(row => row.path === 'MinUI.zip')?.kind).toBe('add');
    expect(install.rows.find(row => row.path === 'Tools/miyoomini/Files.pak.disabled')?.detail).toContain('Disabled');
    expect(install.rows.find(row => row.path === 'Tools/miyoomini/Clock.pak')?.detail).toBe('Enabled');
    expect(install.rows.find(row => row.path === 'Roms/06) NES (FC)/map.txt')?.kind).toBe('add');
    expect(install.rows.some(row => row.path === 'Roms/01) Game Boy (GB)/map.txt')).toBe(false);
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
    expect(logo.rows.find(row => row.path === 'Tools/miyoomini/Bootlogo.pak/launch.sh')?.kind).toBe('replace');
    await demo.call('apply_minui_plan', { planId: logo.planId, progress: () => {} });
    const logoAgain = await demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { action: 'bootLogo', device: PLUS, logoId: status.logos[0].id } });
    expect(logoAgain.rows.some(row => row.path.endsWith('launch.sh'))).toBe(false);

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

  it('uses the owner images, maps and tools on install and replaces card copies only after review', async () => {
    const demo = backend();
    await importKit(demo);
    const request = { device: PLUS };
    await expect(demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { ...request, action: 'customizations' } })).rejects.toMatch('Nothing to update');
    const run = async (action: 'install' | 'customizations') => {
      const plan = await demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { ...request, action } });
      await demo.call('apply_minui_plan', { planId: plan.planId, progress: () => undefined });
      return plan;
    };
    // A tool added before the install goes on the card, disabled as it is not in the tool list.
    await demo.call('add_minui_pak', { platform: 'miyoomini', folder: 'C:\\x\\Retro Clock.pak' });
    const install = await run('install');
    expect(install.rows.find(row => row.path === '.res/Collections.png')?.kind).toBe('add');
    expect(install.rows.find(row => row.path === 'Tools/miyoomini/Retro Clock.pak.disabled')?.kind).toBe('add');
    await expect(demo.call('set_minui_image', { slot: 'menu/Collections.png', path: 'C:\\x\\notes.txt' })).rejects.toMatch('PNG, JPEG or WebP');
    await expect(demo.call('set_minui_image', { slot: 'system/nintendo 64', path: 'C:\\x\\n64.png' })).rejects.toMatch('not one ROMnomicon places');
    const { status } = await demo.call('set_minui_image', { slot: 'menu/Collections.png', path: 'C:\\x\\mine.png' });
    expect(status.menu.find(image => image.slot === 'menu/Collections.png')).toMatchObject({ source: 'custom', sourceName: 'mine.png', flipped: false });
    await demo.call('set_minui_image', { slot: 'system/nes', path: 'C:\\x\\nes.png' });
    await demo.call('set_minui_map', { key: 'nes', path: 'C:\\x\\NES map.txt' });
    await demo.call('set_minui_pak', { platform: 'miyoomini', name: 'Retro Clock', folder: 'C:\\x\\Retro Clock 2.pak' });
    const replace = await run('customizations');
    expect(replace.rows).toEqual([
      { kind: 'replace', path: '.res/Collections.png', detail: 'Replaced with mine.png' },
      { kind: 'replace', path: 'Roms/.res/06) NES (FC).png', detail: 'Replaced with nes.png' },
      { kind: 'replace', path: 'Roms/06) NES (FC)/map.txt', detail: 'Replaced with NES map.txt' },
      { kind: 'replace', path: 'Tools/miyoomini/Retro Clock.pak.disabled', detail: 'Replaced with Retro Clock 2.pak' },
    ]);
    const again = await demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { ...request, action: 'customizations' } });
    expect([again.keeps, again.replaces]).toEqual([4, 0]);
    await demo.call('flip_minui_image', { slot: 'menu/Collections.png' });
    const afterFlip = await demo.call('preview_minui_plan', { cardId: MINI_PLUS, request: { ...request, action: 'customizations' } });
    expect(afterFlip.replaces).toBe(1);
    const cleared = await demo.call('reset_minui_image', { slot: 'menu/Collections.png' });
    expect(cleared.status.menu.find(image => image.slot === 'menu/Collections.png')?.source).toBe('folder');
    await expect(demo.call('reset_minui_image', { slot: 'menu/Collections.png' })).rejects.toMatch('already the default');
  });

  it('turns logo thumbnails into blob URLs, which the app content policy allows', async () => {
    const created: Blob[] = [];
    const original = URL.createObjectURL;
    URL.createObjectURL = (blob: Blob) => { created.push(blob); return `blob:test/${created.length}`; };
    try {
      expect(blobUrl('data:image/png;base64,iVBORw0KGgo=')).toBe('blob:test/1');
      expect(created[0].type).toBe('image/png');
      expect(created[0].size).toBe(8);
      expect(blobUrl('data:image/svg+xml,%3Csvg%2F%3E')).toBe('blob:test/2');
      expect(await created[1].text()).toBe('<svg/>');
      expect(blobUrl('data:text/html,<b>')).toBeNull();
      expect(blobUrl('data:image/png;base64,***')).toBeNull();
    } finally {
      URL.createObjectURL = original;
    }
  });
});
