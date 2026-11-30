# Feature: Managed Master ROM Library

Status: Proposed for product review  
Priority: Foundation / next major feature  
Scope: Managed library only; external-directory management is a future feature.

## Objective

ROMnomicon should maintain one authoritative, application-managed ROM collection in a user-selected data directory. Users import existing ROMs, fingerprint and identify them, review the proposed changes, and browse the resulting library. Existing emulator installations and source directories must remain intact.

## Product decisions

- One active managed library in the initial release. Store it outside the application installation directory; never remove it on uninstall.
- Copy imports by default and only in this release. Moving, hard linking, symlinking, and managing external directories in place are deferred. Clearly disclose temporary/permanent extra storage before import. Users may independently retire source copies after verifying their backups and emulator configuration.
- Preserve each distinct ROM version, region, revision, hack and translation. Deduplicate exact physical files within the same system when their launch context is equivalent; do not conflate different systems, archives or disc sets.
- Identification is helpful but never a condition for importing a supported ROM. No automatic deletion or overwrite.
- Canonical titles are metadata, not automatic file renames. Custom ROM naming was previously abandoned; preserve original filenames and dependency layout in this release. Canonical system folders may be used for organization. Any future naming feature requires separate approval.
- Keep BIOS configuration and artwork store behavior intact initially; import existing art via the current reviewed artwork workflow and migrate associations as described below.
- Local-first, offline operation; no automatic network scraping, ROM downloads, or required third-party account.

## Existing implementation and integration

See [architecture](ARCHITECTURE.md), [settings](SETTINGS_PLAN.md), [testing](TESTING.md), [artwork implementation](ROM-Curator-Artwork-Scraper-Implementation.md), and [agent instructions](../AGENTS.md).

The current app uses Angular views (Compare, ROM Lists, Art, BIOS, Settings), Tauri for IPC and settings, and Rust core for inventory, compare and verified writes. Existing library selection is a path in compare-settings.json; saved lists use canonical system IDs and system-relative paths, and legacy lists remain readable. Compare is filename-based. Artwork keys depend on the library root and ROM relative path. ScreenScraper already has a streaming CRC32/MD5/SHA-1 cache; the core has SHA-256 copy verification and BIOS hashing. Reuse these mechanisms rather than adding parallel implementations. Preserve existing SD card identity, removal, eject, copy, folder mapping and BIOS safety rules.

## User experience

### First run and migration

1. If no managed library is configured, show setup with **Create library** or **Open existing managed library**. Allow creating an empty library and importing later. Users with an existing local ROM path see it preselected as an import source, not silently converted or moved. Keep legacy settings and lists until activation succeeds; allow cancellation without losing their data.
2. Choose a writable library destination outside app installation, source trees, BIOS storage and existing artwork store. Validate overlap both directions, volume identity, links/reparse points, and existing contents. Create only in an empty/new dedicated folder, or open a validated existing managed library; never adopt arbitrary populated directories implicitly.
3. Select one or more source folders, including the previous local library if applicable. Resolve systems using the existing bundled catalogue and custom mapping workflow; show unknown folders for user mapping/ignore. Do not treat artwork, BIOS, saves or unrelated files as ROMs.
4. Scan read-only; show current file, bytes/files processed, cancellation and errors. Compute fingerprints; match supported reference DATs when available. Group multi-file launch entries before planning.
5. Review per-system counts, identified/unidentified/ambiguous entries, exact duplicates, unsupported items, conflicting paths, planned destinations and estimated required/free space (including staging overhead). Allow excluding entries and resolving conflicts. No ROM writes until approval. A changed source/destination invalidates affected approved items and requires re-review.
6. Import with verified staged copies, publish without replacement, preserve completed work after cancellation, and show final counts, errors and retry. Activate the managed library only after setup is committed; successful entries from a partial import remain available for recovery. Migration must not silently discard existing references.

### Ongoing use

Add a Library view for browsing, system filters, search, identification status and file details (path, hashes, size, source provenance). Expose Import ROMs, Scan for changes, and Verify files. Import can be repeated safely; unchanged content should not generate duplicate managed copies. Display last scan and index health; allow browsing cached data when storage is unavailable, with writes disabled. Settings shows managed library location and permits opening another validated managed library only after clear review; physical library relocation is deferred.

