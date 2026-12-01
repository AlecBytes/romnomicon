# Portable SD card metadata

## Status

Implemented as `.romnomicon/card.json` (schema version 2; version 1 files are still read), replacing the earlier root-level `roms-curator.txt` record. The owner decided on 2026-11-30 that legacy migration is out of scope: ROMnomicon ignores `roms-curator.txt` entirely (it is not read, migrated, or deleted), and the owner removes old files manually. A card that only has the legacy file appears unregistered until it is set up again, which assigns a new card ID.

## Goal

Let an owner give each managed SD card a stable identity and friendly name that travel with the card. When the card is inserted later, ROMnomicon should be able to show which physical handheld, slot, and purpose the owner assigned to it even if Windows gives it a different drive letter.

The metadata supplements Windows volume identity. It does not replace the existing live-volume revalidation used before scans, copies, removals, BIOS uploads, or ejection.

## Non-goals

- Do not change the Windows volume label automatically. Some firmware requires a particular label or no label.
- Do not treat folder names, a volume label, capacity, or firmware files as proof of the physical handheld.
- Do not require metadata before Compare or the existing transfer features can be used.
- Do not inventory every ROM, BIOS file, save, or partition in this file. Manifest, synchronization-history, and preferences files are not part of this feature.
- Do not write timestamps or other changing observations merely because a card was scanned, selected, or compared. `lastSyncedAt` changes only after a successful upload.
- Do not claim that one Windows-mounted volume represents every partition on a physical card.

## File location and encoding

- Path: `.romnomicon/card.json` relative to the root of the Windows-mounted volume selected as the SD card, not inside the ROM directory. Paths are built with platform path APIs, never by string concatenation.
- The `.romnomicon` directory is reserved for application-managed metadata. It is created automatically, as a single real directory (never through a link), the first time a card is registered. It is a protected directory for ROM scans, removal previews, BIOS destinations, and imports.
- Encoding: UTF-8 without a required byte-order mark.
- Content: pretty-printed JSON followed by one newline.
- Maximum size accepted or written: 64 KiB.
- Both the directory and the file must be regular entries. Reject symlinks, junctions, reparse points, and a `.romnomicon` that is a file; such entries are reported and preserved.

## Version 2 schema

Example:

```json
{
  "schemaVersion": 2,
  "cardId": "cc321f17-b8d6-4815-abd6-6f767c35ec83",
  "name": "RG280V Silver INT",
  "device": {
    "id": "f2895748-0d18-4a52-a723-1e63cfe2a504",
    "name": "Anbernic RG280V",
    "variant": "Silver"
  },
  "firmware": "minui",
  "firmwareVersion": "MinUI-20250126-0",
  "slot": "int",
  "role": "system-and-games",
  "romRoot": "ROMS",
  "notes": "Primary card because the EXT slot is faulty.",
  "createdAt": "2026-11-30T18:04:05Z",
  "lastSyncedAt": null
}
```

Every property must be present. `device`, `firmware`, `firmwareVersion` and `lastSyncedAt` may be JSON `null`; empty strings are valid for optional owner-entered text.

| Property | Rules | Meaning |
| --- | --- | --- |
| `schemaVersion` | Integer `2` (`1` is still read) | Selects the validation rules. Version 1 files have no `firmwareVersion` and are written as version 2 the next time they are saved. Any other or missing value is reported as unsupported and preserved. |
| `cardId` | Canonical lowercase UUID | Stable, backend-generated identity for this card, created at registration. |
| `name` | Required, 1-120 characters | Owner-facing card name shown in card selectors. |
| `device` | `null` or `{ "id", "name", "variant" }` | Physical handheld association. `id` is a backend-generated UUID (legacy identifiers of letters, digits, `_`, and `-` up to 80 characters remain readable); `name` is 1-120 characters; `variant` is 0-80 characters. Owners select a named device rather than entering the ID. |
| `firmware` | `null` or `onion`, `allium`, `minui`, `tortos`, `adam`, `generic` | Owner-selected firmware profile, matching the BIOS workflow profiles. It preselects the Compare BIOS firmware. |
| `firmwareVersion` | `null` or 1-40 characters on one line, no surrounding spaces | Owner-confirmed firmware version, such as `v4.3.1`. A card scan may suggest it during registration. Version 2 only. |
| `slot` | Enum listed below | Slot in which the owner intends to use the card. |
| `role` | Enum listed below | Purpose assigned by the owner. |
| `romRoot` | Optional safe relative path | ROM root relative to the mounted volume, such as `ROMS`, `Roms`, `Games`, or `Emus/roms`. |
| `notes` | Optional, 0-1000 characters | Short owner notes. This is not a general log. |
| `createdAt` | UTC `YYYY-MM-DDTHH:MM:SSZ` | Registration time. Preserved by every edit and synchronization. |
| `lastSyncedAt` | `null` or UTC `YYYY-MM-DDTHH:MM:SSZ`, not earlier than `createdAt` | Time of the last successful upload to this card. |

