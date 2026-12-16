export const pageNames = {
  setup: 'Setup', library: 'Library', cards: 'SD Cards', saves: 'Saves', compare: 'Compare',
  lists: 'ROM Lists', art: 'Art', bios: 'BIOS', minui: 'MinUI', settings: 'Settings',
};
export type WorkspacePage = keyof typeof pageNames;
export const pages = Object.keys(pageNames) as WorkspacePage[];
export const configurablePages = pages.filter(page => page !== 'settings');
export const defaultHiddenPages: WorkspacePage[] = ['minui'];

export function needsLibrary(page: WorkspacePage) {
  return ['library', 'lists', 'saves', 'art'].includes(page);
}

export const titles = { ...pageNames, start: 'Getting Started', troubleshooting: 'Troubleshooting' };
export type Topic = keyof typeof titles;
export const groups: { name: string; topics: Topic[] }[] = [
  { name: 'Start here', topics: ['start'] },
  { name: 'App pages', topics: pages },
  { name: 'Reference', topics: ['troubleshooting'] },
];

export interface Guide { title: string; steps: string[] }
interface Article { overview: string; features: string[]; guides: Guide[]; notes: string[] }
function guide(title: string, ...steps: string[]): Guide { return { title, steps }; }

export const articles: Record<Topic, Article> = {
  start: {
    overview: 'Take a game from your own collection to a handheld. Start with one system and a short list so you can check the result on the device.',
    features: ['A portable library of verified copies', 'Reusable lists for different cards', 'A review before you transfer files'],
    guides: [
      guide('Set up your first card',
        'In Setup, choose Create library and pick a parent folder with room for copies. If you already have a ROMnomicon library, choose Open existing library.',
        'Under Import ROMs, use Add source folders and Scan and review. Check the selection and choose Import with the displayed ROM count.',
        'In ROM Lists, choose New list, enter a List name, select a system and tick games. Choose Save list.',
        'Connect the card. In SD Cards, choose Refresh, select the drive and choose Register. Check the name and firmware before Register card.',
        'Return to ROM Lists, select your Saved list and choose Use in Compare. Set the destination to your SD card and choose Compare.',
        'Check the missing games, paths and available space. Choose Upload ROMs and review any folder choices. Wait for the report.',
        'In SD Cards, choose Eject and wait for success before removing the card.'),
    ],
    notes: ['Supply your own ROM and BIOS files. Imports copy files and leave the originals in place.',
      'Help, local identification and transfers work offline. Online artwork searches need internet access.',
      'The web demo simulates the workflows with sample data. Refreshing the browser resets it.'],
  },
  setup: {
    overview: 'Use Setup to choose the active managed library, bring in copies from other folders or recover a damaged index.',
    features: ['Library creation and switching', 'File identification and duplicate review', 'Index recovery'],
    guides: [
      guide('Create or open a library',
        'Choose Create library, select the parent folder and check Library folder name and the proposed path. Confirm with Create library.',
        'For an existing collection managed by ROMnomicon, choose Open existing library and select the folder containing Roms and .romnomicon. Confirm with Open library.',
        'To switch later, use Open another library. Use Refresh status after reconnecting a drive.'),
      guide('Import ROMs and resolve unknown folders or duplicates',
        'Use Add source folders under Import ROMs. Choose whether to include matching artwork, then Scan and review.',
        'For unfamiliar folders, select the correct system or ignore the folder. Check Skipped files and use Scan again after fixing sources.',
        'Use Adjust to check proposed names and duplicates by system. Identified games are preselected. Untick unwanted entries and explicitly select any uncertain matches you want to keep.',
        'Check space and the count before choosing Import. Review failures and notes, then choose Go to Library.'),
      guide('Recover the index from files',
        'First check the drive and library path. Preserve a copy of the original index if possible.',
        'Under Index recovery, choose Rebuild from files. Read the warning and choose Confirm fresh index only if you need to rebuild.'),
    ],
    notes: ['Imports copy and verify files. Equivalent copies in one system share an entry. Different games with colliding names receive distinct names or folders.',
      'A fresh index can recover playable files. Original source records, list memberships and artwork links may require the old index.',
      'Delete library is separate and permanent. It removes Roms and .romnomicon, including index backups, bypassing the Recycle Bin.'],
  },
  library: {
    overview: 'Browse the active library when you want to find a game, check its identity or investigate files that changed on disk.',
    features: ['Per-system search and filters', 'Artwork, file hashes and source paths', 'Inventory checks and index snapshots'],
    guides: [
      guide('Find a ROM and inspect its details',
        'Pick a system under Systems. Use Search and the Identification filter, or enable Missing only to find broken entries.',
        'Select a ROM. Check its location, identification evidence, Launch files and Imported from paths. Use Copy beside a hash to compare it elsewhere.'),
      guide('Check changes and back up the index',
        'Connect the library drive. Choose Scan for changes for a quick check using cached fingerprints.',
        'Use Verify files for a full reread. Investigate missing or changed entries before transferring.',
        'Choose Back up index to save a database snapshot under .romnomicon.'),
    ],
    notes: ['An index backup does not contain the ROM files. Keep a separate copy of your collection.',
      'Offline entries may come from a cached inventory. Reconnect the drive for maintenance. Use Import ROMs to add games through Setup.'],
  },
  lists: {
    overview: 'Build a selection for a handheld or player without making another copy of the games.',
    features: ['Named lists in the active library', 'Selection by system', 'An artwork preference for each list'],
    guides: [
      guide('Create or edit a list',
        'Choose New list and enter a List name, or choose an existing Saved list.',
        'Pick a system under Systems. Use Search this system and tick individual games or use Select all. Repeat for other systems and check the selected count.',
        'Set Artwork type, including No artwork if desired. Choose Save list.'),
      guide('Send the selection to Compare',
        'Save any edits, then choose Use in Compare.',
        'Choose a destination card. Under Transfer options, select Use list setting for Artwork to transfer to follow the saved preference. Choose Compare to review.'),
    ],
    notes: ['Lists require an open managed library. Delete list archives the selection and leaves the games in place.'],
  },
  cards: {
    overview: 'Register a card to recognize it across drive letters, remember its settings and keep its player’s save history together.',
    features: ['Connected and remembered cards', 'Firmware scan and card details', 'Default lists, gamer assignments and save backups', 'Safe eject'],
    guides: [
      guide('Register or edit a card',
        'Connect the card, choose Refresh and verify the drive and capacity. Select it and choose Register.',
        'Choose Manual Registration to enter details yourself or Scan Card for read-only suggestions. Check the detected firmware and ROM folder.',
        'Enter a name, check the device and choose Register card. To change details later, use Edit details under More when connected, then Save card details.',
        'With a library open, choose a Default ROM list and assign a gamer. Add players in Settings first.'),
      guide('Back up saves manually or automatically',
        'Open the library and connect the registered card. Choose Back up saves, confirm the gamer and choose Find saves.',
        'Review the discovered groups and warnings. Select the saves to keep, choose Back up with the selected count and check the report in Saves.',
        'For a personal card with an assigned gamer, opt into Allow automatic backups. Confirm automatic backups if prompted. Leave shared cards on manual backup.'),
      guide('Eject or forget a card',
        'Wait for transfers and backups to finish. Close files on the card and choose Eject. If asked to Eject reader, check every slot first. Wait for success.',
        'To remove the remembered entry from this PC, choose More, then Forget card and confirm. This clears its local assignments and keeps card files and backed-up saves.'),
    ],
    notes: ['Registration writes an identity file to the card. Check identity warnings before continuing with a copied card.',
      'Automatic backups are off by default and run on connection while the app is open. Discovery depends on supported firmware save folders.'],
  },
  saves: {
    overview: 'Use the active library’s backup history to find a previous save, even when its original card is disconnected.',
    features: ['Game histories by gamer, card and save type', 'Activity and session details', 'Version labels, export and reviewed restore'],
    guides: [
      guide('Find a version or backup session',
        'In Browse saves, choose a gamer or All gamers. Search for a game and open Filters to narrow the results by card or save type.',
        'Select a game and inspect the versions for the correct card. Expand Source & technical details or choose View session.',
        'For a timeline of operations, open Activity, filter the feed and choose View details on a backup.'),
      guide('Keep a version and identify the game',
        'Use Pin to protect a version from cleanup. Choose Add label or note, enter a milestone and choose Save.',
        'For a missing link, choose Associate ROM, find the game in the library and choose Review. Check the proposed association before Associate.'),
      guide('Export a copy',
        'Select the version and choose Export. Check the files, including any companions.',
        'Use Choose folder and export to pick a folder without matching filenames. Existing files are preserved.'),
      guide('Restore to a connected registered card',
        'Choose Restore on the version. Select Destination card and the gamer who will use the save. Choose Review restore.',
        'Check Compatibility checks, Files to restore, Backed up first and Risks. The app backs up replaced files for the destination gamer before writing.',
        'Confirm any change of gamer and tick I reviewed this restore. Choose Restore with the file count, wait for completion and check the report.'),
    ],
    notes: ['Save states cannot move between cards and need the original emulator core version.',
      'Cross-card battery saves require verified identity, one matching ROM with the same SHA-1 and compatible save formats and folders. Changing an extension cannot convert a save.'],
  },
  compare: {
    overview: 'Check what is missing before adding games to a card or exporting them to a directory. Compare is read-only and matches by system and filename.',
    features: ['Source and destination inventories', 'Folder mapping and transfer options', 'Separate previews for card additions and removal'],
    guides: [
      guide('Compare two collections and map folders',
        'For Source, choose Saved ROM list, Managed library, Custom directory or SD card. Pick the list, folder or card. For Destination, select a different card or directory.',
        'Use Choose ROM folder if needed. Choose Compare. Under Identify ROM folders, map unknown names to systems or mark non-ROM folders, then Save mappings and compare again if needed.',
        'Check Results and Review paths where offered. A filename match alone cannot establish identical file contents.'),
      guide('Upload or export missing ROMs',
        'Check the destination and space. Choose Upload ROMs for a card or Export ROMs for a directory.',
        'If prompted, choose Create suggested folder or Browse for existing folder for each unresolved system. Check the paths and choose Approve destinations.',
        'Review any BIOS choices and the final report. Use Compare again after changing files or reconnecting media.'),
      guide('Add artwork or BIOS files',
        'Compare a list or library with an SD card. In Transfer options, check firmware, choose Artwork to transfer and enable Include BIOS if needed. Run Compare again after changes.',
        'For existing games, choose Upload artwork, review the images and choose Confirm upload. For BIOS, review the proposed paths and confirm Upload BIOS.',
        'When uploading games with eligible BIOS files, choose Copy ROMs and BIOS or Copy ROMs only.'),
      guide('Remove unlisted ROMs permanently',
        'Compare a saved, nonempty list with an SD card. Choose Remove Unlisted ROMs to open the separate preview.',
        'Check every file, especially games found only on the card. Back up anything you need. Cancel if uncertain. Permanently remove deletes the reviewed files.'),
    ],
    notes: ['Uploads add missing files and required dependencies while preserving existing files. A managed library is read-only here. Import through Setup.',
      'Removal protects listed games and dependencies. Incomplete disc descriptors can block removal.'],
  },
  art: {
    overview: 'Collect images for library games and store them locally for browsing and offline card transfers.',
    features: ['Online scraping by selection, system or library', 'Local image import', 'Match review and retries'],
    guides: [
      guide('Choose a provider and scrape games',
        'In Settings under Artwork Scraper, choose the provider and default artwork type. Choose Save artwork preferences.',
        'Return to Art, choose Artwork type and a system. Tick games and choose Scrape selected, or use Scrape this system or Scrape entire library.',
        'Expand ROM results. For ambiguous results inspect the candidates and choose Use match only for the correct game. Correct connection or account problems before Retry failed.'),
      guide('Import existing artwork',
        'Choose Import existing artwork to look for local images associated with your games.',
        'Review the proposed matches, choose the right image where several are available and choose Import selected images.'),
    ],
    notes: ['Online scraping requires internet access. Automatic starts with Libretro for standard images. 3D box art, cartridges and logos require ScreenScraper and configured API credentials.',
      'Leave Replace existing artwork off to keep current images. Use Compare to transfer stored artwork.'],
  },
  bios: {
    overview: 'Identify firmware files you supply and check which verified copies can be added to a handheld.',
    features: ['Local folder inventory', 'Identification by file content', 'Firmware-specific placement through Compare'],
    guides: [
      guide('Identify and refresh BIOS files',
        'Use Choose BIOS folder to select your own local collection. Keep it separate from the managed ROM library.',
        'Check the scan results and notes. After adding or changing files choose Rescan. A familiar filename alone cannot verify a BIOS.'),
      guide('Upload verified files',
        'In Compare, select a list or library and a destination SD card. Under Transfer options, choose the matching firmware and enable Include BIOS.',
        'If prompted, use Choose BIOS folder on SD. Choose Compare and check the proposal for missing files or conflicts.',
        'Choose Upload BIOS, check the sources and destination names and confirm Upload BIOS.'),
    ],
    notes: ['ROMnomicon supplies identification data only. Bring your own BIOS files. The local collection stays unchanged.',
      'Placement depends on firmware and system support. MinUI uses case-sensitive Bios paths. Conflicting files are preserved.'],
  },
  minui: {
    overview: 'To show MinUI in the menu, check MinUI under Settings → Navigation. Prepare a registered Miyoo Mini Plus or Mini Flip card from your own MinUI release, then maintain its tools and appearance.',
    features: ['Reusable local releases', 'Reviewed installation and first boot', 'Tools, menu images, maps, boot logos and shortcuts'],
    guides: [
      guide('Install and finish the first boot',
        'Choose Import MinUI folder and select the parent containing the extracted base and matching extras folders. Reuse a saved version with Release to install.',
        'Select the connected registered card and the correct device. Choose Review install, check the target and proposed files, then Install.',
        'Close the report and choose Eject card. After successful eject, boot the handheld with the card and wait for the MinUI menu.',
        'Turn off the handheld, reconnect the card to the PC and choose Continue to open Compare. Choose Later to finish another time.'),
      guide('Update tools, images and map files',
        'Use Add tool or Load new version for extra tools. Under Tools tick those to leave enabled, then Review tools and Apply tool changes.',
        'Under Images use Choose or Saved to select menu and ROM folder images. Under Map files check File format and use Upload for a system’s map.txt.',
        'For an existing installation choose Review customizations. Check replacements before Update the card. Use Import new release for another release and review its install plan separately.'),
      guide('Set a boot logo',
        'Use Add images and select a compatible logo. Check orientation and use Flip if needed.',
        'Choose Review boot logo. Inspect logo and script replacements before Set boot logo. Flashing is a separate step on the handheld under Tools > Bootlogo.'),
      guide('Configure fast-forward',
        'Choose Review shortcuts for Game Boy, Game Boy Color and Game Boy Advance. Check for other actions that will lose their bindings.',
        'Choose Set shortcuts to hold Y for fast-forward or toggle it with X.'),
    ],
    notes: ['Back up the card first. Review every card write. Install keeps existing files, so importing a newer release alone will not upgrade existing files.',
      'Boot logo preparation can disable the tool’s firmware version check. Verify device and firmware compatibility before flashing.'],
  },
  settings: {
    overview: 'Adjust the workspace, inspect identification coverage and manage the active library’s players and backup policy.',
    features: ['Display and library preferences', 'Artwork and reference data', 'Gamers and save retention'],
    guides: [
      guide('Change the workspace',
        'Under Display, select Menu position and Theme. Changes save immediately. Side menus return to the top on narrow screens.',
        'On desktop enter width and height and choose Apply size, use Save Size after resizing or choose Reset to default.',
        'Under Library choose artwork separately for listings and details. Use Reset Library settings to restore defaults.'),
      guide('Customize navigation',
        'In Settings under Navigation, check a page to show it in the menu or uncheck it to hide it. Settings and Help always stay visible.',
        'If a page is missing, open its Help article and use its Open button. Hiding a page keeps its data and shortcuts intact.',
        'Choose Restore defaults to show every page except MinUI. Upgrades keep the previous menu.'),
      guide('Check reference data and artwork preferences',
        'Under ROM reference database, inspect versions and supported systems. Identification works offline using installed data.',
        'Under Artwork Scraper choose provider, default artwork type and region. Choose Save artwork preferences. Use Test connection to diagnose a configured ScreenScraper account.'),
      guide('Manage gamers',
        'With a library open, enter a name under Gamers and choose Add gamer. Use Edit and Save gamer to update a profile.',
        'Assign the gamer in SD Cards. Archive inactive profiles to keep their history, or use Restore under Archived gamers.'),
      guide('Review retention and cleanup',
        'Under Save backups, choose how many versions per save to keep and check any age limit. Save policy stores the limits.',
        'Choose Preview cleanup and check which versions and stored copies would be removed. Only use Clean up now if you accept permanent removal.',
        'To automate cleanup after complete backups, preview the same limits first, enable the automatic policy and save it. Use Check stored saves to inspect integrity.'),
    ],
    notes: ['Cleanup permanently removes eligible versions and unused stored copies. The latest and pinned versions are protected. Save policy alone removes nothing.'],
  },
  troubleshooting: {
    overview: 'Start here when a drive, game or image is missing, or a safety check stops an operation.',
    features: ['Drive and identity checks', 'Identification and artwork problems', 'Backup, restore and eject blockers'],
    guides: [
      guide('Card not detected or identity conflict',
        'Check that Windows shows the mounted card, then use SD Cards and Refresh. Check the reader and drive letter.',
        'For a copied card, verify which is the original. Use Assign a new ID on the copy when offered. Choose This is the same card only after verifying its identity.'),
      guide('Unknown ROM folder or unidentified game',
        'In Compare check the ROM root and Save mappings for known system folders. In Setup check Skipped files and the detected system.',
        'Check Settings under ROM reference database. Archives may be playable without identification. PlayStation and Sega CD disc matching needs optional local Redump data.'),
      guide('Missing art or provider errors',
        'Check the Artwork type in Art and the listing, details and transfer choices. For MinUI transfers select MinUI firmware for the .res layout.',
        'Check connectivity and provider support. In Settings use Test connection where available. Return to Art and choose Retry failed or Import existing artwork.'),
      guide('Library unavailable',
        'Reconnect the original drive. In Setup choose Refresh status and check the path.',
        'If the library moved, open its existing folder with Roms and .romnomicon together. Avoid rebuilding while the drive is missing.'),
      guide('Backup or restore blocked',
        'Check the active library, gamer, registered card, firmware save folders and free space. Resolve identity warnings and review the scan notes.',
        'For a restore, check the ROM revision and save format. Save states stay on their original card. Use Export to keep a copy if compatibility is uncertain.'),
      guide('Safe eject failed',
        'Wait for jobs to finish and close Explorer windows, emulators and other apps using the reader.',
        'Refresh SD Cards and retry Eject. Keep the card connected until Windows or ROMnomicon confirms safe removal.'),
    ],
    notes: ['When a card or directory changes, repeat the comparison or preview before approving any write.'],
  },
};

export function searchHelp(query: string) {
  const term = query.trim().toLowerCase();
  const matches = (value: string) => value.toLowerCase().includes(term);
  return groups.map(group => ({
    name: group.name,
    results: group.topics.flatMap(id => {
      const article = articles[id];
      const guides = term ? article.guides.filter(g => [g.title, ...g.steps].some(matches)) : [];
      return guides.length || [titles[id], article.overview, ...article.features, ...article.notes].some(matches)
        ? [{ id, guides }] : [];
    }),
  })).filter(group => group.results.length);
}
