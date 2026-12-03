/**
 * Synthetic save history for the web demo, so the Saves page has something to
 * show right after a reset. Every name, card ID, hash and time is fictional;
 * "hashes" come from `fakeHash`. Sessions are built in order like real backups,
 * so outcomes, reused blobs and previous-session links follow the same rules as
 * `DemoSaveBackups.run`.
 *
 * - Alex: Pokemon Gold on a forgotten Miyoo Mini card (four versions, one
 *   returning to earlier contents, with a clock companion) and, separately, on
 *   the disconnected Retroid card; a partial session with a failed file; a save
 *   now missing from the Retroid card.
 * - Riley: an independent Pokemon Gold history on a forgotten TrimUI card, a
 *   state with a preview companion and an unmatched (patched) Mario Kart save.
 * - Grandpa Lou (archived): Retroid history, including an interrupted session.
 * - Sam: no history.
 *
 * Restore scenarios right after a reset: Alex's Link's Awakening DX save restores to the connected Miyoo Mini Plus
 * card (same verified ROM, same OnionOS save format); Alex's Donkey Kong save is a different revision from the one on
 * that card (blocked); his Pokemon Gold auto-resume state cannot move between cards (blocked). One earlier restore
 * to the Retroid card never recorded a result, so it reads as incomplete.
 */
import type { CardSlot, Firmware } from '../cards-shared';
import type { RomIdentity, RomMatch, SaveKind } from '../backend/save-discovery';
import type { EntryOutcome, SaveBackupSession, SessionCounts, SessionEntry, SessionRule, SourceCard } from '../backend/save-backup';
import type { SaveRestoreSummary } from '../backend/save-restore';
import { fakeHash, lineage, type DemoGamerSaves } from './demo-save-backups';
import { DEMO_SAVE_CATALOG } from './demo-saves';
import type { DemoEntry } from './demo-state';

export const SEED_GAMERS = {
  alex: '3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c01',
  riley: '3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c02',
  lou: '3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c04',
} as const;

/** Card IDs that appear only in save history: these cards are not in the demo's card registry. */
export const FORGOTTEN_CARDS = {
  oldMiyoo: '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b0a',
  trimui: '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b0b',
} as const;
export const RETROID_CARD = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b04';

function card(cardId: string, name: string, device: string, firmware: Firmware, firmwareVersion: string | null, slot: CardSlot): SourceCard {
  return { cardId, name, device, firmware, firmwareVersion, slot };
}

const cards = {
  oldMiyoo: card(FORGOTTEN_CARDS.oldMiyoo, 'Miyoo Mini - Hand-me-down', 'Miyoo Mini', 'onion', '4.2.3', 'single'),
  trimui: card(FORGOTTEN_CARDS.trimui, 'TrimUI Brick - Loaner', 'TrimUI Brick', 'minui', 'MinUI-20251127-1', 'sd1'),
  retroid: card(RETROID_CARD, 'Retroid Pocket - Archive', 'Retroid Pocket 5', 'generic', null, 'single'),
};

function rule(id: string, label: string, verifiedRelease: string, releaseVerified: boolean): SessionRule {
  return { id, label, verifiedRelease, releaseVerified, cardVerified: false };
}
const rules = {
  onion: rule('onion', 'OnionOS', 'v4.3.1-1', false),
  minui: rule('minui', 'MinUI', 'v20251127-1', true),
  retroarch: rule('retroarch', 'RetroArch (generic)', 'RetroArch v1.22.2', false),
};

/** One file of a seeded session. `content` names its fictional contents; null means not captured. */
interface SeedFile {
  path: string; location: string; kind: SaveKind; name: string; group: string; primary: boolean; system: string;
  size: number; modifiedMs: number | null; content: string | null;
  /** Library path (`system/file`) of a verified ROM, or a candidate path for an unverified match. */
  rom?: string; verified?: boolean;
  /** A synthetic verified identity for a ROM that is not in the demo library. */
  identity?: { referenceName: string; sha1: string };
  profile?: string | null; subprofile?: string | null; slot?: string | null; autoSlot?: boolean; core?: string | null; tag?: string | null;
  outcome?: Extract<EntryOutcome, 'failed' | 'missing' | 'notCopied'>; message?: string;
}

