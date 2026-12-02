import type { SaveDiscoveryRequest } from '../backend/save-discovery';
import { DemoBackend } from './demo-backend';
import { DemoState } from './demo-state';

const instant = { latencyMs: 0, stepMs: 0 };
const ALEX = '3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c01';
const RILEY = '3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c02';
const SAM = '3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c03';
const LOU = '3f6c2a10-7b4d-4e8a-9c1f-2d5e6a7b8c04';
const ONION = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b01';
const MINUI = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b02';
const RETROID = '6f1d2c3a-1b4e-4c55-9a77-0d1e2f3a4b04';
const plain: SaveDiscoveryRequest = { custom: [], retroarch: null, verifyRoms: false };
const backend = (timing = instant) => new DemoBackend(new DemoState(), timing, (async () => new Response(null, { status: 404 })) as unknown as typeof fetch);
const noProgress = () => {};

describe('DemoBackend save backups', () => {
  it('backs up the default gamer\'s saves with companions and records the full inventory', async () => {
    const demo = backend();
    const preview = await demo.call('preview_save_backup', { cardId: ONION, gamerId: null, request: plain, jobId: 1 });
    expect(preview.gamer).toMatchObject({ id: RILEY, name: 'Riley' });
    expect(preview.gamerSource).toBe('assigned');
    expect(preview.lastSession).toBeNull();
    const save = preview.discovery.files.find(file => file.kind === 'save' && preview.discovery.files.some(other => other.kind === 'rtc' && other.group === file.group))!;
    const updates: number[] = [];
    const session = await demo.call('run_save_backup', {
      planId: preview.planId, gamerId: RILEY, selected: [save.path], jobId: 2, progress: update => updates.push(update.done),
    });
    expect(session.status).toBe('complete');
    expect(session.counts.new).toBe(2);
    expect(session.entries.find(entry => entry.kind === 'rtc')?.outcome).toBe('new');
    expect(session.counts.notSelected).toBe(preview.discovery.files.length - 2);
    expect(session.entries.find(entry => entry.path === save.path)?.romPath).toMatch(/^Roms\/GB\//);
    expect(session.card).toMatchObject({ cardId: ONION, firmware: 'onion' });
    expect(updates.at(-1)).toBe(2);

    const history = await demo.call('card_save_backups', { cardId: ONION });
    expect(history.sessions.map(item => [item.id, item.gamerId, item.status])).toEqual([[session.id, RILEY, 'complete']]);
  });

  it('reports unchanged files on an identical run and keeps gamers apart', async () => {
    const demo = backend();
    const everything = async (gamerId: string | null, jobId: number) => {
      const preview = await demo.call('preview_save_backup', { cardId: ONION, gamerId, request: plain, jobId });
      const selected = preview.discovery.files.map(file => file.path);
      return { preview, session: await demo.call('run_save_backup', { planId: preview.planId, gamerId: preview.gamer.id, selected, jobId: jobId + 1, progress: noProgress }) };
    };
    const first = await everything(null, 10);
    const second = await everything(null, 20);
    expect(second.preview.lastSession?.id).toBe(first.session.id);
    expect(second.session.counts.unchanged).toBe(first.session.counts.new);
    expect([second.session.blobsAdded, second.session.bytesCopied]).toEqual([0, 0]);
    expect(second.session.entries.every(entry => entry.previousSession === first.session.id)).toBe(true);

    // A one-time choice of another gamer starts their own history and leaves the assignment unchanged.
    const sam = await everything(SAM, 30);
    expect(sam.preview.gamerSource).toBe('override');
    expect(sam.session.counts.new).toBe(first.session.counts.new);
    expect((await demo.call('list_cards')).cards.find(card => card.cardId === ONION)?.gamer?.gamerId).toBe(RILEY);
    expect((await demo.call('card_save_backups', { cardId: ONION })).sessions.map(item => item.gamerId)).toEqual([SAM, RILEY, RILEY]);
  });

  it('needs an explicit gamer for shared cards and refuses archived gamers', async () => {
    const demo = backend();
    await expect(demo.call('preview_save_backup', { cardId: MINUI, gamerId: null, request: plain, jobId: 1 })).rejects.toMatch(/shared/);
    const preview = await demo.call('preview_save_backup', { cardId: MINUI, gamerId: ALEX, request: plain, jobId: 2 });
    expect(preview.gamerSource).toBe('override');
    await expect(demo.call('preview_save_backup', { cardId: ONION, gamerId: LOU, request: plain, jobId: 3 })).rejects.toMatch(/archived/);
    await expect(demo.call('preview_save_backup', { cardId: RETROID, gamerId: RILEY, request: plain, jobId: 4 })).rejects.toMatch(/not connected/);
    await expect(demo.call('preview_save_backup', { cardId: 'unknown', gamerId: RILEY, request: plain, jobId: 5 })).rejects.toMatch(/Register this card/);
    await expect(demo.call('preview_save_backup', { cardId: ONION, gamerId: null, request: { ...plain, verifyRoms: true }, jobId: 6 })).rejects.toMatch(/not simulated/);
  });

  it('runs only the current reviewed plan with the reviewed gamer and files', async () => {
    const demo = backend();
    const review = () => demo.call('preview_save_backup', { cardId: ONION, gamerId: null, request: plain, jobId: 1 });
    const run = (planId: string, gamerId: string, selected: string[]) =>
      demo.call('run_save_backup', { planId, gamerId, selected, jobId: 2, progress: noProgress });
    let preview = await review();
    const path = preview.discovery.files[0].path;
    await expect(run('stale', RILEY, [path])).rejects.toMatch(/no longer current/);
    await expect(run(preview.planId, SAM, [path])).rejects.toMatch(/does not match the review/);
    await expect(run(preview.planId, RILEY, [path])).rejects.toMatch(/no longer current/);
    preview = await review();
    await expect(run(preview.planId, RILEY, ['Saves/../outside.srm'])).rejects.toMatch(/not part of the reviewed/);
    preview = await review();
    await expect(run(preview.planId, RILEY, [])).rejects.toMatch(/at least one/);
    expect((await demo.call('card_save_backups', { cardId: ONION })).sessions).toEqual([]);
  });

  it('keeps files copied before a cancellation and records the rest as not copied', async () => {
    const demo = backend({ latencyMs: 0, stepMs: 1 });
    const preview = await demo.call('preview_save_backup', { cardId: ONION, gamerId: null, request: plain, jobId: 1 });
    const selected = preview.discovery.files.map(file => file.path);
    const session = await demo.call('run_save_backup', {
      planId: preview.planId, gamerId: RILEY, selected, jobId: 2,
      progress: update => { if (update.done === 1) void demo.call('cancel_save_backup', { jobId: 2 }); },
    });
    expect(session.status).toBe('interrupted');
    expect(session.interruption).toBe('Save backup cancelled.');
    expect(session.counts.new).toBe(1);
    expect(session.counts.notCopied).toBe(selected.length - 1);

    const again = await demo.call('preview_save_backup', { cardId: ONION, gamerId: null, request: plain, jobId: 3 });
    const refused = demo.call('run_save_backup', {
      planId: again.planId, gamerId: RILEY, selected, jobId: 4,
      progress: update => { if (update.done === 0) void demo.call('cancel_save_backup', { jobId: 4 }); },
    });
    await expect(refused).rejects.toBe('Save backup cancelled. Nothing was backed up.');
    expect(await demo.call('cancel_save_backup', { jobId: 99 })).toBe(false);
  });

  it('never changes the card, and reset clears the simulated history', async () => {
    const demo = backend();
    const card = demo.state.cardById(ONION)!;
    const before = JSON.stringify({ record: card.record, files: card.files, revision: card.revision, gamers: card.gamers });
    const preview = await demo.call('preview_save_backup', { cardId: ONION, gamerId: null, request: plain, jobId: 1 });
    await demo.call('run_save_backup', { planId: preview.planId, gamerId: RILEY, selected: [preview.discovery.files[0].path], jobId: 2, progress: noProgress });
    expect(JSON.stringify({ record: card.record, files: card.files, revision: card.revision, gamers: card.gamers })).toBe(before);
    expect((await demo.call('card_save_backups', { cardId: ONION })).sessions.length).toBe(1);
    demo.reset();
    expect((await demo.call('card_save_backups', { cardId: ONION })).sessions).toEqual([]);
  });
});
