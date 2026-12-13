/**
 * Simulated MinUI card setup for the web demo, mirroring `core::minui` and
 * `src-tauri/src/minui.rs`. The kit starts with the app's built-in defaults
 * (system and menu images and three map.txt files) but no release;
 * importing the scenario's fictional MinUI folder adds a release, collections
 * and images, and a second fictional folder adds a newer release. The owner's
 * own images, map.txt files and tool copies override the defaults. A preview
 * keeps one plan (the latest) bound to its card; applying it records what was
 * "written" on the virtual card, so a second preview shows those items as
 * already present. Nothing touches a real disk, and the seed comes back on reset.
 */
import layoutJson from '../../core/src/minui-layout.json';
import type {
  MinuiApplyProgress, MinuiApplyReport, MinuiBootLogo, MinuiConfig, MinuiDevice, MinuiImageSlot, MinuiImageSlotId, MinuiKitStatus,
  MinuiKitUpdate, MinuiMap, MinuiMenuName, MinuiPak, MinuiPlanRequest, MinuiPlanRow, MinuiPreview, MinuiReleaseView,
} from '../backend/minui';
import { nowIso, type DemoCard, type DemoState } from './demo-state';
import { stem } from '../ui-shared';

/** Fictional release folders the demo's pickers answer with. */
const RELEASE_FOLDERS: Record<string, string> = {
  'c:\\demo\\minui': 'MinUI-20251127-1',
  'c:\\demo\\minui-next': 'MinUI-20260301-1',
};
const STALE = 'This preview is out of date. Preview again before applying.';
const NOTHING = 'Nothing to update: you have not chosen your own images, map.txt files or tools. Install MinUI already uses the defaults.';
const config = layoutJson as unknown as MinuiConfig;
const STOCK_TOOLS: Record<string, string[]> = {
  miyoomini: ['ADBD', 'Bootlogo', 'Clock', 'Files', 'IP', 'Input', 'Remove Loading', 'Toggle 560p'],
};
const EMUS = ['GG.pak', 'MGBA.pak', 'NGPC.pak', 'PCE.pak', 'SMS.pak', 'SUPA.pak'];
const CORES: Record<string, string> = { GB: 'gambatte', GBC: 'gambatte', GBA: 'gpsp', MGBA: 'mgba' };
const COLLECTIONS = ['Rallies.txt', 'Quests.txt'];
const MENU_IMAGES: MinuiMenuName[] = ['Collections.png', 'Recently Played.png'];
/** Built-in map.txt files: folder key → named ROMs. */
const BUNDLED_MAPS: Record<string, number> = { nes: 1, snes: 1, 'sony playstation 1': 1 };
/** Built-in tools the release does not include. */
const BUNDLED_PAKS: { platform: string; name: string }[] = [];
const STOCK_NAMES = new Set(Object.values({ miyoomini: ['ADBD', 'Bootlogo', 'Clock', 'Files', 'IP', 'Input', 'Remove Loading', 'Toggle 560p'] }).flat());

function fail(message: string): never {
  throw message;
}

/** A simple preview image for a fictional image, turned 180° when flipped. */
function logoThumbnail(name: string, hue: number, flipped = false) {
  const turn = flipped ? ' transform="rotate(180 100 75)"' : '';
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="200" height="150"><g${turn}><rect width="200" height="150" fill="hsl(${hue} 60% 22%)"/><circle cx="100" cy="66" r="34" fill="hsl(${hue} 80% 62%)"/><text x="100" y="134" font-family="sans-serif" font-size="16" fill="#fff" text-anchor="middle">${name}</text></g></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

/** A layout folder: its card name, display name and display key. */
interface LayoutFolder { folder: string; name: string; key: string; }
function layoutFolders(): LayoutFolder[] {
  return config.folders.map(folder => {
    const name = folder.replace(/^\d+\)\s*/, '').replace(/\s*\([^)]*\)\s*$/, '').trim();
    return { folder, name, key: name.toLowerCase() };
  });
}
const fileName = (path: string) => path.split(/[\\/]/).pop() ?? path;

