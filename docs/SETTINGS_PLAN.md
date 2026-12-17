# Settings

**Status: Implemented settings specification.** Despite the filename, this describes settings behavior rather than a pending implementation request. Use [Features](features/settings.md#settings) for the maintained behavior summary and [architecture](architecture/persistence.md#persistence) for storage boundaries.

The Settings page provides controls for app appearance, Library browsing, artwork scraping, and the master ROM and BIOS library locations.

## Display

- **Menu position:** Top, Left, or Right. The application navigation moves to the selected position; on narrow windows it returns to the top to preserve usable content width.
- **Window size:** Edit width and height in logical pixels, apply the new dimensions, save the current dimensions immediately, or reset to the 1050 × 760 default. A manually resized window saves 10 seconds after resizing stops.
- **Theme:** Retro Vibes (default), Retro Emo, Dark Mode, Nintendo Purple, or Matrix. The selected theme applies throughout the app. Windows folder pickers follow the system appearance.

Appearance changes save immediately to the app settings file.

## Navigation

The menu and visibility controls use the same ordered page registry. Settings and Help remain accessible. Restore defaults hides only MinUI. Desktop stores stable IDs in `hidden_pages`. A missing settings file uses fresh defaults, while a missing field in an existing file means all pages are visible. Unknown IDs have no effect.

## Library

| Setting | Options | Default |
| --- | --- | --- |
| ROM listing art type | None, 2D box art, Screenshot, Title screen, 3D box art, Cartridge art, Logo | 2D box art |
| ROM Details art type | Same options, selected independently | 2D box art |
| System art type | None, Logo | Logo |
| ROM display names | Canonical | Canonical |
| Artwork fallback | On, Off | Off |
| ROM listing density | Compact, Standard, Comfortable | Standard |
| Remember last system | On, Off | On |

The artwork fallback tries the requested type first, then the other types in the order shown in the table. It uses images already stored for that ROM. **None** removes the corresponding artwork space. Canonical names use a confirmed single reference match and otherwise display the managed filename. Search also matches the managed path.

Library opens on the explicit post-import system when available, then the remembered system for the current library, then the first available system in display order. Turning remembering off clears the saved selections. **Reset Library settings** restores the defaults and clears history. Changes save immediately.

## Libraries

- **Master ROM library location:** Open Setup to create or confirm another validated managed collection. Compare, ROM Lists and Art resolve the active managed ROM root.
- **ROM reference database:** Read-only. Shows the bundled No-Intro snapshot, record count, covered systems and terms, or why the data is unavailable. It changes only with app releases ([reference data](REFERENCE_DATA.md)).
- **Master BIOS library location:** Choose or change the local BIOS library. Selecting a folder scans it and refreshes the saved BIOS inventory.

The ROM and BIOS paths remain separate. Existing path validation, overlap protection, and BIOS scanning behavior continue to apply.

## Persistence and compatibility

Local application preferences and the active library binding are stored in `%APPDATA%\local.romcurator.desktop\managed-settings.json`. Missing appearance fields use **Top** navigation and **Retro Vibes**. A saved `default` theme loads as Retro Vibes, and a saved `neon-green` theme loads as Matrix.

The `library_display` block defaults each absent field independently. The `library_last_systems` map stores the last system by managed-library UUID. Existing settings files load without migration.

The ROM Lists Systems panel width is saved in the same file. It defaults to 380 pixels, is clamped between 260 and 560 pixels, and can be changed by dragging the vertical divider or focusing it and using the arrow keys. Home and End select the minimum and available maximum. Window dimensions default to 1050 × 760 logical pixels, are bounded to 760–7680 by 560–4320, and are restored at startup.
