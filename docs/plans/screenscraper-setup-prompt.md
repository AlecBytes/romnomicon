# Prompt for ScreenScraper setup before scraping

**Status: Implemented.** Verified with mocked desktop calls, the frontend build, and the Windows release build.

When a scrape requires ScreenScraper and developer credentials are missing, open a dialog before the replacement confirmation or scrape job. Name the selected artwork type and explain the blocker. If Libretro is selected with fallback off and cannot supply the type, explain how to enable a ScreenScraper route. For a ScreenScraper-only preference, explain that changing types alone leaves the same credential requirement.

- **Change artwork type** closes the prompt and focuses the Art page selector. The user chooses a type and starts a new scrape. Suggest 2D box art, screenshots, or title screens when Libretro is available.
- **Open Settings** opens Artwork Scraper settings, expands ScreenScraper credentials, and focuses the section.
- **Cancel** or **Escape** closes the prompt and restores focus without changing the selected type or existing results.

Use the shared scrape entry point for single ROMs, checked ROMs, systems, the library, retries, and candidate downloads. Check the request's media and the candidate's provider for manual downloads. Read current credential presence through `scraper_account_status` for each request that needs ScreenScraper. A credential lookup error is distinct from missing credentials. Let requests with an available Libretro route proceed, and keep the existing replacement confirmation after preflight.

Verify prompt actions and provider routing with mocked desktop calls. Cover retries, candidate downloads, missing and configured credentials, status errors, replacement confirmation, and a fresh attempt after changing settings. Run the frontend build and Windows release command and update the artwork feature reference.
