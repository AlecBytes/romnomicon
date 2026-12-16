# Developer guide

See [desktop release checks](DISTRIBUTION.md) for clean builds, Python requirements, licensing and source archives. Demo distribution builds require a clean Git checkout.

ROMnomicon is an Angular and Rust/Tauri desktop app. Run the commands below from the project root.

For app behavior, read the [feature reference](FEATURES.md). See the [architecture](ARCHITECTURE.md) for subsystem responsibilities and the [testing plan](TESTING.md) for detailed validation scenarios.

## Project layout

- `src/`: Angular presentation, styles, and bundled theme assets.
- `src/backend/`: the typed backend contracts the UI injects, plus the Tauri adapters (`tauri-*.ts`), the only frontend files allowed to import Tauri ([boundary](ARCHITECTURE.md#frontend-backend-boundary)).
- `src/demo/`: the browser-only demo backend, its JSON seed data and its unit tests ([web demo data](DEMO_DATA.md)).
- `tools/demo-seed/`: generators for the fictional demo catalogue and generic system pictograms.
- `src-tauri/`: desktop integration, native dialogs, persistence, and artwork provider clients. `main.rs` only sets up the app and registers commands; commands live by subsystem in `settings.rs` (settings, shared `State`, appearance and window), `cards.rs`, `transfer.rs` (copy previews, copies and unlisted ROM removal), `lists.rs`, `mappings.rs`, `bios_commands.rs`, `managed.rs`, `compare.rs`, `gamers.rs` and the `saves*.rs` modules. Shared helpers: `blocking` in `main.rs` runs a command body off the window thread, `jobs.rs` holds the self-clearing single-job slot used for cancellable jobs, `fsutil.rs` writes settings files atomically, and `shell.rs` opens folders and links.
- Shared frontend helpers: `src/ui-shared.ts` (error text, decimal byte sizes, path names, system labels), `src/cards-shared.ts` (card types and labels), `src/saves-shared.ts` (save labels) and `src/library-shared.ts`. Use these instead of local copies.
- `core/`: Rust inventory, comparison, transfer guards, BIOS policy, and bundled reference catalogs.
- `tools/reference-builder/`: developer utility that regenerates the bundled cartridge reference database from No-Intro DATs. Redump DATs are optional local inputs ([reference data](REFERENCE_DATA.md)).
- `reference/`: system mapping, generated reference database, build report and notice.
- `scripts/build-release.cjs`: Windows x64 release build and executable verification.
- `docs/`: current feature reference, architecture, testing, and supporting specifications.

Some internal package names, output paths, and the application data identifier still use `rom-curator`; the desktop app and executable are named ROMnomicon.

The Rust sources are hand-formatted, not rustfmt-formatted. Do not run `cargo fmt` over a crate: it rewrites dozens of unrelated files. Match the surrounding style instead.

## Prerequisites

- Git, Node.js 22.12 or newer in the 22.x series, and npm

- Python 3.11+ for demo packaging, browser tests and distribution checks
- Rust with the MSVC toolchain and the target you want to build
- Visual Studio C++ Build Tools
- WebView2 Runtime

For the Windows x64 build, the Rust target is `x86_64-pc-windows-msvc`.

## Build from a checkout

For a local Windows x64 build, install [the prerequisites](#prerequisites), including the WebView2 Runtime. From PowerShell, run these commands in order and stop if a command fails.

```powershell
git clone https://github.com/AlecBytes/romnomicon.git
Set-Location romnomicon
npm.cmd ci
npm.cmd --silent run release
.\target\x86_64-pc-windows-msvc\release\ROMnomicon.exe
```

The build runs locally. No API credentials or SD card are needed to open the app.

## Install and validate

The lockfile works with `npm ci` on npm 10.9.2. For lockfile maintenance use npm 11 if npm 10 fails with `edgesOut`. The four `overrides` in `package.json` pin patched development dependencies beyond the ranges used by Angular 21 tooling. Recheck them when upgrading Angular. Review the production package graph and run both builds, unit tests and browser tests before updating the license inventory. Only pinned media, license and notice inputs require a web manifest update.

Install the JavaScript dependencies from the lockfile:

```powershell
npm.cmd ci
```

Build the frontend before running the desktop tests so Tauri has the browser assets available.

```powershell
npm.cmd run build
cargo test --workspace --locked
npm.cmd run check:native-boundary
npm.cmd run check:contract
npm.cmd test
npm.cmd run test:e2e   # builds the demo and runs the Playwright browser tests
```

Run `npx.cmd playwright install chromium` once before the first browser test run. CI runs the same checks; see [automated checks](TESTING.md#automated-checks-and-web-demo-parity).

### Web demo

The browser demo uses the same Angular UI with the in-memory demo backend ([web demo data](DEMO_DATA.md)):

```powershell
npm.cmd run start:demo   # dev server at http://localhost:4300/romnomicon/
npm.cmd run build:demo   # static site in dist/romnomicon-demo/browser/
```

Every push to `main` updates the demo after its checks pass; see [deployment](DEPLOYMENT.md) for the checks and recovery. The `demo` configuration in `angular.json` replaces `src/backend/providers.ts` with `src/demo/demo-providers.ts` and sets the base href to `/romnomicon/`. For another path, pass `-- --base-href /other/` (keep the trailing slash). The site has no routes, so refreshing never needs server rewrites. The output contains only static files: the bundle with the seed, original demo system pictograms, fonts and licenses. Demo covers are served locally. The desktop `npm.cmd run build` never includes demo code.

`npm.cmd test` runs the Vitest unit tests (currently the web demo backend in `src/demo/`). To regenerate the demo's library seed from fictional data, see [web demo data](DEMO_DATA.md#regenerate-the-library).

The managed index uses bundled SQLite through `rusqlite`. Run `cargo test -p rom-curator-core managed::tests --locked` for the synthetic import and recovery fixtures. Use a fresh dedicated directory for manual testing.

## Run during development

Start the full desktop app with the Angular development server and Tauri:

```powershell
npm.cmd run tauri -- dev
```

To run only the frontend in a browser:

```powershell
npm.cmd start
```

The browser preview does not provide the native desktop APIs. Use the full Tauri app to validate file dialogs, Windows integration, and card operations.

### Configure ScreenScraper

Copy [`.env.example`](../.env.example) to `.env` and fill in `SCREENSCRAPER_DEV_ID` and `SCREENSCRAPER_DEV_PASSWORD` with developer credentials approved for ROMnomicon. Put the file in the repository root for `tauri dev`, or next to `ROMnomicon.exe` for a release. The backend reads it at runtime. Keep it private and separate from distributable files. Values are literal, and comments occupy their own lines.

An optional personal ScreenScraper login can be saved in **Settings → Artwork Scraper → ScreenScraper account**. Without a complete app credential pair, ScreenScraper is unavailable and Libretro remains available for the artwork types it supports.

## Build a Windows x64 release

For distribution, install Python 3.11+, cargo-deny 0.22.3 and 7-Zip 26.06 (with `7z.exe` on PATH). Run `npm.cmd run package:windows` from a clean, reviewed revision. Follow the [release checklist](DISTRIBUTION.md). The packager invokes the local build below in filtered staging, then runs Tauri bundle there with binary patching disabled. Keep automatic bundling off in the checkout. Packaging downloads build tools and needs network access.

This command builds a local executable for testing. It does not publish a release or assemble a distributable ZIP. See the [desktop checklist](DISTRIBUTION.md#desktop-release-checklist) before distributing binaries.

```powershell
npm.cmd --silent run release
```

Run this command when the owner needs a Windows executable to see or test application changes. Skip it for documentation-only changes. The script runs the Angular production build and the locked Tauri build for Windows x64, then checks that the executable exists and is nonempty. On success it reports **Rebuilt** or **Already current**. Share the reported executable path with the owner. On failure, the script prints a short excerpt and the full log path under `target/`.

Run the executable with the following command.

```powershell
.\target\x86_64-pc-windows-msvc\release\ROMnomicon.exe
```

The release command produces a standalone executable. For a different target, install the corresponding Rust toolchain and use `npm.cmd run tauri -- build --no-bundle --target <target> --features custom-protocol -- --locked`.

To check which Rust targets are installed:

```powershell
rustup target list --installed
```

## Build outputs

- Angular frontend: `dist/rom-curator/browser/`
- Windows x64 release executable: `target/x86_64-pc-windows-msvc/release/ROMnomicon.exe`

Build outputs are generated locally and should not be committed. See [the testing guide](TESTING.md) for additional manual and media-based checks.

## Validation boundaries

Use synthetic fixtures for automated write-path tests. A passing frontend build or Windows release build does not establish that an operation works on physical media. Follow the testing plan for checks on disposable cards; preserve the owner's library and existing card contents.
