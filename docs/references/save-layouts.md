# Save layout reference

Research snapshot: 2026-12-01. Related issues: [#29](https://github.com/AlecBytes/romnomicon/issues/29) (this phase) and the epic [#27](https://github.com/AlecBytes/romnomicon/issues/27). The implemented rules live in [`core/src/save-rules.json`](../../core/src/save-rules.json) (catalog version `2026-12-01.1`). This page records the upstream evidence behind each rule, the limits of that evidence, and what remains unverified.

**No rule has been checked against a mounted card yet.** Every rule below is enabled from upstream source and documentation only. Each discovery result reports `cardVerified: false` and a warning to that effect until the owner confirms a layout on a real card (see [Pending owner verification](#pending-owner-verification)).

## Scope

- Discovery is read-only. It runs on a registered, connected card, uses the owner-confirmed firmware, version, slot and ROM folder from `card.json`, and never runs or changes the [firmware detection](firmware-detection.md) scan.
- It lists only allowlisted progress files: battery saves, RTC files, save states, state previews and MinUI's state disc notes. It never reads file contents.
- Folders are entered at most one level below a location (two for RetroArch content-and-core sorting). Whole `.userdata` or `Saves` trees are never walked recursively.
- Wi-Fi credentials, settings, configuration files, play-activity databases, achievements queues and ROMs are never listed. Folders named `wifi`, `.romnomicon`, `$RECYCLE.BIN` and `System Volume Information` are never entered, whatever a rule or mapping says.
- Links and reparse points are refused in every path component. Only a drive-letter path is accepted as the card root, so device namespaces (`\\.\`, `\\?\`) and network paths, and therefore raw partitions, are refused.
- Missing, unreadable or refused folders are reported per location. A layout with no readable save folder is `noSaveFolders` or `inaccessible`, never an empty success.

## Catalog format

`save-rules.json` has `schemaVersion` 1 and a `catalogVersion` that changes with every rule change. It holds:

- **Pattern sets**: a family (`save` or `state`), whether the firmware names files by the ROM's whole filename (`fileName`) or its stem (`stem`), file patterns and sources. A pattern starts with `{name}` and may contain one `{n}` slot number with an inclusive range; literal patterns may carry a fixed slot and an `auto` flag. Names are matched case-sensitively, as the firmwares write them.
- **Rules**: keyed by the existing `bios::Firmware` profile, with version prefixes of the verified release, optional `device` and `slot` constraints, a default ROM folder, optional profiles, locations (root, layout, pattern set, exclusions), known limits and sources.

A rule whose release prefixes match the card's `firmwareVersion` is `releaseVerified`. Otherwise the firmware's first rule still applies, with a warning naming the verified release. Layouts are `flat`, `perCore`, `perTag`, `perTagCore`, `perRomFolder`, and, from RetroArch settings only, `perContentDir` and `perContentDirCore`.

## OnionOS

| | |
| --- | --- |
| Upstream | [OnionUI/Onion](https://github.com/OnionUI/Onion) release `v4.3.1-1`: tag object `e351d0ee1ef21c5746ed6db42a0842df152ddd29`, commit `7dfc008b851398dcfe57819519efe5f958c77f65`. `main` was at `07505ea58c7bba698d6b9220ff43946a43cac76b` (4.4.0 beta) and was not used. |
| Release match | `firmwareVersion` starting with `v4.3.1` (the detector reads `.tmp_update/onionVersion/version.txt`, written as `v$(VERSION)`). |
| Battery saves | `Saves/<profile>/saves/<CORENAME>/<ROM stem>.srm`, with `<ROM stem>.rtc` grouped as a companion. |
| States | `Saves/<profile>/states/<CORENAME>/<ROM stem>.state` (slot 0), `.state1`–`.state999`, `.state.auto` (auto slot); `.png` thumbnails beside a state are companions. |
| Legacy | `RetroArch/.retroarch/saves/<CORENAME>/` (stock Miyoo and early Onion), reported as profile `legacy`. |
| Profiles | `CurrentProfile` is active. If `Saves/GuestProfile` exists the active profile is the main one; if `Saves/MainProfile` exists the guest is active. Both present is reported as unknown. Inactive `GuestProfile` and `MainProfile` are reported separately with subprofile `inactive`. Profiles are never combined. |
| Excluded | `saves/playActivity.db`, `saves/PlayActivityBackup/`, `saves/PICO-8/`, `states/Drastic/`, `config/`, `lists/`, `theme/`, and anything not matching a pattern. |

Evidence:

- [`static/configs/RetroArch/.retroarch/retroarch.cfg`](https://github.com/OnionUI/Onion/blob/v4.3.1-1/static/configs/RetroArch/.retroarch/retroarch.cfg) (blob `0d9245fc981875a1ca7ccdb656aa6f38a1e3fc21`): `savefile_directory = "/mnt/SDCARD/Saves/CurrentProfile/saves"`, `savestate_directory = "/mnt/SDCARD/Saves/CurrentProfile/states"`, `sort_savefiles_enable` and `sort_savestates_enable` `true`, by-content sorting and in-content-dir `false`, `savestate_auto_index = "true"`, `savestate_max_keep = "10"`, `savestate_thumbnail_enable = "false"`.
- [`Guest_Mode/launch.sh`](https://github.com/OnionUI/Onion/blob/v4.3.1-1/static/packages/App/Guest%20Mode/App/Guest_Mode/launch.sh) (blob `b6401b01ab22fbd46ccdd69858ac659198c02fc1`): swaps `CurrentProfile` with `GuestProfile` or `MainProfile` by renaming folders.
- [FAQ](https://github.com/OnionUI/Onion/blob/v4.3.1-1/website/docs/03-faq/index.mdx) (blob `c07f7e8074557344c379119988963d0fc9e93c7f`, published at [onionui.github.io/docs/faq#saves](https://onionui.github.io/docs/faq#saves)): saves in `Saves/CurrentProfile/saves/[CORENAME]`, states in `Saves/CurrentProfile/states/[CORENAME]`, legacy `RetroArch/.retroarch/saves/[CORENAME]`, play activity in `saves/playActivity.db` and `PlayActivityBackup/`.
- RetroArch naming, as below.

Limits: Drastic keeps both saves and states in `Saves/CurrentProfile/states/Drastic` ([`00017_drastic_migration.sh`](https://github.com/OnionUI/Onion/blob/v4.3.1-1/static/build/.tmp_update/script/migration/00017_drastic_migration.sh), blob `198c8d8611450ac7eb7b3c83dbf0680edbea308a`), but its file names were not verified, so it is excluded. PICO-8 and other standalone emulators are not discovered. A user can change Onion's `retroarch.cfg`; the rule assumes the shipped settings. RedOnion uses the OnionOS profile and is unverified.

## MinUI

| | |
| --- | --- |
| Upstream | [shauninman/MinUI](https://github.com/shauninman/MinUI) release `v20251127-1`, commit `dbf89435a5179788418ff3573042cf9c7e75d9e0`. |
| Release match | `firmwareVersion` starting with `MinUI-20251127-` (line 1 of `.system/version.txt`). |
| Battery saves | `Saves/<TAG>/<game.name>.sav`, with `<game.name>.rtc` as a companion. `<TAG>` is the terminal tag of the ROM folder, such as `GB` in `Game Boy (GB)`. |
| States | `.userdata/shared/<TAG>-<core>/<game.name>.st0`–`.st7` (menu slots), `.st8` (MiniUI default state) and `.st9` (auto-resume). |
| State companions | `.userdata/shared/.minui/<TAG>/<game.name>.<slot>.bmp` (preview) and `.<slot>.txt` (the disc a state was made on), slots 0–7. |
| Naming | `game.name` is the ROM file name with its extension (`Tetris.gb` gives `Tetris.gb.sav`). A disc in a folder with a same-named M3U uses the M3U file name (`Game.m3u.sav`). |
| Excluded | `.userdata/<platform>/` (per-platform `minarch.cfg` and game configs), `.minui/recent.txt`, `.minui/auto_resume.txt`, `.minui/<TAG>/<game.name>.txt` (last slot used), `enable-simple-mode`. |

Evidence:

- [`workspace/all/minarch/minarch.c`](https://github.com/shauninman/MinUI/blob/dbf89435a5179788418ff3573042cf9c7e75d9e0/workspace/all/minarch/minarch.c) (blob `071ee0bd7df1443ba983db5bab69f8418d249885`, the blob reviewed in #29): `sprintf(filename, "%s/%s.sav", core.saves_dir, game.name)`, `"%s/%s.rtc"`, `"%s/%s.st%i"`; `config_dir = USERDATA_PATH "/%s-%s"`, `states_dir = SHARED_USERDATA_PATH "/%s-%s"`, `saves_dir = SDCARD_PATH "/Saves/%s"` with tag and core name; `game.name` from the ROM path or the M3U path; `menu.minui_dir = SHARED_USERDATA_PATH "/.minui/%s"` with `%s/%s.%d.bmp` and `%s/%s.%d.txt`; `MENU_SLOT_COUNT 8`; "st8 is a default state in MiniUI".
- [`workspace/all/common/defines.h`](https://github.com/shauninman/MinUI/blob/dbf89435a5179788418ff3573042cf9c7e75d9e0/workspace/all/common/defines.h) (blob `f7bba1c58c87c2035e00f8400fb4d5cf78492465`): `USERDATA_PATH` is `.userdata/<PLATFORM>`, `SHARED_USERDATA_PATH` is `.userdata/shared`, `AUTO_RESUME_SLOT 9`.

Limits: the source comment says states were once kept in a platform folder (`.userdata/arm-480/GB-gambatte`); older releases are not discovered. Previews are kept per tag, so two cores with the same tag share preview files; a preview joins a state's group only when exactly one core has that state. NextUI and MyMinUI have no profile and are not covered.

## TortOS

| | |
| --- | --- |
| Upstream | [ericreinsmidt/TortOS](https://github.com/ericreinsmidt/TortOS) release `v2.3.0`: tag object `256a59f2c0763a75528969abf6c6b7d87db9fc3f`, commit `a6c9a2348f87eb28943a2ad3cb34ad75cf3f4cb2`. Battery saves are written by [Diatom](https://github.com/ericreinsmidt/diatom), read at `f006ccc73a0ecbdad903261da47ea21e65d4d72d`. |
| Release match | `firmwareVersion` starting with `2.3.` or `v2.3.` (`TortOS/VERSION`). |
| Battery saves | `Saves/<ROM stem>.srm`, flat. |
| States | `.userdata/shared/.tortos/<Roms folder>/<ROM file name>.1.state`–`.6.state` and `.auto.state`; a `.bmp` with the same name is the slot's preview. |
| Excluded | `.userdata/<device>/` (Wi-Fi networks and passwords in `wifi/`, `tortos.db`, `boot.env`, `pause.bmp`), `.tortos/library.db`, `.tortos/cheevos.cfg`, `.tortos/favorites.cfg`. |

Evidence:

- [`docs/guide.md`](https://github.com/ericreinsmidt/TortOS/blob/v2.3.0/docs/guide.md) (blob `507ac6d9f6ec842d5c846ad74a07e885a5cc07ca`, the blob reviewed in #29; unchanged at `v2.3.0`): battery saves in `Saves/`; settings, states and achievements in `.userdata/`; Wi-Fi networks and passwords in `.userdata/brick/wifi/` (`pixel2` on the Pixel 2).
- [`src/main.c`](https://github.com/ericreinsmidt/TortOS/blob/v2.3.0/src/main.c) (blob `a195e91d1e6759925f9dbc7b547f6c433ffb16ba`): `slot_state_path` and `slot_preview_path` build `%s/.tortos/%s/%s.%s.state` and `.bmp` from `P_SHARED`, the system's ROM folder and the ROM file name; `slot_name` returns `auto` or the slot number; `tortos.db` in `P_USERDATA`, `library.db` in `.tortos`.
- [`src/game_menu.h`](https://github.com/ericreinsmidt/TortOS/blob/v2.3.0/src/game_menu.h) (blob `9ef39546f63bc36cf20c867a3d8168d7d25816df`): `GM_SLOTS 6`.
- [`src/platform.h`](https://github.com/ericreinsmidt/TortOS/blob/v2.3.0/src/platform.h) (blob `cb0319a32bdfe496ad7fb268847cf09458e5b20c`): `P_SHARED` is `/mnt/SDCARD/.userdata/shared`.
- [`src/xfer.c`](https://github.com/ericreinsmidt/TortOS/blob/v2.3.0/src/xfer.c) (blob `2d35ad0ef7ae2444e9a646c6b0d26f86cb748deb`): `Saves/` is flat battery saves; Save States is `.userdata/shared/.tortos`, which also holds `cheevos.cfg` and `favorites.cfg`, "which are not save states".
- [`config/systems.cfg`](https://github.com/ericreinsmidt/TortOS/blob/v2.3.0/config/systems.cfg) (blob `08a678841ab5837e589bd22649ae94480da25bad`): "states are keyed on the FOLDER and .srm files sit flat in Saves/ named after the ROM".
- Diatom [`src/save.c`](https://github.com/ericreinsmidt/diatom/blob/f006ccc73a0ecbdad903261da47ea21e65d4d72d/src/save.c) (blob `c6db373155596cc84c948cf6d070408e6332b38e`): `snprintf(g_sram_path, …, "%s/%s.srm", save_dir, name)` with the ROM basename stripped of its extension; games without battery RAM write no file.

Limits: TortOS 1.x is unverified. The Diatom revision bundled with a release is not pinned in the TortOS repository (`mk/payload.sh` copies a prebuilt binary). Flat stem-named saves collide across systems (`Twin.gb` and `Twin.gbc` share `Twin.srm`), so such saves are reported as ambiguous. `cheevos.cfg` holds unsent achievement unlocks; it is excluded as achievements, not classified as progress.

## Generic RetroArch

| | |
| --- | --- |
| Upstream | [libretro/RetroArch](https://github.com/libretro/RetroArch) `v1.22.2`, commit `69a4f0ea1e8aaf442ae4858f2e7f2b31a1776576`. |
| Applies to | Cards with the `generic` firmware profile, only when the request names the card-relative `retroarch.cfg`. Without it the result is `needsConfiguration`. |
| Settings read | `savefile_directory`, `savestate_directory`, `sort_savefiles_enable`, `sort_savestates_enable`, `sort_savefiles_by_content_enable`, `sort_savestates_by_content_enable`, `savefiles_in_content_dir`, `savestates_in_content_dir`. Every other line is ignored and never stored or logged. The file is read up to 256 KiB. |
| Paths | An absolute value is used only when it starts with the explicitly given card mount prefix (such as `/mnt/SDCARD`); a `:` value only with an explicitly given card-relative RetroArch folder. Other values, `~` paths and Windows paths are reported as unresolved. |
| Layout | Content folder first, then core `library_name`, as each sort option is enabled: flat, per core, per content folder, or content then core. A missing sort option assumes the v1.22.2 default (by core `true`, by content `false`) and says so. |
| Files | `<ROM stem>.srm` and `.rtc`; states `.state`, `.state1`–`.state999`, `.state.auto`, with `.png` thumbnails. |

Evidence:

- [`runloop.c`](https://github.com/libretro/RetroArch/blob/v1.22.2/runloop.c) (blob `679517b280af602969d9bb7f72d0e91a061761ee`): the save and state folders append the content folder name for `sort_save*_by_content_enable`, then `library_name` for `sort_save*_enable`; an empty folder or `save*_in_content_dir` uses the content folder; save files are the content basename with `.srm`, states with `.state`; `runloop_get_savestate_path` appends the slot number above 0 and `.auto` below 0; slots wrap at 999.
- [`file_path_special.h`](https://github.com/libretro/RetroArch/blob/v1.22.2/file_path_special.h) (blob `c8a25f9b88f3bcdc88d3267dc1657a5ec8a74acb`): `.srm`, `.rtc`, `.state`, `.png`.
- [`tasks/task_screenshot.c`](https://github.com/libretro/RetroArch/blob/v1.22.2/tasks/task_screenshot.c) (blob `4c6457f9a954c1d102123a57500c3d5843e478b5`): a savestate thumbnail is the state path plus `.png`.
- [`config.def.h`](https://github.com/libretro/RetroArch/blob/v1.22.2/config.def.h) (blob `a2f36dab486cabf970330740592ba2289eb7d7d1`): `DEFAULT_SORT_SAVEFILES_ENABLE` and `DEFAULT_SORT_SAVESTATES_ENABLE` `true`; by-content and in-content-dir defaults `false`.
- [Libretro directory guide](https://docs.libretro.com/guides/change-directories/) for the user-facing settings.

Limits: saves stored beside the ROMs are not discovered. Netplay client saves in a `.netplay` subfolder and core-specific save formats other than `.srm` (for example memory cards written by some PlayStation cores) are not covered. Core-level overrides and per-game configuration files are not read.

## Unsupported firmware

Allium, Adam and ports such as miyoo64 have no rule; discovery reports `unsupported`. NextUI, MyMinUI, RedOnion and other forks are only covered through the profile the owner confirms on the card, with the release warning above. Custom folders remain available for all of them.

## Custom folders

A request may add up to 32 card-root-relative folders, each with an ID, a type (`save` or `state`), a layout (not the content-folder layouts), a catalog pattern set of the same family, an optional canonical system and core, and up to 64 excluded names. A mapping is rejected when its path is unsafe (traversal, absolute, drive or backslash paths, reserved names), deeper than eight folders, contains a denied folder, overlaps the card's ROM folder or another custom folder, or repeats a rule location exactly. A mapping's system narrows ROM matching. Mappings are part of the request only; persisting them belongs to a later phase.

## ROM matching

Each file is matched against the launch entries of the card's own ROM folder, read with the shared inventory walker (which skips save and state folders and refuses links):

| Firmware naming | Narrowed by | Method |
| --- | --- | --- |
| Whole filename (MinUI, TortOS states) | ROM folder tag (MinUI) or ROM folder name (TortOS) | `fileName`, or `componentFileName` for a disc of a multi-disc entry |
| Stem (RetroArch, Onion, TortOS saves) | Content folder, or a custom mapping's system | `stem`, or `componentStem` |

- One candidate is `matched`; several are `ambiguous` with every candidate listed; none is `unmatched`. Ambiguous and unmatched saves stay in the result so they can be associated manually later. A card without ROMs (or without a ROM folder) leaves every save unmatched.
- With `verifyRoms`, a single candidate that is a cartridge ROM (see `fingerprint::lookup_format`) is hashed and looked up in the bundled reference data, with the headerless NES fallback. A unique strong match sets `identity` (system, reference name, SHA-1, provider and snapshot). Disc images are not hashed.
- Confidence: `high` for a full-filename match with a verified identity; `medium` for a full-filename match, or a stem match with a verified identity; `low` for a stem match; `none` otherwise.
- Exact ROM revisions stay distinct because names and hashes differ. Filenames never identify a game across devices: only `identity` may be used for that.

## Pending owner verification

These are not claimed as supported until checked on real cards:

- Mount an OnionOS v4.3.1 card after playing a battery-save game and making states in slots 0, 1 and auto, and once with Guest Mode toggled. Confirm the folders, core folder names, state numbering and the `CurrentProfile`/`GuestProfile`/`MainProfile` swap.
- Mount a MinUI v20251127-1 card after saving, making states in a few slots and letting auto-resume save. Confirm `Saves/<TAG>`, `.userdata/shared/<TAG>-<core>`, the `.minui/<TAG>` previews, and an M3U game's names.
- Mount a TortOS 2.3 card after a battery save and states in slots 1, 2 and auto. Confirm flat `Saves/`, the `.tortos/<ROM folder>` states and previews, and the installed `TortOS/VERSION` format.
- For a generic RetroArch card, confirm the `retroarch.cfg` location, mount prefix and folder settings.
- Record the results here, update `cardVerified` in the catalog, and bump `catalogVersion`.
