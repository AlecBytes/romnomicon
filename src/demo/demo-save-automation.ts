/**
 * Simulated automatic save backups, retention, cleanup and storage checks for the
 * web demo, mirroring the desktop monitor in `src-tauri/src/saves_automation.rs`
 * and `core::saves::retention`. "Connections" come from `DemoMode.setCardConnected`
 * (and from confirming automatic backups on a connected card) instead of real
 * drives. Automatic backups use the same capture as manual ones with purpose
 * `automatic`; cleanup appends retention removals and deletes unreferenced
 * simulated blobs. Blob sizes are the sizes of the entries that name them.
 * Everything is in memory and resets with the seed.
 */
import type {
  AutoBackupAttempt, AutoBackupCardStatus, AutoBackupOutcome, CleanupReason, CleanupVersion, RetentionPolicy, SaveAutomationStatus,
  SaveCleanupPreview, SaveCleanupProgress, SaveCleanupReport, SaveIntegrityProgress, SaveIntegrityReport, SaveStorageReport,
} from '../backend/save-automation';
import { DEFAULT_RETENTION, MAX_RETENTION_DAYS, MAX_RETENTION_VERSIONS, MIN_RETENTION_VERSIONS } from '../backend/save-automation';
import type { SaveBackupSession } from '../backend/save-backup';
import type { SaveDiscovery, SaveFile } from '../backend/save-discovery';
import type { DemoGamers } from './demo-gamers';
import type { DemoGamerSaves, DemoSaveBackups } from './demo-save-backups';
import type { DemoSavesLibrary } from './demo-saves-library';
import { demoSaveDiscovery } from './demo-saves';
import { nowIso, type DemoCard, type DemoState } from './demo-state';

const DAY_MS = 86_400_000;
const LISTED_VERSIONS = 500;
/** Give up waiting for another job after about ten minutes, like the desktop monitor. */
const QUEUE_LIMIT_MS = 10 * 60_000;

export const NEEDS_PREVIEW = 'Preview the cleanup for this policy first.';
export const REVIEW_AGAIN = 'Review the cleanup again.';
export const AMBIGUOUS_PROFILES = 'The card has more than one active save profile, so it needs a manual backup.';
export const NO_SAVES = 'No saves found on the card.';
export const BUSY_TOO_LONG = 'Another job kept the card busy.';
export const CARD_REMOVED = 'The card was removed during the backup. Files copied before then are kept.';

const discoverySkips: Partial<Record<SaveDiscovery['status'], string>> = {
  needsConfiguration: 'This card keeps its save folders in RetroArch settings, which automatic backups cannot read yet.',
  unsupported: 'No save layout is verified for this card\'s firmware yet.',
  unknownFirmware: 'The card has no firmware in its details. Edit the card details and choose its firmware first.',
  noSaveFolders: 'None of the save folders this firmware uses exist on the card yet.',
  inaccessible: 'The card\'s save folders could not be read safely.',
};

function fail(message: string): never {
  throw message;
}

/** What the backend lends the automation: timing, job tracking and the "another job is running" check. */
export interface DemoAutomationHooks {
  pause: (ms: number) => Promise<void>;
  stepMs: () => number;
  /** A manual backup, restore or other save job holds the card or library. */
  busy: () => boolean;
  /** Registers a running job so manual work waits; `cancelled` follows `cancel_save_maintenance` / reset. */
  startJob: (kind: string, id: string | number) => { cancelled: () => boolean; done: () => void };
}

/** One version as retention sees it. */
interface PlannedVersion {
  gamerId: string; lineId: string; key: string; title: string; session: SaveBackupSession; shas: string[]; size: number;
  hidden: boolean; latest: boolean; pinned: boolean;
}

/** One gamer's cleanup: retention removals per line and the contents nothing kept references any more. */
interface GamerPlan {
  gamerId: string;
  remove: { key: string; sessions: string[] }[];
  versions: CleanupVersion[];
  blobs: string[];
  bytes: number;
  keptPinned: number;
  keptLatest: number;
  incomplete: SaveCleanupPreview['incomplete'];
}

