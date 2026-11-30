# ROMnomicon agent instructions

Read the [README](README.md), [feature reference](docs/FEATURES.md), [architecture](docs/ARCHITECTURE.md), and [testing plan](docs/TESTING.md). Use the [developer guide](docs/DEVELOPMENT.md) for setup and build commands. The workspace-level `../../AGENTS.md` applies.

- Keep the README focused on the app overview and feature highlights, the feature reference on current behavior, and the developer guide on development workflows. Update the feature reference when behavior changes.

- Library owns reviewed copy-only imports into the managed collection. Lists select managed entries. Main covers comparison and additive uploads to the selected SD card. Keep comparison and copying in the Rust core, native dialog IPC in Tauri, and presentation in Angular.
- Compare is read-only. Copy requires an explicit action and may only add missing listed ROMs, required dependencies, and reviewed BIOS additions to the selected SD card. Preserve the local BIOS tree and existing card contents. Reject reparse points and publish verified files without replacement. Keep BIOS identification and copy policy in the Rust core and use synthetic fixtures for writes.
- Regenerate the bundled ROM reference database only with `tools/reference-builder` from owner-supplied snapshots: No-Intro for cartridges and Redump for discs (approved by the owner on 2026-11-30), following `docs/REFERENCE_DATA.md`. Never commit raw DAT archives or extracted DATs. Recheck each provider's terms and update `reference/NOTICE.md` with each snapshot. Users do not import DATs.
- Update the bundled BIOS catalog from reference metadata only. Record source revisions, check firmware layouts before adding placement rules, and preserve upstream metadata attribution.
- Managed library deletion requires a confirmed preview bound to the exact inventory. Delete only the library's `Roms` and `.romnomicon` trees after revalidating identity and drive, refuse links, keep other items, and never touch source folders.
- SD card removal requires a separately confirmed preview. Revalidate the selected card and files before removal. Preserve listed ROMs and their dependencies, protected directories, and the local library.
- After every ROMnomicon change, run `npm.cmd --silent run release` from the project root. The script verifies the Windows x64 executable and reports whether it was rebuilt or already current. On success, give the owner a link to the executable it reports.
- The earlier Card Settings workflow is preserved on `card-settings-checkpoint`.
- Verified canonical filenames and collision suffixes apply to managed imports only. Custom ROM naming (display names and renamed SD card copies) was abandoned at the owner's request. Its last state is preserved on `custom-naming-checkpoint`. Do not reintroduce it unless the owner asks.
