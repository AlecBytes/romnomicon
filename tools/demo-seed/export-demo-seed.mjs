#!/usr/bin/env node
// Builds src/demo/seed/library.json for the browser demo from a ROMnomicon
// library browse snapshot (the read-only `library-<uuid>.json` in the app data
// folder). The snapshot itself, library.db and the ROM files are never modified.
//
//   node tools/demo-seed/export-demo-seed.mjs <snapshot.json> [--offline]
//
// Personal paths are replaced with fictional ones. Box art is not copied: each
// entry stores the public libretro-thumbnails URL that the demo loads at runtime,
// resolved with the same system/repository and filename rules as the desktop
// Libretro provider (src-tauri/src/scrape/libretro.rs). `--offline` skips the
// network lookups and keeps every boxArt value null.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const output = path.join(root, 'src/demo/seed/library.json');
const ART_HOST = 'https://raw.githubusercontent.com/libretro-thumbnails';
const SOURCE_ROOT = 'C:\\Demo\\ROM Sources';
const EXPECTED_RECORDS = 368;

// Repository names from provider_system() in src-tauri/src/scrape/libretro.rs.
const REPOSITORIES = {
  atari2600: 'Atari_-_2600', gb: 'Nintendo_-_Game_Boy', gbc: 'Nintendo_-_Game_Boy_Color',
  gba: 'Nintendo_-_Game_Boy_Advance', gg: 'Sega_-_Game_Gear', megadrive: 'Sega_-_Mega_Drive_-_Genesis',
  n64: 'Nintendo_-_Nintendo_64', nes: 'Nintendo_-_Nintendo_Entertainment_System', psx: 'Sony_-_PlayStation',
  sega32x: 'Sega_-_32X', segacd: 'Sega_-_Mega-CD_-_Sega_CD', snes: 'Nintendo_-_Super_Nintendo_Entertainment_System',
};

const [snapshotPath, ...flags] = process.argv.slice(2);
if (!snapshotPath) {
  console.error('Usage: node tools/demo-seed/export-demo-seed.mjs <library-snapshot.json> [--offline]');
  process.exit(2);
}
const offline = flags.includes('--offline');

/** thumbnail_name() in libretro.rs: these characters become underscores. */
const thumbnailName = stem => stem.replace(/[&*/:`<>?\\|"]/g, '_') + '.png';
const artUrl = (repository, name) =>
  `${ART_HOST}/${repository}/master/Named_Boxarts/${encodeURIComponent(name)}`;

function fail(message) {
  console.error(`Export failed: ${message}`);
  process.exit(1);
}

function stemOf(relative) {
  const file = relative.slice(relative.lastIndexOf('/') + 1);
  const dot = file.lastIndexOf('.');
  return dot > 0 ? file.slice(0, dot) : file;
}

/** Fetches a candidate; follows one git symlink (served as a short text body). */
async function resolveCandidate(repository, name) {
  const url = artUrl(repository, name);
  const head = await fetch(url, { method: 'HEAD' });
  if (head.status === 404) return null;
  if (!head.ok) throw new Error(`HTTP ${head.status} for ${url}`);
  if (Number(head.headers.get('content-length') ?? 0) >= 1024) return url;
  const body = (await (await fetch(url)).text()).trim();
  if (!body || body.includes('\n') || !body.endsWith('.png')) return null;
  const target = path.posix.normalize(path.posix.join('Named_Boxarts', body));
  if (!target.startsWith('Named_Boxarts/') || target.slice('Named_Boxarts/'.length).includes('/')) return null;
  const resolved = artUrl(repository, target.slice('Named_Boxarts/'.length));
  const check = await fetch(resolved, { method: 'HEAD' });
  return check.ok && Number(check.headers.get('content-length') ?? 0) >= 1024 ? resolved : null;
}

async function resolveArt(system, relative) {
  const repository = REPOSITORIES[system];
  if (!repository || offline) return null;
  const stem = stemOf(relative);
  const candidates = [stem];
  if (relative.endsWith('.m3u')) candidates.push(`${stem} (Disc 1)`);
  for (const candidate of candidates) {
    const url = await resolveCandidate(repository, thumbnailName(candidate));
    if (url) return url;
  }
  return null;
}

async function mapLimit(items, limit, task) {
  const results = new Array(items.length);
  let next = 0;
  await Promise.all(Array.from({ length: limit }, async () => {
    while (next < items.length) {
      const index = next++;
      results[index] = await task(items[index], index);
    }
  }));
  return results;
}

const records = JSON.parse(fs.readFileSync(snapshotPath, 'utf8'));
if (!Array.isArray(records)) fail('the snapshot is not an array of library records.');
if (records.length !== EXPECTED_RECORDS) fail(`expected ${EXPECTED_RECORDS} records, found ${records.length}.`);
for (const record of records) {
  if (typeof record.id !== 'string' || typeof record.path !== 'string' || !record.path.includes('/')) fail(`malformed record ${JSON.stringify(record).slice(0, 120)}`);
  if (record.status !== 'identified') fail(`${record.path} is ${record.status}, expected identified.`);
  if (!REPOSITORIES[record.path.slice(0, record.path.indexOf('/'))]) fail(`${record.path} uses a system without a demo repository mapping.`);
}

let done = 0;
const entries = await mapLimit(records, 8, async record => {
  const system = record.path.slice(0, record.path.indexOf('/'));
  const boxArt = await resolveArt(system, record.path);
  if (++done % 50 === 0) console.log(`  resolved artwork for ${done}/${records.length}`);
  return {
    id: record.id,
    path: record.path,
    status: record.status,
    hashes: record.hashes,
    files: record.files.map(file => ({ path: file.path, hashes: file.hashes })),
    sources: [`${SOURCE_ROOT}\\${record.path.replaceAll('/', '\\')}`],
    evidence: record.evidence,
    boxArt,
  };
});
entries.sort((a, b) => a.path.localeCompare(b.path));

const seed = {
  schemaVersion: 1,
  generatedFrom: 'ROMnomicon library browse snapshot',
  artworkSource: 'libretro-thumbnails (hotlinked at runtime; no images are stored in this repository)',
  entries,
};
const text = JSON.stringify(seed, null, 1) + '\n';
for (const forbidden of ['D:\\\\', 'C:\\\\Users', 'RetroGames', 'romnomicon-lib', 'modified_ns']) {
  if (text.includes(forbidden)) fail(`the output still contains "${forbidden}".`);
}
fs.mkdirSync(path.dirname(output), { recursive: true });
fs.writeFileSync(output, text);

const missing = entries.filter(entry => !entry.boxArt);
console.log(`Wrote ${entries.length} entries to ${path.relative(root, output)}.`);
console.log(`Box art resolved: ${entries.length - missing.length}; missing: ${missing.length}.`);
for (const entry of missing) console.log(`  no box art: ${entry.path}`);
