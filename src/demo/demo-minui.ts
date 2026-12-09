/**
 * Simulated MinUI card setup for the web demo, mirroring `core::minui` and
 * `src-tauri/src/minui.rs`. The kit starts empty; importing the scenario's
 * fictional MinUI folder fills it with a release, collections and images, and a
 * registered virtual card can supply map.txt files. A preview keeps one plan
 * (the latest) bound to its card; applying it records what was "written" on the
 * virtual card, so a second preview shows those items as already present.
 * Nothing touches a real disk, and the seed comes back on reset.
 */
import layoutJson from '../../core/src/minui-layout.json';
import type {
  MinuiApplyProgress, MinuiApplyReport, MinuiBootLogo, MinuiConfig, MinuiDevice, MinuiKitStatus, MinuiKitUpdate, MinuiPlanRequest,
  MinuiPlanRow, MinuiPreview,
} from '../backend/minui';
import { nowIso, type DemoCard, type DemoState } from './demo-state';
import { stem } from '../ui-shared';

const VERSION = 'MinUI-20251127-1';
const STALE = 'This preview is out of date. Preview again before applying.';
const config = layoutJson as unknown as MinuiConfig;
const STOCK_TOOLS: Record<string, string[]> = {
  miyoomini: ['ADBD', 'Bootlogo', 'Clock', 'Files', 'IP', 'Input', 'Remove Loading', 'Toggle 560p'],
  my282: ['Bootlogo', 'Clock', 'Files', 'Input', 'Remove Loading', 'Reset Stick'],
};
const EMUS = ['GG.pak', 'MGBA.pak', 'NGPC.pak', 'PCE.pak', 'SMS.pak', 'SUPA.pak'];
const CORES: Record<string, string> = { GB: 'gambatte', GBC: 'gambatte', GBA: 'gpsp', MGBA: 'mgba' };
const COLLECTIONS = ['Marios.txt', 'Zeldas.txt'];

function fail(message: string): never {
  throw message;
}

/** A simple upright preview image for a fictional logo. */
function logoThumbnail(name: string, hue: number) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="200" height="150"><rect width="200" height="150" fill="hsl(${hue} 60% 22%)"/><circle cx="100" cy="66" r="34" fill="hsl(${hue} 80% 62%)"/><text x="100" y="134" font-family="sans-serif" font-size="16" fill="#fff" text-anchor="middle">${name}</text></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

interface DemoLogo { logo: MinuiBootLogo; hue: number; }
type Op = { kind: 'write'; path: string } | { kind: 'rename'; tool: string; enable: boolean } | { kind: 'logo'; logoId: string };
interface DemoPlan { cardId: string; device: MinuiDevice; ops: Op[]; preview: MinuiPreview; }
/** What the demo has "written" to one virtual card. */
interface CardState { paths: Set<string>; tools: Map<string, boolean>; logo: string | null; }

export class DemoMinui {
  private release = false;
  private assets = false;
  private cardImport: string | null = null;
  private logos: DemoLogo[] = [];
  private plan: DemoPlan | null = null;
  private readonly cards = new Map<string, CardState>();
  private applying = false;

  constructor(private readonly state: DemoState) {}

  reset() {
    this.release = false;
    this.assets = false;
    this.cardImport = null;
    this.logos = [];
    this.plan = null;
    this.cards.clear();
    this.applying = false;
  }

  status(): MinuiKitStatus {
    return {
      config,
      release: this.release ? { version: VERSION, source: 'C:\\Demo\\MinUI\\MinUI-20251127-1-base', importedAt: nowIso() } : null,
      assets: this.assets
        ? { source: 'C:\\Demo\\MinUI', importedAt: nowIso(), collections: COLLECTIONS, collectionImages: 2, genericImages: 72, menuImages: ['Collections.png'] }
        : null,
      card: this.cardImport
        ? { source: this.cardImport, importedAt: nowIso(), maps: ['nes'], systemImages: ['game boy'], paks: ['MinPoke (miyoomini)'], menuImages: ['Recently Played.png'] }
        : null,
      logos: this.logos.map(entry => entry.logo),
    };
  }

  private update(summary: MinuiKitUpdate['summary'] = null): MinuiKitUpdate {
    return { status: this.status(), summary };
  }

  kitStatus() {
    return this.update();
  }

  importKit(folder: string): MinuiKitUpdate {
    if (folder.replace(/[\\/]+$/, '').toLowerCase() !== 'c:\\demo\\minui') {
      fail('No MinUI-<version>-base folder was found. Unzip the MinUI base release into this folder first.');
    }
    this.release = true;
    this.assets = true;
    return this.update({
      imported: [`MinUI release ${VERSION}`, '2 collections, 2 collection images, 2 menu images, 72 generic system images'],
      skipped: ['Collection Working Ports.txt is empty.'],
    });
  }

  importFromCard(cardId: string): MinuiKitUpdate {
    const card = this.connected(cardId);
    if (!this.release) fail('Import the MinUI release first, so tools it does not include can be found.');
    this.cardImport = card.record?.name ?? 'SD card';
    return this.update({ imported: ['1 map.txt files, 1 system images, 1 menu images, 1 extra tools'], skipped: [] });
  }

