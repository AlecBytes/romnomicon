import type { RetentionPolicy } from '../backend/save-automation';
import type { SaveDiscovery, SaveFile, SaveLocationReport } from '../backend/save-discovery';
import { DemoBackend } from './demo-backend';
import { AMBIGUOUS_PROFILES, CARD_REMOVED, NEEDS_PREVIEW, NO_SAVES, REVIEW_AGAIN, selectActive } from './demo-save-automation';
import { FORGOTTEN_CARDS, SEED_GAMERS } from './demo-saves-seed';
import { DemoState } from './demo-state';

const instant = { latencyMs: 0, stepMs: 0 };
const { alex: ALEX, riley: RILEY, lou: LOU } = SEED_GAMERS;
const SAM = '3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c03';
const ONION = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b01';
const MINUI = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b02';
const RETROID = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b04';
const GOLD = 'Pokemon - Gold Version (USA, Europe) (SGB Enhanced) (GB Compatible)';
const session = (n: number) => `5e55a0de-0000-4000-8000-${String(n).padStart(12, '0')}`;
const backend = (timing = instant) => new DemoBackend(new DemoState(), timing, (async () => new Response(null, { status: 404 })) as unknown as typeof fetch);
const policy = (maxVersions: number | null, maxAgeDays: number | null = null, autoCleanup = false): RetentionPolicy => ({ maxVersions, maxAgeDays, autoCleanup });
const noProgress = () => {};
const plain = { custom: [], retroarch: null, verifyRoms: false };

async function allow(demo: DemoBackend, cardId = ONION, gamerId = RILEY) {
  await demo.call('set_card_gamer', { cardId, gamerId, shared: false, autoBackup: true });
  await demo.automationIdle();
}

async function cardStatus(demo: DemoBackend, cardId = ONION) {
  return (await demo.call('save_automation_status')).cards.find(card => card.cardId === cardId);
}

async function goldLine(demo: DemoBackend) {
  const line = (await demo.call('list_saves')).lines.find(item => item.gamerId === ALEX && item.cardId === FORGOTTEN_CARDS.oldMiyoo && item.title === GOLD && item.kind === 'save');
  if (!line) throw new Error('Gold line missing');
  return line;
}

async function until(check: () => Promise<boolean>) {
  for (let i = 0; i < 400; i++) {
    if (await check()) return;
    await new Promise(resolve => setTimeout(resolve, 2));
  }
  throw new Error('Timed out');
}