Allowed `slot` values:

- `int`
- `ext`
- `sd1`
- `sd2`
- `single`
- `unknown`

Allowed `role` values:

- `system`
- `games`
- `system-and-games`
- `saves`
- `backup`
- `test`
- `unknown`

Text fields must not contain control characters other than JSON's escaped representation of a tab in `notes`. ROMnomicon normalizes carriage returns and newlines entered in Notes to spaces before saving.

Timestamps use exactly the fixed-width UTC form shown, with no fractional seconds or offsets. Impossible dates (such as February 30) and years before 1970 are rejected. The fixed width lets ROMnomicon order timestamps as text.

`romRoot` must be empty or a normalized volume-relative path. Reject absolute paths, drive prefixes, UNC paths, `.` or `..` components, empty interior components, alternate-data-stream syntax, and paths that escape the selected volume. Use `/` as the serialized separator. The referenced directory may be absent, but existing Compare behavior still requires a valid ROM folder before comparison.

Unknown properties (including inside `device`) and duplicate properties are rejected rather than silently discarded. A higher `schemaVersion` is preserved but not interpreted or overwritten.

## Identity model

Three identities serve different purposes:

1. `cardId` is portable and remains with the card record across drive-letter changes.
2. Windows volume identity is observed locally and rechecked before an operation. It may change after formatting or cloning.
3. `deviceId` is a backend-generated association between one physical handheld and any of its cards. It is portable but hidden from normal editing.

The mounted volume is the feature's safety boundary. If Windows exposes only a boot partition, the metadata describes that mounted volume and its intended role; it does not prove that ROMs or other partitions are visible. The UI should say **Mounted volume** where that distinction matters.

Copying or cloning a card can duplicate `cardId`. If two mounted volumes have the same ID, mark both as a duplicate and block metadata updates and existing card writes for those selections until the owner resolves the conflict. Read-only inspection may continue. Resolution choices are:

- **Keep this ID on this card** and assign a new ID to the other selected card.
- **Assign this card a new ID**.
- Cancel and make no changes.

Never choose a winner using drive letter, capacity, volume label, or insertion order.

When a known `cardId` appears with a different Windows volume identity, warn that the card may have been reformatted or cloned. Permit read-only use. Before writes, require the owner to confirm either **This is the same card** or **Treat as a new card**. Treating it as new generates a new `cardId` and does not overwrite the old local record.

## Local app data

Store portable fields in `.romnomicon/card.json`. Store machine-specific observations in the existing application-data area, keyed by `cardId`:

- last accepted Windows volume identity;
- last-seen drive root and volume label for display and diagnostics;
- locally remembered card-specific firmware or BIOS selections that are not part of version 1;
- conflict state needed to prevent an unsafe write.

Drive letters, Windows volume GUIDs, reader identifiers, free space, capacity, and last-seen timestamps must not be written into the portable file.

Local settings writes must remain atomic and backward compatible when the card-record collection is absent. Do not remove or reinterpret existing ROM-list profiles or folder mappings.

## Detection and display

On **Refresh**:

