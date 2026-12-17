# 0008 Save discovery, manifests and history

**Status** Accepted. Retrospective record.

## Context

Save files have firmware-specific formats and paths. Histories need provenance and must survive local state loss.

## Decision and consequences

### Save discovery is read-only, rule-driven and separate from firmware detection (issue #29)

A versioned `save-rules.json` keyed by the firmware profile and release lists only allowlisted progress files and cites upstream revisions; it uses the registered card's confirmed details and never scans for firmware. No rule is claimed as card-verified until the owner checks a mounted card. Only a hash-verified reference identity links a game across devices, never a filename. Allium and Adam stay unsupported until verified; custom card-relative folders remain available.

[Save discovery](../features/saves.md#discover-saves-on-a-card), [save layouts](../references/save-layouts.md), [card operations](../architecture/card-operations.md#card-operations).

### Manual save backups are reviewed, content-addressed per gamer and committed by manifest (issue #30)

A backup runs only a backend-owned plan from a fresh discovery, bound to the library, card identity, gamer and files; the card is only read. Contents are stored once per gamer as `Saves/<gamer>/blobs/<sha256>` and each session is one portable manifest with the card's complete save inventory, so the history survives index rebuilds, app-data loss and library deletion and needs no separate index. Lines are kept per source card and firmware profile so divergent cards never overwrite each other, and deletions on the card never delete backups. Unreadable files fail individually (partial); a stop keeps verified copies (interrupted); nothing is cleaned up until retention (#33). A one-time gamer choice never changes the card's assignment.

[Back up a card's saves](../features/saves.md#back-up-a-cards-saves), [persistence](../architecture/persistence.md#persistence), [card operations](../architecture/card-operations.md#card-operations).

### Saves page edits are append-only and history removal is a tombstone (issue #31)

Labels, notes, pins, manual ROM associations and removals are separate immutable files in `Saves/<gamer>/edits`, so they travel with the library, survive app-data loss and cannot corrupt the backup manifests, which are never rewritten. An association adds the owner's choice beside the detected identity and never merges or reassigns contents. Removing versions only hides historical ones; the latest and pinned versions are protected, and stored copies are cleaned up only by retention (#33). Export writes to an explicitly chosen folder and refuses taken names instead of replacing them. At the issue #31 stage, restore was deferred to #32.

[Saves](../features/saves.md#saves), [persistence](../architecture/persistence.md#persistence), [card operations](../architecture/card-operations.md#card-operations).

### Saves page is game-first with a gamer switcher and one Activity feed (issue #43)

Browse saves lists games, then one game's histories, then the selected history's versions, so finding a game and restoring a specific version is the main path. Games group only by a library ROM (verified or associated) or a verified ROM identity; unmatched and ambiguous histories are never merged by title, and every history keeps its own ID. The gamer switcher shows only that gamer's own histories, and a history hidden by the gamer or filters is deselected so its restore actions disappear. Activity replaces the Sessions view and combines backup sessions and restores. Frontend only: storage, identity and restore safety are unchanged, and backups still start on SD Cards.

[Saves](../features/saves.md#saves), `src/saves-browser.ts`.

## Related history and supersession

The issue #31 stage deferred restore. [ADR 0009](0009-save-restore-retention.md) records the subsequent decision to implement reviewed restore.

## Implementation and issue evidence

[Saves core](../../core/src/saves), [backup issue #30](https://github.com/AlecBytes/romnomicon/issues/30) and [history issue #31](https://github.com/AlecBytes/romnomicon/issues/31).
