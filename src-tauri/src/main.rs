#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use core::{
    native::{self, describe, Outcome},
    ArtworkSource, ComparisonProgress, CopyProgress, CopyReport, CopySelection, ListItem, Profile,
    RemovalPreview, RemovalReport,
};
mod artwork;
mod cards;
mod compare;
mod gamers;
mod library_display;
mod managed;
mod saves;
mod saves_automation;
mod saves_page;
mod saves_restore;
#[cfg(windows)]
mod scrape;
use artwork::{ArtworkRegistry, CompareResults, ListRow};
use core::bios::{self, BiosInputs, BiosInventory, BiosOptions, BiosPreview};
#[cfg(windows)]

use rom_curator_core as core;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, RwLock,
    },
};
use tauri::{ipc::Channel, AppHandle, Manager};
use uuid::Uuid;

const DEFAULT_SYSTEMS_SIDEBAR_WIDTH: u32 = 380;
const MIN_SYSTEMS_SIDEBAR_WIDTH: u32 = 260;
const MAX_SYSTEMS_SIDEBAR_WIDTH: u32 = 560;
const DEFAULT_WINDOW_WIDTH: u32 = 1050;
const DEFAULT_WINDOW_HEIGHT: u32 = 760;
const MIN_WINDOW_WIDTH: u32 = 760;
const MIN_WINDOW_HEIGHT: u32 = 560;
const MAX_WINDOW_WIDTH: u32 = 7680;
const MAX_WINDOW_HEIGHT: u32 = 4320;

fn default_systems_sidebar_width() -> u32 {
    DEFAULT_SYSTEMS_SIDEBAR_WIDTH
}

fn deserialize_systems_sidebar_width<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(u32::deserialize(deserializer)?.clamp(MIN_SYSTEMS_SIDEBAR_WIDTH, MAX_SYSTEMS_SIDEBAR_WIDTH))
}

fn default_window_width() -> u32 {
    DEFAULT_WINDOW_WIDTH
}

fn default_window_height() -> u32 {
    DEFAULT_WINDOW_HEIGHT
}

fn deserialize_window_width<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(u32::deserialize(deserializer)?.clamp(MIN_WINDOW_WIDTH, MAX_WINDOW_WIDTH))
}

fn deserialize_window_height<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(u32::deserialize(deserializer)?.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT))
}

#[derive(Clone, Deserialize, Serialize)]
struct Settings {
    #[serde(default, alias = "library")]
    left: Option<PathBuf>,
    #[serde(default)]
    managed: Option<core::managed::Binding>,
    #[serde(default)]
    scanned:u64,
    #[serde(default)]
    menu_position: MenuPosition,
    #[serde(default)]
    theme: Theme,
    #[serde(default)]
    library_display: library_display::LibraryDisplay,
    #[serde(default)]
    library_last_systems: BTreeMap<String, String>,
    #[serde(
        default = "default_systems_sidebar_width",
        deserialize_with = "deserialize_systems_sidebar_width"
    )]
    systems_sidebar_width: u32,
    #[serde(
        default = "default_window_width",
        deserialize_with = "deserialize_window_width"
    )]
    window_width: u32,
    #[serde(
        default = "default_window_height",
        deserialize_with = "deserialize_window_height"
    )]
    window_height: u32,
    #[serde(default)]
    bios_folder: Option<PathBuf>,
    #[serde(default)]
    bios_scan: Option<BiosScan>,
    #[serde(default)]
    profiles: Vec<Profile>,
    #[serde(default)]
    cards: BTreeMap<String, CardBinding>,
    #[serde(default)]
    devices: BTreeMap<String, DeviceProfile>,
    /// Save retention policy per managed library: library ID to policy.
    #[serde(default, deserialize_with = "saves_automation::lenient_policies", skip_serializing_if = "BTreeMap::is_empty")]
    retention: BTreeMap<String, core::saves::retention::RetentionPolicy>,
    #[cfg(windows)]
    #[serde(default)]
    scraper: scrape::Preferences,
}

