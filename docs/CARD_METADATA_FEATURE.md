# Portable SD card metadata

## Status

Implemented. The legacy `.rom-curator-card.json` migration described below remains deferred; current cards use `roms-curator.txt` directly.

## Goal

Let an owner give each managed SD card a stable identity and friendly name that travel with the card. When the card is inserted later, ROMnomicon should be able to show which physical handheld, slot, and purpose the owner assigned to it even if Windows gives it a different drive letter.

The metadata supplements Windows volume identity. It does not replace the existing live-volume revalidation used before scans, copies, removals, BIOS uploads, or ejection.

## Non-goals

- Do not change the Windows volume label automatically. Some firmware requires a particular label or no label.
- Do not treat folder names, a volume label, capacity, or firmware files as proof of the physical handheld.
- Do not require metadata before Compare or the existing transfer features can be used.
- Do not inventory every ROM, BIOS file, save, or partition in this file.
- Do not write timestamps or other changing observations merely because a card was scanned.
- Do not claim that one Windows-mounted volume represents every partition on a physical card.

## File location and encoding

- Filename: `roms-curator.txt`.
- Location: the root of the Windows-mounted volume selected as the SD card, not inside the ROM directory.
- Encoding: UTF-8 without a required byte-order mark.
- Content: pretty-printed JSON followed by one newline.
- Maximum size accepted or written: 64 KiB.
- The file must be a normal file. Reject symlinks, junctions, reparse points, directories, and other special files.
- Filename matching is case-insensitive on Windows, but saving always uses the canonical lowercase filename.

The `.txt` name keeps the record visible and easy to open, while JSON provides unambiguous parsing, escaping, schema validation, and compatibility with Rust Serde and the app's existing JSON settings.

## Version 1 schema

Example:

```json
{
  "format": "roms-curator-card",
  "schemaVersion": 1,
  "cardId": "cc321f17-b8d6-4815-abd6-6f767c35ec83",
  "cardName": "RG280V Silver INT",
  "deviceId": "f2895748-0d18-4a52-a723-1e63cfe2a504",
  "deviceName": "Anbernic RG280V",
  "deviceVariant": "Silver",
  "slot": "int",
  "role": "system-and-games",
  "firmware": "OpenDingux",
  "romRoot": "ROMS",
  "notes": "Primary card because the EXT slot is faulty."
}
```

All properties must be present when ROMnomicon writes version 1. Empty strings are valid for optional owner-entered text. JSON `null` is not used in version 1.

| Property | Rules | Meaning |
| --- | --- | --- |
| `format` | Must equal `roms-curator-card` | Prevents an unrelated text file from being accepted as card metadata. |
| `schemaVersion` | Integer `1` | Selects the validation and migration rules. |
| `cardId` | Canonical lowercase UUID | Stable, app-generated identity for this managed card record. |
| `cardName` | Required, 1-120 characters | Owner-facing name shown in card selectors. |
| `deviceId` | Optional backend-generated canonical lowercase UUID; legacy identifiers remain readable | Stable hidden identifier shared by cards belonging to one physical handheld. Owners select a named device rather than entering this value. |
| `deviceName` | Optional, 0-120 characters | Human-readable manufacturer and model. |
| `deviceVariant` | Optional, 0-80 characters | Color, owner, serial suffix, or other distinguishing description. |
| `slot` | Enum listed below | Slot in which the owner intends to use the card. |
| `role` | Enum listed below | Purpose assigned by the owner. |
| `firmware` | Optional, 0-120 characters | Owner-confirmed firmware name. Leave empty when unknown. |
| `romRoot` | Optional safe relative path | ROM root relative to the mounted volume, such as `ROMS`, `Roms`, `Games`, or `Emus/roms`. |
| `notes` | Optional, 0-1000 characters | Short owner notes. This is not a general log. |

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

Text fields must not contain control characters other than JSON's escaped representation of a tab in `notes`. ROMnomicon should normalize carriage returns and newlines entered in Notes to spaces before saving.

`romRoot` must be empty or a normalized volume-relative path. Reject absolute paths, drive prefixes, UNC paths, `.` or `..` components, empty interior components, alternate-data-stream syntax, and paths that escape the selected volume. Use `/` as the serialized separator. The referenced directory may be absent while editing, but the UI must report that status and existing Compare behavior must still require a valid ROM folder before comparison.

Unknown properties in a supported schema are rejected rather than silently discarded. A higher `schemaVersion` is preserved but not interpreted or overwritten.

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

