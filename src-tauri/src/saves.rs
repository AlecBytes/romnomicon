//! Save discovery and manual save backups on a registered SD card (see
//! `core::saves` and `core::saves::backup`).
//!
//! The frontend names a registered card by its `cardId`; the backend finds the
//! mounted volume with the registry's accepted identity, checks that its
//! portable record still carries that ID, and uses the record's owner-confirmed
//! firmware, version, slot and ROM folder. Paths in a request are card-relative
//! and only read. Nothing here writes to the card, not even its last-sync time;
//! backups write only to the active library's Saves store.
use super::*;
use rom_curator_core::gamers as store;
use rom_curator_core::saves::backup::{
    self, BackupRequest, GamerSource, History, Progress as BackupProgress, Session, SessionSummary, SourceCard,
};
use rom_curator_core::saves::{discover, CardLayout, Discovery, DiscoveryRequest};

/// The save discovery in progress, if any, with its cancellation flag.
static DISCOVERY: Mutex<Option<ActiveCopy>> = Mutex::new(None);

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CardSaveDiscovery {
    card_id: String,
    card_name: String,
    volume_identity: String,
    root: PathBuf,
    discovery: Discovery,
}

/// The mounted root, volume identity and portable record of a registered card.
pub(crate) fn registered_card(
    registry: &BTreeMap<String, CardBinding>,
    card_id: &str,
    drives: &[native::MountedDrive],
    inspect: impl Fn(&Path) -> core::CardFile,
) -> Outcome<(PathBuf, String, core::CardRecord)> {
    let binding = registry
        .get(card_id)
        .ok_or("Register this card on this PC before looking for its saves.")?;
    let drive = drives
        .iter()
        .find(|drive| drive.identity == binding.volume_identity)
        .ok_or("This card is not connected. Insert it and refresh the card list.")?;
    let file = inspect(&drive.root);
    match (file.status, file.record) {
        (core::CardStatus::Valid, Some(record)) if record.card_id == card_id => {
            Ok((drive.root.clone(), drive.identity.clone(), record))
        }
        (core::CardStatus::Valid, Some(_)) => {
            Err("The connected card's details changed. Refresh the card list.".into())
        }
        _ => Err("This card's ROMnomicon details are missing or unreadable, so its saves cannot be read.".into()),
    }
}

pub(crate) fn card_layout(record: &core::CardRecord) -> CardLayout {
    CardLayout {
        firmware: record.firmware,
        firmware_version: record.firmware_version.clone(),
        device: record.device.as_ref().map(|device| device.name.clone()),
        slot: Some(record.slot),
        rom_root: Some(record.rom_root.clone()).filter(|root| !root.is_empty()),
    }
}

#[tauri::command]
pub(crate) async fn discover_card_saves(
    app: AppHandle,
    card_id: String,
    request: DiscoveryRequest,
    job_id: u32,
) -> Outcome<CardSaveDiscovery> {
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut active = DISCOVERY.lock().map_err(|_| "Save discovery is unavailable.")?;
        if active.is_some() {
            return Err("Save discovery is already running.".into());
        }
        *active = Some(ActiveCopy { id: job_id, cancelled: cancelled.clone() });
    }
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let (root, identity, record) =
            registered_card(&settings.cards, &card_id, &native::mounted_drives(), core::cards::inspect)?;
        let reference = request.verify_roms.then(managed::open_reference).and_then(Result::ok);
        let check = || {
            if cancelled.load(Ordering::Relaxed) {
                return Err("Save discovery cancelled.".into());
            }
            check_card(&root, &identity)
        };
        let discovery = discover(&root, &card_layout(&record), &request, reference.as_ref(), &check)?;
        check()?;
        Ok(CardSaveDiscovery {
            card_id,
            card_name: record.name,
            volume_identity: identity,
            root,
            discovery,
        })
    })
    .await;
    *DISCOVERY.lock().map_err(|_| "Save discovery is unavailable.")? = None;
    outcome.map_err(describe)?
}

#[tauri::command]
pub(crate) fn cancel_save_discovery(job_id: u32) -> Outcome<bool> {
    let active = DISCOVERY.lock().map_err(|_| "Save discovery is unavailable.")?;
    let Some(job) = active.as_ref().filter(|job| job.id == job_id) else {
        return Ok(false);
    };
    job.cancelled.store(true, Ordering::Relaxed);
    Ok(true)
}

// ----- Manual save backups (see `core::saves::backup`) -----
//
// A backup is reviewed first: `preview_save_backup` resolves the gamer, runs a
// fresh discovery and keeps the result as a backend-owned plan. The frontend
// then confirms the plan ID, the gamer and the files; `run_save_backup` checks
// that the library, card, volume identity and record still match the plan
// before reading anything. The card is never written.

