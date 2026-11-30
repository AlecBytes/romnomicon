# Feature reference

This is the detailed reference for ROMnomicon's current features, workflows, limitations, and saved data. Agents should read it alongside the [architecture](ARCHITECTURE.md) and [testing plan](TESTING.md), and update it when behavior changes. The [README](../README.md) provides the app overview; the [developer guide](DEVELOPMENT.md) covers working on the project.

## Managed master library

In **Library**, choose **Create library** and confirm an empty dedicated directory on a mounted local drive. To reopen a portable collection, use **Open existing library** and confirm its location. One library is active at a time. ROMs live in ordinary emulator-readable files under `Roms`. The adjacent `.romnomicon` folder holds the manifest, index, job staging, artwork and database backups. Keep both folders together.

1. Optionally select a system under **Index and identification** and import a local No-Intro-style XML DAT. Updating replaces that system's reference records for future previews. Identification uses raw cartridge bytes, file size, system and consistent strong hashes. CRC-only matches require review. Container and disc hashes identify physical copies only.
2. Add source directories, optionally include matching artwork, and choose **Scan and preview**. Map unfamiliar system folders or ignore them and scan again. Inspect proposed filenames, duplicates, dependencies and disk space. Imports permanently use additional destination storage. The staged file becomes the published file on the same volume.
3. Select individual entries or accept a system. Selecting an unknown or ambiguous entry explicitly accepts its original name, subject to the displayed collision suffix. Approve the batch with **Import reviewed entries**. Source ROMs, images, saves and emulator configurations stay in place.
4. Verified cartridge matches use the canonical DAT filename. Distinct single-file collisions append eight SHA-256 hex characters before the extension, extending when needed. Multi-file collisions receive a separate enclosing directory so their references remain valid. Equivalent same-system copies share an indexed entry with multiple source records. Optional source art matches the original name and binds to the managed entry.
5. Browse **Collection** by system, name, and identification status. Expand an entry for its hashes, source paths and dependency details. **Scan for changes** checks the inventory using the fingerprint cache. **Verify files** rereads managed content. Missing and changed entries are flagged. A unique verified single-file rename retains list membership and artwork.
6. **Back up index** saves a consistent SQLite snapshot under `.romnomicon`. **Rebuild from files** requires confirmation and selects a fresh database, preserving the previous database. A rebuild recovers playable files; provenance, old list memberships and artwork associations require the original index. When the library drive is unavailable, the last cached collection remains browsable. Reconnect it and refresh before transferring files.

After an interruption, Library reconciles verified published files. **Review interrupted import** rescans the source folders for a fresh approval. Completed files remain available. Metadata and reference imports work offline. Provider scraping remains a separate explicit action on **Art**.

## Compare and copy

ROMnomicon checks every immediate system directory against its bundled folder catalogue. If a directory contains ROM-like files but its name is unknown, identify it in the setup panel or mark it as non-ROM. Saved custom mappings are reused on later scans.

1. Open your managed library, select an **SD card**, and pick a saved list. If this is your first list, choose **Create ROM list**. Use **Refresh** after inserting a card. ROMnomicon uses the card’s root `Roms` directory when present and otherwise offers a folder picker. Generic USB readers are detected when Windows reports removable media and the volume has a root `Roms` folder.
2. Select **Compare** to see the collapsed **ROMs** and **BIOS** summaries. Expand **ROMs** to see the counts and per-system results. A match is an exact filename within the canonical system, regardless of subfolder. Comparison does not verify ROM contents. Use filters, search, the system headings, or **Collapse all** to navigate the results.
3. Use **Upload ROMs** under **SD Card** to add missing listed files. **Import from SD** opens Library with the card ROM folder as a source for a reviewed import. To copy one ROM, use its row action. Copies check disc dependencies, verify the bytes written, and preserve existing files. **Remove Unlisted ROMs** opens a preview for confirmation.

