# MinUI setup defaults

Built into ROMnomicon (`core/build.rs`) and written to the MinUI kit's `defaults/` folder. Files the owner uploads on the MinUI page override these; **Reset to default** returns to them.

| Folder | Contents | Source |
| --- | --- | --- |
| `maps/<display name>.txt` | `map.txt` for the layout folder with that display name | Owner's Miyoo Mini Flip card (2026-12-09) |
| `systems/<display name>.png` | `Roms/.res` image for that layout folder | Owner's card; `Sega 32X.png` and `Sega CD.png` are the generic `32X@396.png` and `segacd@396.png` from the owner's MinUI `images/systems/396w@3x` folder (2026-12-09), the same set as the card's Genesis image |
| `menu/` | `Collections.png`, `Recently Played.png` | Owner's card `.res` |
| `paks/<platform>/<Name>.pak/` | Tools the MinUI release does not include | None at present. MinPoke was removed on 2026-12-09 because it will become an mGBA ROM; the Extra tools section is hidden until a bundled or added tool is wanted again |

Display names match a layout folder in `core/src/minui-layout.json` without its sort prefix and `(TAG)`, compared case-insensitively. Git keeps these files byte-for-byte (`.gitattributes`), so `launch.sh` and `map.txt` line endings are not changed.
