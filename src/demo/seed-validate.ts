import type { LibrarySeed, ScenarioSeed, SeedFile } from './seed-types';

export const ART_PREFIX = 'assets/covers/';
export const isCover = (path: string) => /^assets\/covers\/[a-z0-9]+\.png$/.test(path);

/**
 * Checks the seed before the demo uses it, so a broken edit fails loudly instead
 * of producing inconsistent screens. Returns every problem found; empty when valid.
 */
export function seedProblems(library: LibrarySeed, scenario: ScenarioSeed, systems: ReadonlySet<string>): string[] {
  const problems: string[] = [];
  const problem = (message: string) => problems.push(message);
  if (library.schemaVersion !== 1) problem(`library.json schemaVersion ${library.schemaVersion} is not supported.`);
  if (scenario.schemaVersion !== 1) problem(`scenario.json schemaVersion ${scenario.schemaVersion} is not supported.`);

  const ids = new Set<string>();
  const paths = new Set<string>();
  for (const entry of library.entries) {
    if (ids.has(entry.id)) problem(`Duplicate library entry ID ${entry.id}.`);
    ids.add(entry.id);
    const key = entry.path.toLowerCase();
    if (paths.has(key)) problem(`Duplicate library entry path ${entry.path}.`);
    paths.add(key);
    const system = entry.path.slice(0, entry.path.indexOf('/'));
    if (!systems.has(system)) problem(`Library entry ${entry.path} uses unknown system "${system}".`);
    if (!entry.files.length) problem(`Library entry ${entry.path} has no files.`);
    if (entry.boxArt !== null && !isCover(entry.boxArt)) {
      problem(`Library entry ${entry.path} box art must come from ${ART_PREFIX}.`);
    }
    if (/[A-Z]:\\Users|RetroGames/i.test(entry.sources.join('|'))) problem(`Library entry ${entry.path} exposes a personal source path.`);
  }

  const listIds = new Set<string>();
  for (const list of scenario.lists) {
    if (listIds.has(list.id)) problem(`Duplicate list ID ${list.id}.`);
    listIds.add(list.id);
    for (const item of list.items) {
      if (!paths.has(item.toLowerCase())) problem(`List "${list.name}" refers to ${item}, which is not in the library.`);
    }
  }

  const checkFiles = (owner: string, files: SeedFile[]) => {
    const seen = new Set<string>();
    for (const file of files) {
      const key = file.path.toLowerCase();
      if (seen.has(key)) problem(`${owner} lists ${file.path} twice.`);
      seen.add(key);
      const system = file.path.slice(0, file.path.indexOf('/'));
      if (!systems.has(system)) problem(`${owner} file ${file.path} uses unknown system "${system}".`);
      const inLibrary = paths.has(key);
      if (!inLibrary && !(typeof file.bytes === 'number' && file.bytes > 0)) {
        problem(`${owner} file ${file.path} is not in the library, so it needs a positive "bytes" size.`);
      }
      if (inLibrary && file.bytes !== undefined) problem(`${owner} file ${file.path} is a library entry; remove its "bytes".`);
    }
  };

  const cardKeys = new Set<string>();
  const cardIds = new Set<string>();
  const roots = new Set<string>();
  const sizeOf = new Map(library.entries.map(entry => [entry.path.toLowerCase(), entry.files.reduce((sum, file) => sum + file.hashes.size, 0)]));
  for (const card of scenario.cards) {
    const owner = `Card "${card.key}"`;
    if (cardKeys.has(card.key)) problem(`Duplicate card key ${card.key}.`);
    cardKeys.add(card.key);
    if (card.record) {
      if (cardIds.has(card.record.cardId)) problem(`${owner} reuses card ID ${card.record.cardId}.`);
      cardIds.add(card.record.cardId);
    }
    if (card.registered && !card.record) problem(`${owner} is registered but has no card record.`);
    if (!card.volume && !card.registered) problem(`${owner} is neither mounted nor registered, so it would never appear.`);
    if (card.volume) {
      if (!/^[A-Z]:\\$/.test(card.volume.root)) problem(`${owner} root ${card.volume.root} must look like "F:\\".`);
      if (roots.has(card.volume.root)) problem(`${owner} reuses drive ${card.volume.root}.`);
      roots.add(card.volume.root);
    }
    if (card.defaultList && !listIds.has(card.defaultList)) problem(`${owner} default list ${card.defaultList} does not exist.`);
    for (const system of Object.keys(card.folders)) if (!systems.has(system)) problem(`${owner} maps unknown system "${system}".`);
    checkFiles(owner, card.files);
    const used = card.reservedBytes + card.files.reduce((sum, file) => sum + (file.bytes ?? sizeOf.get(file.path.toLowerCase()) ?? 0), 0);
    if (used > card.capacity) problem(`${owner} holds ${used} bytes but its capacity is ${card.capacity}.`);
  }
  for (const device of scenario.cards.flatMap(card => card.record?.device ? [card.record.device] : [])) {
    if (!scenario.devices[device.id]) problem(`Card device ${device.id} is not in "devices".`);
  }
  for (const directory of scenario.directories) checkFiles(`Directory "${directory.path}"`, directory.files);

  const gamers = new Map<string, { name: string; archived: boolean }>();
  const gamerNames = new Set<string>();
  const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
  for (const gamer of scenario.gamers) {
    if (!uuid.test(gamer.id)) problem(`Gamer "${gamer.name}" needs a lower-case UUID.`);
    if (gamers.has(gamer.id)) problem(`Duplicate gamer ID ${gamer.id}.`);
    if (gamerNames.has(gamer.name.trim().toLowerCase())) problem(`More than one gamer is named "${gamer.name}".`);
    if (!gamer.name.trim() || gamer.name.trim() !== gamer.name) problem(`Gamer ${gamer.id} needs a trimmed, non-empty name.`);
    if (gamer.archived !== (gamer.archivedAt !== null)) problem(`Gamer "${gamer.name}" has an inconsistent archive state.`);
    gamers.set(gamer.id, gamer);
    gamerNames.add(gamer.name.trim().toLowerCase());
  }
  for (const card of scenario.cards) {
    const assignment = card.gamer;
    if (!assignment) continue;
    const owner = `Card "${card.key}"`;
    if (!card.registered) problem(`${owner} has a gamer assignment but is not registered.`);
    if (assignment.gamerId && !gamers.has(assignment.gamerId)) problem(`${owner} gamer ${assignment.gamerId} does not exist.`);
    if (!assignment.gamerId && !assignment.shared) problem(`${owner} has an empty gamer assignment; omit it instead.`);
    if (assignment.autoBackup && (!assignment.gamerId || assignment.shared || gamers.get(assignment.gamerId)?.archived)) {
      problem(`${owner} allows automatic backups without an active, non-shared gamer.`);
    }
  }

  for (const source of scenario.importSources) {
    const sources = new Set<string>();
    for (const file of source.files) {
      const owner = `Import source "${source.root}" file ${file.source}`;
      if (sources.has(file.source.toLowerCase())) problem(`${owner} is listed twice.`);
      sources.add(file.source.toLowerCase());
      if (!(file.bytes > 0)) problem(`${owner} needs a positive "bytes" size.`);
      if (!/^[^\\/]+\.[^\\/.]+$/.test(file.name)) problem(`${owner} needs a plain library filename.`);
      if (file.boxArt !== null && !isCover(file.boxArt)) problem(`${owner} box art must come from ${ART_PREFIX}.`);
    }
  }
  for (const missing of scenario.artwork.missing) {
    if (!(missing.includes('/') ? paths.has(missing.toLowerCase()) : systems.has(missing))) {
      problem(`artwork.missing refers to ${missing}, which is neither a library entry nor a system.`);
    }
  }
  for (const local of scenario.artwork.localImages) {
    if (!paths.has(local.path.toLowerCase())) problem(`artwork.localImages refers to ${local.path}, which is not in the library.`);
    if (!local.images.length) problem(`artwork.localImages entry ${local.path} needs at least one image path.`);
  }
  for (const file of scenario.bios.files) {
    for (const system of file.systems) if (!systems.has(system)) problem(`BIOS file ${file.name} uses unknown system "${system}".`);
  }
  return problems;
}

/** Throws one error that lists every seed problem. */
export function assertValidSeed(library: LibrarySeed, scenario: ScenarioSeed, systems: ReadonlySet<string>) {
  const problems = seedProblems(library, scenario, systems);
  if (problems.length) throw new Error(`The ROMnomicon demo seed is invalid:\n- ${problems.join('\n- ')}`);
}
