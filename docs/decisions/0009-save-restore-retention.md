# 0009 Conservative restore, automation and retention

**Status** Accepted. Retrospective record.

## Context

Restore can overwrite progress and retention can remove stored versions. Both depend on authoritative save histories and confirmed identity.

## Decision and consequences

### Restores are reviewed, single-version, conservative and backed up first (issue #32)

The backend plans one version's file group for one connected, registered card. On the original card it uses captured paths at the same location and active profile. This is the only route for save states.

Cross-card restore is limited to battery saves and RTC files. Require one destination ROM matching the verified system and SHA-1, compatible rules and naming, and the same core for per-core layouts. Custom folders cannot establish cross-card compatibility. Renaming an extension cannot convert a save.

Commit any replaced contents to the confirmed destination gamer's history and journal the restore before writing. On failure, attempt rollback and identify the pre-restore session if recovery is incomplete. There is no bulk or automatic restore, and Compare stays additive.

[Restore a save](../features/saves.md#restore-a-save), [persistence](../architecture/persistence.md#persistence), [save operations](../architecture/saves.md#save-restore).

### Automatic backups are opt-in, app-running and conservative; retention never deletes the latest, pinned or protected versions (issue #33)

Automatic backups need a confirmed, explicitly assigned, non-shared gamer, the confirmed library and identity, and an unambiguous active profile; they run only while the app is open, once per connection, through the manual backup path, and never restore. Retention limits apply per history line, saving a policy never deletes, automatic cleanup needs a preview of the same limits and runs only after complete backups, and contents are deleted only when no kept version references them, after the removals are recorded.

[Automatic backups](../features/saves.md#automatic-backups), [Save backup settings](../features/saves.md#save-backup-settings), [save operations](../architecture/saves.md#automatic-backups-and-retention).

## Implementation and issue evidence

[Restore commands](../../src-tauri/src/saves_restore.rs), [automation commands](../../src-tauri/src/saves_automation.rs), [issue #32](https://github.com/AlecBytes/romnomicon/issues/32) and [issue #33](https://github.com/AlecBytes/romnomicon/issues/33).