/// Local registry record for a card, keyed by its portable `cardId`. It holds the
/// accepted Windows volume identity plus last-known observations and
/// library-scoped preferences that never belong in the portable marker.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CardBinding {
    volume_identity: String,
    last_root: PathBuf,
    last_label: String,
    /// Last verified portable details, shown while the card is disconnected.
    #[serde(default, deserialize_with = "cards::lenient_snapshot", skip_serializing_if = "Option::is_none")]
    snapshot: Option<core::CardRecord>,
    /// When this PC first registered the card (local only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    registered_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_seen_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_capacity: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_available: Option<u64>,
    /// Default ROM list per managed library: library ID to list ID.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    default_lists: BTreeMap<String, String>,
    /// Gamer assignment per managed library: library ID to assignment.
    #[serde(default, deserialize_with = "gamers::lenient_assignments", skip_serializing_if = "BTreeMap::is_empty")]
    gamers: BTreeMap<String, gamers::CardAssignment>,
    /// Automatic-backup attempts per managed library: library ID to the last attempt and success.
    #[serde(default, deserialize_with = "saves_automation::lenient_records", skip_serializing_if = "BTreeMap::is_empty")]
    auto_backups: BTreeMap<String, saves_automation::AutoBackupRecord>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct DeviceProfile {
    name: String,
    variant: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            left: None,
            managed: None,scanned:0,
            menu_position: MenuPosition::default(),
            theme: Theme::default(),
            library_display: library_display::LibraryDisplay::default(),
            library_last_systems: BTreeMap::new(),
            systems_sidebar_width: DEFAULT_SYSTEMS_SIDEBAR_WIDTH,
            window_width: DEFAULT_WINDOW_WIDTH,
            window_height: DEFAULT_WINDOW_HEIGHT,
            bios_folder: None,
            bios_scan: None,
            profiles: Vec::new(),
            cards: BTreeMap::new(),
            devices: BTreeMap::new(),
            retention: BTreeMap::new(),
            #[cfg(windows)]
            scraper: scrape::Preferences::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum MenuPosition {
    #[default]
    Top,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum Theme {
    #[default]
    #[serde(alias = "default")]
    RetroVibes,
    RetroEmo,
    DarkMode,
    NintendoPurple,
    #[serde(alias = "neon-green")]
    Matrix,
}

#[derive(Clone, Deserialize, Serialize)]
struct BiosScan {
    scanned_at_ms: u64,
    inventory: BiosInventory,
}

struct State {
    data: Mutex<Settings>,
    path: PathBuf,
    mappings: Mutex<core::FolderMappings>,
    mappings_path: PathBuf,
    _instance: fs::File,
    copying: Mutex<Option<ActiveCopy>>,
    compare: compare::CompareState,
    card_write: Mutex<()>,
    card_access: RwLock<()>,
    artwork: Mutex<ArtworkRegistry>,
}

struct ActiveCopy {
    id: u32,
    cancelled: Arc<AtomicBool>,
}

impl State {
    fn card_access(&self) -> Outcome<std::sync::RwLockReadGuard<'_, ()>> {
        self.card_access
            .try_read()
            .map_err(|_| "SD card access is unavailable during eject.".into())
    }

    fn artworks(&self) -> Outcome<std::sync::MutexGuard<'_, ArtworkRegistry>> {
        self.artwork
            .lock()
            .map_err(|_| "Artwork is unavailable.".into())
    }
    fn update(&self, edit: impl FnOnce(&mut Settings) -> Outcome<()>) -> Outcome<()> {
        let mut current = self.data.lock().map_err(|_| "Settings unavailable.")?;
        let mut next = current.clone();
        edit(&mut next)?;
        let temp = self
            .path
            .with_file_name(format!("compare-{}.tmp", Uuid::new_v4()));
        let result = (|| {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(describe)?;
            file.write_all(&serde_json::to_vec_pretty(&next).map_err(describe)?)
                .map_err(describe)?;
            file.sync_all().map_err(describe)?;
            drop(file);
            fs::rename(&temp, &self.path).map_err(describe)
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result?;
        *current = next;
        Ok(())
    }

    fn snapshot(&self) -> Outcome<Settings> {
        self.data
            .lock()
            .map(|data| data.clone())
            .map_err(|_| "Settings unavailable.".into())
    }

    fn mappings_snapshot(&self) -> Outcome<core::FolderMappings> {
        self.mappings
            .lock()
            .map(|data| data.clone())
            .map_err(|_| "Folder mappings unavailable.".into())
    }

    fn update_mappings(
        &self,
        edit: impl FnOnce(&mut core::FolderMappings) -> Outcome<()>,
    ) -> Outcome<core::FolderMappings> {
        let mut current = self
            .mappings
            .lock()
            .map_err(|_| "Folder mappings unavailable.")?;
        let mut next = current.clone();
        edit(&mut next)?;
        core::validate_mappings(&next)?;
        let temp = self
            .mappings_path
            .with_file_name(format!("folder-mappings-{}.tmp", Uuid::new_v4()));
        let result = (|| {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(describe)?;
            file.write_all(&serde_json::to_vec_pretty(&next).map_err(describe)?)
                .map_err(describe)?;
            file.sync_all().map_err(describe)?;
            drop(file);
            fs::rename(&temp, &self.mappings_path).map_err(describe)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result?;
        core::set_active_mappings(next.clone())?;
        *current = next.clone();
        Ok(next)
    }

    #[cfg(test)]
    fn delete_profile(&self, id: &str) -> Outcome<()> {
        let mut archive = None;
        let mut _directory_guards = None;
        let result = self.update(|settings| {
            let index = settings
                .profiles
                .iter()
                .position(|profile| profile.id == id)
                .ok_or("This ROM list no longer exists.")?;
            let bytes = serde_json::to_vec_pretty(&settings.profiles[index]).map_err(describe)?;
            let parent = self.path.parent().ok_or("Missing app data directory.")?;
            let mut guards = native::lock_path(parent)?;
            let directory = parent.join("deleted_lists");
            match fs::create_dir(&directory) {
                Ok(()) => (),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(describe(error)),
            }
            guards.push(native::lock_dir(&directory)?);
            _directory_guards = Some(guards);
            let path = directory.join(format!("{}.json", Uuid::new_v4()));
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(describe)?;
            archive = Some(path);
            file.write_all(&bytes)
                .and_then(|_| file.sync_all())
                .map_err(describe)?;
            settings.profiles.remove(index);
            Ok(())
        });
        if let Err(error) = result {
            if let Some(path) = archive {
                if let Err(cleanup) = fs::remove_file(&path) {
                    return Err(format!("{error} The active ROM list was kept. Could not remove the archive at {}: {cleanup}", path.display()));
                }
            }
            return Err(error);
        }
        Ok(())
    }
}

#[tauri::command]
async fn scan_folder_layout(
    app: AppHandle,
    root: PathBuf,
    identity: String,
    fallback: Option<PathBuf>,
    sd_folder: PathBuf,
) -> Outcome<Vec<core::FolderClassification>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let folder = checked_sd_folder(&root, &identity, fallback.as_deref())?
            .ok_or("Choose the ROM folder on the SD card.")?;
        if folder != sd_folder {
            return Err("The SD card ROM folder changed. Refresh the drive list.".into());
        }
        let result = compare::card_layout(&folder, &state.mappings_snapshot()?)?;
        check_card(&root, &identity)?;
        Ok(result)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
fn save_folder_mapping(
    state: tauri::State<'_, State>,
    folder: String,
    system: Option<String>,
) -> Outcome<core::FolderMappings> {
    core::relative(&folder)?;
    state.update_mappings(|mappings| {
        mappings
            .aliases
            .insert(core::normalize_folder(&folder), system);
        Ok(())
    })
}

#[tauri::command]
fn dashboard(state: tauri::State<'_, State>) -> Outcome<Settings> {
    state.snapshot()
}

#[tauri::command]
fn update_appearance(
    state: tauri::State<'_, State>,
    menu_position: MenuPosition,
    theme: Theme,
) -> Outcome<Settings> {
    state.update(|settings| {
        settings.menu_position = menu_position;
        settings.theme = theme;
        Ok(())
    })?;
    state.snapshot()
}

#[tauri::command]
fn update_systems_sidebar_width(state: tauri::State<'_, State>, width: u32) -> Outcome<Settings> {
    if !(MIN_SYSTEMS_SIDEBAR_WIDTH..=MAX_SYSTEMS_SIDEBAR_WIDTH).contains(&width) {
        return Err("The Systems panel width is outside the allowed range.".into());
    }
    state.update(|settings| {
        settings.systems_sidebar_width = width;
        Ok(())
    })?;
    state.snapshot()
}

fn validate_window_size(width: u32, height: u32) -> Outcome<()> {
    if !(MIN_WINDOW_WIDTH..=MAX_WINDOW_WIDTH).contains(&width)
        || !(MIN_WINDOW_HEIGHT..=MAX_WINDOW_HEIGHT).contains(&height)
    {
        return Err("The window size is outside the allowed range.".into());
    }
    Ok(())
}

fn persist_window_size(state: &State, width: u32, height: u32) -> Outcome<Settings> {
    validate_window_size(width, height)?;
    state.update(|settings| {
        settings.window_width = width;
        settings.window_height = height;
        Ok(())
    })?;
    state.snapshot()
}

fn apply_window_dimensions(
    window: &tauri::WebviewWindow,
    state: &State,
    width: u32,
    height: u32,
) -> Outcome<Settings> {
    validate_window_size(width, height)?;
    window
        .set_size(tauri::LogicalSize::new(f64::from(width), f64::from(height)))
        .map_err(describe)?;
    persist_window_size(state, width, height)
}

#[tauri::command]
fn save_window_size(state: tauri::State<'_, State>, width: u32, height: u32) -> Outcome<Settings> {
    persist_window_size(&state, width, height)
}

#[tauri::command]
fn apply_window_size(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, State>,
    width: u32,
    height: u32,
) -> Outcome<Settings> {
    apply_window_dimensions(&window, &state, width, height)
}

#[tauri::command]
fn reset_window_size(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, State>,
) -> Outcome<Settings> {
    apply_window_dimensions(&window, &state, DEFAULT_WINDOW_WIDTH, DEFAULT_WINDOW_HEIGHT)
}

#[tauri::command]
async fn scan_bios(app: AppHandle, folder: Option<PathBuf>) -> Outcome<BiosScan> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        scan_bios_folder(&state, folder)
    })
    .await
    .map_err(describe)?
}

fn scan_bios_folder(state: &State, folder: Option<PathBuf>) -> Outcome<BiosScan> {
    let _access = state.card_access()?;
    let snapshot = state.snapshot()?;
    let root = folder
        .as_ref()
        .or(snapshot.bios_folder.as_ref())
        .ok_or("Choose the local BIOS folder.")?;
    if let Some(roms) = snapshot.left.as_deref().filter(|path| path.exists()) {
        bios::check_local_folder(root, roms.parent().ok_or("Missing library root")?)?;
    }
    let inventory = bios::scan(root)?;
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(describe)?;
    let scan = BiosScan {
        scanned_at_ms: elapsed.as_millis().try_into().map_err(describe)?,
        inventory,
    };
    state.update(|settings| {
        if settings.bios_folder != snapshot.bios_folder {
            return Err("The BIOS folder changed during the scan. Try again.".into());
        }
        if settings.left != snapshot.left {
            if let Some(roms) = settings.left.as_deref().filter(|path| path.exists()) {
                bios::check_local_folder(root, roms.parent().ok_or("Missing library root")?)?;
            }
        }
        settings.bios_folder = Some(root.to_owned());
        settings.bios_scan = Some(scan.clone());
        Ok(())
    })?;
    Ok(scan)
}

#[tauri::command]
async fn list_drives(app: AppHandle) -> Outcome<Vec<DriveView>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        drive_views(&state)
    })
    .await
    .map_err(describe)?
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DriveView {
    root: PathBuf,
    label: String,
    /// Name shown by the OS file manager (display only; falls back to the volume label).
    name: String,
    /// Total volume size in bytes, when Windows reports it (display only).
    capacity: Option<u64>,
    identity: String,
    metadata: core::CardFile,
    duplicate_id: bool,
    identity_changed: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CardSaveResponse {
    file: core::CardFile,
    warning: Option<String>,
}

fn card_save_response(
    saved: core::cards::CardSaveOutcome,
    binding_result: Outcome<()>,
) -> CardSaveResponse {
    let mut warnings = saved.warning.into_iter().collect::<Vec<_>>();
    if let Err(error) = binding_result {
        warnings.push(format!(
            "The card details were saved and verified, but their local card-to-volume association could not be saved: {error}. Reopen Card details and save again to retry."
        ));
    }
    CardSaveResponse {
        file: saved.file,
        warning: (!warnings.is_empty()).then(|| warnings.join(" ")),
    }
}

fn bind_after_card_save(
    state: &State,
    root: &Path,
    identity: &str,
    file: &core::CardFile,
) -> Outcome<()> {
    let drive = native::mounted_drive(root)?;
    if drive.identity != identity {
        return Err(
            "The selected drive identity changed after saving; the local association was not updated."
                .into(),
        );
    }
    let record = file
        .record
        .as_ref()
        .ok_or("Verified card details are unavailable.")?;
    state.bind_card(record, &drive)
}

fn drive_views(state: &State) -> Outcome<Vec<DriveView>> {
    let drives = native::mounted_drives();
    let files = drives
        .iter()
        .map(|drive| core::cards::inspect(&drive.root))
        .collect::<Vec<_>>();
    let mut counts = BTreeMap::<String, usize>::new();
    for id in files
        .iter()
        .filter_map(|file| file.record.as_ref().map(|record| record.card_id.clone()))
    {
        *counts.entry(id).or_default() += 1;
    }
    let settings = state.snapshot()?;
    Ok(drives
        .into_iter()
        .zip(files)
        .map(|(drive, metadata)| {
            let card_id = metadata
                .record
                .as_ref()
                .map(|record| record.card_id.as_str());
            DriveView {
                name: native::display_name(&drive.root).unwrap_or_else(|| drive.label.clone()),
                capacity: native::capacity(&drive.root),
                root: drive.root,
                label: drive.label,
                identity_changed: card_id
                    .and_then(|id| settings.cards.get(id))
                    .is_some_and(|binding| binding.volume_identity != drive.identity),
                duplicate_id: card_id
                    .and_then(|id| counts.get(id))
                    .is_some_and(|count| *count > 1),
                identity: drive.identity,
                metadata,
            }
        })
        .collect())
}

#[tauri::command]
async fn eject_sd_card(
    app: AppHandle,
    root: PathBuf,
    identity: String,
    allow_reader: bool,
) -> Outcome<native::EjectOutcome> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _operation = state.card_write.try_lock().map_err(|_| {
            "Wait for the current SD card operation to finish, then try Eject again."
        })?;
        // A running automatic backup of this card stops and records an interrupted session.
        let _ejecting = saves_automation::ejecting(&root);
        let _exclusive = state
            .card_access
            .write()
            .map_err(|_| "SD card access is unavailable.")?;
        let mut artwork = state.artworks()?;
        let result = native::eject_sd_card(&root, &identity, allow_reader)?;
        if matches!(result, native::EjectOutcome::Ejected) {
            artwork.clear_card(&root);
        }
        Ok(result)
    })
    .await
    .map_err(describe)?
}