/**
 * The layout folder for a system when a card's folders already follow the MinUI
 * layout (a sort-prefixed folder with a layout display name), as the desktop's
 * Compare suggests it. `namesOf` gives a system's lower-case names.
 */
export function layoutFolderFor(cardFolders: string[], system: string, namesOf: (system: string) => string[]): string | null {
  const layout = layoutFolders();
  const displayKey = (folder: string) => folder.replace(/^\d+\)\s*/, '').replace(/\s*\([^)]*\)\s*$/, '').trim().toLowerCase();
  const follows = cardFolders.some(folder => /^\d+\)/.test(folder.trim()) && layout.some(entry => entry.key === displayKey(folder)));
  if (!follows) return null;
  const names = namesOf(system);
  return layout.find(entry => names.includes(entry.key))?.folder ?? null;
}

interface DemoLogo { logo: MinuiBootLogo; hue: number; }
interface DemoImage { sourceName: string; flipped: boolean; hue: number; }
interface DemoFile { sourceName: string; addedAt: string; }
type Op = { kind: 'write'; path: string; version?: string } | { kind: 'rename'; tool: string; enable: boolean; pakKey?: string }
  | { kind: 'logo'; logoId: string } | { kind: 'place'; at: string; label: string; key: string } | { kind: 'patch'; at: string; label: string };
interface DemoPlan { cardId: string; device: MinuiDevice; ops: Op[]; preview: MinuiPreview; }
/** What the demo has "written" to one virtual card. */
interface CardState {
  paths: Set<string>; tools: Map<string, boolean>; logo: string | null; version: string | null;
  /** Customizable files (images, map.txt files, extra tools) → what was placed. */
  placed: Map<string, string>;
}

export class DemoMinui {
  private releases: MinuiReleaseView[] = [];
  private defaultRelease: string | null = null;
  private assets = false;
  private selectedLogoId: string | null = null;
  private logos: DemoLogo[] = [];
  private readonly images = new Map<MinuiImageSlotId, DemoImage>();
  /** Menu images chosen before, oldest first. */
  private saved: { id: string; image: DemoImage; addedAt: string }[] = [];
  private readonly maps = new Map<string, DemoFile & { entries: number }>();
  private readonly paks = new Map<string, DemoFile>();
  private readonly exported = new Set<string>();
  /** Tools the owner added, in the order added. */
  private added: { platform: string; name: string }[] = [];
  private plan: DemoPlan | null = null;
  private readonly cards = new Map<string, CardState>();
  private applying = false;

  constructor(private readonly state: DemoState) {}

  reset() {
    this.releases = [];
    this.defaultRelease = null;
    this.assets = false;
    this.selectedLogoId = null;
    this.logos = [];
    this.images.clear();
    this.saved = [];
    this.maps.clear();
    this.paks.clear();
    this.exported.clear();
    this.added = [];
    this.plan = null;
    this.cards.clear();
    this.applying = false;
  }

  /** The release card setup uses: the default one, else the newest import. */
  private release(): MinuiReleaseView | null {
    return this.releases.find(release => release.version === this.defaultRelease) ?? this.releases.at(-1) ?? null;
  }

  status(): MinuiKitStatus {
    const folders = layoutFolders();
    return {
      config,
      release: this.release(),
      releases: [...this.releases],
      assets: this.assets
        ? { source: 'C:\\Demo\\MinUI', importedAt: nowIso(), collections: COLLECTIONS, collectionImages: 2, genericImages: 72, menuImages: ['Collections.png'] }
        : null,
      selectedLogoId: this.selectedLogoId,
      logos: this.logos.map(entry => entry.logo),
      menu: MENU_IMAGES.map(name => this.slotView(`menu/${name}`, name, this.assets && name === 'Collections.png' ? 'folder' : 'default')),
      savedImages: [...this.saved].reverse().map(entry => ({
        id: entry.id, name: entry.image.sourceName, addedAt: entry.addedAt, thumbnail: logoThumbnail(stem(entry.image.sourceName), entry.image.hue),
      })),
      systems: folders.map(folder => this.slotView(`system/${folder.key}`, folder.name, 'default')),
      maps: folders.map(folder => this.mapView(folder)),
      paks: this.extraPaks().map(({ platform, name }): MinuiPak => {
        const custom = this.paks.get(`${platform}/${name}`);
        const bundled = BUNDLED_PAKS.some(pak => pak.platform === platform && pak.name === name);
        return { platform, name, bundled, source: custom ? 'custom' : 'default', sourceName: custom?.sourceName ?? null, addedAt: custom?.addedAt ?? null };
      }),
    };
  }

