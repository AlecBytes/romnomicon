/**
 * Demo simulation of gamer profiles and card gamer assignments, mirroring
 * `core/src/gamers.rs` and `src-tauri/src/gamers.rs`. Catalogs are keyed by the
 * library root, like the desktop `Saves/catalog.json`, so they survive library
 * deletion and can belong to another library until a reviewed reattachment.
 */
import type { CardGamer, CardGamerState, AutoBackupState, Gamer, GamerDraft, GamersOverview, SavesReattachPreview } from '../gamers-shared';
import { GAMER_AVATAR_MAX, GAMER_NAME_MAX } from '../gamers-shared';
import { nowIso, type DemoCard, type DemoState } from './demo-state';

export const MAX_GAMERS = 200;

/** One card's assignment for one library (local registry data on the desktop). */
export interface DemoCardGamer { gamerId: string | null; shared: boolean; autoBackup: boolean; confirmedIdentity: string | null; }
/** The Saves catalog at one library root. */
export interface DemoGamerCatalog { libraryId: string; previousLibraryIds: string[]; gamers: Gamer[]; }

/** The accepted volume identity; a disconnected seed card has none, so its key stands in. */
function volumeIdentity(card: DemoCard) {
  return card.volume?.identity ?? `offline:${card.key}`;
}

function fail(message: string): never {
  throw message;
}

function validName(name: string) {
  const trimmed = name.trim();
  if (!trimmed) fail('Enter a gamer name.');
  if ([...trimmed].length > GAMER_NAME_MAX) fail(`Gamer names can have at most ${GAMER_NAME_MAX} characters.`);
  if (/[\u0000-\u001f\u007f-\u009f]/.test(trimmed)) fail('Gamer names cannot contain control characters.');
  return trimmed;
}