fn checked_sd_folder(
    root: &Path,
    identity: &str,
    fallback: Option<&Path>,
) -> Outcome<Option<PathBuf>> {
    if native::sd_identity(root)? != identity {
        return Err("The selected SD card changed. Refresh the drive list.".into());
    }
    let folder = if fallback.is_none() {
        core::cards::inspect(root)
            .record
            .filter(|record| !record.rom_root.is_empty())
            .and_then(|record| core::relative(&record.rom_root).ok())
            .and_then(|relative| {
                let path = root.join(relative);
                native::lock_path(&path).ok().map(|_| path)
            })
            .or(native::sd_rom_folder(root, None)?)
    } else {
        native::sd_rom_folder(root, fallback)?
    };
    if native::mounted_drive(root)?.identity != identity {
        return Err("The selected SD card changed. Refresh the drive list.".into());
    }
    Ok(folder)
}

fn duplicate_card_id(root: &Path, card_id: &str) -> bool {
    native::mounted_drives()
        .into_iter()
        .filter(|drive| drive.root != root)
        .filter_map(|drive| core::cards::inspect(&drive.root).record)
        .any(|record| record.card_id == card_id)
}

impl State {
    fn check_metadata_write(&self, root: &Path, identity: &str) -> Outcome<()> {
        let Some(record) = core::cards::inspect(root).record else {
            return Ok(());
        };
        if duplicate_card_id(root, &record.card_id) {
            return Err("This card ID is mounted more than once. Resolve the duplicate before writing to either card.".into());
        }
        if self
            .snapshot()?
            .cards
            .get(&record.card_id)
            .is_some_and(|binding| binding.volume_identity != identity)
        {
            return Err("This card ID is attached to a different Windows volume identity. Confirm the card identity or assign a new ID before writing.".into());
        }
        Ok(())
    }

    fn bind_card(&self, record: &core::CardRecord, drive: &native::MountedDrive) -> Outcome<()> {
        self.update(|settings| {
            if let Some(device) = &record.device {
                settings.devices.insert(
                    device.id.clone(),
                    DeviceProfile {
                        name: device.name.clone(),
                        variant: device.variant.clone(),
                    },
                );
            }
            let now = core::cards::now_utc();
            let binding = settings.cards.entry(record.card_id.clone()).or_default();
            binding.volume_identity.clone_from(&drive.identity);
            binding.last_root.clone_from(&drive.root);
            binding.last_label.clone_from(&drive.label);
            binding.snapshot = Some(record.clone());
            binding.registered_at.get_or_insert_with(|| now.clone());
            binding.last_seen_at = Some(now);
            Ok(())
        })
    }
}

fn prepare_device_assignment(
    settings: &Settings,
    current: Option<&core::CardRecord>,
    record: &mut core::CardRecord,
) -> Outcome<()> {
    let Some(device) = record.device.as_mut() else {
        return Ok(());
    };
    if device.id.is_empty() {
        if device.name.trim().is_empty() && device.variant.trim().is_empty() {
            record.device = None;
            return Ok(());
        }
        if device.name.trim().is_empty() {
            return Err("Enter a device name when adding a handheld.".into());
        }
        device.id = Uuid::new_v4().to_string();
        return Ok(());
    }

    if let Some(profile) = settings.devices.get(&device.id) {
        device.name.clone_from(&profile.name);
        device.variant.clone_from(&profile.variant);
        return Ok(());
    }

    if current
        .and_then(|saved| saved.device.as_ref())
        .is_some_and(|saved| saved.id == device.id)
        && !device.name.trim().is_empty()
    {
        return Ok(());
    }

    Err("Choose a known device or add a new device. Device IDs are managed by ROMnomicon.".into())
}

