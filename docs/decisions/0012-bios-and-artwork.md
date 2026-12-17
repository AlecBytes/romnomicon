# 0012 Explicit BIOS and artwork transfers

**Status** Accepted. Retrospective record.

## Context

BIOS and artwork are separate from ROM files, with their own discovery and transfer rules.

## Decision and consequences

### Separate BIOS review and upload; reference metadata only

ROM uploads do not implicitly authorize BIOS writes: BIOS is copied only from a reviewed proposal. Since 2026-12-09 (owner request) the proposal also covers ROMs in the comparison that are not on the card yet, and a ROM upload offers its BIOS for review so both copy in one transfer. Identification coverage and firmware placement coverage are separate.

[BIOS architecture](../architecture/bios.md#bios).

### Local artwork storage; provider scraping is explicit

Offline transfers use stored images; missing artwork does not silently trigger provider requests. Compare artwork selection is independent of saved list and scraper preferences.

[Artwork architecture](../architecture/artwork.md#artwork), [transfer options design](../plans/compare-artwork-transfer-options.md).