1. Enumerate candidate mounted SD volumes using the existing native detection.
2. Read `.romnomicon/card.json`, if present, with no write access.
3. Validate the file before using any field for display or behavior.
4. Detect duplicate `cardId` values across all mounted candidates.
5. Combine valid portable metadata with current Windows observations for the UI.

A valid card record may also qualify a Windows-removable generic USB volume as a card candidate when its storage descriptor does not explicitly say SD and no root `Roms` folder exists. This fallback requires all of the following:

- Windows reports removable media;
- `.romnomicon/card.json` is a regular file in a real directory and passes the complete schema validation;
- the volume is mounted and readable.

Do not allow the card-record fallback for fixed internal disks.

Preferred selector labels:

- Named card: `RG280V Silver INT — Anbernic RG280V (E:)`
- Name without device: `Miyoo Games — SD2 (F:)`
- No valid metadata: the name the operating system shows for the drive, then the drive letter and capacity, such as `MinUI-MMF-Lyla (E:) 32GB`. On Windows this is the Explorer display name, which can come from an `autorun.inf` `label=` entry or a registry label rather than the volume label. It is display-only and never used for identity. The same name is suggested as the card name during setup.
- Every selector label ends with the mounted volume's capacity. A volume within 10% below a standard card size (8GB, 16GB, 32GB, …, 1TB) shows that printed size, because usable space is slightly smaller than the nominal size; other volumes, such as partitions, show their actual decimal size (for example `20GB`). Capacity is display-only.

The drive letter is always secondary because it is not stable. Empty optional values are omitted cleanly rather than shown as `Unknown` repeatedly.

## User interface

Add a **Card details** action near the selected SD card on Compare.

### Card without metadata

Show **Set up this card**. The editor should:

- generate a UUID only when the owner saves;
- suggest a card name from the volume label only as editable text;
- suggest `romRoot` using the existing ROM-folder discovery;
- allow firmware-folder evidence to be shown as a suggestion, never as confirmed physical-device identity;
- default `slot` and `role` to `unknown`;
- offer known handhelds plus **Add new device**, leave the association empty by default, and generate a device UUID only when a new named device is saved;
- suggest the firmware profile currently selected in Compare as editable input;
- make clear that saving creates `.romnomicon/card.json` on the mounted card.

### Card with valid metadata

Show the current values and **Edit card details**. Keep `cardId`, the registration time, and the last synchronization time (or **Never**) visible but read-only. Saving changes requires an explicit button and must not happen on scan, selection, comparison, app exit, or field blur.

### Invalid or unsupported metadata

Show the filename and validation error. Preserve the file byte-for-byte. Do not fall back to overwriting it through the normal editor. The owner may correct it outside the app or deliberately choose **Save a replacement** after a warning and a preview. Replacement of an invalid file must not be part of the first implementation unless it receives its own tested confirmation flow.

### Owner-entered versus detected facts

Treat inferred ROM roots and firmware as suggestions until saved. Do not infer `deviceId`, `deviceName`, `deviceVariant`, or `slot` from folder layout alone. The backend generates `deviceId`; the owner assigns the named device association. A saved value is owner-assigned metadata, not independent proof that the hardware or firmware was detected.

## Read and write behavior

Reading metadata is always inspection-only. Compare must remain usable when the card record is absent, invalid, or unsupported, subject to its existing ROM-folder requirements.

Creating or updating metadata is a distinct explicit card write. The backend must:

1. acquire the same exclusive card-operation coordination used for other card activity;
2. revalidate the selected root and the Windows volume identity;
3. reject duplicate-ID and changed-identity conflicts that have not been resolved;
4. re-read the existing record and compare it with the revision shown in the editor;
5. refuse to replace an invalid or unsupported record;
6. build the proposed record: on registration generate `cardId` and `createdAt`; on every later change keep `cardId`, `createdAt`, and `lastSyncedAt` from the verified file, ignoring values supplied by the frontend;
7. validate the complete proposed record and serialized size;
8. create `.romnomicon` if it is missing (one directory, re-checked as a real directory after creation);
9. check available space;
10. write a uniquely named partial file, `.romnomicon/.card-<uuid>.romcurator-part`;
11. flush, re-read, and verify the exact bytes and parsed record;
12. re-check that the previous record is unchanged, then publish the canonical filename without replacing an unexpected file, or replace only the exact revision that was edited;
13. remove the owned partial file after a failure, and remove `.romnomicon` only if this save created it and it is still empty;
14. re-read the published record and refresh the card selector.

