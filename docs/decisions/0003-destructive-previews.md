# 0003 Separate previews for destructive operations

**Status** Accepted. Retrospective record.

## Context

Deleting a managed library and removing unlisted ROMs from a card have distinct targets and preservation rules.

## Decision and consequences

### Library deletion and card cleanup each require their own confirmed preview

Bind destructive operations to the exact reviewed inventory and preserve sources, listed dependencies, and protected content.

[Library deletion](../features/managed-library.md#managed-master-library), [card cleanup](../features/compare.md#remove-unlisted-roms).

## Implementation and issue evidence

[Managed-library core](../../core/src/managed) and [Compare commands](../../src-tauri/src/compare.rs).
