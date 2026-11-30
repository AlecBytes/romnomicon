# Library Display Settings

**Status: Implemented.** See [current Settings behavior](../SETTINGS_PLAN.md#library) and [validation scenarios](../TESTING.md#library-display-settings).

## Settings and persistence

Add a **Library** section to Settings using the existing panels and controls.

| Setting | Options | Default |
| --- | --- | --- |
| ROM listing art type | None and existing artwork types | 2D box art |
| ROM Details art type | None and existing artwork types | 2D box art |
| System art type | None, Logo | Logo |
| ROM display names | Canonical | Canonical |
| Artwork fallback | On, Off | Off |
| ROM listing density | Compact, Standard, Comfortable | Standard |
| Remember last system | On, Off | On |

- Add a typed Library display block to local application settings with defaults for absent fields. Save changes immediately through Tauri's atomic settings update and report write errors. Reset restores the seven defaults and clears Library system history in one write.
- Remember explicit system selections per managed-library UUID. On entry, prefer a valid post-import system, then a valid remembered system when enabled, then the first system in display order. Turning remembering off clears history. Validate the active library on writes and keep rapid saves in selection order.

## Library presentation

- Register listing and Details artwork together in a dedicated Library batch keyed by stable ROM IDs. Reuse the existing artwork types, guarded local reads, viewport loader, and decode retry. Resolve the requested type first and, when fallback is enabled, try remaining local types in the existing artwork order. None omits the artwork and its reserved space. Offline browsing uses cached ROM metadata.
- Reuse bundled system logos and scope density changes to the Library table. Standard retains the current row size.
- Display a canonical cartridge stem or disc title only when identification confirms a single strong candidate. Otherwise use the managed filename. Sort by display name and search both display name and managed path. Keep the naming convention extensible and use the managed paths and IDs for all file operations.
- Keep Library display settings independent of ROM Lists, scraper preferences, and SD transfers. Missing artwork never starts a scrape. Update the feature reference, settings documentation, architecture, decision index, and testing plan.

## Verification

- Add automated coverage for defaults, compatibility, persistence and write failures, reset, remembered-system isolation, confirmed naming, and independent artwork slots and fallback. Use synthetic fixtures and verify that other artwork batches and preferences are unaffected.
- Build the Angular app and run the locked Rust workspace tests. Check the Windows UI for restart behavior, post-import precedence, offline browsing, keyboard access, density, collapsed artwork slots, and deferred image reads. Produce and verify the Windows release executable.