/// The save backup or backup review in progress, if any.
static BACKUP: Mutex<Option<ActiveCopy>> = Mutex::new(None);
/// The latest reviewed backup. A run consumes it.
static BACKUP_PLAN: Mutex<Option<BackupPlan>> = Mutex::new(None);

#[derive(Debug)]
struct BackupPlan {
    id: String,
    card_id: String,
    volume_identity: String,
    root: PathBuf,
    library_id: String,
    gamer_id: String,
    gamer_source: GamerSource,
    card: SourceCard,
    discovery: Discovery,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupGamer {
    id: String,
    name: String,
    color: Option<String>,
    avatar: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SaveBackupPreview {
    plan_id: String,
    card_id: String,
    card_name: String,
    gamer: BackupGamer,
    gamer_source: GamerSource,
    discovery: Discovery,
    /// Free space on the library drive, when Windows reports it.
    available_bytes: Option<u64>,
    /// This gamer's latest committed session from this card.
    last_session: Option<SessionSummary>,
}

/// The gamer a backup belongs to: the card's default gamer, or an explicit
/// one-time choice that leaves the assignment unchanged. Shared and unassigned
/// cards always need a choice; archived or unknown gamers are refused.
pub(crate) fn resolve_gamer(
    binding: &CardBinding,
    library_id: &str,
    requested: Option<&str>,
    gamers: &BTreeMap<String, store::Gamer>,
) -> Outcome<(store::Gamer, GamerSource)> {
    let assignment = binding.gamers.get(library_id);
    let default = assignment.filter(|a| !a.shared).and_then(|a| a.gamer_id.as_deref());
    let id = match (requested, default) {
        (Some(id), _) | (None, Some(id)) => id,
        (None, None) if assignment.is_some_and(|a| a.shared) => {
            return Err("This card is shared, so choose who these saves belong to.".into())
        }
        (None, None) => return Err("This card has no gamer. Choose who these saves belong to.".into()),
    };
    let gamer = gamers.get(id).ok_or("That gamer no longer exists. Choose another gamer.")?;
    if gamer.archived {
        return Err(format!("{} is archived. Restore them in Settings or choose another gamer.", gamer.name));
    }
    let source = if default == Some(id) { GamerSource::Assigned } else { GamerSource::Override };
    Ok((gamer.clone(), source))
}

pub(crate) fn source_card(record: &core::CardRecord) -> SourceCard {
    SourceCard {
        card_id: record.card_id.clone(),
        name: record.name.clone(),
        device: record.device.as_ref().map(|device| device.name.clone()),
        firmware: record.firmware,
        firmware_version: record.firmware_version.clone(),
        slot: Some(record.slot),
    }
}

/// Whether a manual or automatic backup (or backup review) is in progress.
pub(crate) fn backup_active() -> bool {
    BACKUP.lock().map_or(true, |active| active.is_some())
}

pub(crate) fn start_backup(job_id: u32) -> Outcome<Arc<AtomicBool>> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let mut active = BACKUP.lock().map_err(|_| "Save backup is unavailable.")?;
    if active.is_some() {
        return Err("A save backup is already running.".into());
    }
    *active = Some(ActiveCopy { id: job_id, cancelled: cancelled.clone() });
    Ok(cancelled)
}

pub(crate) fn finish_backup() -> Outcome<()> {
    *BACKUP.lock().map_err(|_| "Save backup is unavailable.")? = None;
    Ok(())
}

#[tauri::command]
pub(crate) async fn preview_save_backup(
    app: AppHandle,
    card_id: String,
    gamer_id: Option<String>,
    request: DiscoveryRequest,
    job_id: u32,
) -> Outcome<SaveBackupPreview> {
    let cancelled = start_backup(job_id)?;
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let lib = managed::active(&settings)?;
        let (library_root, library_id, library_volume) =
            (lib.binding.root.clone(), lib.binding.id.clone(), lib.binding.volume.clone());
        drop(lib);
        let gamers = gamers::ready_gamers(store::status(&library_root, &library_id)?)?;
        let binding = settings
            .cards
            .get(&card_id)
            .ok_or("Register this card on this PC before backing up its saves.")?;
        let (gamer, gamer_source) = resolve_gamer(binding, &library_id, gamer_id.as_deref(), &gamers)?;
        let (root, identity, record) =
            registered_card(&settings.cards, &card_id, &native::mounted_drives(), core::cards::inspect)?;
        if identity == library_volume {
            return Err("Select a card separate from the managed library volume.".into());
        }
        let reference = request.verify_roms.then(managed::open_reference).and_then(Result::ok);
        let check = || {
            if cancelled.load(Ordering::Relaxed) {
                return Err("Save backup review cancelled.".into());
            }
            check_card(&root, &identity)
        };
        let discovery = discover(&root, &card_layout(&record), &request, reference.as_ref(), &check)?;
        check()?;
        let last_session = backup::history(&library_root, &library_id, Some(&card_id))
            .ok()
            .and_then(|history| history.sessions.into_iter().find(|session| session.gamer_id == gamer.id));
        let plan_id = Uuid::new_v4().to_string();
        let preview = SaveBackupPreview {
            plan_id: plan_id.clone(),
            card_id: card_id.clone(),
            card_name: record.name.clone(),
            gamer: BackupGamer {
                id: gamer.id.clone(),
                name: gamer.name.clone(),
                color: gamer.color.clone(),
                avatar: gamer.avatar.clone(),
            },
            gamer_source,
            discovery: discovery.clone(),
            available_bytes: native::volume_space(&library_root).map(|(_, available)| available),
            last_session,
        };
        *BACKUP_PLAN.lock().map_err(|_| "Save backup is unavailable.")? = Some(BackupPlan {
            id: plan_id,
            card_id,
            volume_identity: identity,
            root,
            library_id,
            gamer_id: gamer.id,
            gamer_source,
            card: source_card(&record),
            discovery,
        });
        Ok(preview)
    })
    .await;
    finish_backup()?;
    outcome.map_err(describe)?
}

