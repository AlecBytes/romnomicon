# 0002 Backend-owned additive Compare

**Status** Accepted. Retrospective record.

## Context

The same workflow compares lists, libraries, folders and cards. A review can become stale before a transfer starts.

## Decision and consequences

### Read-only comparison; explicit additive uploads with verified publication without replacement

Preserve existing card contents. Revalidate identity, reviewed destinations, and required dependencies before writes.

[Card operations](../architecture/compare.md).

### Compare takes independent typed endpoints and acts only on a backend comparison session

Lists, the library, directories and cards share one comparison and additive copy path. Transfers refer to reviewed rows, so the frontend cannot supply write paths and stale reviews fail. Library destinations are read-only, removal stays limited to saved list against SD card, and matching stays filename based; hash comparison is deferred.

[Compare](../features/compare.md#compare-and-copy), [card operations](../architecture/compare.md), [specification](../SD_CARDS_AND_COMPARE_FEATURE.md).

### General system-folder resolver with reviewed unknown folders

Support firmware aliases without making MinUI a special-case workflow; bundled aliases cannot be overridden. The MinUI page below is a separate setup workflow and does not change folder recognition.

[Implemented resolver](../GENERAL_ROM_FOLDER_RECOGNITION_PLAN.md).

## Related history and supersession

[ADR 0003](0003-destructive-previews.md) covers removal. The session decision supersedes direct-path transfer designs.

## Implementation and issue evidence

[Compare commands](../../src-tauri/src/compare.rs) and [comparison architecture](../architecture/compare.md).
