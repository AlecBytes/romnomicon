# Compare workflows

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

## Transfers

- **Upload ROMs** (to a card) or **Export ROMs** (to a directory) adds every source-only ROM; each row also has its own action. Copies check disc dependencies and available space, verify the bytes written, and preserve existing files.
- Transfers are disabled, with the reason shown, when the destination is the managed library, lies inside or overlaps any managed library, overlaps the source, is not on a local drive, or has an unresolved card identity conflict. Source and destination are checked again immediately before writing. A changed or replaced drive, folder or list requires a new comparison.
- A card or directory is never imported into the library by Compare. **Import from SD** or **Import from directory** opens Setup's reviewed copy-only import with that folder as the source.
- Artwork and BIOS uploads are available for a list or library source going to an SD card. **Remove Unlisted ROMs** is available only for a saved, nonempty list compared with an SD card, and opens a preview for confirmation. It is never available for directories or the library.
- Firmware and artwork choices on Compare apply to the session and do not change the card's saved details. Only a successful upload to a registered card updates its last synchronization time.

A unique recognized destination folder is reused. If a system has no destination or has several possible folders, choose **Create suggested folder** or browse to a matching existing system folder directly inside the destination root, then approve the choice before copying. ROMnomicon does not silently create a folder after a failed match. On a destination that already follows the MinUI layout (a sort-prefixed folder such as `05) Sega Genesis (MD)`), the suggestion is the layout's folder, such as `09) Sega 32X (MD)`; systems outside the layout keep the generic name.

The transfer shows the current ROM and reports completed copies and any errors. **Cancel copy** waits for the current disk operation, then attempts to clean up the temporary file. Completed copies stay in place. After cancelling or seeing errors, run Compare again to see what remains. There is no synchronization, overwrite, move or mirroring.

## Remove unlisted ROMs

After comparing a nonempty list, choose **Remove unlisted ROMs…** to preview the files and space used by ROMs on the SD card that are outside the list. **Permanently remove** deletes the reviewed files from the card after rechecking them. This action can delete card-only ROMs. Any files needed by listed games, case variants of listed filenames, and files outside recognized ROM systems are kept. An incomplete or unsupported disc descriptor prevents removal because its dependencies could not be checked safely.
