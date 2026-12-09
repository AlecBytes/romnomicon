//! SD Cards page: the local card registry, connected/offline card views,
//! storage observations, default ROM list and gamer assignments (see
//! `gamers`), and Explorer access.
//!
//! Portable details stay in `.romnomicon/card.json` (see `core::cards`). This
//! module only keeps local, machine-specific state in `Settings.cards`, keyed
//! by `cardId`. A registry record never authorizes a write: every card write
//! still revalidates the live volume identity.
use super::*;
use rom_curator_core::managed::ListState;
use std::collections::BTreeSet;

/// Deserializes a stored card snapshot, discarding it instead of failing the
/// whole settings file when it no longer matches the current record schema.
pub(crate) fn lenient_snapshot<'de, D>(deserializer: D) -> Result<Option<core::CardRecord>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| serde_json::from_value(value).ok()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CardStatus {
    /// Mounted, registered on this PC, and the volume identity matches.
    Connected,
    /// Registered on this PC but not currently mounted.
    Disconnected,
    /// Mounted without a local registry record (with or without a marker).
    Unregistered,
    /// The same card ID is mounted more than once.
    Duplicate,
    /// The card ID is registered to a different Windows volume identity.
    IdentityChanged,
    /// The marker is invalid or uses an unsupported schema version.
    InvalidMarker,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum RomRootState {
    /// No ROM root configured (system-only card or automatic detection).
    None,
    Ok,
    Missing,
    /// Not checked (offline card or no valid marker).
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum DefaultListState {
    Ok,
    Missing,
    Archived,
    /// The active library could not be read; the assignment is kept as-is.
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DefaultList {
    id: String,
    name: Option<String>,
    state: DefaultListState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Storage {
    total: u64,
    available: Option<u64>,
    /// False when the values are last-known observations of an offline card.
    live: bool,
}

/// A mounted volume plus the live observations the SD Cards page needs.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LiveDrive {
    #[serde(flatten)]
    view: DriveView,
    /// Volume icon from the card's `autorun.inf`, as a `data:` URL (display only).
    icon: Option<String>,
    #[serde(skip)]
    space: Option<(u64, u64)>,
    #[serde(skip)]
    rom_root_state: RomRootState,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CardView {
    /// Stable row key: the card ID, or the volume identity for cards without one.
    key: String,
    card_id: Option<String>,
    status: CardStatus,
    drive: Option<LiveDrive>,
    /// Live portable details when mounted, otherwise the last verified snapshot.
    record: Option<core::CardRecord>,
    registered: bool,
    registered_at: Option<String>,
    last_seen_at: Option<String>,
    last_root: Option<PathBuf>,
    storage: Option<Storage>,
    rom_root_state: RomRootState,
    default_list: Option<DefaultList>,
    /// The active library's gamer assignment, if any.
    gamer: Option<gamers::CardGamerView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CardsOverview {
    cards: Vec<CardView>,
    /// Active managed library ID, when a library is configured.
    library_id: Option<String>,
    /// Why the active library's lists could not be read, if they could not.
    library_error: Option<String>,
}

/// The active library's ID and its list states, or the reason they are unavailable.
pub(crate) struct LibraryLists {
    id: String,
    states: Result<BTreeMap<String, ListState>, String>,
}

fn default_list(binding: &CardBinding, library: Option<&LibraryLists>) -> Option<DefaultList> {
    let library = library?;
    let id = binding.default_lists.get(&library.id)?.clone();
    let (name, state) = match &library.states {
        Err(_) => (None, DefaultListState::Unavailable),
        Ok(states) => match states.get(&id) {
            None => (None, DefaultListState::Missing),
            Some(list) if list.archived => (Some(list.name.clone()), DefaultListState::Archived),
            Some(list) => (Some(list.name.clone()), DefaultListState::Ok),
        },
    };
    Some(DefaultList { id, name, state })
}

/// Merges mounted volumes with the local registry. Pure, so it is unit-tested.
pub(crate) fn merge_cards(
    drives: Vec<LiveDrive>,
    registry: &BTreeMap<String, CardBinding>,
    library: Option<&LibraryLists>,
    gamers: Option<&gamers::LibraryGamers>,
) -> Vec<CardView> {
    let mut mounted_ids = BTreeSet::new();
    let mut views = Vec::new();
    for drive in drives {
        let record = drive.view.metadata.record.clone();
        let card_id = record.as_ref().map(|record| record.card_id.clone());
        let binding = card_id.as_ref().and_then(|id| registry.get(id));
        if let Some(id) = &card_id {
            mounted_ids.insert(id.clone());
        }
        let status = match drive.view.metadata.status {
            core::CardStatus::Invalid | core::CardStatus::Unsupported => CardStatus::InvalidMarker,
            core::CardStatus::Missing => CardStatus::Unregistered,
            core::CardStatus::Valid if drive.view.duplicate_id => CardStatus::Duplicate,
            core::CardStatus::Valid if drive.view.identity_changed => CardStatus::IdentityChanged,
            core::CardStatus::Valid if binding.is_some() => CardStatus::Connected,
            core::CardStatus::Valid => CardStatus::Unregistered,
        };
        views.push(CardView {
            key: card_id
                .clone()
                .filter(|_| status != CardStatus::Duplicate)
                .unwrap_or_else(|| format!("volume:{}", drive.view.identity)),
            registered: binding.is_some(),
            registered_at: binding.and_then(|b| b.registered_at.clone()),
            last_seen_at: binding.and_then(|b| b.last_seen_at.clone()),
            last_root: Some(drive.view.root.clone()),
            storage: drive
                .space
                .map(|(total, available)| Storage { total, available: Some(available), live: true })
                .or_else(|| {
                    drive.view.capacity.map(|total| Storage { total, available: None, live: true })
                }),
            rom_root_state: drive.rom_root_state,
            default_list: binding.and_then(|b| default_list(b, library)),
            gamer: binding.and_then(|b| gamers::card_gamer(b, status, gamers)),
            card_id,
            status,
            record,
            drive: Some(drive),
        });
    }
    let mut offline = registry
        .iter()
        .filter(|(id, _)| !mounted_ids.contains(*id))
        .map(|(id, binding)| CardView {
            key: id.clone(),
            card_id: Some(id.clone()),
            status: CardStatus::Disconnected,
            drive: None,
            record: binding.snapshot.clone(),
            registered: true,
            registered_at: binding.registered_at.clone(),
            last_seen_at: binding.last_seen_at.clone(),
            last_root: Some(binding.last_root.clone()).filter(|root| !root.as_os_str().is_empty()),
            storage: binding.last_capacity.map(|total| Storage {
                total,
                available: binding.last_available,
                live: false,
            }),
            rom_root_state: RomRootState::Unknown,
            default_list: default_list(binding, library),
            gamer: gamers::card_gamer(binding, CardStatus::Disconnected, gamers),
        })
        .collect::<Vec<_>>();
    offline.sort_by_cached_key(|view| {
        (
            view.record
                .as_ref()
                .map(|record| record.name.to_lowercase())
                .unwrap_or_default(),
            view.key.clone(),
        )
    });
    views.extend(offline);
    views
}

/// Records last-known observations for connected, registered cards. Touches only
/// local settings; never the card or its `lastSyncedAt`. Returns whether
/// anything other than the last-seen time changed.
pub(crate) fn observe(settings: &mut Settings, views: &[CardView], now: &str) -> bool {
    let mut changed = false;
    for view in views.iter().filter(|view| view.status == CardStatus::Connected) {
        let (Some(id), Some(drive)) = (&view.card_id, &view.drive) else {
            continue;
        };
        let Some(binding) = settings.cards.get_mut(id) else {
            continue;
        };
        if binding.volume_identity != drive.view.identity {
            continue;
        }
        let before = binding.clone();
        binding.last_root.clone_from(&drive.view.root);
        binding.last_label.clone_from(&drive.view.label);
        if let Some((total, available)) = drive.space {
            binding.last_capacity = Some(total);
            binding.last_available = Some(available);
        } else if drive.view.capacity.is_some() {
            binding.last_capacity = drive.view.capacity;
        }
        if view.record.is_some() {
            binding.snapshot.clone_from(&view.record);
        }
        changed |= *binding != before;
        binding.last_seen_at = Some(now.to_owned());
    }
    changed
}

/// Whether observing `views` now changes a stored card fact, or moves a connected
/// card's last-seen time into a new ten-minute window. Refreshes run every few
/// seconds, so only these observations are worth rewriting the settings file.
pub(crate) fn observation_due(settings: &Settings, views: &[CardView], now: &str) -> bool {
    let mut observed = settings.clone();
    if observe(&mut observed, views, now) {
        return true;
    }
    // ISO times share a ten-minute window when they agree up to "YYYY-MM-DDTHH:M".
    fn window(time: Option<&String>) -> Option<&str> {
        time.and_then(|time| time.get(..15))
    }
    observed.cards.iter().any(|(id, binding)| {
        let before = settings.cards.get(id).and_then(|before| before.last_seen_at.as_ref());
        window(before) != window(binding.last_seen_at.as_ref())
    })
}

fn rom_root_state(root: &Path, file: &core::CardFile) -> RomRootState {
    let Some(record) = file.record.as_ref() else {
        return RomRootState::Unknown;
    };
    if record.rom_root.is_empty() {
        return RomRootState::None;
    }
    let Ok(relative) = core::relative(&record.rom_root) else {
        return RomRootState::Missing;
    };
    // Check each component so a link anywhere in the path is reported as missing.
    let mut path = root.to_path_buf();
    for part in relative.components() {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() && !native::is_link(&meta) => {}
            _ => return RomRootState::Missing,
        }
    }
    RomRootState::Ok
}

fn library_lists(settings: &Settings) -> Option<LibraryLists> {
    let id = settings.managed.as_ref()?.id.clone();
    let states = managed::active(settings).and_then(|lib| lib.list_states());
    Some(LibraryLists { id, states })
}

#[tauri::command]
pub(crate) async fn list_cards(app: AppHandle) -> Outcome<CardsOverview> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let drives = drive_views(&state)?
            .into_iter()
            .map(|view| LiveDrive {
                space: native::volume_space(&view.root),
                icon: core::drive_icon::autorun_icon(&view.root),
                rom_root_state: rom_root_state(&view.root, &view.metadata),
                view,
            })
            .collect::<Vec<_>>();
        let settings = state.snapshot()?;
        let library = library_lists(&settings);
        let library_gamers = gamers::library_gamers(&settings);
        let cards = merge_cards(drives, &settings.cards, library.as_ref(), library_gamers.as_ref());
        let now = core::cards::now_utc();
        if observation_due(&settings, &cards, &now) {
            // An observation failure must not hide the cards; the next refresh retries.
            let _ = state.update(|settings| {
                observe(settings, &cards, &now);
                Ok(())
            });
        }
        Ok(CardsOverview {
            cards,
            library_error: library.as_ref().and_then(|l| l.states.as_ref().err().cloned()),
            library_id: library.map(|l| l.id),
        })
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub(crate) async fn open_card_in_explorer(
    app: AppHandle,
    root: PathBuf,
    identity: String,
) -> Outcome<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        if native::sd_identity(&root)? != identity {
            return Err("The selected SD card changed. Refresh the card list.".into());
        }
        let meta = fs::symlink_metadata(&root).map_err(describe)?;
        if !meta.is_dir() {
            return Err("The SD card volume is unavailable.".into());
        }
        open_folder(&root)
    })
    .await
    .map_err(describe)?
}

