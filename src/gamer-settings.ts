import { ChangeDetectorRef, Component, EventEmitter, OnInit, Output, inject } from '@angular/core';
import { Backend } from './backend/backend';
import {
  GAMER_AVATAR_MAX, GAMER_NAME_MAX, gamerBadge, gamerColors,
  type Gamer, type GamerDraft, type GamersOverview, type SavesReattachPreview,
} from './gamers-shared';
import { errorMessage } from './ui-shared';

/**
 * Settings > Gamers: create, edit, archive and restore local gamer profiles kept in the
 * active library's Saves catalog, and review a catalog that belongs to another library.
 * Every change is a targeted backend command; nothing here writes general settings.
 */
@Component({ selector: 'gamer-settings', templateUrl: './gamer-settings.html' })
export class GamerSettings implements OnInit {
  /** A gamer was created, renamed, archived or restored, or the store was reattached. */
  @Output() changed = new EventEmitter<void>();
  /** The running request's label, or '' when it ends. */
  @Output() activity = new EventEmitter<string>();
  private readonly cd = inject(ChangeDetectorRef);
  private readonly backend = inject(Backend);

  readonly colors = gamerColors;
  readonly nameMax = GAMER_NAME_MAX;
  readonly avatarMax = GAMER_AVATAR_MAX;
  readonly badge = gamerBadge;

  overview: GamersOverview | null = null;
  busy = '';
  error = '';
  notice = '';
  /** Draft for a new gamer. */
  draft: GamerDraft = { name: '', color: gamerColors[0].value, avatar: null };
  /** ID and draft of the gamer being edited. */
  editing: { id: string; draft: GamerDraft } | null = null;
  /** Gamer awaiting archive confirmation. */
  archiving: Gamer | null = null;
  reattach: SavesReattachPreview | null = null;

  get active() { return this.overview?.gamers.filter(gamer => !gamer.archived) ?? []; }
  get archived() { return this.overview?.gamers.filter(gamer => gamer.archived) ?? []; }
  /** Gamers can be changed when the store is ready or not created yet. */
  get editable() { return this.overview?.state === 'ready' || this.overview?.state === 'missing'; }

  ngOnInit() { void this.run('Loading gamers…', () => this.backend.call('list_gamers')); }

  colorLabel(value: string | null) {
    return this.colors.find(color => color.value === value)?.label ?? (value ? value : 'No color');
  }

  private async run(label: string, work: () => Promise<GamersOverview | void>, success = '') {
    if (this.busy) return false;
    this.busy = label;
    this.error = '';
    this.notice = '';
    this.activity.emit(label);
    this.cd.markForCheck();
    try {
      const result = await work();
      if (result) {
        this.overview = result;
        if (result.warning) this.notice = `${success} Warning: ${result.warning}`.trim();
        else this.notice = success;
      }
      return true;
    } catch (error) {
      this.error = errorMessage(error);
      return false;
    } finally {
      this.busy = '';
      this.activity.emit('');
      this.cd.markForCheck();
    }
  }

  async create(event: Event) {
    event.preventDefault();
    const draft = { ...this.draft, name: this.draft.name.trim() };
    if (!draft.name) return;
    if (await this.run('Adding gamer…', () => this.backend.call('create_gamer', { draft }), `${draft.name} was added.`)) {
      this.draft = { name: '', color: gamerColors[0].value, avatar: null };
      this.changed.emit();
    }
  }

  edit(gamer: Gamer) {
    this.editing = { id: gamer.id, draft: { name: gamer.name, color: gamer.color, avatar: gamer.avatar } };
    this.error = '';
    this.notice = '';
  }

  async saveEdit(event: Event) {
    event.preventDefault();
    const editing = this.editing;
    if (!editing) return;
    const draft = { ...editing.draft, name: editing.draft.name.trim() };
    if (await this.run('Saving gamer…', () => this.backend.call('update_gamer', { id: editing.id, draft }), `${draft.name} was saved.`)) {
      this.editing = null;
      this.changed.emit();
    }
  }

  confirmArchive(gamer: Gamer, dialog: HTMLDialogElement) {
    this.archiving = gamer;
    dialog.returnValue = '';
    dialog.showModal();
  }

  onArchiveClose(dialog: HTMLDialogElement) {
    const gamer = this.archiving;
    this.archiving = null;
    if (dialog.returnValue !== 'archive' || !gamer) return;
    void this.run('Archiving gamer…', () => this.backend.call('archive_gamer', { id: gamer.id }),
      `${gamer.name} was archived. Their profile and saves are kept.`).then(done => { if (done) this.changed.emit(); });
  }

  restore(gamer: Gamer) {
    return this.run('Restoring gamer…', () => this.backend.call('restore_gamer', { id: gamer.id }), `${gamer.name} was restored.`)
      .then(done => { if (done) this.changed.emit(); });
  }

  reviewReattach(dialog: HTMLDialogElement) {
    return this.run('Reviewing the Saves catalog…', async () => {
      this.reattach = await this.backend.call('preview_saves_reattach');
      dialog.returnValue = '';
      dialog.showModal();
    });
  }

  onReattachClose(dialog: HTMLDialogElement) {
    const preview = this.reattach;
    this.reattach = null;
    if (dialog.returnValue !== 'reattach' || !preview) return;
    void this.run('Reattaching the Saves catalog…', () => this.backend.call('reattach_saves', { token: preview.token }),
      'The Saves catalog now belongs to this library.').then(done => { if (done) this.changed.emit(); });
  }
}
