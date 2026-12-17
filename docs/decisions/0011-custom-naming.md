# 0011 Abandoned custom ROM naming

**Status** Accepted exclusion. Retrospective record.

## Context

Canonical names are part of managed import identity. The owner abandoned the separate display and SD-copy naming workflow.

## Decision and consequences

### Canonical filenames and collision suffixes apply only to managed imports

Preserve sources and descriptor references. Custom display naming and renamed SD copies were abandoned by the owner; do not restore them without a request.

[Agent constraints](../../AGENTS.md#essential-constraints), [library behavior](../features/managed-library.md#managed-master-library).

## Related history and supersession

The [project instructions](../../AGENTS.md#essential-constraints) identify `custom-naming-checkpoint` as the historical implementation. Installing existing MinUI map files is a separate [setup decision](0010-minui-setup.md).
