# Developer guide

ROMnomicon is an Angular and Rust/Tauri desktop app. Run the commands below from the project root.

## Prerequisites

- Node.js 22 and npm
- Rust with the MSVC toolchain and the target you want to build
- Visual Studio C++ Build Tools
- WebView2 Runtime

For the Windows x64 build, the Rust target is `x86_64-pc-windows-msvc`.

## Install and validate

Install the JavaScript dependencies from the lockfile:

```powershell
npm.cmd ci
```

Run the Rust tests and build the frontend:

```powershell
cargo test --workspace --locked
npm.cmd run build
```

## Run during development

Start the full desktop app with the Angular development server and Tauri:

```powershell
npm.cmd run tauri -- dev
```

To run only the frontend in a browser:

```powershell
npm.cmd start
```

## Build a Windows x64 release

Build the Tauri app for the Windows x64 MSVC target:

```powershell
npm.cmd run release
```

The command runs the Angular production build and checks the Windows executable. It reports whether the executable was rebuilt or already current. Use `npm.cmd --silent run release` to show only the script’s result. A failed build prints a short excerpt and the full log path under `target/`.

Run the executable with the following command.

```text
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
