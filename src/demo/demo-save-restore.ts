/**
 * Simulated reviewed save restore for the web demo, mirroring `core::saves::restore`
 * and the restore commands in `src-tauri/src/saves.rs`. A preview keeps one plan
 * (the latest) bound to its line, version, card, gamer and the expected state of
 * every target; a run revalidates all of it, backs up anything it replaces into the
 * destination gamer's history (a `preRestore` session), then "writes" each file to
 * the virtual card's `saveWrites`, rolling the group back on cancellation. Restore
 * records live beside the gamer's sessions. Nothing touches a real disk, and the
 * seed comes back on reset.
 */
import type { BackupGamer, GamerSource, SaveBackupSession, SessionCounts, SessionEntry, SourceCard } from '../backend/save-backup';
import type { RomIdentity, RomMatch, SaveDiscovery, SaveDiscoveryRequest, SaveFile, SaveLocationReport } from '../backend/save-discovery';
import type {
  RestoreFileOutcome, RestoreFilePlan, RestoreMode, RestoreRelatedFile, RestoreStatus, SaveRestorePreview,
  SaveRestoreProgress, SaveRestoreReport, SaveRestoreSummary,
} from '../backend/save-restore';
import type { Gamer } from '../gamers-shared';
import type { DemoGamers } from './demo-gamers';
import { demoCardSaveSha, entry as sessionEntry, lineage, restoreOrder, type DemoGamerSaves, type DemoSaveBackups } from './demo-save-backups';
import type { DemoSavesLibrary } from './demo-saves-library';
import { checkDemoSaveRequest, demoSaveDiscovery, type DemoCardSave } from './demo-saves';
import { nowIso, type DemoCard, type DemoFile, type DemoState } from './demo-state';

export const RESTORE_STALE = 'The card changed since the review. Review the restore again.';
export const STATE_RISK = 'Save states only load in the same emulator core version that made them.';
export const AUTO_RESUME_RISK = 'An auto-resume save state for this game may load instead of the restored save. ROMnomicon does not delete it; remove or overwrite it on the handheld if needed.';
const NOT_CURRENT = 'This restore review is no longer current. Review the restore again.';
const CANCELLED_EARLY = 'Save restore cancelled. Nothing was written to the card.';

const discoveryBlocks: Partial<Record<SaveDiscovery['status'], string>> = {
  needsConfiguration: 'This card keeps its save folders in RetroArch settings, which the browser demo cannot read. Export the version instead.',
  unsupported: 'No save layout is verified for this card\'s firmware, so nothing can be restored to it. Export the version instead.',
  unknownFirmware: 'The card has no firmware in its details. Edit the card details and choose its firmware first.',
  noSaveFolders: 'None of the save folders this firmware uses exist on the card yet.',
  inaccessible: 'The card\'s save folders could not be read safely.',
};

function fail(message: string): never {
  throw message;
}

const baseName = (path: string) => path.slice(path.lastIndexOf('/') + 1);
const stemOf = (name: string) => (name.lastIndexOf('.') > 0 ? name.slice(0, name.lastIndexOf('.')) : name);
/** A title without its revision tags, to recognise another revision of the same game. */
const withoutRevision = (title: string) => title.replace(/\s*\((?:Rev|v)\s*[^)]*\)/gi, '').trim().toLowerCase();
const isState = (kind: SaveFile['kind']) => kind === 'state' || kind === 'statePreview' || kind === 'stateDisc';

/** The synthetic reference identity of a ROM on a virtual card, like the seeded history's identities. */
function identityOf(file: DemoFile): RomIdentity | null {
  const entry = file.entry;
  if (!entry) return null;
  return {
    system: entry.system, referenceName: stemOf(baseName(entry.path)), sha1: entry.hashes.sha1, provider: 'No-Intro',
    snapshot: 'Simulated demo reference data',
  };
}

interface PlannedFile extends RestoreFilePlan {
  /** The discovered file this target becomes on the virtual card. */
  template: SaveFile;
}

