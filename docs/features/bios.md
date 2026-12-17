# BIOS management

## Manage BIOS files

1. Open **BIOS** and choose a local BIOS folder separate from your ROM library. ROMnomicon scans subfolders and groups files by verified content hash. Expand **Unidentified** to see files outside the bundled catalog.
2. In **Compare**, turn on **Include BIOS** and select your card's firmware. For **Generic RetroArch**, choose the existing BIOS folder configured for that installation on the selected card.
3. Expand the **BIOS** results to see the proposal for games already on the card, including games outside the list, and for every ROM in the comparison that is not on the card yet. Choose **Upload BIOS** to review and approve the additions on their own; no ROMs are copied.
4. When you upload ROMs with **Include BIOS** on, Compare checks the BIOS those ROMs (and the games already on the card) need. If any are ready, **Copy BIOS with the ROMs** opens first: **Copy ROMs and BIOS** copies both in one transfer, **Copy ROMs only** skips the BIOS, and **Cancel** copies nothing. The copy result counts both. **Download BIOS** is currently unavailable.

The BIOS page shows the last saved scan and its timestamp. Select **Rescan** after changing files in the local BIOS folder.

Choose **MinUI** for its case-sensitive `/Bios/` layout. The profile uses `GB/gb_bios.bin`, `GBC/gbc_bios.bin`, `GBA/gba_bios.bin`, all three regional Sega CD BIOS files in `MD/`, `PS/psxonpsp660.bin`, `PCE/syscard3.pce`, `FC/disksys.rom`, `PKM/bios.min`, and `SGB/sgb.bios`. [MinUI extras BIOS guide](https://github.com/shauninman/MinUI/blob/main/skeleton/EXTRAS/README.txt#bios-files)

Initial placement rules cover PlayStation, GB, GBC, GBA, Sega CD, and PC Engine CD for OnionOS, Allium, Adam Image’s external content card, and Generic RetroArch. TortOS covers PC Engine CD and optional GBA. Choose the profile that matches your firmware’s default layout. A conflict is preserved for manual review. The app copies verified files from your library under the firmware’s expected names, offline. Your local BIOS files and folders stay in place.
