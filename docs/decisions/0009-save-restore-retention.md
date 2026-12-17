# 0009 Conservative restore, automation and retention

**Status** Accepted. Retrospective record.

## Context

Restore can overwrite progress and retention can remove stored versions. Both depend on authoritative save histories and confirmed identity.

## Decision and consequences

### Restores are reviewed, single-version, conservative and backed up first (issue #32)

A restore writes one version's group to one connected, registered card from a backend plan whose every destination path comes from the card's validated save rule and ROM identity. Moving a save to another card requires the same verified ROM (SHA-1) and the same save format, rule pattern set and core; extension renaming is never evidence, and no converter is built. Save states only go back to the card, location and profile they came from. Anything replaced is first committed to the destination gamer's history (the confirmed destination gamer, not the source), a journal record precedes card writes, and a failed group is rolled back and reported honestly. There is no bulk or automatic restore, and Compare stays additive.

[Restore a save](../features/saves.md#restore-a-save), [persistence](../architecture/persistence.md#persistence), [card operations](../architecture/saves.md).

### Automatic backups are opt-in, app-running and conservative; retention never deletes the latest, pinned or protected versions (issue #33)

Automatic backups need a confirmed, explicitly assigned, non-shared gamer, the confirmed library and identity, and an unambiguous active profile; they run only while the app is open, once per connection, through the manual backup path, and never restore. Retention limits apply per history line, saving a policy never deletes, automatic cleanup needs a preview of the same limits and runs only after complete backups, and contents are deleted only when no kept version references them, after the removals are recorded.

[Automatic backups](../features/saves.md#automatic-backups), [Save backup settings](../features/saves.md#save-backup-settings), [card operations](../architecture/saves.md).

## Implementation and issue evidence

[Restore commands](../../src-tauri/src/saves_restore.rs), [automation commands](../../src-tauri/src/saves_automation.rs), [issue #32](https://github.com/AlecBytes/romnomicon/issues/32) and [issue #33](https://github.com/AlecBytes/romnomicon/issues/33).