interface Plan {
  id: string; libraryId: string; lineId: string; sessionId: string; sourceGamerId: string; sourceShas: string[];
  cardId: string; volumeIdentity: string; root: string; revision: string | null;
  gamerId: string; gamerSource: GamerSource; crossGamer: boolean; mode: RestoreMode; title: string; card: SourceCard;
  files: PlannedFile[];
}

/** Hooks the backend provides so a run can pause, report progress and be cancelled. */
export interface DemoRestoreHooks {
  step: () => Promise<void>;
  cancelled: () => boolean;
  progress: (update: SaveRestoreProgress) => void;
}

interface Target { entry: SessionEntry; target: string; template: SaveFile; }

export class DemoSaveRestore {
  private plan: Plan | null = null;
  private sequence = 0;

  constructor(
    private readonly state: DemoState,
    private readonly gamers: DemoGamers,
    private readonly backups: DemoSaveBackups,
    private readonly history: DemoSavesLibrary,
  ) {}

  reset() {
    this.plan = null;
  }

  private gamerList(): Gamer[] {
    const overview = this.gamers.overview();
    if (overview.state === 'foreignLibrary') fail('The library\'s Saves catalog belongs to another library. Review it in Settings > Gamers.');
    return overview.gamers;
  }

  private backupGamer(gamer: Gamer): BackupGamer {
    return { id: gamer.id, name: gamer.name, color: gamer.color, avatar: gamer.avatar };
  }