ROM Lists, Compare and Art use the active managed ROM root. SD card downloads must enter via the same reviewed import pipeline (or be disabled with clear guidance to Import from SD); no bypass of index or duplicate safety. Uploads, existing firmware destination mappings, BIOS, card eject and removal remain compatible. General-purpose management of arbitrary external directories is not part of this feature.

## Library layout and persistence

Suggested layout (implementation may adjust naming while retaining portability):

    ROMnomicon Library/
      Roms/
        <canonical system folder>/
      .romnomicon/
        library.json
        library.db

The manifest identifies the library with a stable UUID and schema version. A transactional SQLite index is proposed, with schema migrations and relative paths. Keep active-library selection in existing settings; keep existing BIOS and artwork paths outside the ROM tree. Do not relocate them automatically. Do not commit user libraries or databases to Git. Files remain standard emulator-readable formats.

Logical model (not a mandated SQL schema):
- Library: stable UUID, schema version.
- Launch entry: stable ID, canonical system, relative launch path, display title, identification status, optional reference release identity.
- Physical file: stable ID, relative path, size, modification time, raw fingerprints, availability; launch entries may share dependencies.
- Identification evidence: algorithm, digest, normalization profile/version, reference dataset/version, match status and candidate identity.
- Import job/items: source provenance, approved plan, per-item status, staging ownership, errors and recovery state.

Keep file identity, release identity and launch entry identity separate. No global game grouping is required in MVP. Preserve IDs across verified renames where unambiguous; flag ambiguous changes instead of silently binding a different ROM.

## Hashing and identification

- Shared Rust streaming service calculates CRC32, MD5, SHA-1 and SHA-256 in one read for regular supported files. Refactor/reuse the ScreenScraper implementation where appropriate; reuse copy verification. SHA-256 plus size is the exact-copy fingerprint, not CRC32 alone.
- Cache raw digests by file identity/path, size and modification timestamp; invalidate on change or hashing profile version change. Recheck metadata before/after hashing; do not trust a file changed mid-read. Manual Verify forces a fresh read. Metadata caching is an optimization, not proof of integrity.
- Distinguish raw file digests from normalized content digests. Start with raw cartridge ROM identification against locally imported No-Intro-style DAT metadata for supported systems. Parse bounded data securely, record dataset name/version/provenance, and match strong available hashes plus size and system. CRC-only or ambiguous matches are candidates, not verified identity. Provide an explicit local DAT import/update action; no network dependency or unreviewed redistribution. Confirm licensing before bundling reference data.
- Support ordinary single-file ROMs, standalone CHD/ISO and existing supported CUE/BIN/M3U groups for safe raw import. For archives and disc formats, preserve original files and compute raw hashes; label content identification unsupported where no valid profile exists. Do not identify a ZIP by its container hash as if it were a cartridge or treat a CUE hash as disc identity. Header stripping, archive extraction, byte-order normalization, Redump track matching and MAME set identification are follow-up work.
- Unknown or unsupported identification remains visible; keep user-selected supported launch entries with original filenames. Unrecognized file types, malformed descriptors or missing dependencies are excluded and reported, not copied as broken games.

## Import safety and recovery

Use the existing Rust core write guards and dependency resolver. Tauri provides native pickers and cancellable IPC progress; Angular presents review and job results. Do not put filesystem policy in Angular.

- Validate canonical source/destination boundaries, case-insensitive collisions, reserved names, traversal, links/reparse points, source/destination overlap, and Windows volume identity. Reject unsafe paths, including descriptor dependencies outside approved roots.
- Bind approval to source fingerprints and destination plan. Revalidate before writes and publication. Check free space before copying and handle disk-full/disconnect without losing existing files.
- Stage in the destination volume; verify copied bytes against planned SHA-256, publish without replacement, dependencies before descriptors. Preserve relative references and shared tracks; do not deduplicate dependency files if doing so would break launch paths.
- Persist job state and reconcile published files after crashes between filesystem and DB commits. Only clean up job-owned temporary files. Resume/retry idempotently; never delete source files or already published files. Prevent concurrent conflicting import/compare/copy jobs.
- If a managed drive is offline, report unavailable, not empty; never purge its records or infer SD deletions. Back up the database with a consistent snapshot; rebuilding the index from files should be supported without claiming to reconstruct lost user metadata or list mappings.