#[tauri::command]
async fn inspect_card(app: AppHandle, root: PathBuf, identity: String) -> Outcome<core::CardFile> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        check_card(&root, &identity)?;
        Ok(core::cards::inspect(&root))
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
async fn save_card_metadata(
    app: AppHandle,
    root: PathBuf,
    identity: String,
    mut record: core::CardRecord,
    expected_revision: Option<String>,
) -> Outcome<CardSaveResponse> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _write = state
            .card_write
            .try_lock()
            .map_err(|_| "Another card operation is active.")?;
        let _access = state.card_access()?;
        check_card(&root, &identity)?;
        let current = core::cards::inspect(&root);
        if current
            .record
            .as_ref()
            .is_some_and(|saved| saved.card_id != record.card_id)
        {
            return Err("Card IDs cannot be edited. Use Assign new ID to resolve a clone or duplicate.".into());
        }
        prepare_device_assignment(&state.snapshot()?, current.record.as_ref(), &mut record)?;
        if current
            .record
            .as_ref()
            .is_some_and(|saved| duplicate_card_id(&root, &saved.card_id) && saved.card_id == record.card_id)
        {
            return Err("This card ID is mounted more than once. Assign this card a new ID before editing its details.".into());
        }
        if current.record.is_some()
            && state
                .snapshot()?
                .cards
                .get(&record.card_id)
                .is_some_and(|binding| binding.volume_identity != identity)
        {
            return Err("This card ID belongs to a different Windows volume identity. Confirm the identity or assign a new ID.".into());
        }
        let saved = core::cards::update_on_volume(
            &root,
            &identity,
            core::CardChange::Details(record),
            expected_revision.as_deref(),
        )?;
        let binding_result = if saved.warning.is_none() {
            bind_after_card_save(&state, &root, &identity, &saved.file)
        } else {
            Ok(())
        };
        Ok(card_save_response(saved, binding_result))
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
async fn accept_card_identity(app: AppHandle, root: PathBuf, identity: String) -> Outcome<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _write = state
            .card_write
            .try_lock()
            .map_err(|_| "Another card operation is active.")?;
        let _access = state.card_access()?;
        check_card(&root, &identity)?;
        let file = core::cards::inspect(&root);
        let record = file
            .record
            .as_ref()
            .ok_or("This card has no valid ROMnomicon details.")?;
        if duplicate_card_id(&root, &record.card_id) {
            return Err(
                "Resolve the duplicate card ID before accepting this volume identity.".into(),
            );
        }
        let drive = native::mounted_drive(&root)?;
        state.bind_card(record, &drive)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
async fn assign_new_card_id(
    app: AppHandle,
    root: PathBuf,
    identity: String,
) -> Outcome<CardSaveResponse> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _write = state
            .card_write
            .try_lock()
            .map_err(|_| "Another card operation is active.")?;
        let _access = state.card_access()?;
        check_card(&root, &identity)?;
        let current = core::cards::inspect(&root);
        if current.record.is_none() {
            return Err("This card has no valid ROMnomicon details.".into());
        }
        let saved = core::cards::update_on_volume(
            &root,
            &identity,
            core::CardChange::NewId,
            current.revision.as_deref(),
        )?;
        let binding_result = if saved.warning.is_none() {
            bind_after_card_save(&state, &root, &identity, &saved.file)
        } else {
            Ok(())
        };
        Ok(card_save_response(saved, binding_result))
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
async fn resolve_sd_folder(
    app: AppHandle,
    root: PathBuf,
    identity: String,
    fallback: Option<PathBuf>,
) -> Outcome<Option<PathBuf>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        checked_sd_folder(&root, &identity, fallback.as_deref())
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
fn save_profile(
    state: tauri::State<'_, State>,
    id: Option<String>,
    name: String,
    items: Vec<ListItem>,
    artwork_type: Option<core::ListArtwork>,
) -> Outcome<String> {
    let id = id.unwrap_or_else(|| Uuid::new_v4().to_string());
    let profile = Profile {
        schema_version: 2,
        id: id.clone(),
        name: name.trim().to_owned(),
        artwork_type,
        items,
        entries: Vec::new(),
    };
    core::validate_profile(&profile)?;
    let _access=state.card_access()?;
    let mut lib=managed::active(&state.snapshot()?)?;
    lib.save_list(&profile)?;
    let profiles=lib.lists()?;
    state.update(|s|{s.profiles=profiles;Ok(())})?;
    Ok(id)
}

#[tauri::command]
fn delete_profile(state: tauri::State<'_, State>, id: String) -> Outcome<()> {
    let _access=state.card_access()?;
    let lib=managed::active(&state.snapshot()?)?;
    lib.archive_list(&id)?;
    let profiles=lib.lists()?;
    state.update(|s|{s.profiles=profiles;Ok(())})
}

#[tauri::command]
fn system_options() -> Vec<(String, String, Vec<String>)> {
    core::system_options()
        .iter()
        .map(|system| {
            (
                system.id.clone(),
                system.label.clone(),
                system.aliases.clone(),
            )
        })
        .collect()
}

#[tauri::command]
async fn catalogue(app: AppHandle, folder: PathBuf) -> Outcome<Vec<ListRow>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let lib=managed::active(&state.snapshot()?)?;
        if lib.roms()!=folder{return Err("Select the active managed library.".into())}
        artwork::library_rows(&state,&folder,core::ArtworkKind::BoxArt,false)
    })
    .await
    .map_err(describe)?
}

fn catalogue_entries(folder: &Path) -> Outcome<Vec<(ListItem, Option<ArtworkSource>)>> {
    #[cfg(test)]
    if !folder.parent().is_some_and(|p|p.join(".romnomicon").exists()) {
    let single = core::catalogue_single_system(folder).is_some();
    return core::catalogue(folder)?
        .iter()
        .map(|path| {
            let item = ListItem::from_library(path)?;
            let source = if single {
                ArtworkSource::in_system_folder(folder, &item.path)
            } else {
                ArtworkSource::from_scanned(folder, path)
            };
            Ok((item, source))
        })
        .collect();
    }
    let lib=core::managed::Library::open(folder.parent().ok_or("Missing library root")?,None)?;
    if lib.roms()!=folder{return Err("Choose managed Roms.".into())}
    lib.records()?.into_iter().filter(|r|r.available).map(|r|Ok((ListItem::from_library(&r.path)?,None))).collect()
}

#[tauri::command]
async fn read_rom_artwork(
    app: AppHandle,
    reference: String,
    cursor: u32,
) -> Outcome<tauri::ipc::Response> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let library_id = state
            .data
            .lock()
            .map_err(|_| "Settings unavailable.")?
            .managed
            .as_ref()
            .map(|binding| binding.id.clone());
        let sources = state
            .artworks()?
            .sources(&reference, library_id.as_deref())
            .unwrap_or_default();
        let mut response = Vec::new();
        if let Some((next, bytes)) = core::read_artwork_from(&sources, cursor as usize) {
            if let Ok(next) = u32::try_from(next) {
                response.reserve(4 + bytes.len());
                response.extend_from_slice(&next.to_le_bytes());
                response.extend(bytes);
            }
        }
        Ok(tauri::ipc::Response::new(response))
    })
    .await
    .map_err(describe)?
}

fn profile_items(profiles: &[Profile], id: &str) -> Outcome<Vec<ListItem>> {
    list_items(find_profile(profiles, id)?)
}

fn find_profile<'a>(profiles: &'a [Profile], id: &str) -> Outcome<&'a Profile> {
    Ok(profiles
        .iter()
        .find(|list| list.id == id)
        .ok_or("Choose a ROM list.")?)
}

fn list_items(profile: &Profile) -> Outcome<Vec<ListItem>> {
    core::validate_profile(profile)?;
    if profile.schema_version == 1 {
        profile
            .entries
            .iter()
            .map(|path| ListItem::from_library(path))
            .collect()
    } else {
        Ok(profile.items.clone())
    }
}

