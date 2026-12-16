# ROMnomicon

![Public Beta](https://img.shields.io/badge/Public_Beta-blue)

*The Grimoire of Retro Gaming*

ROMnomicon is a local Windows desktop app for organizing ROM lists and maintaining a portable master ROM collection for your retro handhelds. Choose the games you want on a card, compare what is available, and review the files to add.

ROMnomicon is currently in public beta. Core features are available, but the application is still undergoing active development and compatibility testing. [Feedback and bug reports](https://github.com/AlecBytes/romnomicon/issues/new) are welcome.

**[Download Beta for Windows x64 — portable ZIP (v1.3.0)](https://github.com/AlecBytes/romnomicon/releases/download/v1.3.0/ROMnomicon-v1.3.0-Windows-x64.zip)** | **[Try the live web demo](https://www.alecbytes.com/romnomicon-demo)** (also at [alecbytes.github.io/romnomicon-demo](https://alecbytes.github.io/romnomicon-demo/)). It runs the same interface in your browser with a sample library and SD cards. It uses fictional games and original covers. Only menu visibility survives a refresh. **Reset demo** clears it too. The banner links to the [matching source](https://www.alecbytes.com/romnomicon-demo/SOURCE.zip) and [license notices](https://www.alecbytes.com/romnomicon-demo/NOTICES.txt). See [web demo data](docs/DEMO_DATA.md) and [deployment](docs/DEPLOYMENT.md).

## Features

- **Help Center:** Search the offline manual from Help or choose **?** for the current page’s guides, examples and safety notes. The same guides are available in the web demo.

- **Managed Library:** Import copies from several sources, identify cartridges and PlayStation/Sega CD discs offline with bundled No-Intro and [optional local disc data](docs/REFERENCE_DATA.md), review naming and duplicates, and verify the collection offline.
- **ROM lists:** Create reusable selections from a library or card, organize games by system, and choose artwork for each list.
- **Compare and transfer:** Compare a ROM list, the library, a folder or an SD card against another folder or card, and add the missing games with their required disc dependencies.
- **System folder recognition:** Match firmware folder aliases and remember your choices for unfamiliar folders.
- **Artwork:** Scrape with Libretro or ScreenScraper, import existing images, and upload stored artwork offline, including MinUI layouts.
- **BIOS management:** Identify local BIOS files by content hash and review additions for supported firmware layouts.
- **SD Cards:** Register cards with friendly names, device associations, firmware details, and notes that follow the card across drive letters. See connected and disconnected cards, storage, and default ROM lists in one place, then open a card in Explorer, eject it, or send it to Compare.
- **MinUI card setup:** Import your MinUI release, collections, images, map.txt files and boot logos once, then install MinUI on a Miyoo Mini Plus or Mini Flip card, choose which tools stay enabled, and set a boot logo and fast-forward shortcuts. Every step is previewed before it writes.
- **Card maintenance:** Preview and confirm removal of unlisted ROMs, then safely eject the card or reader.
- **Gamers and save backups:** Keep family members' game progress apart with local gamer profiles, and back up a card's saves and states into versioned, deduplicated per-gamer history after reviewing exactly what will be copied. Browse every gamer's history on the Saves page with version timelines, notes, pins and safe export, and restore a reviewed version to a compatible card after backing up what it replaces. Opt-in automatic backups run when a card is connected, and a retention policy keeps history in check. Backup scans are read-only. A confirmed restore writes to the selected card.
- **Appearance:** Choose five pixel-styled themes, top or side navigation, visible menu pages, and remembered window dimensions.

See the [feature reference](docs/FEATURES.md) for detailed workflows, supported BIOS placement rules, and current limitations.

## Run the Windows desktop app

**Recommended for the next release ? Windows x64 Setup.** The installer is in testing. It adds shortcuts and a Windows uninstall entry for your account. If Microsoft Edge WebView2 is missing, connect to the internet so Setup can install it automatically. Local library work runs offline. Keep your library outside the install folder. To migrate, close the portable app and install under the same Windows account. Leave **Delete app data** unchecked during uninstall to keep your settings and personal media.

**[Public Beta v1.3.0 portable ZIP, source, notices and checksums](https://github.com/AlecBytes/romnomicon/releases/tag/v1.3.0).** The portable app requires an existing [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/). Extract to a new folder and run `ROMnomicon.exe`. Verify your download against `SHA256SUMS.txt` first. Both formats are unsigned and Windows may show a warning.

The release uses generic system artwork. To rebuild that version, use the `SOURCE.zip` inside the Windows download. Building from a Git checkout uses the original console logos instead. The MinUI system images are generic in both.

### Build from a checkout

For a local Windows x64 build, install [the prerequisites](docs/DEVELOPMENT.md#prerequisites), including the WebView2 Runtime. From PowerShell, run these commands in order and stop if a command fails.

```powershell
git clone https://github.com/AlecBytes/romnomicon.git
Set-Location romnomicon
npm.cmd ci
npm.cmd --silent run release
.\target\x86_64-pc-windows-msvc\release\ROMnomicon.exe
```

The build runs locally. No API credentials or SD card are needed to open the app. See [development and testing](docs/DEVELOPMENT.md) for the full workflow.

## First collection

1. In **Setup**, create a collection in an empty folder or open an existing managed library. Add source folders, choose whether to include artwork, then scan, review, and approve the copies. You can also begin with an empty collection. Browse the result on **Library**.
2. In **ROM Lists**, create a list and select managed games by system.
3. In **SD Cards**, register the card and optionally pick its default list, then choose **Compare**, or select the list and SD card directly in **Compare**. Use **Refresh** after inserting a card and resolve any unfamiliar system folders.
4. Select **Compare**, inspect the results, and use **Upload ROMs** to add missing games to the card. Review destination choices when prompted. Source and destination can also be folders or other cards.
5. When card activity finishes, choose **Eject SD card** and wait for confirmation before removing it.

Comparison is read-only. Transfers verify copied bytes and preserve existing destination files. **Remove unlisted ROMs** is a separate, explicitly confirmed action that can permanently delete card-only games. ROMnomicon works with ROMs and BIOS files you supply.

## Documentation

- [Developer guide](docs/DEVELOPMENT.md): setup, development, tests, and release builds.
- [Feature reference](docs/FEATURES.md): current behavior and usage details for maintainers and agents.
- [Architecture](docs/ARCHITECTURE.md): Angular, Tauri, and Rust responsibilities.
- [Testing plan](docs/TESTING.md): automated coverage and manual validation.
- [Release notes](CHANGELOG.md): version history.

## License and credits

ROMnomicon's original application code is licensed under the [GNU General Public License v3](LICENSE). The [desktop artwork inventory](docs/DESKTOP_ARTWORK.md) identifies images whose redistribution rights are still under review. See [third-party notices](THIRD_PARTY_NOTICES.md) for separately licensed assets and data, [contributing](CONTRIBUTING.md) for contribution guidelines, and [security](SECURITY.md) for private vulnerability reports. Third-party assets retain their own notices, including [console logos](Imgs/logos/LICENSE.txt), [Silkscreen](src/theme-assets/Silkscreen-OFL.txt), and [NES.css](src/theme-assets/NES.css-MIT.txt). Theme colors use GrafxKid’s [Sweetie 16 palette](https://lospec.com/palette-list/sweetie-16).
