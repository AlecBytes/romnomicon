# ROMnomicon — MCP and upstream references

Reviewed: 2026-11-30. Proposed developer reference, not an implementation commitment.

ROMnomicon is a local-first Angular + Tauri + Rust application for identifying, curating and transferring ROMs, artwork and BIOS files, managing handheld SD cards, and eventually backing up saves.

## MCP servers for coding agents

| Priority | Server | Purpose / setup reference |
|---|---|---|
| P0 | [Angular CLI MCP](https://angular.dev/ai/mcp) | Angular workspace inspection, official guidance, build/test targets. Run the project's compatible CLI (`npx ng mcp` if supported). |
| P0 | [Context7](https://github.com/upstash/context7) | Version-specific documentation lookup for dependencies. [Client setup](https://context7.com/docs/resources/all-clients). Remote endpoint: `https://mcp.context7.com/mcp`. |
| P0 | [GitHub MCP](https://github.com/github/github-mcp-server) | Read upstream source, issues, PRs; scoped ROMnomicon workflow actions as authorized. [Configuration](https://github.com/github/github-mcp-server/blob/main/docs/server-configuration.md). |
| P1 | [Playwright MCP](https://github.com/microsoft/playwright-mcp) | Browser tests of Angular frontend, navigation, settings and themes. Native Tauri functionality needs separate tests. |
| P1 | [Tauri MCP](https://github.com/hypothesi/mcp-server-tauri) | Community Tauri v2 app bridge for screenshots, DOM, IPC and console diagnostics. Review and pin dependencies; enable only in development builds. |
| P2 | [Hasheous](https://github.com/gaseous-project/hasheous) | Domain-specific MCP for hash and game metadata lookups. See upstream MCP documentation for endpoint and tools. |
| P2 | [Playmatch](https://github.com/RetroRealm/playmatch) | Rust-based identification and metadata service with MCP; optional cross-check for known test hashes. Public instance documented upstream. |
| P2 | [oxyROMon](https://github.com/alucryd/oxyromon) | Rust ROM organizer exposes local MCP with read-only mode. Use a separate disposable library; install a build with the MCP feature. `oxyromon mcp --read-only`. |

Setup: [Codex MCP](https://learn.chatgpt.com/docs/extend/mcp), [Claude Code MCP](https://code.claude.com/docs/en/mcp). Keep secrets outside source control. Pin reviewed versions in shared config. Verify the project's actual Angular and Tauri versions before setup. Avoid adding generic filesystem, shell, database or memory MCP servers if the agent's existing tools already cover those tasks.

## Upstream implementation references

| Priority | Repository | Consult for |
|---|---|---|
| P0 | [Igir](https://github.com/emmercm/igir) ([docs](https://igir.io/)) | DAT parsing, archive handling, sorting, firmware destination tokens, filtering and ROM reports. |
| P0 | [oxyROMon](https://github.com/alucryd/oxyromon) | Rust-specific ROM identification, DAT ingestion, validation, archive formats and library auditing. |
| P0 | [RetroTool](https://github.com/dgateles/retrotool) | Tauri 2/Rust backend for ScreenScraper, hashing, frontend detection, media naming, resumable scraping and gamelist export. Different frontend framework. |
| P0 | [ROMulus](https://github.com/Sphexi/ROMulus) | Local-first desktop workflows, per-ROM identity, destination profiles and device synchronization. |
| P0 | [RomM](https://github.com/rommapp/romm) ([docs](https://github.com/rommapp/docs)) | Metadata providers, library scanning, artwork, collections, device clients and save management. Server-oriented; do not adopt its architecture wholesale. |
| P1 | [Skyscraper](https://github.com/muldjord/skyscraper) ([fork docs](https://gemba.github.io/skyscraper/)) | Scraper provider abstraction, resource caching, media export and filename/hash lookups. |
| P1 | [Hasheous](https://github.com/gaseous-project/hasheous) | Hash-to-game identity resolution, DAT ingestion, external metadata matching. |
| P1 | [Playmatch](https://github.com/RetroRealm/playmatch) | Rust metadata-provider architecture and identification cascade. |
| P1 | [RetroAchievements rcheevos](https://github.com/RetroAchievements/rcheevos) | Platform-specific achievement hashing. Do not treat achievement hashes as interchangeable with full-file DAT checksums. |

## Authoritative data and format references

| Resource | Consult for |
|---|---|
| [Libretro database](https://github.com/libretro/libretro-database) | DATs, platform naming and metadata, identification. |
| [Libretro core info](https://github.com/libretro/libretro-core-info) | Core extensions and firmware metadata including expected BIOS names; validate requirements per firmware/core. |
| [Libretro thumbnails](https://github.com/libretro-thumbnails/libretro-thumbnails) | Artwork organization, canonical filename conventions; check individual image rights. |
| [Libretro documentation](https://github.com/libretro/docs) | BIOS requirements, RetroArch playlists, saves and core-specific behavior. |
| [No-Intro DAT-o-MATIC](https://datomatic.no-intro.org/) ([guide](https://wiki.no-intro.org/index.php?title=DAT-o-MATIC_Guide)) | User-imported cartridge/digital preservation DATs. |
| [Redump](http://redump.org/) | Optical disc identification and DAT conventions. |
| [ScreenScraper](https://www.screenscraper.fr/) | API credentials, quota, platform IDs, metadata and artwork; follow provider terms. |
| [RetroAchievements API](https://api-docs.retroachievements.org/) | Optional achievement compatibility and metadata. |

## Firmware and SD card layout references

Start with the firmware actually used by the project owner. Record the firmware release and evidence when adding or changing a device profile. Do not assume that different versions or forks have the same folder layout.

| Repository | Consult for |
|---|---|
| [MinUI](https://github.com/shauninman/MinUI) | ROM folder tags, map.txt, collections, artwork and save paths. |
| [Onion](https://github.com/OnionUI/Onion) | ROM and BIOS folder mappings, image naming, emulator configurations, saves. |
| [TortOS](https://github.com/ericreinsmidt/TortOS) | GKD Pixel 2 and TrimUI Brick conventions, media, saves and artwork. |
| [NextUI](https://github.com/LoveRetro/NextUI) ([docs](https://nextui.loveretro.games/docs/)) | MinUI-derived formats and device-specific differences. |
| [ROCKNIX](https://github.com/ROCKNIX/distribution) | Future device profile research. |
| [miyoo64](https://github.com/mr-finster/miyoo64) | Optional N64 port-specific layout, distinct from native firmware support. |

## Stack references

- [Angular](https://github.com/angular/angular) and [official docs](https://angular.dev/)
- [Tauri](https://github.com/tauri-apps/tauri) and [Tauri v2 docs](https://v2.tauri.app/)
- [Official Tauri plugins](https://github.com/tauri-apps/plugins-workspace)
- [Rust standard library](https://doc.rust-lang.org/std/) and [crate documentation](https://docs.rs/)
- [Rust Analyzer](https://github.com/rust-lang/rust-analyzer) — prefer the local language server or existing IDE integration over an unverified Rust MCP.

## Agent operating rules

1. Read ROMnomicon's own code, feature requirements and tests first. Consult only upstream references applicable to the current task.
2. Use official upstream docs for supported APIs. Resolve versions against package.json, Cargo.toml and lockfiles. When behavior is undocumented, inspect upstream source and tests and record relevant commit/tag and paths in the PR.
3. Use external implementations for understanding and comparison, not blind copying. Check source-code license, dependencies, data and artwork terms before reuse; public visibility is not permission to redistribute. Do not vendor DATs, ROMs, BIOS, assets or external code without appropriate authorization.
4. Do not send personal filenames, file contents, credentials or local paths to external MCP services. Use synthetic data or explicitly approved test hashes for remote lookup; provider results are not definitive proof of identity.
5. Test all import, copy, sync, deletion and backup operations on temporary directories or disposable media fixtures; never target the real master library or a connected production SD card during agent testing. Keep the native bridge disabled in release builds and restrict it to local development.
6. Use deterministic tests (Rust unit/integration and Angular tests) as the baseline; browser and native UI MCP are supplementary. Check transfer plans, collisions, cancellation, partial failures, and preservation of originals.
7. Keep reference links in this file instead of cloning every upstream repository into the app. Use selective shallow clones outside the tracked project when deeper inspection is needed.

Suggested location: `docs/references/UPSTREAM-REFERENCES.md` (or merge into existing references), with MCP setup split into `docs/development/MCP-SERVERS.md` if desired. Link from `AGENTS.md`; have Claude Code reference the same rules via `CLAUDE.md` if used. No MCP server has been installed or tested by this review; actual current ROMnomicon dependencies and existing docs were not audited.
