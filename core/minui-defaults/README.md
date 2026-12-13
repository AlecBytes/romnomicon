# MinUI defaults

The system images under `systems/` are the original defaults from the owner's
Miyoo Mini Flip card, except Sega 32X and Sega CD. Those came from `32X@396.png`
and `segacd@396.png` in the owner's MinUI `images/systems/396w@3x` set
(2026-12-09). These files are visible in the public repository. [Rights review](../../docs/DESKTOP_ARTWORK.md) remains open. The web demo excludes this folder.

The menu tiles, fictional example maps and demo covers are GPL-3.0-only.
`python tools/generate-art.py` (Pillow) regenerates the menu tiles and covers
only. The three maps use fictional Lantern Bay filenames and tab separators.
No tools or firmware are included.

The build embeds these files. User imports override defaults. Reset restores
the applicable default or imported image. Existing SD card contents are unchanged.