## Backward compatibility and migration

Before activation, preview mapping old system-relative list entries to new managed entries using source provenance and verified fingerprints. Preserve list names, ordering, artwork types, unresolved entries, and deleted-list archives. Do not map by filename alone when ambiguous. Persist old-to-new path/ID mappings and retain legacy settings backups. Existing library-root/path-keyed artwork must remain available: migrate/copy verified artwork associations through existing ArtLibrary APIs, preserving originals and reporting conflicts. Do not silently re-scrape or replace artwork. If a mapping is unresolved, retain the legacy reference and show a repair workflow; block unsafe transfers involving it. Preserve BIOS, theme, card metadata, firmware, and custom folder mapping settings. No changes to RetroArch playlists, configurations, or save files.

## Delivery slices

1. Managed library manifest, settings integration, SQLite index, create/open, migration preview and read-only scanning.
2. Shared raw hashing, persistent cache, import plan and verified/resumable copy, duplicate detection, dependency grouping.
3. Local DAT ingestion and basic cartridge identification, Library UI and migration activation, compatibility with Lists/Art/Compare/SD downloads.
4. Regression testing and Windows release verification. Slices may be developed incrementally; do not switch existing users to managed-only operation until migration and transfer integration are safe.

## Acceptance criteria

- [ ] New user creates an empty managed library at a chosen location, restarts and reopens it; uninstall/update does not remove user data.
- [ ] Existing library user can cancel setup without changing original files, settings, lists or artwork; successful migration preserves usable references or flags unresolved ones.
- [ ] Import preview performs no ROM writes; importing from multiple folders groups by existing system mappings and reports unknown folders.
- [ ] Identical renamed single-file ROMs in the same system import once; distinct regions/revisions/hacks remain separate; conflicting paths never overwrite.
- [ ] Known synthetic DAT fixture identifies a ROM; unknown, ambiguous and unsupported formats are not falsely identified. Raw and normalized digests are distinguishable.
- [ ] Repeated imports are idempotent; unchanged files use cache; changed files invalidate it; manual verification rehashes.
- [ ] Cancel, restart, source mutation, disk-full, disconnect and crash between publish/index commit are recoverable without source modification or loss of published data.
- [ ] Multi-track and playlist fixtures remain launchable with all dependencies; malformed or unsafe dependencies block affected imports.
- [ ] Link/reparse points, path overlap, traversal, case conflicts and stale previews cannot produce unauthorized writes.
- [ ] Library browsing, lists, artwork, Compare, uploads and SD downloads behave consistently with managed entries; existing BIOS and card safety behavior is unchanged.
- [ ] Offline library is shown unavailable rather than deleted; reopening restores access.
- [ ] Automated synthetic fixture tests and Windows manual checks pass; no real ROMs required in tests.

## Validation / Codex handoff

Read repository AGENTS.md and applicable workspace instructions before coding. Inspect existing APIs and tests; reuse current patterns, propose schema and migration details before implementing destructive or incompatible changes. Update architecture, settings, README, testing and changelog as implementation lands. Run cargo test --workspace --locked, Angular build, and the required npm.cmd --silent run release on Windows; report executable path per AGENTS.md. Test on disposable fixtures and scratch media, never the owner's only copy.

## Explicitly deferred

External directory management, move/hard-link import modes, automatic canonical filename renaming, archive normalization, advanced disc/arcade identification, hash-based SD Compare semantics (separate feature), online metadata/art scraping changes, managed BIOS/save relocation, multi-library switching UX beyond opening a validated library, and automatic source cleanup.

## Product review notes

Copy-only imports, SQLite, the proposed manifest/layout, local DAT import, and preserving filenames are proposed defaults selected to minimize migration risk. The owner should review these choices before implementation. In particular, copy-only imports require additional disk space; no promise of storage savings over the original source until the owner independently retires redundant copies. This feature is a specification, not a claim that the implementation exists.