interface CardStatusRecord { lastAttempt: AutoBackupAttempt | null; lastSuccess: AutoBackupAttempt | null; }

export class DemoSaveAutomation {
  /** Library ID → policy (local app settings per library on the desktop). */
  private policies = new Map<string, RetentionPolicy>();
  /** `libraryId|cardId` → last attempt and success (the local card binding on the desktop). */
  private records = new Map<string, CardStatusRecord>();
  /** Card ID → in-memory monitor state. */
  private states = new Map<string, AutoBackupCardStatus['state']>();
  /** Latest preview: bound to the library, the limits and the exact removal + blob sets. */
  private preview: { token: string | null; libraryId: string; maxVersions: number | null; maxAgeDays: number | null; signature: string } | null = null;
  private lastCleanup: SaveCleanupReport | null = null;
  /** Bumped on reset so attempts from before it stop quietly. */
  private generation = 0;
  private attempts = new Set<Promise<void>>();
  private cleaning = false;

  constructor(
    private readonly state: DemoState,
    private readonly gamers: DemoGamers,
    private readonly backups: DemoSaveBackups,
    private readonly history: DemoSavesLibrary,
    private readonly hooks: DemoAutomationHooks,
  ) {}

  reset() {
    this.generation++;
    this.policies.clear();
    this.records.clear();
    this.states.clear();
    this.preview = null;
    this.lastCleanup = null;
    this.attempts.clear();
    this.cleaning = false;
  }

  /** Resolves when every automatic attempt started so far has finished (tests and the demo controls). */
  async idle() {
    while (this.attempts.size) await Promise.all([...this.attempts]);
  }

  // ----- Status -----

  private pauseReason(): string | null {
    if (!this.state.library) return 'No managed library is open.';
    const overview = this.gamers.overview();
    if (overview.state === 'foreignLibrary') return 'The library\'s Saves catalog belongs to another library. Review it in Settings > Gamers.';
    if (overview.state !== 'ready') return 'The library has no Saves catalog yet. Add a gamer in Settings first.';
    return null;
  }

  private record(cardId: string) {
    const key = `${this.state.library?.id}|${cardId}`;
    let record = this.records.get(key);
    if (!record) this.records.set(key, record = { lastAttempt: null, lastSuccess: null });
    return record;
  }

  status(): SaveAutomationStatus {
    const library = this.state.library;
    const reason = this.pauseReason();
    const cards: AutoBackupCardStatus[] = [];
    if (library) {
      for (const card of this.state.cards) {
        const cardId = card.record?.cardId;
        if (!cardId || !card.registered) continue;
        const enabled = (this.gamers.cardGamer(card)?.autoBackup ?? 'off') !== 'off';
        const record = this.records.get(`${library.id}|${cardId}`);
        if (!enabled && !record?.lastAttempt) continue;
        cards.push({
          cardId, cardName: card.record!.name, enabled, state: this.cardState(card, cardId),
          lastAttempt: record?.lastAttempt ?? null, lastSuccess: record?.lastSuccess ?? null,
        });
      }
    }
    return {
      monitor: reason ? 'paused' : 'running', pauseReason: reason, libraryId: library?.id ?? null, cards, lastCleanup: this.lastCleanup,
    };
  }

  /** A handled connection ends when the card is removed or ejected. */
  private cardState(card: DemoCard, cardId: string): AutoBackupCardStatus['state'] {
    const state = this.states.get(cardId) ?? 'idle';
    return state === 'waitingForConnection' && !card.mounted ? 'idle' : state;
  }

  // ----- Connections -----

