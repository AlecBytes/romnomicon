# ROMnomicon

*The Grimoire of Retro Gaming*

ROMnomicon is a local Windows desktop app for organizing ROM lists and filling gaps between your PC game library and a retro handheld SD card. Choose the games you want on a card, compare what is available, and review the files to add.

## Features

- **ROM lists:** Create reusable selections from a library or card, organize games by system, and choose artwork for each list.
- **Compare and transfer:** Find missing listed ROMs, copy individual games or a whole list in either direction, and include required disc dependencies.
- **System folder recognition:** Match firmware folder aliases and remember your choices for unfamiliar folders.
- **Artwork:** Scrape with Libretro or ScreenScraper, import existing images, and upload stored artwork offline, including MinUI layouts.
- **BIOS management:** Identify local BIOS files by content hash and review additions for supported firmware layouts.
- **Card identification:** Save friendly card names, device associations, firmware details, and notes that follow the card across drive letters.
- **Card maintenance:** Preview and confirm removal of unlisted ROMs, then safely eject the card or reader.
- **Appearance:** Choose five pixel-styled themes, top or side navigation, and remembered window dimensions.

See the [feature reference](docs/FEATURES.md) for detailed workflows, supported BIOS placement rules, and current limitations.

## Get started

Use the Windows x64 `ROMnomicon.exe` produced by the [developer guide](docs/DEVELOPMENT.md#build-a-windows-x64-release). The app requires the WebView2 Runtime. Have your local ROM library and a mounted handheld SD card ready.

1. Open ROMnomicon and choose your **Local ROM Library**.
2. Create a ROM list from a folder and select the games to include.
3. In **Compare**, select the list and SD card. Use **Refresh** after inserting a card and resolve any unfamiliar system folders.
4. Select **Compare**, inspect the results, and use **Upload ROMs** to add missing games to the card. Review destination choices when prompted.
5. When card activity finishes, choose **Eject SD card** and wait for confirmation before removing it.

Comparison is read-only. Transfers verify copied bytes and preserve existing destination files. **Remove unlisted ROMs** is a separate, explicitly confirmed action that can permanently delete card-only games. ROMnomicon works with ROMs and BIOS files you supply.

## Documentation

- [Developer guide](docs/DEVELOPMENT.md): setup, development, tests, and release builds.
- [Feature reference](docs/FEATURES.md): current behavior and usage details for maintainers and agents.
- [Architecture](docs/ARCHITECTURE.md): Angular, Tauri, and Rust responsibilities.
- [Testing plan](docs/TESTING.md): automated coverage and manual validation.
- [Release notes](CHANGELOG.md): version history.

## License and credits

See [LICENSE](LICENSE) for the GNU General Public License v3 text. Third-party assets retain their own notices, including [console logos](Imgs/logos/LICENSE.txt), [Silkscreen](src/theme-assets/Silkscreen-OFL.txt), and [NES.css](src/theme-assets/NES.css-MIT.txt). Theme colors use GrafxKid’s [Sweetie 16 palette](https://lospec.com/palette-list/sweetie-16).