  /** Built-in tools and the ones the owner added, sorted by name like the kit. */
  private extraPaks() {
    return [...BUNDLED_PAKS, ...this.added].sort((a, b) => a.name.localeCompare(b.name));
  }

  private slotView(slot: MinuiImageSlotId, name: string, fallback: MinuiImageSlot['source']): MinuiImageSlot {
    const custom = this.images.get(slot);
    const hue = [...slot].reduce((sum, char) => sum + char.charCodeAt(0), 0) % 360;
    return {
      slot, name, source: custom ? 'custom' : fallback, sourceName: custom?.sourceName ?? null, flipped: custom?.flipped ?? false,
      thumbnail: custom ? logoThumbnail(stem(custom.sourceName), custom.hue, custom.flipped) : logoThumbnail(stem(name), hue),
    };
  }

  private mapView(folder: LayoutFolder): MinuiMap {
    const custom = this.maps.get(folder.key);
    const bundled = BUNDLED_MAPS[folder.key];
    return {
      key: folder.key, folder: folder.folder, name: folder.name,
      source: custom ? 'custom' : bundled ? 'default' : 'none',
      sourceName: custom?.sourceName ?? null,
      entries: custom?.entries ?? bundled ?? 0,
    };
  }

  /** What the card would hold for an image slot on a device. */
  private imageKey(slot: MinuiImageSlotId, device: MinuiDevice) {
    const custom = this.images.get(slot);
    return custom ? `custom:${custom.sourceName}:${custom.flipped}@${device.id}` : `default:${slot}`;
  }

  private mapKey(key: string): string | null {
    const custom = this.maps.get(key);
    return custom ? `custom:${custom.sourceName}:${custom.addedAt}` : BUNDLED_MAPS[key] ? 'default' : null;
  }

  private pakKey(platform: string, name: string) {
    const custom = this.paks.get(`${platform}/${name}`);
    return custom ? `custom:${custom.sourceName}:${custom.addedAt}` : 'default';
  }

  private update(summary: MinuiKitUpdate['summary'] = null): MinuiKitUpdate {
    return { status: this.status(), summary };
  }

  kitStatus() {
    return this.update();
  }

  importKit(folder: string): MinuiKitUpdate {
    const version = RELEASE_FOLDERS[folder.replace(/[\\/]+$/, '').toLowerCase()]
      ?? fail('No MinUI-<version>-base folder was found. Unzip the MinUI base release into this folder first.');
    this.releases = this.releases.filter(release => release.version !== version);
    this.releases.push({ version, source: `${folder}\\${version}-base`, importedAt: nowIso() });
    this.defaultRelease = version;
    this.assets = true;
    return this.update({
      imported: [`MinUI release ${version}`, '2 collections, 2 collection images, 2 menu images, 72 generic system images'],
      skipped: ['Collection Working Ports.txt is empty.'],
    });
  }

  setDefaultRelease(version: string): MinuiKitUpdate {
    if (!this.releases.some(release => release.version === version)) fail('That MinUI release is not in the kit.');
    this.defaultRelease = version;
    return this.update();
  }

  private checkSlot(slot: MinuiImageSlotId) {
    const [part, rest] = [slot.slice(0, slot.indexOf('/')), slot.slice(slot.indexOf('/') + 1)];
    const valid = part === 'menu' ? MENU_IMAGES.includes(rest as MinuiMenuName) : part === 'system' && layoutFolders().some(folder => folder.key === rest);
    if (!valid) fail('That image is not one ROMnomicon places on a card.');
  }