/// Takes the reviewed plan when the confirmation matches it exactly.
fn take_plan(plan_id: &str, gamer_id: &str) -> Outcome<BackupPlan> {
    let mut stored = BACKUP_PLAN.lock().map_err(|_| "Save backup is unavailable.")?;
    let plan = stored
        .take_if(|plan| plan.id == plan_id)
        .ok_or("This backup review is no longer current. Review the backup again.")?;
    if plan.gamer_id != gamer_id {
        return Err("The confirmed gamer does not match the review. Review the backup again.".into());
    }
    Ok(plan)
}

#[tauri::command]
pub(crate) async fn run_save_backup(
    app: AppHandle,
    plan_id: String,
    gamer_id: String,
    selected: Vec<String>,
    job_id: u32,
    progress: Channel<BackupProgress>,
) -> Outcome<Session> {
    let cancelled = start_backup(job_id)?;
    let plan = match take_plan(&plan_id, &gamer_id) {
        Ok(plan) => plan,
        Err(error) => {
            finish_backup()?;
            return Err(error);
        }
    };
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<State>();
        let _access = state.card_access()?;
        let settings = state.snapshot()?;
        let lib = managed::card_library(&settings, &plan.volume_identity)?;
        if lib.binding.id != plan.library_id {
            return Err("The active library changed. Review the backup again.".into());
        }
        let (root, identity, record) =
            registered_card(&settings.cards, &plan.card_id, &native::mounted_drives(), core::cards::inspect)?;
        if identity != plan.volume_identity || root != plan.root || source_card(&record) != plan.card {
            return Err("The card or its details changed since the review. Review the backup again.".into());
        }
        let _writer = lib.writer()?;
        let check = || {
            if cancelled.load(Ordering::Relaxed) {
                return Err("Save backup cancelled.".into());
            }
            check_card(&root, &identity)
        };
        let selected = selected.into_iter().collect::<std::collections::BTreeSet<_>>();
        let request = BackupRequest {
            library_root: &lib.binding.root,
            library_id: &plan.library_id,
            gamer_id: &plan.gamer_id,
            gamer_source: plan.gamer_source,
            card_root: &root,
            card: plan.card.clone(),
            discovery: &plan.discovery,
            selected: &selected,
        };
        let session = backup::back_up(&request, &check, &mut |update| {
            let _ = progress.send(update.clone());
        })?;
        // A complete commit applies the library's automatic cleanup policy, if any.
        if session.status == backup::SessionStatus::Complete {
            saves_automation::after_complete_backup(&settings, &lib.binding, &plan.gamer_id);
        }
        Ok(session)
    })
    .await;
    finish_backup()?;
    outcome.map_err(describe)?
}

#[tauri::command]
pub(crate) fn cancel_save_backup(job_id: u32) -> Outcome<bool> {
    let active = BACKUP.lock().map_err(|_| "Save backup is unavailable.")?;
    let Some(job) = active.as_ref().filter(|job| job.id == job_id) else {
        return Ok(false);
    };
    job.cancelled.store(true, Ordering::Relaxed);
    Ok(true)
}

