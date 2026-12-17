# 0001 Portable managed library

**Status** Accepted. Retrospective record.

## Context

The app needs an authoritative, portable inventory while importing from independent source collections.

## Decision and consequences

### One active portable library; reviewed copy-only imports

Keep source collections and emulator installations intact. Moving, linking, and managing external directories in place are deferred.

[Library behavior](../features/managed-library.md#managed-master-library), [original product decisions](../MANAGED_MASTER_LIBRARY_FEATURE.md#product-decisions).

### Library creation uses a named child of the selected parent

Allow a drive root or folder containing other files. Reserve a new path exclusively and check import overlap against that child.

[Library behavior](../features/managed-library.md#managed-master-library).

### Ordinary ROM files under `Roms`, portable metadata under `.romnomicon`, authoritative SQLite index

Keep playable files and collection data together; local cached snapshots support offline browsing rather than authorizing writes.

[Persistence](../architecture/persistence.md#persistence).

### Lists select managed entries; SD imports use the managed importer

Keep library review, dependency handling, and provenance at one boundary. Earlier direct reverse-copy and bidirectional sync plans are superseded.

[Library integration design](../plans/managed-master-library.md), [current lists](../features/rom-lists.md#manage-rom-lists).

## Implementation and issue evidence

[Managed-library core](../../core/src/managed) and [Setup commands](../../src-tauri/src/managed.rs).
