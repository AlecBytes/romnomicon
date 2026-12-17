# Library artwork

## Scrape library artwork

**Try another provider when needed** stays off until you configure ScreenScraper API credentials in the [local `.env` file](../DEVELOPMENT.md#configure-screenscraper). Reopen Settings after setup. With Automatic selected, Libretro can still scrape and offer matches for 2D box art, screenshots, and title screens.

Libretro ROM variants can share artwork. When the GitHub mirror points to another PNG in the same artwork folder, ROMnomicon resolves that reference and validates the image before saving it.

Art distinguishes missing or rejected ScreenScraper API credentials from issues with the optional personal account. The API warning points to the local `.env` file. The personal account warning opens Settings so you can update or disconnect the login. If ScreenScraper gives no specific reason, Art reports a sign-in failure. You can change the artwork type or dismiss the warning and keep any completed downloads.

Open **Art** to scrape one ROM, the checked ROMs, the current system or the entire master library. **Show missing only** filters the selected type. ROMnomicon stores one image per ROM and artwork type under the active library's `.romnomicon/artwork`. Use **Import existing artwork** to review and copy images you already have. Turn on **Replace existing artwork** and confirm to refresh a stored image.

On **Compare**, open **Transfer options** and choose **Artwork to transfer** alongside the SD card firmware and **Include BIOS**. The initial choice is **Firmware default**. Allium and TortOS use 2D box art as their firmware choice. The other profiles and unspecified firmware use 2D box art as the app fallback. Choose **Use list setting** to apply the artwork type saved in **ROM Lists**, choose a specific type, or choose **No artwork**. Lists default to 2D box art. Compare remembers your transfer choice while the same list and card are selected.

Compare shows availability for the effective type. Missing artwork is reported and eligible ROMs can still be copied. Use **Upload artwork** to add stored images for ROMs already on the SD card. Both transfers work offline and preserve existing card images. Select **MinUI** as the SD card firmware to export sized PNGs in its `.res` layout.

Review ambiguous matches in the job results. When ROMs need attention, the results summary highlights **N to Review - Click To Review** in a bold, theme-aware attention color; click the summary or activate it with the keyboard to expand the results. Use **Cancel scrape** to stop the queue and **Retry failed** to retry errors from the last job. In **Settings → Artwork Scraper**, choose the default media and provider. Libretro is available without an account. ScreenScraper requires approved developer credentials and supports an optional personal account. [Artwork scraper implementation and verification](../ROM-Curator-Artwork-Scraper-Implementation.md)
