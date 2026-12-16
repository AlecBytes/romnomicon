# Feature reference

This is the detailed reference for ROMnomicon's current features, workflows, limitations, and saved data. Load the relevant sections alongside the applicable [architecture](ARCHITECTURE.md) and [testing scenarios](TESTING.md), and update this reference when behavior changes. Start with [AGENTS.md](../AGENTS.md) for task routing and the [decision index](DECISIONS.md) for established choices. The [README](../README.md) provides the app overview; the [developer guide](DEVELOPMENT.md) covers working on the project.

## Help Center

Open **Help** after Settings for Getting Started, or choose **?** beside Help for the current page. Search across the bundled topics, steps and cautions, then select a topic or jump directly to a matching guide. Use Tab to move between controls and Enter or Space to expand and collapse guides. Clear the search to see all topics again.

Help works without a library, a card or an internet connection. Each page guide has an **Open** shortcut using the normal workspace navigation. Library, Saves, ROM Lists and Art need an open library. The web demo uses the same manual with simulated pages. Online artwork searches still require a connection on desktop.

## Managed master library

If the app cannot load its settings, systems or drives when it starts, Setup and Library show the error with **Try again**. Sizes are shown in decimal units throughout the app (1 GB is 1,000,000,000 bytes), the way card capacities are sold.

Two pages cover the library. **Setup** holds the library location and the import flow. **Library** is where you browse the collection and run index maintenance. The app opens on Library when a library exists, otherwise on Setup.

On **Setup**, choose **Create library** and select a drive root or folder on a mounted local drive. The library folder name defaults to `ROMnomicon-Library`. You can edit the name and review the full library path before creating it. If the path is already in use, choose a different name or use **Open existing library** to select a completed library directly. One library is active at a time. ROMs live in ordinary emulator-readable files under `Roms`. The adjacent `.romnomicon` folder holds the manifest, index, job staging, artwork and database backups. Keep both folders together.

Import sources can share the library's parent folder. Choose sources that neither contain nor sit inside the library folder. Import copies the reviewed ROMs and preserves the original source files.

Identification works offline with no setup. ROMnomicon bundles No-Intro reference data for 17 cartridge systems and accepts [optional local Redump DATs](REFERENCE_DATA.md) for PlayStation and Sega CD/Mega CD. Without matching data, discs import as unidentified with their original names. **Settings → ROM reference database** shows each source's version and coverage. A ROM is identified when its system, size and digests match exactly one reference filename, including a strong hash. CRC-only or multiple matches are shown as possible matches. A disc entry (cue/bin set, CHD, or M3U set of either) is identified when every data track matches, by size and strong hash, the tracks of complete Redump discs with none left over. Cue sheets are not compared, so regenerated cues still match. CHD tracks are decompressed and hashed as raw 2352-byte sectors; track hashes are cached, so only the first scan of a CHD is slow. A single identified CHD is copied under its Redump title; cue/bin and M3U sets keep their filenames because cue sheets reference them. Some tracks matching is a possible match, and an unreadable CHD is unidentified. Archives, arcade sets, standalone ISOs and discs of other systems are not identifiable yet. An NES file with no whole-file match is also looked up by the content after its 16-byte iNES header, so dumps whose header differs from No-Intro's are still identified. The file is copied unchanged with its own header and keeps its `.nes` extension, and the evidence records the headerless match. Container and disc hashes identify physical copies only. Updated reference data arrives with new app releases and never renames ROMs already in the library.