Store portable fields in `roms-curator.txt`. Store machine-specific observations in the existing application-data area, keyed by `cardId`:

- last accepted Windows volume identity;
- last-seen drive root and volume label for display and diagnostics;
- locally remembered card-specific firmware or BIOS selections that are not part of version 1;
- conflict state needed to prevent an unsafe write.

Drive letters, Windows volume GUIDs, reader identifiers, free space, capacity, and last-seen timestamps must not be written into the portable file.

Local settings writes must remain atomic and backward compatible when the card-record collection is absent. Do not remove or reinterpret existing ROM-list profiles or folder mappings.

## Detection and display

On **Refresh**:

1. Enumerate candidate mounted SD volumes using the existing native detection.
2. Read `roms-curator.txt`, if present, with no write access.
3. Validate the file before using any field for display or behavior.
4. Detect duplicate `cardId` values across all mounted candidates.
5. Combine valid portable metadata with current Windows observations for the UI.

A valid marker may also qualify a Windows-removable generic USB volume as a card candidate when its storage descriptor does not explicitly say SD and no root `Roms` folder exists. This fallback requires all of the following:

- Windows reports removable media;
- the marker is a regular file and passes the complete schema validation;
- the volume is mounted and readable.

Do not allow the marker fallback for fixed internal disks.

Preferred selector labels:

- Named card: `RG280V Silver INT — Anbernic RG280V (E:)`
- Name without device: `Miyoo Games — SD2 (F:)`
- No valid metadata: retain the current volume-label/drive-letter presentation.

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
- preview the exact target path and make clear that saving writes one small file to the mounted card.

### Card with valid metadata

Show the current values and **Edit card details**. Keep `cardId` visible but read-only, with a separate copy action if useful. Saving changes requires an explicit button and must not happen on scan, selection, comparison, app exit, or field blur.

### Invalid or unsupported metadata

Show the filename and validation error. Preserve the file byte-for-byte. Do not fall back to overwriting it through the normal editor. The owner may correct it outside the app or deliberately choose **Save a replacement** after a warning and a preview. Replacement of an invalid file must not be part of the first implementation unless it receives its own tested confirmation flow.

### Owner-entered versus detected facts

Label inferred ROM roots and firmware as **Suggested** until saved. Do not infer `deviceId`, `deviceName`, `deviceVariant`, or `slot` from folder layout alone. The backend generates `deviceId`; the owner assigns the named device association. A saved value is owner-assigned metadata, not independent proof that the hardware or firmware was detected.

## Read and write behavior

Reading metadata is always inspection-only. Compare must remain usable when the marker is absent, invalid, or unsupported, subject to its existing ROM-folder requirements.

Creating or updating metadata is a distinct explicit card write. The backend must:

1. acquire the same exclusive card-operation coordination used for other card activity;
2. revalidate the selected root and the Windows volume identity;
3. reject duplicate-ID and changed-identity conflicts that have not been resolved;
4. re-read the existing marker and compare it with the revision shown in the editor;
5. validate the complete proposed record and serialized size;
6. check available space;
7. write a uniquely named partial file on the same volume;
8. flush, close, reopen, and verify the exact bytes and parsed record;
9. publish the canonical filename without replacing an unexpected file;
10. for an approved update, replace only the exact revision that was edited;
11. remove the owned partial file after success or a verified safe failure;
12. re-read the published marker and refresh the card selector.

Do not truncate the existing file in place. A disconnect, cancellation, publication conflict, or verification failure must leave the previous valid marker intact whenever it existed. If ownership of a partial file cannot be established, leave it and report its path rather than deleting it.

After the marker has been published and verified, a failure to recheck the Windows volume identity, save the local card-to-volume binding, or refresh the UI is reported as a partial success: close the editor, state that the portable card details were saved, and show the follow-up warning. Do not retry the card write or present the whole save as failed.

The existing card identity and path checks remain required for ROM, BIOS, removal, and eject operations. A matching `cardId` must not weaken them.

## Interaction with existing features

- Card metadata is optional. Do not require registration to compare, copy, remove, upload BIOS, or eject unless a separate future decision changes that policy.
- Ignore `roms-curator.txt` during ROM-system discovery, artwork lookup, BIOS inventory, list creation, and unlisted-ROM removal.
- Protect the marker and any currently owned partial marker from removal workflows.
- `romRoot`, when valid and present, becomes the first ROM-root candidate. If it is missing or stale, report it and continue with the existing discovery or folder-picker flow; do not silently rewrite the marker.
- The owner-selected firmware may preselect the matching BIOS profile, but the user can change that session's BIOS choice without silently editing the portable file.
- Ejection must wait for an in-progress metadata save just as it waits for scans and other card operations.

