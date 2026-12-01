# Changelog

## Unreleased

- Move SD card details to `.romnomicon/card.json`, created automatically when a card is set up. The record adds registration and last-synchronization times and stores the firmware as a BIOS profile that preselects Compare's firmware choice. Successful uploads to a registered card update the synchronization time. The 1.3.0 `roms-curator.txt` file is no longer read; set those cards up again and delete the old file manually.
- Add a portable managed master library, reviewed copy-only imports, offline cartridge identification against bundled No-Intro reference data (Love Pack 2026-11-29, 17 systems) with a developer-side regeneration tool, optional source artwork, verified fingerprinting and recovery. Lists select managed ROMs. **Delete library…** permanently removes a library after a confirmed preview. Import from SD replaces direct downloads. Existing development-era data is left in place.
- Identify PlayStation and Sega CD/Mega CD discs offline against bundled Redump data. Cue/bin sets, CHDs and multi-disc M3U sets match track by track; CHD tracks are decompressed and their hashes cached. A single identified CHD takes its Redump title. The reference builder accepts several provider sources.
- Identify NES ROMs whose iNES header differs from No-Intro's by also matching the content after the header against the headerless reference data. Files are copied unchanged.

## 1.3.0

- Recognize numbered MinUI folders such as `01) Game Boy (MGBA)` by their display name, so Game Boy, Game Boy Color, and Game Boy Advance folders that share the `MGBA` emulator tag are no longer all treated as Game Boy Advance. This fixes Copy to card asking for Game Boy destinations it would then refuse.
- Add optional portable `roms-curator.txt` card details with friendly names, stable UUIDs, device/slot/role labels, firmware and ROM-root hints, verified updates, and drive-letter-independent display.
- Detect duplicate or changed card identities and block card writes until the owner confirms a reformat or assigns a clone a new ID. Preserve invalid and newer-version metadata files.
- Generate device IDs in the backend and replace manual ID entry with a reusable handheld selector and an **Add new device** flow.
- Add an **Art** page to scrape artwork for one ROM, the checked ROMs, a system, or the whole master library. Filter by missing artwork type, cancel a running job, retry failures, and review ambiguous matches.
- Scrape from Libretro Thumbnails without an account. Add ScreenScraper as an optional provider with hash identification, regional media, and 3D box, cartridge, and logo artwork. Developer credentials and an optional personal account are stored in Windows Credential Manager.
- Use Automatic provider mode by default. Standard artwork comes from Libretro first, ScreenScraper-only types go straight to ScreenScraper, and same-type fallback is configurable.
- Store one image per ROM and artwork type in `%APPDATA%\local.romcurator.desktop\artwork`, keyed by the actual ROM path. **Import existing artwork** previews and copies local images into the store, flags images that match more than one ROM, and leaves the originals untouched.
- Add an **Artwork type** setting to each ROM list. It defaults to 2D box art and also offers **No artwork**.
- Show in Compare whether each ROM's artwork is ready to upload, already present, missing locally, or in conflict. Upload stored artwork alongside new ROMs, or use **Upload artwork** for ROMs already on the card. Transfers work offline, keep differing card images, and report artwork problems separately from ROM copies.
- Export MinUI artwork as `.res/<ROM filename>.png`, resized to fit 200 × 200, using the launcher entry name for disc folders.

## 1.2.0

- Recognize firmware-specific ROM system folders, including MinUI tags, and remember custom mappings and folders marked as non-ROM.
- Review missing or ambiguous ROM copy destinations before creating or selecting a system folder.
- Show separate collapsible ROM and BIOS results in Compare.
- Identify BIOS files by content hash, keep the last inventory available offline, and preview and upload missing BIOS files for the selected firmware. Supported profiles include OnionOS, Allium, Adam Image, TortOS, MinUI, and Generic RetroArch.
- Add Settings for ROM and BIOS library locations, navigation position, window size, and five themes.
- Resize the ROM Lists Systems panel with the mouse or keyboard and retain its width between launches.
- Add a Windows x64 release build command that checks the executable and reports its location.

## 1.1.0

- Show locally stored ROM thumbnails in Compare and ROM Lists. Look for images in each system folder's `Imgs` or `.previews` subdirectory.
- Deselect an entire system in ROM Lists, including entries hidden by search.
- Preview and confirm removal of unlisted ROMs from the SD card while preserving files required by listed games.
- Safely eject the SD card from Compare. Some USB readers require confirmation to eject all their slots together.

## 1.0.0

- Detect SD cards on Windows and use their root `Roms` folder when available.
- Create and edit named ROM lists, seed them from a folder, select entire systems, and archive deleted lists as JSON.
- Compare exact filenames in a table grouped by system, with filters, match counts, and collapsible groups. System logos are bundled for offline use.
- Copy missing ROMs individually or in bulk in either direction. Copies check disc dependencies and verify the bytes written before publishing.
- Show the ROM being copied, support cancellation, and report copy errors with steps to retry. Completed copies stay in place.
