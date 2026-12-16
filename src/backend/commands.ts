/**
 * Typed map of every backend command the frontend calls. Keys are the exact
 * Tauri command names registered in `src-tauri/src/lib.rs`; `args` is the
 * invoke payload (`void` when the command takes none) and `result` its resolved
 * value. Adding or changing a desktop command means updating this map, and with
 * it every backend implementation.
 */
import type { ScrapeOptions, ScrapeProgress, ScrapeReport, ScrapeTarget, ScraperAccount, ScraperPreferences, ScrapeMedia } from '../artwork-scraper';
import type { CardFile, CardRecord, CardSaveResult, CardsOverview, Drive, Firmware, FirmwareDetection } from '../cards-shared';
import type { FolderClassification } from '../compare-endpoints';
import type { GamerDraft, GamersOverview, SavesReattachPreview } from '../gamers-shared';
import type { LibraryStatus, Progress } from '../library-shared';
import type { LibraryDisplaySettings } from '../library-display';
import type {
  ArtImportChoice, ArtImportRow, ArtReview, ArtUploadRow, BiosOptions, BiosPreview, CopySelection, BiosScan, Comparison, ComparisonProgress,
  ComparisonRequest, CopyFolderPlan, CopyProgress, CopyReport, DeletePreview, EndpointRequest, ImportPlan, ImportReport,
  LibraryArtworkRow, LibraryLocation, ListArt, ListItem, MaintenanceAction, MenuPosition, RemovalPreview, RemovalReport,
  ReferenceStatus, Settings, Systems, Theme, TransferArtwork, TransferRequest,
} from './contracts';
import type {
  MinuiApplyProgress, MinuiApplyReport, MinuiImageSlotId, MinuiKitUpdate, MinuiPlanRequest, MinuiPreview,
} from './minui';
import type { SaveBackupHistory, SaveBackupPreview, SaveBackupProgress, SaveBackupSession } from './save-backup';
import type { SaveDiscoveryRequest } from './save-discovery';
import type { SaveRestorePreview, SaveRestoreProgress, SaveRestoreReport } from './save-restore';
import type {
  RetentionPolicy, SaveAutomationStatus, SaveCleanupPreview, SaveCleanupProgress, SaveCleanupReport, SaveIntegrityProgress,
  SaveIntegrityReport, SaveStorageReport,
} from './save-automation';
import type { LibraryRom, SaveExportReport, SaveLineDetail, SaveRemovalPreview, SavesOverview, SaveVersionEdit } from './saves-library';

/** Receives progress updates while a command runs. Backends stop delivering once the command settles. */
export type ProgressSink<T> = (update: T) => void;

type Command<Args, Result> = { args: Args; result: Result };
type CardTarget = { root: string; identity: string };

export interface BackendCommands {
  // Settings, appearance and window
  dashboard: Command<void, Settings>;
  system_options: Command<void, Systems>;
  update_navigation: Command<{ hiddenPages: string[] }, Settings>;
  update_appearance: Command<{ menuPosition: MenuPosition; theme: Theme }, Settings>;
  update_systems_sidebar_width: Command<{ width: number }, Settings>;
  save_window_size: Command<{ width: number; height: number }, Settings>;
  apply_window_size: Command<{ width: number; height: number }, Settings>;
  reset_window_size: Command<void, Settings>;
  update_library_display: Command<{ display: LibraryDisplaySettings }, LibraryDisplaySettings>;
  reset_library_display: Command<void, LibraryDisplaySettings>;
  remember_library_system: Command<{ libraryId: string; system: string }, void>;

  // Managed library
  preview_library_creation: Command<{ parent: string; name: string }, LibraryLocation>;
  create_library: Command<{ parent: string; name: string; expected: LibraryLocation | null }, void>;
  activate_library: Command<{ folder: string }, void>;
  library_status: Command<void, LibraryStatus>;
  preview_library_import: Command<{ roots: string[]; art: boolean; progress: ProgressSink<string | Progress> }, ImportPlan>;
  execute_library_import: Command<{ id: string; selected: number[]; progress: ProgressSink<string | Progress> }, ImportReport>;
  library_maintenance: Command<{ action: MaintenanceAction; progress: ProgressSink<string | Progress> }, string[]>;
  reference_status: Command<void, ReferenceStatus>;
  library_delete_preview: Command<void, DeletePreview>;
  delete_library: Command<{ token: string }, DeletePreview>;
  cancel_library_job: Command<void, void>;
  save_folder_mapping: Command<{ folder: string; system: string | null }, void>;

  // Lists
  catalogue: Command<{ folder: string }, ListItem[]>;
  save_profile: Command<{ id: string | null; name: string; items: ListItem[]; artworkType: ListArt }, string>;
  delete_profile: Command<{ id: string }, void>;

