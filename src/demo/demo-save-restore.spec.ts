import type { SaveDiscoveryRequest } from '../backend/save-discovery';
import type { SaveRestoreProgress } from '../backend/save-restore';
import { DemoBackend } from './demo-backend';
import { AUTO_RESUME_RISK, RESTORE_STALE, STATE_RISK } from './demo-save-restore';
import { demoSaveDiscovery } from './demo-saves';
import { FORGOTTEN_CARDS, SEED_GAMERS } from './demo-saves-seed';
import { DemoState } from './demo-state';

const instant = { latencyMs: 0, stepMs: 0 };
const { alex: ALEX, riley: RILEY, lou: LOU } = SEED_GAMERS;
const ONION = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b01';
const MINUI = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b02';
const RETROID = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b04';
const ZELDA = 'Legend of Zelda, The - Link\'s Awakening DX (USA, Europe) (Rev 2) (SGB Enhanced) (GB Compatible)';
const ZELDA_TARGET = `Saves/CurrentProfile/saves/Gambatte/${ZELDA}.srm`;
const GOLD = 'Pokemon - Gold Version (USA, Europe) (SGB Enhanced) (GB Compatible)';
const plain: SaveDiscoveryRequest = { custom: [], retroarch: null, verifyRoms: false };
const backend = (timing = instant) => new DemoBackend(new DemoState(), timing, (async () => new Response(null, { status: 404 })) as unknown as typeof fetch);
const noProgress = () => {};

async function line(demo: DemoBackend, gamerId: string, cardId: string, title: string, kind = 'save') {
  const found = (await demo.call('list_saves')).lines.find(item => item.gamerId === gamerId && item.cardId === cardId && item.title === title && item.kind === kind);
  if (!found) throw new Error(`No ${kind} line for ${title}`);
  return found;
}

async function versions(demo: DemoBackend, lineId: string) {
  return (await demo.call('save_line', { lineId })).versions;
}

const preview = (demo: DemoBackend, lineId: string, sessionId: string, cardId: string, gamerId: string | null = null) =>
  demo.call('preview_save_restore', { lineId, sessionId, cardId, gamerId, request: plain, jobId: 1 });

const run = (demo: DemoBackend, planId: string, gamerId: string, crossGamerConfirmed = false, progress: (update: SaveRestoreProgress) => void = noProgress) =>
  demo.call('run_save_restore', { planId, confirmGamerId: gamerId, crossGamerConfirmed, jobId: 2, progress });

async function discovered(demo: DemoBackend, cardId: string) {
  return demoSaveDiscovery(demo.state.cardById(cardId)!).files;
}

