# Testing plan

## Automated checks and web demo parity

CI (`.github/workflows/ci.yml`) runs on every pull request. The [demo deployment workflow](DEPLOYMENT.md) runs its own web checks on every push to `main`, so merging a PR updates the live demo.

| Check | Command | Catches |
| --- | --- | --- |
| Desktop candidate source | `python scripts/test-desktop-source.py` | Unexpected artwork, changed media, missing branding, and extra Rust embed or Angular logo inputs in the committed revision. |
| Native boundary | `npm.cmd run check:native-boundary` | Shared UI importing Tauri outside `src/backend/tauri-*.ts`. |
| Command contract | `npm.cmd run check:contract` | A Tauri command registered in `src-tauri/src/main.rs` but missing from `src/backend/commands.ts`, or the reverse. |
| Demo coverage | `npm.cmd test` (strict compile) | `DemoBackend` lacking a handler for any command in the map, or handling it with the wrong argument or result types. |
| Unit tests | `npm.cmd test` | Seed integrity and simulated workflows (`src/demo/*.spec.ts`). |
| Builds | `npm.cmd run build`, `npm.cmd run build:demo` | Either Angular target failing to compile. |
| Browser regression | `npm.cmd run test:e2e` | Workflows, assets and isolation in the built demo under `/romnomicon/` (`e2e/`). |
| Rust | `cargo test --workspace --locked` (Windows job) | Core and desktop behavior with synthetic fixtures. |

`npm.cmd run test:e2e` builds the demo, serves it with `scripts/serve-demo.mjs` at `http://localhost:4310/romnomicon/`, and runs Playwright in Chromium. Run `npx.cmd playwright install chromium` once first. To rerun the tests without rebuilding, use `npx.cmd playwright test`; add `--ui` or `--headed` to watch them.

The tests cover:

- opening Library at the project path, with the banner, logos, fonts and box art;
- the banner's viewport advisories at wide, narrower-desktop, narrow portrait and narrow landscape sizes, updating on resize and rotation without a reload;
- filtering ROMs;
- creating and renaming a list;
- registering a card after Scan Card;
- List → Compare → upload → Compare, with the card's last upload time;
- the removal review, both cancel and confirm;
- BIOS scan and Art scraping;
- Settings > Gamers, card gamer assignment (including a disconnected card) and registration without a restored assignment (`e2e/gamers.spec.ts`);
- manual save backups from the card page: review, companions, report, history, an unchanged second run, a shared card's one-time choice in a narrow window, a disconnected card and reset (`e2e/save-backups.spec.ts`);
- the Saves page: the game-first list with the gamer switcher, divergent histories of one game kept apart per gamer, card and save type, selection dropped when a gamer or filter hides it, search, collapsible filters and sorting, the Activity feed with filters, session details and navigation back to Browse saves, pins and notes surviving navigation and cleared by reset, association, export refusing a repeat, removal keeping the latest, **View in Saves** from a card, archived gamers and forgotten cards, keyboard tabs and lists, and a narrow window (`e2e/saves-page.spec.ts`);
- save restore: a cross-card battery save, a same-card rollback with its pre-restore backup, cross-gamer confirmation and backup ownership, a blocked state offering export, a blocked revision, **Restore a save…** from a card, a narrow window and reset (`e2e/save-restore.spec.ts`);
- automatic backups and retention: opting in, a simulated removal and insertion creating an automatic session, shared and archived refusals, **Back up now**, a cleanup preview keeping pinned and latest versions, cleanup removing versions from the timeline, the automatic-cleanup preview requirement, storage and integrity reports, a narrow window and reset (`e2e/save-automation.spec.ts`);
- honest native limits;
- theme changes, Reset demo and reload;
- independent browser contexts, menu visibility across reloads, keyboard toggles, navigation reset and Help shortcuts to hidden pages.

A shared fixture fails any test with:

- console or page errors;
- HTTP errors or failed requests;
- any network access outside the app, including external artwork requests.

Maintenance rules:

- A change to a Tauri command updates `src/backend/commands.ts`, `DemoBackend` and its unit tests in the same change.
- Unsupported demo actions reject with an explanation and never return false success.
- New user-facing workflows get a browser test when the demo can show them.

These checks validate the shared UI and the simulated demo only. They do not establish physical SD card, Windows integration or release-build correctness; use the desktop scenarios below and the manual checklists for those.

## Manual test checklists

Use the [Windows installer checklist](../testing/UI/windows-installer-manual-tests.html) on disposable x64 VMs. Record results for the exact candidate separately from CI and retain them with the [release review](DISTRIBUTION.md).

