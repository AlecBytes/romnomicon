/**
 * Simulated read-only save discovery for the web demo. Results are fictional,
 * built in memory from a virtual card's firmware and ROMs, and follow the
 * layouts in `core/src/save-rules.json`. Nothing is read from disk. Options that
 * would read real card contents (custom folders, RetroArch settings, ROM hash
 * checks) reject explicitly instead of returning a false success.
 */
import type {
  RomMatch, SaveDiscovery, SaveDiscoveryRequest, SaveFile, SaveKind, SaveLocationReport, SaveRuleSummary,
} from '../backend/save-discovery';
import type { DemoCard, DemoFile } from './demo-state';

/** A save file a simulated restore wrote to a virtual card, replacing or adding to the fictional base files. */
export interface DemoCardSave { file: SaveFile; sha256: string; }

export const DEMO_SAVE_CATALOG = '2026-12-01.1';
/** A fixed time so the simulated results never depend on the clock. */
const MODIFIED_MS = Date.UTC(2026, 10, 28, 19, 30);

function fail(message: string): never {
  throw message;
}

const fileName = (item: string) => item.slice(item.lastIndexOf('/') + 1);
const stemOf = (name: string) => (name.lastIndexOf('.') > 0 ? name.slice(0, name.lastIndexOf('.')) : name);

/** Rejects request options the browser cannot simulate honestly. */
export function checkDemoSaveRequest(request: SaveDiscoveryRequest) {
  if (request.custom.length) fail('Custom save folders read real card contents and are not simulated in the browser demo.');
  if (request.retroarch) fail('RetroArch settings files are not simulated in the browser demo.');
  if (request.verifyRoms) fail('ROM identity checks hash real files and are not simulated in the browser demo.');
}

function rule(id: string, label: string, firmware: SaveRuleSummary['firmware'], release: string, releaseVerified: boolean): SaveRuleSummary {
  return {
    id, label, firmware, catalogVersion: DEMO_SAVE_CATALOG, verifiedRelease: release, releaseVerified, cardVerified: false,
    sources: ['Simulated in the browser demo. The desktop app lists the upstream sources for each rule.'],
  };
}

function location(id: string, root: string, family: SaveLocationReport['family'], layout: SaveLocationReport['layout'], files: number,
  profile: string | null = null, subprofile: string | null = null): SaveLocationReport {
  return {
    id, source: 'rule', root, family, layout, profile, subprofile, state: files ? 'found' : 'missing', files, skipped: 0, message: null,
  };
}

function matched(romRoot: string, folder: string, file: DemoFile, method: RomMatch['method']): RomMatch {
  return {
    status: 'matched', method, confidence: method === 'fileName' ? 'medium' : 'low',
    candidates: [{ path: `${romRoot}/${folder}/${file.item}`, system: file.system }], identity: null,
    note: 'ROM identity was not checked.',
  };
}

const unmatched: RomMatch = { status: 'unmatched', method: null, confidence: 'none', candidates: [], identity: null, note: null };

function save(path: string, location: string, kind: SaveKind, name: string, group: string, rom: RomMatch, extra: Partial<SaveFile> = {}): SaveFile {
  return {
    path, location, source: 'rule', profile: null, subprofile: null, kind, slot: null, autoSlot: false, name, core: null, tag: null,
    romFolder: null, contentFolder: null, system: null, size: kind === 'state' ? 65_536 : 8_192, modifiedMs: MODIFIED_MS,
    group, primary: kind === 'save' || kind === 'state', rom, ...extra,
  };
}

function base(status: SaveDiscovery['status'], summary: SaveRuleSummary | null, warnings: string[]): SaveDiscovery {
  return {
    status, catalogVersion: DEMO_SAVE_CATALOG, rule: summary, locations: [], files: [], truncated: false,
    romInventory: { root: null, state: 'notScanned', roms: 0, verified: false, issues: [] }, warnings, issues: [],
  };
}