describe('DemoBackend save restore', () => {
  it('restores a battery save to another card with the same verified ROM after a cross-gamer confirmation', async () => {
    const demo = backend();
    const zelda = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, ZELDA);
    const review = await preview(demo, zelda.id, zelda.latest.sessionId, ONION);
    expect(review.blocked).toBeNull();
    expect(review.mode).toBe('sameFormat');
    expect(review.destination).toMatchObject({ cardId: ONION, gamerSource: 'assigned', crossGamer: true, ruleLabel: 'OnionOS' });
    expect(review.destination.gamer.id).toBe(RILEY);
    expect(review.source.gamer.id).toBe(ALEX);
    expect(review.destination.romPath).toBe(`Roms/GBC/${ZELDA}.gbc`);
    expect(review.destination.romIdentity?.sha1).toBe(review.source.romIdentity?.sha1);
    expect(review.evidence.length).toBeGreaterThanOrEqual(4);
    expect(review.evidence.every(item => item.ok)).toBe(true);
    expect(review.files).toEqual([expect.objectContaining({
      role: 'primary', kind: 'save', target: ZELDA_TARGET, action: 'add', existingSize: null, existingSha256: null, sha256: zelda.latest.sha256,
    })]);
    expect(review.preRestoreBackup).toEqual([]);
    // The card's auto-resume state for the game is left alone, with a warning.
    expect(review.related).toEqual([expect.objectContaining({ kind: 'state', autoSlot: true })]);
    expect(review.risks).toContain(AUTO_RESUME_RISK);
    expect(review.availableBytes).toBeGreaterThan(0);

    await expect(run(demo, review.planId!, RILEY)).rejects.toBe('Confirm restoring Alex\'s save for Riley.');
    await expect(run(demo, review.planId!, ALEX, true)).rejects.toMatch(/does not match the review/);
    const updates: SaveRestoreProgress[] = [];
    const report = await run(demo, review.planId!, RILEY, true, update => updates.push(update));
    expect(report).toMatchObject({ status: 'restored', preRestoreSession: null, message: null });
    expect(report.files).toEqual([{ target: ZELDA_TARGET, action: 'add', outcome: 'written', message: null }]);
    expect(updates.at(-1)).toMatchObject({ phase: 'restore', done: 1, total: 1 });
    await expect(run(demo, review.planId!, RILEY, true)).rejects.toMatch(/no longer current/);

    const file = (await discovered(demo, ONION)).find(item => item.path === ZELDA_TARGET)!;
    expect(file).toMatchObject({ kind: 'save', size: 32_768, location: 'onion:saves:current', primary: true });
    const overview = await demo.call('list_saves');
    expect(overview.restores[0]).toMatchObject({
      id: report.id, gamerId: RILEY, sourceGamerId: ALEX, lineId: zelda.id, sessionId: zelda.latest.sessionId, mode: 'sameFormat', status: 'restored',
      files: 1, preRestoreSession: null, title: ZELDA,
    });
    expect(overview.restores[0].card.cardId).toBe(ONION);
    expect(overview.restores[0].finishedAt).not.toBeNull();

    // A backup now captures the restored contents unchanged from the version.
    const backup = await demo.call('preview_save_backup', { cardId: ONION, gamerId: null, request: plain, jobId: 3 });
    const session = await demo.call('run_save_backup', { planId: backup.planId, gamerId: RILEY, selected: [ZELDA_TARGET], jobId: 4, progress: noProgress });
    expect(session.entries.find(entry => entry.path === ZELDA_TARGET)?.sha256).toBe(zelda.latest.sha256);
  });

  it('backs up replaced files for the destination gamer first, then rolls the same card back to an earlier version', async () => {
    const demo = backend();
    const zelda = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, ZELDA);
    const [latest, older] = await versions(demo, zelda.id);
    let review = await preview(demo, zelda.id, latest.sessionId, ONION);
    await run(demo, review.planId!, RILEY, true);

    review = await preview(demo, zelda.id, older.sessionId, ONION);
    expect(review.files[0]).toMatchObject({ action: 'replace', existingSha256: latest.sha256, existingSize: 32_768 });
    expect(review.files[0].existingModifiedMs).not.toBeNull();
    expect(review.preRestoreBackup).toEqual([ZELDA_TARGET]);
    const report = await run(demo, review.planId!, RILEY, true);
    expect(report.status).toBe('restored');
    expect(report.preRestoreSession).not.toBeNull();

    const session = await demo.call('save_session', { gamerId: RILEY, sessionId: report.preRestoreSession! });
    expect(session).toMatchObject({ version: 2, purpose: 'preRestore', restore: report.id, gamerId: RILEY, gamerSource: 'assigned' });
    expect(session.entries).toEqual([expect.objectContaining({ path: ZELDA_TARGET, sha256: latest.sha256, outcome: 'new' })]);
    const overview = await demo.call('list_saves');
    expect(overview.sessions.find(item => item.id === session.id)).toMatchObject({ purpose: 'preRestore', restore: report.id });
    expect(overview.sessions.filter(item => item.id !== session.id).every(item => item.purpose === 'backup' && item.restore === null)).toBe(true);
    expect(overview.restores[0]).toMatchObject({ id: report.id, preRestoreSession: session.id });
    expect((await demo.call('card_save_backups', { cardId: ONION })).sessions.map(item => item.purpose)).toEqual(['preRestore']);
    expect(overview.lines.some(item => item.gamerId === ALEX && item.cardId === ONION)).toBe(false);

    // The replaced contents became a version of Riley's line for this card; restoring it is a same-card rollback.
    const riley = await line(demo, RILEY, ONION, ZELDA);
    expect(riley.versions).toBe(1);
    review = await preview(demo, riley.id, riley.latest.sessionId, ONION);
    expect(review.mode).toBe('sameLine');
    expect(review.destination.crossGamer).toBe(false);
    expect(review.evidence.every(item => item.ok)).toBe(true);
    expect(review.files[0]).toMatchObject({ action: 'replace', existingSha256: older.sha256, sha256: latest.sha256, target: ZELDA_TARGET });
    expect(review.risks).toContain(AUTO_RESUME_RISK);
    const rollback = await run(demo, review.planId!, RILEY);
    expect(rollback.status).toBe('restored');
    const after = await versions(demo, riley.id);
    expect(after.map(item => item.sha256)).toEqual([older.sha256, latest.sha256]);
    expect((await demo.call('list_saves')).restores.slice(0, 3).map(item => item.mode)).toEqual(['sameLine', 'sameFormat', 'sameFormat']);
  });

  it('reports unchanged without writing when the card already holds the version', async () => {
    const demo = backend();
    const zelda = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, ZELDA);
    await run(demo, (await preview(demo, zelda.id, zelda.latest.sessionId, ONION, ALEX)).planId!, ALEX);
    const review = await preview(demo, zelda.id, zelda.latest.sessionId, ONION, ALEX);
    expect(review.destination).toMatchObject({ gamerSource: 'override', crossGamer: false });
    expect(review.files[0].action).toBe('unchanged');
    const report = await run(demo, review.planId!, ALEX);
    expect(report).toMatchObject({ status: 'unchanged', preRestoreSession: null });
    expect(report.files[0].outcome).toBe('unchanged');
    // Nothing to write: no restore record, and the id is fresh.
    expect((await demo.call('list_saves')).restores.map(item => item.id)).not.toContain(report.id);
    expect((await demo.call('list_saves')).restores.length).toBe(2);
    expect((await demo.call('card_save_backups', { cardId: ONION })).sessions).toEqual([]);
  });

  it('blocks state transfers, other revisions, missing ROMs and different save formats, offering no plan', async () => {
    const demo = backend();
    const state = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, GOLD, 'state');
    const blocked = await preview(demo, state.id, state.latest.sessionId, ONION);
    expect(blocked).toMatchObject({ planId: null, mode: 'sameFormat', blocked: 'Save states cannot be moved between cards. Export the version instead.', files: [] });
    expect(blocked.evidence).toEqual([{ label: expect.stringMatching(/^Battery save/), ok: false }]);

    const kong = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, 'Donkey Kong (World) (SGB Enhanced)');
    expect(kong.romIdentity).not.toBeNull();
    const revision = await preview(demo, kong.id, kong.latest.sessionId, ONION);
    expect(revision.blocked).toBe('The destination card has a different revision of this game.');
    expect(revision.evidence.at(-1)?.ok).toBe(false);

    const zelda = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, ZELDA);
    const missing = await preview(demo, zelda.id, zelda.latest.sessionId, MINUI, ALEX);
    expect(missing.blocked).toBe(`The destination card has no verified copy of ${ZELDA}.`);

    const minui = demo.state.cardById(MINUI)!;
    minui.files.push(demo.state.makeFile('gbc', `${ZELDA}.gbc`, 1_048_576));
    const format = await preview(demo, zelda.id, zelda.latest.sessionId, MINUI, ALEX);
    expect(format.blocked).toBe('No validated save format mapping exists from OnionOS to MinUI.');

    const unmatched = await line(demo, RILEY, FORGOTTEN_CARDS.trimui, 'Mario Kart SC (Fan Translation).gba');
    expect((await preview(demo, unmatched.id, unmatched.latest.sessionId, MINUI, RILEY)).blocked).toMatch(/no verified ROM identity/);
    await expect(run(demo, 'anything', ALEX)).rejects.toMatch(/no longer current/);
  });

  it('resolves the destination gamer like backups and refuses unsupported destinations', async () => {
    const demo = backend();
    const zelda = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, ZELDA);
    const session = zelda.latest.sessionId;
    await expect(preview(demo, zelda.id, session, MINUI)).rejects.toMatch(/shared/);
    await expect(preview(demo, zelda.id, session, ONION, LOU)).rejects.toMatch(/archived/);
    await expect(preview(demo, zelda.id, session, RETROID, ALEX)).rejects.toMatch(/not connected/);
    await expect(preview(demo, zelda.id, session, 'unknown', ALEX)).rejects.toMatch(/Register this card/);
    await expect(preview(demo, zelda.id, 'missing', ONION)).rejects.toMatch(/not in this save's history/);
    await expect(demo.call('preview_save_restore', {
      lineId: zelda.id, sessionId: session, cardId: ONION, gamerId: null, request: { ...plain, verifyRoms: true }, jobId: 1,
    })).rejects.toMatch(/not simulated/);
  });

  it('refuses a stale review and keeps only the latest plan', async () => {
    const demo = backend();
    const zelda = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, ZELDA);
    const first = await preview(demo, zelda.id, zelda.latest.sessionId, ONION, ALEX);
    const second = await preview(demo, zelda.id, zelda.latest.sessionId, ONION, ALEX);
    await expect(run(demo, first.planId!, ALEX)).rejects.toMatch(/no longer current/);

    // The handheld wrote the file after the review.
    const card = demo.state.cardById(ONION)!;
    const file = (await discovered(demo, ONION)).find(item => item.kind === 'state' && item.name === ZELDA)!;
    card.saveWrites = new Map([[ZELDA_TARGET.toLowerCase(), { file: { ...file, path: ZELDA_TARGET, kind: 'save', primary: true }, sha256: 'f'.repeat(64) }]]);
    await expect(run(demo, second.planId!, ALEX)).rejects.toBe(RESTORE_STALE);
    expect((await demo.call('list_saves')).restores.length).toBe(1);
    expect(card.saveWrites.get(ZELDA_TARGET.toLowerCase())?.sha256).toBe('f'.repeat(64));

    // A card whose details changed is refused too.
    card.saveWrites.clear();
    const third = await preview(demo, zelda.id, zelda.latest.sessionId, ONION, ALEX);
    card.revision = demo.state.nextRevision();
    await expect(run(demo, third.planId!, ALEX)).rejects.toMatch(/card or its details changed/);
  });

  it('rolls back files already written when cancelled between files', async () => {
    const demo = backend({ latencyMs: 0, stepMs: 1 });
    const backup = await demo.call('preview_save_backup', { cardId: ONION, gamerId: null, request: plain, jobId: 1 });
    const save = backup.discovery.files.find(file => file.kind === 'save' && backup.discovery.files.some(other => other.kind === 'rtc' && other.group === file.group))!;
    const rtc = backup.discovery.files.find(file => file.kind === 'rtc' && file.group === save.group)!;
    await demo.call('run_save_backup', { planId: backup.planId, gamerId: RILEY, selected: [save.path], jobId: 2, progress: noProgress });
    const saveLine = (await demo.call('list_saves')).lines.find(item => item.cardId === ONION && item.path === save.path)!;

    // The handheld changed both files since the backup.
    const card = demo.state.cardById(ONION)!;
    card.saveWrites = new Map([save, rtc].map(file => [file.path.toLowerCase(), { file: { ...file, modifiedMs: 1 }, sha256: `played-${file.kind}`.padEnd(64, '0') }]));
    const review = await preview(demo, saveLine.id, saveLine.latest.sessionId, ONION);
    expect(review.mode).toBe('sameLine');
    expect(review.files.map(file => [file.role, file.action])).toEqual([['primary', 'replace'], ['companion', 'replace']]);
    expect(review.risks).not.toContain(STATE_RISK);
    const phases: string[] = [];
    const report = await demo.call('run_save_restore', {
      planId: review.planId!, confirmGamerId: RILEY, crossGamerConfirmed: false, jobId: 7,
      progress: update => {
        phases.push(update.phase);
        if (update.phase === 'restore' && update.done === 1) void demo.call('cancel_save_restore', { jobId: 7 });
      },
    });
    expect(report.status).toBe('rolledBack');
    expect(report.files.map(file => file.outcome)).toEqual(['rolledBack', 'notWritten']);
    expect(report.message).toMatch(/put back/);
    expect(report.preRestoreSession).not.toBeNull();
    expect(phases).toEqual(expect.arrayContaining(['backup', 'restore', 'rollback']));
    expect([...card.saveWrites.values()].map(item => item.sha256)).toEqual([`played-save`.padEnd(64, '0'), `played-rtc`.padEnd(64, '0')]);
    expect((await demo.call('list_saves')).restores[0]).toMatchObject({ id: report.id, status: 'rolledBack' });
    expect(await demo.call('cancel_save_restore', { jobId: 99 })).toBe(false);
  });

  it('cancels a running review', async () => {
    const demo = backend({ latencyMs: 0, stepMs: 5 });
    const zelda = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, ZELDA);
    const running = preview(demo, zelda.id, zelda.latest.sessionId, ONION);
    await new Promise(resolve => setTimeout(resolve, 1));
    expect(await demo.call('cancel_save_restore', { jobId: 1 })).toBe(true);
    await expect(running).rejects.toBe('Save restore review cancelled.');
  });

  it('lists the seeded incomplete restore, and reset restores the seed', async () => {
    const demo = backend();
    const seeded = (await demo.call('list_saves')).restores;
    expect(seeded).toEqual([expect.objectContaining({ status: 'incomplete', finishedAt: null, mode: 'sameLine', gamerId: ALEX })]);
    const zelda = await line(demo, ALEX, FORGOTTEN_CARDS.oldMiyoo, ZELDA);
    await run(demo, (await preview(demo, zelda.id, zelda.latest.sessionId, ONION)).planId!, RILEY, true);
    expect((await demo.call('list_saves')).restores.length).toBe(2);
    demo.reset();
    expect((await demo.call('list_saves')).restores).toEqual(seeded);
    expect((await discovered(demo, ONION)).some(file => file.path === ZELDA_TARGET)).toBe(false);
    expect((await demo.call('card_save_backups', { cardId: ONION })).sessions).toEqual([]);
  });
});