Checklists the owner runs by hand against the Windows executable are interactive HTML files in `testing/UI/`, named `<feature>-manual-tests.html`. [managed-library-manual-tests.html](../testing/UI/managed-library-manual-tests.html) is the reference example. Each checklist:

- is a single self-contained file that opens directly from disk with no build step, server, or network access (inline CSS and JavaScript only);
- groups tests into ordered sections, each test with numbered steps, the expected result, and Pass / Fail / Blocked / Skip status plus a free-text notes field;
- shows overall progress counts, a filter for not-yet-run and failed/blocked tests, and a reset control;
- saves status and notes in `localStorage` (wrapped in `try`/`catch`) so progress survives a reload;
- exports results as Markdown with **Copy results** and **Download .md** so the owner can paste them back into the chat;
- supports light and dark themes and stays readable at narrow window widths;
- uses the owner's real collection paths where relevant (manual testing runs against `D:\RetroGames\ROMS`) and states any safety precondition, such as using disposable media for write paths.

Helper scripts a checklist calls belong beside it in `testing/UI/`; their generated output goes in the git-ignored `testing/UI/results/`.

## Managed library acceptance

On Setup, select a mounted drive root and a nested folder with existing contents. Confirm the default name, edit it, and check that the full path updates before creation. Try an invalid name and existing empty and populated destinations. Cancel and verify no folder was created. Create at an unused path, reopen it directly, and import from a sibling folder. Check that selecting the parent or any folder inside the library as a source shows both paths in the overlap error.

Run `cargo test --workspace --locked` on Windows. Managed-library tests create disposable synthetic folders under `target/test-fixtures`. Detection tests import one mixed folder with loose files, headers, a disc set, a reference-only match, a folder-name fallback and an unknown file. Reference tests build synthetic DATs into a reference database and cover bounded parsing, unsafe input, mapping validation, conflicts, unsupported DATs, lookup and verified installation. Managed tests exercise canonical reference naming, collision suffixes, original-name artwork matching, graph copying, duplicate provenance, verified rename, exclusive writers, stale approval, interrupted staging/publication, repeat recovery, consistent backup and rebuilding after index loss.

With the desktop executable, a fresh start opens on Setup with Library disabled. Create an empty collection and restart; with ROMs imported the app opens on Library. Check the Import complete panel, **Go to Library**, sidebar counts, the ROM details panel, search, identification and Missing only filters, and that Library maintenance actions show progress. Import two source systems with artwork, map an unfamiliar folder, confirm identified entries use canonical names and the summary shows the reference dataset, exclude a possible match, confirm NES dumps with a non-No-Intro iNES header are identified under their official `.nes` name and copied byte-for-byte, confirm PlayStation cue/bin, CHD and multi-disc M3U sets are identified (a single CHD under its Redump title, sets under their own names) and a rescan reuses cached CHD track hashes, then create a managed list and upload to scratch media. Unplug a disposable library while idle and check cached browsing and disabled writes. Reconnect and refresh. Verify source hashes, real disk-full handling, hot unplug during staging, separate eject/BIOS/removal reviews, and replacement of the standalone executable while the library stays in place. Check **Settings → ROM reference database** shows the bundled snapshot. Preview **Delete library…**, cancel, then confirm on a disposable library: only `Roms` and `.romnomicon` disappear, other files in the folder and all sources remain, and Compare, Lists and Art return to the no-library state. Use disposable NTFS, FAT32 and exFAT volumes for physical checks.

Run `cargo test --workspace --locked` using synthetic fixtures. Verify exact filename matching across system aliases and subfolders, case differences, matches with different contents, and comparison progress events. Test SD device classification, managed list selection, reviewed imports and SD uploads, and dependency validation. Simulate a disconnect or cancellation before publishing and confirm completed copies are preserved and the copy can be retried. Verify that an archive or settings write failure keeps the active list.

For portable card metadata, validate the complete `.romnomicon/card.json` schema (all properties present, nullable `device`/`firmware`/`lastSyncedAt`, strict UTC timestamps, `lastSyncedAt` not before `createdAt`, firmware profile IDs), UUID canonicalization, every slot/role value, Unicode text, length/control-character limits, safe relative ROM roots, duplicate JSON fields, unknown fields, malformed JSON, and unsupported schema versions. Confirm the backend generates device IDs, a known device can be reused by multiple cards, arbitrary frontend IDs are rejected, and older settings without a device registry still load. Confirm registration creates the directory and file, edits and synchronization preserve the card ID and creation time, a `.romnomicon` file or link is rejected, a failed first registration leaves no empty directory, and a legacy `roms-curator.txt` is ignored and unchanged. Confirm a stale revision, changed volume, duplicate ID, unexpected destination, or verification failure prevents publication and preserves the old record. Confirm `.romnomicon` is never listed for removal even when the ROM root is the card root, and a successful upload to a registered card updates `lastSyncedAt` while a cancelled or failed one does not. If the marker is verified but the post-publish volume check or local settings write fails, confirm the frontend closes the editor, reports the saved marker, and displays the follow-up warning. On disposable FAT32 and exFAT media, create and edit a record, confirm `X:\.romnomicon\card.json` opens correctly outside ROMnomicon, upload a ROM and check `lastSyncedAt`, reinsert under another drive letter, interrupt an update, clone the ID to a second card, resolve both conflict paths, and confirm ROM/BIOS/removal/eject behavior still observes the existing card locks. Never use the owner's only copy for write-path validation.

