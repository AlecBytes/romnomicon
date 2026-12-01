# SD Cards — Master/detail redesign (Option B)

**Status:** Approved design; implementation pending.  
**Tracking:** [Issue #7](https://github.com/AlecBytes/romnomicon/issues/7).  
**Related:** [SD Cards and Compare](SD_CARDS_AND_COMPARE_FEATURE.md), [portable metadata](CARD_METADATA_FEATURE.md), issues #4 and #5.

## Objective

Replace the current repeated, tall card rows and vertical action stacks with a persistent card navigator and one selected-card detail workspace. Optimize for frequent SD card operations while keeping the existing functionality and safety policy intact. This is a presentation redesign, not a backend or schema redesign.

## Approved layout

Illustrative desktop wireframe (sample data only):

```text
 SD Cards                                  [Refresh]
 3 registered · 2 connected
 ┌───────────────────────┬─────────────────────────────────────────┐
 │ Search cards…         │ Miyoo Mini Flip        Connected · E:  │
 │                       │ Miyoo Mini Flip · MinUI                 │
 │ CONNECTED (2)         │ [Compare] [Open folder] [Eject] […]     │
 │ > Mini Flip          │                                         │
 │   MinUI · E:          │ STORAGE                                 │
 │   GKD Pixel 2         │ 38 GB used / 64 GB   26 GB available    │
 │   TortOS · F:         │ [████████████░░░░░░░░]                  │
 │                       │                                         │
 │ UNREGISTERED          │ DEFAULT ROM LIST                        │
 │   USB volume · G:    │ [Kids Collection                  v]    │
 │                       │                                         │
 │ DISCONNECTED (1)      │ CONFIGURATION                           │
 │   Mini Plus           │ Handheld      Miyoo Mini Flip           │
 │   OnionOS             │ Firmware      MinUI                     │
 │   Last seen Nov 27    │ Slot / role   Single / System + ROMs    │
 │                       │ ROM folder    Roms                      │
 │                       │ Registered    Nov 29, 2026              │
 │                       │ Last upload   Nov 30, 2026              │
 │                       │ Notes         …                         │
 └───────────────────────┴─────────────────────────────────────────┘
```

### Navigator

- Target width 280–320px on desktop; detail workspace fills remaining space. Maintain a usable minimum width and stack at narrow breakpoints without horizontal page overflow.
- Page-level Refresh and registered/connected summary; counts represent the unfiltered overview.
- Search by card name, device/variant, firmware, drive letter and status, case-insensitively. Group matching rows into Connected, Unregistered and Disconnected. Surface duplicate, changed identity and unreadable marker states distinctly, within their appropriate mounted group; do not mislabel them as healthy registered cards. Optional status filtering may be incorporated if it adds value without clutter.
- Rows are compact and keyboard accessible; show card name, firmware and live drive letter where present, status and optional existing drive icon. Offline rows show last seen, clearly distinguished from live drive information.
- Highlight selected row and maintain selection by current stable card-view identity, not display name, array index or drive letter alone. When a mutation changes its key, reconcile using the validated result/identity; never guess that a different card is the same one.
- On entry, respect the existing Compare-to-SD Cards focus handoff, otherwise select the first connected registered card, then a mounted candidate, then an offline card. Preserve selection on refresh if present; if removed or filtered out, choose a deterministic visible fallback or show an explicit empty state. Preserve keyboard focus where feasible.
- Provide useful no-cards, no-search-results, loading and failed-refresh states; no background firmware scan.

### Selected card workspace

- Header: card name, device/variant, firmware and version if known, state and live drive letter when mounted. Display prominent contextual warnings immediately below the header.
- Actions use the existing handlers and predicates. Compare is primary for a healthy connected registered card; Open folder and Eject are visible secondary actions. Overflow is labeled (accessible name) and contains Edit details, Import from SD and Forget card as permitted. Keep destructive Forget visually separated in the menu. Use existing confirmation dialogs.
- Storage: used, free and total capacity with one progress bar when data exists. Distinguish last-known offline values and unknown values; no fabricated zeroes. Use the current formatter and underlying bytes.
- Default ROM list: existing select, summary and warnings; preserve ability to assign locally while disconnected and current handling of missing/archived lists or no active library. Do not change storage or card metadata on list assignment beyond existing behavior.
- Configuration: handheld, variant, firmware/version, slot, role, ROM folder, registration date, last successful upload, notes and last-seen observations as applicable. Do not show metadata that is not available as detected fact; preserve existing date semantics and editor behavior.
- Keep details visually grouped, not a new multi-tab interface. Reserve conceptual space for future tabs but do not add placeholders or dead controls.

## State and action matrix

| Card state | Main workspace | Action treatment |
| --- | --- | --- |
| Connected, registered, healthy | Full details and live storage | Compare primary; Open folder and Eject visible; Edit details, Import from SD, Forget in menu |
| Disconnected, registered | Last-known storage/details and local default list assignment | No mounted actions or portable edits; Forget remains available |
| Mounted, unregistered | Drive/storage and registration explanation | Register primary; preserve existing Compare, Explorer, Import and Eject availability |
| Duplicate ID | Prominent conflict warning | Existing Assign a new ID action prominent; keep existing safe read/navigation actions and native write restrictions |
| Changed volume identity | Prominent conflict warning | Existing This is the same card and Treat as a new card actions prominent; preserve confirmation and existing restrictions |
| Invalid/unreadable marker | Prominent error and preservation notice | Preserve existing allowed actions and restrictions; no automatic overwrite |
| Missing ROM root | Prominent warning with configured path | Direct route to Edit details when allowed; preserve existing Compare validation |

The existing action predicates and native safety checks are authoritative if the matrix is less specific. Keep all currently available operations discoverable, and suppress/disable unavailable operations appropriately. Preserve existing busy coordination, no-overwrite behavior, volume identity revalidation, and exact confirmation behavior for multi-slot reader ejection and forgetting a local registration. Forget does not remove card ROMs or its portable marker.

## Registration and navigation

- Reuse existing registration and Edit details dialogs, including existing device association, custom ROM root selection, version, notes and validation.
- At initial registration only, offer Scan Card or Manual Registration. The scan is opt-in and read-only; preserve progress, cancellation, scan evidence and review before save. Never scan on selection, refresh, reconnection or editing.
- Compare opens the existing page with the chosen card and its valid default list prefilled; no transfer starts automatically.
- Import from SD opens the existing reviewed Setup flow. Open folder invokes existing Explorer integration; Eject invokes existing safe native ejection.
- Refresh reconciles the view; ejected registered cards remain visible offline; forgetting a mounted card may return it to an unregistered state under existing registry rules.

## Implementation guidance

Review current `src/sd-cards.html`, `src/sd-cards.ts`, `src/cards-shared.ts`, `src/styles.css`, `src/retro-themes.css`, and the app's existing Compare/Setup navigation. The initial review was at main commit `95f6d61`; recheck current code before changes.

Keep the Angular component's current handlers and event outputs; introduce only presentation state and derived filtering/grouping/selection as needed. Reuse existing theme variables, typography, buttons and dialogs; do not hardcode a new palette. Maintain current theme support and responsive layout. Use semantic controls, explicit labels, visible focus, accessible menu behavior (including Escape and focus return), status text rather than color alone, and screen-reader announcements for operations. Avoid nesting interactive controls within a row button.

## Acceptance criteria and test plan

- [ ] Desktop master/detail layout and narrow stacked layout are readable in every existing theme.
- [ ] Search, groups, selection, refresh, empty states and focus handoff behave as specified with multiple cards.
- [ ] Healthy registered, disconnected, unregistered, duplicate, changed identity, invalid-marker and missing-root states retain current functionality and warnings.
- [ ] Existing default-list assignment, including offline/missing-list/no-library states, works without unintended writes.
- [ ] Registration supports manual and explicit Scan Card only; scan cancellation/review and editing continue to work.
- [ ] Compare, Open folder, Import from SD, eject (including multi-slot confirmation), forget and identity conflict resolution retain existing safety and navigation semantics.
- [ ] Selection/focus is reconciled after registration, refresh, eject, forget and card identity changes; stale selection cannot target another volume.
- [ ] Keyboard navigation, menu focus and accessible labels work; disabled/busy controls do not initiate duplicate actions.
- [ ] Run the Angular build and applicable tests; add/update a manual UI test checklist under testing/UI and relevant feature documentation. Exercise native operations only on disposable test media; record any untested physical scenarios.

## Out of scope

New ROM/BIOS/save/collection/history tabs, card health, firmware rescanning for registered cards, scan history, auto-refresh/device events, new transfer or deletion actions, new backend commands, changes to portable metadata or local registry schemas. No repository-wide theme redesign.

## Delivery

Implement in a separate feature branch and PR that references `Closes #7` only after acceptance criteria are met. This documentation PR does not close the implementation issue.