describe('DemoBackend automatic backups', () => {
  it('starts with no opt-in, and confirming on a connected card backs it up once with purpose automatic', async () => {
    const demo = backend();
    const initial = await demo.call('save_automation_status');
    expect(initial).toMatchObject({ monitor: 'running', pauseReason: null, cards: [], lastCleanup: null });

    await allow(demo);
    const status = (await cardStatus(demo))!;
    expect(status).toMatchObject({ enabled: true, state: 'waitingForConnection', cardName: 'Miyoo Mini Plus - Main' });
    expect(status.lastAttempt).toMatchObject({ outcome: 'backedUp', gamerId: RILEY, reason: null });
    expect(status.lastSuccess).toEqual(status.lastAttempt);

    const history = await demo.call('card_save_backups', { cardId: ONION });
    expect(history.sessions.map(item => [item.purpose, item.gamerSource, item.status])).toEqual([['automatic', 'assigned', 'complete']]);
    const full = await demo.call('save_session', { gamerId: RILEY, sessionId: status.lastAttempt!.sessionId! });
    expect(full.version).toBe(2);
    expect(full.counts.notSelected).toBe(0);
    const overview = await demo.call('list_saves');
    expect(overview.sessions.find(item => item.id === full.id)?.purpose).toBe('automatic');
  });

  it('handles each connection once: removing ends it, inserting a ready card runs one more attempt', async () => {
    const demo = backend();
    await allow(demo);
    await demo.setCardConnected(ONION, false);
    expect((await cardStatus(demo))?.state).toBe('idle');
    expect((await demo.call('list_cards')).cards.find(card => card.cardId === ONION)?.status).toBe('disconnected');
    await expect(demo.setCardConnected(ONION, false)).rejects.toBe('This card is already removed.');

    await demo.setCardConnected(ONION, true);
    await demo.automationIdle();
    const status = (await cardStatus(demo))!;
    expect(status.state).toBe('waitingForConnection');
    expect(status.lastAttempt?.outcome).toBe('unchanged');
    expect((await demo.call('card_save_backups', { cardId: ONION })).sessions).toHaveLength(2);

    // A card without a simulated drive cannot be inserted.
    await expect(demo.setCardConnected(RETROID, true)).rejects.toContain('no simulated drive');
  });

  it('never backs up cards that are off, shared or unassigned, and archiving turns it off', async () => {
    const demo = backend();
    await demo.setCardConnected(MINUI, false);
    await demo.setCardConnected(MINUI, true);
    await demo.automationIdle();
    expect(await cardStatus(demo, MINUI)).toBeUndefined();
    await expect(demo.call('retry_auto_backup', { cardId: MINUI })).rejects.toBe('Automatic backups are off for this card.');
    await expect(demo.call('set_card_gamer', { cardId: MINUI, gamerId: ALEX, shared: true, autoBackup: true }))
      .rejects.toBe('Shared cards are manual only, so automatic backups stay off.');
    await expect(demo.call('set_card_gamer', { cardId: MINUI, gamerId: null, shared: false, autoBackup: true }))
      .rejects.toBe('Choose a gamer before allowing automatic backups.');

    await allow(demo);
    await demo.call('archive_gamer', { id: RILEY });
    const status = (await cardStatus(demo))!;
    expect(status.enabled).toBe(false);
    await expect(demo.call('retry_auto_backup', { cardId: ONION })).rejects.toBe('Automatic backups are off for this card.');
    await demo.setCardConnected(ONION, false);
    await demo.setCardConnected(ONION, true);
    await demo.automationIdle();
    expect((await demo.call('card_save_backups', { cardId: ONION })).sessions).toHaveLength(1);
  });

  it('retries on request, refusing a disconnected card with the reason', async () => {
    const demo = backend();
    await allow(demo);
    const status = await demo.call('retry_auto_backup', { cardId: ONION });
    expect(['queued', 'running']).toContain(status.cards.find(card => card.cardId === ONION)?.state);
    await demo.automationIdle();
    expect((await cardStatus(demo))?.lastAttempt?.outcome).toBe('unchanged');
    await demo.setCardConnected(ONION, false);
    await expect(demo.call('retry_auto_backup', { cardId: ONION })).rejects.toBe('The card is not connected.');
  });

  it('waits while a manual backup runs, then backs up', async () => {
    const demo = backend({ latencyMs: 0, stepMs: 10 });
    await demo.call('set_card_gamer', { cardId: ONION, gamerId: RILEY, shared: false, autoBackup: true });
    await demo.automationIdle();
    const preview = await demo.call('preview_save_backup', { cardId: ONION, gamerId: SAM, request: plain, jobId: 1 });
    const manual = demo.call('run_save_backup', {
      planId: preview.planId, gamerId: SAM, selected: preview.discovery.files.map(file => file.path), jobId: 2, progress: noProgress,
    });
    await new Promise(resolve => setTimeout(resolve, 6));
    await demo.call('retry_auto_backup', { cardId: ONION });
    await new Promise(resolve => setTimeout(resolve, 10));
    expect((await cardStatus(demo))?.state).toBe('queued');
    await manual;
    await demo.automationIdle();
    expect((await cardStatus(demo))?.lastAttempt?.outcome).toBe('unchanged');
  });

  it('records an honest interruption when the card is removed during a backup', async () => {
    const demo = backend({ latencyMs: 0, stepMs: 10 });
    await demo.call('set_card_gamer', { cardId: ONION, gamerId: RILEY, shared: false, autoBackup: true });
    await until(async () => (await cardStatus(demo))?.state === 'running');
    await new Promise(resolve => setTimeout(resolve, 6));
    await demo.setCardConnected(ONION, false);
    await demo.automationIdle();
    const attempt = (await cardStatus(demo))!.lastAttempt!;
    expect(['interrupted', 'failed']).toContain(attempt.outcome);
    expect(attempt.reason).toContain('The card was removed during the backup.');
    expect((await cardStatus(demo))!.lastSuccess).toBeNull();
    if (attempt.outcome === 'interrupted') expect(attempt.reason).toBe(CARD_REMOVED);
  });

  it('selects active profiles only and skips ambiguous or empty cards', () => {
    const location = (id: string, profile: string | null, subprofile: string | null): SaveLocationReport => ({
      id, source: 'rule', root: id, family: 'save', layout: 'perCore', profile, subprofile, state: 'found', files: 1, skipped: 0, message: null,
    });
    const file = (path: string, locationId: string, profile: string | null, subprofile: string | null = null) =>
      ({ path, location: locationId, profile, subprofile } as SaveFile);
    const discovery = (locations: SaveLocationReport[], files: SaveFile[]) => ({ locations, files } as SaveDiscovery);
    const current = location('current', 'current', 'main');
    const guest = location('guest', 'guest', 'inactive');
    expect(selectActive(discovery([current, guest], [file('a', 'current', 'current', 'main'), file('b', 'guest', 'guest', 'inactive')])))
      .toEqual([file('a', 'current', 'current', 'main')]);
    expect(selectActive(discovery([current, location('second', 'second', 'main')], [file('a', 'current', 'current'), file('b', 'second', 'second')])))
      .toBe(AMBIGUOUS_PROFILES);
    expect(selectActive(discovery([guest], [file('b', 'guest', 'guest', 'inactive')]))).toBe(NO_SAVES);
  });

  it('pauses without a Saves catalog', async () => {
    const demo = backend();
    demo.state.gamerCatalogs.clear();
    expect(await demo.call('save_automation_status')).toMatchObject({ monitor: 'paused', cards: [] });
  });
});