Check Settings persistence across restart for all three menu positions, all five themes, and window dimensions. Confirm appearance updates save immediately and the selected theme applies across pages, dialogs, and the copy menu. Settings with missing appearance fields use Top and Retro Vibes at 1050 × 760. The former Default theme loads as Retro Vibes. Verify left/right navigation becomes a sidebar and returns to the top on narrow windows. Resize the app, wait 10 seconds after the last resize, and confirm the exact logical-pixel dimensions are saved and restored on restart. In Settings, apply a custom width and height, verify the window changes and persists, then use **Reset to default** and verify 1050 × 760. Check minimum/maximum validation and that invalid dimensions are not saved. Open a managed ROM library and choose the separate BIOS directory from Settings; confirm Compare/ROM Lists use the ROM path and the BIOS page shows the new path and completed inventory scan. Confirm folder-picker cancellation leaves the saved path unchanged and overlap/scan errors are shown without replacing valid settings.

In ROM Lists, drag the Systems divider across its allowed range and confirm it stops before the editor becomes unusable. At the narrowest sidebar width, verify long system names show an ellipsis and never overlap the game counts; hovering a shortened name shows its full label. Verify Arrow Left/Right resize by one step, Home/End reach the limits, changes persist after restart, and stale out-of-range values are clamped.

Validate the bundled system-folder catalogue for duplicate canonical IDs, aliases, and terminal tags. Exercise full names, abbreviations, owner-renamed tagged folders, mixed case, Unicode, and whitespace variants. Unknown directories with ROM-like files must block Compare until mapped or ignored; support and artwork folders must not be inferred as systems. Verify mappings persist atomically and cannot override bundled aliases.

For copying, verify a unique long-name destination is reused, a missing destination requires approval before creation, multiple matching directories require selection, and a stale choice is rejected. In destination review, verify **Create suggested folder** selects the proposed name and **Browse for existing folder** opens at the destination root and accepts a matching direct child only. Cancel the picker, choose a folder outside the root, choose a nested folder, and choose an unrecognized or wrong-system folder; cancellation must leave the choice unchanged and invalid selections must keep approval disabled. The MinUI fixture must reuse `Game Boy Advance (MGBA)` without creating `gba` or `GBA`.

Run `npm.cmd run build` and the Windows Tauri build. With a test card, verify the dropdown excludes internal disks and unrelated USB storage. Check root `Roms` detection, the on-card folder fallback and drive refresh after swapping cards. On scratch FAT32 and exFAT media, verify reviewed imports from SD and uploads, a conflicting dependency, an interrupted copy and refreshed match counts.

In Compare, verify a new comparison starts with both sections collapsed, with accurate ROM differences and BIOS counts or status. Toggle each section with Enter and Space. Check every ROM filter, search, the empty and all-matching states, review path expansion, and keyboard focus. After filtering, copy one row and confirm that only that ROM and its dependencies are added. Confirm that bulk upload uses the full selected list and that open sections, filters, and search survive an automatic refresh after copying or removing ROMs.

For visual checks, open the Windows executable with sample data. Check Retro Vibes and Retro Emo at the default 1050 × 760 and minimum 760 × 560 layouts. Confirm the two action groups wrap and the results tables scroll inside their panels. Confirm Silkscreen and the pixel borders load offline, long filenames remain readable, and compare and copy show progress with or without a known total. The bundled `index.html` should load `styles.css` directly under Tauri’s Content Security Policy.