#[cfg(windows)]
fn open_folder(path: &Path) -> Outcome<()> {
    if crate::shell::open(path.as_os_str()) {
        Ok(())
    } else {
        Err("Could not open the SD card in File Explorer.".into())
    }
}

#[cfg(not(windows))]
fn open_folder(_: &Path) -> Outcome<()> {
    Err("Opening the SD card in a file manager is only supported on Windows.".into())
}

/// Stores or clears a card's default list for one library. Never substitutes
/// another list when the requested one is missing or archived.
pub(crate) fn assign_default_list(
    settings: &mut Settings,
    card_id: &str,
    library_id: &str,
    list_id: Option<&str>,
    states: &BTreeMap<String, ListState>,
) -> Outcome<()> {
    let binding = settings
        .cards
        .get_mut(card_id)
        .ok_or("Register this card before assigning a default ROM list.")?;
    match list_id {
        None => {
            binding.default_lists.remove(library_id);
        }
        Some(id) => {
            match states.get(id) {
                None => return Err("That ROM list no longer exists. Choose another list.".into()),
                Some(list) if list.archived => {
                    return Err("That ROM list was deleted. Choose another list.".into())
                }
                Some(_) => {}
            }
            binding
                .default_lists
                .insert(library_id.to_owned(), id.to_owned());
        }
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn set_card_default_list(
    app: AppHandle,
    card_id: String,
    list_id: Option<String>,
) -> Outcome<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let lib = managed::active(&state.snapshot()?)?;
        let states = lib.list_states()?;
        let library_id = lib.binding.id.clone();
        drop(lib);
        state.update(|settings| {
            assign_default_list(settings, &card_id, &library_id, list_id.as_deref(), &states)
        })
    })
    .await
    .map_err(describe)?
}