function onion(card: DemoCard, romRoot: string): SaveDiscovery {
  const games = card.files.filter(file => file.system === 'gb').slice(0, 3);
  const folder = card.folders['gb'] ?? 'GB';
  const profile = { profile: 'current', subprofile: 'main', core: 'Gambatte' };
  const files: SaveFile[] = [];
  games.forEach((game, index) => {
    const name = stemOf(fileName(game.item));
    const rom = matched(romRoot, folder, game, 'stem');
    const saves = 'Saves/CurrentProfile/saves/Gambatte';
    const states = 'Saves/CurrentProfile/states/Gambatte';
    files.push(save(`${saves}/${name}.srm`, 'onion:saves:current', 'save', name, `current|Save||Gambatte|${name}|-`, rom, profile));
    if (index === 0) {
      files.push(save(`${saves}/${name}.rtc`, 'onion:saves:current', 'rtc', name, `current|Save||Gambatte|${name}|-`, rom, profile));
      files.push(save(`${states}/${name}.state.auto`, 'onion:states:current', 'state', name, `current|State||Gambatte|${name}|auto`, rom,
        { ...profile, slot: 'auto', autoSlot: true }));
      files.push(save(`${states}/${name}.state1`, 'onion:states:current', 'state', name, `current|State||Gambatte|${name}|1`, rom,
        { ...profile, slot: '1' }));
    }
  });
  // Link's Awakening DX has only an auto-resume state on this card (it was played with save states).
  const resume = card.files.find(file => file.system === 'gbc' && file.item.startsWith('Legend of Zelda, The - Link\'s Awakening DX'));
  if (resume) {
    const name = stemOf(fileName(resume.item));
    const rom = matched(romRoot, card.folders['gbc'] ?? 'GBC', resume, 'stem');
    files.push(save(`Saves/CurrentProfile/states/Gambatte/${name}.state.auto`, 'onion:states:current', 'state', name,
      `current|State||Gambatte|${name}|auto`, rom, { ...profile, system: 'gbc', slot: 'auto', autoSlot: true }));
  }
  const homebrew = 'Pocket Garden (Demo Homebrew)';
  files.push(save(`Saves/CurrentProfile/saves/Gambatte/${homebrew}.srm`, 'onion:saves:current', 'save', homebrew,
    `current|Save||Gambatte|${homebrew}|-`, unmatched, profile));
  const result = base('scanned', rule('onion', 'OnionOS', 'onion', 'v4.3.1-1', card.record?.firmwareVersion?.startsWith('v4.3.1') ?? false), [
    'OnionOS layouts follow the upstream v4.3.1-1 sources and have not yet been checked on a mounted card.',
  ]);
  if (!result.rule!.releaseVerified) {
    result.warnings.unshift(`OnionOS save folders were checked against v4.3.1-1. This card reports ${card.record?.firmwareVersion ?? 'no version'}, so the layout is unverified for it.`);
  }
  const count = (prefix: string) => files.filter(file => file.location === prefix).length;
  result.locations = [
    location('onion:saves:current', 'Saves/CurrentProfile/saves', 'save', 'perCore', count('onion:saves:current'), 'current', 'main'),
    location('onion:states:current', 'Saves/CurrentProfile/states', 'state', 'perCore', count('onion:states:current'), 'current', 'main'),
    location('onion:saves:guest', 'Saves/GuestProfile/saves', 'save', 'perCore', 0, 'guest', 'inactive'),
    location('onion:legacy-saves', 'RetroArch/.retroarch/saves', 'save', 'perCore', 0, 'legacy'),
  ];
  result.files = files.sort((a, b) => a.path.localeCompare(b.path));
  result.romInventory = { root: romRoot, state: 'scanned', roms: card.files.length, verified: false, issues: [] };
  return result;
}