  addLogos(paths: string[]): MinuiKitUpdate {
    if (!paths.length || paths.length > 50) fail('Choose between 1 and 50 images.');
    const imported: string[] = [];
    const skipped: string[] = [];
    for (const path of paths) {
      const name = stem(path.split(/[\\/]/).pop() ?? path);
      if (!/\.(png|jpe?g|webp)$/i.test(path)) {
        skipped.push(`${name}: Use a PNG, JPEG or WebP image.`);
        continue;
      }
      const hue = (this.logos.length * 67 + 280) % 360;
      const detailed = /photo/i.test(name);
      this.logos.push({
        hue,
        logo: {
          id: `demo-logo-${this.logos.length + 1}-${Date.now()}`, name, rotation: 0, thumbnail: logoThumbnail(name, hue),
          devices: config.devices.map(device => ({
            device: device.id,
            issue: detailed && device.bootLogo.gzipLimit
              ? `Too detailed for this device: the Bootlogo tool accepts at most ${device.bootLogo.gzipLimit} bytes compressed, and this image compresses to 412000. Use a simpler image with large areas of one color.`
              : null,
          })),
        },
      });
      imported.push(name);
    }
    return this.update({ imported, skipped });
  }

  rotateLogo(id: string): MinuiKitUpdate {
    const entry = this.logos.find(item => item.logo.id === id) ?? fail('That boot logo is no longer in the kit.');
    entry.logo.rotation = (entry.logo.rotation + 90) % 360;
    return this.update();
  }

  removeLogo(id: string): MinuiKitUpdate {
    const before = this.logos.length;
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
      found = { paths: new Set(), tools: new Map(), logo: null };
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
    const add = (path: string, detail: string | null = null) => {
      if (card.paths.has(path)) {
        rows.push({ kind: 'keep', path, detail: 'Already on the card' });
      } else {
        rows.push({ kind: 'add', path, detail });
        ops.push({ kind: 'write', path });
      }
    };
    let bytes = 0;
    switch (request.action) {
      case 'install': {
        if (!this.release) fail('Import your MinUI release into the kit first.');
        if (card.paths.has('MinUI.zip')) {
          rows.push({ kind: 'keep', path: '.system/version.txt', detail: `${VERSION} is installed` });
        } else {
          add('MinUI.zip', `MinUI unpacks ${VERSION} on first boot`);
          add(`${device.bootstrap}/`, `Boots MinUI on the ${device.label}`);
          bytes += 37_826_377;
        }
        add('Bios/');
        add('Saves/');
        for (const pak of EMUS) add(`Emus/${device.platform}/${pak}`);
        const toolNames = [...STOCK_TOOLS[device.platform] ?? [], ...(this.cardImport && device.platform === 'miyoomini' ? ['MinPoke'] : [])];
        for (const tool of toolNames) {
          const known = card.tools.get(tool);
          const enabled = known ?? keep.includes(tool);
          const path = `${tools}/${tool}.pak${enabled ? '' : '.disabled'}`;
          if (known !== undefined) {
            rows.push({ kind: 'keep', path, detail: enabled ? 'Already on the card' : 'Disabled on the card; stays disabled' });
          } else {
            rows.push({ kind: 'add', path, detail: enabled ? 'Enabled' : tool === 'Bootlogo' ? 'Disabled until you set a boot logo' : 'Disabled (not in your tool list)' });
            ops.push({ kind: 'rename', tool, enable: enabled });
          }
        }
        for (const folder of config.folders) add(`Roms/${folder}`);
        if (this.cardImport) add('Roms/06) NES (FC)/map.txt', 'Display names from your reference card');
        for (const folder of config.folders) add(`Roms/.res/${folder}.png`);
        if (this.assets) {
          for (const name of COLLECTIONS) {
            add(`Collections/${name}`);
            add(`Collections/.res/${name}.png`);
          }
          add('.res/Collections.png');
          add(`Tools/.res/${device.platform}.png`);
        }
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
        if (card.logo === logo.id) {
          rows.push({ kind: 'keep', path: target, detail: `${logo.name} is already in place` });
        } else {
          const replacing = card.logo !== null || device.bootLogo.format === 'bmp';
          rows.push({ kind: replacing ? 'replace' : 'add', path: target, detail: replacing ? `Replaced with ${logo.name}` : `${logo.name} boot logo` });
          ops.push({ kind: 'logo', logoId: logo.id });
          bytes += device.bootLogo.format === 'bmp' ? 1_228_872 : 49_000;
        }
        rows.push({ kind: 'note', path: `${tools}/Bootlogo.pak`, detail: 'On the device, open Tools > Bootlogo to flash the logo.' });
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
        if (!this.release) fail('Import your MinUI release into the kit first.');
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
        progress({ done: index, total: plan.ops.length, path: op.kind === 'write' ? op.path : op.kind === 'rename' ? op.tool : 'Bootlogo.pak' });
        await pause();
        this.connected(plan.cardId);
        if (op.kind === 'write') {
          card.paths.add(op.path);
          if (op.path.endsWith('/') || op.path.startsWith('Roms/') && !op.path.includes('.')) report.folders += 1;
          else report.files += 1;
        } else if (op.kind === 'rename') {
          const existed = card.tools.has(op.tool);
          card.tools.set(op.tool, op.enable);
          if (existed) report.renamed += 1;
          else report.files += 1;
        } else {
          if (card.logo !== null || plan.device.bootLogo.format === 'bmp') report.replaced += 1;
          else report.files += 1;
          card.logo = op.logoId;
        }
      }
      progress({ done: plan.ops.length, total: plan.ops.length, path: '' });
      return report;
    } finally {
      this.applying = false;
    }
  }
}
