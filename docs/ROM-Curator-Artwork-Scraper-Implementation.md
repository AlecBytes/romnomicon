# ROMnomicon — Native Artwork Scraper

**Document role: Historical implementation and provider design.** Current managed artwork lives under the library's `.romnomicon/artwork`, keyed by entry ID and media type; the app-data/path-keyed store described below is superseded. Compare now has its own transfer artwork choice. Read [current artwork behavior](features/artwork.md#scrape-library-artwork), [architecture](architecture/artwork.md#artwork), and the [transfer options design](plans/compare-artwork-transfer-options.md) before using this background.

**Status:** V1.0–V1.2 implemented. The credential setup described below is historical. Live ScreenScraper uses approved ROMnomicon developer credentials from the [local `.env` file](DEVELOPMENT.md#configure-screenscraper).
**Stack:** Angular + Tauri + Rust
**Scope:** Local master ROM library; on-demand artwork scraping

## Dedicated Art page and offline SD artwork transfers

**Status:** Implemented. The numbered sections below document the initial scraper implementation and provider design.

### Art page and local storage

- Add **Art** to the main navigation. Move scraping controls out of **ROM Lists** and point the existing **Browse artwork** shortcuts to Art. Browse the configured master library by system, search for ROMs, filter by missing artwork type, and scrape one ROM, checked ROMs, a system, or the whole library. Keep progress, cancellation, retries, and manual match review.
- Store artwork in `%APPDATA%\local.romcurator.desktop\artwork`. Keep one image per ROM and artwork type. Key images by library and actual ROM path, including the extension, so different releases and same-stem files can have separate art. An explicitly confirmed refresh replaces only the selected type.
- Add **Import existing artwork**. Preview and copy recognized local images into the app’s artwork store. Import labeled subfolders by type and identify unlabeled thumbnails as 2D box art in the preview. Flag ambiguous matches for review and preserve the original files.

### ROM lists and Compare

- Add an **Artwork type** option to each saved ROM list. Offer all six current types and **No artwork**. Default new and existing lists to **2D box art**. Save the selection with the list so it follows the list across cards.
- In Compare, show whether the selected artwork is ready to upload, already present, missing locally, or in conflict. Upload the selected type alongside new ROMs. Offer **Upload artwork** for listed ROMs already on the card.
- Resolve artwork from the app’s store for both Compare and transfers. If the selected type is missing locally, report it and continue eligible ROM uploads. Provider requests happen only through **Art**.

### SD layout and write safety

- Reuse the card’s existing `Imgs` or `.previews` directory and use `Imgs` when neither exists. For MinUI, use the card’s firmware selection independently of the BIOS toggle. Export PNGs beside the launcher entry as `.res/<full ROM filename>.png`. For disc folders MinUI launches directly, use the folder’s launcher entry name. Fit MinUI exports within 200 × 200 pixels, preserving aspect ratio and avoiding upscaling. [MinUI launcher source](https://github.com/shauninman/MinUI/blob/main/workspace/all/minui/minui.c#L1434-L1457)
- Preview the actual destination. Preserve and report different images already on the card. Revalidate the card, source image, and destination before publishing verified files. Report artwork failures separately so completed ROM copies remain usable.

### Verification

- Test saved-list compatibility, per-type storage and refresh, same-stem ROMs, and import with the source files intact.
- With networking disabled, test Compare, combined uploads, and artwork-only uploads into synthetic card layouts. Cover nested MinUI disc folders, missing local images, existing card images, stale previews, and cancellation.
- Check Art and the list options in Retro Vibes and Retro Emo at the minimum window size. Run the Rust workspace suite and rebuild the Windows x64 release.

## 1. Objective

Allow ROMnomicon to download missing game artwork directly into the master ROM library without requiring a separate scraper application. Scrape once, store artwork locally, and reuse it when transferring ROMs to handheld SD cards. Keep the master ROM files and existing RetroArch references intact.

### Implementation and validation

| Phase | Implementation | Verification |
| --- | --- | --- |
| V1.0 | Use the configured master library and the existing ROM scanner. Match Libretro filenames first, then use the canonical system index for normalized names and reviewed suggestions. Publish validated artwork through the Win32 file guards and show job progress in ROM Lists. | Mocked HTTP and synthetic library tests cover exact matches, normalization, ambiguous variants, unavailable art, downloads, image validation, cancellation and existing-file races. The opt-in Windows network test covers GB, GBC, GBA, SNES, Genesis, PlayStation and a MAME asset. |
| V1.1 | Store approved developer credentials and an optional personal account in Windows Credential Manager. Stream CRC32, MD5 and SHA-1 for supported ROM files. Verify the returned ROM identity before selecting regional media. | Mocked requests cover missing credentials, a renamed ROM, region selection, quotas, authentication, redirects, redaction and cancellation. |
| V1.2 | Route standard artwork to Libretro first in Automatic mode. Route 3D box art, cartridge art and logos to ScreenScraper. Allow backends to fall back for the same media type when enabled. | Cross-provider mocks cover Libretro-first routing, hash-verified fallback and unavailable media. The Angular smoke test exercises cancellation, retry, review and settings at both supported window sizes. |

- **Master storage** reuses the system's existing `Imgs` or `.previews` directory. A system without artwork directories starts in `.previews`. Box art uses the ROM stem and the existing thumbnail lookup. Supplementary types use `Named_Snaps`, `Named_Titles`, `Box3D`, `Cartridges` or `Logos` below that artwork directory. Missing-only checks both directories and all supported image extensions. Explicit replacement publishes a PNG in the preferred discovery location and leaves any existing JPEG or WebP available. Shared stems across multiple launchable ROMs require review before writing.
- **Library jobs** use one active worker and one request at a time. The frontend receives the job ID, current ROM and outcome counts. A cancellation stops the queue and discards staging when it reaches a cancellation check. Completed images remain available. Candidate choices are scoped to the original library, ROM, type and settings. The app leaves the ROM, save and playlist files in place.
- **Libretro** uses the documented thumbnail filename substitutions and URL segment encoding. The official per-system GitHub mirror can supply an exact image when the thumbnail service misses. Candidate indexes come from GitHub's repository tree and are cached for seven days under the application's `artwork-cache` directory. Only exact or unique case/spacing-normalized full names are accepted automatically. Approximate matches and differing variant tags require a choice. Arcade short names require an exact artwork filename. [Libretro thumbnail guidelines](https://github.com/libretro-thumbnails/libretro-thumbnails#file--naming-guidelines), [GitHub Git trees API](https://docs.github.com/en/rest/git/trees)
- **ScreenScraper** looks up supported raw cartridge ROMs and standalone ISO files. ZIP, 7z, CHD, CUE and M3U identifiers require container-specific semantics and remain unsupported for hash lookup. The app caches fingerprints and verified game lookups in memory, invalidating file fingerprints after changes. The regional fallback order starts with the selected or verified ROM region, then tries World, US, Europe, Japan and the other available regions. The app serializes requests, accounts for observed quota information and uses one bounded retry for transient responses. Configure approved developer credentials in Settings before connecting. [ScreenScraper API v2](https://www.screenscraper.fr/webapi2.php)
- **SD uploads** reuse the primary artwork under the existing `Imgs` and `.previews` conventions. The transfer worker handles placement and filename changes. Supplementary media remains in the master library. Existing card artwork takes precedence.
- **References** include thumbnail indexing and matching in both MIT-licensed Mini Scraper implementations and API design in AGPL-licensed RomM. ROMnomicon uses its own Rust implementation. Images are downloaded on demand from the providers. [Mini Scraper CFW source](https://github.com/tzubertowski/mini-scraper-cfw), [Mini Scraper source](https://github.com/sinedied/mini-scraper), [RomM ScreenScraper adapter](https://github.com/rommapp/romm/blob/master/backend/adapters/services/screenscraper.py)

Run the automated suite and build the Windows release from the app directory.

```powershell
cargo test --workspace --locked
npm.cmd --silent run release
```

The optional unauthenticated Libretro test downloads public PNGs into memory for validation.

```powershell
cargo test -p rom-curator --locked live_libretro_representative_box_art -- --ignored --nocapture
```

## 2. Reference implementations

Review these projects before writing new scraping logic:

| Project | What to learn or reuse |
| --- | --- |
| [Mini Scraper CFW](https://github.com/tzubertowski/mini-scraper-cfw) | **Primary reference.** Libretro and RetroAchievements providers, filename matching, system mappings, cache, retries, and firmware-specific image handling. |
| [Mini Scraper](https://github.com/sinedied/mini-scraper) | Original lightweight scraper; matching and download workflow. |
| [Skyscraper](https://github.com/Gemba/skyscraper) | Optional reference for more advanced matching and multi-provider design. |
| [Libretro Thumbnails](https://github.com/libretro-thumbnails/libretro-thumbnails) | Artwork repository, naming rules and system directories. |
| [Libretro playlist and thumbnail documentation](https://docs.libretro.com/guides/roms-playlists-thumbnails/) | Thumbnail lookup conventions and supported artwork types. |
| [Libretro database](https://github.com/libretro/libretro-database) | Optional canonical game names and system-specific identification data. |

Prefer porting relevant algorithms to Rust over bundling an entire external scraper or introducing another runtime. Inspect the actual source and verify each repository's license at the selected revision before copying or adapting code. Retain required notices and attribution; artwork rights are separate from source-code licenses.

## 3. Artwork providers

| Provider | Priority | Notes |
| --- | --- | --- |
| [Libretro Thumbnails](https://thumbnails.libretro.com/) | V1 | No account required; start with box art, screenshots and title screens. |
| [ScreenScraper](https://www.screenscraper.fr/) | V1.1 | Optional authenticated provider; hash-based identification, regional media and additional artwork types. Developer credentials required. |
| [RetroAchievements](https://api-docs.retroachievements.org/) | Future | Supported game identification using system-specific hashes and authenticated API access. |

Libretro thumbnail URL pattern:

```text
https://thumbnails.libretro.com/<system>/<media-type>/<game-name>.png
```

Example: [Pokémon FireRed box art](https://thumbnails.libretro.com/Nintendo%20-%20Game%20Boy%20Advance/Named_Boxarts/Pokemon%20-%20FireRed%20Version%20%28USA%29.png).

Media directories: `Named_Boxarts`, `Named_Snaps`, `Named_Titles`. Apply the provider's filename substitution rules before URL-encoding each path segment. Use canonical provider system names rather than assuming they match local folder names. A direct URL lookup is sufficient for an exact match; fuzzy matching requires a cached candidate index, such as a supported repository listing or canonical database mapping. Do not crawl the entire image server for each ROM.

### ScreenScraper integration (V1.1)

Support both providers rather than replacing Libretro. ScreenScraper offers hash-based ROM identification, regional artwork, 3D boxes, cartridges, logos and richer game metadata. Libretro remains the accountless default for standard artwork and reduces ScreenScraper quota consumption. Metadata ingestion is deferred; this feature focuses on artwork.

References:

- [ScreenScraper API v2](https://www.screenscraper.fr/webapi2.php) — authentication, system IDs, game identification, media retrieval and account limits.
- [RomM](https://github.com/rommapp/romm) — reference for ScreenScraper and multi-provider integration; inspect source and license before adapting code.
- [Skyscraper](https://github.com/Gemba/skyscraper) — additional reference for provider requests, hashing, caching and throttling.

**External prerequisite:** Obtain approved application-specific developer credentials from ScreenScraper. A personal account alone is insufficient. Do not reuse another application's credentials. Verify API terms, application distribution permissions and current quotas before enabling live requests. Libretro must remain independently usable.

| Parameter | Purpose |
| --- | --- |
| `devid`, `devpassword` | Approved ROMnomicon developer credentials |
| `softname` | Application name |
| `ssid`, `sspassword` | Optional personal account credentials; the user already has an account |

Add an Artwork Scraper settings section with provider selection, ScreenScraper username/password, connection test, update and disconnect controls, preferred artwork type and region. Store secrets in the OS credential store (e.g. Windows Credential Manager via Rust `keyring`); clear transient password input after submission. Keep authentication and network requests in Rust. Never persist plaintext secrets in frontend storage, ordinary settings, Git, logs or error messages. Redact authenticated URLs and prevent credentials from being forwarded to untrusted hosts. Desktop binaries cannot guarantee secrecy of embedded developer credentials; for personal use, configure approved credentials locally, and for distribution, follow a credential model approved by ScreenScraper.

Use `systemesListe.php` for system mappings, `jeuInfos.php` for identification, and documented media retrieval interfaces. For ordinary ROM lookups, supply file size and at least one supported hash (CRC32, MD5 or SHA-1), preferably all three where appropriate, unless an approved exception applies. Stream hashes without modifying files; verify provider-specific rules for archives, CHDs, disc images and multi-file games. Use name search (`jeuRecherche.php`) for manual candidate resolution if necessary. Cache hashes and identification results with file-change invalidation. Do not upload ROM contents.

Honor account-specific daily quotas and concurrency limits. Distinguish exhausted quotas, authentication failures, missing artwork and transient network errors; pause affected requests when necessary instead of retrying indefinitely. Do not hardcode universal quotas or create alternate accounts to evade limits.

### Provider selection and fallback (V1.2)

- Preferred provider: Automatic (default), Libretro, or ScreenScraper. Allow configurable fallback, enabled by default in Automatic mode.
- Automatic mode uses reliable Libretro matches first for standard media. Use ScreenScraper for unsupported media or unresolved matches when configured and within quota.
- Prefer verified hash matches over ambiguous filename matches. Do not silently accept a low-confidence result because another provider failed.
- Offer 2D box art, screenshots and title screens initially; extend to 3D box art, cartridge artwork and logos where available.
- Allow ROM-region matching or preferred region, with an explicit region fallback policy; show selected provider and region.
- Do not silently substitute a different media type. Preserve existing artwork by default. If an alternative provider is unavailable, report why without failing unrelated ROMs.

## 4. Version 1 requirements

- Integrate scrape actions into the existing ROM library UI, including individual ROMs, selected ROMs, a system, and the entire library.
- Provide a missing-artwork filter and an artwork type selector; default to box art.
- Scrape only when requested. Skip existing artwork unless the user explicitly chooses replacement.
- Reuse the existing ROM scanner, system mappings, artwork detection, configuration and storage conventions.
- Use exact matches first, then conservative normalized/fuzzy matching with manual review of ambiguous results.
- Show queued, processed, downloaded, skipped, unmatched and failed counts; support cancellation and retry of failures.
- Cache provider indexes and successful matches where practical. Bound request concurrency, use timeouts and backoff, and honor provider limits.
- Save downloaded images into the existing master library artwork location. Keep firmware-specific filename conversion, resizing and destination folders in the SD transfer workflow.
- Never rename, modify, move or delete original ROMs, saves, playlists or BIOS files.

## 5. Proposed architecture

```text
Angular ROM library UI
    -> Tauri commands / progress events
        -> Rust artwork scraper service
            -> Existing ROM catalog + system mappings
            -> Provider interface
                -> Libretro provider (V1.0)
                -> ScreenScraper provider (V1.1)
                -> Additional providers (future)
            -> Provider routing/fallback (V1.2)
            -> Matcher + candidate cache
            -> Bounded download queue + cancellation
            -> Validated artwork storage
```

The provider interface should separate system mapping, candidate lookup and artwork retrieval from local storage. Keep long-running scraping work asynchronous and separate from UI rendering. Report per-ROM outcomes with a job identifier so the UI can distinguish concurrent or cancelled runs. Prefer existing application patterns over inventing new service layers.

Potential Rust crates, only if not already covered by the project:

| Crate | Purpose |
| --- | --- |
| `reqwest` | HTTP requests and downloads |
| `tokio` | Async tasks and bounded concurrency |
| `serde` | Provider responses and cache serialization |
| `image` | Validate, decode and convert images when needed |
| `strsim` | Conservative fuzzy matching |
| `regex` | Filename normalization |
| `url` | Safe URL construction |
| `keyring` | OS-backed credential storage for ScreenScraper |
| `crc32fast`, `md-5`, `sha1` | Stream provider-required hashes; reuse existing hashing utilities first |

## 6. Matching and file safety

1. Resolve the ROM's system to the provider's canonical system identifier.
2. Try its unmodified filename stem using the provider's naming rules.
3. If unavailable, look up canonical or normalized candidate names, preserving meaningful region, revision, disc, edition and language information.
4. Accept only an unambiguous high-confidence result. Present uncertain candidates for manual selection; leave unmatched ROMs unchanged.
5. Download to a temporary file, enforce size limits, validate image data, and publish to the final artwork path only after success. Recheck that existing artwork will not be overwritten unless explicitly authorized.
6. Record the outcome and optionally cache the match, then refresh the library's artwork state.

Treat each ROM variant as a separate entry even when several variants share artwork. Handle arcade short names, multi-disc titles, ROM hacks and translated versions conservatively. Reuse the application's existing archive and multi-disc handling rather than introducing conflicting ROM identity rules. Sanitize output paths and ensure they remain inside the configured artwork directory. Never use remote filenames as unchecked local paths.

## 7. Implementation sequence

| Phase | Deliverable | Rough effort |
| --- | --- | ---: |
| 1 | Inspect existing code; implement provider and system mapping | 1.5–3 hours |
| 2 | Exact and conservative fuzzy matching | 1–3 hours |
| 3 | Safe image downloads and storage | 1–2 hours |
| 4 | Batch jobs, progress, cancellation and retries | 1–3 hours |
| 5 | Angular controls and library refresh | 2–3 hours |
| 6 | Tests and edge cases | 2–4 hours |

**Planning estimate: approximately 9–18 hours of engineering work** for V1.0, assuming existing library and artwork services can be reused. This is not a codebase-based estimate; reassess after inspecting ROMnomicon. A smaller exact-match-only implementation can be delivered first, with candidate search and manual review added afterwards.

### Expanded roadmap

| Release | Deliverable | Rough effort |
| --- | --- | --- |
| V1.0 | Libretro artwork scraping, shared provider interface and safe storage | 9–18 hours |
| V1.1 | ScreenScraper API client, hash identification, region/media selection, credentials UI and quota handling | 7–14 additional hours combined with V1.2 |
| V1.2 | Automatic provider routing, fallback and cross-provider tests | Included in V1.1–V1.2 estimate |
| V2.0 | Optional rich game metadata and additional media features | Not estimated |

Combined V1.0–V1.2 estimate: **16–32 engineering hours**, excluding developer credential approval. Reassess after codebase inspection. Hash lookup belongs in ScreenScraper's initial live release; V1.2 integrates it into automatic routing. If credentials are unavailable, develop against mocked API responses and keep live ScreenScraper disabled.

## 8. Acceptance criteria

- Exact matching retrieves correct artwork for representative GB, GBC, GBA, SNES, Genesis and PS1 games; verify arcade matching separately.
- Different regions, revisions, discs and near-identical titles do not silently receive incorrect artwork.
- Missing-only mode leaves existing artwork unchanged, including when a destination file appears during scraping.
- Unsupported systems, absent images, network failures and invalid image responses produce actionable per-ROM results without stopping the entire batch.
- Cancellation stops scheduling further work and leaves no partially written final artwork files.
- Repeated scraping skips existing art and reuses cached results when appropriate.
- Existing artwork detection and firmware-specific SD card transfers continue to work.
- ROM contents, filenames and existing RetroArch references are unchanged.
- Automated tests cover matching, provider mappings, URL encoding, image validation, overwrite protection and failure handling using mocked HTTP responses.

### ScreenScraper and automatic routing acceptance criteria

- Libretro works without ScreenScraper credentials.
- Users can configure, test, update and disconnect their ScreenScraper account; secrets are not exposed in logs, configuration files or persistent frontend state.
- Supported renamed ROMs are identified correctly by hashes; test archive/disc handling and hash cache invalidation.
- Region and artwork selection are deterministic, with explicit handling of unavailable media.
- Automatic mode uses reliable Libretro matches first for standard art; ScreenScraper-only media routes directly to ScreenScraper.
- Mocked HTTP tests cover missing credentials, authentication errors, quotas, concurrency, cancellation, fallback and redaction. Live tests require approved credentials and are opt-in.
- ScreenScraper failures do not prevent Libretro scraping; no quota bypasses, ROM uploads or accidental overwrites occur.

## 9. Deferred features

RetroAchievements and other additional providers, persistent rich game metadata, AI-assisted matching, advanced image compositions, manuals/videos and background/scheduled scraping. ScreenScraper, hash identification and provider fallback are explicitly in scope for V1.1–V1.2, but are not prerequisites for V1.0.

## 10. Codex implementation prompt

> Implement native, on-demand artwork scraping in ROMnomicon following this document and its phased roadmap. First inspect the existing Angular/Tauri/Rust architecture, ROM discovery, artwork storage, system mappings and transfer workflows. Review Mini Scraper CFW and Mini Scraper for matching, provider and caching patterns; review the official ScreenScraper API and relevant open-source implementations. Verify licenses before adapting code. Build the shared provider interface and Libretro first (V1.0), including individual/bulk actions, missing-only defaults, conservative matching, manual review, safe storage, progress and cancellation. Then implement ScreenScraper (V1.1) with approved application credentials, optional user account login, OS-backed secret storage, provider-compliant hash identification, regional media selection and quota handling. Add Automatic mode and configurable fallback (V1.2), prioritizing reliable Libretro results for standard media and using ScreenScraper when needed. Keep live ScreenScraper disabled until approved developer credentials are available; use mock responses for tests. Preserve ROM files and existing artwork by default, reuse existing abstractions, and keep firmware-specific transformations in the SD transfer workflow. Do not implement rich metadata ingestion or additional providers yet. Add automated tests and document design decisions, limitations and deviations. Implement and validate each phase independently.

## 11. Decisions to confirm during implementation

- Actual master artwork folder and filename conventions (reuse existing configuration; do not impose a new `Imgs` directory).
- Candidate index source and refresh strategy for fuzzy matching.
- Whether the existing UI should store multiple artwork types per ROM or one preferred image; do not overwrite one type with another inadvertently.
- Provider request limits and artwork usage terms at implementation time.
- ScreenScraper developer credential approval and permitted credential distribution model.
- Actual hash semantics for each supported ROM/container format; validate against known test cases.
- Exact region fallback order and which extra artwork types the existing library can store without collisions.
