# MinUI ROM Display Names (`map.txt`)

## Purpose

MinUI supports a `map.txt` file to customize game names in its menus without renaming the actual ROM files. This is especially useful for arcade ROMs that require specific ZIP filenames, or for simplifying long game titles. Existing filenames, save references, artwork filenames, and collection paths do not need to change.

## File location

Place a separate `map.txt` in each ROM directory containing entries you want to customize.

```text
SD Card/
└── Roms/
    ├── Arcade (FBN)/
    │   ├── map.txt
    │   ├── nbajamte.zip
    │   ├── mslug.zip
    │   └── neogeo.zip
    └── Game Boy Advance (GBA)/
        ├── map.txt
        └── Pokemon - FireRed Version (USA).gba
```

## File format

Each line contains the exact filename (including its extension), one literal tab character, and the desired display name. Use plain text; UTF-8 without BOM and LF line endings are recommended for generated files.

Example `Roms/Arcade (FBN)/map.txt` (actual tabs):

```text
nbajamte.zip	NBA Jam: Tournament Edition
mslug.zip	Metal Slug
neogeo.zip	.Neo Geo BIOS
```

Example `Roms/Game Boy Advance (GBA)/map.txt`:

```text
Pokemon - FireRed Version (USA).gba	Pokémon FireRed
```

- Use a tab, not spaces or the literal characters `\t`.
- Match the filename on disk, including capitalization and extension.
- Entries without mappings retain MinUI's normal display names.
- Start a display name with `.` to hide that entry from the menu without deleting it.
- Save as `map.txt`, not `map.txt.txt`. Reopen the menu or restart MinUI to see changes.

## System folder names

A `map.txt` in `/Roms/` can also customize the names of system folders, using the exact folder name as the key. For example:

```text
6) Nintendo 64 (N64)	Nintendo 64
Game Boy Advance (GBA)	GBA
```

This leaves the actual folder names and emulator tags intact.

## ROMnomicon implementation notes

- Store custom display names separately from physical ROM filenames.
- Generate or update one `map.txt` per destination ROM directory for MinUI profiles, using the actual destination filenames as keys.
- Preserve existing mappings that the user has not explicitly changed; avoid duplicate keys.
- Do not rename ROMs, artwork, or saves when changing a display name. Keep artwork matched to the original filename.
- Do not treat `map.txt` as a ROM during scanning or synchronization.

## References

- [Official MinUI README — Display names](https://github.com/shauninman/MinUI/blob/main/skeleton/BASE/README.txt)
- [Retro Game Corps — MinUI Starter Guide](https://retrogamecorps.com/2025/10/24/minui-starter-guide/)
