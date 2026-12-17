# 0007 Portable gamer identity and local assignments

**Status** Accepted. Retrospective record.

## Context

Save ownership must follow the gamer across library rebuilds and independent source cards.

## Decision and consequences

### Gamer profiles live in a versioned portable Saves catalog; card assignments stay local (issue #28)

Saves belong to a gamer, ROMs to the library and cards are sources (epic #27). Gamer identity is `Saves/catalog.json` at the managed library root, separate from the SQLite index and app data, so rebuilds, library deletion and app-data loss keep it; the catalog records its owning library and another library's catalog needs a reviewed reattachment. No accounts or hard deletion: archiving keeps the profile and history. Per-library assignments, the shared flag and the off-by-default automatic-backup preference live in the local `CardBinding`; `card.json` v1/v2 are unchanged. Nothing is inferred, re-registration starts unassigned, and automatic backups need a separate confirmation that reassignment or an identity change revokes. Each change is a targeted command rather than a general settings write.

[Gamers](../features/settings.md#gamers), [card assignment](../features/sd-cards.md#assign-a-gamer-to-a-card), [persistence](../architecture/persistence.md#persistence), [card registry](../architecture/card-operations.md#card-operations).

## Implementation and issue evidence

[Gamer catalog](../../core/src/gamers.rs) and [issue #28](https://github.com/AlecBytes/romnomicon/issues/28).
