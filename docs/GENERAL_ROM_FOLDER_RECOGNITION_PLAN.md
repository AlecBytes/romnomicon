# General ROM system folder recognition

**Status: Implemented resolver design.** The filename is retained for existing links. Historical card observations below are not instructions to modify live media. See [current comparison behavior](features/compare.md#compare-and-copy) and [card architecture](architecture/card-operations.md#card-operations).

## Goal

ROMnomicon must inspect every immediate directory under a selected ROM root and resolve firmware-specific names to stable system IDs before comparison or copying. MinUI is one supported naming convention, not a special-case workflow.

## Implemented design

- `core/src/system-folders.json` is the versioned bundled catalogue. Each system records its canonical ID, label, preferred destination, known full-name aliases, structured terminal tags, and supported extensions.
- Matching is case-insensitive and whitespace-normalized. Exact aliases cover common stock and custom-firmware layouts; terminal tags cover renameable conventions such as `Sega Genesis (MD)` and `My Genesis Games (MD)`.
- Every SD ROM directory is classified as recognized, custom-mapped, explicitly non-ROM, unresolved with ROM-like files, or ignored. Unresolved ROM candidates block Compare until the owner maps or ignores them.
- Owner decisions are validated and saved atomically in `%APPDATA%\local.romcurator.desktop\folder-mappings.json`. Bundled aliases cannot be silently overridden.
- Comparison, list creation, artwork lookup, removal protection, and copying use the same canonical resolver.
- Copy reuses a unique recognized system directory. If none exists, or several match, the app previews the destination and requires explicit approval. The Rust worker revalidates that choice before creating a directory or publishing files.

## Safety and compatibility

- Existing ROM lists retain canonical IDs and need no migration.
- Existing files are never replaced. Reparse-point rejection, dependency checks, staging, hash verification, card-identity checks, cancellation, and removal protections remain in force.
- The mounted card is inspection-only for this change. The seven incorrect folders from the earlier copy are not moved, merged, renamed, or deleted.

## Acceptance tests

- Synthetic MinUI, Onion/stock, Adam-style, and common EmulationStation aliases resolve to the same canonical systems.
- A long MinUI folder such as `Game Boy Advance (MGBA)` is reused without creating `gba` or `GBA`.
- Unknown ROM candidates require a saved mapping; arbitrary image/support directories do not.
- Missing and ambiguous destinations require review, and stale choices fail inside the copy worker.
- `cargo test --workspace --offline`, `npm.cmd run build`, and the Windows release build succeed.
