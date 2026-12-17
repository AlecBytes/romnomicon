# SD Cards workflows

## SD Cards

The **SD Cards** page lists every detected SD card and every card registered on this PC, including disconnected ones. It works without an active library. Choose **Refresh** after inserting or removing a card; the page does not watch for device changes yet.

The page has two parts:

- **Card navigator** (left; stacked above the details in narrow windows): a search box that matches card name, handheld, firmware, drive letter and status, and compact rows grouped as **Connected**, **Unregistered** and **Disconnected**. Each row shows the card name, firmware and live drive letter (or **Last seen** date while offline), the volume icon, and a status badge for conflicts. The registered/connected summary above counts every card, not only search matches. Arrow keys, **Home** and **End** move between rows.
- **Selected card**: one card's details and actions. The page selects the card chosen with **Manage in SD Cards** on Compare; otherwise the first connected registered card, then a mounted card, then a disconnected one. The selection stays on the same card across Refresh, registration, a new card ID, eject and forget. When the card's key changes, it follows only the Windows volume identity the app reports, never the name or drive letter. If the card is gone or hidden by the search, the next card in that order is shown.

The selected card shows its friendly name, handheld and variant, firmware and version, a status, and the current drive letter (with the volume icon from the card's `autorun.inf` `icon=` entry when it names a `.ico` or `.png` file on the card). Conflict and missing-folder warnings appear directly below. Then come **Storage** (used, available and total with one bar), the **Default ROM list** (with a **N ROMs in N systems** summary) and **Configuration**: slot, role, ROM folder, the card's registration time, its last successful upload (**Never** until one completes), notes, and for a disconnected card its last-seen time and drive letter. The statuses are:

- **Connected**: registered here, and the Windows volume identity matches.
- **Disconnected**: the last-seen time and drive letter are shown, and storage is labeled **Last known**.
- **Not registered**.
- **Duplicate card ID**, **Identity changed** or **Unreadable card details**: a conflict that needs resolving.

The page fills in storage from Windows while the card is connected, labels a disconnected card's storage **last known**, and shows **Storage unknown** when Windows reports nothing. If a configured ROM folder is missing on the card, the page warns about it and offers **Edit details** when the card can be edited.

Actions appear only when they apply. **Register** (for an unregistered card) or **Compare** (for a connected registered card) is the primary action; **Open folder** and **Eject** sit beside it, and the **More** menu holds **Edit details**, **Import from SD** and, separated, **Forget card…**. Identity-conflict actions appear inside their warning. The menu supports the arrow keys, and **Escape** closes it and returns focus to **More**.

- **Register**:
  - A mounted card with no `.romnomicon/card.json` (including a card with only the legacy `roms-curator.txt`) offers **Scan Card** or **Manual Registration**, then opens the details editor and creates a new card ID. See [Scan a card during registration](#scan-a-card-during-registration).
  - A card with a valid record that is not registered on this PC (made elsewhere, or after **Forget…**) offers the same choice with its saved details. Registering unchanged details only links the card to this PC without writing to it.
- **Edit details**: edits the name, handheld, slot, role, firmware, firmware version, ROM folder and notes. **Browse…** picks the ROM folder on that card, and **Use detected** applies the folder ROMnomicon would use. Leave the ROM folder empty for automatic detection or a system-only card.
- **Compare**: opens Compare with the card selected, its saved ROM folder and firmware applied, and its default list chosen if that list is still valid; otherwise no list is selected. It works without a library, where you choose another card or a directory as the source. Nothing is compared or copied automatically.
- **Open folder**: revalidates the volume first, then opens it in File Explorer.
- **Import from SD**: opens Setup with the card as an import source.
- **Eject**: see [Eject the SD card](#eject-the-sd-card).
- **Forget card…**: removes the card from this PC's list after confirmation. ROMs and the card's own record are untouched, and the card can be registered again.

The default ROM list belongs to the active library. It can be changed or cleared while the card is disconnected. If the list is deleted or missing, the card shows a warning, and ROMnomicon never substitutes another list.

Registered cards are remembered in local app data. That record holds the accepted Windows volume identity, the last-known details, drive letter and storage, and the default list and gamer assignment for each library. Refreshing updates these local observations only; it never writes to the card or changes its last synchronization time.

## Assign a gamer to a card

The **Gamer** section of a registered card shows its [gamer](settings.md#gamers) for the active library and lets you choose another one or **Unassigned**. It works while the card is disconnected and needs an open managed library. Several cards can belong to the same gamer. Nothing is ever assigned automatically: a new card starts unassigned, the details dialog offers a **Gamer** choice when registering or editing, and registering a card again after **Forget card…** does not bring back its earlier gamer.

- **Shared card (manual backups only)** marks a card several people use. A shared card can also have no gamer.
- **Allow automatic backups** is off by default. When it is on, ROMnomicon [backs up the card automatically](saves.md#automatic-backups) each time it is connected while the app is open. It can be turned on only for a non-shared card with an active gamer, as a separate step after the gamer is assigned. Choosing another gamer turns it off. After **This is the same card** accepts a new Windows volume identity, the card asks you to **Confirm automatic backups** again. A duplicate card ID, a changed identity, or an archived, missing or unreadable gamer blocks it.
- An archived gamer stays on the card with an **Archived** badge and a warning; a gamer that no longer exists in the library shows as missing. Neither is replaced with another gamer.
- Assignments belong to one library. Switching libraries shows that library's assignments only, and changing the gamer later never relabels saves already kept for the previous gamer.

## Scan a card during registration

**Scan Card** is optional and only runs when you choose it while registering a card. It is also offered when registering a card whose details exist but which is not registered on this PC. ROMnomicon never scans on insertion, and registered cards have no rescan action; to scan one again, use **Forget…** and register it again. The scan prefills over the saved details, and the card keeps its ID.

The scan reads a few known firmware files below the card root, refuses links and reparse points, and never writes, creates or runs anything. It recognizes:

| Firmware | Evidence | Fills in |
| --- | --- | --- |
| OnionOS | `.tmp_update/onionVersion/version.txt` | OnionOS profile, version, `Roms` folder |
| MinUI | `.system/version.txt` starting with `MinUI-` | MinUI profile, release name as version, `Roms` folder |
| TortOS | `TortOS/` with `tortos.elf` or `systems.cfg` | TortOS profile, `TortOS/VERSION` when present, `Roms` folder |
| Allium | `.allium/` | Allium profile, `Roms` folder |

The ROM folder is filled in only when it exists. A version file in an unexpected format is ignored. RedOnion and other Onion-based forks use the same version file as OnionOS, so they are reported as OnionOS with a note; a volume label such as `RedOnion-v4.5.0` is shown only as a hint. NextUI and MyMinUI are named but have no ROMnomicon profile. MinUI-style folders without a recognized version file, or markers of several firmwares on one card, are shown without selecting anything. The handheld model is never detected.

For a match, the scan result lists what it found: the firmware, its version and the ROM folder as a path from the card root (such as `\Roms`), each shown as **Not found** when absent. Every filled-in field is marked **Detected** and stays editable. Cancelling the scan, closing the dialog, or a failed scan registers nothing; choose **Manual Registration** or continue in the form. Only the details you confirm with **Register card** are saved, and scan results are not kept.

## Save operations

See [Discover saves on a card](saves.md#discover-saves-on-a-card) and [Back up a card’s saves](saves.md#back-up-a-cards-saves) for the actions available on SD Cards.

## Eject the SD card

When card activity finishes, select **Eject** on the SD Cards page or **Eject SD card** on the Compare screen. Some readers require ejecting the whole reader. If that affects multiple slots, ROMnomicon asks for confirmation. Wait for ROMnomicon to say the card is safe to remove before taking it out. If Windows reports the card is in use, close files and apps using it and try again. If your reader needs a different removal method, use **Safely Remove Hardware** in the Windows taskbar. After reconnecting the reader or reinserting a card, select **Refresh**.

## Name and identify an SD card

Choose **Register** for the card on the SD Cards page; on Compare, **Register in SD Cards** opens that page. ROMnomicon creates `.romnomicon/card.json` on that mounted volume with a stable card ID, friendly name, physical-device association, slot, role, firmware profile, relative ROM root, notes, registration time, and last synchronization time. The saved firmware profile preselects the BIOS firmware in Compare. After a successful upload to a registered card, ROMnomicon records the synchronization time; unregistered cards are not written. A legacy root-level `roms-curator.txt` is ignored, so such a card must be set up again (it receives a new card ID); delete the old file manually. Choose a known handheld or select **Add new device** and enter its name and optional variant; ROMnomicon generates and manages the hidden device ID. Multiple cards can be assigned to the same handheld. Until a card is set up, the selector shows the drive name from File Explorer and the card size (for example `MinUI-MMF-Lyla (E:) 32GB`, even when that name comes from `autorun.inf` rather than the volume label), and **Register** suggests it as the card name. The friendly name returns when Windows assigns a different drive letter. Saving card details does not change the Windows volume label.

The record describes the mounted volume. It does not prove that Windows can see every partition on the physical card, and suggested folder or firmware information does not identify a handheld until the owner confirms it. Cards without the file continue to work normally.

If a copied or cloned card produces a duplicate ID, ROMnomicon blocks card writes until one copy receives a new ID. Both conflicts are resolved on the SD Cards page. If a known ID appears with a different Windows volume identity, choose **This is the same card** after a reformat or **Treat as a new card** for a clone. Read-only inspection remains available while the conflict is unresolved. Invalid and newer-version records are reported and preserved rather than overwritten.