  /** `DemoMode.setCardConnected`: removal ends the connection; inserting a `ready` card queues one attempt. */
  setConnected(cardId: string, connected: boolean) {
    const card = this.state.cardById(cardId);
    if (!card?.registered) fail('That card is not in this PC\'s card list.');
    if (!connected) {
      if (!card.mounted) fail('This card is already removed.');
      card.lastAvailable = this.state.available(card);
      card.mounted = false;
      if (this.states.get(cardId) !== 'running') this.states.set(cardId, 'idle');
      return;
    }
    if (!card.volume) fail('This card has no simulated drive in the demo, so it cannot be inserted.');
    if (card.mounted) fail('This card is already inserted.');
    card.mounted = true;
    card.lastAvailable = this.state.available(card);
    if (!this.pauseReason() && this.gamers.cardGamer(card)?.autoBackup === 'ready') this.queue(card);
    else this.states.set(cardId, 'idle');
  }

  /** Confirming automatic backups on a card that is connected right now counts as its connection. */
  confirmed(cardId: string) {
    const card = this.state.cardById(cardId);
    if (card?.mounted && !this.pauseReason() && this.gamers.cardGamer(card)?.autoBackup === 'ready') this.queue(card);
  }

  /** Mirrors `retry_auto_backup`: one attempt now, refused with the reason when the card is not ready. */
  retry(cardId: string): SaveAutomationStatus {
    const card = this.state.cardById(cardId);
    if (!card?.registered || !card.record) fail('That card is not in this PC\'s card list.');
    const reason = this.pauseReason();
    if (reason) fail(reason);
    const skip = this.ineligible(card);
    if (skip) fail(skip);
    const current = this.states.get(cardId);
    if (current === 'queued' || current === 'running') fail('An automatic backup of this card is already waiting or running.');
    this.queue(card);
    return this.status();
  }

  private queue(card: DemoCard) {
    const cardId = card.record!.cardId;
    this.states.set(cardId, 'queued');
    const generation = this.generation;
    const attempt = this.attempt(card, generation).finally(() => this.attempts.delete(attempt));
    this.attempts.add(attempt);
  }

  /** Why the card cannot be backed up automatically right now, or null. */
  private ineligible(card: DemoCard): string | null {
    const gamer = this.gamers.cardGamer(card);
    switch (gamer?.autoBackup ?? 'off') {
      case 'off': return 'Automatic backups are off for this card.';
      case 'needsConfirmation': return 'The card identity changed since automatic backups were allowed. Confirm them again on the SD Cards page.';
      case 'blocked': return gamer?.shared
        ? 'Shared cards are manual only, so automatic backups stay off.'
        : 'Automatic backups are blocked until the card identity and gamer are valid.';
    }
    if (!card.mounted || !card.volume) return 'The card is not connected.';
    return null;
  }

