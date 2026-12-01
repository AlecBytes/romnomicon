# Web demo data

The browser demo (epic #9) runs the shared Angular UI against `DemoBackend` in `src/demo/`, an in-memory implementation of the [frontend backend boundary](ARCHITECTURE.md#frontend-backend-boundary). This page covers its seed data and simulation rules. Status: the backend and seed are implemented (issue #11, part 1); the demo build, banner and reset control arrive with issue #12.

## Rules

- Nothing is persisted. `DemoState` clones the seed on construction and on `DemoBackend.reset()`, so every page load, reset and browser tab starts from the same data. No `localStorage`, `sessionStorage`, IndexedDB, cookies, accounts or server writes.
- The only network access is box art from the public [libretro-thumbnails](https://github.com/libretro-thumbnails) repositories on `raw.githubusercontent.com`. `fetchArt` refuses any other URL. No images are stored in this repository.
- A command without a simulation rejects with `"<command> is not available in the ROMnomicon demo."`; it never reports false success. Native-only actions such as File Explorer reject with an explanation.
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
- **Directories** (`directories[]`): virtual folders for the Compare "Custom directory" endpoint. Their folders are named by system ID.
- **Pickers** (`pickers`): picker title → fictional folder (or folders). Card ROM folder pickers answer `<card root>Roms`. Unknown titles act as a cancelled picker.

The seeded scenario has four cards:

- **Miyoo Mini Plus** (OnionOS): partly synced with Pocket Classics, plus unlisted ROMs and one card-only homebrew file, so copy and removal both have work.
- **RG35XX Plus** (MinUI): nearly empty.
- **Unregistered Allium card**: Scan Card detects Allium on it.
- **Retroid Pocket**: disconnected, showing last-known storage.

## Simulated behavior (part 1)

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
- **Settings**: appearance, window size, sidebar width and Library display.
- **Not simulated yet** (part 2): Setup library creation, import, maintenance and deletion; Art catalogue, import and scraping; ScreenScraper account actions; BIOS scan and preview. These commands currently reject explicitly.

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
- pickers, providers, reset, and independent instances.

Browser tests and deployment checks are issue #13.