describe('DemoBackend retention and cleanup', () => {
  it('validates policies and never deletes on save; automatic cleanup needs a preview of the same policy', async () => {
    const demo = backend();
    expect(await demo.call('retention_policy')).toEqual(policy(20));
    await expect(demo.call('set_retention_policy', { policy: policy(0), cleanupToken: null })).rejects.toContain('between 1 and 1000');
    await expect(demo.call('set_retention_policy', { policy: policy(1001), cleanupToken: null })).rejects.toContain('between 1 and 1000');
    await expect(demo.call('set_retention_policy', { policy: policy(5, 0), cleanupToken: null })).rejects.toContain('between 1 and 36500');
    await expect(demo.call('set_retention_policy', { policy: policy(2, null, true), cleanupToken: null })).rejects.toBe(NEEDS_PREVIEW);

    const before = (await demo.call('save_line', { lineId: (await goldLine(demo)).id })).versions.length;
    expect(await demo.call('set_retention_policy', { policy: policy(1), cleanupToken: null })).toEqual(policy(1));
    expect((await demo.call('save_line', { lineId: (await goldLine(demo)).id })).versions).toHaveLength(before);

    const other = await demo.call('preview_save_cleanup', { policy: policy(3) });
    await expect(demo.call('set_retention_policy', { policy: policy(2, null, true), cleanupToken: other.token })).rejects.toBe(NEEDS_PREVIEW);
    const preview = await demo.call('preview_save_cleanup', { policy: policy(2) });
    expect(await demo.call('set_retention_policy', { policy: policy(2, null, true), cleanupToken: preview.token })).toEqual(policy(2, null, true));
    // Loosening or turning it off needs no token.
    expect(await demo.call('set_retention_policy', { policy: policy(5, null, true), cleanupToken: null })).toEqual(policy(5, null, true));
    expect(await demo.call('set_retention_policy', { policy: policy(1), cleanupToken: null })).toEqual(policy(1));
  });

  it('previews whole versions beyond the limit and keeps the latest and pinned versions', async () => {
    const demo = backend();
    const preview = await demo.call('preview_save_cleanup', { policy: policy(2) });
    expect(preview.versions.map(item => [item.title, item.sessionId, item.reason])).toEqual([
      [GOLD, session(5), 'count'], [GOLD, session(3), 'count'],
    ]);
    expect(preview.versionCount).toBe(2);
    // The 4 October contents return in a kept version, so only the clock files and the 18 October save go.
    expect([preview.blobs, preview.bytes]).toEqual([3, 48 + 32_768 + 48]);
    expect([preview.keptPinned, preview.keptLatest, preview.incomplete]).toEqual([0, 0, []]);
    expect(preview.token).toEqual(expect.any(String));

    const line = await goldLine(demo);
    await demo.call('annotate_save_version', { lineId: line.id, sessionId: session(3), edit: { label: null, note: null, pinned: true } });
    const pinned = await demo.call('preview_save_cleanup', { policy: policy(2) });
    expect(pinned.versions.map(item => item.sessionId)).toEqual([session(5)]);
    expect(pinned.keptPinned).toBe(1);

    const aged = await demo.call('preview_save_cleanup', { policy: policy(null, 1) });
    expect(aged.keptLatest).toBeGreaterThan(0);
    expect(aged.versions.every(item => item.reason === 'age')).toBe(true);
    expect(aged.versions.some(item => item.sessionId === session(3) && item.title === GOLD)).toBe(false);

    const nothing = await demo.call('preview_save_cleanup', { policy: policy(null) });
    expect([nothing.token, nothing.versionCount, nothing.blobs]).toEqual([null, 0, 0]);
    expect(await demo.call('set_retention_policy', { policy: policy(null, null, true), cleanupToken: null })).toEqual(policy(null, null, true));
  });

  it('cleans up after revalidating: removals first, then unreferenced contents', async () => {
    const demo = backend();
    const preview = await demo.call('preview_save_cleanup', { policy: policy(2) });
    const phases: string[] = [];
    const report = await demo.call('run_save_cleanup', { token: preview.token!, jobId: 1, progress: update => phases.push(update.phase) });
    expect(report).toMatchObject({ versionsRemoved: 2, blobsDeleted: 3, bytesFreed: 32_864, issues: [] });
    expect(phases.indexOf('contents')).toBeGreaterThan(phases.lastIndexOf('versions'));
    const versions = (await demo.call('save_line', { lineId: (await goldLine(demo)).id })).versions.map(item => item.sessionId);
    expect(versions).toEqual([session(7), session(6)]);
    // The removal is an ordinary append-only edit with a reason.
    const edits = demo.state.saveBackups.get(demo.state.library!.root.toLowerCase())!.get(ALEX)!.edits;
    expect(edits.at(-1)?.change).toMatchObject({ type: 'remove', reason: 'retention', sessions: [session(5), session(3)] });
    await expect(demo.call('run_save_cleanup', { token: preview.token!, jobId: 2, progress: noProgress })).rejects.toBe(REVIEW_AGAIN);
    expect((await demo.call('preview_save_cleanup', { policy: policy(2) })).token).toBeNull();
  });

  it('refuses a cleanup whose sets changed since the review', async () => {
    const demo = backend();
    const preview = await demo.call('preview_save_cleanup', { policy: policy(2) });
    await demo.call('annotate_save_version', { lineId: (await goldLine(demo)).id, sessionId: session(5), edit: { label: null, note: null, pinned: true } });
    await expect(demo.call('run_save_cleanup', { token: preview.token!, jobId: 1, progress: noProgress })).rejects.toBe(REVIEW_AGAIN);
  });

  it('collects the contents of versions removed by hand, once', async () => {
    const demo = backend();
    const line = await goldLine(demo);
    const removal = await demo.call('preview_save_removal', { lineId: line.id, sessionIds: [session(5)] });
    await demo.call('remove_save_versions', { token: removal.token });
    const preview = await demo.call('preview_save_cleanup', { policy: policy(null) });
    expect(preview.versions.map(item => [item.sessionId, item.reason])).toEqual([[session(5), 'removed']]);
    expect(preview.blobs).toBe(2);
    await demo.call('run_save_cleanup', { token: preview.token!, jobId: 1, progress: noProgress });
    expect((await demo.call('preview_save_cleanup', { policy: policy(null) })).token).toBeNull();
  });

  it('flags kept versions with missing companions and keeps pre-restore originals of unfinished restores', async () => {
    const demo = backend();
    const store = demo.state.saveBackups.get(demo.state.library!.root.toLowerCase())!.get(ALEX)!;
    const clock = store.sessions.find(item => item.id === session(7))!.entries.find(entry => entry.kind === 'rtc')!.sha256!;
    store.blobs.delete(clock);
    const preview = await demo.call('preview_save_cleanup', { policy: policy(2) });
    expect(preview.incomplete).toEqual([expect.objectContaining({ sessionId: session(7), title: GOLD })]);

    store.restores[0].preRestoreSession = session(5);
    const guarded = await demo.call('preview_save_cleanup', { policy: policy(2) });
    expect(guarded.versions.map(item => item.sessionId)).toEqual([session(3)]);
  });

  it('applies an approved policy automatically after a complete backup', async () => {
    const demo = backend();
    const preview = await demo.call('preview_save_cleanup', { policy: policy(1) });
    await demo.call('set_retention_policy', { policy: policy(1, null, true), cleanupToken: preview.token });
    await allow(demo);
    const status = await demo.call('save_automation_status');
    expect(status.lastCleanup?.versionsRemoved).toBeGreaterThanOrEqual(2);
    // Riley's earlier Emerald and Mario Kart versions left the history; Alex was not touched.
    const lines = (await demo.call('list_saves')).lines;
    expect(lines.filter(line => line.gamerId === RILEY).every(line => line.versions === 1)).toBe(true);
    expect((await demo.call('save_line', { lineId: (await goldLine(demo)).id })).versions).toHaveLength(4);
  });
});