  preview(lineId: string, sessionId: string, cardId: string, gamerId: string | null, request: SaveDiscoveryRequest): SaveRestorePreview {
    this.plan = null;
    const source = this.history.restoreSource(lineId, sessionId);
    const library = this.state.library!;
    const gamers = this.gamerList();
    const card = this.state.cardById(cardId);
    if (!card?.registered || !card.record) fail('Register this card on this PC before restoring saves to it.');
    const { gamer, source: gamerSource } = this.backups.resolveGamer(card, library.id, gamerId, gamers);
    if (!card.mounted || !card.volume) fail('This card is not connected. Insert it and refresh the card list.');
    checkDemoSaveRequest(request);
    const discovery = demoSaveDiscovery(card);
    const sourceGamer = gamers.find(item => item.id === source.gamerId) ?? fail('That gamer is not in this library\'s Saves catalog.');
    const { entry, version } = source;
    const record = card.record;
    const crossGamer = gamer.id !== source.gamerId;

    const preview: SaveRestorePreview = {
      planId: null, lineId, sessionId,
      source: {
        gamer: this.backupGamer(sourceGamer), card: version.card, path: entry.path, kind: entry.kind, slot: entry.slot,
        title: source.line.title, capturedAt: version.capturedAt, romIdentity: entry.romIdentity,
      },
      destination: {
        cardId, cardName: record.name, device: record.device?.name ?? null, firmware: record.firmware, firmwareVersion: record.firmwareVersion,
        slot: record.slot, gamer: this.backupGamer(gamer), gamerSource, crossGamer, ruleLabel: discovery.rule?.label ?? null,
        romPath: null, romIdentity: null,
      },
      mode: null, blocked: null, evidence: [], files: [], related: [], preRestoreBackup: [], risks: [],
      availableBytes: this.state.available(card),
    };
    const evidence = preview.evidence;
    const block = (reason: string) => {
      preview.blocked = reason;
      return preview;
    };
    if (discovery.status !== 'scanned') return block(discoveryBlocks[discovery.status] ?? 'This card\'s save folders could not be read.');

    const group = [entry, ...source.companions];
    let targets: Target[];
    let relatedName: string;
    const location = (id: string) => discovery.locations.find(item => item.id === id && item.subprofile !== 'inactive');
    const sameCard = version.card.cardId === cardId;
    const ownLocation = sameCard ? discovery.locations.find(item => item.id === entry.location && item.profile === entry.profile) : undefined;

    if (sameCard && ownLocation) {
      // ----- sameLine: back to the card, profile and paths the version came from -----
      preview.mode = 'sameLine';
      evidence.push({ label: 'Same card the save was backed up from', ok: true });
      evidence.push({ label: `Same firmware profile and save folder (${ownLocation.root})`, ok: ownLocation.state === 'found' });
      if (ownLocation.state !== 'found') return block(`The save folder ${ownLocation.root} was not found on the card.`);
      targets = group.map(item => {
        const where = discovery.locations.find(other => other.id === item.location) ?? ownLocation;
        return { entry: item, target: item.path, template: this.template(item, item.path, where, item.name, this.entryRom(item), item.group) };
      });
      relatedName = entry.name;
      preview.destination.romPath = entry.romPath;
      preview.destination.romIdentity = entry.romIdentity;
      if (isState(entry.kind)) preview.risks.push(STATE_RISK);
    } else {
      // ----- sameFormat: a battery save to another card with the same verified ROM and save format -----
      preview.mode = 'sameFormat';
      const battery = entry.kind === 'save' && source.companions.every(item => item.kind === 'rtc');
      evidence.push({ label: 'Battery save (save states stay on the card that made them)', ok: battery });
      if (!battery) return block('Save states cannot be moved between cards. Export the version instead.');
      const identity = entry.romIdentity;
      evidence.push({ label: identity ? `Verified ROM identity: ${identity.referenceName}` : 'Verified ROM identity', ok: !!identity });
      if (!identity) return block('This save has no verified ROM identity, so its game on another card cannot be confirmed.');
      const copies = card.files.filter(file => {
        const found = identityOf(file);
        return found?.system === identity.system && found.sha1.toLowerCase() === identity.sha1.toLowerCase();
      });
      if (copies.length !== 1) {
        evidence.push({ label: `Verified copy of ${identity.referenceName} on the destination`, ok: false });
        if (copies.length > 1) return block(`The destination card has more than one verified copy of ${identity.referenceName}.`);
        const revision = card.files.some(file => file.system === identity.system
          && withoutRevision(stemOf(baseName(file.item))) === withoutRevision(identity.referenceName));
        return block(revision ? 'The destination card has a different revision of this game.' : `The destination card has no verified copy of ${identity.referenceName}.`);
      }
      const rom = copies[0];
      const folder = card.folders[rom.system] ?? rom.system;
      const romPath = `${record.romRoot || 'Roms'}/${folder}/${rom.item}`;
      preview.destination.romPath = romPath;
      preview.destination.romIdentity = identityOf(rom);
      evidence.push({ label: `Verified copy on the destination: ${romPath}`, ok: true });

      const sourceRule = source.session.rule;
      const destinationRule = discovery.rule;
      const sameFormat = !!sourceRule && !!destinationRule && sourceRule.id === destinationRule.id;
      evidence.push({ label: `Same save format (${sourceRule?.label ?? 'unknown'} to ${destinationRule?.label ?? 'unknown'})`, ok: sameFormat });
      if (!sameFormat) {
        return block(`No validated save format mapping exists from ${sourceRule?.label ?? 'the source layout'} to ${destinationRule?.label ?? 'this card\'s layout'}.`);
      }
      // Demo rules keep their location IDs on every card; the desktop matches the pattern set.
      const target = location(entry.location);
      evidence.push({ label: target ? `Save folder found on the card (${target.root})` : 'Matching save folder on the card', ok: target?.state === 'found' });
      if (!target) return block('This card has no save folder for this format.');
      if (target.state !== 'found') return block(`The save folder ${target.root} was not found on the card.`);
      let dir = target.root;
      let tag: string | null = null;
      if (target.layout === 'perCore' || target.layout === 'perTagCore') {
        evidence.push({ label: `Same emulator core folder (${entry.core ?? 'unknown'})`, ok: !!entry.core });
        if (!entry.core) return block('The save\'s emulator core is unknown, so its folder on this card cannot be confirmed.');
        dir = `${dir}/${entry.core}`;
      } else if (target.layout === 'perTag') {
        tag = /\(([A-Z0-9-]+)\)\s*$/.exec(folder)?.[1] ?? folder;
        dir = `${dir}/${tag}`;
      }
      const name = destinationRule.id === 'minui' ? baseName(rom.item) : stemOf(baseName(rom.item));
      const match: RomMatch = {
        status: 'matched', method: destinationRule.id === 'minui' ? 'fileName' : 'stem', confidence: destinationRule.id === 'minui' ? 'medium' : 'low',
        candidates: [{ path: romPath, system: rom.system }], identity: null, note: 'ROM identity was not checked.',
      };
      const groupId = `${target.profile ?? '-'}|Save|${tag ?? ''}|${target.layout === 'perCore' ? entry.core : '-'}|${name}|-`;
      targets = [];
      for (const item of group) {
        const file = baseName(item.path);
        if (!file.startsWith(item.name)) return block(`The name of ${item.path} does not follow this format's naming, so its target cannot be derived.`);
        const path = `${dir}/${name}${file.slice(item.name.length)}`;
        targets.push({ entry: item, target: path, template: { ...this.template(item, path, target, name, match, groupId), tag, system: rom.system } });
      }
      relatedName = name;
    }

    const lower = targets.map(item => item.target.toLowerCase());
    if (new Set(lower).size !== lower.length) return block('Two files of this save would be written to the same place on the card.');
    const existing = new Map(discovery.files.map(file => [file.path.toLowerCase(), file]));
    const files: PlannedFile[] = targets.map(({ entry: item, target, template }) => {
      const found = existing.get(target.toLowerCase());
      const sha = found ? demoCardSaveSha(card, found) : null;
      return {
        role: item.primary ? 'primary' : 'companion', kind: item.kind, sourcePath: item.path, sha256: item.sha256!, size: item.size ?? 0, target,
        action: !found ? 'add' : sha === item.sha256 ? 'unchanged' : 'replace',
        existingSize: found?.size ?? null, existingSha256: sha, existingModifiedMs: found?.modifiedMs ?? null,
        template: found ? { ...found } : template,
      };
    });
    const related: RestoreRelatedFile[] = discovery.files
      .filter(file => file.name === relatedName && !lower.includes(file.path.toLowerCase()))
      .map(file => ({ path: file.path, kind: file.kind, slot: file.slot, autoSlot: file.autoSlot }));
    if (related.some(file => file.autoSlot && isState(file.kind)) && !isState(entry.kind)) preview.risks.push(AUTO_RESUME_RISK);

    preview.files = files.map(({ template: _template, ...plan }) => plan);
    preview.related = related;
    preview.preRestoreBackup = files.filter(file => file.action === 'replace').map(file => file.target);
    const planId = crypto.randomUUID();
    preview.planId = planId;
    this.plan = {
      id: planId, libraryId: library.id, lineId, sessionId, sourceGamerId: source.gamerId, sourceShas: group.map(item => item.sha256!),
      cardId, volumeIdentity: card.volume.identity, root: card.volume.root, revision: card.revision, gamerId: gamer.id, gamerSource,
      crossGamer, mode: preview.mode, title: source.line.title, card: this.backups.source(card), files,
    };
    return preview;
  }