## Compatibility with the earlier checkpoint

The `card-settings-checkpoint` branch used `.rom-curator-card.json` with a UUID and richer card settings. The new implementation may reuse its validated parsing, revision checking, bounded reads, firmware evidence, and staged publication ideas, but the released format in this specification is `roms-curator.txt` with schema version 1.

If a legacy `.rom-curator-card.json` is found:

- read it only as a migration source;
- do not modify or delete it automatically;
- show a one-time migration preview;
- generate `roms-curator.txt` only after explicit approval;
- preserve the legacy UUID when it is valid and no duplicate conflict exists;
- map only fields defined by version 1 and require review of the result.

Migration can be deferred from the first implementation. If deferred, the legacy file is ignored by normal current-version behavior and the limitation is documented.

## Backend and frontend boundaries

- Rust core: schema types, validation, safe relative-path rules, bounded parsing, duplicate-ID analysis, revision calculation, and the staged verified write operation.
- Tauri layer: mounted-volume enumeration, local settings persistence, operation coordination, volume-identity binding, and commands exposed to the frontend.
- Angular frontend: card labels, setup/editor/conflict dialogs, suggestions and evidence, validation messages, and explicit confirmation state.

Do not duplicate schema validation in TypeScript as the authority. Frontend validation may improve feedback, but Rust must validate every read and write independently.

Suggested command shapes may differ to fit the implementation, but the boundary should support:

- listing mounted cards with optional validated metadata status;
- inspecting one selected card and returning its marker revision;
- saving a proposed record against the selected volume identity and expected revision;
- assigning a new ID during explicit conflict resolution.

## Tests

### Rust unit and fixture tests

- Parse the complete version 1 example and round-trip it deterministically.
- Reject malformed JSON, wrong `format`, missing fields, duplicate JSON properties, invalid UUIDs, unsupported schema versions, unknown properties, control characters, oversized values, and files over 64 KiB.
- Accept Unicode owner-facing names and notes.
- Validate every `slot` and `role` enum value and reject unknown values.
- Accept safe nested `romRoot` values and reject absolute, prefixed, traversal, alternate-stream, empty-component, and separator-confusion cases.
- Reject links and reparse points for the marker and referenced write locations.
- Detect duplicate IDs across two mounted-volume fixtures without choosing a winner.
- Confirm that a stale revision, swapped volume identity, changed file, or unexpected destination blocks save.
- Simulate cancellation, disconnect, insufficient space, short write, verification mismatch, and publication conflict. Preserve the old marker and clean only owned partial files.
- Confirm that unrelated ROM and BIOS operations ignore and protect the marker.

### Settings and compatibility tests

- Load old app settings with no card-record collection.
- Persist a card's accepted Windows identity without changing ROM lists, appearance, library paths, or folder mappings.
- Reinsert the same fixture under a different drive letter and resolve it by `cardId` plus revalidated volume identity.
- Warn when the same ID appears with a different identity; verify both resolution choices.
- Verify that a fixed internal disk with a copied marker is not offered as an SD card.
- Test the optional legacy-marker migration without modifying the legacy file.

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
4. Clone the marker to a second scratch card and verify duplicate-ID blocking and both resolution paths.
5. Confirm the marker survives Compare, ROM upload/download, BIOS upload, unlisted-ROM preview/removal, and safe eject.
6. Verify a generic removable USB reader can be recognized through a valid marker while fixed internal storage cannot.

Do not use an owner's only copy of a card or data for write-path validation.

## Acceptance criteria

The feature is complete when:

1. An owner can explicitly create and edit `roms-curator.txt` on a selected mounted SD volume.
2. Reinserting that volume under another drive letter restores its friendly card and device presentation.
3. Cards remain fully usable without metadata.
4. The app distinguishes portable `cardId`, backend-managed `deviceId`, and live Windows volume identity.
5. Duplicate IDs, reformats/clones, invalid records, unsupported versions, stale edits, and swapped volumes fail safely with actionable messages.
6. Metadata writes are staged, verified, revision-checked, and do not damage a previous valid record on failure.
7. Existing ROM, BIOS, removal, and eject safeguards are preserved.
8. Automated tests and disposable FAT32/exFAT checks cover the failure and conflict paths above.
9. User documentation explains that the record describes the mounted volume and does not prove unseen partitions, installed firmware, or the physical device without owner confirmation.
