# SD Card Metadata

## Status

Implemented. The current behavior and full schema are in the [card metadata specification](CARD_METADATA_FEATURE.md). Deviations from this request, decided on 2026-11-30:

- Legacy migration is out of scope. `roms-curator.txt` is ignored rather than imported or removed; the owner deletes old files manually. The **Legacy Migration** section below is not implemented.
- `firmware` stores a BIOS firmware profile ID (`onion`, `allium`, `minui`, `tortos`, `adam`, `generic`) or `null`.
- `device` is an object (`id`, `name`, `variant`) or `null`, preserving the backend-generated device ID and variant. The existing `slot`, `role`, `romRoot`, and `notes` fields are kept.
- Card selection and volume identity remain Windows-only; the core read/write path is cross-platform.

## Overview

ROMnomicon stores persistent metadata on managed SD cards, allowing the application to identify individual cards, retain their configuration, and support future card-specific features regardless of drive letter or mount location.

Replace the legacy `roms-curator.txt` file with a dedicated ROMnomicon metadata directory and JSON configuration file.

## File Structure

```text
SD Card/
├── .romnomicon/
│   └── card.json
├── Roms/
└── ...
```

The `.romnomicon` directory is reserved for application-managed metadata and provides a location for future functionality without cluttering the SD card root.

## Card Metadata

Example `card.json`:

```json
{
  "schemaVersion": 1,
  "cardId": "550e8400-e29b-41d4-a716-446655440000",
  "name": "My Miyoo Mini Flip",
  "device": "Miyoo Mini Flip",
  "firmware": "MinUI",
  "createdAt": "2026-11-30T00:00:00Z",
  "lastSyncedAt": null
}
```

| Field | Description |
|---|---|
| `schemaVersion` | Metadata schema version for future migrations. |
| `cardId` | Persistent, unique UUID identifying the card. |
| `name` | User-defined SD card name. |
| `device` | Associated handheld device. |
| `firmware` | Associated firmware or operating system profile. |
| `createdAt` | UTC timestamp of card registration. |
| `lastSyncedAt` | UTC timestamp of the last successful synchronization. |

Preserve any additional relevant fields from the existing SD card metadata implementation.

## Functional Requirements

- Automatically create `.romnomicon/card.json` when registering a new SD card.
- Generate a unique card ID during initial registration.
- Recognize previously registered SD cards regardless of drive letter or mount location.
- Load existing card metadata when an SD card is selected.
- Persist changes to card configuration.
- Update the synchronization timestamp after a successful synchronization.
- Preserve the card ID and creation timestamp when updating metadata.
- Support Windows, macOS, and Linux.
- Handle missing, invalid, or unsupported metadata gracefully.
- Write metadata safely to minimize corruption during interrupted operations.

## Legacy Migration

When a legacy `roms-curator.txt` file is detected:

- Import its existing metadata.
- Generate any required missing fields.
- Create `.romnomicon/card.json`.
- Remove the legacy file only after successfully writing and validating the replacement.

## Future Extensibility

The `.romnomicon` directory may eventually contain:

- `manifest.json` — installed ROMs, BIOS, and artwork inventory.
- `sync-history.json` — synchronization history.
- `preferences.json` — card-specific preferences.
- Additional device-specific configuration.

These files are outside the scope of the initial implementation.

## Acceptance Criteria

- Newly registered SD cards contain a valid `.romnomicon/card.json` file.
- Previously registered cards retain their identity and configuration.
- Changing the drive letter or mount location does not affect card identification.
- Existing legacy metadata is successfully migrated.
- Metadata errors do not crash the application or overwrite unrelated SD card content.
- Existing SD card management functionality continues to work.
