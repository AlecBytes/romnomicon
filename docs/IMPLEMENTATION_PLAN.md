# Release scope

**Status: Historical release scope; partially superseded.** This is not the current implementation checklist. Managed-library imports replaced direct reverse-copy and bidirectional sync; ROM and BIOS uploads have separate reviews. Read [Features](FEATURES.md) for current behavior and the [decision index](DECISIONS.md) for settled choices. Deferred items below remain deferred.

## Portable SD card identity

Add an optional root-level `roms-curator.txt` record so an owner can give a card a stable UUID, friendly name, physical-device association, slot, role, firmware label, and relative ROM root. The app will combine that portable identity with its existing live Windows volume checks; it will not rely on drive letters or weaken current write safeguards.

The complete format, interface, conflict handling, safe-write procedure, migration boundary, tests, and acceptance criteria are defined in [Portable SD card metadata](CARD_METADATA_FEATURE.md). The root-level record, friendly selector labels, backend-managed device registry, reusable handheld selector, ROM-root hint, local volume binding, and duplicate/reformatted-card resolution are implemented. Legacy `.rom-curator-card.json` migration is deferred.

## BIOS management

1. Browse a separately selected local BIOS library. Identify files by content hash and retain unidentified files in a separate group.
2. Include verified BIOS additions in Compare using the selected card's firmware and the systems that are present or selected for copy. Support OnionOS, Allium, TortOS, Adam Image, and Generic RetroArch.
3. Revalidate the BIOS proposal before copying. Support BIOS-only additions, use the existing transfer safeguards, and preserve the source tree and occupied destinations.

Acceptance requires offline identification and placement using only reference metadata and owner-provided BIOS files. Save-file synchronization remains a future feature.

## Version 1.1

1. Show filename-matched local ROM artwork in Compare and ROM Lists. Load thumbnails as rows come into view and preserve the existing list format.
2. Let users deselect every ROM in a system, including entries hidden by search.
3. Preview unlisted SD card ROMs and require confirmation before removing them. Preserve listed games and their required files.
4. Let users safely eject the selected card from Compare. Ask before ejecting a shared USB reader and wait for Windows to confirm safe removal.

## Version 1.0

1. Choose the Local ROM Library, an SD card, and a named ROM list. Use the card’s root `Roms` folder when available and show a folder picker otherwise.
2. Create, edit, or seed lists from a ROM folder. Select all ROMs in a system and archive deleted lists as JSON.
3. Compare listed ROMs by system and exact filename. Show scan progress, count matches, and group differences in collapsible sections with bundled system logos.
4. Copy missing listed ROMs in either direction, or copy both ways with **Sync missing ROMs**. Show transfer progress, support cancellation, report errors, and refresh comparison after a successful batch.

Acceptance requires an SD-only dropdown, automatic `Roms` detection, an on-card fallback picker, and existing-list compatibility. Comparison is read-only. Explicit copies preserve existing files and show outcomes. The prior Card Settings workflow is on `card-settings-checkpoint`.