1. **Import ROMs** on Setup is a three-step flow: **Choose sources**, **Review**, **Import**. Only the current step is shown, and you can step back without losing the scan. Add source directories, optionally include matching artwork, and choose **Scan and review**. A source can be a whole ROMs folder, one system's folder, or loose files at any depth. Each ROM's system is detected from the file: an extension used by only one system decides; otherwise a recognisable header (Mega Drive/32X, Master System/Game Gear region, NES, N64, GB/GBC, GBA, Lynx, 7800, and PlayStation/Saturn/Sega CD/PC Engine CD/PSP disc identifiers), then a strong match in the bundled reference data, then the nearest folder whose name maps to a possible system. The review shows **System from folder** when only the folder decided. Files a folder's system doesn't use, text files with a `.md` extension, and anything in an ignored folder are excluded. **Skipped files** gives the reason for each exclusion, such as the folder's system and the systems that do use that file type. Arcade and Neo Geo games must be one `.zip` or `.7z` per set, so an unzipped set (a folder of chip files inside a folder for those systems) is listed once, with its file count and the archive name it needs, instead of once per chip file; images and text beside the sets are not reported. ROMs with no basis prompt for their folder's system. ROMs in a folder named for their system keep that layout; loose single files go straight into the system folder, and loose disc sets keep their game folder. A progress bar shows ROMs found, then ROMs fingerprinted and bytes read out of the total, with an estimated time remaining. The first scan reads every file; later scans reuse cached fingerprints for unchanged files. Importing shows the same bar for files copied and verified. **Cancel** stops either job. Map unfamiliar system folders or ignore them and scan again. Inspect proposed filenames, duplicates, dependencies and disk space. Imports permanently use additional destination storage. The staged file becomes the published file on the same volume.
2. Review shows one row per system: selected out of total, identification as count badges (Identified, Unidentified, Possible match, Not identifiable; only non-zero ones) and duplicates, with systems the reference data doesn't cover marked. Identified ROMs are preselected. Tick a system (or the header box for all) to select all of its ROMs. **Adjust** opens a short scrollable list of that system's ROMs directly under its row with search, an identification filter and **Select shown**/**Clear shown**. Choosing a system for an unknown folder rescans automatically. The footer under the table shows the selection and space needed. A system the reference data doesn't cover says so. Selecting an unidentified or possible-match ROM explicitly accepts its original name, subject to the displayed collision suffix. Unticked ROMs are skipped. Approve the batch with **Import N ROMs**. Source ROMs, images, saves and emulator configurations stay in place. When it finishes, step 3 shows how many ROMs were copied, already present or failed, with a per-system table, failures and notes. **Go to Library** opens the Library page on the first imported system; **Import more** returns to step 1 with the sources kept.
3. Verified cartridge matches use the canonical No-Intro filename, and a single verified CHD uses its Redump title. Distinct single-file collisions append eight SHA-256 hex characters before the extension, extending when needed. Multi-file collisions receive a separate enclosing directory so their references remain valid. Equivalent same-system copies share an indexed entry with multiple source records. Optional source art matches the original name and binds to the managed entry.
4. On **Library**, the systems sidebar shows the whole-library ROM count, system count and total size beneath **Systems**, followed by each system with its logo, ROM count and any missing files. The table shows the selected system's ROMs with thumbnails, identification and size, filtered by search, identification status or **Missing only**. Select a ROM to see its artwork, identification and reference evidence, location, size, CRC32/MD5/SHA-1/SHA-256 (each with **Copy**), launch files and the source paths it was imported from. **Import ROMs** returns to Setup. **Scan for changes** checks the inventory using the fingerprint cache. **Verify files** rereads managed content. Missing and changed entries are flagged. A unique verified single-file rename retains list membership and artwork.
5. **Back up index** on Library saves a consistent SQLite snapshot under `.romnomicon`. **Rebuild from files**, on Setup under Index recovery, requires confirmation and selects a fresh database, preserving the previous database. A rebuild recovers playable files; provenance, old list memberships and artwork associations require the original index. When the library drive is unavailable, Library shows the last cached collection as offline with maintenance disabled. Reconnect it and refresh before transferring files.

**Delete library…** in Setup's Managed library section shows what would be removed: the ROM files under `Roms`, the files under `.romnomicon` (index, lists, artwork, backups) and the total size. After you tick the acknowledgement, **Delete permanently** rechecks the library identity, drive and exact file inventory, then deletes only those two folders. Nothing goes to the Recycle Bin. Other items in the folder are kept, including the library's `Saves` folder with its [gamer profiles](#gamers), and the folder is removed only when empty. Source folders are never touched. The app then forgets the library. A link or junction inside the library, or any change since the preview, blocks deletion.

After an interruption, the app reconciles verified published files when the library opens, and Setup offers **Review interrupted import**, which rescans the source folders for a fresh approval. Completed files remain available. Identification and metadata work offline. Provider scraping remains a separate explicit action on **Art**.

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

### Assign a gamer to a card

The **Gamer** section of a registered card shows its [gamer](#gamers) for the active library and lets you choose another one or **Unassigned**. It works while the card is disconnected and needs an open managed library. Several cards can belong to the same gamer. Nothing is ever assigned automatically: a new card starts unassigned, the details dialog offers a **Gamer** choice when registering or editing, and registering a card again after **Forget card…** does not bring back its earlier gamer.

- **Shared card (manual backups only)** marks a card several people use. A shared card can also have no gamer.
- **Allow automatic backups** is off by default. When it is on, ROMnomicon [backs up the card automatically](#automatic-backups) each time it is connected while the app is open. It can be turned on only for a non-shared card with an active gamer, as a separate step after the gamer is assigned. Choosing another gamer turns it off. After **This is the same card** accepts a new Windows volume identity, the card asks you to **Confirm automatic backups** again. A duplicate card ID, a changed identity, or an archived, missing or unreadable gamer blocks it.
- An archived gamer stays on the card with an **Archived** badge and a warning; a gamer that no longer exists in the library shows as missing. Neither is replaced with another gamer.
- Assignments belong to one library. Switching libraries shows that library's assignments only, and changing the gamer later never relabels saves already kept for the previous gamer.

### Scan a card during registration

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

### Discover saves on a card

Save discovery finds a card's progress files. [Back up a card's saves](#back-up-a-cards-saves) runs it during the review. The [Saves](#saves) page browses the backups and [restores](#restore-a-save) them. [Automatic backups](#automatic-backups) use it too.

- It works only on a registered, connected card. The card is found by its card ID and the accepted Windows volume identity, and its `card.json` must still carry that ID. The firmware, version, slot and ROM folder come from the card's saved details. It never runs **Scan Card**.
- Rules exist for OnionOS, MinUI, TortOS and generic RetroArch (with an explicitly named `retroarch.cfg`). Allium, Adam and other firmware are reported as unsupported. Up to 32 custom card-relative save folders can be added to any request. Every rule is based on upstream sources and is still pending confirmation on a real card; results say so, and warn when the card's firmware version differs from the release a rule was checked against.
- Only battery saves, RTC files, save states, state previews and MinUI state disc notes are listed, with their path, profile, slot, core or system folder, size and modification time. Wi-Fi credentials, settings, configuration, play activity and achievements are never listed. Each Onion profile is reported separately.
- Each save is matched to ROMs in the card's own ROM folder by system folder and exact filename (or stem, for firmware that names saves that way): matched, ambiguous or unmatched, with a confidence. Optionally, a matched cartridge ROM is hashed against the bundled reference data; only that verified identity can link a game across devices. Cards with saves but no ROMs are supported.
- Missing, unreadable or linked save folders are reported instead of an empty result. Discovery reads no file contents and writes nothing, including the card's last upload time.

See the [save layout reference](references/save-layouts.md) for the exact paths and evidence.

### Back up a card's saves

The **Save backups** section of a registered card lists the latest backup sessions from that card in the active library: when each finished, for which gamer, whether it was **Complete**, **Partial** or **Interrupted**, and how many files were new, changed, unchanged, failed or missing. **Back up saves…** needs a connected, registered card, an open managed library and at least one active gamer.

1. Choose whose saves these are. The card's gamer is preselected. Choosing someone else is a one-time choice: the card's assignment does not change. A shared or unassigned card has no preselection, so you must choose. Archived gamers are not offered. **Check ROM identities** optionally hashes matched cartridge ROMs during discovery.
2. **Find saves** runs [save discovery](#discover-saves-on-a-card) and shows the review: the gamer and whether it is the card's gamer, the save rule and the release it was checked against, discovery notes, and one row per save or state slot with its type, slot, companions, size and ROM match. **Saves** and **Save states** select or clear whole categories. Companion files (RTC, previews, disc notes) always go with their save or state. Saves in an inactive firmware profile start unselected. If nothing can be backed up, the review says why (no save folders, unreadable folders, unsupported or unknown firmware, or settings it cannot read).
3. **Back up N saves** copies the selection with progress and **Cancel backup**. The report shows the outcome, the counts, the bytes copied and the files that failed, were not copied before a cancellation, or are no longer on the card.

Backups only read the card; its files, `card.json` and last upload time never change. Each gamer's backups are kept in the library's `Saves/<gamer ID>` folder, apart from everyone else's. Contents are stored once per gamer, named by their SHA-256, so an unchanged save adds no new version, and a save that returns to an earlier state reuses the stored copy. Every session records the card's whole save inventory, including files not selected, and keeps the source card's ID, name, device, firmware and version, the gamer and whether that gamer was a one-time choice, each file's modification time on the card, the backup time, size and hash. Histories are kept per source card and firmware profile, so two cards with different progress for the same game never overwrite each other. A save deleted from the card is reported as missing and its earlier versions stay.

A file that cannot be read safely (gone, changed type, a link or hard link, or larger than 256 MiB) fails on its own and makes the session **Partial**. A cancellation, card removal or a library write failure stops the session: files already copied and verified are kept and the session is **Interrupted**, or nothing is recorded when nothing was copied. The library drive needs room for the selection plus a small margin before anything is copied. Nothing is cleaned up unless you set a [retention policy](#save-backup-settings), and **Delete library…** and **Rebuild from files** keep the `Saves` folder. **View in Saves** opens the [Saves](#saves) page filtered to the card.

## Saves

**Saves** (after **SD Cards** in the navigation, available with an open managed library) browses every gamer's backed-up saves in the active library. It reads the library's `Saves` folder only, so disconnected and forgotten cards, archived gamers and ROMs missing from the library all remain browsable. Browsing never writes to a card; only a reviewed [restore](#restore-a-save) does.

The page has two tabs, **Browse saves** (the default) and **Activity**.

- **Browse saves:** a flat, searchable list of games with library artwork when a save resolves to a library ROM (a manual association, or a verified ROM identity), each showing its system, number of separate histories, number of gamers (with **All gamers**) and newest capture. Sort **A–Z** or **Most recent**. The **Gamer** switcher (**All gamers** by default, then each gamer with their color; archived gamers labelled and still browsable) shows only that gamer's own histories. Search stays visible and matches game title, detected name, path, card and gamer; **Filters** opens **System**, **Card** (forgotten cards labelled), **Type** (saves or save states) and **ROM match** (verified, unmatched, associated), with an active-filter count, a results count and **Clear filters** (the gamer stays).
- **Games and histories:** histories are grouped into one game only by a library ROM (verified or associated) or a verified ROM identity. Unmatched and ambiguous saves are never merged by title; each stays its own entry, labelled **Unmatched** or **More than one ROM fits**, until you associate it. Selecting a game lists its histories under **Choose save history**, grouped by gamer with **All gamers**: one per source card, firmware profile and save type, with slot or profile, version count, newest capture and badges for **Missing on card**, forgotten cards, match and pins. None is chosen for you unless the game has exactly one visible history, and none is treated as the correct save.
- **Selection:** a history that stops matching the gamer or filters is deselected, so its versions and restore actions disappear; the selection follows an association to its new game and survives refreshes and removals while it still exists.
- **Activity:** backup sessions and restores in one list, newest first: **Manual backup**, **Automatic backup**, **Pre-restore backup** and **Restore**, with time, gamer, card, status, counts and warnings recorded at the time. Filter by type, gamer, card and status (**Needs attention** lists **Partial** and **Interrupted** sessions and **Rolled back**, **Failed** and **Incomplete** restores; an incomplete restore started writing but never recorded a result). **View details** opens a session's summary: status, counts, warnings and every file with its outcome. **Show saves from this card** opens Browse saves for that gamer and card; **Show restored save** opens the restored history; **View pre-restore backup** opens the session holding what a restore replaced.
- **Version history:** the selected history's versions, newest first, right below the history list, each a distinct capture (unchanged backups extend it instead). Each shows the capture time, the file's modification time on the card, source card, device and firmware, the save rule, type and slot, size, ROM match confidence, session status, companion files and badges such as **Latest**, **Pinned**, **Returned to earlier contents** and **Partial session**. **Restore…** sits beside each version and **View session** opens its session. **Open card** opens a registered card on **SD Cards**; source and file details (device, firmware, card slot, path, profile, core, detected name, ROM, last seen and the latest SHA-256) are under **Source & technical details**.
- **Pin**, **Add label or note…:** labels up to 60 characters and notes up to 1000, saved in the library and kept across restarts and other PCs.
- **Associate ROM…:** for a save without a verified ROM identity, choose a library ROM, review and confirm. The detected name and match are kept, and **Clear association** undoes it. Saves that already match a verified ROM cannot be reassigned.
- **Export…:** writes a version, with its companion files unless cleared, to a folder chosen in the dialog. Each copy is verified. If any file name already exists in the folder, nothing is exported; existing files are never replaced. The folder must be outside the managed library.
- **Remove from history…:** choose historical versions and review the preview. The latest version and pinned versions are always kept (unpin first). Removed versions are hidden from the history; their stored copies stay in the library until retention cleanup ([#33](https://github.com/AlecBytes/romnomicon/issues/33)).

Labels, notes, pins, associations and removals are kept as separate edit records in `Saves/<gamer ID>/edits`; the backup records themselves are never changed. Unreadable or newer backup and edit files are listed as issues and left untouched.

### Automatic backups

While ROMnomicon is open it watches for registered cards being connected, about every five seconds. It needs no service, never scans for firmware and never restores. Cards already connected when the app starts count once. Moving the same mounted card to another drive letter is not a new connection; removing and reinserting it is. Each connection is backed up at most once, and confirming automatic backups on a connected card backs it up once right away.

A connected card is backed up only when automatic backups are confirmed for it, its gamer is active and explicitly assigned (never shared or chosen automatically), the active library is the one it was confirmed for, its identity is unchanged and discovery finds its save rule. Only the active firmware profile is backed up; a card whose active profile is unclear (such as OnionOS with both guest and main profiles present) or in guest mode is skipped, as is a card with no saves. Each skip records its reason. The backup is the same as a manual backup of every save and state in that profile, recorded as an **Automatic** session for the card's gamer. When another card or library job is running, the backup waits for up to ten minutes. Ejecting the card or closing the app interrupts it honestly.

The card's **Gamer** section shows the automatic backup state, the last attempt with its outcome and reason, and the last successful backup. **Back up now** runs one attempt immediately. Manual backups stay available. A quick removal and reinsertion between two checks can go unnoticed.

### Restore a save

**Restore…** on a version (or **Restore a save…** in a card's Save backups section, which opens Saves filtered to that card and preselects it as the destination for any version you then choose) writes that version, with its companion files as one group, to a connected, registered card.

1. Choose the **Destination card** and **Whose save will this be on the card?** The card's gamer is preselected; shared and unassigned cards need a choice, and archived gamers are not offered. Then **Review restore**.
2. The review shows the source and destination, the mode, **Compatibility checks**, **Files to restore** (add, replace or unchanged, with sizes and the card file's modification time), the files **Backed up first** for the destination gamer, related files **Left unchanged on the card**, and **Risks**. Restoring one gamer's save for another needs **Restore <source>'s save for <destination>**; every restore needs **I reviewed this restore**.
3. **Restore N files** writes with progress and **Cancel restore**. The report gives each file's outcome and links the pre-restore backup.

What can be restored:

- **Back to the same card:** a version goes back to the card, save folder and active firmware profile it came from, at its original paths. Saves and save states both qualify; states only load in the emulator core version that made them.
- **The same game on another card:** only battery saves and their clock files, and only when the save has a verified ROM identity, the destination card holds exactly one ROM with the same SHA-1 (ROMs on the destination are hashed during the review), and both cards use the same save format: the same save rule, or identical file patterns and naming, and the same emulator core for per-core folders. The file is named after the destination ROM. A different revision, a different format, custom save folders, an unknown core or more than one possible save folder block the restore. Renaming an extension is never treated as compatible, and no converter exists.
- **Save states never move to another card.** Export the version instead.

Blocked reviews explain why and offer **Export…**. A save folder must already exist on the destination (start a game once on the handheld to create it); missing subfolders below it may be created.

Before anything is replaced, the card's current files are backed up into the **destination** gamer's history as a **Pre-restore backup** and verified, and the restore is recorded in the library; if either cannot be saved, nothing is written. Each file is copied beside its target, verified, then added or swapped in, and checked again. If a file fails, the card is removed or you cancel, every file the restore wrote is put back (**Rolled back**); if something cannot be put back, the report says so and names the pre-restore backup that holds the originals (**Failed**). A restore whose files are already identical writes nothing. The review is refused if the card, its details, its gamer or the target files changed since it was made. Other files for the same game, such as save states, are never modified; an auto-resume state that may load instead of the restored save is flagged as a risk. Restores never change `card.json` or the last upload time, there is no bulk or automatic restore, and Compare is unchanged. Replacement on FAT32 and exFAT cards uses the same fallback as transfers and is not atomic.

## Compare and copy

Compare has independent **Source** and **Destination** selectors:

| Endpoint | Source | Destination |
| --- | --- | --- |
| Saved ROM list | Yes | No |
| Managed library | Yes (every indexed, available entry) | Read-only; import through Setup |
| Custom directory | Yes | Yes |
| SD card (registered or not) | Yes | Yes |

A saved list going to an SD card is the starting selection. Two directories or two cards can be compared without a managed library. Directories use the folder picker; choose **Refresh** after changing one. For a card, ROMnomicon uses the root `Roms` directory when present, applies a saved ROM folder, and otherwise offers a folder picker. Standard USB card readers are detected whenever Windows reports removable media, including with a blank card.

ROMnomicon checks every immediate system directory of a card or directory against its bundled folder catalogue. If a directory contains ROM-like files but its name is unknown, identify it in the setup panel or mark it as non-ROM. Saved custom mappings are reused on later scans. A directory that is itself a system folder needs no identification.

Select **Compare** to see the collapsed **ROMs** summary, and **BIOS** for a list or library going to a card. **Cancel comparison** stops a long scan. A match is an exact filename within the canonical system, regardless of subfolder. This is filename matching: file contents are not compared. A list source shows only the listed titles. Other sources show every entry on either side, grouped by system, with disc tracks folded into their CUE or M3U entry. Entries found at several paths on one side and nowhere on the other, and entries that cannot be checked safely, are marked **Needs review**. Use filters, search, the system headings, or **Collapse all** to navigate the results.

### Transfers

- **Upload ROMs** (to a card) or **Export ROMs** (to a directory) adds every source-only ROM; each row also has its own action. Copies check disc dependencies and available space, verify the bytes written, and preserve existing files.
- Transfers are disabled, with the reason shown, when the destination is the managed library, lies inside or overlaps any managed library, overlaps the source, is not on a local drive, or has an unresolved card identity conflict. Source and destination are checked again immediately before writing. A changed or replaced drive, folder or list requires a new comparison.
- A card or directory is never imported into the library by Compare. **Import from SD** or **Import from directory** opens Setup's reviewed copy-only import with that folder as the source.
- Artwork and BIOS uploads are available for a list or library source going to an SD card. **Remove Unlisted ROMs** is available only for a saved, nonempty list compared with an SD card, and opens a preview for confirmation. It is never available for directories or the library.
- Firmware and artwork choices on Compare apply to the session and do not change the card's saved details. Only a successful upload to a registered card updates its last synchronization time.

A unique recognized destination folder is reused. If a system has no destination or has several possible folders, choose **Create suggested folder** or browse to a matching existing system folder directly inside the destination root, then approve the choice before copying. ROMnomicon does not silently create a folder after a failed match. On a destination that already follows the MinUI layout (a sort-prefixed folder such as `05) Sega Genesis (MD)`), the suggestion is the layout's folder, such as `09) Sega 32X (MD)`; systems outside the layout keep the generic name.

The transfer shows the current ROM and reports completed copies and any errors. **Cancel copy** waits for the current disk operation, then attempts to clean up the temporary file. Completed copies stay in place. After cancelling or seeing errors, run Compare again to see what remains. There is no synchronization, overwrite, move or mirroring.

## Eject the SD card

When card activity finishes, select **Eject** on the SD Cards page or **Eject SD card** on the Compare screen. Some readers require ejecting the whole reader. If that affects multiple slots, ROMnomicon asks for confirmation. Wait for ROMnomicon to say the card is safe to remove before taking it out. If Windows reports the card is in use, close files and apps using it and try again. If your reader needs a different removal method, use **Safely Remove Hardware** in the Windows taskbar. After reconnecting the reader or reinserting a card, select **Refresh**.

## Name and identify an SD card

Choose **Register** for the card on the SD Cards page; on Compare, **Register in SD Cards** opens that page. ROMnomicon creates `.romnomicon/card.json` on that mounted volume with a stable card ID, friendly name, physical-device association, slot, role, firmware profile, relative ROM root, notes, registration time, and last synchronization time. The saved firmware profile preselects the BIOS firmware in Compare. After a successful upload to a registered card, ROMnomicon records the synchronization time; unregistered cards are not written. A legacy root-level `roms-curator.txt` is ignored, so such a card must be set up again (it receives a new card ID); delete the old file manually. Choose a known handheld or select **Add new device** and enter its name and optional variant; ROMnomicon generates and manages the hidden device ID. Multiple cards can be assigned to the same handheld. Until a card is set up, the selector shows the drive name from File Explorer and the card size (for example `MinUI-MMF-Lyla (E:) 32GB`, even when that name comes from `autorun.inf` rather than the volume label), and **Register** suggests it as the card name. The friendly name returns when Windows assigns a different drive letter. Saving card details does not change the Windows volume label.

The record describes the mounted volume. It does not prove that Windows can see every partition on the physical card, and suggested folder or firmware information does not identify a handheld until the owner confirms it. Cards without the file continue to work normally.

If a copied or cloned card produces a duplicate ID, ROMnomicon blocks card writes until one copy receives a new ID. Both conflicts are resolved on the SD Cards page. If a known ID appears with a different Windows volume identity, choose **This is the same card** after a reformat or **Treat as a new card** for a clone. Read-only inspection remains available while the conflict is unresolved. Invalid and newer-version records are reported and preserved rather than overwritten.

## Remove unlisted ROMs

After comparing a nonempty list, choose **Remove unlisted ROMs…** to preview the files and space used by ROMs on the SD card that are outside the list. **Permanently remove** deletes the reviewed files from the card after rechecking them. This action can delete card-only ROMs. Any files needed by listed games, case variants of listed filenames, and files outside recognized ROM systems are kept. An incomplete or unsupported disc descriptor prevents removal because its dependencies could not be checked safely.

## Manage ROM lists

Use **New list** to choose available entries from the managed library. Choose a system in the sidebar to edit its entries. Drag the divider to resize the Systems panel; the width is remembered between launches. Long system names show an ellipsis when space is tight so their game counts remain visible; hover a shortened name to see it in full. Focus the divider and use the arrow keys to adjust it by 16 pixels, or **Home**/**End** to select its minimum/maximum width. **Select all** and **Deselect all** apply to the entire system, including entries hidden by search. **Save list** keeps you in the editor, and **Use in Compare** opens the saved list in Compare. Folder aliases such as `MD`, `Genesis`, and `megadrive` match the same system. The system logos are bundled for offline use.

