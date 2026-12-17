# Architecture decision records

These retrospective records carry forward the project’s established decisions and owner constraints. Each links to the specification, issue, or implementation that supports it. Recorded dates refer to the cited events. ADR numbering follows this index.

## Records

- [0001 Portable managed library](0001-portable-managed-library.md)
- [0002 Backend-owned additive Compare](0002-compare-sessions.md)
- [0003 Separate previews for destructive operations](0003-destructive-previews.md)
- [0004 Card identity, registry and firmware](0004-card-identity.md)
- [0005 Desktop and demo backend boundary](0005-native-and-demo-boundary.md)
- [0006 Bundled cartridge metadata and local disc reference data](0006-reference-data.md)
- [0007 Portable gamer identity and local assignments](0007-gamer-identity.md)
- [0008 Save discovery, manifests and history](0008-save-backups.md)
- [0009 Conservative restore, automation and retention](0009-save-restore-retention.md)
- [0010 Reviewed MinUI setup](0010-minui-setup.md)
- [0011 Abandoned custom ROM naming](0011-custom-naming.md)
- [0012 Explicit BIOS and artwork transfers](0012-bios-and-artwork.md)
- [0013 Public Beta and demo distribution](0013-distribution.md)
- [0014 Shared presentation conventions](0014-presentation.md)

## Maintenance

Review the relevant ADRs before making a consequential change to architecture, data ownership, safety boundaries, or distribution policy. Add a numbered ADR for a new consequential decision. Record status, context, the decision, documented alternatives, consequences, and evidence. Mark retrospective or inferred reasoning and leave unsupported dates or rationale unstated.

When a decision changes, write a successor, link both records and mark the old decision superseded. Keep routine fixes in issues and update current behavior in the relevant feature and architecture documents. Plans state their status and track design work. ADRs record decisions and their consequences.
