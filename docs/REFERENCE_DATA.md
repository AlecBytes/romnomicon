# ROM reference data

ROMnomicon bundles No-Intro cartridge metadata only. The disc matcher is optional.

## Local discs on Windows

Close the app. Place an extracted Redump XML DAT named `psx.dat` (Sony - PlayStation)
or `segacd.dat` (Sega - Mega CD & Sega CD), or both, in
`%APPDATA%\local.romcurator.desktop\reference` after first launch. Use only files you
are authorized to use. Restart and check Settings under ROM reference database.
No ZIP, external database or network connection is needed. The app opens regular
files only and builds a separate in-memory index. If validation fails, both local
files are ignored for that session. Move them out and restart to revert. Systems
without data import discs unidentified. Existing managed names do not change.

## What ships

| File | Committed | Purpose |
|---|---|---|
| `reference/no-intro-systems.json` | Yes | Maps No-Intro DAT header names to canonical system IDs, and records provider, terms and license text. |
| `reference/redump-systems.json` | Yes | The same for Redump disc DATs. |
| `reference/rom-reference.sqlite.gz` | Yes | Generated, gzip-compressed SQLite database embedded in the executable. |
| `reference/BUILD_REPORT.md` | Yes | Generated provenance per provider: snapshot, source SHA-256s, datasets, record counts, conflicts, unsupported DATs. |
| `reference/NOTICE.md` | Yes | Attribution and licensing for the bundled data. |
| DAT archives and extracted `.dat` files | **No** | Kept outside the repository. `.gitignore` blocks them under `reference/`. |

At startup the app installs the embedded copy into `%APPDATA%\local.romcurator.desktop\reference\reference-<digest>.db` and opens it read-only. The file is separate from every managed library database, and a new release with different data installs under a new name. If the data is missing or invalid, Settings and import previews say so. ROMs then import as unidentified, and library data is not affected.

## Regenerate from a newer snapshot

1. Obtain an owner-approved No-Intro archive outside the repo. Recheck the [terms](https://datomatic.no-intro.org/terms.html) and dataset headers.
2. Run `cargo run --locked -p reference-builder --release -- "D:\DAT\No-Intro.zip"`. Never use `--mapping` to add local data to a distributable database.
3. Read `reference/BUILD_REPORT.md`:
   - **Mapped but not found** should be empty. A non-empty list usually means a provider renamed a DAT header; update its mapping file.
   - **Conflicting entries** lists identical cartridge digests under different filenames. Those ROMs show as possible matches and are never renamed automatically. Disc tracks shared between releases are expected and not listed.
   - **Unsupported DATs** are systems the app does not identify yet.
4. If a provider's licensing changed, update `license` and `terms` in its mapping file, then `reference/NOTICE.md`.
5. Run `cargo test --workspace --locked` and `npm.cmd --silent run release`. Check that **Settings → ROM reference database** shows the new snapshot.
6. Commit the three generated or edited files under `reference/` with a changelog entry.

No application source changes are needed unless a new system needs an identification profile (`core::fingerprint::raw_extensions` or `disc_system`) or a canonical system ID.

## Adding a system

A mapping only accepts canonical system IDs with a cartridge profile (`raw_extensions` in `core/src/fingerprint.rs`) or a disc profile (`disc_system`). To cover a new cartridge system, add its extensions and its No-Intro DAT header names. To cover a new CD system, add it to `disc_system`, add its Redump DAT header name to `redump-systems.json`, check that its Redump DAT lists raw 2352-byte `.bin` tracks, and test a real CHD and cue/bin set. GD-ROM and DVD systems need separate work. Arcade (MAME) matching is not supported yet. NES files are also matched after their 16-byte iNES header against the No-Intro headerless sets.

## Builder guarantees

- Reads `.dat`/`.xml` entries only. Archive paths must stay inside the archive, and directory links are refused.
- Each DAT is limited to 64 MiB and 500,000 records, with bounded nesting, attribute and header sizes. Internal entity definitions are rejected and external resources are never resolved. For an oversized file only the header is read: unmapped ones are reported, and a mapped one aborts the build.
- A mapped DAT that fails to parse aborts the build, so a partial database cannot ship silently. Records marked `nodump`/`baddump` or without digests are skipped and counted.
- Output is deterministic for the same input. It is written to partial files, round-trip verified (decompressed, schema and record count checked), then moved into place.

## Matching rules

A cartridge ROM is **Identified** only when exactly one filename matches its system and size and every digest present in both the file and the record, including at least one strong digest (MD5, SHA-1 or SHA-256). CRC-only or multiple matches are **Possible match**. No match is **Unidentified**.

A disc entry collects its data tracks: each `.bin` of a cue/bin set and each track decompressed from a CHD, across every disc of an M3U set. It is **Identified** when the complete Redump discs whose tracks are all present account for every track exactly once, and no two of them are interchangeable. Cue sheets are ignored. Some matching tracks give **Possible match**; none, or an unreadable CHD, give **Unidentified**. Archives, arcade sets, standalone ISOs and discs of systems without disc data are **Not identifiable**. Replacing the reference data never renames ROMs already in a managed library. New identifications apply to future imports.