fn check_card(root: &Path, identity: &str) -> Outcome<()> {
    if native::mounted_drive(root)?.identity != identity {
        return Err("The selected SD card changed. Refresh the drive list.".into());
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CopyRequest {
    /// The comparison being acted on; it supplies the endpoints and items.
    session: String,
    selections: Vec<CopySelection>,
    bios: Option<BiosOptions>,
    bios_plan_id: Option<String>,
    artwork_firmware: Option<core::bios::Firmware>,
    #[serde(default)]
    transfer_artwork: core::TransferArtwork,
    #[serde(default)]
    artwork_only: bool,
    #[cfg(windows)]
    #[serde(default)]
    art_approval: Vec<artwork::ArtApproval>,
    #[cfg(windows)]
    art_review: Option<artwork::ArtReview>,
    #[serde(default)]
    destinations: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    existing_destinations: std::collections::BTreeSet<String>,
}

impl CopyRequest {
    fn minui_art(&self) -> bool {
        self.artwork_firmware == Some(core::bios::Firmware::Minui)
    }
}
fn validate_destination_approvals(request: &CopyRequest, destination: &std::path::Path) -> Outcome<()> {
    for (key, folder) in &request.destinations {
        let (direction, system) = key.split_once(':').ok_or("Invalid approved destination.")?;
        if direction != "to-card" {
            return Err("Invalid approved destination direction.".into());
        }
        let mut components = std::path::Path::new(folder).components();
        if !matches!(components.next(), Some(std::path::Component::Normal(_))) || components.next().is_some() {
            return Err("Approved destinations must be folders directly inside the destination root.".into());
        }
        if core::system_id(folder) != system {
            return Err("The approved folder does not match the requested system.".into());
        }
        let path = destination.join(folder);
        if request.existing_destinations.contains(key) {
            let metadata = std::fs::symlink_metadata(&path).map_err(|_| "The approved folder no longer exists. Review destinations again.")?;
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                return Err("The approved folder is no longer a safe directory. Review destinations again.".into());
            }
        } else if std::fs::symlink_metadata(&path).is_ok() {
            return Err("The suggested folder appeared after approval. Review destinations again.".into());
        }
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CopyFolderPlan {
    key: String,
    direction: &'static str,
    system: String,
    label: String,
    candidates: Vec<String>,
    proposed: Option<String>,
    create_options: Vec<String>,
}

#[tauri::command]
async fn preview_copy_folders(
    app: AppHandle,
    request: CopyRequest,
) -> Outcome<Vec<CopyFolderPlan>> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let session = state.compare.session(&request.session)?;
        compare::check_selections(&session, &request.selections)?;
        let (_, destination) = compare::transfer_roots(&state, &settings, &session)?;
        compare::check_managed_source(&settings, &session, &request.selections)?;
        let mut seen = std::collections::BTreeSet::new();
        let mut plans = Vec::new();
        for selection in &request.selections {
            let item = session
                .items
                .get(selection.index)
                .ok_or("Compare again.")?;
            let direction = "to-card";
            let key = format!("{direction}:{}", item.system);
            if !seen.insert(key.clone()) {
                continue;
            }
            let root_is_system = destination
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|folder| core::system_id(folder) == item.system);
            let candidates = if root_is_system {
                Vec::new()
            } else {
                core::matching_system_folders(&destination, &item.system)?
            };
            if root_is_system || candidates.len() == 1 {
                continue;
            }
            plans.push(CopyFolderPlan {
                key,
                direction,
                system: item.system.clone(),
                label: core::system_label(&item.system).to_owned(),
                proposed: candidates.is_empty().then(|| {
                    core::preferred_folder(&item.system)
                        .unwrap_or(&item.system)
                        .to_owned()
                }),
                create_options: candidates
                    .is_empty()
                    .then(|| core::system_folder_options(&item.system))
                    .unwrap_or_default(),
                candidates,
            });
        }
        compare::check_destination(&state, &session)?;
        Ok(plans)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
async fn preview_bios(app: AppHandle, request: CopyRequest) -> Outcome<BiosPreview> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let session = state.compare.session(&request.session)?;
        let (_, right) = compare::session_roots(&settings, &session)?;
        compare::check_managed_source(&settings, &session, &request.selections)?;
        let inputs = bios_inputs(&request, &settings, &session, &right)?;
        let plan = bios::preview(&inputs, &|| Ok(()))?;
        check_card(inputs.card, inputs.identity)?;
        Ok(plan)
    })
    .await
    .map_err(describe)?
}

