# ROMnomicon agent instructions

The workspace-level [instructions](../../AGENTS.md) apply when available. In a standalone checkout, use this file as the entry point. Read this file first, then load the relevant sections linked below before changing a subsystem. There is no requirement to read every document for every task.

## App and stack

- ROMnomicon is a local Windows desktop app for a portable managed ROM collection, reusable game lists, and reviewed SD card uploads.
- Stack: Angular 21 / TypeScript, Tauri 2, Rust, bundled SQLite through `rusqlite`, and Windows native integration. Exact dependency versions belong in [package.json](package.json), the [core manifest](core/Cargo.toml), the [desktop manifest](src-tauri/Cargo.toml), and their lockfiles.
- Angular owns presentation; Tauri owns desktop integration, native dialogs, IPC, and local preferences; the Rust core owns inventory, identification, comparison, transfer policy, and managed-library data.
- **Setup** owns library location and reviewed copy-only imports. **MinUI** installs MinUI and the owner's customizations on a registered Miyoo Mini Plus or Mini Flip card through previewed plans. **Library** browses the collection and runs maintenance. **ROM Lists** selects managed entries. **SD Cards** registers, configures, remembers and ejects cards and hands a card to Compare. **Compare** compares a list, the library, a directory or a card with another endpoint and additively copies to a card or directory. **Art**, **BIOS**, and **Settings** provide their respective workflows.
- Code lives in `src/`, `src-tauri/`, and `core/`. Internal `rom-curator` names and the `local.romcurator.desktop` identifier remain intentional; see the [project layout](docs/DEVELOPMENT.md#project-layout).

## Essential constraints

- Compare is read-only. Copy requires an explicit action and may only add source-only ROMs and required dependencies to the compared SD card or custom directory, plus reviewed artwork and BIOS additions to an SD card. Never write into a managed library from Compare; imports go through Setup. Copy, removal, artwork and BIOS commands act on a backend comparison session, not frontend-supplied destination paths. Preserve the local BIOS tree and existing card contents. Reject reparse points and publish verified files without replacement. Keep BIOS identification and copy policy in the Rust core and use synthetic fixtures for writes.
- Regenerate the bundled ROM reference database only with `tools/reference-builder` from owner-supplied snapshots: No-Intro for cartridges only (#51), following `docs/REFERENCE_DATA.md`. Never commit raw DAT archives or extracted DATs. Recheck each provider's terms and update `reference/NOTICE.md` with each snapshot. Optional owner-provided Redump DATs stay local and are never bundled.
- Update the bundled BIOS catalog from reference metadata only. Record source revisions, check firmware layouts before adding placement rules, and preserve upstream metadata attribution.
- Managed library deletion requires a confirmed preview bound to the exact inventory. Delete only the library's `Roms` and `.romnomicon` trees after revalidating identity and drive, refuse links, keep other items, and never touch source folders.
- SD card removal requires a separately confirmed preview. Revalidate the selected card and files before removal. Preserve listed ROMs and their dependencies, protected directories, and the local library.
- Save discovery and backups read the card without writing. Restore requires a separate backend-owned preview and revalidation. Cross-card restore requires verified ROM identity and a compatible save format, rule and core. Save states stay on their source card, location and profile. Commit the destination gamer’s pre-restore backup before replacing data. Protect latest, pinned and protected versions during retention.
- Shared Angular UI calls native capabilities only through the injected `Backend` and `NativePlatform` contracts in `src/backend/`; only `src/backend/tauri-*.ts` may import Tauri (`npm.cmd run check:native-boundary`). When adding or changing a Tauri command, update the typed command map in `src/backend/commands.ts`, `DemoBackend` and its unit tests in the same change (`npm.cmd run check:contract` and the strict compile enforce coverage). The demo must reject unsupported operations explicitly, never return false success. Add a Playwright test in `e2e/` when a new user-facing workflow can be shown in the demo.
- The earlier Card Settings workflow is preserved on `card-settings-checkpoint`.
- Verified canonical filenames and collision suffixes apply to managed imports only. Custom ROM naming (display names and renamed SD card copies) was abandoned at the owner's request. Its last state is preserved on `custom-naming-checkpoint`. Do not reintroduce it unless the owner asks.

## Load context by task

| Task | Read the relevant context |
| --- | --- |
| App overview / current behavior | [README](README.md), then the relevant spec in the [documentation index](docs/README.md#current-behavior-and-implementation) |
| Implementation boundaries / data flow | [Subsystem overview](docs/ARCHITECTURE.md#subsystem-boundaries) and the linked implementation note in the [documentation index](docs/README.md#current-behavior-and-implementation) |
| Frontend ↔ backend calls / Tauri commands / web demo parity | [Frontend backend boundary](docs/architecture/frontend-backend-boundary.md#frontend-backend-boundary) and `src/backend/commands.ts`. See [native and demo ADR](docs/decisions/0005-native-and-demo-boundary.md) |
| Web demo backend / seed data | [Web demo data](docs/DEMO_DATA.md), `src/demo/` |
| Web demo deployment / CI | [Deployment](docs/DEPLOYMENT.md), `.github/workflows/` |
| Prior choices / excluded features | [Architecture Decision Records](docs/decisions/README.md#records) |
| Setup / commands / Windows builds | [Developer guide](docs/DEVELOPMENT.md) |
| Validation | Applicable scenarios in the [testing plan](docs/TESTING.md) |
| Library / imports / recovery | [Current library behavior](docs/features/managed-library.md#managed-master-library), [persistence](docs/architecture/persistence.md#persistence), and [import flow](docs/architecture/library-import.md) and [portable library ADR](docs/decisions/0001-portable-managed-library.md), consult the historical [product specification](docs/MANAGED_MASTER_LIBRARY_FEATURE.md) and [implementation plan](docs/plans/managed-master-library.md) for design background |
| Firmware detection at card registration | [Scan a card](docs/features/sd-cards.md#scan-a-card-during-registration), [card operations](docs/architecture/card-operations.md#card-operations), and the [research reference](docs/references/firmware-detection.md); signatures live in `core/src/firmware-signatures.json` and must cite upstream evidence |
| Compare endpoints / sessions | [Compare](docs/features/compare.md#compare-and-copy), [comparison sessions](docs/architecture/compare.md) and [Compare ADR](docs/decisions/0002-compare-sessions.md) |
| Gamer profiles / card gamer assignments | [Gamers](docs/features/settings.md#gamers), [card assignment](docs/features/sd-cards.md#assign-a-gamer-to-a-card), [persistence](docs/architecture/persistence.md#persistence), [card registry](docs/architecture/card-operations.md#card-operations), and the [epic](https://github.com/AlecBytes/romnomicon/issues/27); catalog code lives in `core/src/gamers.rs`, commands in `src-tauri/src/gamers.rs` |
| Card detection / identity / registry / transfers / removal / eject | [Card operations](docs/architecture/card-operations.md#card-operations), [SD Cards](docs/features/sd-cards.md), [Compare](docs/features/compare.md), [identity ADR](docs/decisions/0004-card-identity.md), and [destructive previews ADR](docs/decisions/0003-destructive-previews.md) |
| System folder recognition | [Implemented resolver design](docs/GENERAL_ROM_FOLDER_RECOGNITION_PLAN.md) |
| Save discovery / save layouts | [Save discovery](docs/features/saves.md#discover-saves-on-a-card), [save operations](docs/architecture/saves.md) and the [save layout reference](docs/references/save-layouts.md). Rules live in `core/src/save-rules.json` and must cite upstream evidence. See [save backup ADR](docs/decisions/0008-save-backups.md) |
| Restore / automatic backups / retention | [Restore and backup workflows](docs/features/saves.md#restore-a-save), [save operations](docs/architecture/saves.md) and [restore and retention ADR](docs/decisions/0009-save-restore-retention.md) |
| Artwork | [Current behavior](docs/features/artwork.md#scrape-library-artwork), [architecture](docs/architecture/artwork.md#artwork), historical [provider design](docs/ROM-Curator-Artwork-Scraper-Implementation.md), and [transfer options design](docs/plans/compare-artwork-transfer-options.md) |
| BIOS policy / catalog | [Current behavior](docs/features/bios.md#manage-bios-files) and [BIOS architecture and source references](docs/architecture/bios.md#bios) |
| Reference database updates | [Reference-data workflow](docs/REFERENCE_DATA.md), [notice](reference/NOTICE.md), and generated [build report](reference/BUILD_REPORT.md). See [reference data ADR](docs/decisions/0006-reference-data.md) |
| Appearance / settings | [Settings behavior](docs/features/settings.md#settings), [presentation architecture](docs/architecture/appearance.md#presentation-and-appearance), and [settings specification](docs/SETTINGS_PLAN.md) |
| MinUI page / kit / card setup plans | [MinUI card setup](docs/features/minui.md#minui-card-setup), [architecture](docs/architecture/minui.md#minui-card-setup) and [MinUI setup ADR](docs/decisions/0010-minui-setup.md). See the image guide below. defaults live in `core/src/minui-layout.json` and the built-in map.txt files and images in `core/minui-defaults/` (embedded by `core/build.rs`), code in `core/src/minui/` and `src-tauri/src/minui.rs` |
| MinUI-specific layouts | Applicable [image guide](docs/OperatingSystems/MinUI/MinUI-Image-Guide.md) or [map.txt reference](docs/OperatingSystems/MinUI/MinUI-ROM-Map-Reference.md); these are firmware references, not permission to restore custom naming |

## Validation and documentation

- When a user-facing workflow changes, review and update its offline Help article in `src/help-content.ts`, including control labels, prerequisites, safety notes and troubleshooting. Keep page shortcuts and contextual Help covered in `e2e/help.spec.ts`.

- Run relevant synthetic Rust tests (`cargo test --workspace --locked` for workspace validation) and `npm.cmd run build` plus `npm.cmd run check:native-boundary`, `npm.cmd run check:contract`, `npm.cmd test` and `npm.cmd run test:e2e` for frontend changes (browser tests cover the demo only, not physical media); use the developer guide and testing plan for task-specific checks. Frontend/browser or release builds do not establish physical-card correctness.
- When writing a manual test checklist for the owner to run in the app, produce a self-contained interactive HTML file in `testing/UI/` (not Markdown), following the [manual test checklist conventions](docs/TESTING.md#manual-test-checklists).
- Skip release checks for documentation-only changes. Run `npm.cmd --silent run release` from the project root when the owner needs a Windows executable to see or test application changes. On success, link the executable the script verifies.
- Update affected feature and architecture documents when behavior changes. Keep the README focused on app overview and the developer guide on development workflows. Issues track tasks. Label plans as historical, implemented, or proposed. A plan does not establish current availability or authorize implementation.
- Review the relevant [ADRs](docs/decisions/README.md) before consequential architecture changes. Record new decisions and owner exclusions there and link successors when superseding a decision. Routine fixes do not require ADRs.
- Preserve unrelated uncommitted work. If documentation and implementation disagree, inspect the relevant code and report the discrepancy; do not use historical plans to restore superseded behavior.
