# Decision index

This index records established product and architecture choices, not a backlog. [Features](FEATURES.md) describes current behavior; [architecture](ARCHITECTURE.md) describes how it works. Historical specifications preserve design context and may contain superseded details. Approval dates and rationale are recorded only where supported by the existing instructions or specifications.

## Managed collection and identity

| Choice | Reason or constraint | Details |
| --- | --- | --- |
| One active portable library; reviewed copy-only imports | Keep source collections and emulator installations intact. Moving, linking, and managing external directories in place are deferred. | [Library behavior](FEATURES.md#managed-master-library), [original product decisions](MANAGED_MASTER_LIBRARY_FEATURE.md#product-decisions) |
| Library creation uses a named child of the selected parent | Allow a drive root or folder containing other files. Reserve a new path exclusively and check import overlap against that child. | [Library behavior](FEATURES.md#managed-master-library) |
| Ordinary ROM files under `Roms`, portable metadata under `.romnomicon`, authoritative SQLite index | Keep playable files and collection data together; local cached snapshots support offline browsing rather than authorizing writes. | [Persistence](ARCHITECTURE.md#persistence) |
| Lists select managed entries; SD imports use the managed importer | Keep library review, dependency handling, and provenance at one boundary. Earlier direct reverse-copy and bidirectional sync plans are superseded. | [Library integration design](plans/managed-master-library.md), [current lists](FEATURES.md#manage-rom-lists) |
| Canonical filenames and collision suffixes apply only to managed imports | Preserve sources and descriptor references. Custom display naming and renamed SD copies were abandoned by the owner; do not restore them without a request. | [Agent constraints](../AGENTS.md#essential-constraints), [library behavior](FEATURES.md#managed-master-library) |

## Identification and card operations

| Choice | Reason or constraint | Details |
| --- | --- | --- |
| Offline identification with bundled No-Intro cartridge and Redump disc metadata | Users do not import DATs. Owner approved these providers on 2026-11-30; regeneration uses owner-supplied snapshots, reviewed terms, and attribution. | [Reference-data workflow](REFERENCE_DATA.md), [notice](../reference/NOTICE.md) |
| Read-only comparison; explicit additive uploads with verified publication without replacement | Preserve existing card contents. Revalidate identity, reviewed destinations, and required dependencies before writes. | [Card operations](ARCHITECTURE.md#card-operations) |
| Separate BIOS review and upload; reference metadata only | ROM uploads do not implicitly authorize BIOS writes. Identification coverage and firmware placement coverage are separate. | [BIOS architecture](ARCHITECTURE.md#bios) |
| Portable card UUID supplements live Windows volume identity | Friendly identity follows a card across drive letters; a portable record alone cannot authorize writes to a replaced volume. Device UUIDs are backend-generated. | [Metadata identity model](CARD_METADATA_FEATURE.md#identity-model) |
| Card metadata lives in `.romnomicon/card.json`; legacy `roms-curator.txt` is ignored | Reserve one application directory on the card. Store firmware as a BIOS profile ID. Record `createdAt` at registration and `lastSyncedAt` only after successful uploads. The owner chose on 2026-11-30 to delete legacy files manually rather than migrate them. Manifest, sync-history, and preferences files are deferred. | [Card metadata](CARD_METADATA_FEATURE.md#status), [original request](SD-Card-Metadata.md#status) |
| Library deletion and card cleanup each require their own confirmed preview | Bind destructive operations to the exact reviewed inventory and preserve sources, listed dependencies, and protected content. | [Library deletion](FEATURES.md#managed-master-library), [card cleanup](FEATURES.md#remove-unlisted-roms) |
| Firmware detection is an explicit registration step driven by a signature file | Scanning only runs when the owner chooses **Scan Card** for a card without details. Rules cite upstream evidence; shared or family-level markers never select a profile, and the device model is never inferred. RedOnion stays on the OnionOS profile because it shares the marker and layout. | [Scan a card](FEATURES.md#scan-a-card-during-registration), [research](references/firmware-detection.md) |
| `card.json` schema version 2 adds `firmwareVersion` | The owner chose a schema field over notes on 2026-11-30 and does not need older builds to read new cards. Version 1 files are still read and upgraded when saved. | [Card metadata](CARD_METADATA_FEATURE.md#version-2-schema) |
| Compare takes independent typed endpoints and acts only on a backend comparison session | Lists, the library, directories and cards share one comparison and additive copy path. Transfers refer to reviewed rows, so the frontend cannot supply write paths and stale reviews fail. Library destinations are read-only, removal stays limited to saved list against SD card, and matching stays filename based; hash comparison is deferred. | [Compare](FEATURES.md#compare-and-copy), [card operations](ARCHITECTURE.md#card-operations), [specification](SD_CARDS_AND_COMPARE_FEATURE.md) |
| SD Cards page owns card setup; local registry extends `Settings.cards` | Card registration, details, identity conflicts, Explorer and eject moved off Compare (spec phases 1–2). The registry holds last-known observations and per-library default lists by stable IDs in local app data, never on the card. Refresh is on request because no reliable device-event source is wired up yet. | [SD Cards](FEATURES.md#sd-cards), [card operations](ARCHITECTURE.md#card-operations), [specification](SD_CARDS_AND_COMPARE_FEATURE.md) |
| SD Cards uses a master/detail layout (Option B, issue #7) | A card navigator with search and Connected/Unregistered/Disconnected groups, plus one selected-card workspace, replaces tall rows with repeated button stacks. Presentation only: existing handlers, predicates, dialogs and native safety checks stay authoritative. Selection follows a changed key only through the reported volume identity. No tabs, auto-refresh or new actions. | [SD Cards](FEATURES.md#sd-cards), approved design `docs/SD_CARDS_MASTER_DETAIL_FEATURE.md` (PR #8) |
| General system-folder resolver with reviewed unknown folders | Support firmware aliases without making MinUI a special-case workflow; bundled aliases cannot be overridden. | [Implemented resolver](GENERAL_ROM_FOLDER_RECOGNITION_PLAN.md) |

## Presentation and integration

| Choice | Reason or constraint | Details |
| --- | --- | --- |
| Angular presentation, Tauri desktop integration, Rust core policy | Keep comparison and filesystem safety policy outside the UI. SQLite is bundled through `rusqlite`. | [Stack and boundaries](ARCHITECTURE.md#tech-stack) |
| Shared UI reaches native code only through injected `Backend` and `NativePlatform` contracts | One Angular UI serves the desktop app and the planned browser demo (issue #9). A typed command map keyed by the exact Tauri command names keeps every implementation checked against the same payloads and results; only `src/backend/tauri-*.ts` imports Tauri, enforced by `npm run check:native-boundary`. Unsupported demo operations must fail explicitly. | [Frontend backend boundary](ARCHITECTURE.md#frontend-backend-boundary), issue #10 |
| Local artwork storage; provider scraping is explicit | Offline transfers use stored images; missing artwork does not silently trigger provider requests. Compare artwork selection is independent of saved list and scraper preferences. | [Artwork architecture](ARCHITECTURE.md#artwork), [transfer options design](plans/compare-artwork-transfer-options.md) |
| Shared Sweetie 16 roles and pixel-styled components | Preserve established appearance across views and overlays; Retro Vibes is the light default and Retro Emo is the dark pairing. | [Appearance](ARCHITECTURE.md#presentation-and-appearance), [settings](FEATURES.md#settings) |
| Independent Library display preferences | Library can select separate artwork for listings and Details, display confirmed reference names, and remember the last system per library. | [Settings](SETTINGS_PLAN.md#library), [implementation plan](plans/library-display-settings.md) |
| Retain internal `rom-curator` names and app-data identifier | The current app is ROMnomicon; existing internal names are not instructions to rename persistence or build paths. | [Project layout](DEVELOPMENT.md#project-layout) |

## Historical checkpoints and document maintenance

- `card-settings-checkpoint` preserves the earlier Card Settings workflow; it is not the current card metadata format.
- `custom-naming-checkpoint` preserves abandoned custom naming; it is not an implementation target.
- [Release scope](IMPLEMENTATION_PLAN.md), the managed-library plans, and the original scraper document are historical context. Follow their status notices before using detailed instructions.
- Add or amend an entry when an owner decision or implemented architecture changes. Link to the authoritative detail; do not infer approval, completion, or rationale from a proposed plan.