/// Committed backup sessions from one card in the active library, newest first.
#[tauri::command]
pub(crate) fn card_save_backups(state: tauri::State<'_, State>, card_id: String) -> Outcome<History> {
    let _access = state
        .card_access
        .try_read()
        .map_err(|_| "Finish the active library or card job, then try again.")?;
    let lib = managed::active(&state.snapshot()?)?;
    backup::history(&lib.binding.root, &lib.binding.id, Some(&card_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "cc321f17-b8d6-4815-abd6-6f767c35ec83";

    fn drive(letter: &str, identity: &str) -> native::MountedDrive {
        native::MountedDrive {
            root: PathBuf::from(format!("{letter}:\\")),
            label: "CARD".into(),
            identity: identity.into(),
            filesystem: "exFAT".into(),
        }
    }

    fn record(id: &str) -> core::CardRecord {
        let mut record = core::CardRecord::new("Lyla".into());
        record.card_id = id.into();
        record.firmware = Some(bios::Firmware::Minui);
        record.firmware_version = Some("MinUI-20251127-1".into());
        record.rom_root = "Roms".into();
        record
    }

    fn file(status: core::CardStatus, record: Option<core::CardRecord>) -> core::CardFile {
        core::CardFile { status, record, revision: None, error: None }
    }

    fn registry() -> BTreeMap<String, CardBinding> {
        BTreeMap::from([(ID.to_owned(), CardBinding { volume_identity: "vol-a".into(), ..CardBinding::default() })])
    }

    #[test]
    fn only_a_connected_registered_card_with_its_own_record_is_read() {
        let drives = [drive("E", "vol-b"), drive("F", "vol-a")];
        let (root, identity, found) =
            registered_card(&registry(), ID, &drives, |_| file(core::CardStatus::Valid, Some(record(ID)))).unwrap();
        assert_eq!((root, identity.as_str(), found.card_id.as_str()), (PathBuf::from("F:\\"), "vol-a", ID));

        let unregistered = registered_card(&BTreeMap::new(), ID, &drives, |_| unreachable!());
        assert!(unregistered.unwrap_err().contains("Register this card"));
        let disconnected = registered_card(&registry(), ID, &drives[..1], |_| unreachable!());
        assert!(disconnected.unwrap_err().contains("not connected"));
        let swapped = registered_card(&registry(), ID, &drives, |_| {
            file(core::CardStatus::Valid, Some(record("1b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b")))
        });
        assert!(swapped.unwrap_err().contains("details changed"));
        for status in [core::CardStatus::Missing, core::CardStatus::Invalid, core::CardStatus::Unsupported] {
            let unreadable = registered_card(&registry(), ID, &drives, |_| file(status, None));
            assert!(unreadable.unwrap_err().contains("missing or unreadable"));
        }
    }

    #[test]
    fn the_layout_comes_from_the_confirmed_record() {
        let mut minui = record(ID);
        let layout = card_layout(&minui);
        assert_eq!(layout.firmware, Some(bios::Firmware::Minui));
        assert_eq!(layout.firmware_version.as_deref(), Some("MinUI-20251127-1"));
        assert_eq!(layout.rom_root.as_deref(), Some("Roms"));
        minui.rom_root.clear();
        assert_eq!(card_layout(&minui).rom_root, None);
    }

    #[test]
    fn requests_deserialize_from_the_frontend_shape() {
        let request: DiscoveryRequest = serde_json::from_value(serde_json::json!({
            "custom": [], "retroarch": { "config": "RetroArch/retroarch.cfg", "mountPrefix": "/mnt/SDCARD", "appDir": null },
            "verifyRoms": true
        }))
        .unwrap();
        assert!(request.verify_roms);
        assert_eq!(request.retroarch.unwrap().mount_prefix.as_deref(), Some("/mnt/SDCARD"));
    }

    const LIBRARY: &str = "6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111";
    const RILEY: &str = "1b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b";
    const SAM: &str = "8d0c6a52-3e1f-4b7a-9c2d-5f6e7a8b9c0d";
    const LOU: &str = "4a3b2c1d-0e9f-4876-a5b4-c3d2e1f0a9b8";

    fn family() -> BTreeMap<String, store::Gamer> {
        [(RILEY, "Riley", false), (SAM, "Sam", false), (LOU, "Lou", true)]
            .into_iter()
            .map(|(id, name, archived)| {
                (id.to_owned(), store::Gamer {
                    id: id.into(),
                    name: name.into(),
                    color: None,
                    avatar: None,
                    archived,
                    created_at: "2026-11-30T00:00:00Z".into(),
                    updated_at: "2026-11-30T00:00:00Z".into(),
                    archived_at: archived.then(|| "2026-11-30T00:00:00Z".into()),
                })
            })
            .collect()
    }

    fn assigned(gamer: Option<&str>, shared: bool) -> CardBinding {
        let mut binding = CardBinding { volume_identity: "vol-a".into(), ..CardBinding::default() };
        binding.gamers.insert(LIBRARY.into(), gamers::CardAssignment {
            gamer_id: gamer.map(str::to_owned),
            shared,
            ..gamers::CardAssignment::default()
        });
        binding
    }

    #[test]
    fn backups_use_the_default_gamer_or_an_explicit_one_time_choice() {
        let resolve = |binding: &CardBinding, requested: Option<&str>| resolve_gamer(binding, LIBRARY, requested, &family());
        let card = assigned(Some(RILEY), false);
        let (gamer, source) = resolve(&card, None).unwrap();
        assert_eq!((gamer.id.as_str(), source), (RILEY, GamerSource::Assigned));
        assert_eq!(resolve(&card, Some(RILEY)).unwrap().1, GamerSource::Assigned);
        let (gamer, source) = resolve(&card, Some(SAM)).unwrap();
        assert_eq!((gamer.id.as_str(), source), (SAM, GamerSource::Override));
        assert_eq!(card.gamers[LIBRARY].gamer_id.as_deref(), Some(RILEY), "an override never changes the assignment");

        // Unassigned and shared cards need an explicit choice; nothing is inferred.
        let unassigned = CardBinding { volume_identity: "vol-a".into(), ..CardBinding::default() };
        assert!(resolve(&unassigned, None).unwrap_err().contains("no gamer"));
        assert_eq!(resolve(&unassigned, Some(SAM)).unwrap().1, GamerSource::Override);
        let shared = assigned(Some(RILEY), true);
        assert!(resolve(&shared, None).unwrap_err().contains("shared"));
        assert_eq!(resolve(&shared, Some(RILEY)).unwrap().1, GamerSource::Override);
        // Assignments of another library are ignored.
        assert!(resolve_gamer(&card, "0b9e7a3c-58f4-4c1e-9d0f-6a2b1c3d4e5f", None, &family()).is_err());

        assert!(resolve(&card, Some(LOU)).unwrap_err().contains("archived"));
        assert!(resolve(&assigned(Some(LOU), false), None).unwrap_err().contains("archived"));
        assert!(resolve(&card, Some("2b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b")).unwrap_err().contains("no longer exists"));
    }

    #[test]
    fn a_backup_runs_only_the_reviewed_plan_with_the_reviewed_gamer() {
        let plan = |id: &str| BackupPlan {
            id: id.into(),
            card_id: ID.into(),
            volume_identity: "vol-a".into(),
            root: PathBuf::from("F:\\"),
            library_id: LIBRARY.into(),
            gamer_id: RILEY.into(),
            gamer_source: GamerSource::Assigned,
            card: source_card(&record(ID)),
            discovery: discover_stub(),
        };
        *BACKUP_PLAN.lock().unwrap() = Some(plan("plan-1"));
        assert!(take_plan("plan-0", RILEY).unwrap_err().contains("no longer current"));
        assert!(BACKUP_PLAN.lock().unwrap().is_some(), "a stale confirmation leaves the current review");
        assert!(take_plan("plan-1", SAM).unwrap_err().contains("gamer"));
        assert!(BACKUP_PLAN.lock().unwrap().is_none(), "a mismatched confirmation discards the review");
        *BACKUP_PLAN.lock().unwrap() = Some(plan("plan-2"));
        assert_eq!(take_plan("plan-2", RILEY).unwrap().card_id, ID);
        assert!(take_plan("plan-2", RILEY).is_err(), "a plan runs once");
    }

    fn discover_stub() -> Discovery {
        Discovery {
            status: rom_curator_core::saves::DiscoveryStatus::NoSaveFolders,
            catalog_version: rom_curator_core::saves::catalog_version().into(),
            rule: None,
            locations: Vec::new(),
            files: Vec::new(),
            truncated: false,
            rom_inventory: rom_curator_core::saves::RomInventoryReport {
                root: None,
                state: rom_curator_core::saves::InventoryState::NotScanned,
                roms: 0,
                verified: false,
                issues: Vec::new(),
            },
            warnings: Vec::new(),
            issues: Vec::new(),
        }
    }

    #[test]
    fn cancelling_an_unknown_backup_reports_false() {
        assert!(!cancel_save_backup(987_654).unwrap());
    }

    #[test]
    fn cancelling_an_unknown_job_reports_false() {
        assert!(!cancel_save_discovery(987_654).unwrap());
    }
}
