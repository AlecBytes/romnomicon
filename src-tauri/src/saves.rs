//! Read-only save discovery on a registered SD card (see `core::saves`).
//!
//! The frontend names a registered card by its `cardId`; the backend finds the
//! mounted volume with the registry's accepted identity, checks that its
//! portable record still carries that ID, and uses the record's owner-confirmed
//! firmware, version, slot and ROM folder. Paths in a request are card-relative
//! and only read. Discovery writes nothing, not even the card's last-sync time.
use super::*;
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

    #[test]
    fn cancelling_an_unknown_job_reports_false() {
        assert!(!cancel_save_discovery(987_654).unwrap());
    }
}