  private entryRom(entry: SessionEntry): RomMatch {
    return {
      status: entry.romStatus, method: entry.romPath ? 'stem' : null, confidence: entry.romConfidence === 'high' ? 'low' : entry.romConfidence,
      candidates: entry.romPath ? [{ path: entry.romPath, system: entry.system }] : [], identity: null, note: null,
    };
  }

  private template(entry: SessionEntry, path: string, location: SaveLocationReport, name: string, rom: RomMatch, group: string): SaveFile {
    return {
      path, location: location.id, source: location.source, profile: location.profile, subprofile: location.subprofile, kind: entry.kind,
      slot: entry.slot, autoSlot: entry.autoSlot, name, core: entry.core, tag: entry.tag, romFolder: null, contentFolder: null,
      system: entry.system, size: entry.size ?? 0, modifiedMs: null, group, primary: entry.primary, rom,
    };
  }

  /** Mirrors `take_plan`, revalidation, the pre-restore backup, staged writes and rollback. */
  async run(planId: string, confirmGamerId: string, crossGamerConfirmed: boolean, hooks: DemoRestoreHooks): Promise<SaveRestoreReport> {
    // The plan is taken only when the review, gamer and cross-gamer confirmation all match.
    const plan = this.plan?.id === planId ? this.plan : fail(NOT_CURRENT);
    if (plan.gamerId !== confirmGamerId) fail('The confirmed gamer does not match the review. Review the restore again.');
    const gamers = this.gamerList();
    const name = (id: string) => gamers.find(item => item.id === id)?.name ?? 'another gamer';
    if (plan.crossGamer && !crossGamerConfirmed) fail(`Confirm restoring ${name(plan.sourceGamerId)}'s save for ${name(plan.gamerId)}.`);
    this.plan = null;
    if (this.state.library?.id !== plan.libraryId) fail('The active library changed. Review the restore again.');
    const gamer = gamers.find(item => item.id === plan.gamerId) ?? fail('That gamer is not in this library. Choose another gamer.');
    if (gamer.archived) fail(`${gamer.name} is archived. Restore them in Settings or choose another gamer.`);
    const card = this.state.cardById(plan.cardId);
    if (!card?.registered || !card.mounted || card.volume?.identity !== plan.volumeIdentity || card.volume.root !== plan.root
      || card.revision !== plan.revision) {
      fail('The card or its details changed since the review. Review the restore again.');
    }
    let shas: string[];
    try {
      const source = this.history.restoreSource(plan.lineId, plan.sessionId);
      shas = [source.entry, ...source.companions].map(item => item.sha256!);
    } catch {
      fail('This version is no longer in the history. Review the restore again.');
    }
    if (shas.join() !== plan.sourceShas.join()) fail('The stored copy of this version changed. Review the restore again.');
    const discovery = demoSaveDiscovery(card);
    const onCard = new Map(discovery.files.map(file => [file.path.toLowerCase(), file]));
    for (const file of plan.files) {
      const found = onCard.get(file.target.toLowerCase());
      if ((found ? demoCardSaveSha(card, found) : null) !== file.existingSha256) fail(RESTORE_STALE);
    }

    await hooks.step();
    if (hooks.cancelled()) fail(CANCELLED_EARLY);
    const id = crypto.randomUUID();
    const store = this.backups.store(gamer.id);
    const replace = plan.files.filter(file => file.action === 'replace');
    const writes = plan.files.filter(file => file.action !== 'unchanged');
    let preRestoreSession: string | null = null;
    if (replace.length) {
      hooks.progress({ phase: 'backup', done: 0, total: replace.length, path: replace[0].target });
      await hooks.step();
      if (hooks.cancelled()) fail(CANCELLED_EARLY);
      preRestoreSession = this.preRestore(plan, card, replace.map(file => onCard.get(file.target.toLowerCase())!), id, store);
      hooks.progress({ phase: 'backup', done: replace.length, total: replace.length, path: null });
    }

    // The pending record is published before the first card write; its result follows at the end.
    const record: SaveRestoreSummary = {
      id, gamerId: gamer.id, sourceGamerId: plan.sourceGamerId, lineId: plan.lineId, sessionId: plan.sessionId, title: plan.title,
      card: plan.card, mode: plan.mode, startedAt: nowIso(), finishedAt: null, status: 'incomplete', preRestoreSession, files: plan.files.length,
    };
    // A run with nothing to write records nothing (no journal, no result).
    if (writes.length) {
      store.restores.push(record);
      restoreOrder.set(record, ++this.sequence);
    }

    const outcomes = new Map<string, RestoreFileOutcome>(plan.files.map(file => [file.target, file.action === 'unchanged' ? 'unchanged' : 'notWritten']));
    const cardWrites = card.saveWrites ??= new Map<string, DemoCardSave>();
    const undo: { key: string; target: string; before: DemoCardSave | undefined }[] = [];
    let cancelled = false;
    for (const [index, file] of writes.entries()) {
      hooks.progress({ phase: 'restore', done: index, total: writes.length, path: file.target });
      await hooks.step();
      if (hooks.cancelled()) { cancelled = true; break; }
      const key = file.target.toLowerCase();
      undo.push({ key, target: file.target, before: cardWrites.get(key) });
      cardWrites.set(key, { file: { ...structuredClone(file.template), path: file.target, size: file.size, modifiedMs: Date.now() }, sha256: file.sha256 });
      outcomes.set(file.target, 'written');
    }

    let status: RestoreStatus;
    let message: string | null = null;
    if (cancelled) {
      for (const [index, item] of [...undo].reverse().entries()) {
        hooks.progress({ phase: 'rollback', done: index, total: undo.length, path: item.target });
        await hooks.step();
        if (item.before) cardWrites.set(item.key, item.before); else cardWrites.delete(item.key);
        outcomes.set(item.target, 'rolledBack');
      }
      hooks.progress({ phase: 'rollback', done: undo.length, total: undo.length, path: null });
      status = 'rolledBack';
      message = undo.length
        ? 'Save restore cancelled. Every file already written was put back as it was.'
        : 'Save restore cancelled before anything was written to the card.';
    } else {
      hooks.progress({ phase: 'restore', done: writes.length, total: writes.length, path: null });
      status = writes.length ? 'restored' : 'unchanged';
      if (!writes.length) message = 'The card already holds these contents. Nothing was written.';
    }
    record.status = status;
    record.finishedAt = nowIso();
    return {
      id, status, preRestoreSession, message,
      files: plan.files.map(file => ({ target: file.target, action: file.action, outcome: outcomes.get(file.target)!, message: null })),
    };
  }