  private async attempt(card: DemoCard, generation: number) {
    const cardId = card.record!.cardId;
    const libraryId = this.state.library?.id;
    const identity = card.volume?.identity;
    const stale = () => generation !== this.generation;
    // Queued while another card or library job runs; bounded.
    const queuedAt = Date.now();
    await this.hooks.pause(this.hooks.stepMs());
    while (!stale() && (this.hooks.busy() || this.cleaning)) {
      if (Date.now() - queuedAt > QUEUE_LIMIT_MS) {
        this.finish(cardId, generation, { outcome: 'skipped', reason: BUSY_TOO_LONG, session: null, gamerId: null });
        return;
      }
      await this.hooks.pause(Math.max(this.hooks.stepMs() * 4, 50));
    }
    if (stale()) return;
    const paused = this.pauseReason();
    const skip = paused ?? (this.state.library?.id !== libraryId ? 'The active library changed.' : null)
      ?? this.ineligible(card) ?? (card.volume?.identity !== identity ? 'The card changed since it was connected.' : null);
    const gamerId = this.gamers.cardGamer(card)?.gamerId ?? null;
    if (skip) {
      this.finish(cardId, generation, { outcome: 'skipped', reason: skip, session: null, gamerId });
      return;
    }
    const discovery = demoSaveDiscovery(card);
    if (discovery.status !== 'scanned' || !discovery.rule) {
      this.finish(cardId, generation, {
        outcome: 'skipped', reason: discoverySkips[discovery.status] ?? 'The card\'s save folders could not be read.', session: null, gamerId,
      });
      return;
    }
    const selection = selectActive(discovery);
    if (typeof selection === 'string') {
      this.finish(cardId, generation, { outcome: 'skipped', reason: selection, session: null, gamerId });
      return;
    }
    this.states.set(cardId, 'running');
    const job = this.hooks.startJob('backup', `automatic:${cardId}`);
    let session: SaveBackupSession;
    try {
      session = await this.backups.runAutomatic(card, gamerId!, discovery, selection, {
        step: () => this.hooks.pause(this.hooks.stepMs()),
        cancelled: () => stale() || job.cancelled() || !card.mounted || card.volume?.identity !== identity,
        stopReason: () => (!card.mounted || card.volume?.identity !== identity ? CARD_REMOVED : null),
        progress: () => {},
      });
    } catch (error) {
      job.done();
      if (!stale()) this.finish(cardId, generation, { outcome: 'failed', reason: String(error), session: null, gamerId });
      return;
    }
    job.done();
    if (stale()) return;
    const changed = session.counts.new + session.counts.changed > 0;
    const outcome: AutoBackupOutcome = session.status === 'complete' ? changed ? 'backedUp' : 'unchanged' : session.status;
    this.finish(cardId, generation, { outcome, reason: session.interruption, session: session.id, gamerId });
    if (session.status === 'complete') this.afterBackup(gamerId!);
  }

  private finish(cardId: string, generation: number, result: { outcome: AutoBackupOutcome; reason: string | null; session: string | null; gamerId: string | null }) {
    if (generation !== this.generation) return;
    const attempt: AutoBackupAttempt = { at: nowIso(), outcome: result.outcome, reason: result.reason, sessionId: result.session, gamerId: result.gamerId };
    const record = this.record(cardId);
    record.lastAttempt = attempt;
    if (result.outcome === 'backedUp' || result.outcome === 'unchanged') record.lastSuccess = attempt;
    const card = this.state.cardById(cardId);
    this.states.set(cardId, card?.mounted ? 'waitingForConnection' : 'idle');
  }

  /** After a complete automatic or manual backup: apply the approved policy for that gamer when automatic cleanup is on. */
  afterBackup(gamerId: string) {
    const library = this.state.library;
    if (!library || this.cleaning) return;
    const policy = this.policy();
    if (!policy.autoCleanup) return;
    const plan = this.plan(policy, gamerId);
    this.lastCleanup = this.apply(plan);
  }

  // ----- Policy -----

  policy(): RetentionPolicy {
    const library = this.state.library ?? fail('Create or open a managed library first.');
    return { ...(this.policies.get(library.id) ?? DEFAULT_RETENTION) };
  }

  setPolicy(policy: RetentionPolicy, cleanupToken: string | null): RetentionPolicy {
    const library = this.state.library ?? fail('Create or open a managed library first.');
    validatePolicy(policy);
    const current = this.policy();
    if (policy.autoCleanup && !(current.autoCleanup && !tighter(policy, current))) {
      const preview = this.preview;
      const matches = !!preview && preview.libraryId === library.id && preview.maxVersions === policy.maxVersions
        && preview.maxAgeDays === policy.maxAgeDays && preview.token === cleanupToken;
      if (!matches) fail(NEEDS_PREVIEW);
    }
    // Saving a policy never deletes anything.
    const saved: RetentionPolicy = { maxVersions: policy.maxVersions, maxAgeDays: policy.maxAgeDays, autoCleanup: policy.autoCleanup };
    this.policies.set(library.id, saved);
    return { ...saved };
  }

  // ----- Retention plan -----

