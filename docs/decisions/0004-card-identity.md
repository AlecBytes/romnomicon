# 0004 Card identity, registry and firmware

**Status** Accepted. Retrospective record.

## Context

Cards may change drive letters or be replaced. Portable identity, live identity, local preferences and firmware evidence have different roles.

## Decision and consequences

### Portable card UUID supplements live Windows volume identity

Friendly identity follows a card across drive letters; a portable record alone cannot authorize writes to a replaced volume. Device UUIDs are backend-generated.

[Metadata identity model](../CARD_METADATA_FEATURE.md#identity-model).

### Card metadata lives in `.romnomicon/card.json`; legacy `roms-curator.txt` is ignored

Reserve one application directory on the card. Store firmware as a BIOS profile ID. Record `createdAt` at registration and `lastSyncedAt` only after successful uploads. The owner chose on 2026-11-30 to delete legacy files manually rather than migrate them. Manifest, sync-history, and preferences files are deferred.

[Card metadata](../CARD_METADATA_FEATURE.md#status), [original request](../SD-Card-Metadata.md#status).

### Firmware detection is an explicit registration step driven by a signature file

Scanning only runs when the owner chooses **Scan Card** for a card without details. Rules cite upstream evidence; shared or family-level markers never select a profile, and the device model is never inferred. RedOnion stays on the OnionOS profile because it shares the marker and layout.

[Scan a card](../features/sd-cards.md#scan-a-card-during-registration), [research](../references/firmware-detection.md).

### `card.json` schema version 2 adds `firmwareVersion`

The owner chose a schema field over notes on 2026-11-30 and does not need older builds to read new cards. Version 1 files are still read and upgraded when saved.

[Card metadata](../CARD_METADATA_FEATURE.md#version-2-schema).

### SD Cards page owns card setup; local registry extends `Settings.cards`

Card registration, details, identity conflicts, Explorer and eject moved off Compare (spec phases 1–2). The registry holds last-known observations and per-library default lists by stable IDs in local app data, never on the card. Refresh is on request because no reliable device-event source is wired up yet.

[SD Cards](../features/sd-cards.md#sd-cards), [card operations](../architecture/card-operations.md#card-operations), [specification](../SD_CARDS_AND_COMPARE_FEATURE.md).

### SD Cards uses a master/detail layout (Option B, issue #7)

A card navigator with search and Connected/Unregistered/Disconnected groups, plus one selected-card workspace, replaces tall rows with repeated button stacks. Presentation only: existing handlers, predicates, dialogs and native safety checks stay authoritative. Selection follows a changed key only through the reported volume identity. No tabs, auto-refresh or new actions.

[SD Cards](../features/sd-cards.md#sd-cards), [approved design](../SD_CARDS_MASTER_DETAIL_FEATURE.md) ([PR #8](https://github.com/AlecBytes/romnomicon/pull/8)).

### USB volumes with removable media are SD card candidates (owner request, 2026-12-09)

A standard reader that reports itself as `Generic MassStorageClass` with a blank card was invisible, because generic USB readers previously needed a root `Roms` folder or a valid `card.json`. Removable media is now enough; fixed USB disks and internal disks stay excluded. A USB flash drive with removable media can appear as an unregistered card; registering, copying and setup remain explicit, reviewed actions.

[Card operations](../architecture/card-operations.md#card-operations), `core/src/native.rs` `sd_descriptor`.

## Related history and supersession

The [project instructions](../../AGENTS.md#essential-constraints) identify `card-settings-checkpoint` as the historical Card Settings workflow. Use the [portable card metadata specification](../CARD_METADATA_FEATURE.md) for the current format.

## Implementation and issue evidence

[Card core](../../core/src/cards.rs), [registration commands](../../src-tauri/src/cards.rs) and [firmware rules](../../core/src/firmware-signatures.json).