**Assign new ID** writes a fresh `cardId` and `createdAt` and clears `lastSyncedAt`, because the card is then treated as newly registered.

After a successful upload (ROMs, BIOS files, or artwork) that was not cancelled and reported no copy issues, ROMnomicon updates `lastSyncedAt` through the same staged write while it still holds the card locks. This happens only when the card has a valid record and no unresolved conflict; unregistered cards are not written. If the timestamp cannot be saved, the copy is still reported as successful, with a warning.

Do not truncate the existing file in place. A disconnect, cancellation, publication conflict, or verification failure must leave the previous valid record intact whenever it existed. If ownership of a partial file cannot be established, leave it and report its path rather than deleting it.

On non-Windows platforms the core read and write path uses standard-library equivalents (no-replace publication by hard link, replacement by rename). Mounted-card enumeration and volume identity are currently Windows-only, so the app does not yet offer card selection on macOS or Linux.

After the record has been published and verified, a failure to recheck the Windows volume identity, save the local card-to-volume binding, or refresh the UI is reported as a partial success: close the editor, state that the portable card details were saved, and show the follow-up warning. Do not retry the card write or present the whole save as failed.

The existing card identity and path checks remain required for ROM, BIOS, removal, and eject operations. A matching `cardId` must not weaken them.

## Interaction with existing features

- Card metadata is optional. Do not require registration to compare, copy, remove, upload BIOS, or eject unless a separate future decision changes that policy.
- Ignore `.romnomicon` during ROM-system discovery, artwork lookup, BIOS inventory, list creation, and unlisted-ROM removal (it is a protected directory).
- Protect the record and any owned partial file from removal workflows.
- `romRoot`, when valid and present, becomes the first ROM-root candidate. If it is missing or stale, report it and continue with the existing discovery or folder-picker flow; do not silently rewrite the record.
- The saved firmware profile preselects the matching BIOS profile, but the user can change that session's BIOS choice without silently editing the portable file.
- Ejection must wait for an in-progress metadata save just as it waits for scans and other card operations.

## Compatibility with earlier formats

- `roms-curator.txt` (root-level, `format: "roms-curator-card"`, released in 1.3.0) is superseded. ROMnomicon ignores it and never modifies or deletes it; the owner removes it manually (decision of 2026-11-30). For reference, its fields correspond to version 1 as `cardName` to `name`, `deviceId`/`deviceName`/`deviceVariant` to `device`, and free-text `firmware` to a firmware profile; `format` is dropped.
- The `card-settings-checkpoint` branch used `.rom-curator-card.json` with richer card settings. It is also ignored.
- Local card-to-volume bindings keyed by legacy card IDs remain in settings and are harmless.

## Backend and frontend boundaries

- Rust core (`core/src/cards.rs`): schema types, timestamp generation and validation, safe relative-path rules, bounded parsing, revision calculation, identity and timestamp preservation, and the staged verified write operation.
- Tauri layer: mounted-volume enumeration, local settings persistence, operation coordination, volume-identity binding, and commands exposed to the frontend.
- Angular frontend: card labels, setup/editor/conflict dialogs, suggestions and evidence, validation messages, and explicit confirmation state.

Do not duplicate schema validation in TypeScript as the authority. Frontend validation may improve feedback, but Rust must validate every read and write independently.

Suggested command shapes may differ to fit the implementation, but the boundary should support:

- listing mounted cards with optional validated metadata status;
- inspecting one selected card and returning its record revision;
- saving a proposed record against the selected volume identity and expected revision;
- assigning a new ID during explicit conflict resolution.

## Tests

### Rust unit and fixture tests

