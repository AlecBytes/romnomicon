# 0010 Reviewed MinUI setup

**Status** Accepted. Retrospective record.

## Context

Supported Miyoo devices need a repeatable install and customization workflow using an app-owned kit.

## Decision and consequences

### A MinUI page sets up Miyoo Mini Plus and Mini Flip cards from an app-owned kit (owner request, 2026-12-09)

A deliberate firmware-specific workflow. The owner's release, collections, images, `map.txt` files, extra tools and boot logos are imported once into app data, so setup does not depend on external paths. Every card change is a backend-owned, previewed plan that only adds files, replaces listed files whose hash is unchanged and renames tool folders; nothing is deleted. The ROM folder layout keeps the owner's numbered names with the stock emulator tags, and existing differently named folders are used, not renamed.

[MinUI card setup](../features/minui.md#minui-card-setup), [architecture](../architecture/minui.md#minui-card-setup).

### MinUI defaults are built into the app; card import removed (owner request, 2026-12-09)

The original card-derived defaults were superseded by original examples in #50. The owner can override and reset each one on the page, and can download any `map.txt`. Import from a reference card was removed because the folder import and the defaults cover it. Each imported release is kept, and the newest becomes the default.

[MinUI card setup](../features/minui.md#minui-card-setup), [architecture](../architecture/minui.md#minui-card-setup).

### MinPoke removed from the MinUI defaults; Extra tools hidden (owner request, 2026-12-09)

MinPoke will become an mGBA ROM instead of a MinUI tool. The bundled `MinPoke.pak` (still on the owner's H:\ card) and its default keep-list entry were removed, and the Extra tools step is hidden behind `showExtraTools` in `src/minui-page.ts`. The add, replace and remove commands for extra tools stay, so the step can return without backend work.

[MinUI card setup](../features/minui.md#minui-card-setup).

### MinUI layout: Sega 32X and Sega CD under the MD tag, no Atari 2600

The owner asked to add `09) Sega 32X (MD)` and `10) Sega CD (MD)` and skip Atari 2600 (2026-12-09). MinUI 20251127-1 has no emulator for these systems on the Miyoo Mini; its MD pak runs PicoDrive, which also emulates 32X and Sega CD, but this is not yet confirmed on a device.

[MinUI card setup](../features/minui.md#minui-card-setup).

### MinUI `map.txt` files are placed as they are

The owner asked only to put their existing `map.txt` files in place during setup (2026-12-09). This does not reintroduce custom naming: ROM files, managed names and the app's display names are unchanged.

[MinUI card setup](../features/minui.md#minui-card-setup), [abandoned custom naming](../DECISIONS.md#historical-checkpoints-and-document-maintenance).

## Related history and supersession

Bundled original examples superseded card-derived defaults. Check the feature guide for device validation limits.

## Implementation and issue evidence

[MinUI core](../../core/src/minui), [MinUI commands](../../src-tauri/src/minui.rs) and [issue #50](https://github.com/AlecBytes/romnomicon/issues/50).
