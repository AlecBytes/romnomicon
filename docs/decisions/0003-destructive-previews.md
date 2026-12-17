# 0003 Separate previews for destructive operations

**Status** Accepted. Retrospective record.

## Context

Deleting a managed library and removing unlisted ROMs from a card have distinct targets and preservation rules.

## Decision and consequences

### Library deletion and card cleanup each require their own confirmed preview

Each operation requires its own confirmation. Revalidate identity and the reviewed inventory before deletion. A changed target or inventory requires a fresh review.

- Library deletion is limited to the active library's `Roms` and `.romnomicon` trees. Preserve `Saves`, unrelated files and all import sources. Refuse links and revalidate the drive.
- Card cleanup requires a saved list compared with an SD card. Recheck the card and selected files, preserving listed games, their dependencies, protected directories and the managed library.

[Library deletion](../features/managed-library.md#managed-master-library), [card cleanup](../features/compare.md#remove-unlisted-roms).

## Implementation and issue evidence

[Library deletion commands](../../src-tauri/src/managed.rs), [card removal commands](../../src-tauri/src/transfer.rs) and [removal policy](../../core/src/workflow/remove.rs).