  private catalogGamers() {
    const overview = this.gamers.overview();
    if (overview.state === 'foreignLibrary') fail('The library\'s Saves catalog belongs to another library. Review it in Settings > Gamers.');
    return overview.state === 'ready' ? overview.gamers : [];
  }

  private store(gamerId: string): DemoGamerSaves | null {
    return this.state.saveBackups.get(this.state.library!.root.toLowerCase())?.get(gamerId) ?? null;
  }

  /** Byte size of each blob, from the entries that name it. */
  private sizes(store: DemoGamerSaves) {
    const sizes = new Map<string, number>();
    for (const session of store.sessions) {
      for (const entry of session.entries) if (entry.sha256 && entry.size !== null) sizes.set(entry.sha256, entry.size);
    }
    return sizes;
  }

  private plan(policy: RetentionPolicy, only: string | null = null): GamerPlan[] {
    this.state.library ?? fail('Create or open a managed library first.');
    const now = Date.now();
    const plans: GamerPlan[] = [];
    for (const gamer of this.catalogGamers()) {
      if (only && gamer.id !== only) continue;
      const store = this.store(gamer.id);
      if (!store) continue;
      const sizes = this.sizes(store);
      // Pre-restore originals of restores that failed or never finished stay protected.
      const protectedSessions = new Set(store.restores
        .filter(restore => (restore.status === 'failed' || restore.status === 'incomplete') && restore.preRestoreSession)
        .map(restore => restore.preRestoreSession!));
      const plan: GamerPlan = { gamerId: gamer.id, remove: [], versions: [], blobs: [], bytes: 0, keptPinned: 0, keptLatest: 0, incomplete: [] };
      const referenced = new Set<string>();
      const covered = new Set<string>();
      const hiddenVersions: PlannedVersion[] = [];
      for (const line of this.history.retentionLines(gamer.id)) {
        const versions: PlannedVersion[] = line.versions.map(version => {
          covered.add(version.session.id);
          const shas = [version.entry.sha256!, ...version.companions];
          return {
            gamerId: gamer.id, lineId: line.lineId, key: line.key, title: line.title, session: version.session, shas,
            size: shas.reduce((sum, sha) => sum + (sizes.get(sha) ?? 0), 0),
            hidden: version.hidden, latest: version.latest, pinned: version.pinned,
          };
        });
        const visible = versions.filter(version => !version.hidden).reverse();
        hiddenVersions.push(...versions.filter(version => version.hidden));
        const removing: string[] = [];
        visible.forEach((version, index) => {
          const reason: CleanupReason | null = policy.maxVersions !== null && index >= policy.maxVersions ? 'count'
            : policy.maxAgeDays !== null && version.session.finishedMs < now - policy.maxAgeDays * DAY_MS ? 'age' : null;
          const keep = version.latest || version.pinned || protectedSessions.has(version.session.id);
          if (reason && !keep) {
            removing.push(version.session.id);
            plan.versions.push(cleanupVersion(version, reason));
            return;
          }
          if (reason && version.latest) plan.keptLatest++;
          else if (reason && version.pinned) plan.keptPinned++;
          for (const sha of version.shas) referenced.add(sha);
          const missing = version.shas.filter(sha => !store.blobs.has(sha));
          if (missing.length) {
            plan.incomplete.push({
              lineId: version.lineId, sessionId: version.session.id, title: version.title,
              message: missing.includes(version.shas[0])
                ? 'This version\'s save file is missing from storage. It is kept and flagged.'
                : 'A companion file of this version is missing from storage. It is kept and flagged.',
            });
          }
        });
        if (removing.length) plan.remove.push({ key: line.key, sessions: removing });
      }
      // Defensive: every captured entry of a session no line covers, and the protected pre-restore originals.
      for (const session of store.sessions) {
        if (covered.has(session.id) && !protectedSessions.has(session.id)) continue;
        for (const entry of session.entries) if (entry.sha256) referenced.add(entry.sha256);
      }
      // Versions hidden earlier are listed while their contents are still stored and no longer needed.
      for (const version of hiddenVersions) {
        if (version.shas.some(sha => store.blobs.has(sha) && !referenced.has(sha))) plan.versions.push(cleanupVersion(version, 'removed'));
      }
      plan.blobs = [...store.blobs].filter(sha => /^[0-9a-f]{64}$/.test(sha) && !referenced.has(sha)).sort();
      plan.bytes = plan.blobs.reduce((sum, sha) => sum + (sizes.get(sha) ?? 0), 0);
      plans.push(plan);
    }
    return plans;
  }