- Parse the complete version 1 example and round-trip it deterministically.
- Reject malformed JSON, missing fields (including nullable ones), malformed or out-of-order timestamps, unknown firmware profiles, duplicate JSON properties, invalid UUIDs, unsupported schema versions, unknown properties, control characters, oversized values, and files over 64 KiB.
- Accept Unicode owner-facing names and notes.
- Validate every `slot` and `role` enum value and reject unknown values.
- Confirm registration creates `.romnomicon` and `card.json` with a generated ID and `createdAt`; edits and synchronization preserve `cardId` and `createdAt`; edits preserve `lastSyncedAt`; Assign new ID resets both timestamps.
- Accept safe nested `romRoot` values and reject absolute, prefixed, traversal, alternate-stream, empty-component, and separator-confusion cases.
- Reject links and reparse points for `.romnomicon`, `card.json`, and referenced write locations; reject a `.romnomicon` that is a file.
- Detect duplicate IDs across two mounted-volume fixtures without choosing a winner.
- Confirm that a stale revision, swapped volume identity, changed file, or unexpected destination blocks save.
- Simulate cancellation, disconnect, insufficient space, short write, verification mismatch, and publication conflict. Preserve the old record, clean only owned partial files, and leave no empty `.romnomicon` after a failed first registration.
- Confirm that unrelated ROM and BIOS operations ignore and protect `.romnomicon`, even when the ROM root is the card root.

### Settings and compatibility tests

- Load old app settings with no card-record collection.
- Persist a card's accepted Windows identity without changing ROM lists, appearance, library paths, or folder mappings.
- Reinsert the same fixture under a different drive letter and resolve it by `cardId` plus revalidated volume identity.
- Warn when the same ID appears with a different identity; verify both resolution choices.
- Verify that a fixed internal disk with a copied card record is not offered as an SD card.
- Confirm a root-level legacy `roms-curator.txt` is ignored (the card reads as unregistered) and is never modified or deleted.

### Frontend tests

- Display all three selector-label forms.
- Set up a new card, cancel without writing, save, reopen, edit, and detect a stale editor revision.
- Show suggested values distinctly from saved owner values.
- Keep Compare usable without metadata and with invalid metadata.
- Disable writes during unresolved duplicate or volume-identity conflicts while retaining read-only inspection.
- Preserve keyboard access, focus return, error announcements, and usable layouts at the supported minimum window size.

### Disposable-media validation

On scratch FAT32 and exFAT cards:

1. Create metadata and verify exact bytes by reopening the file outside ROMnomicon.
2. Remove and reinsert the card under a different drive letter; verify the friendly name returns.
3. Edit the metadata and verify the old valid file survives a simulated interrupted update.
4. Clone `.romnomicon/card.json` to a second scratch card and verify duplicate-ID blocking and both resolution paths.
5. Confirm the record survives Compare, ROM upload/download, BIOS upload, unlisted-ROM preview/removal, and safe eject.
6. Verify a generic removable USB reader can be recognized through a valid card record while fixed internal storage cannot.

Do not use an owner's only copy of a card or data for write-path validation.

## Acceptance criteria

The feature is complete when:

1. Registering a card creates `.romnomicon/card.json` on the selected mounted SD volume; edits preserve `cardId` and `createdAt`, and successful uploads update `lastSyncedAt`.
2. Reinserting that volume under another drive letter restores its friendly card and device presentation.
3. Cards remain fully usable without metadata.
4. The app distinguishes portable `cardId`, backend-managed `deviceId`, and live Windows volume identity.
5. Duplicate IDs, reformats/clones, invalid records, unsupported versions, stale edits, and swapped volumes fail safely with actionable messages.
6. Metadata writes are staged, verified, revision-checked, and do not damage a previous valid record on failure.
7. Existing ROM, BIOS, removal, and eject safeguards are preserved.
8. Automated tests and disposable FAT32/exFAT checks cover the failure and conflict paths above.
9. User documentation explains that the record describes the mounted volume and does not prove unseen partitions, installed firmware, or the physical device without owner confirmation.