  // SD cards and drives
  list_drives: Command<void, Drive[]>;
  list_cards: Command<void, CardsOverview>;
  inspect_card: Command<CardTarget, CardFile>;
  save_card_metadata: Command<CardTarget & { record: CardRecord; expectedRevision: string | null }, CardSaveResult>;
  accept_card_identity: Command<CardTarget, void>;
  assign_new_card_id: Command<CardTarget, CardSaveResult>;
  eject_sd_card: Command<CardTarget & { allowReader: boolean }, 'ejected' | 'confirmReader'>;
  resolve_sd_folder: Command<CardTarget & { fallback: string | null }, string | null>;
  open_card_in_explorer: Command<CardTarget, void>;
  set_card_default_list: Command<{ cardId: string; listId: string | null }, void>;
  forget_card: Command<{ cardId: string }, void>;
  detect_card_firmware: Command<CardTarget & { jobId: number }, FirmwareDetection>;
  cancel_firmware_scan: Command<{ jobId: number }, boolean>;
  scan_folder_layout: Command<CardTarget & { fallback: string | null; sdFolder: string }, FolderClassification[]>;

  // Gamers (Settings) and card gamer assignments
  list_gamers: Command<void, GamersOverview>;
  create_gamer: Command<{ draft: GamerDraft }, GamersOverview>;
  update_gamer: Command<{ id: string; draft: GamerDraft }, GamersOverview>;
  archive_gamer: Command<{ id: string }, GamersOverview>;
  restore_gamer: Command<{ id: string }, GamersOverview>;
  preview_saves_reattach: Command<void, SavesReattachPreview>;
  reattach_saves: Command<{ token: string }, GamersOverview>;
  set_card_gamer: Command<{ cardId: string; gamerId: string | null; shared: boolean; autoBackup: boolean }, void>;
  // Save discovery (read-only, registered cards)
  // Manual save backups (reviewed plan, then run; the card is never written)
  preview_save_backup: Command<{ cardId: string; gamerId: string | null; request: SaveDiscoveryRequest; jobId: number }, SaveBackupPreview>;
  run_save_backup: Command<{
    planId: string; gamerId: string; selected: string[]; jobId: number; progress: ProgressSink<SaveBackupProgress>;
  }, SaveBackupSession>;
  cancel_save_backup: Command<{ jobId: number }, boolean>;
  card_save_backups: Command<{ cardId: string }, SaveBackupHistory>;
  // Saves page (library-wide history; edits are append-only; no restore)
  list_saves: Command<void, SavesOverview>;
  save_line: Command<{ lineId: string }, SaveLineDetail>;
  save_session: Command<{ gamerId: string; sessionId: string }, SaveBackupSession>;
  annotate_save_version: Command<{ lineId: string; sessionId: string; edit: SaveVersionEdit }, SaveLineDetail>;
  associate_save: Command<{ lineId: string; rom: LibraryRom | null }, SaveLineDetail>;
  export_save: Command<{ lineId: string; sessionId: string; includeCompanions: boolean; destination: string }, SaveExportReport>;
  preview_save_removal: Command<{ lineId: string; sessionIds: string[] }, SaveRemovalPreview>;
  remove_save_versions: Command<{ token: string }, SaveLineDetail>;
  // Reviewed save restore (backend-owned plan; writes one version's group to a registered card)
  preview_save_restore: Command<{
    lineId: string; sessionId: string; cardId: string; gamerId: string | null; request: SaveDiscoveryRequest; jobId: number;
  }, SaveRestorePreview>;
  run_save_restore: Command<{
    planId: string; confirmGamerId: string; crossGamerConfirmed: boolean; jobId: number; progress: ProgressSink<SaveRestoreProgress>;
  }, SaveRestoreReport>;
  cancel_save_restore: Command<{ jobId: number }, boolean>;
  // Automatic backups (app-running monitor), retention, cleanup and storage checks
  save_automation_status: Command<void, SaveAutomationStatus>;
  retry_auto_backup: Command<{ cardId: string }, SaveAutomationStatus>;
  retention_policy: Command<void, RetentionPolicy>;
  set_retention_policy: Command<{ policy: RetentionPolicy; cleanupToken: string | null }, RetentionPolicy>;
  preview_save_cleanup: Command<{ policy: RetentionPolicy }, SaveCleanupPreview>;
  run_save_cleanup: Command<{ token: string; jobId: number; progress: ProgressSink<SaveCleanupProgress> }, SaveCleanupReport>;
  save_storage_report: Command<void, SaveStorageReport>;
  verify_save_storage: Command<{ jobId: number; progress: ProgressSink<SaveIntegrityProgress> }, SaveIntegrityReport>;
  cancel_save_maintenance: Command<{ jobId: number }, boolean>;