  setImage(slot: MinuiImageSlotId, path: string): MinuiKitUpdate {
    this.checkSlot(slot);
    if (!/\.(png|jpe?g|webp)$/i.test(path)) fail('Use a PNG, JPEG or WebP image.');
    const image = { sourceName: fileName(path), flipped: false, hue: (this.images.size * 71 + 140) % 360 };
    this.images.set(slot, image);
    // The demo has no file contents, so the same file name stands for the same image.
    if (slot.startsWith('menu/') && !this.saved.some(entry => entry.image.sourceName === image.sourceName)) {
      this.saved.push({ id: `demo-saved-${this.saved.length + 1}-${Date.now()}`, image: { ...image }, addedAt: nowIso() });
    }
    return this.update();
  }

  useSavedImage(slot: MinuiImageSlotId, id: string): MinuiKitUpdate {
    this.checkSlot(slot);
    if (!slot.startsWith('menu/')) fail('Saved images are for the menu images.');
    const entry = this.saved.find(item => item.id === id) ?? fail('That saved image is no longer in the kit.');
    this.images.set(slot, { ...entry.image, flipped: false });
    return this.update();
  }

  removeSavedImage(id: string): MinuiKitUpdate {
    const before = this.saved.length;
    this.saved = this.saved.filter(item => item.id !== id);
    if (this.saved.length === before) fail('That saved image is no longer in the kit.');
    return this.update();
  }

  flipImage(slot: MinuiImageSlotId): MinuiKitUpdate {
    this.checkSlot(slot);
    const image = this.images.get(slot) ?? fail('Choose an image for it first.');
    image.flipped = !image.flipped;
    return this.update();
  }

  resetImage(slot: MinuiImageSlotId): MinuiKitUpdate {
    this.checkSlot(slot);
    if (!this.images.delete(slot)) fail('That image is already the default.');
    return this.update();
  }

  private layoutFolder(key: string) {
    return layoutFolders().find(folder => folder.key === key) ?? fail('That ROM folder is not in the layout.');
  }

  setMap(key: string, path: string): MinuiKitUpdate {
    this.layoutFolder(key);
    if (!/\.txt$/i.test(path)) fail('This does not look like a map.txt file: each line is a ROM file name, a tab, then the name to show.');
    this.maps.set(key, { sourceName: fileName(path), addedAt: nowIso(), entries: 18 });
    return this.update();
  }

  resetMap(key: string): MinuiKitUpdate {
    this.layoutFolder(key);
    if (!this.maps.delete(key)) fail('That map.txt is already the default.');
    return this.update();
  }

  exportMap(key: string, folder: string): string {
    const layout = this.layoutFolder(key);
    if (!this.mapKey(key)) fail('This folder has no map.txt yet.');
    const target = `${folder.replace(/[\\/]+$/, '')}\\${layout.name} map.txt`;
    if (this.exported.has(target.toLowerCase())) fail(`${target} already exists. Choose another folder or remove it first.`);
    this.exported.add(target.toLowerCase());
    return target;
  }

  setPak(platform: string, name: string, folder: string): MinuiKitUpdate {
    if (!config.devices.some(device => device.platform === platform)) fail('Choose a supported MinUI platform.');
    if (!this.extraPaks().some(pak => pak.platform === platform && pak.name === name)) fail('That tool is not in the kit.');
    if (!/\.pak$/i.test(folder.replace(/[\\/]+$/, ''))) fail(`Choose the ${name}.pak folder: it must contain launch.sh.`);
    this.paks.set(`${platform}/${name}`, { sourceName: fileName(folder.replace(/[\\/]+$/, '')), addedAt: nowIso() });
    return this.update();
  }