/// Removes only the local registry record. ROMs, the portable marker and device
/// profiles are kept; the card can be registered again when it is reconnected.
pub(crate) fn forget(settings: &mut Settings, card_id: &str) -> Outcome<()> {
    settings
        .cards
        .remove(card_id)
        .map(|_| ())
        .ok_or_else(|| "This card is not registered on this PC.".into())
}

#[tauri::command]
pub(crate) async fn forget_card(app: AppHandle, card_id: String) -> Outcome<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _write = state
            .card_write
            .try_lock()
            .map_err(|_| "Another card operation is active.")?;
        state.update(|settings| forget(settings, &card_id))
    })
    .await
    .map_err(describe)?
}

/// The firmware scan in progress, if any, with its cancellation flag.
static SCAN: JobSlot = JobSlot::new("Card scan state unavailable.", "A card scan is already running.");

/// Firmware scans are a registration aid. A card can be scanned while it has no
/// ROMnomicon details, or has valid details but is not registered on this PC (for
/// example after Forget). A card registered here is never rescanned.
pub(crate) fn check_scan_allowed(file: &core::CardFile, registry: &BTreeMap<String, CardBinding>) -> Outcome<()> {
    let allowed = match (file.status, &file.record) {
        (core::CardStatus::Missing, _) => true,
        (core::CardStatus::Valid, Some(record)) => !registry.contains_key(&record.card_id),
        _ => false,
    };
    if !allowed {
        return Err("Card scans are only available while registering a card that is not registered on this PC.".into());
    }
    Ok(())
}