For a release, use the verified release command in the [developer guide](DEVELOPMENT.md#build-a-windows-x64-release). Check that the Windows executable reports the release version and that the bundle contains the system logos and their license notice.

Test **Remove unlisted ROMs…** using synthetic folders. Check that cancellation leaves the card untouched, the confirmation shows the exact files and their sizes, and a stale preview triggers a new review. Include an unlisted disc set that shares a track with a listed game and confirm the shared track stays in place.

Check **Eject SD card** with synthetic UI responses and a scratch SD card. The button is disabled without a selection and during scans, copies, and removal. A refusal keeps the selected card and comparison. To exercise a refusal on hardware, hold an open file on the test card and check that the app never says it is safe to remove if Windows refuses. Close the file and retry. Check that success clears the card and results, preserves the list, and lets the card appear after reinsertion and **Refresh**. Swap cards at the same drive letter and verify the stale selection cannot eject the replacement.

On readers that eject multiple slots together, check that **Cancel** leaves the reader and results in place. Confirming should ask Windows to eject the whole reader. Use scratch media for the second slot and verify that a Windows refusal still keeps the reader connected.

## Artwork

Automated coverage (synthetic fixtures and mocked HTTP; no network):

- Store: per-type slots, same-stem ROMs with different extensions, confirmed replacement of a single type, and import that leaves the source image unchanged (`core/src/art_library.rs`).
- Card layout: reuse of an existing `.previews` folder, falling back to `Imgs`, conflicts with a differing image under another extension, MinUI `.res` placement for files and disc folders, 200 × 200 fitting, and outdated-review or cancellation cleanup.
- Import preview: `.res` candidates for files and MinUI disc folders. An image shared by two ROMs is flagged and not offered (`src-tauri/src/scrape.rs`).
- Transfers:
  - a combined ROM and artwork upload into a MinUI layout
  - a ROM with no stored image that still copies and reports "missing locally"
  - an artwork-only upload for ROMs already on the card
  - a differing card image that is reported and preserved
  - cancellation before artwork publishing, which writes nothing
- Scraping: exact and normalized Libretro matches, ambiguous variants, invalid images, unsupported systems, artwork that appears during a job, cancellation scope, candidate binding, ScreenScraper credentials, quotas, redirects and redaction, and Automatic routing and fallback.
- Saved lists: lists without an artwork type default to 2D box art, and **No artwork** round-trips.

The optional Libretro network test downloads public PNGs into memory:

```powershell
cargo test -p rom-curator --locked live_libretro_representative_box_art -- --ignored --nocapture
```

Live ScreenScraper tests need approved developer credentials and stay opt-in.

Manual checks with the Windows executable:

- Open **Art** in Retro Vibes and Retro Emo at 1050 × 760 and 760 × 560. The system list, search, missing-only filter, type selector, and action buttons must stay usable, and the job panel and results list must scroll inside their panels.
- Scrape one ROM, the checked ROMs, and a system. Cancel mid-job and confirm completed images stay. Use **Retry failed** and resolve an ambiguous match from the results.
- Run **Import existing artwork** against a copy of a library with `Imgs`, `.previews`, and `.res` images. Check the preview, the shared-image warning, and that the source files are unchanged.
- Save a list with **Screenshot** and use synthetic ROMs with visibly different screenshots and 2D box art. In Compare, confirm the default selection and fallback hint show 2D box art. Check the result rows, review, and copied image on scratch media. Repeat on a fresh fixture with **Use list setting** and check that all three show the screenshot. Verify list settings persist after restart, including **No artwork**.
- Exercise single-ROM, bulk, and artwork-only transfers. With **No artwork**, check that artwork statuses are hidden and **Upload artwork** is disabled. Verify a missing selected image still allows ROM upload, a different destination image is preserved, and selecting MinUI produces its sized PNG at the launcher-relative path.
- Change artwork or firmware after preview and verify an old review cannot authorize a write. Swap cards at the same drive letter and repeat. Confirm refresh and upload completion preserve the choice for the same list and card, while changing either resets it. At both supported window sizes, check keyboard navigation and that artwork remains available with BIOS off.

## Library display settings

- Run `cargo test --workspace --locked` for default loading, partial settings, round-trip persistence, failed writes, scoped reset, per-library history, and independent artwork references and fallback with synthetic files. Run `node --experimental-strip-types --test scripts/library-display.test.ts` for display name and initial system selection tests.
- In Settings, select **Screenshot** for listings and **2D box art** for Details. Browse a synthetic library with both images and enough rows to scroll. Verify both images can load at once and offscreen rows defer image reads. Test fallback with one requested image missing, then set each artwork slot and system logos to **None** and check the reserved space is removed. Check all densities with keyboard navigation at the default and minimum window sizes.
- Verify a confirmed canonical title appears in the listing and Details and can be found by title and managed filename. Check an unidentified entry still shows its full filename and that an offline library shows cached titles and ROM metadata.
- Select different systems in two managed libraries and verify each selection returns after switching libraries and restarting. Check **Go to Library** opens on the imported system and that **Remember last system** off and **Reset Library settings** clear history. Confirm reset preserves ROM Lists, scraper preferences, and the active Compare transfer choice.

## BIOS

- Reopen the BIOS page and restart the app to verify that the previous inventory and timestamp appear without a scan. Check that a successful **Rescan** replaces the snapshot and a failed scan keeps the previous results.

- Use synthetic files and synthetic reference hashes to exercise both SHA-1 and MD5. Verify a renamed BIOS in a nested folder, duplicate contents, an unrecognized file that has a familiar name, and an unreadable entry. Check that BIOS library paths are persisted without changing ROM lists.
- Compare with **Include BIOS** off, with incomplete setup, with a failed BIOS scan, and with each firmware profile. Check that existing games outside the list and source-only ROMs for a new system contribute to the proposal. Upload ROMs with BIOS ready and check **Copy ROMs and BIOS** (one transfer, both counted), **Copy ROMs only** and **Cancel**. Check that **Upload BIOS** copies no ROMs and that a changed comparison invalidates the proposal. Check that a PC Engine cartridge alone does not trigger the CD rule, and a disc does. Confirm that bulk and single-ROM copies leave BIOS files alone. Cancel the **Upload BIOS** review and verify there were no writes, then approve it and check only the reviewed BIOS additions are copied. Verify the **Download BIOS** button is disabled.
- Test an exact present match, mismatched contents, case conflicts, a link or reparse point, path overlap, and a card swap after preview. During copy, induce a disconnect before publishing and cancel after one completed BIOS file. Confirm completed files survive, the worker cleans its own partial file when possible, and retry performs only remaining additions.
- On scratch FAT32 and exFAT cards, verify destination spelling, the missing-directory case, preservation of existing BIOS files, app progress, the final BIOS count, and refreshed statuses. Verify **Remove unlisted ROMs** leaves the BIOS folder and files in place.

## SD Cards

Interactive checklist for the master/detail page: [sd-cards-master-detail-manual-tests.html](../testing/UI/sd-cards-master-detail-manual-tests.html).

- Run `cargo test --workspace --locked` to cover the following with synthetic data:
  - old settings without registry fields, and an unreadable snapshot;
  - every card status from `merge_cards`;
  - default lists that are ok, missing, archived, unavailable or in another library;
  - default-list validation without substitution;
  - forgetting a card;
  - observation updates that are limited to connected cards with a matching identity;
  - `bind_card` preserving the registration time and default lists;
  - the ROM-root states;
  - `Library::list_states`.
- With no library active, open SD Cards. Check that cards are detected, that Compare and default-list controls are hidden or explained, and that Register, Edit details, Open folder and Eject still work.
- On a disposable FAT32 or exFAT card:
  - Register a card with no marker, and then a card that has only `roms-curator.txt`. Verify that the legacy file is unchanged.
  - Edit the name, handheld (new and existing), slot, role, firmware, ROM folder (**Browse…**, **Use detected**, empty) and notes. Restart the app and confirm the details.
  - Rename the configured ROM folder in Explorer and check the missing-folder warning.
- Eject a registered card, restart the app, and verify that it stays listed as **Disconnected** with its last-seen time and **Last known** storage. Reinsert it under a different drive letter and confirm that it is recognized as the same card.
- Assign a default list, then archive that list on ROM Lists. Verify the warning and that Compare from SD Cards does not preselect another list. Clear the default list while the card is disconnected.
- Choose **Compare** on a connected card and check that the card, ROM folder, firmware and default list are prefilled and that nothing is compared or copied. On Compare, check that **Manage in SD Cards** selects and focuses the card and that conflicts link back to SD Cards.
- Mount a cloned card, or the same marker on two volumes, and check **Duplicate card ID**. Reformat a card that keeps its marker and check **Identity changed**. Resolve each one through **This is the same card** or a new ID. Check that an invalid or newer-version marker is reported and preserved.
- Check **Open folder** and **Eject**, including the multi-slot reader confirmation and a card held open by another app. Check that **Forget card…** removes only the local entry and that the card can be registered again.

## Gamers

- Run `cargo test --workspace --locked` to cover, with synthetic fixtures and fictional names:
  - the Saves catalog: first-gamer creation, stable UUIDs across renames, archive and restore without deletion, name, color and avatar validation, uniqueness including archived gamers, preserved invalid, newer and unrecognized stores, version 1 migration, and token-bound reattachment of another library's catalog (`core::gamers`);
  - the catalog surviving an index rebuild and library deletion, and a new library seeing a copied catalog only as foreign until reattached (`managed::tests`);
  - card assignments: old settings round-tripping unchanged, malformed entries dropped, no substitution, archived and unknown gamers refused, shared cards manual only, separate automatic-backup confirmation, reset on reassignment, reconfirmation after an identity change, blocked conflicts, several cards per gamer, archive turning automatic backups off, library scoping, and forget clearing the assignment (`src-tauri` `gamers::tests`, `cards::tests`).
- With a disposable library on the desktop: add gamers, rename one, archive and restore one, and confirm `Saves/catalog.json` keeps the same IDs. Rebuild the index and delete the library, and check that `Saves` is kept. Copy that `Saves` folder into a new library and check that its gamers stay hidden until **Reattach Saves catalog** is confirmed.
- With a disposable registered card: assign a gamer while connected and while disconnected, mark the card shared, allow automatic backups, then reassign and check that they turn off. Accept a new volume identity and check **Confirm automatic backups**. Forget and re-register the card and check that it starts unassigned. Open another library and check that the first library's assignments are not shown.

## Compare endpoints

Interactive checklist: [compare-endpoints-manual-tests.html](../testing/UI/compare-endpoints-manual-tests.html).

- Run `cargo test --workspace --locked` for whole-directory comparison and additive export with disc dependencies, ambiguous and broken entries, cancellation, indexed library items, endpoint parsing, stale sessions, reviewed-row selection, overlapping and library destinations, swapped destination volumes, missing folders and unresolved system folders.
- Compare each allowed pair: list, library, directory and card sources against card, directory and library destinations. Check that a list cannot be a destination and that comparing writes nothing.
- With no library, compare two directories and then two disposable cards, and export from one to the other.
- Export a list into an empty directory, approve the proposed system folders, and verify the copied files and disc dependencies. Run it again and check that existing files are kept.
- Check that transfers are disabled with a reason for a library destination, a destination inside any managed library, overlapping or identical folders, and a duplicate or identity-changed destination card.
- After comparing, change the list, swap the destination drive, or remove a folder, and check that the transfer asks for a new comparison.
- Check that artwork and BIOS actions appear only for a list or library source going to a card, and **Remove Unlisted ROMs** only for a saved list going to a card.
- Cancel a long comparison and a transfer. Check that Import opens Setup with the correct source folder.

## Save discovery

No UI exists yet, so there is no manual checklist. Run `cargo test --workspace --locked` for:

- every enabled rule (OnionOS, MinUI, TortOS, generic RetroArch) with synthetic fixtures named like firmware output;
- Onion active, guest and conflicting profiles; numbered, default and auto slots; companions and their groups;
- multi-disc M3U and disc-file names; one name on two systems; ROM revisions;
- custom folders, their validation (traversal, absolute and backslash paths, denied folders, ROM-folder and mapping overlap, family mismatch) and unsupported or unknown firmware;
- missing and unreadable folders reported as `noSaveFolders` or `inaccessible`; junction links refused; card removal and cancellation ending without a result; raw device and network roots refused;
- reference-verified identities and the missing-reference warning; an unchanged directory snapshot after discovery;
- the desktop command's registered-card resolution and request shape.

`npm.cmd test` covers the demo's typed results, statuses, refusals and cancellation (`src/demo/demo-saves.spec.ts`). Real layouts still need the owner checks under [Pending owner verification](references/save-layouts.md#pending-owner-verification).

## Save backups

`cargo test --workspace --locked` covers, with synthetic cards and libraries only:

- the first backup's complete inventory (selected, not selected, companions), the card left unchanged, and the committed manifest matching the returned session;
- unchanged runs adding no blobs, changed saves, and A, B, A reusing the earlier blob; two gamers on one card kept apart; one gamer with two divergent cards kept on separate lines;
- unmatched saves kept; files deleted from the card reported as missing with their blobs kept;
- a file removed or changed after the review (partial session); hard links refused;
- card removal mid-backup (interrupted, captured files kept) and cancellation before the first file (nothing recorded); a full library drive; a crash before the manifest commit (no session, blobs reused, leftover staging cleared); a damaged stored blob detected and replaced;
- invalid selections, unknown and invalid gamers, and archived gamers refused without creating anything; history for archived gamers and forgotten cards; unreadable, newer and stray manifests skipped and preserved; a foreign or missing catalog blocking history and writes (`core::saves::backup`);
- default and one-time gamer resolution, shared and unassigned cards needing a choice, and plan binding to the reviewed plan and gamer (`src-tauri` `saves::tests`).

`npm.cmd test` covers the demo simulation (`src/demo/demo-save-backups.spec.ts`) and `npm.cmd run test:e2e` the card-page workflow (`e2e/save-backups.spec.ts`). Physical cards need the owner checklist [save-backups-manual-tests.html](../testing/UI/save-backups-manual-tests.html), which covers the library `Saves` layout, versions, gamer choice, cancellation, card removal, and the index rebuild and delete preview keeping `Saves`.

## Saves page

`cargo test --workspace --locked` covers, with synthetic libraries only (`core::saves::history`):

- versions from captures (A, B, A flagged as returning), unchanged captures extending a version, companions and orphan companions, missing files, two gamers kept apart and one gamer's divergent cards kept on separate lines;
- notes and pins (last wins, limits, trimming), associations (only without a verified identity, only library ROMs, clearing), stray, invalid and newer edit files reported and preserved;
- removal previews keeping the latest and pinned versions, revalidation at confirmation, and stored contents kept;
- export of verified copies with optional companions, taken names refused with nothing written, destinations in the library, damaged blobs and junctions refused;
- read-only calls creating nothing, no catalog, a foreign catalog, and the desktop removal token binding (`src-tauri` `saves_page::tests`).

`npm.cmd test` covers the demo (`src/demo/demo-saves-library.spec.ts`) and the page's grouping, filtering and Activity logic, including unmatched and ambiguous saves never merged by title (`src/saves-browser.spec.ts`), and `npm.cmd run test:e2e` the page (`e2e/saves-page.spec.ts`). The owner checklist [saves-page-manual-tests.html](../testing/UI/saves-page-manual-tests.html) covers real backups, edits in the library folder, export and removal. [saves-redesign-manual-tests.html](../testing/UI/saves-redesign-manual-tests.html) covers the game-first browser, gamer switching, Activity, SD Cards links, keyboard use and narrow windows (issue #43).

## Save restore

`cargo test --workspace --locked` covers, with synthetic cards and libraries only (`core::saves::restore`, `src-tauri` `saves_restore::tests`):

- a same-card rollback replacing a changed save after a committed pre-restore backup owned by the destination gamer, and a same-line add of a deleted save;
- a matching cross-card battery save with the derived per-core path; cross-gamer confirmation and backup ownership;
- refusals: a state to another card, a different ROM revision, a different save format, an unverified identity, a damaged stored copy, links, junctions and path escapes;
- a destination changed after the review writing nothing; an uncommittable pre-restore backup or record leaving the card untouched;
- card removal, a full card and cancellation mid-group rolling back with the originals byte-identical; a failed rollback reported as `failed` with the pre-restore session; an all-unchanged run writing nothing;
- incomplete restore records, version 1 manifests still read and newer versions skipped; desktop plan binding.

`npm.cmd test` covers the demo (`src/demo/demo-save-restore.spec.ts`) and `npm.cmd run test:e2e` the dialog (`e2e/save-restore.spec.ts`). Restore is the first phase that writes saves to cards, so physical cards need the owner checklist [save-restore-manual-tests.html](../testing/UI/save-restore-manual-tests.html) on a disposable card or a card whose saves are copied elsewhere first.

## Automatic backups and retention

`cargo test --workspace --locked` covers, with synthetic data only:

- connection diffing: the startup inventory once, a drive-letter change while present, removal and reinsertion, duplicate, changed-identity and unregistered cards ignored; eligibility skips for shared, unassigned, archived, reassigned and unconfirmed cards, an unavailable or different library, no catalog, ambiguous or guest profiles and no saves; queueing behind manual work, ejection and shutdown interrupting a run, and version 2 automatic sessions (`src-tauri` `saves_automation::tests`);
- retention: latest and pinned protection, separate source lines, shared identical contents kept, whole companion groups, incomplete versions flagged, partial sessions, protected restore originals, age limits, unlimited policies, previously removed versions collected, recovery after a crash between edits and deletions, nothing outside a gamer's blobs (links, other gamers, other files) touched, token revalidation, automatic cleanup needing a preview and never following partial or interrupted backups, storage and integrity reports (`core::saves::retention`).

`npm.cmd test` covers the demo (`src/demo/demo-save-automation.spec.ts`) and `npm.cmd run test:e2e` the workflows (`e2e/save-automation.spec.ts`). Real card detection and cleanup need the owner checklist [save-automation-manual-tests.html](../testing/UI/save-automation-manual-tests.html); copy the library's `Saves` folder before testing cleanup.

## Firmware detection

Interactive checklist: [firmware-detection-manual-tests.html](../testing/UI/firmware-detection-manual-tests.html). UI tests are manual by the owner's choice; there is no frontend test runner.

- Run `cargo test --workspace --locked` for each signature with valid, malformed and missing versions; NextUI, MyMinUI and family-only layouts; conflicting markers; ROM-only cards; folders in place of files; oversized markers; junction links; cancellation; the bundled signature validation; scan refusal for cards registered on this PC; and `card.json` versions 1, 2 and 3.
- Insert a card and open SD Cards: no scan starts. **Manage** on a registered card shows no scan option. **Forget…** a registered card, choose **Register**, and check **Scan Card** is offered with its saved details; registering it unchanged must not modify `card.json`.
- Register a card with **Manual Registration** and check that no scan ran. Register another with **Scan Card**: OnionOS, MinUI and TortOS cards, if available, fill in the firmware, version and ROM folder, and a ROM-only card fills in nothing.
- Edit a detected field before registering and check the saved `card.json` (schema version 2) holds your value. Cancel a scan and close the dialog and check no `.romnomicon` folder was created.

## MinUI card setup

`cargo test -p rom-curator-core minui` covers the bundled layout and device table, display-name folder matching, collection normalization and path rewriting, loose pairing of collection images, and `minarch.cfg` merging (conflicts set to `NONE`, CRLF preserved, repeat runs stable). It also covers boot logo rendering: the Mini Plus (640×480) and Mini Flip (752×560) JPEGs are upside down, letterboxing works, and menu images shrink to each screen without growing and keep transparency. Kit tests import a synthetic owner folder: a generated `MinUI.zip` with stock pak `launch.sh` files, extras, collections with a BOM and CRLF, and images. They check that:

- other devices' folders (including the A30's `my282`) and the release `Roms` are skipped;
- the two devices' shared `miyoomini` platform is imported once;
- cores and stock tools are recorded;
- a repeat import leaves no staging folders;
- a newer release becomes the default and an older one can be chosen;
- an older kit's `release/` moves into `releases/`;
- the built-in defaults are written out and restored after the stamp changes;
- `map.txt` files can be uploaded, saved without overwriting, and reset;
- menu and ROM folder images can be chosen, flipped and reset;
- a logo can be flipped;
- no extra tools are bundled;
- another tool can be added from its `.pak` folder and replaced with a new version. Folders without `.pak` or `launch.sh`, release tool names and duplicates are refused, and an added tool can be removed;
- chosen menu images are saved once per distinct file, can be used on either menu slot (not a ROM folder slot) and removed without changing the images in use, and menu images chosen before the saved list are added to it once.