  addPak(platform: string, folder: string): MinuiKitUpdate {
    if (!config.devices.some(device => device.platform === platform)) fail('Choose a supported MinUI platform.');
    const folderName = fileName(folder.replace(/[\\/]+$/, ''));
    const name = /^(.+)\.pak$/.exec(folderName)?.[1] ?? fail("Choose the tool's .pak folder.");
    if (STOCK_NAMES.has(name)) fail(`${name} comes with MinUI; Install MinUI already puts it on cards.`);
    if (this.extraPaks().some(pak => pak.platform === platform && pak.name === name)) fail(`${name} is already in the kit. Use Load new version… to replace it.`);
    this.added.push({ platform, name });
    this.paks.set(`${platform}/${name}`, { sourceName: folderName, addedAt: nowIso() });
    return this.update({ imported: [name], skipped: [] });
  }

  resetPak(platform: string, name: string): MinuiKitUpdate {
    if (!this.paks.delete(`${platform}/${name}`)) fail('That tool is already the bundled copy.');
    this.added = this.added.filter(pak => !(pak.platform === platform && pak.name === name));
    return this.update();
  }

  openExportFolder(): never {
    if (!this.exported.size) fail('Save a map.txt copy first.');
    fail('Opening folders in File Explorer is not available in the web demo.');
  }

  selectLogo(id: string): MinuiKitUpdate {
    if (!this.logos.some(item => item.logo.id === id)) fail('That boot logo is no longer in the kit.');
    this.selectedLogoId = id;
    return this.update();
  }

  flipLogo(id: string): MinuiKitUpdate {
    const entry = this.logos.find(item => item.logo.id === id) ?? fail('That boot logo is no longer in the kit.');
    entry.logo.flipped = !entry.logo.flipped;
    entry.logo.thumbnail = logoThumbnail(entry.logo.name, entry.hue, entry.logo.flipped);
    return this.update();
  }

  addLogos(paths: string[]): MinuiKitUpdate {
    if (!paths.length || paths.length > 50) fail('Choose between 1 and 50 images.');
    const imported: string[] = [];
    const skipped: string[] = [];
    for (const path of paths) {
      const name = stem(fileName(path));
      if (!/\.(png|jpe?g|webp)$/i.test(path)) {
        skipped.push(`${name}: Use a PNG, JPEG or WebP image.`);
        continue;
      }
      const hue = (this.logos.length * 67 + 280) % 360;
      this.logos.push({
        hue,
        logo: {
          id: `demo-logo-${this.logos.length + 1}-${Date.now()}`, name, flipped: false, thumbnail: logoThumbnail(name, hue),
          devices: config.devices.map(device => ({ device: device.id, issue: null })),
        },
      });
      this.selectedLogoId ??= this.logos.at(-1)!.logo.id;
      imported.push(name);
    }
    return this.update({ imported, skipped });
  }

  removeLogo(id: string): MinuiKitUpdate {
    const before = this.logos.length;
    if (this.selectedLogoId === id) this.selectedLogoId = null;
    this.logos = this.logos.filter(item => item.logo.id !== id);
    if (this.logos.length === before) fail('That boot logo is no longer in the kit.');
    return this.update();
  }

  private connected(cardId: string): DemoCard {
    const card = this.state.cardById(cardId);
    if (!card?.registered) fail('Register this card on this PC first.');
    if (!card.mounted || !card.volume) fail('This card is not connected. Insert it and refresh the card list.');
    return card;
  }

  private cardState(cardId: string): CardState {
    let found = this.cards.get(cardId);
    if (!found) {
      found = { paths: new Set(), tools: new Map(), logo: null, version: null, placed: new Map() };
      this.cards.set(cardId, found);
    }
    return found;
  }