interface SeedSession {
  id: string; gamerId: string; gamerSource: 'assigned' | 'override'; card: SourceCard; rule: SessionRule; finishedMs: number;
  interruption?: string; warnings?: string[]; files: SeedFile[];
}

const at = (month: number, day: number, hour: number, minute = 0) => Date.UTC(2026, month - 1, day, hour, minute);
const iso = (ms: number) => new Date(ms).toISOString().replace(/\.\d+Z$/, 'Z');
const sessionId = (n: number) => `5e55a0de-0000-4000-8000-${String(n).padStart(12, '0')}`;

const GOLD = 'gbc/Pokemon - Gold Version (USA, Europe) (SGB Enhanced) (GB Compatible).gbc';
const ZELDA = 'gbc/Legend of Zelda, The - Link\'s Awakening DX (USA, Europe) (Rev 2) (SGB Enhanced) (GB Compatible).gbc';
const METROID = 'snes/Super Metroid (Japan, USA) (En,Ja).sfc';
const EMERALD = 'gba/Pokemon - Emerald Version (USA, Europe).gba';
const KIRBY = 'gba/Kirby & The Amazing Mirror (USA).gba';
const GOLF = 'gb/Golf (World).gb';
const HARVEST = 'snes/Harvest Moon (USA).sfc';
/** Not in the demo library; the Miyoo Mini Plus card has the (Rev 1) release instead. */
const DONKEY_KONG = 'gb/Donkey Kong (World) (SGB Enhanced).gb';
const DONKEY_KONG_SHA1 = 'd0c5e1a7f00d0000000000000000000000000d0c';

const stem = (path: string) => {
  const name = path.slice(path.lastIndexOf('/') + 1);
  return name.lastIndexOf('.') > 0 ? name.slice(0, name.lastIndexOf('.')) : name;
};

/** Onion (Gambatte) save files for one game, as the Miyoo Mini card stored them. */
function onionSave(rom: string, kind: 'save' | 'rtc', content: string | null, modifiedMs: number | null, extra: Partial<SeedFile> = {}): SeedFile {
  const name = stem(rom);
  return {
    path: `Saves/CurrentProfile/saves/Gambatte/${name}.${kind === 'save' ? 'srm' : 'rtc'}`, location: 'onion:saves:current', kind, name,
    group: `current|Save||Gambatte|${name}|-`, primary: kind === 'save', system: rom.split('/')[0], size: kind === 'save' ? 32_768 : 48,
    modifiedMs, content, rom, verified: true, profile: 'current', subprofile: 'main', core: 'Gambatte', ...extra,
  };
}

function retroarchSave(rom: string, core: string, content: string | null, modifiedMs: number | null, extra: Partial<SeedFile> = {}): SeedFile {
  const name = stem(rom);
  return {
    path: `RetroArch/saves/${core}/${name}.srm`, location: 'retroarch:saves', kind: 'save', name, group: `-|Save||${core}|${name}|-`,
    primary: true, system: rom.split('/')[0], size: 32_768, modifiedMs, content, rom, verified: true, core, ...extra,
  };
}

function minuiSave(rom: string, tag: string, content: string | null, modifiedMs: number | null, extra: Partial<SeedFile> = {}): SeedFile {
  const name = rom.slice(rom.lastIndexOf('/') + 1);
  return {
    path: `Saves/${tag}/${name}.sav`, location: 'minui:saves', kind: 'save', name, group: `-|Save|${tag}|-|${name}|-`, primary: true,
    system: rom.split('/')[0], size: 131_072, modifiedMs, content, rom, verified: true, tag, ...extra,
  };
}

const ONION_WARNING = 'OnionOS save folders were checked against v4.3.1-1. This card reports 4.2.3, so the layout is unverified for it.';
const RETROARCH_WARNING = 'Generic RetroArch save folders were read from the card\'s retroarch.cfg and have not been checked on this card.';

/** Unmatched Mario Kart save: the patched ROM on the TrimUI card has no reference match. */
const PATCHED_KART = 'Mario Kart SC (Fan Translation).gba';