  previewCleanup(policy: RetentionPolicy): SaveCleanupPreview {
    const library = this.state.library ?? fail('Create or open a managed library first.');
    validatePolicy(policy);
    const plans = this.plan(policy);
    const versions = plans.flatMap(plan => plan.versions).sort((a, b) => b.capturedAt.localeCompare(a.capturedAt) || a.title.localeCompare(b.title));
    const blobs = plans.reduce((sum, plan) => sum + plan.blobs.length, 0);
    const token = versions.length || blobs ? crypto.randomUUID() : null;
    this.preview = { token, libraryId: library.id, maxVersions: policy.maxVersions, maxAgeDays: policy.maxAgeDays, signature: signature(plans) };
    return {
      token, policy: { ...policy }, versions: versions.slice(0, LISTED_VERSIONS), versionCount: versions.length, blobs,
      bytes: plans.reduce((sum, plan) => sum + plan.bytes, 0),
      keptPinned: plans.reduce((sum, plan) => sum + plan.keptPinned, 0), keptLatest: plans.reduce((sum, plan) => sum + plan.keptLatest, 0),
      incomplete: plans.flatMap(plan => plan.incomplete),
    };
  }

  /** Mirrors `run_save_cleanup`: revalidates the reviewed sets, writes the removals first, then deletes contents. */
  async runCleanup(token: string, jobId: number, progress: (update: SaveCleanupProgress) => void): Promise<SaveCleanupReport> {
    const library = this.state.library ?? fail('Create or open a managed library first.');
    const preview = this.preview;
    if (!token || !preview || preview.token !== token || preview.libraryId !== library.id) fail(REVIEW_AGAIN);
    if (this.cleaning || this.hooks.busy()) fail('Another save job is running. Try again when it finishes.');
    const policy: RetentionPolicy = { maxVersions: preview.maxVersions, maxAgeDays: preview.maxAgeDays, autoCleanup: false };
    const plans = this.plan(policy);
    if (signature(plans) !== preview.signature) fail(REVIEW_AGAIN);
    this.preview = null;
    this.cleaning = true;
    const job = this.hooks.startJob('maintenance', jobId);
    try {
      return await this.applySteps(plans, job.cancelled, progress);
    } finally {
      job.done();
      this.cleaning = false;
    }
  }

  /** Synchronous cleanup after a backup (no progress, not cancellable). */
  private apply(plans: GamerPlan[]): SaveCleanupReport {
    const report: SaveCleanupReport = { at: nowIso(), versionsRemoved: 0, blobsDeleted: 0, bytesFreed: 0, issues: [] };
    for (const plan of plans) {
      for (const item of plan.remove) {
        this.history.removeForRetention(plan.gamerId, item.key, item.sessions);
        report.versionsRemoved += item.sessions.length;
      }
      const store = this.store(plan.gamerId)!;
      const sizes = this.sizes(store);
      for (const sha of plan.blobs) {
        if (store.blobs.delete(sha)) { report.blobsDeleted++; report.bytesFreed += sizes.get(sha) ?? 0; }
      }
    }
    return report;
  }

