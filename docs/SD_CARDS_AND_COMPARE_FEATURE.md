# SD Cards management and generalized Compare

## Status

Partly implemented (2026-11-30). Phases 1 and 2 of the [implementation sequence](#implementation-sequence) are implemented: the SD Cards page, the local card registry and the Compare handoff. Phase 3, generalized Compare, remains proposed. The [feature reference](FEATURES.md#sd-cards) describes current behavior.

Open items for the implemented phases:

- When a card has no valid default list, the Compare handoff keeps the previously selected ROM list instead of leaving the source unselected.
- The card list refreshes on entry and on request; device events are not used.
- Optional card ROM counts are not shown.
- There are no frontend tests, and physical FAT32/exFAT validation has not been recorded.

This document extends the current [feature reference](FEATURES.md) and [portable card metadata specification](CARD_METADATA_FEATURE.md). Existing safety constraints remain in force until the implementation and documentation are updated together.

## Goal

Make SD cards first-class managed entities and retain Compare as a reusable ROM inventory comparison and reviewed transfer workspace. Users should be able to manage a fleet of handheld cards from one page, then compare a saved ROM selection or arbitrary ROM directory against another directory or connected card.

## Page responsibilities

- **SD Cards:** discover, register, identify, configure, inspect and eject cards; remember offline cards; launch Compare with the chosen card and its default list.
- **Compare:** select independent source and destination endpoints, resolve systems, inspect differences, and explicitly approve supported transfer or cleanup operations.
- **Setup:** remains the sole entry point for reviewed imports into the managed master library.
- **ROM Lists, Art, BIOS, Library:** keep their current responsibilities. Share inventory, firmware and transfer services rather than duplicating implementations.

## Essential scope: SD Cards page

Add a top-level **SD Cards** navigation item, using existing themes, navigation placement and accessible components. The page should work with no active library.

| Requirement | Expected behavior |
| --- | --- |
| Detect connected SD cards | Reuse native mounted-volume detection; refresh on request and when supported by reliable device events. Show registered and unregistered candidates, including supported generic USB readers. |
| Register and identify cards | Explicit setup/save creates a portable UUID and local registry record. Recognize registered cards after drive-letter changes. Registration must not be required for existing Compare workflows. |
| Edit name and notes | Open a card details editor; save explicitly, validate and report failures. |
| Assign handheld and firmware | Select an existing device or add one; allow multiple cards per device, device variant, slot and role. Firmware and physical device identity are owner-confirmed, never inferred as fact. |
| Configure ROM root | Select a safe volume-relative ROM directory; show suggestions and missing/stale paths. Support system-only cards with no ROM directory. |
| Remember disconnected cards | Retain registered card records locally, with last-seen observations and clear disconnected status. Permit local list assignment while offline; portable metadata edits require connection. |
| Assign default ROM list | Select or clear a list in the active managed library. Remember assignment by stable library and list IDs, not name or drive letter; handle missing, archived or unavailable lists without silently substituting another. |
| View storage usage | Show mounted volume capacity, used and available bytes when obtainable. Offline values must be labeled last known; unknown values must not be invented. |
| Open in file explorer | Open the currently validated mounted volume through native desktop integration, only when connected. |
| Safely eject | Reuse native ejection and operation coordination, including multi-slot reader confirmation. Report success only after native confirmation. |
| Launch Compare | Open Compare with the connected card as destination, its configured ROM root and firmware, and its valid default list if available. Otherwise allow source selection. |

### Layout and interactions

Show a summary of managed and connected cards, a Refresh action, and a responsive list of cards. Each row/card shows friendly name, device and variant, firmware, slot/role, current drive letter (secondary), connection/conflict status, storage and default list. Show registration time and last successful upload (`lastSyncedAt`, or Never) from the existing marker when available; offline observations must be labeled last known. Reuse existing timestamp updates after successful uploads; scanning, selection and comparison must not change timestamps. Optional ROM counts must be based on a completed inventory and labeled stale when offline. Actions: Manage, Compare, Open in Explorer, Eject; unregistered volumes offer Register. Do not display unavailable actions as enabled. Provide clear empty, loading, disconnected, invalid-marker, busy and error states. Allow removal of a local registry entry only with confirmation; this forgets local configuration, not ROMs or the portable marker, and the card may be rediscovered.

### Identity and persistence

Separate physical Device, ManagedCard and transient MountedVolume concepts. A card UUID is not authorization to write to a particular volume. Retain existing duplicate UUID and changed-volume conflict resolution, including explicit same-card versus clone decisions. Never infer a physical device from folder layout or capacity.

Reuse the implemented `.romnomicon/card.json` schema version 1 at the mounted volume root, as defined in [portable card metadata](CARD_METADATA_FEATURE.md). Legacy `roms-curator.txt` is ignored entirely: no reading, migration, or deletion. Cards with only the legacy file are unregistered until explicitly registered with a new ID. Preserve existing valid IDs, `createdAt`, and `lastSyncedAt` on ordinary edits, and reuse the existing device object and firmware profile identifiers. Preserve invalid or newer-version records, protect the metadata directory from cleanup, and retain the established identity conflict rules. Do not introduce a competing schema.

Keep portable owner metadata on the card; store local registry, accepted volume identity, last-seen drive/capacity, and library-scoped default list assignment in existing local app data. Use atomic local persistence and preserve unrelated settings. Drive letters, transient observations and library-specific IDs do not belong in the portable marker. Disconnects must not erase the registry. Reconcile portable fields after a successful read/save; report partial success when the card write succeeds but local persistence fails.

## Essential scope: generalized Compare

Expose independent Source and Destination selectors:

| Endpoint | Source | Destination |
| --- | --- | --- |
| Active managed library | Yes | Read-only comparison; import via Setup |
| Saved ROM list | Yes | No |
| Custom ROM directory | Yes | Yes |
| Connected SD card (registered or unregistered) | Yes | Yes |

Use native folder pickers for custom directories, and existing card detection for card endpoints. A ROM list resolves to its managed entries; a whole-library source resolves to its indexed playable inventory. Custom directories and cards are scanned with the existing system resolver, including reviewed unknown-folder mappings. Show endpoint paths, selected firmware where relevant, scan progress, cancellation, errors and explicit refresh. Do not require card registration or an active library for directory-to-directory comparison.

Support list-to-card, library-to-card, card-to-card, directory-to-directory, card/directory-to-library discovery, and list-to-directory export. A card opened from SD Cards prefills the destination and default list without running writes or automatically starting a transfer. Keep manually selected session options separate from saved card settings.

Comparison remains read-only. Show common, source-only, destination-only and ambiguous/conflicting entries grouped by canonical system; retain search/filter and system-folder resolution. The current filename-plus-system comparison must be labeled as filename matching, not proof of identical bytes. Preserve verified transfer integrity. Hash-based comparison and caching are a follow-up, not required by this refactor; design the endpoint/result boundary to accommodate them.

### Transfer and cleanup policy

- Preserve existing reviewed additive ROM uploads, individual and batch selection, disc dependencies, cancellation and verified publication without replacement.
- For custom directory destinations, permit reviewed additive ROM export only after validating destination paths, system mapping and available space. Never overwrite existing content. Card-to-card transfers use the same safeguards; both live identities must be revalidated.
- Transfers into the managed library must route through Setup's reviewed copy-only importer; never bypass indexing, identification or provenance.
- Keep artwork and BIOS upload actions on Compare. Enable only when their prerequisites and supported destination layouts exist. Reuse existing stored artwork, firmware profiles, and separate BIOS review/upload; do not implicitly scrape or download files. Preserve existing limitations on BIOS coverage and sequencing.
- Keep Remove Unlisted ROMs as a separately confirmed action for eligible SD card destinations only, using a nonempty saved list and exact reviewed inventory. Do not generalize deletion to arbitrary directories or the library.
- Keep a safe-eject shortcut and a link to SD Cards when a card is selected. Import from SD routes to Setup from either page.
- Reject identical or overlapping endpoints for transfers, paths escaping selected roots, reparse points, stale snapshots, unresolved card identity conflicts, and unsafe or unsupported destinations. Revalidate source, destination, dependencies, available space and live identity immediately before writes. Existing destination files, protected content and source files must remain intact.
- No automatic synchronization, overwrite, move, or destructive mirroring. A unified multi-operation transfer plan is a future enhancement.

## Architecture

Follow Angular presentation / Tauri native integration / Rust core policy boundaries. Reuse existing card metadata parsing, volume detection, folder mapping, inventory, BIOS, artwork, transfer and eject services. Introduce a shared card registry and typed comparison endpoints (library, list, directory, mounted card); avoid coupling Rust inventory or transfer policy to Angular page state. Resolve endpoints to validated inventories and explicit capabilities, not arbitrary frontend-supplied write paths. Keep the authoritative library index in SQLite; local registry persists independently of the active library. Exact types and command signatures should follow the current codebase.

## Implementation sequence

1. Extract SD Cards navigation and existing card setup/details/eject behavior; preserve current Compare workflow and regression coverage.
2. Add persistent registered-card registry, offline display, storage, explorer action, default list assignment and Compare handoff. Reuse the implemented card metadata feature without legacy migration.
3. Generalize Compare source/destination selectors and read-only inventory results. Support reviewed additive exports using shared transfer services; route library imports through Setup.
4. Validate all existing workflows and update README, FEATURES, ARCHITECTURE, TESTING and AGENTS to describe implemented behavior. Update the decision index when choices are established.

## Acceptance criteria and verification

- [ ] Connected and unregistered cards appear; registering and editing are explicit, and reinsertion under another drive letter restores identity.
- [ ] Disconnected registered cards remain visible after restart; last-known storage is distinguished from live storage; a missing or archived list is handled safely.
- [ ] Multiple cards can share a device association; name, notes, firmware, slot/role and safe ROM-root configuration persist.
- [ ] Explorer and eject operate only on a validated connected volume; busy and multi-slot reader cases are handled.
- [ ] Compare handoff prefills card, ROM root, firmware and valid default list without writes.
- [ ] All endpoint combinations above support read-only comparison, including directory-to-directory without a library. Unsupported transfers are clearly disabled.
- [ ] Existing list-to-card ROM, artwork, BIOS and removal workflows retain their explicit approvals, dependency protection and no-overwrite semantics.
- [ ] Directory exports are additive, card-to-card writes revalidate both volumes, and managed-library imports use Setup.
- [ ] Invalid markers, duplicate UUIDs, clones, stale editors, swapped volumes, disconnects, overlapping roots, links and failed copies fail safely.
- [ ] Existing local settings and valid version 1 card records remain readable; legacy `roms-curator.txt` is ignored and left untouched. Registration and edits preserve the existing metadata policy, and last synchronization time follows the existing successful-upload rules.
- [ ] Rust synthetic fixtures cover registry, comparison, transfer and failure paths; frontend tests cover navigation, selection, offline and error states, keyboard and focus behavior. Run workspace Rust tests and Angular build when implementing.
- [ ] Validate physical card behavior on disposable FAT32/exFAT media, including disconnect/reinsert and safe eject; never test writes on the owner's only copy.

## Deferred features

Legacy metadata migration, synchronization history, save/save-state backups and restores, firmware-native collections, card health, card configuration cloning, hash-based card comparison, unified transfer plans, wireless transfer, automatic sync, firmware flashing and additional OS support are out of scope for this specification.

## Related references

- [Current features](FEATURES.md)
- [Portable card metadata](CARD_METADATA_FEATURE.md)
- [Architecture](ARCHITECTURE.md)
- [Decision index](DECISIONS.md)
- [Testing plan](TESTING.md)