function sessions(): SeedSession[] {
  const emeraldState = (content: string, modifiedMs: number): SeedFile[] => {
    const name = stem(EMERALD) + '.gba';
    const group = `-|State|GBA|gpsp|${name}|0`;
    return [
      { path: `.userdata/shared/GBA-gpsp/${name}.st0`, location: 'minui:states', kind: 'state', name, group, primary: true, system: 'gba',
        size: 393_216, modifiedMs, content, rom: EMERALD, verified: true, tag: 'GBA', core: 'gpsp', slot: '0' },
      { path: `.userdata/shared/.minui/GBA/${name}.0.bmp`, location: 'minui:state-previews', kind: 'statePreview', name, group, primary: false,
        system: 'gba', size: 76_854, modifiedMs, content: `${content}-preview`, rom: EMERALD, verified: true, tag: 'GBA', slot: '0' },
    ];
  };
  const kart = (content: string, modifiedMs: number): SeedFile => ({
    path: `Saves/GBA/${PATCHED_KART}.sav`, location: 'minui:saves', kind: 'save', name: PATCHED_KART,
    group: `-|Save|GBA|-|${PATCHED_KART}|-`, primary: true, system: 'gba', size: 8_192, modifiedMs, content, tag: 'GBA',
  });
  return [
    // ----- Grandpa Lou (archived) on the Retroid card -----
    { id: sessionId(1), gamerId: SEED_GAMERS.lou, gamerSource: 'assigned', card: cards.retroid, rule: rules.retroarch,
      finishedMs: at(8, 20, 15, 10), warnings: [RETROARCH_WARNING], files: [
        retroarchSave(GOLF, 'Gambatte', 'lou-golf-1', at(8, 19, 21)),
        retroarchSave(HARVEST, 'Snes9x', 'lou-harvest-1', at(8, 18, 20)),
      ] },
    { id: sessionId(2), gamerId: SEED_GAMERS.lou, gamerSource: 'assigned', card: cards.retroid, rule: rules.retroarch,
      finishedMs: at(9, 5, 16, 40), interruption: 'Save backup cancelled.', warnings: [RETROARCH_WARNING], files: [
        retroarchSave(GOLF, 'Gambatte', 'lou-golf-2', at(9, 4, 19)),
        retroarchSave(HARVEST, 'Snes9x', null, at(9, 3, 18), { outcome: 'notCopied' }),
      ] },
    // ----- Alex on a Miyoo Mini card that is no longer registered -----
    { id: sessionId(3), gamerId: SEED_GAMERS.alex, gamerSource: 'override', card: cards.oldMiyoo, rule: rules.onion,
      finishedMs: at(10, 4, 18, 20), warnings: [ONION_WARNING], files: [
        onionSave(GOLD, 'save', 'alex-gold-a', at(10, 3, 20)),
        onionSave(GOLD, 'rtc', 'alex-gold-clock-1', at(10, 3, 20)),
        onionSave(ZELDA, 'save', 'alex-zelda-1', at(10, 2, 19)),
      ] },
    // ----- Riley on a TrimUI loaner card (forgotten) -----
    { id: sessionId(4), gamerId: SEED_GAMERS.riley, gamerSource: 'override', card: cards.trimui, rule: rules.minui, finishedMs: at(10, 10, 17, 5),
      files: [
        minuiSave(GOLD, 'GBC', 'riley-gold-1', at(10, 9, 18)),
        minuiSave(EMERALD, 'GBA', 'riley-emerald-1', at(10, 9, 19)),
        minuiSave(KIRBY, 'GBA', 'riley-kirby-1', at(10, 8, 17)),
        kart('riley-kart-1', at(10, 8, 18)),
      ] },
    { id: sessionId(5), gamerId: SEED_GAMERS.alex, gamerSource: 'override', card: cards.oldMiyoo, rule: rules.onion,
      finishedMs: at(10, 18, 19, 0), warnings: [ONION_WARNING], files: [
        onionSave(GOLD, 'save', 'alex-gold-b', at(10, 17, 21)),
        onionSave(GOLD, 'rtc', 'alex-gold-clock-2', at(10, 17, 21)),
        onionSave(ZELDA, 'save', 'alex-zelda-1', at(10, 2, 19)),
      ] },
    // The Gold save returns to the contents first stored on 4 October.
    { id: sessionId(6), gamerId: SEED_GAMERS.alex, gamerSource: 'override', card: cards.oldMiyoo, rule: rules.onion,
      finishedMs: at(11, 1, 10, 30), warnings: [ONION_WARNING], files: [
        onionSave(GOLD, 'save', 'alex-gold-a', at(10, 31, 22)),
        onionSave(GOLD, 'rtc', 'alex-gold-clock-3', at(10, 31, 22)),
        onionSave(ZELDA, 'save', 'alex-zelda-2', at(10, 30, 20)),
      ] },
    // Partial: one file could not be read; a new state was captured.
    { id: sessionId(7), gamerId: SEED_GAMERS.alex, gamerSource: 'override', card: cards.oldMiyoo, rule: rules.onion,
      finishedMs: at(11, 15, 18, 45), warnings: [ONION_WARNING, 'The card reported a read error in Saves/CurrentProfile/saves. Try another card reader.'], files: [
        onionSave(GOLD, 'save', 'alex-gold-c', at(11, 14, 21)),
        onionSave(GOLD, 'rtc', 'alex-gold-clock-4', at(11, 14, 21)),
        onionSave(ZELDA, 'save', null, at(11, 13, 20), { outcome: 'failed', message: 'The file could not be read from the card (I/O error). Earlier versions are kept.' }),
        { path: `Saves/CurrentProfile/states/Gambatte/${stem(GOLD)}.state.auto`, location: 'onion:states:current', kind: 'state', name: stem(GOLD),
          group: `current|State||Gambatte|${stem(GOLD)}|auto`, primary: true, system: 'gbc', size: 65_536, modifiedMs: at(11, 14, 21, 5),
          content: 'alex-gold-state-1', rom: GOLD, verified: true, profile: 'current', subprofile: 'main', core: 'Gambatte', slot: 'auto', autoSlot: true },
        onionSave(DONKEY_KONG, 'save', 'alex-donkey-kong-1', at(11, 12, 18), {
          size: 8_192, verified: false, identity: { referenceName: stem(DONKEY_KONG), sha1: DONKEY_KONG_SHA1 },
        }),
      ] },
    // ----- Alex on the Retroid card (Lou's card; a one-time choice) -----
    { id: sessionId(8), gamerId: SEED_GAMERS.alex, gamerSource: 'override', card: cards.retroid, rule: rules.retroarch,
      finishedMs: at(11, 20, 20, 15), warnings: [RETROARCH_WARNING], files: [
        retroarchSave(GOLD, 'Gambatte', 'alex-retroid-gold-1', at(11, 20, 19)),
        retroarchSave(METROID, 'Snes9x', 'alex-metroid-1', at(11, 19, 22)),
      ] },
    { id: sessionId(9), gamerId: SEED_GAMERS.riley, gamerSource: 'override', card: cards.trimui, rule: rules.minui, finishedMs: at(11, 22, 16, 50),
      files: [
        minuiSave(GOLD, 'GBC', 'riley-gold-1', at(10, 9, 18)),
        minuiSave(EMERALD, 'GBA', 'riley-emerald-2', at(11, 21, 20)),
        minuiSave(KIRBY, 'GBA', 'riley-kirby-1', at(10, 8, 17)),
        kart('riley-kart-2', at(11, 21, 19)),
        ...emeraldState('riley-emerald-state-1', at(11, 21, 20, 30)),
      ] },
    // Super Metroid is no longer on the Retroid card.
    { id: sessionId(10), gamerId: SEED_GAMERS.alex, gamerSource: 'override', card: cards.retroid, rule: rules.retroarch,
      finishedMs: at(11, 26, 19, 30), warnings: [RETROARCH_WARNING], files: [
        retroarchSave(GOLD, 'Gambatte', 'alex-retroid-gold-2', at(11, 26, 18)),
        retroarchSave(METROID, 'Snes9x', null, null, { outcome: 'missing', message: 'No longer on the card. Earlier versions are kept.' }),
      ] },
  ];
}