Plan tests

Plan tests run on synthetic cards under `target/test-fixtures` and check that:

- a preview writes nothing;
- an install adds MinUI, the device's boot folder only, the layout ROM folders, `map.txt` files, images and rewritten collections, and adds tools outside the keep list as `.pak.disabled`; a second preview adds nothing;
- existing files, existing differently named folders and owner-enabled tools are kept;
- an installed card gets `MinUI.zip` only for a different version;
- tools are renamed both ways with Bootlogo untouched;
- shortcuts follow the card's folder tag and replace only a file whose bytes are unchanged;
- the boot logo enables a disabled Bootlogo pak and replaces an earlier `logo.jpg` (such as the other device's size) only through a reviewed replacement, and comments out the stock `launch.sh` firmware version check once (`bootlogo::without_version_check` keeps line endings, leaves edited or unknown scripts alone, and refuses an unclosed block);
- an install places the built-in `map.txt` files and images, and an added tool as `.pak.disabled`;
- the customizations step needs one of the owner's files, then replaces card copies of chosen images, `map.txt` files and tool files (also in a `.pak.disabled` folder) only after review. It notes a missing layout folder and keeps everything on a second review, and a fresh install uses the owner's files directly;
- a failed card check or a file that appeared since the preview stops the apply without writing.

`src/demo/demo-minui.spec.ts` and `e2e/minui.spec.ts` cover the demo kit and step rail, the section's own progress, the map.txt format and saved-file popups (the demo refuses to open folders), adding tools, saved menu images, error popups (a repeat map.txt save), the first-boot popup after an install (Later; Continue to Compare; Continue after Eject refused until the card is back), releases, logos and flipping, images, `map.txt` upload and saving, tool versions, previews, applying, and the stale-plan error.

The owner checklist is [minui-page-manual-tests.html](../testing/UI/minui-page-manual-tests.html). It imports from `D:\RetroGames\OS\MinUI`, checks the built-in defaults, the release list, images, and `map.txt` files, reviews the example card without writing, and sets up a blank card. It then ejects the card from the first-boot popup and, after the device checks, continues to Compare. On-device checks cover booting, the Tools list, flashing the boot logo, and the Y/X fast-forward buttons. It also checks whether minarch accepts a `minarch.cfg` that holds only the two bind lines, which has not been verified on a device yet.