  /** Captures the files a restore will replace into the destination gamer's history (session version 2). */
  private preRestore(plan: Plan, card: DemoCard, files: SaveFile[], restore: string, store: DemoGamerSaves): string {
    const startedAt = nowIso();
    const latest = new Map<string, { sha: string; session: string }>();
    for (const session of store.sessions) {
      for (const item of session.entries) {
        if (item.sha256) latest.set(lineage(session.card.cardId, item.profile, item.path), { sha: item.sha256, session: session.id });
      }
    }
    let bytesCopied = 0, blobsAdded = 0, blobsReused = 0;
    const entries = files.map(file => {
      const sha = demoCardSaveSha(card, file);
      const previous = latest.get(lineage(plan.cardId, file.profile, file.path));
      const reused = store.blobs.has(sha);
      store.blobs.add(sha);
      if (reused) blobsReused++; else { blobsAdded++; bytesCopied += file.size; }
      const item = sessionEntry(file, !previous ? 'new' : previous.sha === sha ? 'unchanged' : 'changed');
      return { ...item, sha256: sha, blobReused: reused, previousSession: previous?.session ?? null };
    });
    const counts: SessionCounts = { new: 0, changed: 0, unchanged: 0, failed: 0, missing: 0, notSelected: 0, notCopied: 0 };
    for (const item of entries) counts[item.outcome]++;
    const discovery = demoSaveDiscovery(card);
    const session: SaveBackupSession = {
      format: 'ROMnomicon-SaveSession', version: 2, id: crypto.randomUUID(), libraryId: plan.libraryId, gamerId: plan.gamerId,
      gamerSource: plan.gamerSource, card: plan.card,
      rule: discovery.rule && {
        id: discovery.rule.id, label: discovery.rule.label, verifiedRelease: discovery.rule.verifiedRelease,
        releaseVerified: discovery.rule.releaseVerified, cardVerified: discovery.rule.cardVerified,
      },
      catalogVersion: discovery.catalogVersion, startedAt, finishedAt: nowIso(), finishedMs: this.backups.nextFinishedMs(), status: 'complete',
      interruption: null, counts, bytesCopied, blobsAdded, blobsReused, warnings: [], entries, purpose: 'preRestore', restore,
    };
    store.sessions.push(session);
    return session.id;
  }
}
