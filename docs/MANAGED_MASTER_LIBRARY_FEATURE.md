# Feature: Managed Master ROM Library

**Status: Historical approved product specification; managed-library operation is implemented.** The original planning status below is retained as history. User-imported DATs and any other conflicting proposals are superseded by the bundled reference workflow. Use [current library behavior](features/managed-library.md#managed-master-library), [architecture](architecture/library-import.md#library-and-import-flow), and the [decision index](DECISIONS.md) as the current entry points.

Status: Product decisions approved; ready for technical planning  
Priority: Foundation / next major feature  
Scope: Managed library only; external-directory management is a future feature.

## Objective

ROMnomicon should maintain one authoritative, application-managed ROM collection in a user-selected data directory. Users import existing ROMs, fingerprint and identify them, review the proposed changes, and browse the resulting library. Existing emulator installations and source directories must remain intact.

## Product decisions

- One active managed library in the initial release. Store it outside the application installation directory; never remove it on uninstall.
- Copy imports by default and only in this release. Moving, hard linking, symlinking, and managing external directories in place are deferred. Clearly disclose temporary/permanent extra storage before import. Users may independently retire source copies after verifying their backups and emulator configuration.
- Preserve each distinct ROM version, region, revision, hack and translation. Deduplicate exact physical files within the same system when their launch context is equivalent; do not conflate different systems, archives or disc sets.
- Unidentified or ambiguous supported ROMs require explicit manual review and approval before import; users may exclude them or accept them under original filenames. No automatic deletion or overwrite.
- Use canonical database filenames for positively identified single-file ROMs inside managed storage only. Never rename source files. Preserve archive format and extension; do not rename ambiguous or unidentified ROMs automatically. For multi-file launch entries preserve dependency references and layout; defer canonical renaming when it cannot be done safely. This explicitly supersedes the prior custom-naming restriction only for managed imports, not arbitrary display naming or SD card renaming.
- Optional artwork import is part of onboarding and subsequent imports: automatically associate unambiguous matching source images with imported entries, report ambiguous matches for review, and never overwrite existing artwork silently. Keep BIOS management separate.
- Local-first, offline operation; no automatic network scraping, ROM downloads, or required third-party account.

## Existing implementation and integration

See [architecture](ARCHITECTURE.md), [settings](SETTINGS_PLAN.md), [testing](TESTING.md), [artwork implementation](ROM-Curator-Artwork-Scraper-Implementation.md), and [agent instructions](../AGENTS.md).

The current app uses Angular views (Compare, ROM Lists, Art, BIOS, Settings), Tauri for IPC and settings, and Rust core for inventory, compare and verified writes. Existing library selection is a path in compare-settings.json; saved lists use canonical system IDs and system-relative paths, and legacy lists remain readable. Compare is filename-based. Artwork keys depend on the library root and ROM relative path. ScreenScraper already has a streaming CRC32/MD5/SHA-1 cache; the core has SHA-256 copy verification and BIOS hashing. Reuse these mechanisms rather than adding parallel implementations. Preserve existing SD card identity, removal, eject, copy, folder mapping and BIOS safety rules.

## User experience

### Approved first-time user experience

1. Launch ROMnomicon.
2. Choose where to create the managed master library.
3. Select one or more ROM source directories.
4. Optionally enable artwork import.
5. Scan, hash, identify and detect duplicates.
6. Review the proposed import.
7. Import into the managed library.
8. Begin managing the collection.

### Detailed onboarding requirements

- Require a managed library; allow creating an empty library and importing later or opening a validated existing managed library. One active library only. Existing development-era external library settings are not a migration input.
- Choose a writable dedicated destination outside installation, source trees and BIOS storage; validate overlap, volume identity, links/reparse points and existing contents.
- Resolve systems using the bundled catalogue and custom mapping workflow; allow selecting entire systems or individual launch entries. Report unknown folders for mapping or ignore.
- Scan read-only with progress, cancellation and error reporting. Group multi-file launch entries before planning. Preview identified, unidentified, ambiguous, duplicate and unsupported items, proposed canonical filenames, artwork matches, conflicts and free/required space including staging overhead.
- Require explicit review of unidentified or ambiguous entries before importing them. Allow excluding entries. No ROM writes before approval. Changed source or destination invalidates affected approved items.
- Copy with verified staging, publish without replacement, preserve completed work after cancellation, and show results and retry. Associate optional artwork using original source paths before canonical naming, and bind it to the resulting managed entry. Never modify source ROMs or artwork.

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

The manifest identifies the library with a stable UUID and schema version. A transactional SQLite index is proposed, with schema migrations and relative paths. Persist active-library selection in application settings; Codex may redesign development-era settings and artwork persistence. Keep BIOS separate and artwork outside the ROM tree; no automatic relocation of existing user files. Do not commit user libraries or databases to Git. Files remain standard emulator-readable formats.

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
- Distinguish raw file digests from normalized content digests. Start with raw cartridge ROM identification against the bundled reference database described below. Match strong available hashes plus size and system. CRC-only or ambiguous matches are candidates, not verified identity.
- Support ordinary single-file ROMs, standalone CHD/ISO and existing supported CUE/BIN/M3U groups for safe raw import. For archives and disc formats, preserve original files and compute raw hashes; label content identification unsupported where no valid profile exists. Do not identify a ZIP by its container hash as if it were a cartridge or treat a CUE hash as disc identity. Header stripping, archive extraction, byte-order normalization, Redump track matching and MAME set identification are follow-up work.
- Unknown or unsupported identification remains visible; require explicit review before importing user-selected supported launch entries with original filenames. Unrecognized file types, malformed descriptors or missing dependencies are excluded and reported, not copied as broken games.

## Bundled ROM Reference Database

ROM identification must work out of the box, offline, without user configuration.

- Use [No-Intro](https://datomatic.no-intro.org/) as the initial reference data provider. The project owner manually supplies DAT snapshots; the initial dataset is No-Intro Love Pack (DAT) (Aftermarket), version 2026-11-29.
- Provide a reusable developer-side utility that generates the application's reference database from a supplied DAT archive or directory. Parse bounded data securely and map relevant datasets to the existing canonical system identifiers.
- Preserve canonical filenames, file sizes, CRC32, MD5, SHA-1 and available identification metadata. Report unsupported systems, parsing errors and conflicting or ambiguous entries rather than silently selecting incorrect matches.
- Bundle the generated database with the application, separate from the managed library database; initialize it automatically. Report missing or invalid reference data clearly without damaging user data.
- Record dataset version, provenance, attribution and applicable licensing; verify redistribution rights for included datasets against [No-Intro's terms](https://datomatic.no-intro.org/terms.html) and any dataset-specific terms.
- Display the reference database version in Settings.
- Allow regeneration from newer DAT snapshots without application source code changes. Document the developer-side process. Replacing reference data must preserve user library data and must not automatically rename existing managed ROMs.
- Do not commit raw DAT archives or unnecessary reference data.
- Remove user-facing DAT import controls and configuration requirements. Automated downloads, in-app database refreshes and scheduled updates are out of scope.

## Import safety and recovery

Use the existing Rust core write guards and dependency resolver. Tauri provides native pickers and cancellable IPC progress; Angular presents review and job results. Do not put filesystem policy in Angular.

- Validate canonical source/destination boundaries, case-insensitive collisions, reserved names, traversal, links/reparse points, source/destination overlap, and Windows volume identity. Reject unsafe paths, including descriptor dependencies outside approved roots.
- Bind approval to source fingerprints and destination plan. Revalidate before writes and publication. Check free space before copying and handle disk-full/disconnect without losing existing files.
- Stage in the destination volume; verify copied bytes against planned SHA-256, publish without replacement, dependencies before descriptors. Preserve relative references and shared tracks; do not deduplicate dependency files if doing so would break launch paths.
- Persist job state and reconcile published files after crashes between filesystem and DB commits. Only clean up job-owned temporary files. Resume/retry idempotently; never delete source files or already published files. Prevent concurrent conflicting import/compare/copy jobs.
- If a managed drive is offline, report unavailable, not empty; never purge its records or infer SD deletions. Back up the database with a consistent snapshot; rebuilding the index from files should be supported without claiming to reconstruct lost user metadata or list mappings.

## Development-era compatibility

No migration or backward compatibility is required for existing saved lists, settings, artwork databases or library paths. Users start fresh, import ROMs (optionally artwork), and create new lists. Codex may replace outdated persistence structures. Do not delete or modify source ROMs, artwork, BIOS, saves, RetroArch playlists or configurations. Preserve existing safety behavior for SD operations and maintain the functional workflows for Lists, Art, Compare and BIOS using the new managed library.

## Delivery slices

1. Managed library manifest, settings integration, SQLite index, create/open, read-only scanning.
2. Shared raw hashing, persistent cache, import plan and verified/resumable copy, duplicate detection, dependency grouping.
3. Developer-side reference database generation, bundled offline cartridge identification, Library UI and onboarding activation, compatibility with Lists/Art/Compare/SD downloads.
4. Regression testing and Windows release verification. Slices may be developed incrementally; activate managed-only operation once onboarding and transfer integration are safe.

## Acceptance criteria

- [ ] New user creates an empty managed library at a chosen location, restarts and reopens it; uninstall/update does not remove user data.
- [ ] Clean-start onboarding follows the approved eight-step flow; no legacy data migration required. Cancelling or completing import leaves source files unchanged.
- [ ] Import preview performs no ROM writes; importing from multiple folders groups by existing system mappings and reports unknown folders.
- [ ] Identical renamed single-file ROMs in the same system import once; distinct regions/revisions/hacks remain separate; conflicting paths never overwrite.
- [ ] Known synthetic DAT fixture identifies a ROM and produces a canonical filename safely; unknown and ambiguous entries require explicit review. Unsupported identification is not falsely reported as verified. Raw and normalized digests are distinguishable.
- [ ] A fresh installation identifies supported ROMs offline without user-supplied DAT files; Settings displays the bundled dataset version. The developer utility regenerates the reference database from a newer snapshot without changing application code or user library data.
- [ ] Users select individual ROMs or entire systems; optional artwork import associates unambiguous matches even after canonical renaming, preserves source images and flags ambiguous matches.
- [ ] Repeated imports are idempotent; unchanged files use cache; changed files invalidate it; manual verification rehashes.
- [ ] Cancel, restart, source mutation, disk-full, disconnect and crash between publish/index commit are recoverable without source modification or loss of published data.
- [ ] Multi-track and playlist fixtures remain launchable with all dependencies; malformed or unsafe dependencies block affected imports.
- [ ] Link/reparse points, path overlap, traversal, case conflicts and stale previews cannot produce unauthorized writes.
- [ ] Library browsing, lists, artwork, Compare, uploads and SD downloads behave consistently with managed entries; existing BIOS and card safety behavior is unchanged.
- [ ] Offline library is shown unavailable rather than deleted; reopening restores access.
- [ ] Automated synthetic fixture tests and Windows manual checks pass; no real ROMs required in tests.

## Validation / Codex handoff

Read repository AGENTS.md and applicable workspace instructions before coding. Inspect existing APIs and tests; reuse current patterns, propose schema and clean-start persistence details before implementing destructive or incompatible changes. Update architecture, settings, README, testing and changelog as implementation lands. Run cargo test --workspace --locked, Angular build, and the required npm.cmd --silent run release on Windows; report executable path per AGENTS.md. Test on disposable fixtures and scratch media, never the owner's only copy.

## Explicitly deferred

External directory management, move/hard-link import modes, archive normalization, advanced disc/arcade identification, hash-based SD Compare semantics (separate feature), online metadata/art scraping changes, managed BIOS/save relocation, multi-library switching UX, user-facing DAT imports, automated reference downloads, in-app database refresh, scheduled reference updates, and automatic source cleanup.

## Product decisions and technical handoff

Approved by the product owner: managed-only, one library, copy imports, canonical filenames for positively identified ROMs, manual review of unidentified ROMs, one exact duplicate copy per equivalent launch context/system, bundled No-Intro reference data with manual developer-side refresh, preserve compressed formats, optional automatic unambiguous artwork matching, system/individual selection, separate BIOS management, and no legacy data migration. External directory management is deferred.

SQLite, manifest layout, hash caching details and reference database builder implementation are proposed technical approaches for Codex to evaluate. Copy imports require additional disk space; do not promise storage savings until the owner independently retires redundant source copies. This is a specification, not an implementation.
