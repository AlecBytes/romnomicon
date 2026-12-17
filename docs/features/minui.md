# MinUI workflows

## MinUI card setup

Open **MinUI** to set up a registered card for the **Miyoo Mini Plus** or **Miyoo Mini Flip**. The page is a column of steps joined by a rail. Each step shows a marker and a status line: a green check means done, an amber outline means still needed, and a dashed outline means optional (the boot logo). The card steps can be reviewed once a release and a connected card are chosen. The device is preselected from the card's registered device when its name says which one it is.

**MinUI release.** ROMnomicon keeps a copy of each imported release in its app data folder, so later setups do not depend on where the originals are.

- **Import MinUI folder…** (named **Import new release…** once a release exists) reads a folder laid out like `D:\RetroGames\OS\MinUI`. That folder holds the newest unzipped `MinUI-<version>-base` with its `-extras`, plus optional `Collections` and `images`.
  - From the release it copies `MinUI.zip`, the `miyoo354` and `miyoo285` boot folders, `Bios`, `Saves`, and the extras emulators and tools for the two devices. It records each emulator's core from its `launch.sh`.
  - Collection files are normalized to UTF-8 without a byte order mark and with LF line endings. Collection images are paired with collections whose names differ only by case or spacing, such as `FinalFantasies.txt.png` and `Final Fantasies.txt`.
  - It also imports `Collections.png`, the `<platform>.png` Tools image and the generic `<tag>@396.png` system images.
- Each release is kept under its version, and the one just imported becomes the default. **Release to install** lists every imported release; choose an earlier one to install it instead. Importing the same version again replaces it. A failed import leaves the kit unchanged.

**Built-in defaults.** The app includes, built into the executable, fictional example map.txt files (NES, SNES, Sony Playstation 1), a system image for every layout folder, `Collections.png` and `Recently Played.png`. The two bundled menu tiles and ten system pictograms are generic. Boot logos, the selected boot logo ID, image choices, flips and saved menu images stay in `%APPDATA%\local.romcurator.desktop\minui-kit` when the executable changes. Earlier versions only remembered the selected boot logo during the session. Choose it once to save it.

- **Boot logo** (optional). **Add images…** takes PNG, JPEG or WebP files. Each logo is shown as it will look at boot. **Flip** turns a logo 180° (press it again to undo) for a file that is already stored upside down, such as a `logo.jpg` made for the device. ROMnomicon fits each logo on black, resizes it and turns it for each screen. Both devices run MinUI's `miyoomini` platform and use the same Bootlogo tool, which flashes an upside-down `logo.jpg` (like MinUI's own `image1.jpg`). The Mini Plus gets a 640×480 logo and the Mini Flip a 752×560 one, matching their screens. An image that cannot be read is marked unusable with the reason.
- **Images** shows the two menu images and one image per layout ROM folder (`Roms/.res/<folder>.png`), with where each comes from.
  - A menu image comes from your own image first, then the imported MinUI folder, a migrated menu default, and finally the generic tile. A release import without a menu image preserves the previous import for that slot.
  - A ROM folder uses the chosen image first, then a local default, then the bundled pictogram. **Reset** clears only the choice. To set a lasting default, close the app and place a valid PNG named for the displayed system (for example `Game Boy.png`) in `%APPDATA%\local.romcurator.desktop\minui-kit\local-defaults\systems`. Reopen MinUI to see **Your default**. Leave `defaults` alone because the app refreshes that cache.
  - **Choose…** picks your own image, **Flip** turns it 180°, and **Reset** drops it. A chosen image keeps its transparency and is shrunk, never enlarged, to fit each device's screen.
  - Every image chosen for Collections or Recently Played is also kept in a saved list, once per distinct file. **Saved…** on either menu image opens that list with thumbnails: **Use** puts a saved image back (on either menu image) and **Remove** drops it from the list without changing the images in use. Menu images chosen before the list existed are added to it.
- **Map files** lists each layout folder's `map.txt`: yours, built in, or none.
  - **File format** opens a short explanation with an example: one game per line, the exact file name, a tab, then the name to show. A name starting with `.` hides the game.
  - **Save copy…** writes `<folder name> map.txt` into a folder you choose and never replaces an existing file. A popup then shows where it was saved, with **Open containing folder**, which opens that folder in File Explorer.
  - **Upload…** takes a UTF-8 file with at least one `file<TAB>name` line. **Reset** returns to the built-in file.