A unique recognized destination folder is reused. If a system has no destination or has several possible folders, choose **Create suggested folder** or browse to a matching existing system folder directly inside the destination root, then approve the choice before copying. ROMnomicon does not silently create a folder after a failed match.

The transfer shows the current ROM and reports completed copies and any errors. **Cancel copy** waits for the current disk operation, then attempts to clean up the temporary file. Completed copies stay in place. After cancelling or seeing errors, run Compare again to see what remains.

## Eject the SD card

When card activity finishes, select **Eject SD card** on the Compare screen. Some readers require ejecting the whole reader. If that affects multiple slots, ROMnomicon asks for confirmation. Wait for ROMnomicon to say the card is safe to remove before taking it out. If Windows reports the card is in use, close files and apps using it and try again. If your reader needs a different removal method, use **Safely Remove Hardware** in the Windows taskbar. After reconnecting the reader or reinserting a card, select **Refresh**.

## Name and identify an SD card

Select an SD card in Compare and choose **Set up this card**. ROMnomicon can save a visible `roms-curator.txt` file at the root of that mounted volume with a stable card ID, friendly name, physical-device association, slot, role, firmware label, relative ROM root, and notes. Choose a known handheld or select **Add new device** and enter its name and optional variant; ROMnomicon generates and manages the hidden device ID. Multiple cards can be assigned to the same handheld. The friendly name returns when Windows assigns a different drive letter. Saving card details does not change the Windows volume label.

The record describes the mounted volume. It does not prove that Windows can see every partition on the physical card, and suggested folder or firmware information does not identify a handheld until the owner confirms it. Cards without the file continue to work normally.

If a copied or cloned card produces a duplicate ID, ROMnomicon blocks card writes until one copy receives a new ID. If a known ID appears with a different Windows volume identity, choose **This is the same card** after a reformat or **Treat as a new card** for a clone. Read-only inspection remains available while the conflict is unresolved. Invalid and newer-version records are reported and preserved rather than overwritten.

## Remove unlisted ROMs

After comparing a nonempty list, choose **Remove unlisted ROMs…** to preview the files and space used by ROMs on the SD card that are outside the list. **Permanently remove** deletes the reviewed files from the card after rechecking them. This action can delete card-only ROMs. Any files needed by listed games, case variants of listed filenames, and files outside recognized ROM systems are kept. An incomplete or unsupported disc descriptor prevents removal because its dependencies could not be checked safely.

## Manage ROM lists