  preview(cardId: string, request: MinuiPlanRequest): MinuiPreview {
    this.connected(cardId);
    const device = config.devices.find(item => item.id === request.device) ?? fail('Choose a supported MinUI device.');
    const card = this.cardState(cardId);
    const keep = request.keepTools ?? config.keepTools;
    const rows: MinuiPlanRow[] = [];
    const ops: Op[] = [];
    const tools = `Tools/${device.platform}`;
    let bytes = 0;
    const add = (path: string, detail: string | null = null) => {
      if (card.paths.has(path)) {
        rows.push({ kind: 'keep', path, detail: 'Already on the card' });
      } else {
        rows.push({ kind: 'add', path, detail });
        ops.push({ kind: 'write', path });
      }
    };
    /** Install adds a customizable file only where the card has none. */
    const addOnce = (path: string, key: string, detail: string | null = null) => {
      if (card.placed.has(path)) {
        rows.push({ kind: 'keep', path, detail: 'Already on the card' });
      } else {
        rows.push({ kind: 'add', path, detail });
        ops.push({ kind: 'place', at: path, label: path, key });
      }
    };
    /** Customizations add, keep or (after review) replace a file. */
    const place = (at: string, label: string, key: string, sourceName: string) => {
      const current = card.placed.get(at);
      if (current === key) {
        rows.push({ kind: 'keep', path: label, detail: `${sourceName} is already in place` });
        return;
      }
      rows.push(current ? { kind: 'replace', path: label, detail: `Replaced with ${sourceName}` } : { kind: 'add', path: label, detail: `From ${sourceName}` });
      ops.push({ kind: 'place', at, label, key });
      bytes += 120_000;
    };
    const folders = layoutFolders();
    switch (request.action) {
      case 'install': {
        const release = this.release()?.version ?? fail('Import your MinUI release into the kit first.');
        if (card.version === release) {
          rows.push({ kind: 'keep', path: '.system/version.txt', detail: `${release} is installed` });
        } else if (card.version) {
          rows.push({ kind: 'add', path: 'MinUI.zip', detail: `Updates ${card.version} to ${release} on next boot` });
          ops.push({ kind: 'write', path: 'MinUI.zip', version: release });
          bytes += 37_826_377;
        } else {
          rows.push({ kind: 'add', path: 'MinUI.zip', detail: `MinUI unpacks ${release} on first boot` });
          ops.push({ kind: 'write', path: 'MinUI.zip', version: release });
          add(`${device.bootstrap}/`, `Boots MinUI on the ${device.label}`);
          bytes += 37_826_377;
        }
        add('Bios/');
        add('Saves/');
        for (const pak of EMUS) add(`Emus/${device.platform}/${pak}`);
        const extras = this.extraPaks().filter(pak => pak.platform === device.platform).map(pak => pak.name);
        for (const tool of [...STOCK_TOOLS[device.platform] ?? [], ...extras]) {
          const known = card.tools.get(tool);
          const enabled = known ?? keep.includes(tool);
          const path = `${tools}/${tool}.pak${enabled ? '' : '.disabled'}`;
          if (known !== undefined) {
            rows.push({ kind: 'keep', path, detail: enabled ? 'Already on the card' : 'Disabled on the card; stays disabled' });
          } else {
            rows.push({ kind: 'add', path, detail: enabled ? 'Enabled' : tool === 'Bootlogo' ? 'Disabled until you set a boot logo' : 'Disabled (not in your tool list)' });
            ops.push({ kind: 'rename', tool, enable: enabled, pakKey: extras.includes(tool) ? this.pakKey(device.platform, tool) : undefined });
          }
        }
        for (const folder of folders) add(`Roms/${folder.folder}`);
        for (const folder of folders) {
          const key = this.mapKey(folder.key);
          if (key) addOnce(`Roms/${folder.folder}/map.txt`, key, this.maps.has(folder.key) ? 'Your map.txt: display names for this folder' : 'Display names for this folder');
        }
        for (const folder of folders) addOnce(`Roms/.res/${folder.folder}.png`, this.imageKey(`system/${folder.key}`, device));
        if (this.assets) {
          for (const name of COLLECTIONS) {
            add(`Collections/${name}`);
            add(`Collections/.res/${name}.png`);
          }
          add(`Tools/.res/${device.platform}.png`);
        }
        for (const name of MENU_IMAGES) addOnce(`.res/${name}`, this.imageKey(`menu/${name}`, device));
        for (const flag of device.flags) add(flag, 'Turns on the clock chip (MinUI README)');
        bytes += ops.length * 48_000;
        break;
      }
      case 'bootLogo': {
        const logo = this.logos.find(item => item.logo.id === request.logoId)?.logo ?? fail('Choose a boot logo from the kit.');
        const issue = logo.devices.find(item => item.device === device.id)?.issue;
        if (issue) fail(`${logo.name} cannot be used on the ${device.label}: ${issue}`);
        const state = card.tools.get('Bootlogo');
        if (state === undefined) fail('The Bootlogo tool is not on this card. Install MinUI on it first.');
        if (!state) {
          rows.push({ kind: 'rename', path: `${tools}/Bootlogo.pak.disabled → Bootlogo.pak`, detail: 'Enabled so you can run it on the device; it disables itself after flashing' });
          ops.push({ kind: 'rename', tool: 'Bootlogo', enable: true });
        }
        const target = `${tools}/Bootlogo.pak/${device.bootLogo.file}`;
        // Both devices share the pak, so the card remembers which device's size it holds.
        if (card.logo === `${logo.id}@${device.id}`) {
          rows.push({ kind: 'keep', path: target, detail: `${logo.name} is already in place` });
        } else {
          const replacing = card.logo !== null;
          rows.push({ kind: replacing ? 'replace' : 'add', path: target, detail: replacing ? `Replaced with ${logo.name}` : `${logo.name} boot logo` });
          ops.push({ kind: 'logo', logoId: logo.id });
          bytes += 49_000;
        }
        // The stock pak refuses current Miyoo firmware; its version check is commented out once.
        if (!card.placed.has('script:Bootlogo')) {
          rows.push({ kind: 'replace', path: `${tools}/Bootlogo.pak/launch.sh`, detail: 'Firmware version check commented out so the tool runs on current Miyoo firmware' });
          ops.push({ kind: 'patch', at: 'script:Bootlogo', label: 'Bootlogo.pak/launch.sh' });
          bytes += 600;
        }
        rows.push({ kind: 'note', path: `${tools}/Bootlogo.pak`, detail: 'On the device, open Tools > Bootlogo to flash the logo.' });
        break;
      }
      case 'customizations': {
        let any = false;
        for (const name of MENU_IMAGES) {
          const custom = this.images.get(`menu/${name}`);
          if (!custom) continue;
          any = true;
          place(`.res/${name}`, `.res/${name}`, this.imageKey(`menu/${name}`, device), custom.sourceName);
        }
        for (const folder of folders) {
          const image = this.images.get(`system/${folder.key}`);
          const map = this.maps.get(folder.key);
          if (!image && !map) continue;
          any = true;
          if (!card.paths.has(`Roms/${folder.folder}`)) {
            rows.push({ kind: 'note', path: `Roms/${folder.folder}`, detail: 'Not on this card; Install MinUI creates it' });
            continue;
          }
          if (image) {
            const path = `Roms/.res/${folder.folder}.png`;
            place(path, path, this.imageKey(`system/${folder.key}`, device), image.sourceName);
          }
          if (map) {
            const path = `Roms/${folder.folder}/map.txt`;
            place(path, path, this.mapKey(folder.key)!, map.sourceName);
          }
        }
        for (const pak of this.extraPaks().filter(item => item.platform === device.platform)) {
          const custom = this.paks.get(`${pak.platform}/${pak.name}`);
          if (!custom) continue;
          any = true;
          const enabled = card.tools.get(pak.name) !== false;
          if (!card.tools.has(pak.name)) ops.push({ kind: 'rename', tool: pak.name, enable: true });
          place(`pak:${pak.name}`, `${tools}/${pak.name}.pak${enabled ? '' : '.disabled'}`, this.pakKey(pak.platform, pak.name), custom.sourceName);
        }
        if (!any) fail(NOTHING);
        break;
      }
      case 'tools': {
        if (!card.tools.size) fail('This card has no MinUI tools folder for this device. Install MinUI on it first.');
        for (const [tool, enabled] of [...card.tools].sort(([a], [b]) => a.localeCompare(b))) {
          const path = `${tools}/${tool}.pak${enabled ? '' : '.disabled'}`;
          if (tool === 'Bootlogo') {
            rows.push({ kind: 'note', path, detail: 'Left as it is; Set boot logo enables it and it disables itself after flashing' });
            continue;
          }
          const wanted = keep.includes(tool);
          if (wanted !== enabled) {
            rows.push({ kind: 'rename', path: `${path} → ${tool}.pak${wanted ? '' : '.disabled'}`, detail: wanted ? 'Enable' : 'Disable' });
            ops.push({ kind: 'rename', tool, enable: wanted });
          } else {
            rows.push({ kind: 'keep', path, detail: wanted ? 'Enabled' : 'Disabled' });
          }
        }
        for (const tool of keep.filter(name => !card.tools.has(name))) {
          rows.push({ kind: 'note', path: `${tools}/${tool}.pak`, detail: 'Not on this card' });
        }
        break;
      }
      case 'shortcuts': {
        if (!this.release()) fail('Import your MinUI release into the kit first.');
        const summary = config.shortcuts.binds.map(bind => `${bind.name} = ${bind.button}`).join(', ');
        for (const tag of config.shortcuts.tags) {
          const path = `.userdata/${device.platform}/${tag}-${CORES[tag]}/minarch.cfg`;
          if (card.paths.has(path)) {
            rows.push({ kind: 'keep', path, detail: `Already set: ${summary}` });
          } else {
            rows.push({ kind: 'add', path, detail: summary });
            ops.push({ kind: 'write', path });
            bytes += 36;
          }
        }
        break;
      }
    }
    const count = (kind: MinuiPlanRow['kind']) => rows.filter(row => row.kind === kind).length;
    const preview: MinuiPreview = {
      planId: `demo-minui-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`, action: request.action, device: device.id, rows,
      adds: count('add'), replaces: count('replace'), renames: count('rename'), keeps: count('keep'), bytes,
    };
    this.plan = { cardId, device, ops, preview };
    return preview;
  }