fn bios_inputs<'a>(
    request: &'a CopyRequest,
    settings: &'a Settings,
    session: &'a compare::Session,
    right: &'a Path,
) -> Outcome<BiosInputs<'a>> {
    let (card, identity) = session
        .managed_card()
        .ok_or("BIOS uploads need a ROM list or library source and an SD card destination.")?;
    Ok(BiosInputs {
        local_bios: settings
            .bios_folder
            .as_deref()
            .ok_or("Choose the local BIOS folder on the BIOS page.")?,
        library: settings
            .left
            .as_deref()
            .ok_or("Choose the Local ROM Library.")?,
        card,
        identity,
        sd_roms: right,
        items: &session.items,
        selections: &request.selections,
        options: request
            .bios
            .as_ref()
            .ok_or("Choose the SD card firmware.")?,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CopyResponse {
    #[serde(flatten)]
    report: CopyReport,
    card_warning: Option<String>,
}

/// Whether a finished copy counts as a successful synchronization of the card.
fn synced_to_card(request: &CopyRequest, report: &CopyReport) -> bool {
    let uploads = request.artwork_only
        || request.bios.is_some()
        || request
            .selections
            .iter()
            .any(|selection| selection.direction == core::CopyDirection::ToCard);
    uploads && !report.cancelled && report.issues.is_empty()
}

/// Records `lastSyncedAt` on a registered card after a successful upload. Cards
/// without valid metadata are left unchanged. Failures are reported as warnings
/// because the copy itself already succeeded. Callers hold the card locks.
#[cfg(windows)]
fn record_card_sync(
    state: &State,
    root: &Path,
    identity: &str,
    request: &CopyRequest,
    report: &CopyReport,
) -> Option<String> {
    if !synced_to_card(request, report) {
        return None;
    }
    let current = core::cards::inspect(root);
    if current.status != core::CardStatus::Valid {
        return None;
    }
    let result = state
        .check_metadata_write(root, identity)
        .and_then(|_| {
            core::cards::update_on_volume(
                root,
                identity,
                core::CardChange::Synced,
                current.revision.as_deref(),
            )
        });
    card_sync_warning(result.map(|saved| saved.warning))
}

fn card_sync_warning(result: Outcome<Option<String>>) -> Option<String> {
    match result {
        Ok(None) => None,
        Ok(Some(warning)) => Some(warning),
        Err(error) => Some(format!(
            "The copy finished, but the card's last synchronization time could not be saved: {error}"
        )),
    }
}

#[tauri::command]
async fn copy_roms(
    app: AppHandle,
    request: CopyRequest,
    job_id: u32,
    progress: Channel<CopyProgress>,
) -> Outcome<CopyResponse> {
    if request.selections.iter().any(|s|s.direction==core::CopyDirection::ToLibrary){return Err("Use Import, which opens the reviewed import on the Setup page.".into())}
    #[cfg(not(windows))]
    return Err("ROM copying is available on Windows.".into());
    #[cfg(windows)]
    {
        let state = app.state::<State>();
        let cancelled = Arc::new(AtomicBool::new(false));
        {
            let mut active = state
                .copying
                .lock()
                .map_err(|_| "Copy state unavailable.")?;
            if active.is_some() {
                return Err("A copy is already running.".into());
            }
            *active = Some(ActiveCopy {
                id: job_id,
                cancelled: cancelled.clone(),
            });
        }
        let worker_app = app.clone();
        let outcome = tauri::async_runtime::spawn_blocking(move || {
            let state = worker_app.state::<State>();
            let _write = state
                .card_write
                .try_lock()
                .map_err(|_| "Another card operation is active.")?;
            let _access = state.card_access()?;
            let settings = state.snapshot()?;
            let session = state.compare.session(&request.session)?;
            compare::check_selections(&session, &request.selections)?;
            let (left, right) = compare::transfer_roots(&state, &settings, &session)?;
            compare::check_managed_source(&settings, &session, &request.selections)?;
            let card = session.managed_card();
            if (request.artwork_only || request.bios.is_some()) && card.is_none() {
                return Err("Artwork and BIOS uploads need a ROM list or library source and an SD card destination.".into());
            }
            validate_destination_approvals(&request, &right)?;
            if let Some((card_root, _)) = card {
                if let Some(folder) = settings.bios_folder.as_deref().filter(|path| path.exists()) {
                    bios::check_local_folder(folder, &left)?;
                    bios::check_local_folder(folder, card_root)?;
                }
            }
            let check = || compare::check_transfer(&state, &session);
            let control = core::CopyControl {
                cancelled: &|| cancelled.load(Ordering::Relaxed),
                progress: &|update| {
                    let _ = progress.send(update);
                },
                destinations: &request.destinations,
            };
            let report = match (&request.bios, &request.bios_plan_id) {
                (Some(_), Some(id)) => core::copy_with_bios(
                    &bios_inputs(&request, &settings, &session, &right)?,
                    id,
                    check,
                    &control,
                ),
                (None, None) => {
                    if request.artwork_only && !request.selections.is_empty() {
                        return Err("An artwork-only upload cannot include ROM selections.".into());
                    }
                    check()?;
                    // Artwork travels only with managed entries going to a card.
                    let artwork_plan = if let Some((_, identity)) = card {
                        let review = artwork::ArtReview::new(
                            &request,
                            identity,
                            session.list_id().unwrap_or_default(),
                            compare::list_artwork(&settings, &session)?,
                        );
                        let uploads = request.artwork_only || !request.selections.is_empty();
                        if uploads && request.art_review.as_ref() != Some(&review) {
                            return Err("The artwork selection changed. Review the upload again.".into());
                        }
                        let kind = review.resolved.kind;
                        let store = artwork::managed_store(&state, &left)?;
                        let art = if kind.is_some() && uploads {
                            let (comparison, targets) = artwork::art_targets(
                                &left,
                                &right,
                                &session.items,
                                &request.selections,
                                &control,
                            )?;
                            let rows = artwork::proposed_art(
                                &store,
                                kind,
                                &left,
                                &comparison,
                                &targets,
                                request.artwork_only,
                                request.minui_art(),
                            );
                            artwork::validate_art_upload(rows, &comparison, &request)?
                        } else if request.art_approval.is_empty() && !request.artwork_only {
                            Vec::new()
                        } else {
                            return Err("The artwork proposal changed. Review the upload again.".into());
                        };
                        Some((art, store, kind))
                    } else if request.art_approval.is_empty() && request.art_review.is_none() {
                        None
                    } else {
                        return Err("Artwork is unavailable for this transfer.".into());
                    };
                    let mut report = core::copy_missing_with(
                        &left,
                        &right,
                        &session.items,
                        &request.selections,
                        &check,
                        &control,
                    )?;
                    if let Some((art, store, kind)) = artwork_plan {
                        if !report.cancelled {
                            artwork::publish_art(
                                art,
                                &request.art_approval,
                                &store,
                                kind,
                                &right,
                                request.minui_art(),
                                check,
                                &control,
                                &mut report,
                            );
                        }
                    }
                    Ok(report)
                }
                _ => Err("Review the BIOS proposal before copying.".into()),
            }?;
            let card_warning = match &session.destination {
                compare::Endpoint::Card { root, identity, .. } => {
                    record_card_sync(&state, root, identity, &request, &report)
                }
                _ => None,
            };
            Ok(CopyResponse { report, card_warning })
        })
        .await;
        *state
            .copying
            .lock()
            .map_err(|_| "Copy state unavailable.")? = None;
        outcome.map_err(describe)?
    }
}

#[tauri::command]
fn cancel_copy(state: tauri::State<'_, State>, job_id: u32) -> Outcome<bool> {
    let active = state
        .copying
        .lock()
        .map_err(|_| "Copy state unavailable.")?;
    let Some(job) = active.as_ref().filter(|job| job.id == job_id) else {
        return Ok(false);
    };
    job.cancelled.store(true, Ordering::Relaxed);
    Ok(true)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemovalRequest {
    session: String,
}

/// A removal is only available for a saved list compared with an SD card.
#[cfg(windows)]
fn removal_session(state: &State, request: &RemovalRequest) -> Outcome<compare::Session> {
    let session = state.compare.session(&request.session)?;
    if session.list_id().is_none() || session.managed_card().is_none() {
        return Err("Removal needs a saved ROM list compared with an SD card.".into());
    }
    Ok(session)
}

#[tauri::command]
async fn preview_removal(app: AppHandle, request: RemovalRequest) -> Outcome<RemovalPreview> {
    #[cfg(not(windows))]
    return Err("ROM removal is available on Windows.".into());
    #[cfg(windows)]
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _write = state
            .card_write
            .try_lock()
            .map_err(|_| "Another card operation is active.")?;
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let session = removal_session(&state, &request)?;
        let (library, card) = compare::session_roots(&settings, &session)?;
        compare::check_managed_source(&settings, &session, &[])?;
        let preview = core::preview_removal(&library, &card, &session.items)?;
        compare::session_roots(&settings, &session)?;
        Ok(preview)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
async fn remove_unlisted(
    app: AppHandle,
    request: RemovalRequest,
    approved: RemovalPreview,
) -> Outcome<RemovalReport> {
    #[cfg(not(windows))]
    return Err("ROM removal is available on Windows.".into());
    #[cfg(windows)]
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _write = state
            .card_write
            .try_lock()
            .map_err(|_| "Another card operation is active.")?;
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let session = removal_session(&state, &request)?;
        let (library, card) = compare::transfer_roots(&state, &settings, &session)?;
        compare::check_managed_source(&settings, &session, &[])?;
        core::remove_unlisted(&library, &card, &session.items, &approved, || {
            compare::check_transfer(&state, &session)
        })
    })
    .await
    .map_err(describe)?
}

fn read_settings(path: &Path) -> std::io::Result<Option<Settings>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(std::io::Error::other),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn settings_without_a_bios_folder_still_load() {
        let settings: Settings =
            serde_json::from_str(r#"{"left":"D:/Library","profiles":[]}"#).unwrap();
        assert_eq!(settings.left.as_deref(), Some(Path::new("D:/Library")));
        assert_eq!(settings.menu_position, MenuPosition::Top);
        assert_eq!(settings.theme, Theme::RetroVibes);
        assert_eq!(
            settings.systems_sidebar_width,
            DEFAULT_SYSTEMS_SIDEBAR_WIDTH
        );
        assert_eq!(settings.window_width, DEFAULT_WINDOW_WIDTH);
        assert_eq!(settings.window_height, DEFAULT_WINDOW_HEIGHT);
        assert!(settings.bios_folder.is_none());
        assert!(settings.bios_scan.is_none());
    }

    #[test]
    fn saved_sidebar_widths_are_clamped_to_safe_limits() {
        let too_narrow: Settings = serde_json::from_str(r#"{"systems_sidebar_width":10}"#).unwrap();
        let too_wide: Settings =
            serde_json::from_str(r#"{"systems_sidebar_width":10000}"#).unwrap();
        assert_eq!(too_narrow.systems_sidebar_width, MIN_SYSTEMS_SIDEBAR_WIDTH);
        assert_eq!(too_wide.systems_sidebar_width, MAX_SYSTEMS_SIDEBAR_WIDTH);
    }

    #[test]
    fn saved_window_dimensions_are_clamped_and_validated() {
        let settings: Settings =
            serde_json::from_str(r#"{"window_width":10,"window_height":9000}"#).unwrap();
        assert_eq!(settings.window_width, MIN_WINDOW_WIDTH);
        assert_eq!(settings.window_height, MAX_WINDOW_HEIGHT);
        assert!(validate_window_size(MIN_WINDOW_WIDTH, MIN_WINDOW_HEIGHT).is_ok());
        assert!(validate_window_size(MIN_WINDOW_WIDTH - 1, MIN_WINDOW_HEIGHT).is_err());
        assert!(validate_window_size(MIN_WINDOW_WIDTH, MAX_WINDOW_HEIGHT + 1).is_err());
    }

    #[test]
    fn old_default_theme_setting_loads_as_retro_vibes() {
        let settings: Settings = serde_json::from_str(r#"{"theme":"default"}"#).unwrap();
        assert_eq!(settings.theme, Theme::RetroVibes);
        assert!(settings.devices.is_empty());
        assert_eq!(
            serde_json::to_value(settings).unwrap()["theme"],
            "retro-vibes"
        );
    }

    fn proposed_device(id: &str, name: &str, variant: &str) -> Option<core::CardDevice> {
        Some(core::CardDevice {
            id: id.into(),
            name: name.into(),
            variant: variant.into(),
        })
    }

    #[test]
    fn device_ids_are_generated_and_known_devices_are_reused() {
        let mut settings = Settings::default();
        let mut new_card = core::CardRecord::new("Games card".into());
        new_card.device = proposed_device("", "Anbernic RG280V", "Silver");
        prepare_device_assignment(&settings, None, &mut new_card).unwrap();
        let device = new_card.device.clone().unwrap();
        assert_eq!(Uuid::parse_str(&device.id).unwrap().to_string(), device.id);

        settings.devices.insert(
            device.id.clone(),
            DeviceProfile {
                name: device.name.clone(),
                variant: device.variant.clone(),
            },
        );
        let mut second_card = core::CardRecord::new("System card".into());
        second_card.device = proposed_device(&device.id, "Untrusted frontend value", "");
        prepare_device_assignment(&settings, None, &mut second_card).unwrap();
        let second = second_card.device.unwrap();
        assert_eq!(second.name, "Anbernic RG280V");
        assert_eq!(second.variant, "Silver");

        let mut blank = core::CardRecord::new("Loose card".into());
        blank.device = proposed_device("", "  ", "");
        prepare_device_assignment(&settings, None, &mut blank).unwrap();
        assert!(blank.device.is_none());
        blank.device = proposed_device("", "", "Silver");
        assert!(prepare_device_assignment(&settings, None, &mut blank).is_err());
    }

    #[test]
    fn arbitrary_frontend_device_ids_are_rejected_but_existing_cards_import() {
        let settings = Settings::default();
        let mut proposed = core::CardRecord::new("Card".into());
        proposed.device = proposed_device("typed-by-user", "Unknown", "");
        assert!(prepare_device_assignment(&settings, None, &mut proposed).is_err());

        let current = proposed.clone();
        assert!(prepare_device_assignment(&settings, Some(&current), &mut proposed).is_ok());
    }

    #[test]
    fn sync_timestamp_failures_are_warnings_not_copy_errors() {
        assert_eq!(card_sync_warning(Ok(None)), None);
        assert_eq!(
            card_sync_warning(Ok(Some("recheck".into()))).as_deref(),
            Some("recheck")
        );
        assert!(card_sync_warning(Err("Access is denied.".into()))
            .unwrap()
            .contains("last synchronization time could not be saved: Access is denied."));
        let response = serde_json::to_value(CopyResponse {
            report: CopyReport::default(),
            card_warning: Some("w".into()),
        })
        .unwrap();
        assert_eq!(response["cardWarning"], "w");
        assert_eq!(response["copied"], 0);
    }

    #[test]
    fn verified_card_save_keeps_success_and_reports_local_binding_failure() {
        let response = card_save_response(
            core::cards::CardSaveOutcome {
                file: core::CardFile {
                    status: core::CardStatus::Valid,
                    record: Some(core::CardRecord::new("Test card".into())),
                    revision: Some("revision".into()),
                    error: None,
                },
                warning: None,
            },
            Err("The parameter is incorrect.".into()),
        );
        assert_eq!(response.file.status, core::CardStatus::Valid);
        assert!(response
            .warning
            .as_deref()
            .is_some_and(|warning| warning.contains("The parameter is incorrect.")));
    }

    #[test]
    fn old_neon_green_theme_setting_loads_as_matrix() {
        let settings: Settings = serde_json::from_str(r#"{"theme":"neon-green"}"#).unwrap();
        assert_eq!(settings.theme, Theme::Matrix);
        assert_eq!(
            serde_json::to_value(settings).unwrap()["theme"],
            serde_json::Value::String("matrix".into())
        );
    }

    #[test]
    fn appearance_sidebar_and_window_preferences_are_saved_and_restored() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("target")
            .join(format!("appearance-settings-test-{}", Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let instance = directory.join("instance.lock");
        let state = State {
            data: Mutex::new(Settings::default()),
            path: directory.join("compare-settings.json"),
            mappings: Mutex::new(core::FolderMappings::default()),
            mappings_path: directory.join("folder-mappings.json"),
            _instance: fs::File::create(&instance).unwrap(),
            copying: Mutex::new(None),
            compare: Default::default(),
            card_write: Mutex::new(()),
            card_access: RwLock::new(()),
            artwork: Mutex::new(ArtworkRegistry::default()),
        };

        for (menu_position, theme) in [
            (MenuPosition::Top, Theme::RetroVibes),
            (MenuPosition::Left, Theme::RetroEmo),
            (MenuPosition::Left, Theme::DarkMode),
            (MenuPosition::Right, Theme::NintendoPurple),
            (MenuPosition::Right, Theme::Matrix),
        ] {
            state
                .update(|settings| {
                    settings.menu_position = menu_position;
                    settings.theme = theme;
                    settings.systems_sidebar_width = 440;
                    settings.window_width = 1280;
                    settings.window_height = 900;
                    Ok(())
                })
                .unwrap();

            let saved = read_settings(&state.path).unwrap().unwrap();
            assert_eq!(saved.menu_position, menu_position);
            assert_eq!(saved.theme, theme);
            assert_eq!(saved.systems_sidebar_width, 440);
            assert_eq!(saved.window_width, 1280);
            assert_eq!(saved.window_height, 900);
        }
        let saved = persist_window_size(&state, 1440, 900).unwrap();
        assert_eq!(saved.window_width, 1440);
        assert_eq!(saved.window_height, 900);
        let persisted = read_settings(&state.path).unwrap().unwrap();
        assert_eq!(persisted.window_width, 1440);
        assert_eq!(persisted.window_height, 900);
        drop(state);
        fs::remove_file(instance).unwrap();
        fs::remove_file(directory.join("compare-settings.json")).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn bios_scan_persists_and_a_failed_scan_keeps_the_previous_results() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("target")
            .join(format!("bios-cache-test-{}", Uuid::new_v4()));
        let folder = directory.join("BIOS");
        fs::create_dir_all(&folder).unwrap();
        let instance = directory.join("instance.lock");
        let state = State {
            data: Mutex::new(Settings::default()),
            path: directory.join("compare-settings.json"),
            mappings: Mutex::new(core::FolderMappings::default()),
            mappings_path: directory.join("folder-mappings.json"),
            _instance: fs::File::create(&instance).unwrap(),
            copying: Mutex::new(None),
            compare: Default::default(),
            card_write: Mutex::new(()),
            card_access: RwLock::new(()),
            artwork: Mutex::new(ArtworkRegistry::default()),
        };
        let first_file = folder.join("unknown.bin");
        fs::write(&first_file, b"synthetic BIOS fixture").unwrap();
        let first = scan_bios_folder(&state, Some(folder.clone())).unwrap();
        assert!(first.scanned_at_ms > 0);
        assert_eq!(first.inventory.files.len(), 1);
        assert!(scan_bios_folder(&state, Some(directory.join("missing"))).is_err());
        let saved = read_settings(&state.path).unwrap().unwrap();
        assert_eq!(saved.bios_folder.as_deref(), Some(folder.as_path()));
        assert_eq!(saved.bios_scan.unwrap().scanned_at_ms, first.scanned_at_ms);

        fs::remove_file(first_file).unwrap();
        let refreshed = scan_bios_folder(&state, None).unwrap();
        assert!(refreshed.inventory.files.is_empty());
        let saved = read_settings(&state.path)
            .unwrap()
            .unwrap()
            .bios_scan
            .unwrap();
        assert_eq!(saved.scanned_at_ms, refreshed.scanned_at_ms);
        assert!(saved.inventory.files.is_empty());

        fs::remove_file(&state.path).unwrap();
        drop(state);
        fs::remove_file(instance).unwrap();
        fs::remove_dir(folder).unwrap();
        fs::remove_dir(directory).unwrap();
    }

    #[test]
    fn archives_lists_and_rolls_back_when_settings_cannot_be_saved() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("target")
            .join(format!("list-archive-test-{}", Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let instance = directory.join("instance.lock");
        let profile = Profile {
            schema_version: 2,
            id: Uuid::new_v4().to_string(),
            name: "Weekend picks".into(),
            artwork_type: None,
            entries: vec![],
            items: vec![ListItem::from_library("gb/Game.gb").unwrap()],
        };
        let make_state = |path: PathBuf| State {
            mappings_path: path.with_file_name("folder-mappings.json"),
            path,
            data: Mutex::new(Settings {
                profiles: vec![profile.clone()],
                ..Settings::default()
            }),
            mappings: Mutex::new(core::FolderMappings::default()),
            _instance: fs::File::create(&instance).unwrap(),
            copying: Mutex::new(None),
            compare: Default::default(),
            card_write: Mutex::new(()),
            card_access: RwLock::new(()),
            artwork: Mutex::new(ArtworkRegistry::default()),
        };
        let invalid = directory.join("blocked-settings.json");
        fs::create_dir(&invalid).unwrap();
        let archives = directory.join("deleted_lists");
        let state = make_state(invalid.clone());
        assert!(state.delete_profile(&profile.id).is_err());
        assert_eq!(state.snapshot().unwrap().profiles.len(), 1);
        assert_eq!(fs::read_dir(&archives).unwrap().count(), 0);
        drop(state);
        fs::remove_dir(invalid).unwrap();

        let state = make_state(directory.join("compare-settings.json"));
        state.delete_profile(&profile.id).unwrap();
        assert!(state.snapshot().unwrap().profiles.is_empty());
        assert!(read_settings(&state.path)
            .unwrap()
            .unwrap()
            .profiles
            .is_empty());
        assert!(state.delete_profile(&profile.id).is_err());
        let [entry]: [_; 1] = fs::read_dir(&archives)
            .unwrap()
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let archive = entry.unwrap().path();
        let restored: Profile = serde_json::from_slice(&fs::read(&archive).unwrap()).unwrap();
        assert_eq!(restored.id, profile.id);
        assert_eq!(restored.name, profile.name);
        assert_eq!(restored.items, profile.items);
        fs::remove_file(archive).unwrap();
        fs::remove_dir(archives).unwrap();
        fs::remove_file(&state.path).unwrap();
        drop(state);
        fs::remove_file(instance).unwrap();
        fs::remove_dir(directory).unwrap();
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let directory = app.path().app_data_dir()?;
            fs::create_dir_all(&directory)?;
            managed::init_reference(&directory);
            let mut writer = fs::OpenOptions::new();
            writer.write(true).create(true).truncate(false);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                writer.share_mode(0);
            }
            let instance = writer.open(directory.join("compare-instance.lock"))?;
            let path=directory.join("managed-settings.json");
            let settings=read_settings(&path)?.unwrap_or_default();
            let window = app
                .get_webview_window("main")
                .ok_or_else(|| std::io::Error::other("Main window is unavailable."))?;
            window.set_size(tauri::LogicalSize::new(
                f64::from(settings.window_width),
                f64::from(settings.window_height),
            ))?;
            let mappings_path = directory.join("folder-mappings.json");
            let mappings = if mappings_path.exists() {
                let loaded: core::FolderMappings =
                    serde_json::from_slice(&fs::read(&mappings_path)?)?;
                core::validate_mappings(&loaded).map_err(std::io::Error::other)?;
                loaded
            } else {
                core::FolderMappings::default()
            };
            core::set_active_mappings(mappings.clone()).map_err(std::io::Error::other)?;
            #[cfg(windows)]
            app.manage(scrape::ScrapeState::default());
            app.manage(managed::Jobs::default());
            app.manage(State {
                data: Mutex::new(settings),
                path,
                mappings: Mutex::new(mappings),
                mappings_path,
                _instance: instance,
                copying: Mutex::new(None),
                compare: Default::default(),
                card_write: Mutex::new(()),
                card_access: RwLock::new(()),
                artwork: Mutex::new(ArtworkRegistry::default()),
            });
            saves_automation::start(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            dashboard,
            update_appearance,
            update_systems_sidebar_width,
            save_window_size,
            apply_window_size,
            reset_window_size,
            managed::preview_library_creation,
            managed::create_library,
            managed::activate_library,managed::library_status,managed::preview_library_import,managed::execute_library_import,managed::library_maintenance,
            managed::reference_status,managed::library_delete_preview,managed::delete_library,managed::cancel_library_job,
            scan_bios,
            list_drives,
            inspect_card,
            save_card_metadata,
            accept_card_identity,
            assign_new_card_id,
            eject_sd_card,
            resolve_sd_folder,
            cards::list_cards,
            cards::open_card_in_explorer,
            cards::set_card_default_list,
            cards::forget_card,
            gamers::list_gamers,
            gamers::create_gamer,
            gamers::update_gamer,
            gamers::archive_gamer,
            gamers::restore_gamer,
            gamers::preview_saves_reattach,
            gamers::reattach_saves,
            gamers::set_card_gamer,
            cards::detect_card_firmware,
            cards::cancel_firmware_scan,
            scan_folder_layout,
            save_folder_mapping,
            save_profile,
            delete_profile,
            system_options,

            catalogue,
            read_rom_artwork,
            library_display::update_library_display,
            library_display::reset_library_display,
            library_display::remember_library_system,
            #[cfg(windows)]
            artwork::library_artwork,
            #[cfg(windows)]
            artwork::art_catalogue,
            #[cfg(windows)]
            artwork::preview_art_import,
            #[cfg(windows)]
            artwork::import_artwork,
            #[cfg(windows)]
            artwork::preview_art_upload,
            artwork::firmware_artwork_defaults,
            #[cfg(windows)]
            scrape::scrape_artwork,
            #[cfg(windows)]
            scrape::cancel_scrape_artwork,
            #[cfg(windows)]
            scrape::update_scraper_settings,
            #[cfg(windows)]
            scrape::scraper_api_configured,
            #[cfg(windows)]
            scrape::scraper_account_status,
            scrape::open_screenscraper_registration,
            #[cfg(windows)]
            scrape::save_scraper_account,
            #[cfg(windows)]
            scrape::test_scraper_account,
            #[cfg(windows)]
            scrape::disconnect_scraper_account,
            compare::compare_endpoints,
            compare::cancel_compare,
            compare::scan_directory_layout,
            saves::discover_card_saves,
            saves::cancel_save_discovery,
            saves::preview_save_backup,
            saves::run_save_backup,
            saves::cancel_save_backup,
            saves::card_save_backups,
            saves_page::list_saves,
            saves_page::save_line,
            saves_page::save_session,
            saves_page::annotate_save_version,
            saves_page::associate_save,
            saves_page::export_save,
            saves_page::preview_save_removal,
            saves_page::remove_save_versions,
            saves_restore::preview_save_restore,
            saves_restore::run_save_restore,
            saves_restore::cancel_save_restore,
            saves_automation::save_automation_status,
            saves_automation::retry_auto_backup,
            saves_automation::retention_policy,
            saves_automation::set_retention_policy,
            saves_automation::preview_save_cleanup,
            saves_automation::run_save_cleanup,
            saves_automation::save_storage_report,
            saves_automation::verify_save_storage,
            saves_automation::cancel_save_maintenance,
            preview_copy_folders,
            copy_roms,
            preview_bios,
            cancel_copy,
            preview_removal,
            remove_unlisted
        ])
        .build(tauri::generate_context!())
        .expect("Could not start ROMnomicon")
        .run(|_, event| {
            if let tauri::RunEvent::Exit = event {
                saves_automation::stop();
            }
        });
}