Use **New list** to choose available entries from the managed library. Choose a system in the sidebar to edit its entries. Drag the divider to resize the Systems panel; the width is remembered between launches. Long system names show an ellipsis when space is tight so their game counts remain visible; hover a shortened name to see it in full. Focus the divider and use the arrow keys to adjust it by 16 pixels, or **Home**/**End** to select its minimum/maximum width. **Select all** and **Deselect all** apply to the entire system, including entries hidden by search. **Save list** keeps you in the editor, and **Use in Compare** opens the saved list in Compare. Folder aliases such as `MD`, `Genesis`, and `megadrive` match the same system. The system logos are bundled for offline use.

Lists and archived lists live in the active library database. Membership uses stable managed entry IDs. **Delete list** archives the list and retains its ROM files.

The bundled folder catalogue is [`core/src/system-folders.json`](../core/src/system-folders.json). Owner-defined aliases and non-ROM decisions are stored separately in `%APPDATA%\local.romcurator.desktop\folder-mappings.json`.

ROM Lists can show existing thumbnails from the managed artwork store. Compare shows the saved list’s selected artwork type from ROMnomicon’s local artwork store.

## Scrape library artwork

Open **Art** to scrape one ROM, the checked ROMs, the current system or the entire master library. **Show missing only** filters the selected type. ROMnomicon stores one image per ROM and artwork type under the active library's `.romnomicon/artwork`. Use **Import existing artwork** to review and copy images you already have. Turn on **Replace existing artwork** and confirm to refresh a stored image.

Set **Artwork type** in **ROM Lists**. Lists default to 2D box art and can use any supported type or **No artwork**. Compare shows whether the selected images are available. Upload ROMs with their stored images or choose **Upload artwork** for ROMs already on the SD card. Both transfers work offline. Existing card images are preserved. Select **MinUI** as the SD card firmware to export sized PNGs in its `.res` layout.

Review ambiguous matches in the job results. Use **Cancel scrape** to stop the queue and **Retry failed** to retry errors from the last job. In **Settings → Artwork Scraper**, choose the default media and provider. Libretro is available without an account. ScreenScraper requires approved developer credentials and supports an optional personal account. [Artwork scraper implementation and verification](ROM-Curator-Artwork-Scraper-Implementation.md)

## Manage BIOS files

1. Open **BIOS** and choose a local BIOS folder separate from your ROM library. ROMnomicon scans subfolders and groups files by verified content hash. Expand **Unidentified** to see files outside the bundled catalog.
2. In **Compare**, turn on **Include BIOS** and select your card's firmware. For **Generic RetroArch**, choose the existing BIOS folder configured for that installation on the selected card.
3. Expand the **BIOS** results to see the proposal for games already on the card, including games outside the list. Choose **Upload BIOS** to review and approve the additions. To check BIOS for games you are adding, upload the ROMs first so Compare can refresh the proposal. **Download BIOS** is currently unavailable.

The BIOS page shows the last saved scan and its timestamp. Select **Rescan** after changing files in the local BIOS folder.

Choose **MinUI** for its case-sensitive `/Bios/` layout. The profile uses `GB/gb_bios.bin`, `GBC/gbc_bios.bin`, `GBA/gba_bios.bin`, all three regional Sega CD BIOS files in `MD/`, `PS/psxonpsp660.bin`, `PCE/syscard3.pce`, `FC/disksys.rom`, `PKM/bios.min`, and `SGB/sgb.bios`. [MinUI extras BIOS guide](https://github.com/shauninman/MinUI/blob/main/skeleton/EXTRAS/README.txt#bios-files)

Initial placement rules cover PlayStation, GB, GBC, GBA, Sega CD, and PC Engine CD for OnionOS, Allium, Adam Image’s external content card, and Generic RetroArch. TortOS covers PC Engine CD and optional GBA. Choose the profile that matches your firmware’s default layout. A conflict is preserved for manual review. The app copies verified files from your library under the firmware’s expected names, offline. Your local BIOS files and folders stay in place.

## Settings

Open **Settings** to choose the navigation position (**Top**, **Left**, or **Right**), edit the app window width and height, and select a theme (**Retro Vibes**, **Retro Emo**, **Dark Mode**, **Nintendo Purple**, or **Matrix**). Retro Vibes is the light default. Every theme uses colors and tints from GrafxKid’s Sweetie 16 palette and shares the bundled Silkscreen and NES.css-derived controls. Appearance changes save immediately. Window resizing is saved 10 seconds after it stops. Use **Save Size** to save the current dimensions immediately, **Apply size** to apply and save entered dimensions, or **Reset to default** to restore 1050 × 760. Width and height are in logical pixels and are limited to 760–7680 and 560–4320 respectively. On narrow windows, the navigation returns to the top to preserve space for the app content. [Sweetie 16 on Lospec](https://lospec.com/palette-list/sweetie-16)

The **ROMs** section opens managed-library selection. **BIOS** selects a separate external BIOS folder. Choosing a BIOS folder also scans it and refreshes the inventory. Settings, including these paths, are stored in `%APPDATA%\local.romcurator.desktop\managed-settings.json`. Settings with no saved theme or the former Default theme open in Retro Vibes.

## Related specifications

- [Settings behavior and persistence](SETTINGS_PLAN.md)
- [Portable SD card metadata](CARD_METADATA_FEATURE.md)
- [Artwork scraper implementation and verification](ROM-Curator-Artwork-Scraper-Implementation.md)

These documents provide design and implementation context. This reference describes current behavior; planned features are not guarantees of availability.