Lists and archived lists live in the active library database. Membership uses stable managed entry IDs. **Delete list** archives the list and retains its ROM files.

The bundled folder catalogue is [`core/src/system-folders.json`](../core/src/system-folders.json). Owner-defined aliases and non-ROM decisions are stored separately in `%APPDATA%\local.romcurator.desktop\folder-mappings.json`.

ROM Lists can show existing thumbnails from the managed artwork store. Compare shows the saved list’s selected artwork type from ROMnomicon’s local artwork store.

## Scrape library artwork

**Try another provider when needed** stays off until you configure ScreenScraper API credentials in the [local `.env` file](DEVELOPMENT.md#configure-screenscraper). Reopen Settings after setup. With Automatic selected, Libretro can still scrape and offer matches for 2D box art, screenshots, and title screens.

Libretro ROM variants can share artwork. When the GitHub mirror points to another PNG in the same artwork folder, ROMnomicon resolves that reference and validates the image before saving it.

Art distinguishes missing or rejected ScreenScraper API credentials from issues with the optional personal account. The API warning points to the local `.env` file. The personal account warning opens Settings so you can update or disconnect the login. If ScreenScraper gives no specific reason, Art reports a sign-in failure. You can change the artwork type or dismiss the warning and keep any completed downloads.

Open **Art** to scrape one ROM, the checked ROMs, the current system or the entire master library. **Show missing only** filters the selected type. ROMnomicon stores one image per ROM and artwork type under the active library's `.romnomicon/artwork`. Use **Import existing artwork** to review and copy images you already have. Turn on **Replace existing artwork** and confirm to refresh a stored image.

On **Compare**, open **Transfer options** and choose **Artwork to transfer** alongside the SD card firmware and **Include BIOS**. The initial choice is **Firmware default**. Allium and TortOS use 2D box art as their firmware choice. The other profiles and unspecified firmware use 2D box art as the app fallback. Choose **Use list setting** to apply the artwork type saved in **ROM Lists**, choose a specific type, or choose **No artwork**. Lists default to 2D box art. Compare remembers your transfer choice while the same list and card are selected.

Compare shows availability for the effective type. Missing artwork is reported and eligible ROMs can still be copied. Use **Upload artwork** to add stored images for ROMs already on the SD card. Both transfers work offline and preserve existing card images. Select **MinUI** as the SD card firmware to export sized PNGs in its `.res` layout.

Review ambiguous matches in the job results. When ROMs need attention, the results summary highlights **N to Review - Click To Review** in a bold, theme-aware attention color; click the summary or activate it with the keyboard to expand the results. Use **Cancel scrape** to stop the queue and **Retry failed** to retry errors from the last job. In **Settings → Artwork Scraper**, choose the default media and provider. Libretro is available without an account. ScreenScraper requires approved developer credentials and supports an optional personal account. [Artwork scraper implementation and verification](ROM-Curator-Artwork-Scraper-Implementation.md)

## Manage BIOS files

1. Open **BIOS** and choose a local BIOS folder separate from your ROM library. ROMnomicon scans subfolders and groups files by verified content hash. Expand **Unidentified** to see files outside the bundled catalog.
2. In **Compare**, turn on **Include BIOS** and select your card's firmware. For **Generic RetroArch**, choose the existing BIOS folder configured for that installation on the selected card.
3. Expand the **BIOS** results to see the proposal for games already on the card, including games outside the list, and for every ROM in the comparison that is not on the card yet. Choose **Upload BIOS** to review and approve the additions on their own; no ROMs are copied.
4. When you upload ROMs with **Include BIOS** on, Compare checks the BIOS those ROMs (and the games already on the card) need. If any are ready, **Copy BIOS with the ROMs** opens first: **Copy ROMs and BIOS** copies both in one transfer, **Copy ROMs only** skips the BIOS, and **Cancel** copies nothing. The copy result counts both. **Download BIOS** is currently unavailable.

The BIOS page shows the last saved scan and its timestamp. Select **Rescan** after changing files in the local BIOS folder.

Choose **MinUI** for its case-sensitive `/Bios/` layout. The profile uses `GB/gb_bios.bin`, `GBC/gbc_bios.bin`, `GBA/gba_bios.bin`, all three regional Sega CD BIOS files in `MD/`, `PS/psxonpsp660.bin`, `PCE/syscard3.pce`, `FC/disksys.rom`, `PKM/bios.min`, and `SGB/sgb.bios`. [MinUI extras BIOS guide](https://github.com/shauninman/MinUI/blob/main/skeleton/EXTRAS/README.txt#bios-files)

Initial placement rules cover PlayStation, GB, GBC, GBA, Sega CD, and PC Engine CD for OnionOS, Allium, Adam Image’s external content card, and Generic RetroArch. TortOS covers PC Engine CD and optional GBA. Choose the profile that matches your firmware’s default layout. A conflict is preserved for manual review. The app copies verified files from your library under the firmware’s expected names, offline. Your local BIOS files and folders stay in place.

## MinUI card setup

Open **MinUI** to set up a registered card for the **Miyoo Mini Plus** or **Miyoo Mini Flip**. The page is a column of steps joined by a rail. Each step shows a marker and a status line: a green check means done, an amber outline means still needed, and a dashed outline means optional (the boot logo). The card steps can be reviewed once a release and a connected card are chosen. The device is preselected from the card's registered device when its name says which one it is.

**MinUI release.** ROMnomicon keeps a copy of each imported release in its app data folder, so later setups do not depend on where the originals are.

- **Import MinUI folder…** (named **Import new release…** once a release exists) reads a folder laid out like `D:\RetroGames\OS\MinUI`. That folder holds the newest unzipped `MinUI-<version>-base` with its `-extras`, plus optional `Collections` and `images`.
  - From the release it copies `MinUI.zip`, the `miyoo354` and `miyoo285` boot folders, `Bios`, `Saves`, and the extras emulators and tools for the two devices. It records each emulator's core from its `launch.sh`.
  - Collection files are normalized to UTF-8 without a byte order mark and with LF line endings. Collection images are paired with collections whose names differ only by case or spacing, such as `FinalFantasies.txt.png` and `Final Fantasies.txt`.
  - It also imports `Collections.png`, the `<platform>.png` Tools image and the generic `<tag>@396.png` system images.
- Each release is kept under its version, and the one just imported becomes the default. **Release to install** lists every imported release; choose an earlier one to install it instead. Importing the same version again replaces it. A failed import leaves the kit unchanged.

**Built-in defaults.** The app includes, built into the executable, fictional example map.txt files (NES, SNES, Sony Playstation 1), a system image for every layout folder, `Collections.png` and `Recently Played.png`. The two bundled menu tiles and ten system pictograms are generic. Boot logos, the selected boot logo ID, image choices, flips and saved menu images stay in `%APPDATA%\local.romcurator.desktop\minui-kit` when the executable changes. Earlier versions only remembered the selected boot logo during the session. Choose it once to save it.

- **Boot logo** (optional). **Add images…** takes PNG, JPEG or WebP files. Each logo is shown as it will look at boot. **Flip** turns a logo 180° (press it again to undo) for a file that is already stored upside down, such as a `logo.jpg` made for the device. ROMnomicon fits each logo on black, resizes it and turns it for each screen. Both devices run MinUI's `miyoomini` platform and use the same Bootlogo tool, which flashes an upside-down `logo.jpg` (like MinUI's own `image1.jpg`). The Mini Plus gets a 640×480 logo and the Mini Flip a 752×560 one, matching their screens. An image that cannot be read is marked unusable with the reason.
- **Images** shows the two menu images and one image per layout ROM folder (`Roms/.res/<folder>.png`), with where each comes from.
  - A menu image comes from your own image first, then the imported MinUI folder, a migrated menu default, and finally the generic tile. A release import without a menu image preserves the previous import for that slot.
  - A ROM folder uses the chosen image first, then a local default, then the bundled pictogram. **Reset** clears only the choice. To set a lasting default, close the app and place a valid PNG named for the displayed system (for example `Game Boy.png`) in `%APPDATA%\local.romcurator.desktop\minui-kit\local-defaults\systems`. Reopen MinUI to see **Your default**. Leave `defaults` alone because the app refreshes that cache.
  - **Choose…** picks your own image, **Flip** turns it 180°, and **Reset** drops it. A chosen image keeps its transparency and is shrunk, never enlarged, to fit each device's screen.
  - Every image chosen for Collections or Recently Played is also kept in a saved list, once per distinct file. **Saved…** on either menu image opens that list with thumbnails: **Use** puts a saved image back (on either menu image) and **Remove** drops it from the list without changing the images in use. Menu images chosen before the list existed are added to it.
- **Map files** lists each layout folder's `map.txt`: yours, built in, or none.
  - **File format** opens a short explanation with an example: one game per line, the exact file name, a tab, then the name to show. A name starting with `.` hides the game.
  - **Save copy…** writes `<folder name> map.txt` into a folder you choose and never replaces an existing file. A popup then shows where it was saved, with **Open containing folder**, which opens that folder in File Explorer.
  - **Upload…** takes a UTF-8 file with at least one `file<TAB>name` line. **Reset** returns to the built-in file.
- **Extra tools** (hidden for now) lists tools the release does not include for the chosen device. It was hidden on 2026-12-09 when MinPoke, its only built-in tool, was removed because it will become an mGBA ROM. Tools added earlier are still installed.
  - **Add tool…** adds any other tool from its `<Name>.pak` folder, which must contain `launch.sh` and be at most 64 MB. A name that comes with MinUI, or one already in the kit, is refused. A new tool starts ticked under **Tools**.
  - **Load new version…** replaces a tool's copy. **Reset** returns to the built-in copy, and **Remove** drops a tool you added.

**Set up the card.** The section has its own progress: a bar counting the steps done on the selected card in this session, and live progress while a step is reviewed or written. Each step is checked off with its result, such as "Done: 36 files added", or "Already up to date" when its review finds nothing to change. Each step opens a review listing what it will add, replace and rename, and what is already on the card. Nothing is written until you apply it. Applying stops and asks for a new review if the card, its details, the kit or any listed file changed since the review. Steps can be run again and only fill in what is missing. Nothing is deleted from the card.

An action that fails, such as saving a map.txt copy to a folder that already has one, shows a popup with what was being done and why it failed. Inside a review, the error stays in the review.

After an install is applied, closing the review opens **Finish the install on the <device>**. MinUI finishes installing the first time the handheld boots from the card, so the popup walks through it: **Eject card** (the same safe eject as SD Cards, asking first when the reader ejects all its slots), put the card in the handheld and wait for MinUI's main menu, turn it off and put the card back into the PC, then **Continue**. Continue opens Compare with the card as the destination; if the card is not back yet it says so and stays open. **Later** closes the popup.

1. **Install MinUI** uses the selected release and adds:
   - on a card without MinUI, `MinUI.zip` and the device's boot folder. A card that already has `.system/version.txt` gets `MinUI.zip` only when its version differs, which makes MinUI update itself on the next boot;
   - `Bios`, `Saves`, the extras emulators and the tools, including the extra tools. A tool not in your list is added as `<Name>.pak.disabled`, and a tool already on the card keeps its state;
   - the ROM folders from the bundled layout, `01) Game Boy (GB)` to `10) Sega CD (MD)`. MinUI has no emulator of its own for Sega 32X and Sega CD, so `09) Sega 32X (MD)` and `10) Sega CD (MD)` use the stock Genesis emulator (PicoDrive, which also runs both; Sega CD needs its BIOS files in `Bios/MD`). Compare recognizes them by their display names. Atari 2600 is left out because MinUI has no emulator for it. Each gets its `map.txt` (only where the kit has one and the folder has none) and its `Roms/.res` image;
   - your collections and their images. Collection paths of the form `/Roms/<folder>/` are rewritten to the card's folder with the same display name;
   - the menu images, the Tools image, and `.userdata/miyoomini/enable-rtc` on the Mini Plus.

   A card folder with the same display name but a different name, such as `01) Game Boy (MGBA)`, is used as it is and reported, not renamed. Existing files are kept even when they differ.
2. **Tools** renames each `Tools/<platform>` tool to `.pak.disabled` or back, so only the tools you tick stay enabled. The default list is Clock, Input and Toggle 560p. Bootlogo is left alone.
3. **Boot logo** puts the chosen logo into the Bootlogo tool and, if that tool is disabled, renames it back to `Bootlogo.pak`. Replacing an earlier `logo.jpg` (including one made for the other device) is listed as a replacement. The stock tool refuses any firmware newer than its `SUPPORTED_VERSION`, which current Miyoo firmware is, so the step also comments out that `if … fi` check in the tool's `launch.sh` (listed as a replacement; only those lines change). A script without an active check is left alone. Run **Tools > Bootlogo** on the device to flash it; the tool disables itself afterwards.
4. **Your customizations** updates a card that already has MinUI with your own files. It covers chosen menu and ROM folder images, uploaded `map.txt` files and loaded tool versions. A card file that differs is listed as a replacement. Tool files go into the tool's folder whether it is enabled or `.pak.disabled`, and other files in that folder are left alone. A layout folder missing from the card is noted. This step needs at least one of your own files.
5. **Fast-forward shortcuts** sets `bind Hold FF = Y` and `bind Toggle FF = X` in `.userdata/<platform>/<TAG>-<core>/minarch.cfg` for the Game Boy, Game Boy Color and Game Boy Advance folders.
   - It uses the tag of the card's own folder. For example, `01) Game Boy (MGBA)` uses `MGBA-mgba`.
   - Other lines are kept. Another action bound to X or Y is set to `NONE` and listed.
   - A missing file is created with only the two binds.

ROM files are never renamed. `map.txt` files are copied as they are, and the app's own naming is unchanged.

## Settings

Open **Settings** to choose the navigation position (**Top**, **Left**, or **Right**), edit the app window width and height, and select a theme (**Retro Vibes**, **Retro Emo**, **Dark Mode**, **Nintendo Purple**, or **Matrix**). Retro Vibes is the light default. The navigation shows the ROMnomicon logo in a matching variant for each theme: Arcade for Retro Vibes, Synthwave for Retro Emo, Acid for Dark Mode, and its own variant for Nintendo Purple and Matrix. Every theme uses colors and tints from GrafxKid’s Sweetie 16 palette and shares the bundled Silkscreen and NES.css-derived controls. Appearance changes save immediately. Window resizing is saved 10 seconds after it stops. Use **Save Size** to save the current dimensions immediately, **Apply size** to apply and save entered dimensions, or **Reset to default** to restore 1050 × 760. Width and height are in logical pixels and are limited to 760–7680 and 560–4320 respectively. The navigation stays in view while the page scrolls: the top bar is pinned to the top of the window and a side menu stays at full height. On narrow windows, the navigation returns to the top to preserve space for the app content. [Sweetie 16 on Lospec](https://lospec.com/palette-list/sweetie-16)

In **Settings → Navigation**, check a page to show it in the menu or uncheck it to hide it immediately. New profiles show every page except **MinUI**. Upgrades keep all previously visible pages. **Settings** and **Help** always stay visible. Hiding a page preserves its data, ongoing work and shortcuts. To reach a hidden page, open its article in **Help** and choose **Open** followed by the page name. **Restore defaults** changes only menu visibility. The demo remembers these choices in the browser until you choose **Reset demo** or clear site storage.

The **Library** section sets artwork independently for the ROM list and ROM Details. Both default to **2D box art**. Choose **None** to remove the corresponding image and its space. System logos are on by default and can also be hidden. **Artwork fallback** is off by default. Turning it on tries other locally stored artwork for the same ROM when the requested type is unavailable. Missing images never start a scrape.

**Canonical** display names use a confirmed reference title when one is available. Other entries show their managed filename. Search matches both the displayed name and the managed path. Titles stay on one line. Hover over a shortened title or select it to see the full name. **ROM listing density** defaults to **Standard**, with **Compact** and **Comfortable** also available. **Remember last system** restores the last selected system per managed library, including after restart. An explicit **Go to Library** destination after import takes precedence. Turning remembering off clears that history. Changes save immediately. **Reset Library settings** restores the defaults and clears the remembered systems. ROM Lists, artwork scraping, and SD artwork transfers have their own settings.

The **ROMs** section opens managed-library selection. **BIOS** selects a separate external BIOS folder. Choosing a BIOS folder also scans it and refreshes the inventory. Settings, including these paths, are stored in `%APPDATA%\local.romcurator.desktop\managed-settings.json`. Settings with no saved theme or the former Default theme open in Retro Vibes.

### Gamers

The **Gamers** section manages the people whose game progress ROMnomicon keeps apart. Each gamer has a name, an optional color from the Sweetie 16 palette and an optional avatar (an emoji or up to eight characters). There are no accounts or passwords. Names are unique within a library, ignoring case and including archived gamers. Renaming keeps the gamer's ID.

**Archive…** asks for confirmation, then hides the gamer from assignment lists without deleting anything: the profile and its saves stay in the library, cards keep the assignment and show it as archived, and their automatic-backup choices are turned off. **Archived gamers** lists them with **Restore**. Gamers cannot be deleted.

Gamers belong to the active managed library and are stored in `Saves/catalog.json` at the library root, next to `Roms` and `.romnomicon`. Without a library the section asks you to create or open one. The catalog is created with the first gamer, records which library owns it, and is not part of the ROM index, so **Rebuild from files**, **Delete library…** and losing the app's settings leave it in place. If the library folder already has a `Saves` folder that ROMnomicon did not create, or the catalog is unreadable or from a newer version, the section explains the problem, keeps the files and makes no changes. A catalog that belongs to another library, for example after moving the `Saves` folder into a new library, hides its gamers until you choose **Review Saves catalog…** and confirm **Reattach Saves catalog**. Gamer IDs are kept and the previous owner is recorded. A change to the catalog after the review cancels the confirmation.

### Save backup settings

**Save backups** in Settings applies to the active library.

- **Retention:** **Keep N versions per save** (default 20, from 1 to 1000) or **Keep every version**, and optionally **Remove versions older than N days**. Limits apply to each history line separately, never to a card's whole inventory. The latest version, pinned versions and the originals saved before a failed or incomplete restore are always kept, and a version is kept or removed with its companion files; a version whose stored companions are incomplete is kept and flagged. Versions already removed from history are included so their stored copies can be freed.
- **Save policy** never removes anything. **Preview cleanup…** lists the versions that would go, the stored copies and bytes freed, what is kept because it is pinned or latest, and incomplete versions; **Clean up now** applies it with progress. Removed versions leave the history, and stored copies no kept version uses are deleted permanently.
- **Apply this policy automatically after each complete backup** needs a preview of the same limits first. It runs only after a complete backup, never after a partial or interrupted one.
- The storage table shows each gamer's sessions, versions, stored copies and bytes, including copies no session uses (left by interrupted backups; cleanup removes them). **Check stored saves** re-reads every stored copy and reports damaged and missing ones with the saves they affect. It changes nothing.

Cleanup works one gamer at a time inside the library's `Saves` folder, writes the removals before deleting anything, records a journal so an interrupted cleanup finishes next time, skips a gamer whose history has unreadable files, and never touches cards. Folder files that Windows or macOS add on their own (`desktop.ini`, `Thumbs.db`, `.DS_Store` and `._` files) are ignored and never block cleanup. Older ROMnomicon builds do not understand retention removals; do not use them on a cleaned library.

## Related specifications

- [Established decisions and exclusions](DECISIONS.md)
- [Managed library product specification (historical)](MANAGED_MASTER_LIBRARY_FEATURE.md)
- [Managed library implementation plan (historical)](plans/managed-master-library.md)
- [System folder resolver (implemented)](GENERAL_ROM_FOLDER_RECOGNITION_PLAN.md)
- [Compare artwork transfer options (implemented design)](plans/compare-artwork-transfer-options.md)
- [Settings behavior and persistence](SETTINGS_PLAN.md)
- [Portable SD card metadata](CARD_METADATA_FEATURE.md)
- [Artwork scraper implementation and verification](ROM-Curator-Artwork-Scraper-Implementation.md)

These documents provide design and implementation context; read their status notices first. This reference describes current behavior. Historical or proposed features are not guarantees of availability or instructions to implement them.
