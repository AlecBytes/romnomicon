# Firmware detection reference

Research snapshot: 2026-11-30. Related feature: [#5](https://github.com/AlecBytes/romnomicon/issues/5). Implemented rules are listed under [Implementation status](#implementation-status); everything else here remains research.

## Scope

Detect the SD-resident firmware or frontend family, not necessarily the device's internal boot firmware. Only inspect the selected mounted card when the user requests Scan Card at registration. No automatic scans, registered-card rescans, scan history, raw partitions, or firmware installation. Manual entry remains available.

## Existing implementations

- [RetroBIOS platform detection](https://abdess.github.io/retrobios/wiki/installer/#platform-detection): most relevant reference for desktop-side mounted-card fingerprints, conflicts, forks and BIOS locations. Its [installer source](https://github.com/Abdess/retrobios/blob/main/install.py) is useful for investigating implementation details. Do not run its installer or import its BIOS collection.
- [PortMaster device_info.txt](https://github.com/PortsMaster/PortMaster-GUI/blob/main/PortMaster/device_info.txt) and [Device-Info](https://github.com/PortsMaster/Device-Info): useful for distinguishing OS identities and boards. These operate on the running handheld; paths under /etc, /sys and /opt are not automatically accessible on a desktop-mounted SD card.
- [Handhelds Wiki firmware index](https://handhelds.wiki/Custom_Firmware): discovery of firmware projects and supported devices, not authoritative proof of a detection marker.

Use these as research inputs, not runtime dependencies. Review licenses before reusing code; record exact upstream release/tag or commit and evidence for every implemented rule.

## Initial firmware targets

| Firmware | Evidence to investigate (relative to mounted card root) | Upstream sources |
| --- | --- | --- |
| OnionOS | .tmp_update/onionVersion/version.txt; verify version format and distinguish Onion-derived forks | [Installation](https://onionui.github.io/docs/installation), [source](https://github.com/OnionUI/Onion), [releases](https://github.com/OnionUI/Onion/releases) |
| MinUI | .system/version.txt, first line beginning MinUI-; .system/res is family-level corroboration only | [source](https://github.com/shauninman/MinUI), [base README](https://github.com/shauninman/MinUI/blob/main/skeleton/BASE/README.txt), [releases](https://github.com/shauninman/MinUI/releases) |
| TortOS | Investigate installer/build output and actual mounted card for a distinctive marker; Saves/ and .userdata/ are supporting clues, not unique. Volume labels are mutable. | [source](https://github.com/ericreinsmidt/TortOS), [guide](https://github.com/ericreinsmidt/TortOS/blob/main/docs/guide.md), [installer](https://github.com/ericreinsmidt/TortOS-Installer), [building](https://github.com/ericreinsmidt/TortOS/blob/main/docs/building.md) |
| RedOnion | Compare its release package with Onion; do not classify a shared Onion marker as definitive. Fork-specific version marker still needs verification. | [fork source](https://github.com/Amiga500/Onion), [releases](https://github.com/Amiga500/Onion/releases) |

The Onion and MinUI markers above are documented by RetroBIOS, but release fixtures and collision checks are still required. TortOS and RedOnion are investigation targets, not yet verified fingerprints. TortOS 1.x and 2.x may require different rules; inspect both relevant release layouts.

## Additional candidates (future coverage)

RetroBIOS documents these mounted-card indicators. Treat them as candidates until independently verified. Do not expand issue #5 into exhaustive support.

| Family | Candidate marker | Caveat |
| --- | --- | --- |
| NextUI / MyMinUI | .system/version.txt with product-specific first line | Same family structure as MinUI |
| Allium | .allium/ | Verify distinctive contents |
| muOS | MUOS/ | Verify additional identifying evidence |
| spruceOS | spruce/ | Verify release layouts |
| CrossMix-OS | System/usr/trimui/crossmix-version.txt | Verify version format |
| Koriki | Koriki/version.txt | Verify version format |
| KNULLI | system/configs/emulationstation/about.info | Prefer explicit product identifier over editable hostname |
| ROCKNIX | OS identity file on system partition, if mounted and readable | Do not depend on default root password or read credential values |
| ArkOS / AmberELEC / Batocera | OS identity or product-specific configuration where accessible | ROM-only cards and shared data layouts may be ambiguous |
| plorpOS | Compare upstream release layout with TortOS and other related projects | [releases](https://github.com/thwonp/plorpOS/releases); folder names alone may mislead |

## Rule design

Reuse existing firmware profile identifiers and mapping definitions rather than maintaining duplicate path mappings. Suggested rule fields: profile ID, required marker paths, bounded text predicates, corroborating paths, conflicting markers, optional version parser, source URL and tested release references. Keep rules and tests separate from UI. Prefer self-identifying version/configuration files over generic directory names or volume labels. Do not infer device model from firmware alone.

Return matched evidence, candidate profiles, optional version/device fields, confidence category and warnings. A unique strong match may prefill a profile; conflicting or family-only evidence should be presented as ambiguous. Unknown remains a valid result. Populate directory mappings from the selected profile and validate their existence without creating directories. Normalize paths for host filesystem behavior; avoid case-insensitive guessing when case collisions exist.

## Evidence and fixtures

For each rule, record upstream commit/release, exact relative marker path, safe sample value or expected pattern, tested device/card layout, and known fork collisions. Build small synthetic fixtures instead of committing firmware binaries, BIOS, ROMs, actual saves, credentials or card dumps. Do not collect or log unrelated file contents; never read Wi-Fi password files or execute card scripts.

Suggested tests:
- Distinctive marker and valid version; missing or malformed version.
- Shared parent/fork markers, conflicting identities and unknown card.
- ROM-only second card, inaccessible system partition, missing directories.
- Case differences, path traversal or symlink/reparse-point escapes, interrupted reads and card removal.
- Explicit scan initiation and manual registration without invoking the detector.

## Platform limits

The initial Windows desktop implementation can only inspect volumes mounted and accessible through normal filesystem operations. Linux root filesystems might not be available. Multiple SD partitions, stock firmware stored internally, and cards reused across firmware can prevent reliable detection. Report limitations rather than making unsupported guesses.

## Local verification workflow

Inspect a known card from each initial firmware target after installation/first boot. Compare with the matching official release archive or installer source. Record only minimal non-sensitive evidence and add a synthetic test fixture. Revalidate when firmware layout changes. No real card fixtures were inspected for this research snapshot.

## Implementation status

Implemented 2026-11-30 in `core/src/firmware-signatures.json`, from upstream build scripts and the RetroBIOS installer rules (each rule lists its sources). No physical card fixtures were inspected; tests use synthetic fixtures.

| Rule | Status | Evidence used |
| --- | --- | --- |
| OnionOS | Implemented, selects `onion` | OnionUI and RedOnion Makefiles write `v$(VERSION)` without a newline to `.tmp_update/onionVersion/version.txt`. |
| RedOnion | Reported as OnionOS with a fork warning | Same file and format as OnionOS; the `RedOnion-v…` volume label is a hint only. |
| MinUI | Implemented, selects `minui` | MinUI makefile writes the release name `MinUI-YYYYMMDD-N` as line 1 of `.system/version.txt`. |
| NextUI, MyMinUI | Named, no profile | Line 1 prefixes `NextUI-` and `MyMinUI-`. |
| MinUI family | Ambiguous only | `.system/res` without a recognized version line. |
| TortOS | Implemented, selects `tortos` | `mk/payload.sh` installs `TortOS/` with `tortos.elf` and `systems.cfg`, and `TortOS/VERSION` only when the build sets a version. TortOS 1.x is unverified. |
| Allium | Implemented, selects `allium` | RetroBIOS `.allium` card rule. |

Other candidates in this document are not implemented.