  // Compare, copy and removal
  scan_directory_layout: Command<{ path: string }, FolderClassification[]>;
  compare_endpoints: Command<{
    source: EndpointRequest; destination: EndpointRequest; jobId: number; artworkFirmware: Firmware | null;
    transferArtwork: TransferArtwork; progress: ProgressSink<ComparisonProgress>;
  }, Comparison>;
  cancel_compare: Command<{ jobId: number }, boolean>;
  preview_copy_folders: Command<{ request: TransferRequest }, CopyFolderPlan[]>;
  copy_roms: Command<{ request: TransferRequest; jobId: number; progress: ProgressSink<CopyProgress> }, CopyReport>;
  cancel_copy: Command<{ jobId: number }, boolean>;
  preview_bios: Command<{ request: ComparisonRequest & { selections: CopySelection[]; bios: BiosOptions | null } }, BiosPreview>;
  preview_removal: Command<{ request: ComparisonRequest }, RemovalPreview>;
  remove_unlisted: Command<{ request: ComparisonRequest; approved: RemovalPreview }, RemovalReport>;

  // BIOS
  scan_bios: Command<{ folder: string | null }, BiosScan>;

  // Artwork
  read_rom_artwork: Command<{ reference: string; cursor: number }, ArrayBuffer | number[]>;
  library_artwork: Command<{ libraryId: string }, LibraryArtworkRow[]>;
  art_catalogue: Command<{ media: ScrapeMedia }, ListItem[]>;
  preview_art_import: Command<{ library: string }, ArtImportRow[]>;
  import_artwork: Command<{ library: string; choices: ArtImportChoice[] }, { imported: number; issues: string[] }>;
  preview_art_upload: Command<{ request: TransferRequest }, { rows: ArtUploadRow[]; review: ArtReview }>;
  firmware_artwork_defaults: Command<void, [Firmware, ScrapeMedia][]>;

  // Artwork scraping
  scrape_artwork: Command<{
    request: { jobId: string; library: string } & ScrapeTarget & ScrapeOptions; progress: ProgressSink<ScrapeProgress>;
  }, ScrapeReport>;
  cancel_scrape_artwork: Command<{ jobId: string }, boolean | void>;
  update_scraper_settings: Command<{ scraper: ScraperPreferences }, Settings>;
  scraper_api_configured: Command<void, boolean>;
  open_screenscraper_registration: Command<void, void>;
  scraper_account_status: Command<void, ScraperAccount>;
  save_scraper_account: Command<{ credentials: { username?: string; password?: string } }, ScraperAccount>;
  test_scraper_account: Command<void, ScraperAccount>;
  disconnect_scraper_account: Command<void, ScraperAccount>;

  // MinUI card setup
  minui_kit_status: Command<void, MinuiKitUpdate>;
  import_minui_kit: Command<{ folder: string }, MinuiKitUpdate>;
  set_default_minui_release: Command<{ version: string }, MinuiKitUpdate>;
  add_minui_boot_logos: Command<{ paths: string[] }, MinuiKitUpdate>;
  select_minui_boot_logo: Command<{ id: string }, MinuiKitUpdate>;
  flip_minui_boot_logo: Command<{ id: string }, MinuiKitUpdate>;
  remove_minui_boot_logo: Command<{ id: string }, MinuiKitUpdate>;
  set_minui_image: Command<{ slot: MinuiImageSlotId; path: string }, MinuiKitUpdate>;
  flip_minui_image: Command<{ slot: MinuiImageSlotId }, MinuiKitUpdate>;
  reset_minui_image: Command<{ slot: MinuiImageSlotId }, MinuiKitUpdate>;
  use_saved_minui_image: Command<{ slot: MinuiImageSlotId; id: string }, MinuiKitUpdate>;
  remove_saved_minui_image: Command<{ id: string }, MinuiKitUpdate>;
  set_minui_map: Command<{ key: string; path: string }, MinuiKitUpdate>;
  reset_minui_map: Command<{ key: string }, MinuiKitUpdate>;
  /** Saves a copy of a folder's map.txt in `folder`; returns the new file's path. */
  export_minui_map: Command<{ key: string; folder: string }, string>;
  /** Opens the folder of the map.txt copy saved last. */
  open_minui_export_folder: Command<void, void>;
  set_minui_pak: Command<{ platform: string; name: string; folder: string }, MinuiKitUpdate>;
  /** Adds a tool from its `<Name>.pak` folder; the summary names it. */
  add_minui_pak: Command<{ platform: string; folder: string }, MinuiKitUpdate>;
  reset_minui_pak: Command<{ platform: string; name: string }, MinuiKitUpdate>;
  preview_minui_plan: Command<{ cardId: string; request: MinuiPlanRequest }, MinuiPreview>;
  apply_minui_plan: Command<{ planId: string; progress: ProgressSink<MinuiApplyProgress> }, MinuiApplyReport>;
}

export type CommandName = keyof BackendCommands;
export type ArgsOf<K extends CommandName> = BackendCommands[K]['args'];
export type ResultOf<K extends CommandName> = BackendCommands[K]['result'];
/** Rest parameters for `Backend.call`: no payload argument when `args` is `void`. */
export type CallArgs<K extends CommandName> = ArgsOf<K> extends void ? [] : [args: ArgsOf<K>];
