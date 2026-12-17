# Architecture

Use the [documentation index](README.md) to find the current implementation notes, feature behavior and accepted decisions for a subsystem.

## Tech stack

Windows desktop application using Angular 21 and TypeScript, Tauri 2, Rust (edition 2021), and bundled SQLite through `rusqlite`. Native Windows APIs handle storage identity, safe removal, HTTP transport, and credentials. Presentation uses bundled Silkscreen, NES.css-derived controls, and Sweetie 16 theme roles.

Dependency versions are maintained in [package.json](../package.json), the [core manifest](../core/Cargo.toml), the [desktop manifest](../src-tauri/Cargo.toml), and their lockfiles. The [workspace manifest](../Cargo.toml) also includes the reference-builder utility.

## Subsystem boundaries

Angular provides **Setup**, **MinUI**, **Library**, **ROM Lists**, **SD Cards**, **Saves**, **Compare**, **Art**, **BIOS**, **Settings** and **Help**. SD Cards (`src/sd-cards.ts`) owns card registration, details, identity conflicts, Explorer, eject and the Compare handoff; it shares card types and helpers with Compare through `src/cards-shared.ts`. Setup (`src/library.ts`) owns library location and the reviewed import flow; Library (`src/library-browser.ts`) browses managed records and runs index maintenance; both share types, status labels and the progress component in `src/library-shared.ts`. Folder pickers and window access go through `NativePlatform`; Tauri handles list/settings storage. Rust handles inventory, comparison and additive copies.

### Frontend backend boundary

[Typed commands, native contracts and web demo parity](architecture/frontend-backend-boundary.md#frontend-backend-boundary).

## Persistence

Portable library and Saves data, plus local settings and snapshots. [Persistence](architecture/persistence.md#persistence).

## Library and import flow

Source discovery, reviewed import and publication. [Library and import flow](architecture/library-import.md#library-and-import-flow).

## Card operations

Card detection, registry, firmware, folder resolution and eject. [Card operations](architecture/card-operations.md#card-operations).

See also [Compare sessions and transfers](architecture/compare.md) and [save operations](architecture/saves.md).

## Presentation and appearance

Themes, window sizing, thumbnails and Library artwork slots. [Presentation and appearance](architecture/appearance.md#presentation-and-appearance).

## Artwork

Storage, providers, credentials, imports and card transfers. [Artwork](architecture/artwork.md#artwork).

## BIOS

Catalog, placement and reviewed proposals. [BIOS](architecture/bios.md#bios).

## MinUI card setup

Bundled assets, app-owned kits and guarded card operations. [MinUI card setup](architecture/minui.md#minui-card-setup).
