/**
 * Gamer profiles (Settings > Gamers) and per-card gamer assignments (SD Cards).
 * Gamers live in the active managed library's portable Saves catalog; card
 * assignments are local, library-scoped preferences. There are no accounts.
 */

/** Mirrors `core::gamers::Gamer`. The ID never changes, including across renames and archiving. */
export interface Gamer {
  id: string; name: string; color: string | null; avatar: string | null;
  archived: boolean; createdAt: string; updatedAt: string; archivedAt: string | null;
}
export interface GamerDraft { name: string; color: string | null; avatar: string | null; }

/**
 * `noLibrary`: no managed library; `unavailable`: it could not be opened; `missing`: no
 * catalog yet; `foreignLibrary`: the catalog belongs to another library and needs a
 * reviewed reattachment; `unrecognized`, `invalid` and `unsupported` stores are preserved
 * and block changes.
 */
export type GamersState = 'noLibrary' | 'unavailable' | 'missing' | 'ready' | 'foreignLibrary' | 'unrecognized' | 'invalid' | 'unsupported';
export interface GamersOverview {
  libraryId: string | null; state: GamersState; gamers: Gamer[]; owner: string | null; error: string | null; warning: string | null;
}
/** Read-only review of a foreign Saves catalog; `token` binds the confirmation to it. */
export interface SavesReattachPreview { owner: string; gamers: number; archived: number; token: string; }

export type CardGamerState = 'ok' | 'archived' | 'missing' | 'unavailable' | 'none';
export type AutoBackupState = 'off' | 'ready' | 'needsConfirmation' | 'blocked';
/** A card's gamer assignment for the active library. */
export interface CardGamer {
  gamerId: string | null; name: string | null; color: string | null; avatar: string | null;
  state: CardGamerState; shared: boolean; autoBackup: AutoBackupState;
}

/** Sweetie 16 colors offered for gamers (any `#rrggbb` is accepted by the backend). */
export const gamerColors: readonly { value: string; label: string }[] = [
  { value: '#b13e53', label: 'Red' }, { value: '#ef7d57', label: 'Orange' }, { value: '#ffcd75', label: 'Yellow' },
  { value: '#a7f070', label: 'Lime' }, { value: '#38b764', label: 'Green' }, { value: '#257179', label: 'Teal' },
  { value: '#3b5dc9', label: 'Blue' }, { value: '#41a6f6', label: 'Sky' }, { value: '#73eff7', label: 'Cyan' },
  { value: '#5d275d', label: 'Purple' }, { value: '#566c86', label: 'Slate' }, { value: '#94b0c2', label: 'Silver' },
];

export const GAMER_NAME_MAX = 40;
export const GAMER_AVATAR_MAX = 8;

/** Avatar text, or the first letter of the name when there is no avatar. */
export function gamerBadge(gamer: { name: string | null; avatar: string | null }) {
  return gamer.avatar || (gamer.name?.trim()[0] ?? '?').toUpperCase();
}
