<p align="center">
  <img src="Imgs/branding/romnomicon-arcade.svg" width="210" alt="ROMnomicon Arcade logo">
</p>

<h1 align="center">ROMnomicon</h1>
<p align="center"><em>The Grimoire of Retro Gaming</em></p>

<p align="center">Organize your ROM library, curate game collections, manage SD cards, and preserve game saves across your retro gaming devices.</p>

<p align="center">
  <img src="https://img.shields.io/badge/Public_Beta-6c439c" alt="Public Beta">
  <img src="https://img.shields.io/badge/Windows-x64-1768ac" alt="Windows x64">
  <a href="LICENSE"><img src="https://img.shields.io/badge/Open_source-GPL--3.0-26734d" alt="Open source under GPL-3.0"></a>
</p>

<p align="center">
  <a href="https://www.alecbytes.com/romnomicon-demo"><img src="https://img.shields.io/badge/Try_the_Live_Demo-00796b?style=for-the-badge" alt="Try the Live Demo"></a>
  <a href="https://github.com/AlecBytes/romnomicon/releases"><img src="https://img.shields.io/badge/Download_Beta-39446b?style=for-the-badge" alt="Download Beta"></a>
</p>

## Try ROMnomicon in your browser

**[Open the live demo](https://www.alecbytes.com/romnomicon-demo)** without downloading or installing anything. Browse fictional games and original covers, build a ROM list, then compare it with a sample SD card to see which games are missing.

The demo uses the same Angular interface as the desktop app. It simulates file operations and leaves your files and cards untouched. Refresh to start over. Only menu visibility can carry over between visits, and **Reset demo** clears that too.

A desktop browser works best. On a phone, turn it sideways for a closer match to the desktop layout. The demo updates automatically when the latest push to `main` passes the deployment checks.

[Alternate demo link](https://alecbytes.github.io/romnomicon-demo/) · [Matching source](https://www.alecbytes.com/romnomicon-demo/SOURCE.zip) · [License notices](https://www.alecbytes.com/romnomicon-demo/NOTICES.txt) · [Sample data](docs/DEMO_DATA.md) · [Deployment](docs/DEPLOYMENT.md)

## Why ROMnomicon?

Keep one master library on your PC and choose what goes on each handheld. Make a short list of favorites for a travel device, share a larger collection with family, and keep each player's saves separate. ROMnomicon is free, open source and local-first. You can organize games, compare cards and back up saves offline.

## Key features

| Feature | What you can do |
| --- | --- |
| Managed ROM Library | Import copies, identify games offline, review duplicates and verify your collection. |
| ROM Lists | Save reusable selections by system and assign a favorite list to each card. |
| Compare & Transfer | Find missing games and copy them with their required disc files to a card or folder. |
| SD Card Management | Register cards by device and firmware, remember unfamiliar system folders and review removals. |
| Save Backups | Keep versioned backups for each gamer, enable automatic backups and review restores to compatible cards. |
| Artwork | Import images or search online with Libretro or ScreenScraper (credentials required for ScreenScraper), then copy stored artwork offline. |
| BIOS Management | Identify BIOS files by content and review additions for supported firmware layouts. |
| MinUI Tools | Preview installation and customize tools, boot logos and shortcuts on Miyoo Mini Plus or Mini Flip cards. |
| Personalization | Choose from five themes, move the navigation bar and show or hide menu pages. |
| Help Center | Search offline guides or select **?** for a walkthrough of the current page. |

**[Explore all features, supported layouts and limitations](docs/FEATURES.md)** · [Game identification data](docs/REFERENCE_DATA.md)

## Download and installation

**[Download the Windows x64 public beta](https://github.com/AlecBytes/romnomicon/releases)** as a portable ZIP. The Windows installer will be available in a future release. [Send feedback or report a bug](https://github.com/AlecBytes/romnomicon/issues/new).

1. Under **Assets** on the newest release, download the file ending in `-Windows-x64.zip` and its accompanying `SHA256SUMS.txt`.
2. Open PowerShell in the download folder and run the command below. Find the ZIP you just downloaded by its filename. Continue only if its hash matches the entry for that exact filename in `SHA256SUMS.txt`.

   ```powershell
   Get-FileHash .\ROMnomicon-v*-Windows-x64.zip -Algorithm SHA256 | Format-List Path, Hash
   ```

3. Make sure the [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) is installed. Extract the ZIP to a new folder and run `ROMnomicon.exe`. The beta is unsigned, so Windows may show an unknown publisher warning.

Keep your library outside the app folder. Before upgrading, back up your data and close ROMnomicon. Use the same Windows account to keep your settings and personal MinUI media. If you later switch to Setup, leave **Delete app data** unchecked when uninstalling to preserve them.

The Windows ZIP includes `SOURCE.zip` and license notices. The [release assets](https://github.com/AlecBytes/romnomicon/releases) also include the matching source and `NOTICES.txt`. Use that source to reproduce the release's generic system artwork. A [build from a Git checkout](docs/DEVELOPMENT.md#build-from-a-checkout) uses the original console logos. Both use generic MinUI defaults.

## Getting started

Supply your own ROMs, BIOS files and handheld firmware. Back up your SD card and saves before making changes.

1. In **Setup**, create a library in an empty folder or open an existing one. Add source folders, choose whether to include artwork, then scan and approve the copies. Browse the games in **Library**.
2. In **ROM Lists**, create a list and select games by system.
3. In **SD Cards**, select **Refresh** after inserting your card. Register it, optionally set a default list and open **Compare**.
4. Choose your list and card, resolve unfamiliar folders and select **Compare**. Review the results and destinations before choosing **Upload ROMs**.
5. Once activity finishes, choose **Eject SD card** and wait for confirmation before removing it.

**Comparison is read-only.** Uploads verify copies and preserve existing files. **Remove unlisted ROMs** requires separate confirmation and can permanently delete games that exist only on the card. A confirmed save restore backs up the save it replaces before writing to the card.

## Documentation

- [Feature reference](docs/FEATURES.md) and [release notes](CHANGELOG.md)
- [Developer guide](docs/DEVELOPMENT.md), [architecture](docs/ARCHITECTURE.md) and [testing plan](docs/TESTING.md)
- [Contributing](CONTRIBUTING.md) and [private security reports](SECURITY.md)

## License and credits

ROMnomicon's original application code is licensed under the [GNU General Public License v3](LICENSE). See the [third-party notices](THIRD_PARTY_NOTICES.md) for separately licensed assets and data and the [desktop artwork inventory](docs/DESKTOP_ARTWORK.md) for images whose redistribution rights are under review.

Third-party assets retain their own notices, including [console logos](Imgs/logos/LICENSE.txt), [Silkscreen](src/theme-assets/Silkscreen-OFL.txt) and [NES.css](src/theme-assets/NES.css-MIT.txt). Theme colors use GrafxKid's [Sweetie 16 palette](https://lospec.com/palette-list/sweetie-16).
