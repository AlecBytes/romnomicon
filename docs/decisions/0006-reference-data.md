# 0006 Bundled cartridge metadata and local disc reference data

**Status** Accepted. Retrospective record.

## Context

The desktop app supports offline identification. The reference data that can ship with a public build determines which systems work without local files.

## Decision and consequences

### Offline identification with bundled cartridges and optional local discs (#51)

Bundle only No-Intro cartridge metadata. Rebuild with `tools/reference-builder` from owner-supplied snapshots, recheck provider terms and update the notice for every snapshot. Keep raw archives and extracted DATs out of version control.

Users can supply authorized Redump DATs locally. The app indexes them in memory. Without usable disc data, the importer can still import discs as unidentified entries.

[Reference-data workflow](../REFERENCE_DATA.md), [notice](../../reference/NOTICE.md).

## Related history and supersession

The earlier bundled Redump decision is superseded. See [issue #51](https://github.com/AlecBytes/romnomicon/issues/51) and the [reference builder](../../tools/reference-builder).