- **Extra tools** (hidden for now) lists tools the release does not include for the chosen device. It was hidden on 2026-12-09 when MinPoke, its only built-in tool, was removed as part of a planned move to an mGBA ROM. Tools added earlier are still installed.
  - **Add tool…** adds any other tool from its `<Name>.pak` folder, which must contain `launch.sh` and be at most 64 MB. A name that comes with MinUI, or one already in the kit, is refused. A new tool starts ticked under **Tools**.
  - **Load new version…** replaces a tool's copy. **Reset** returns to the built-in copy, and **Remove** drops a tool you added.

**Set up the card.** The section has its own progress: a bar counting the steps done on the selected card in this session, and live progress while a step is reviewed or written. Each step is checked off with its result, such as "Done: 36 files added", or "Already up to date" when its review finds nothing to change. Each step opens a review listing what it will add, replace and rename, and what is already on the card. Nothing is written until you apply it. Applying stops and asks for a new review if the card, its details, the kit or any listed file changed since the review. Steps can be run again and only fill in what is missing. Nothing is deleted from the card.

An action that fails, such as saving a map.txt copy to a folder that already has one, shows a popup with what was being done and why it failed. Inside a review, the error stays in the review.

After an install is applied, closing the review opens **Finish the install on the <device>**. MinUI finishes installing the first time the handheld boots from the card, so the popup walks through it: **Eject card** (the same safe eject as SD Cards, asking first when the reader ejects all its slots), put the card in the handheld and wait for MinUI's main menu, turn it off and put the card back into the PC, then **Continue**. Continue opens Compare with the card as the destination; if the card is not back yet it says so and stays open. **Later** closes the popup.

1. **Install MinUI** uses the selected release and adds:
   - on a card without MinUI, `MinUI.zip` and the device's boot folder. A card that already has `.system/version.txt` gets `MinUI.zip` only when its version differs, which makes MinUI update itself on the next boot;
   - `Bios`, `Saves`, the extras emulators and the tools, including the extra tools. A tool not in your list is added as `<Name>.pak.disabled`, and a tool already on the card keeps its state;
   - the ROM folders from the bundled layout, `01) Game Boy (GB)` to `10) Sega CD (MD)`. MinUI has no emulator of its own for Sega 32X and Sega CD, so `09) Sega 32X (MD)` and `10) Sega CD (MD)` use the stock Genesis emulator (PicoDrive, which also runs both; Sega CD needs its BIOS files in `Bios/MD`). Compare recognizes them by their display names. Atari 2600 is left out because MinUI has no emulator for it. Each gets its `map.txt` (only where the kit has one and the folder has none) and its `Roms/.res` image;
   - your collections and their images. Collection paths of the form `/Roms/<folder>/` are rewritten to the card's folder with the same display name;
   - the menu images, the Tools image, and `.userdata/miyoomini/enable-rtc` on the Mini Plus.

   A card folder with the same display name but a different name, such as `01) Game Boy (MGBA)`, is used as it is and reported, not renamed. Existing files are kept even when they differ.
2. **Tools** renames each `Tools/<platform>` tool to `.pak.disabled` or back, so only the tools you tick stay enabled. The default list is Clock, Input and Toggle 560p. Bootlogo is left alone.
3. **Boot logo** puts the chosen logo into the Bootlogo tool and, if that tool is disabled, renames it back to `Bootlogo.pak`. Replacing an earlier `logo.jpg` (including one made for the other device) is listed as a replacement. The stock tool refuses any firmware newer than its `SUPPORTED_VERSION`, which current Miyoo firmware is, so the step also comments out that `if … fi` check in the tool's `launch.sh` (listed as a replacement; only those lines change). A script without an active check is left alone. Run **Tools > Bootlogo** on the device to flash it; the tool disables itself afterwards.
4. **Your customizations** updates a card that already has MinUI with your own files. It covers chosen menu and ROM folder images, uploaded `map.txt` files and loaded tool versions. A card file that differs is listed as a replacement. Tool files go into the tool's folder whether it is enabled or `.pak.disabled`, and other files in that folder are left alone. A layout folder missing from the card is noted. This step needs at least one of your own files.
5. **Fast-forward shortcuts** sets `bind Hold FF = Y` and `bind Toggle FF = X` in `.userdata/<platform>/<TAG>-<core>/minarch.cfg` for the Game Boy, Game Boy Color and Game Boy Advance folders.
   - It uses the tag of the card's own folder. For example, `01) Game Boy (MGBA)` uses `MGBA-mgba`.
   - Other lines are kept. Another action bound to X or Y is set to `NONE` and listed.
   - A missing file is created with only the two binds.

ROM files are never renamed. `map.txt` files are copied as they are, and the app's own naming is unchanged.
