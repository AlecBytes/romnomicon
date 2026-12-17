# Compare artwork transfer options

**Status: Implemented in the current working tree; retained as design and acceptance context.** This notice does not claim release or physical-media validation. The introductory description of the previous list-only behavior is historical. See [current Compare behavior](../features/compare.md#compare-and-copy), [artwork architecture](../architecture/artwork.md#artwork), and [testing](../TESTING.md#artwork).

## Outcome

Let the user choose which stored artwork to send with a ROM transfer to the selected SD card. Compare currently takes the artwork type from the saved ROM list. The proposed **Transfer options** group gives the user a per-transfer choice alongside **SD card firmware** and **Include BIOS**.

## Compare controls

Place **SD card firmware** first, followed by an **Artwork to transfer** dropdown and **Include BIOS**. Keep the existing conditional BIOS destination controls with the checkbox. The firmware and artwork controls must be usable with BIOS off. Give the firmware selector a neutral empty label such as **Unspecified**. Stack labeled controls at narrow widths and use their visual order for keyboard navigation.

| Artwork to transfer | Effective behavior |
| --- | --- |
| **Firmware default** | Initially selected. Use the firmware's documented preferred media type. For unspecified firmware or a profile without a documented preference, use 2D box art. |
| **Use list setting** | Use the selected list's saved type, including **No artwork**. A legacy list with no saved value resolves to 2D box art. |
| **2D box art**, **Screenshot**, **Title screen**, **3D box art**, **Cartridge art**, **Logo** | Offer each as its own option using the existing media labels. Use exactly the chosen type. |
| **No artwork** | Omit artwork from combined transfers and disable artwork-only upload. ROM comparison and uploads remain available. |

For the two indirect choices, show the resolved media type next to the selector. When using the app fallback, display **Using 2D box art · app fallback**. A missing local image is a per-ROM **Missing locally** result. Continue eligible ROM transfers without substituting another image or contacting a scraper.

Start at **Firmware default** when the selected card identity or list changes. Preserve the selection through refresh and upload completion for the same card and list. Editing this control applies only to Compare. Keep the saved list preference and scraper settings independent.

## Implementation handoff

1. **Resolve the choice in Rust.** Introduce a typed transfer artwork choice covering firmware default, list setting, the six existing media types, and none. Resolve it against the selected firmware and list to an optional artwork kind and a reason the UI can display. Keep firmware preference rules in the Rust core and cite the upstream source beside each explicit mapping. Where the firmware only specifies image paths, dimensions, or format, use the app fallback. In particular, MinUI's export layout alone establishes no preference for image content.
2. **Carry the choice through every entry point.** In the Tauri comparison, artwork preview, and copy paths, replace the direct dependency on `artwork::list_kind` with the shared resolver. Include the choice in both the `compare_folders` invocation and the copy request. Return the resolved choice for presentation. Use the same resolution for a single row, a whole-list upload, and artwork-only upload for matching ROMs already on the card.
3. **Bind the review to the selection.** On artwork or firmware change, invalidate old artwork results and pending transfer approvals, including any in-flight preview that completes late. Require fresh results before enabling upload. At execution, revalidate the effective kind, reviewed destination, image digest, and card identity. Continue using the existing card layout, resizing, conflict handling, verified writes, and no-replacement safeguards. BIOS additions retain their separate review and upload action.
4. **Update Angular presentation.** Replace the list-based artwork label in the Compare result row with the effective media label. Keep availability, counts, action enablement, and the review consistent with that type. Disable editing while a transfer is running. For **No artwork**, avoid presenting missing-image warnings.

## Acceptance checks

- Use distinct synthetic box-art and screenshot images for the same ROM and a list set to **Screenshot**. Select a firmware with no documented preference. Verify the default hint, Compare result, review, and copied bytes all identify box art. On a fresh fixture, switch to **Use list setting** and verify all four identify the screenshot.
- Exercise every explicit type, legacy lists, lists saved with **No artwork**, and the direct **No artwork** choice. Cover missing local art and an existing differing card image. Confirm eligible ROMs copy and existing files survive.
- Cover single-row, whole-list, and artwork-only uploads. Verify Compare writes nothing. Toggle BIOS in both artwork-enabled and artwork-disabled scenarios and confirm only separately approved BIOS additions can be written.
- Change firmware or artwork after preview and swap cards at the same drive letter. Verify stale results and approvals cannot authorize a write. Check refresh retains the choice for the same target and changing card or list resets it. For MinUI, verify the existing sized PNG and launcher-relative path with an explicitly selected type.
- Check keyboard order, visible labels, and wrapping at 1050 × 760 and 760 × 560. Update the [feature reference](../FEATURES.md) and [testing plan](../TESTING.md) when shipping the behavior.
- After implementing the feature, run `cargo test --workspace --locked` and `npm.cmd run build`. Use synthetic files for automated write tests. When the owner needs a Windows executable to try the updated Compare page, run `npm.cmd --silent run release` and share the verified path.
