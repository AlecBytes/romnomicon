# MinUI Image Guide

Quick reference for preparing menu artwork and organizing it on a MinUI SD card (640 × 480 devices such as the Miyoo Mini Plus and Mini Flip).

## Prepare images with ImageMagick

Run these commands in PowerShell from the folder containing the images:

```powershell
magick "Collections.png" -resize "480x480>" -strip -depth 8 PNG32:"Collections.png"
magick "Recently Played.png" -resize "480x480>" -strip -depth 8 PNG32:"Recently Played.png"
```

- Maximum dimensions: 480 × 480 pixels.
- Preserves aspect ratio and transparency; does not upscale smaller images.
- Outputs 8-bit-per-channel RGBA PNGs and removes unnecessary metadata.
- **Warning:** These commands overwrite the original files.

For any other image, substitute its filename in both places:

```powershell
magick "image.png" -resize "480x480>" -strip -depth 8 PNG32:"image.png"
```

Verify dimensions and format:

```powershell
magick identify "Collections.png" "Recently Played.png"
```

## SD card folder structure

```text
SD Card/
├── .res/
│   ├── Collections.png
│   └── Recently Played.png
├── Collections/
│   ├── .res/
│   │   └── Favorites.txt.png
│   └── Favorites.txt
├── Roms/
│   ├── .res/
│   │   ├── Game Boy Advance (GBA).png
│   │   └── 6) Nintendo 64 (N64).png
│   ├── Game Boy Advance (GBA)/
│   │   ├── .res/
│   │   │   └── Pokemon FireRed.gba.png
│   │   └── Pokemon FireRed.gba
│   └── 6) Nintendo 64 (N64)/
└── Saves/
```

## Artwork naming reference

| Artwork | Location (relative to SD card root) |
| --- | --- |
| Collections menu | `.res/Collections.png` |
| Recently Played menu | `.res/Recently Played.png` |
| Individual collection | `Collections/.res/Favorites.txt.png` |
| System menu | `Roms/.res/Game Boy Advance (GBA).png` |
| Individual ROM | `Roms/Game Boy Advance (GBA)/.res/Pokemon FireRed.gba.png` |

Match the actual file or folder name, including the original file extension for ROMs and collection text files, then append `.png`. Recently Played is a virtual menu; no separate Recently Played directory is required. Games in Collections and Recently Played can reuse their original ROM artwork.

The paths above follow the previously reviewed MinUI artwork lookup; forks or different builds may behave differently. The Collections and Recently Played paths have not been tested on the installed device.

Source: [MinUI source code](https://github.com/shauninman/MinUI/blob/main/workspace/all/minui/minui.c)
