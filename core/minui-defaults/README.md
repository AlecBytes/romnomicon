# MinUI defaults

The ten system images are generic GPL pictograms from `src/demo/system-icons` scaled 3x with nearest-neighbor sampling. Original system images belong in the [local kit](../../docs/features/minui.md#minui-card-setup). The web demo excludes this folder.

The menu tiles, fictional example maps and demo covers are GPL-3.0-only.
`python tools/generate-art.py` (Pillow) regenerates the menu tiles and covers
only. The three maps use fictional Lantern Bay filenames and tab separators.
No tools or firmware are included.

The build embeds these files. User imports override defaults. Reset restores
the applicable default or imported image. Existing SD card contents are unchanged.
