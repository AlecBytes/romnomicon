# MinUI Image Guide

Quick reference for preparing menu artwork and organizing it on a MinUI SD card (the Miyoo Mini Plus at 640 × 480 and the Mini Flip at 752 × 560, both on MinUI's `miyoomini` platform).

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

ROMnomicon's MinUI page can do this instead: **Menu images > Choose…** keeps the original and writes a copy shrunk to fit each device's screen (640 × 480 on the Mini Plus, 752 × 560 on the Mini Flip). The owner's working `Collections.png` is 420 × 560, larger than the 480 × 480 guideline above, so that guideline is a convenience rather than a firmware limit.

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
| Tools menu | `Tools/.res/miyoomini.png` (the platform name) |
| Individual tool | `Tools/miyoomini/.res/Clock.pak.png` |

Match the actual file or folder name, including the original file extension for ROMs and collection text files, then append `.png`. Recently Played is a virtual menu; no separate Recently Played directory is required. Games in Collections and Recently Played can reuse their original ROM artwork.

The paths above follow the previously reviewed MinUI artwork lookup; forks or different builds may behave differently. The Collections and Recently Played paths have not been tested on the installed device.

The two Tools paths come from MinUI's own log on the owner's Miyoo Mini Plus card (`.userdata/miyoomini/logs/minui.txt`, 2026-12-09), which lists the `res_path` values it looks up.

## Boot logos

The boot logo is flashed into the device by the extras **Bootlogo** tool; nothing on the card is read at boot. ROMnomicon's MinUI page prepares these files:

| Device | File in the Bootlogo tool | Format |
| --- | --- | --- |
| Miyoo Mini Plus (`miyoo354` boot folder) | `Tools/miyoomini/Bootlogo.pak/logo.jpg` | 640×480 JPEG, upside down like the stock `.system/miyoomini/dat/image1.jpg`; the tool falls back to that image when `logo.jpg` is missing |
| Miyoo Mini Flip (`miyoo285` boot folder) | `Tools/miyoomini/Bootlogo.pak/logo.jpg` | 752×560 JPEG, upside down; confirmed working on the owner's Mini Flip card |

The Mini Flip runs the same `miyoomini` platform as the Mini Plus (MinUI's `my282` platform is the Miyoo A30, which uses a `bootlogo.bmp`). The tool renames itself to `Bootlogo.pak.disabled` after flashing. Its `launch.sh` aborts with "Unknown firmware version" when `$MIYOO_VERSION` is newer than `SUPPORTED_VERSION="202304280000"`; the owner confirmed that commenting out that `if … fi` block lets it flash on current firmware (2026-12-09), and the MinUI page's boot logo step makes that edit.

Source: [MinUI source code](https://github.com/shauninman/MinUI/blob/main/workspace/all/minui/minui.c)