function identity(entry: DemoEntry | undefined): RomIdentity | null {
  if (!entry) return null;
  return { system: entry.system, referenceName: stem(entry.path), sha1: entry.hashes.sha1, provider: 'No-Intro', snapshot: 'Simulated demo reference data' };
}

/** Builds the seeded `Saves/<gamer>` folders for the demo library, keyed by gamer ID. */
export function seedSaveHistories(libraryId: string, entries: Map<string, DemoEntry>): Map<string, DemoGamerSaves> {
  const stores = new Map<string, DemoGamerSaves>();
  for (const seed of sessions()) {
    let store = stores.get(seed.gamerId);
    if (!store) stores.set(seed.gamerId, store = { blobs: new Set(), sessions: [], edits: [], restores: [] });
    const last = new Map<string, { sha: string; session: string }>();
    for (const session of store.sessions) {
      for (const item of session.entries) {
        if (item.sha256) last.set(lineage(session.card.cardId, item.profile, item.path), { sha: item.sha256, session: session.id });
      }
    }
    let bytesCopied = 0, blobsAdded = 0, blobsReused = 0;
    const result: SessionEntry[] = seed.files.map(file => {
      const romEntry = file.rom ? entries.get(file.rom.toLowerCase()) : undefined;
      const verified = !!(file.verified && romEntry) || !!file.identity;
      const romStatus: RomMatch['status'] = file.rom ? 'matched' : 'unmatched';
      const previous = last.get(lineage(seed.card.cardId, file.profile ?? null, file.path));
      const sha = file.content === null ? null : fakeHash(`demo-seed|${file.content}`);
      const reused = !!sha && store.blobs.has(sha);
      if (sha) {
        store.blobs.add(sha);
        if (reused) blobsReused++; else { blobsAdded++; bytesCopied += file.size; }
      }
      const outcome: EntryOutcome = file.outcome ?? (!previous ? 'new' : previous.sha === sha ? 'unchanged' : 'changed');
      return {
        path: file.path, location: file.location, source: 'rule', profile: file.profile ?? null, subprofile: file.subprofile ?? null,
        kind: file.kind, slot: file.slot ?? null, autoSlot: !!file.autoSlot, name: file.name, core: file.core ?? null, tag: file.tag ?? null,
        system: file.system, group: file.group, primary: file.primary, romStatus,
        romConfidence: verified ? 'high' : file.rom ? 'medium' : 'none',
        romPath: file.rom ? `${seed.card.firmware === 'generic' ? 'ROMs' : 'Roms'}/${file.rom}` : null,
        romIdentity: file.identity
          ? { system: file.system, ...file.identity, provider: 'No-Intro', snapshot: 'Simulated demo reference data' }
          : verified ? identity(romEntry) : null,
        size: file.outcome === 'missing' ? null : file.size, modifiedMs: file.outcome === 'missing' ? null : file.modifiedMs,
        sha256: sha, outcome, blobReused: reused, previousSession: previous?.session ?? null, message: file.message ?? null,
      } satisfies SessionEntry;
    });
    const counts: SessionCounts = { new: 0, changed: 0, unchanged: 0, failed: 0, missing: 0, notSelected: 0, notCopied: 0 };
    for (const item of result) counts[item.outcome]++;
    store.sessions.push({
      format: 'ROMnomicon-SaveSession', version: 1, id: seed.id, libraryId, gamerId: seed.gamerId,
      gamerSource: seed.gamerSource, card: seed.card, rule: seed.rule, catalogVersion: DEMO_SAVE_CATALOG,
      startedAt: iso(seed.finishedMs - 95_000), finishedAt: iso(seed.finishedMs), finishedMs: seed.finishedMs,
      status: seed.interruption ? 'interrupted' : counts.failed ? 'partial' : 'complete', interruption: seed.interruption ?? null,
      counts, bytesCopied, blobsAdded, blobsReused, warnings: seed.warnings ?? [], entries: result,
    } satisfies SaveBackupSession);
  }
  stores.get(SEED_GAMERS.alex)!.restores.push(...seedRestores());
  return stores;
}

/** An earlier restore of Super Metroid to the Retroid card that started writing but never recorded a result. */
function seedRestores(): SaveRestoreSummary[] {
  const metroid = retroarchSave(METROID, 'Snes9x', null, null);
  return [{
    id: 'e5704e00-0000-4000-8000-000000000001', gamerId: SEED_GAMERS.alex, sourceGamerId: SEED_GAMERS.alex,
    lineId: `${SEED_GAMERS.alex}|${lineage(RETROID_CARD, null, metroid.path)}`, sessionId: sessionId(8), title: stem(METROID),
    card: cards.retroid, mode: 'sameLine', startedAt: iso(at(11, 24, 21, 5)), finishedAt: null, status: 'incomplete',
    preRestoreSession: null, files: 1,
  }];
}