describe('DemoBackend save storage', () => {
  it('reports storage per gamer and checks every stored file', async () => {
    const demo = backend();
    const report = await demo.call('save_storage_report');
    expect(report.gamers.map(gamer => [gamer.name, gamer.archived])).toEqual([['Alex', false], ['Riley', false], ['Sam', false], ['Grandpa Lou', true]]);
    const alex = report.gamers.find(gamer => gamer.gamerId === ALEX)!;
    expect(alex.sessions).toBe(6);
    expect(alex.blobs).toBeGreaterThan(0);
    expect(report.gamers.find(gamer => gamer.gamerId === SAM)).toMatchObject({ sessions: 0, blobs: 0, bytes: 0 });
    expect(report.totalBytes).toBe(report.gamers.reduce((sum, gamer) => sum + gamer.bytes, 0));
    expect(report.gamers.every(gamer => gamer.unreferencedBlobs === 0)).toBe(true);

    const updates: number[] = [];
    const check = await demo.call('verify_save_storage', { jobId: 1, progress: update => updates.push(update.done) });
    expect(check.checked).toBe(report.gamers.reduce((sum, gamer) => sum + gamer.blobs, 0));
    expect([check.damaged, check.missing, check.unreferenced]).toEqual([[], [], 0]);
    expect(updates.at(-1)).toBe(check.checked);

    const lou = demo.state.saveBackups.get(demo.state.library!.root.toLowerCase())!.get(LOU)!;
    const golf = lou.sessions[1].entries[0].sha256!;
    lou.blobs.delete(golf);
    lou.blobs.add('f'.repeat(64));
    const damaged = await demo.call('verify_save_storage', { jobId: 2, progress: noProgress });
    expect(damaged.missing).toEqual([{ gamerId: LOU, sha256: golf, lineIds: [expect.stringContaining('golf (world).srm')] }]);
    expect(damaged.unreferenced).toBe(1);
    expect((await demo.call('save_storage_report')).gamers.find(gamer => gamer.gamerId === LOU)?.unreferencedBlobs).toBe(1);
  });

  it('cancels a storage check', async () => {
    const demo = backend({ latencyMs: 0, stepMs: 5 });
    const check = demo.call('verify_save_storage', { jobId: 7, progress: noProgress });
    await new Promise(resolve => setTimeout(resolve, 2));
    expect(await demo.call('cancel_save_maintenance', { jobId: 7 })).toBe(true);
    await expect(check).rejects.toBe('Storage check cancelled. Nothing was changed.');
    expect(await demo.call('cancel_save_maintenance', { jobId: 7 })).toBe(false);
  });

  it('resets automation, policy and cleanup with the seed', async () => {
    const demo = backend();
    await allow(demo);
    const preview = await demo.call('preview_save_cleanup', { policy: policy(1) });
    await demo.call('run_save_cleanup', { token: preview.token!, jobId: 1, progress: noProgress });
    await demo.call('set_retention_policy', { policy: policy(3), cleanupToken: null });
    demo.reset();
    expect((await demo.call('save_automation_status')).cards).toEqual([]);
    expect(await demo.call('retention_policy')).toEqual(policy(20));
    expect((await demo.call('save_line', { lineId: (await goldLine(demo)).id })).versions).toHaveLength(4);
    expect((await demo.call('card_save_backups', { cardId: ONION })).sessions).toEqual([]);
  });
});