  async apply(planId: string, progress: (update: MinuiApplyProgress) => void, pause: () => Promise<void>): Promise<MinuiApplyReport> {
    if (this.applying) fail('MinUI setup is already running.');
    const plan = this.plan;
    if (!plan || plan.preview.planId !== planId) fail(STALE);
    this.plan = null;
    this.applying = true;
    try {
      this.connected(plan.cardId);
      const card = this.cardState(plan.cardId);
      const report: MinuiApplyReport = { folders: 0, files: 0, replaced: 0, renamed: 0 };
      for (const [index, op] of plan.ops.entries()) {
        const label = op.kind === 'write' ? op.path : op.kind === 'rename' ? op.tool : op.kind === 'place' || op.kind === 'patch' ? op.label : 'Bootlogo.pak';
        progress({ done: index, total: plan.ops.length, path: label });
        await pause();
        this.connected(plan.cardId);
        if (op.kind === 'write') {
          card.paths.add(op.path);
          if (op.version) card.version = op.version;
          if (op.path.endsWith('/') || op.path.startsWith('Roms/') && !op.path.includes('.')) report.folders += 1;
          else report.files += 1;
        } else if (op.kind === 'rename') {
          const existed = card.tools.has(op.tool);
          card.tools.set(op.tool, op.enable);
          if (op.pakKey) card.placed.set(`pak:${op.tool}`, op.pakKey);
          if (existed) report.renamed += 1;
          else report.files += 1;
        } else if (op.kind === 'patch') {
          card.placed.set(op.at, 'patched');
          report.replaced += 1;
        } else if (op.kind === 'place') {
          if (card.placed.has(op.at)) report.replaced += 1;
          else report.files += 1;
          card.placed.set(op.at, op.key);
        } else {
          if (card.logo !== null) report.replaced += 1;
          else report.files += 1;
          card.logo = `${op.logoId}@${plan.device.id}`;
        }
      }
      progress({ done: plan.ops.length, total: plan.ops.length, path: '' });
      return report;
    } finally {
      this.applying = false;
    }
  }
}