function minui(card: DemoCard, romRoot: string): SaveDiscovery {
  const games = card.files.filter(file => file.system === 'gba').slice(0, 2);
  const folder = card.folders['gba'] ?? 'Game Boy Advance (GBA)';
  const tag = /\(([A-Z0-9-]+)\)\s*$/.exec(folder)?.[1] ?? 'GBA';
  const files: SaveFile[] = [];
  games.forEach((game, index) => {
    const name = fileName(game.item);
    const rom = matched(romRoot, folder, game, 'fileName');
    const where = { tag, system: game.system };
    files.push(save(`Saves/${tag}/${name}.sav`, 'minui:saves', 'save', name, `-|Save|${tag}|-|${name}|-`, rom, where));
    if (index === 0) {
      const group = `-|State|${tag}|gpsp|${name}|0`;
      files.push(save(`.userdata/shared/${tag}-gpsp/${name}.st0`, 'minui:states', 'state', name, group, rom, { ...where, core: 'gpsp', slot: '0' }));
      files.push(save(`.userdata/shared/.minui/${tag}/${name}.0.bmp`, 'minui:state-previews', 'statePreview', name, group, rom, { ...where, slot: '0' }));
    }
  });
  const verified = card.record?.firmwareVersion?.startsWith('MinUI-20251127-') ?? false;
  const result = base('scanned', rule('minui', 'MinUI', 'minui', 'v20251127-1', verified), [
    'MinUI layouts follow the upstream v20251127-1 sources and have not yet been checked on a mounted card.',
  ]);
  if (!verified) {
    result.warnings.unshift(`MinUI save folders were checked against v20251127-1. This card reports ${card.record?.firmwareVersion ?? 'no version'}, so the layout is unverified for it.`);
  }
  const count = (id: string) => files.filter(file => file.location === id).length;
  result.locations = [
    location('minui:saves', 'Saves', 'save', 'perTag', count('minui:saves')),
    location('minui:states', '.userdata/shared', 'state', 'perTagCore', count('minui:states')),
    location('minui:state-previews', '.userdata/shared/.minui', 'state', 'perTag', count('minui:state-previews')),
  ];
  result.files = files.sort((a, b) => a.path.localeCompare(b.path));
  result.romInventory = { root: romRoot, state: 'scanned', roms: card.files.length, verified: false, issues: [] };
  return result;
}

/** Applies files a simulated restore wrote: replaced files take the restored size and time; added files appear. */
function withWrites(card: DemoCard, discovery: SaveDiscovery): SaveDiscovery {
  const writes = card.saveWrites;
  if (!writes?.size) return discovery;
  const files = discovery.files.filter(file => !writes.has(file.path.toLowerCase()));
  for (const write of writes.values()) files.push(structuredClone(write.file));
  files.sort((a, b) => a.path.localeCompare(b.path));
  const locations = discovery.locations.map(item => {
    const count = files.filter(file => file.location === item.id).length;
    return { ...item, files: count, state: count ? 'found' as const : item.state };
  });
  return { ...discovery, files, locations };
}

/** Fictional discovery for a connected, registered virtual card, including files restored to it. */
export function demoSaveDiscovery(card: DemoCard): SaveDiscovery {
  const record = card.record ?? fail('This card\'s ROMnomicon details are missing or unreadable, so its saves cannot be read.');
  const romRoot = record.romRoot || 'Roms';
  switch (record.firmware) {
    case 'onion': return withWrites(card, onion(card, romRoot));
    case 'minui': return withWrites(card, minui(card, romRoot));
    case 'generic':
      return base('needsConfiguration', rule('retroarch', 'RetroArch (generic)', 'generic', 'RetroArch v1.22.2', false), [
        'Generic RetroArch discovery needs the card-relative path of retroarch.cfg. Only the save and state directory settings and their sort options are read.',
      ]);
    case null: return base('unknownFirmware', null, []);
    default:
      return base('unsupported', null, ['No save layout is verified for this firmware yet. Custom save folders can still be read.']);
  }
}
