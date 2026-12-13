# Third-party notices

ROMnomicon's original application code is offered under [GNU GPL version 3](LICENSE). Third-party software, data, artwork, fonts and trademarks retain their own rights and terms. This inventory is preliminary; it is not a completed release notice bundle. See [publication readiness](docs/PUBLICATION_READINESS.md) for unresolved items.

## Software and fonts

| Component | License / source | Notice |
| --- | --- | --- |
| Angular, TypeScript, RxJS, Tauri and their dependencies | See the locked packages and upstream license texts | See [inventory](notices/inventory.json), [full texts](notices/dependencies.txt) and [review scope](docs/DISTRIBUTION.md). |
| WebView2 static loader (Windows x64) | [Microsoft SDK 1.0.3800.47](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47) | [License](notices/native/WebView2-1.0.3800.47/LICENSE.txt) and [third-party notices](notices/native/WebView2-1.0.3800.47/NOTICE.txt). The browser runtime is installed separately. |
| SQLite | [Public domain](https://sqlite.org/copyright.html) | SQLite itself is public domain; Rust wrapper and other libraries have separate terms. |
| Silkscreen | SIL OFL 1.1 | [Full notice](src/theme-assets/Silkscreen-OFL.txt); retain with each distribution. |
| NES.css-derived controls | MIT | [Full notice](src/theme-assets/NES.css-MIT.txt); retain with each distribution. |
| Sweetie 16 palette | [GrafxKid / Lospec](https://lospec.com/palette-list/sweetie-16) | Credit the palette creator; do not assume a license for unrelated artwork. |

## Reference metadata

- No-Intro: [Data Usage License](https://datomatic.no-intro.org/terms.html), last updated 2026-09-11. Permits reuse and redistribution of data within the rights controlled by the provider, including commercial uses, subject to dataset-specific terms. Retain provenance voluntarily.
- Redump is local only. See [reference notice](reference/NOTICE.md) and [build report](reference/BUILD_REPORT.md) for bundled No-Intro metadata.
- Reference data contains metadata and checksums, not game binaries. It is not automatically relicensed under GPL.

## Artwork, firmware and services

- Desktop logos tracked in this public repository come from [PRO100BYTE console-logos](https://github.com/PRO100BYTE/console-logos), a mirror of [Dan Patrick's v2.1 set](https://forums.launchbox-app.com/files/file/3402-v2-platform-logos-professionally-redrawn-official-versions-new-bigbox-defaults/). The artist permits outside use and prohibits sale of the logos. These conditions do not apply to ROMnomicon code. The demo and isolated Windows candidate use original GPL pictograms. Retain the [MIT notice](https://github.com/PRO100BYTE/console-logos/blob/1de47931607ddf83cbc982d776b68e6cc3864ad7/LICENSE) with the original logos. Upstream identifies the logos as property of their respective rights holders.
- MinUI system PNGs retain their original rights. The isolated candidate omits the original MinUI PNGs. Redistribution clearance is pending. See the [file-by-file inventory](docs/DESKTOP_ARTWORK.md).
- The menu tiles, sample maps, generic demo pictograms and fictional demo covers are original GPL-3.0-only assets. [Generation and provenance](core/minui-defaults/README.md). Console names are descriptive.
- [MinUI](https://github.com/shauninman/MinUI) firmware and owner customizations are external inputs.
- Libretro thumbnails and ScreenScraper: external metadata/artwork services; no blanket grant of publisher artwork rights is asserted. The demo uses neither service. The [ScreenScraper API terms](https://www.screenscraper.fr/webapi2.php) describe free distribution and prior authorization for other cases. Developers must contact the provider for access. ROMnomicon requires local developer credentials to enable this provider. No shared client authorization has been established. Never distribute .env or account data.
- Game/system names and logos remain the property of their respective rights holders; no affiliation or endorsement is implied.

## Distribution

The public demo links to [matching source](https://www.alecbytes.com/romnomicon-demo/SOURCE.zip) and [license texts](https://www.alecbytes.com/romnomicon-demo/NOTICES.txt). Desktop candidates include separate notices and source. Complete the [desktop checks](docs/DISTRIBUTION.md#desktop-release-checklist) before offering binaries.

For unmodified MPL-2.0 components, retrieve the exact source at https://crates.io/crates/NAME/VERSION/download using cssparser 0.37.0, cssparser-macros 0.7.1, dtoa-short 0.3.5, option-ext 0.2.0 and selectors 0.38.0. The notice bundle retains the MPL terms.