  private async applySteps(plans: GamerPlan[], cancelled: () => boolean, progress: (update: SaveCleanupProgress) => void) {
    const report: SaveCleanupReport = { at: nowIso(), versionsRemoved: 0, blobsDeleted: 0, bytesFreed: 0, issues: [] };
    const edits = plans.flatMap(plan => plan.remove.map(item => ({ gamerId: plan.gamerId, ...item })));
    const blobs = plans.flatMap(plan => plan.blobs.map(sha => ({ gamerId: plan.gamerId, sha })));
    // Edits are written before any content is deleted, so a stop never leaves a visible version without its contents.
    for (const [index, edit] of edits.entries()) {
      progress({ phase: 'versions', done: index, total: edits.length });
      await this.hooks.pause(this.hooks.stepMs());
      if (cancelled()) {
        if (!report.versionsRemoved) fail('Cleanup cancelled. Nothing was removed.');
        report.issues.push('Cleanup was cancelled. Versions already removed stay hidden; their contents are deleted by the next cleanup.');
        return report;
      }
      this.history.removeForRetention(edit.gamerId, edit.key, edit.sessions);
      report.versionsRemoved += edit.sessions.length;
    }
    progress({ phase: 'versions', done: edits.length, total: edits.length });
    const sizes = new Map(plans.map(plan => [plan.gamerId, this.sizes(this.store(plan.gamerId)!)]));
    for (const [index, blob] of blobs.entries()) {
      progress({ phase: 'contents', done: index, total: blobs.length });
      await this.hooks.pause(this.hooks.stepMs());
      if (cancelled()) {
        if (!report.versionsRemoved && !report.blobsDeleted) fail('Cleanup cancelled. Nothing was removed.');
        report.issues.push('Cleanup was cancelled. The remaining unused contents are deleted by the next cleanup.');
        return report;
      }
      const store = this.store(blob.gamerId)!;
      if (store.blobs.delete(blob.sha)) { report.blobsDeleted++; report.bytesFreed += sizes.get(blob.gamerId)?.get(blob.sha) ?? 0; }
    }
    progress({ phase: 'contents', done: blobs.length, total: blobs.length });
    return report;
  }

  // ----- Storage report and integrity check (read-only) -----

  storageReport(): SaveStorageReport {
    this.state.library ?? fail('Create or open a managed library first.');
    const gamers = this.catalogGamers().map(gamer => {
      const store = this.store(gamer.id);
      const sizes = store ? this.sizes(store) : new Map<string, number>();
      const named = new Set(store?.sessions.flatMap(session => session.entries.map(entry => entry.sha256).filter(Boolean)) ?? []);
      const blobs = [...store?.blobs ?? []];
      const unreferenced = blobs.filter(sha => !named.has(sha));
      const versions = store ? this.history.retentionLines(gamer.id).reduce((sum, line) => sum + line.versions.filter(item => !item.hidden).length, 0) : 0;
      return {
        gamerId: gamer.id, name: gamer.name, archived: gamer.archived, sessions: store?.sessions.length ?? 0, versions,
        blobs: blobs.length, bytes: blobs.reduce((sum, sha) => sum + (sizes.get(sha) ?? 0), 0),
        unreferencedBlobs: unreferenced.length, unreferencedBytes: unreferenced.reduce((sum, sha) => sum + (sizes.get(sha) ?? 0), 0),
      };
    });
    return { gamers, totalBytes: gamers.reduce((sum, gamer) => sum + gamer.bytes, 0), issues: [] };
  }

