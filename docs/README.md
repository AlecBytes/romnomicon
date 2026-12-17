# ROMnomicon documentation

Use [AGENTS.md](../AGENTS.md) for task routing, safety boundaries and validation requirements. The [project README](../README.md) introduces the app.

## Current behavior and implementation

| Task | Feature spec | Architecture |
| --- | --- | --- |
| Setup, imports and Library | [Managed library](features/managed-library.md) | [Import flow](architecture/library-import.md), [persistence](architecture/persistence.md) |
| ROM Lists | [List management](features/rom-lists.md) | [Subsystem boundaries](ARCHITECTURE.md#subsystem-boundaries) |
| Card registration, firmware and eject | [SD Cards](features/sd-cards.md) | [Card operations](architecture/card-operations.md) |
| Compare, upload and remove unlisted ROMs | [Compare](features/compare.md) | [Sessions and transfers](architecture/compare.md) |
| Gamer profiles and saves | [Gamers](features/settings.md#gamers), [save discovery, backup and restore](features/saves.md) | [Save operations](architecture/saves.md), [persistence](architecture/persistence.md) |
| Artwork and BIOS | [Artwork](features/artwork.md), [BIOS](features/bios.md) | [Artwork](architecture/artwork.md), [BIOS](architecture/bios.md) |
| MinUI setup | [MinUI](features/minui.md) | [Kits and card plans](architecture/minui.md) |
| Settings and Help | [Settings](features/settings.md), [offline Help](features/help.md) | [Presentation](architecture/appearance.md), [persistence](architecture/persistence.md) |

The [feature index](FEATURES.md) and [architecture overview](ARCHITECTURE.md) retain the original section links. For desktop and demo integration, see the [frontend backend boundary](architecture/frontend-backend-boundary.md) and [demo data](DEMO_DATA.md).

## Development, verification and distribution

- [Developer guide](DEVELOPMENT.md) for commands, project layout and Windows builds.
- [Testing plan](TESTING.md) for automated checks, hardware validation boundaries and manual HTML checklists.
- [Demo deployment](DEPLOYMENT.md), [desktop distribution](DISTRIBUTION.md) and [publication readiness](PUBLICATION_READINESS.md).
- [Reference data workflow](REFERENCE_DATA.md) and [reference notices](../reference/NOTICE.md).

## Accepted decisions

The [ADR index](decisions/README.md) records decisions, owner exclusions and supersession. The [original decision categories](DECISIONS.md) link to the applicable records.

## Design history and research

- Read each specification or plan’s status before using it. Start with the [feature design links](FEATURES.md#related-specifications), [implementation history](IMPLEMENTATION_PLAN.md), [SD Cards and Compare specification](SD_CARDS_AND_COMPARE_FEATURE.md), [plans](plans/) and [prototypes](prototypes/).
- Research references cover [firmware detection](references/firmware-detection.md), [save layouts](references/save-layouts.md), [MinUI images](OperatingSystems/MinUI/MinUI-Image-Guide.md) and [MinUI map files](OperatingSystems/MinUI/MinUI-ROM-Map-Reference.md).