function validColor(color: string | null) {
  const value = color?.trim();
  if (!value) return null;
  if (!/^#[0-9a-fA-F]{6}$/.test(value)) fail('Choose a color as #RRGGBB.');
  return value.toLowerCase();
}

function validAvatar(avatar: string | null) {
  const value = avatar?.trim();
  if (!value) return null;
  if ([...value].length > GAMER_AVATAR_MAX || /[\u0000-\u001f\u007f-\u009f]/.test(value)) {
    fail(`Use an emoji or up to ${GAMER_AVATAR_MAX} characters for the avatar.`);
  }
  return value;
}

/** Gamers of one library root, the active library and its catalog. */
export class DemoGamers {
  /** Reattach review token and the catalog snapshot it binds to. */
  private review: { token: string; snapshot: string } | null = null;

  constructor(private readonly state: DemoState) {}

  reset() {
    this.review = null;
  }

  private catalogKey() {
    return this.state.library?.root.toLowerCase() ?? null;
  }

  private catalog() {
    const key = this.catalogKey();
    return key ? this.state.gamerCatalogs.get(key) ?? null : null;
  }

  overview(warning: string | null = null): GamersOverview {
    const library = this.state.library;
    if (!library) return { libraryId: null, state: 'noLibrary', gamers: [], owner: null, error: null, warning };
    const catalog = this.catalog();
    if (!catalog) return { libraryId: library.id, state: 'missing', gamers: [], owner: null, error: null, warning };
    if (catalog.libraryId !== library.id) {
      return { libraryId: library.id, state: 'foreignLibrary', gamers: [], owner: catalog.libraryId, error: null, warning };
    }
    return { libraryId: library.id, state: 'ready', gamers: catalog.gamers, owner: null, error: null, warning };
  }

  /** The active library's own catalog, created on first use; refuses a foreign one. */
  private writable() {
    const library = this.state.library ?? fail('Create or open a managed library first.');
    const key = library.root.toLowerCase();
    let catalog = this.state.gamerCatalogs.get(key);
    if (catalog && catalog.libraryId !== library.id) {
      fail('This Saves catalog belongs to another library. Review and reattach it in Settings before changing gamers.');
    }
    if (!catalog) {
      catalog = { libraryId: library.id, previousLibraryIds: [], gamers: [] };
      this.state.gamerCatalogs.set(key, catalog);
    }
    return catalog;
  }

  private checkUnique(catalog: DemoGamerCatalog, name: string, except: string | null) {
    const other = catalog.gamers.find(gamer => gamer.id !== except && gamer.name.toLowerCase() === name.toLowerCase());
    if (other) {
      fail(other.archived
        ? `An archived gamer is already named "${other.name}". Restore that gamer or choose another name.`
        : `A gamer named "${other.name}" already exists.`);
    }
  }

  private gamer(catalog: DemoGamerCatalog, id: string) {
    return catalog.gamers.find(gamer => gamer.id === id) ?? fail('That gamer no longer exists.');
  }

  create(draft: GamerDraft) {
    const name = validName(draft.name);
    const color = validColor(draft.color);
    const avatar = validAvatar(draft.avatar);
    const existing = this.catalog();
    const catalog = existing && existing.libraryId === this.state.library?.id ? existing : null;
    if (catalog && catalog.gamers.length >= MAX_GAMERS) fail(`A library can have at most ${MAX_GAMERS} gamers.`);
    if (catalog) this.checkUnique(catalog, name, null);
    const target = this.writable();
    const now = nowIso();
    target.gamers.push({ id: crypto.randomUUID(), name, color, avatar, archived: false, createdAt: now, updatedAt: now, archivedAt: null });
    return this.overview();
  }

  update(id: string, draft: GamerDraft) {
    const name = validName(draft.name);
    const color = validColor(draft.color);
    const avatar = validAvatar(draft.avatar);
    const catalog = this.writable();
    this.checkUnique(catalog, name, id);
    const gamer = this.gamer(catalog, id);
    if (gamer.archived) fail('Restore this gamer before editing.');
    Object.assign(gamer, { name, color, avatar, updatedAt: nowIso() });
    return this.overview();
  }

  setArchived(id: string, archived: boolean) {
    const library = this.state.library ?? fail('Create or open a managed library first.');
    const catalog = this.writable();
    const gamer = this.gamer(catalog, id);
    if (gamer.archived === archived) fail(archived ? 'This gamer is already archived.' : 'This gamer is not archived.');
    const now = nowIso();
    Object.assign(gamer, { archived, archivedAt: archived ? now : null, updatedAt: now });
    if (archived) {
      // Like the desktop: keep each assignment, but turn its automatic backups off.
      for (const card of this.state.cards) {
        const assignment = card.gamers[library.id];
        if (assignment?.gamerId === id && assignment.autoBackup) Object.assign(assignment, { autoBackup: false, confirmedIdentity: null });
      }
    }
    return this.overview();
  }

  previewReattach(): SavesReattachPreview {
    const library = this.state.library ?? fail('Create or open a managed library first.');
    const catalog = this.catalog();
    if (!catalog) fail('There is no Saves catalog from another library to reattach.');
    if (catalog.libraryId === library.id) fail('This Saves catalog already belongs to the active library.');
    const token = crypto.randomUUID();
    this.review = { token, snapshot: JSON.stringify(catalog) + library.id };
    return {
      owner: catalog.libraryId, token,
      gamers: catalog.gamers.filter(gamer => !gamer.archived).length,
      archived: catalog.gamers.filter(gamer => gamer.archived).length,
    };
  }

  reattach(token: string) {
    const library = this.state.library ?? fail('Create or open a managed library first.');
    const catalog = this.catalog();
    if (!catalog || catalog.libraryId === library.id) fail('There is no Saves catalog from another library to reattach.');
    if (!this.review || this.review.token !== token || this.review.snapshot !== JSON.stringify(catalog) + library.id) {
      fail('The Saves catalog changed since the review. Review the reattachment again.');
    }
    this.review = null;
    catalog.previousLibraryIds = [...catalog.previousLibraryIds.filter(id => id !== catalog.libraryId && id !== library.id), catalog.libraryId];
    catalog.libraryId = library.id;
    return this.overview();
  }

  /** Mirrors `assign_gamer`: never substitutes a gamer; automatic backups are a separate confirmation. */
  assign(card: DemoCard | null, gamerId: string | null, shared: boolean, autoBackup: boolean) {
    if (!card?.registered) fail('Register this card before assigning a gamer.');
    const library = this.state.library ?? fail('Create or open a managed library first.');
    const overview = this.overview();
    if (overview.state === 'foreignLibrary') fail('The library\'s Saves catalog belongs to another library. Review it in Settings > Gamers.');
    if (gamerId) {
      const gamer = overview.gamers.find(item => item.id === gamerId) ?? fail('That gamer no longer exists. Choose another gamer.');
      if (gamer.archived) fail(`${gamer.name} is archived. Restore them in Settings or choose another gamer.`);
    }
    const previous = card.gamers[library.id];
    const changed = (previous?.gamerId ?? null) !== gamerId || !previous;
    if (autoBackup) {
      if (!gamerId) fail('Choose a gamer before allowing automatic backups.');
      if (shared) fail('Shared cards are manual only, so automatic backups stay off.');
      if (changed) fail('Assign the gamer first, then turn on automatic backups to confirm the assignment.');
    }
    if (!gamerId && !shared) {
      delete card.gamers[library.id];
      return;
    }
    card.gamers[library.id] = { gamerId, shared, autoBackup, confirmedIdentity: autoBackup ? volumeIdentity(card) : null };
  }

  /** Mirrors `card_gamer` for the active library. */
  cardGamer(card: DemoCard): CardGamer | null {
    const library = this.state.library;
    const assignment = library && card.registered ? card.gamers[library.id] : undefined;
    if (!library || !assignment) return null;
    const overview = this.overview();
    const usable = overview.state === 'ready' || overview.state === 'missing';
    const gamer = assignment.gamerId && usable ? overview.gamers.find(item => item.id === assignment.gamerId) ?? null : null;
    const state: CardGamerState = !assignment.gamerId ? 'none' : !usable ? 'unavailable' : !gamer ? 'missing' : gamer.archived ? 'archived' : 'ok';
    const identity = volumeIdentity(card);
    const autoBackup: AutoBackupState = !assignment.autoBackup ? 'off'
      : assignment.shared || state !== 'ok' ? 'blocked'
        : assignment.confirmedIdentity !== identity ? 'needsConfirmation' : 'ready';
    return {
      gamerId: assignment.gamerId, name: gamer?.name ?? null, color: gamer?.color ?? null, avatar: gamer?.avatar ?? null,
      state, shared: assignment.shared, autoBackup,
    };
  }
}