  async verify(jobId: number, progress: (update: SaveIntegrityProgress) => void): Promise<SaveIntegrityReport> {
    this.state.library ?? fail('Create or open a managed library first.');
    if (this.cleaning) fail('A cleanup is running. Check stored saves when it finishes.');
    const job = this.hooks.startJob('maintenance', jobId);
    try {
      const report: SaveIntegrityReport = { checked: 0, damaged: [], missing: [], unreferenced: 0, issues: [] };
      const work = this.catalogGamers().map(gamer => ({ gamer, store: this.store(gamer.id) }));
      const total = work.reduce((sum, item) => sum + (item.store?.blobs.size ?? 0), 0);
      for (const { gamer, store } of work) {
        if (!store) continue;
        const named = new Set(store.sessions.flatMap(session => session.entries.map(entry => entry.sha256).filter(Boolean)));
        for (const sha of [...store.blobs].sort()) {
          progress({ done: report.checked, total });
          if (report.checked % 4 === 0) await this.hooks.pause(this.hooks.stepMs());
          if (job.cancelled()) fail('Storage check cancelled. Nothing was changed.');
          report.checked++;
          if (!named.has(sha)) report.unreferenced++;
        }
        // Contents a visible version needs that are not stored.
        const missing = new Map<string, Set<string>>();
        for (const line of this.history.retentionLines(gamer.id)) {
          for (const version of line.versions.filter(item => !item.hidden)) {
            for (const sha of [version.entry.sha256!, ...version.companions]) {
              if (!store.blobs.has(sha)) missing.set(sha, (missing.get(sha) ?? new Set()).add(line.lineId));
            }
          }
        }
        for (const [sha, lines] of missing) report.missing.push({ gamerId: gamer.id, sha256: sha, lineIds: [...lines] });
      }
      progress({ done: report.checked, total });
      return report;
    } finally {
      job.done();
    }
  }
}

function cleanupVersion(version: PlannedVersion, reason: CleanupReason): CleanupVersion {
  return {
    gamerId: version.gamerId, lineId: version.lineId, sessionId: version.session.id, title: version.title, cardName: version.session.card.name,
    capturedAt: version.session.finishedAt, size: version.size, reason,
  };
}

function signature(plans: GamerPlan[]) {
  return JSON.stringify(plans.map(plan => [plan.gamerId, plan.remove, plan.versions.map(item => `${item.lineId}#${item.sessionId}`), plan.blobs]));
}

export function validatePolicy(policy: RetentionPolicy) {
  const { maxVersions, maxAgeDays } = policy;
  if (maxVersions !== null && (!Number.isInteger(maxVersions) || maxVersions < MIN_RETENTION_VERSIONS || maxVersions > MAX_RETENTION_VERSIONS)) {
    fail(`Keep between ${MIN_RETENTION_VERSIONS} and ${MAX_RETENTION_VERSIONS} versions per save, or keep every version.`);
  }
  if (maxAgeDays !== null && (!Number.isInteger(maxAgeDays) || maxAgeDays < 1 || maxAgeDays > MAX_RETENTION_DAYS)) {
    fail(`Choose an age limit between 1 and ${MAX_RETENTION_DAYS} days, or no age limit.`);
  }
}

/** Whether `next` would remove anything `current` keeps. */
function tighter(next: RetentionPolicy, current: RetentionPolicy) {
  const fewer = next.maxVersions !== null && (current.maxVersions === null || next.maxVersions < current.maxVersions);
  const younger = next.maxAgeDays !== null && (current.maxAgeDays === null || next.maxAgeDays < current.maxAgeDays);
  return fewer || younger;
}

/**
 * The automatic selection: every discovered file in active profiles only. More than one active profile for the
 * same location family is ambiguous, and an empty selection is skipped.
 */
export function selectActive(discovery: SaveDiscovery): SaveFile[] | string {
  const locations = new Map(discovery.locations.map(location => [location.id, location]));
  const active = discovery.files.filter(file => file.subprofile !== 'inactive' && locations.get(file.location)?.subprofile !== 'inactive');
  const profiles = new Map<string, Set<string>>();
  for (const file of active) {
    const family = locations.get(file.location)?.family ?? file.location;
    profiles.set(family, (profiles.get(family) ?? new Set()).add(file.profile ?? '-'));
  }
  if ([...profiles.values()].some(set => set.size > 1)) return AMBIGUOUS_PROFILES;
  return active.length ? active : NO_SAVES;
}