/// Read-only firmware detection for a card being registered. Nothing is written;
/// the result only prefills the registration form for the owner to confirm.
#[tauri::command]
pub(crate) async fn detect_card_firmware(
    app: AppHandle,
    root: PathBuf,
    identity: String,
    job_id: u32,
) -> Outcome<core::firmware::Detection> {
    let job = SCAN.start(job_id)?;
    let cancelled = job.cancelled();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        if native::sd_identity(&root)? != identity {
            return Err("The selected SD card changed. Refresh the card list.".into());
        }
        check_scan_allowed(&core::cards::inspect(&root), &state.snapshot()?.cards)?;
        let label = native::mounted_drive(&root)?.label;
        let check = || {
            if cancelled.load(Ordering::Relaxed) {
                return Err("Card scan cancelled.".into());
            }
            check_card(&root, &identity)
        };
        let detection = core::firmware::detect(&root, &label, &check)?;
        check()?;
        Ok(detection)
    })
    .await;
    outcome.map_err(describe)?
}

#[tauri::command]
pub(crate) fn cancel_firmware_scan(job_id: u32) -> Outcome<bool> {
    SCAN.cancel(&job_id)
}

#[tauri::command]
pub(crate) async fn list_drives(app: AppHandle) -> Outcome<Vec<DriveView>> {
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
pub(crate) struct DriveView {
    pub(crate) root: PathBuf,
    pub(crate) label: String,
    /// Name shown by the OS file manager (display only; falls back to the volume label).
    pub(crate) name: String,
    /// Total volume size in bytes, when Windows reports it (display only).
    pub(crate) capacity: Option<u64>,
    pub(crate) identity: String,
    pub(crate) metadata: core::CardFile,
    pub(crate) duplicate_id: bool,
    pub(crate) identity_changed: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CardSaveResponse {
    pub(crate) file: core::CardFile,
    pub(crate) warning: Option<String>,
}

pub(crate) fn card_save_response(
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

pub(crate) fn bind_after_card_save(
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

pub(crate) fn drive_views(state: &State) -> Outcome<Vec<DriveView>> {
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
pub(crate) async fn eject_sd_card(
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

pub(crate) fn checked_sd_folder(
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

pub(crate) fn duplicate_card_id(root: &Path, card_id: &str) -> bool {
    native::mounted_drives()
        .into_iter()
        .filter(|drive| drive.root != root)
        .filter_map(|drive| core::cards::inspect(&drive.root).record)
        .any(|record| record.card_id == card_id)
}

impl State {
    pub(crate) fn check_metadata_write(&self, root: &Path, identity: &str) -> Outcome<()> {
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

    pub(crate) fn bind_card(&self, record: &core::CardRecord, drive: &native::MountedDrive) -> Outcome<()> {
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

pub(crate) fn prepare_device_assignment(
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
pub(crate) async fn inspect_card(app: AppHandle, root: PathBuf, identity: String) -> Outcome<core::CardFile> {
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
pub(crate) async fn save_card_metadata(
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
pub(crate) async fn accept_card_identity(app: AppHandle, root: PathBuf, identity: String) -> Outcome<()> {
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
pub(crate) async fn assign_new_card_id(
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
pub(crate) async fn resolve_sd_folder(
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

pub(crate) fn check_card(root: &Path, identity: &str) -> Outcome<()> {
    if native::mounted_drive(root)?.identity != identity {
        return Err("The selected SD card changed. Refresh the drive list.".into());
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod command_tests {
    use super::*;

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
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID_A: &str = "cc321f17-b8d6-4815-abd6-6f767c35ec83";
    const ID_B: &str = "1b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b";
    const LIBRARY: &str = "6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111";

    fn record(id: &str, name: &str) -> core::CardRecord {
        let mut record = core::CardRecord::new(name.into());
        record.card_id = id.into();
        record
    }

    fn file(status: core::CardStatus, record: Option<core::CardRecord>) -> core::CardFile {
        core::CardFile { status, record, revision: None, error: None }
    }

    fn drive(letter: &str, identity: &str, metadata: core::CardFile) -> LiveDrive {
        LiveDrive {
            view: DriveView {
                root: PathBuf::from(format!("{letter}:\\")),
                label: "CARD".into(),
                name: "CARD".into(),
                capacity: Some(64_000_000_000),
                identity: identity.into(),
                metadata,
                duplicate_id: false,
                identity_changed: false,
            },
            icon: None,
            space: Some((64_000_000_000, 10_000_000_000)),
            rom_root_state: RomRootState::None,
        }
    }

    fn binding(identity: &str) -> CardBinding {
        CardBinding {
            volume_identity: identity.into(),
            last_root: "E:\\".into(),
            last_label: "CARD".into(),
            ..CardBinding::default()
        }
    }

    fn lists() -> BTreeMap<String, ListState> {
        BTreeMap::from([
            ("keep".to_owned(), ListState { name: "Keep".into(), archived: false }),
            ("old".to_owned(), ListState { name: "Old".into(), archived: true }),
        ])
    }

    #[test]
    fn old_settings_without_registry_fields_load_and_round_trip() {
        let json = format!(
            r#"{{"cards":{{"{ID_A}":{{"volumeIdentity":"vol-a","lastRoot":"E:\\","lastLabel":"CARD"}}}}}}"#
        );
        let settings: Settings = serde_json::from_str(&json).unwrap();
        let card = &settings.cards[ID_A];
        assert_eq!(card.volume_identity, "vol-a");
        assert!(card.snapshot.is_none() && card.default_lists.is_empty());
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(
            saved["cards"][ID_A],
            serde_json::json!({"volumeIdentity":"vol-a","lastRoot":"E:\\","lastLabel":"CARD"})
        );
    }

    #[test]
    fn an_unreadable_snapshot_is_dropped_instead_of_failing_settings() {
        let json = format!(
            r#"{{"cards":{{"{ID_A}":{{"volumeIdentity":"v","lastRoot":"E:\\","lastLabel":"","snapshot":{{"schemaVersion":3}},"defaultLists":{{"{LIBRARY}":"keep"}}}}}}}}"#
        );
        let settings: Settings = serde_json::from_str(&json).unwrap();
        assert!(settings.cards[ID_A].snapshot.is_none());
        assert_eq!(settings.cards[ID_A].default_lists[LIBRARY], "keep");
    }

    #[test]
    fn merge_reports_every_card_status() {
        let mut duplicate_one = drive("F", "vol-f", file(core::CardStatus::Valid, Some(record(ID_B, "Dup"))));
        duplicate_one.view.duplicate_id = true;
        let mut duplicate_two = duplicate_one.clone();
        duplicate_two.view.root = "G:\\".into();
        duplicate_two.view.identity = "vol-g".into();
        let mut changed = drive("H", "vol-new", file(core::CardStatus::Valid, Some(record("changed", "Moved"))));
        changed.view.identity_changed = true;
        let drives = vec![
            drive("E", "vol-a", file(core::CardStatus::Valid, Some(record(ID_A, "Main")))),
            duplicate_one,
            duplicate_two,
            changed,
            drive("I", "vol-i", file(core::CardStatus::Missing, None)),
            drive("J", "vol-j", file(core::CardStatus::Invalid, None)),
            drive("K", "vol-k", file(core::CardStatus::Valid, Some(record("foreign", "Other PC")))),
        ];
        let mut offline = binding("vol-z");
        offline.snapshot = Some(record("offline", "Spare"));
        offline.last_capacity = Some(32);
        offline.last_available = Some(8);
        let registry = BTreeMap::from([
            (ID_A.to_owned(), binding("vol-a")),
            (ID_B.to_owned(), binding("vol-f")),
            ("changed".to_owned(), binding("vol-old")),
            ("offline".to_owned(), offline),
        ]);
        let views = merge_cards(drives, &registry, None, None);
        let statuses = views.iter().map(|v| v.status).collect::<Vec<_>>();
        assert_eq!(
            statuses,
            [
                CardStatus::Connected,
                CardStatus::Duplicate,
                CardStatus::Duplicate,
                CardStatus::IdentityChanged,
                CardStatus::Unregistered,
                CardStatus::InvalidMarker,
                CardStatus::Unregistered,
                CardStatus::Disconnected,
            ]
        );
        // Duplicate rows stay distinct; the mounted duplicate is not also listed offline.
        assert_ne!(views[1].key, views[2].key);
        assert_eq!(views.iter().filter(|v| v.card_id.as_deref() == Some(ID_B)).count(), 2);
        assert!(!views[6].registered);
        let spare = &views[7];
        assert_eq!(spare.record.as_ref().unwrap().name, "Spare");
        assert_eq!(spare.storage, Some(Storage { total: 32, available: Some(8), live: false }));
        assert!(views[0].storage.as_ref().unwrap().live);
    }

    #[test]
    fn default_lists_report_ok_missing_archived_and_unavailable() {
        let mut card = binding("vol-a");
        let library = |states| LibraryLists { id: LIBRARY.into(), states };
        for (list, states, expected) in [
            ("keep", Ok(lists()), DefaultListState::Ok),
            ("gone", Ok(lists()), DefaultListState::Missing),
            ("old", Ok(lists()), DefaultListState::Archived),
            ("keep", Err("busy".to_owned()), DefaultListState::Unavailable),
        ] {
            card.default_lists = BTreeMap::from([(LIBRARY.to_owned(), list.to_owned())]);
            let result = default_list(&card, Some(&library(states))).unwrap();
            assert_eq!((result.id.as_str(), result.state), (list, expected));
        }
        // Another library's assignment is not shown for the active library.
        let other = LibraryLists { id: "other".into(), states: Ok(lists()) };
        assert!(default_list(&card, Some(&other)).is_none());
        assert!(default_list(&card, None).is_none());
    }

    #[test]
    fn assigning_a_default_list_validates_without_substitution() {
        let mut settings = Settings::default();
        assert!(assign_default_list(&mut settings, ID_A, LIBRARY, Some("keep"), &lists()).is_err());
        settings.cards.insert(ID_A.into(), binding("vol-a"));
        assign_default_list(&mut settings, ID_A, LIBRARY, Some("keep"), &lists()).unwrap();
        assert!(assign_default_list(&mut settings, ID_A, LIBRARY, Some("old"), &lists()).is_err());
        assert!(assign_default_list(&mut settings, ID_A, LIBRARY, Some("gone"), &lists()).is_err());
        assert_eq!(settings.cards[ID_A].default_lists[LIBRARY], "keep");
        assign_default_list(&mut settings, ID_A, LIBRARY, None, &lists()).unwrap();
        assert!(settings.cards[ID_A].default_lists.is_empty());
    }

    #[test]
    fn forgetting_removes_only_the_registry_record() {
        let mut settings = Settings::default();
        settings.cards.insert(ID_A.into(), binding("vol-a"));
        settings.devices.insert(
            "device".into(),
            DeviceProfile { name: "Handheld".into(), variant: String::new() },
        );
        forget(&mut settings, ID_A).unwrap();
        assert!(settings.cards.is_empty());
        assert_eq!(settings.devices.len(), 1);
        assert!(forget(&mut settings, ID_A).is_err());
    }

    #[test]
    fn observing_updates_only_matching_connected_cards() {
        let mut settings = Settings::default();
        let mut registered = binding("vol-a");
        registered.registered_at = Some("2026-11-01T00:00:00Z".into());
        settings.cards.insert(ID_A.into(), registered);
        settings.cards.insert("changed".into(), binding("vol-old"));
        let mut moved = drive("H", "vol-new", file(core::CardStatus::Valid, Some(record("changed", "Moved"))));
        moved.view.identity_changed = true;
        let main = drive("F", "vol-a", file(core::CardStatus::Valid, Some(record(ID_A, "Main"))));
        let views = merge_cards(vec![main, moved], &settings.cards.clone(), None, None);
        assert!(observe(&mut settings, &views, "2026-11-30T12:00:00Z"));
        let card = &settings.cards[ID_A];
        assert_eq!(card.last_root, PathBuf::from("F:\\"));
        assert_eq!((card.last_capacity, card.last_available), (Some(64_000_000_000), Some(10_000_000_000)));
        assert_eq!(card.snapshot.as_ref().unwrap().name, "Main");
        assert_eq!(card.last_seen_at.as_deref(), Some("2026-11-30T12:00:00Z"));
        assert_eq!(card.registered_at.as_deref(), Some("2026-11-01T00:00:00Z"));
        assert_eq!(settings.cards["changed"], binding("vol-old"));
        // A repeat observation only refreshes the last-seen time.
        assert!(!observe(&mut settings, &views, "2026-11-30T12:05:00Z"));
    }

    #[test]
    fn repeat_observations_are_saved_once_per_ten_minutes() {
        let mut settings = Settings::default();
        settings.cards.insert(ID_A.into(), binding("vol-a"));
        let main = drive("F", "vol-a", file(core::CardStatus::Valid, Some(record(ID_A, "Main"))));
        let views = merge_cards(vec![main], &settings.cards.clone(), None, None);
        assert!(observation_due(&settings, &views, "2026-11-30T12:00:00Z"));
        observe(&mut settings, &views, "2026-11-30T12:00:00Z");
        assert!(!observation_due(&settings, &views, "2026-11-30T12:05:00Z"));
        assert!(observation_due(&settings, &views, "2026-11-30T12:10:00Z"));
    }

    #[cfg(windows)]
    #[test]
    fn binding_keeps_registration_time_and_default_lists() {
        let root = std::env::current_dir().unwrap().join("..").join("target").join(format!("cards-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let state = State::for_test(root.join("managed-settings.json"), Settings::default());
        let mut existing = binding("vol-old");
        existing.registered_at = Some("2026-11-01T00:00:00Z".into());
        existing.default_lists.insert(LIBRARY.into(), "keep".into());
        let assignment = gamers::CardAssignment {
            gamer_id: Some(ID_B.into()),
            auto_backup: true,
            confirmed_identity: Some("vol-old".into()),
            ..gamers::CardAssignment::default()
        };
        existing.gamers.insert(LIBRARY.into(), assignment.clone());
        state.update(|s| { s.cards.insert(ID_A.into(), existing); Ok(()) }).unwrap();
        let mounted = native::MountedDrive {
            root: "F:\\".into(),
            label: "NEW".into(),
            identity: "vol-new".into(),
            filesystem: String::new(),
        };
        state.bind_card(&record(ID_A, "Main"), &mounted).unwrap();
        let saved = read_settings(&state.path).unwrap().unwrap();
        let card = &saved.cards[ID_A];
        assert_eq!((card.volume_identity.as_str(), card.last_label.as_str()), ("vol-new", "NEW"));
        assert_eq!(card.registered_at.as_deref(), Some("2026-11-01T00:00:00Z"));
        assert_eq!(card.default_lists[LIBRARY], "keep");
        // The gamer assignment is kept, but automatic backups need reconfirming for the new identity.
        assert_eq!(card.gamers[LIBRARY], assignment);
        assert!(!card.gamers[LIBRARY].auto_backup_confirmed(&card.volume_identity));
        assert_eq!(card.snapshot.as_ref().unwrap().name, "Main");
        assert!(card.last_seen_at.is_some());
        state.bind_card(&record(ID_B, "Fresh"), &mounted).unwrap();
        assert!(state.snapshot().unwrap().cards[ID_B].registered_at.is_some());
        drop(state);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn scans_are_only_allowed_while_registering() {
        let registry = BTreeMap::from([(ID_A.to_owned(), binding("vol-a"))]);
        let valid = |id| file(core::CardStatus::Valid, Some(record(id, "Card")));
        assert!(check_scan_allowed(&file(core::CardStatus::Missing, None), &registry).is_ok());
        // A forgotten card, or one registered on another PC, can be registered again with a scan.
        assert!(check_scan_allowed(&valid(ID_B), &registry).is_ok());
        assert!(check_scan_allowed(&valid(ID_A), &registry).is_err(), "registered cards are never rescanned");
        for status in [core::CardStatus::Invalid, core::CardStatus::Unsupported] {
            assert!(check_scan_allowed(&file(status, None), &registry).is_err(), "{status:?}");
        }
    }

    #[test]
    fn rom_root_state_checks_the_configured_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut card = record(ID_A, "Main");
        assert_eq!(rom_root_state(dir.path(), &file(core::CardStatus::Missing, None)), RomRootState::Unknown);
        assert_eq!(rom_root_state(dir.path(), &file(core::CardStatus::Valid, Some(card.clone()))), RomRootState::None);
        card.rom_root = "Roms/Games".into();
        let valid = file(core::CardStatus::Valid, Some(card));
        assert_eq!(rom_root_state(dir.path(), &valid), RomRootState::Missing);
        fs::create_dir_all(dir.path().join("Roms/Games")).unwrap();
        assert_eq!(rom_root_state(dir.path(), &valid), RomRootState::Ok);
    }
}
