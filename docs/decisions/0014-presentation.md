# 0014 Shared presentation conventions

**Status** Accepted. Retrospective record.

## Context

Common theme roles and formatting keep views consistent, and Library display preferences have independent scopes.

## Decision and consequences

### Shared Sweetie 16 roles and pixel-styled components

Preserve established appearance across views and overlays; Retro Vibes is the light default and Retro Emo is the dark pairing.

[Appearance](../architecture/appearance.md#presentation-and-appearance), [settings](../features/settings.md#settings).

### Independent Library display preferences

Library can select separate artwork for listings and Details, display confirmed reference names, and remember the last system per library.

[Settings](../SETTINGS_PLAN.md#library), [implementation plan](../plans/library-display-settings.md).

### Decimal byte sizes from one shared formatter

Card capacities are sold in decimal units, so every page shows sizes the same way (cleanup pass, 2026-12-08).

`src/ui-shared.ts`, [project layout](../DEVELOPMENT.md#project-layout).
