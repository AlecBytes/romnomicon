# Web demo data

The browser demo (epic #9) runs the shared Angular UI against `DemoBackend` in `src/demo/`, an in-memory implementation of the [frontend backend boundary](ARCHITECTURE.md#frontend-backend-boundary). This page covers its seed data and simulation rules. Status: the backend and seed are implemented (issue #11), and so is the demo build with its banner and reset control (issue #12; run it with `npm.cmd run start:demo`, see [development](DEVELOPMENT.md#web-demo)). Automated browser tests and deployment are issues #13 and #14.

## Rules

- Nothing is persisted. `DemoState` clones the seed on construction and on `DemoBackend.reset()`, so every page load, reset and browser tab starts from the same data. No `localStorage`, `sessionStorage`, IndexedDB, cookies, accounts or server writes.
- The only network access is box art from the public [libretro-thumbnails](https://github.com/libretro-thumbnails) repositories on `raw.githubusercontent.com`. `fetchArt` refuses any other URL. No images are stored in this repository.
- `DemoBackend`'s handler table is typed to require every command in `src/backend/commands.ts`, so a new command without a simulation fails to compile. An unknown command name rejects with `"<command> is not available in the ROMnomicon demo."`.
- Actions the browser cannot honestly perform reject with an explanation instead of reporting false success. These are File Explorer, opening websites, ScreenScraper sign-in, and choosing a scrape match by hand.
- Rejections are plain strings, the same as Tauri commands, so the UI's messages read the same.
- Adding or changing a Tauri command means updating `src/backend/commands.ts`, the Tauri adapter if needed, and `DemoBackend` with its tests in the same change.

## Seed files

| File | Edited by | Contents |
| --- | --- | --- |
| `src/demo/seed/library.json` | Generated; do not edit | Every launch entry of the owner's managed library (368 entries, 12 systems): ID, `system/path`, hashes, files, identification evidence, fictional source path, resolved libretro box-art URL or `null`. |
| `src/demo/seed/scenario.json` | Hand-edited | Settings, device profiles, saved lists, virtual cards and directories, picker answers and reference-data text. |

`src/demo/seed-types.ts` defines both shapes. `seed-validate.ts` checks them whenever the demo starts and in `npm.cmd test`: schema versions, unique IDs, list and card references, known systems, sizes for files not in the library, capacity, devices, the box-art host, and that no personal path appears. Any problem stops the demo with a list of every issue.

### Regenerate the library

The exporter reads the desktop app's read-only browse snapshot of the active library (`%APPDATA%\local.romcurator.desktop\library-<library id>.json`). It never opens `library.db` or the ROM files.

```powershell
node tools/demo-seed/export-demo-seed.mjs "$env:APPDATA\local.romcurator.desktop\library-<library id>.json"
```

It rewrites source paths to `C:\Demo\ROM Sources\…` and drops file timestamps. Box art is resolved with the desktop Libretro provider's rules (system repository and `thumbnail_name()` from `src-tauri/src/scrape/libretro.rs`), following libretro's symlinked aliases; misses are listed and stored as `null`. The script fails if the snapshot is not the expected 368 identified records or a personal path survives. `--offline` skips the artwork lookups. Update `EXPECTED_RECORDS` deliberately when the library changes.

### Edit the scenario

Files on cards and directories use the library's `system/path` form. A file that is not in the library needs `bytes`. `art: true` means box art is already on the card.

- **Lists** (`lists[]`): `id`, `name`, `artworkType` and `items`, which are library paths.
- **Cards** (`cards[]`):
  - `volume`: root, label, name and identity. Use `null` for a disconnected card.
  - `capacity` and `reservedBytes`: free space is computed from these and the files on the card.
  - `folders`: the system → ROM folder names that exist on the card.
  - `record`: `card.json` schema version 2, or `null` for a card with no details.
  - `registered`, `registeredAt`, `lastSeenAt` and `defaultList`.
  - `firmware`: the result returned by Scan Card.
  - `files`.
- **Gamers** (`gamers[]`): fictional family profiles in the seeded library's Saves catalog, in the same shape as `core::gamers::Gamer`. IDs are lower-case UUIDs and names are unique. Each card may have a `gamer` assignment (`gamerId`, optional `shared` and `autoBackup`) for the seeded library; only registered cards can have one.
- **Directories** (`directories[]`): virtual folders for the Compare "Custom directory" endpoint. Their folders are named by system ID.
- **Pickers** (`pickers`): picker title → fictional folder (or folders). Card ROM folder pickers answer `<card root>Roms`, and the generic-firmware SD BIOS picker answers `<card root>BIOS`. Unknown titles act as a cancelled picker.
- **Import sources** (`importSources[]`): virtual Setup source folders. Each file has:
  - its source path;
  - the `folder` that decides its system: a system ID, or a name such as `Pocket Misc` that Setup asks the owner to map;
  - the library filename, size and identification status;
  - its libretro box art.

  Files whose library path already exists import as duplicates. The seeded `C:\Demo\New Finds` has three new titles, one unidentified file, one file in an unmapped folder and three duplicates.
- **Artwork** (`artwork`):
  - `missing` lists systems or entries whose box art is not stored yet. The seed leaves all Nintendo 64 art for Art scraping to reveal.
  - `localImages` lists entries with loose images that Art can import; one has two candidates.
- **BIOS** (`bios.files`): the local BIOS folder's files, by reference name and systems. No BIOS data exists anywhere in the demo. Each card lists the BIOS files already on it in `bios`.

The seeded scenario has four cards:

- **Miyoo Mini Plus** (OnionOS): partly synced with Pocket Classics, plus unlisted ROMs and one card-only homebrew file, so copy and removal both have work.
- **RG35XX Plus** (MinUI): nearly empty.
- **Unregistered Allium card**: Scan Card detects Allium on it.
- **Retroid Pocket**: disconnected, showing last-known storage.

## Simulated behavior

- **Compare** follows [card operations](ARCHITECTURE.md#card-operations).
  - Matching uses exact filenames per canonical system, regardless of subfolder.
  - A list source has one row per listed title; other sources have one row per name across both sides.
  - Capabilities come from the endpoint kinds, and the managed library is never a write target.
  - Copy, artwork, folder review and removal act only on the current comparison session and on source-only rows. Folder review is offered for systems that have no folder on the destination.
- **Copy**:
  - Shows progress and honours cancellation, keeping files already copied.
  - Checks free space and updates the card inventory.
  - Marks approved box art as present.
  - Sets `lastSyncedAt` after an uncancelled card upload.
- **Removal** removes exactly the reviewed unlisted files, and refuses a preview that no longer matches.
- **Cards**: registration, edits with revision checks, new device profiles, firmware scan with cancel, default lists, forget and eject all update the same state that SD Cards and Compare read.
- **Gamers** (`src/demo/demo-gamers.ts`): the seed has Alex, Riley, Sam and the archived Grandpa Lou. The Miyoo card belongs to Riley, the RG35XX card is shared and the disconnected Retroid card still shows Grandpa Lou as archived. Catalogs are kept per library root, so a new library starts without gamers and a reopened one shows its own; create, edit, archive, restore, reattachment review and card assignment follow the desktop rules. Forgetting a card or assigning it a new ID clears its assignment.
- **Saves**: save backup, restore and automatic backup previews discover fictional, typed results built from a registered, connected card's firmware and ROMs (`src/demo/demo-saves.ts`): Onion profiles, slots and companions; MinUI tag and full-filename matches with an unverified-release warning; and `needsConfiguration`, `unsupported` or `unknownFirmware` statuses. Unregistered and disconnected cards are refused. Custom folders, RetroArch settings and ROM hash checks reject because they would read real card contents.
- **Save backups** (`src/demo/demo-save-backups.ts`): `preview_save_backup`, `run_save_backup`, `cancel_save_backup` and `card_save_backups` follow the desktop gamer rules (the Miyoo card defaults to Riley, the shared RG35XX card needs a choice, archived gamers are refused) and run only the latest reviewed plan with the reviewed gamer. Histories are kept in memory per library root and gamer and reset with the seed. File contents are fictional: each "hash" is derived from the card, path, size and time, so an identical run reports unchanged files. Cancellation keeps files copied before it, like the desktop. The card is never changed, and ROM hash checks reject as they do for discovery.
- **Saves page** (`src/demo/demo-saves-library.ts`, seed in `src/demo/demo-saves-seed.ts`): `list_saves`, `save_line`, `save_session`, `annotate_save_version`, `associate_save`, `export_save`, `preview_save_removal` and `remove_save_versions` follow the desktop derivation and edit rules over the in-memory histories. The seed holds ten fictional sessions (`5e55a0de-0000-4000-8000-0000000000NN`): Alex's Pokemon Gold on the forgotten "Miyoo Mini - Hand-me-down" card (four versions with a clock companion, one returning to earlier contents), a partial session with a failed file and warnings, and a separate one-time line on the disconnected Retroid card with a save now missing; Riley's independent Pokemon Gold, a state with a preview and an unmatched "Mario Kart SC (Fan Translation).gba" save to associate on the forgotten "TrimUI Brick - Loaner" card; and archived Lou's history with an interrupted session. Sam has none, and the Miyoo Mini Plus - Main and RG35XX Plus cards start without backups. Export answers the `Choose where to export the save` picker with `C:\Demo\Save exports`, remembers exported names per folder and refuses repeats; nothing is written anywhere. Edits and exports reset with the seed.
- **Save restore** (`src/demo/demo-save-restore.ts`): `preview_save_restore`, `run_save_restore` and `cancel_save_restore` follow the desktop rules, refusals and evidence. Restored files are kept per card in `DemoCard.saveWrites`, so later discoveries and backups see them; pre-restore backups are version 2 sessions of the destination gamer and restores appear in `list_saves().restores`. The demo treats save formats as matching when the rule IDs are equal. Right after reset: Alex's Link's Awakening DX from the forgotten OnionOS card restores to the Miyoo Mini Plus - Main card (which holds an auto-resume state for it, so the risk and the left-unchanged list appear), restoring an older version to the same card backs up the card's copy first, Alex's Pokemon Gold auto-resume state is blocked as a state, and Alex's `Donkey Kong (World) (SGB Enhanced)` save is blocked because the Main card holds the (Rev 1) release. A seeded restore of Super Metroid to the Retroid card is listed as incomplete. Everything resets with the seed.
- **Automatic backups and retention** (`src/demo/demo-save-automation.ts`): the nine automation commands follow the desktop eligibility, skip reasons, token rules and retention plan over the in-memory histories, with stored sizes taken from entry sizes. `DemoMode.setCardConnected` backs the demo-only **Simulate removing card** and **Simulate inserting card** buttons on SD Cards (hidden for the Retroid card, which has no simulated drive); inserting a confirmed card runs one automatic backup. No seeded card has automatic backups on, and policies, attempts, previews and cleanups reset with the seed.
- **Settings**: appearance, window size, sidebar width and Library display.
- **Setup**:
  - Creating a library makes a new, empty library with no lists. The sample library is put aside, and **Open existing library** restores it.
  - Import scans the virtual sources with discover and fingerprint progress, and asks for mappings for unknown folders. It then imports the reviewed selection with copy progress.
  - Duplicates are counted, and cancellation keeps completed files.
  - Imported entries get simulated hashes, flagged as `"simulated": true` in their evidence.
  - Maintenance shows progress. A rebuild clears lists and artwork associations, as on the desktop.
  - Deletion needs the token from its preview.
- **Art**:
  - Only stored box art is shown.
  - Scraping simulates the Libretro provider for 2D box art. It contacts no server or account.
    - It reveals the hotlinked image for each title.
    - It skips art that is already stored, unless **Replace** is on.
    - Titles without a libretro image are reported as unmatched, and so are other media types.
    - The ScreenScraper provider reports that its setup is missing.
  - Image import marks the reviewed local images as stored.
- **BIOS**:
  - Scanning `C:\Demo\BIOS` records the inventory in settings.
  - Placement follows the firmware rules in `core/src/bios.rs`: the folder per firmware, MinUI's per-system subfolders, and the accepted filenames.
  - Each system on the card or in the selection gets a row: `present`, `ready`, `missing` or `no-mapping`.
  - Copy uploads only the rows of the reviewed plan, and each plan can be used once.

## Tests

`npm.cmd test` runs the Vitest specs in `src/demo/*.spec.ts`. They cover:

- seed validation;
- the List → Compare → copy → Compare cycle, with storage;
- copy cancellation;
- removal and stale-review refusal;
- registration with firmware scan;
- default lists;
- eject;
- folder review for a directory;
- the read-only library;
- artwork packets;
- pickers, providers, reset, and independent instances;
- Setup import, with folder mapping, overlap refusal and cancellation;
- creating, reopening and deleting a library;
- maintenance;
- scraping, scrape cancellation and media limits;
- refusal of ScreenScraper account actions;
- local art import;
- BIOS scan, preview and upload;
- gamers: seeded profiles, create/rename/archive/restore, assignment and automatic-backup confirmation, forget and re-registration, library scoping, reattachment review, seed validation and reset (`demo-gamers.spec.ts`).
- save backups: default and one-time gamers, shared and archived refusals, companions, the full inventory, unchanged runs, plan binding, cancellation and reset (`demo-save-backups.spec.ts`).
- Saves page: lines, versions, companions, missing saves, edits, association rules, export collisions, removal and reset (`demo-saves-library.spec.ts`).
- save restore: modes, evidence, blocked states and revisions, cross-gamer confirmation, pre-restore ownership, stale reviews, unchanged runs, card updates and reset (`demo-save-restore.spec.ts`).
- automatic backups and retention: connections, eligibility, queueing, interruption, retention protection, tokens, cleanup, storage, integrity and reset (`demo-save-automation.spec.ts`).

Browser tests and deployment checks are issue #13.
