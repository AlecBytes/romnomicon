//! Automatic backup monitor and retention command tests. Drives, cards and
//! libraries are synthetic: drive snapshots are injected and card folders are
//! tiny placeholder files in temporary folders.
use super::*;
use rom_curator_core::gamers::{create_gamer, GamerDraft};
use rom_curator_core::saves::{LocationReport, LocationSource, LocationState, Layout, RuleSummary, SaveFamily, SaveKind};

const LIBRARY: &str = "6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111";
const OTHER_LIBRARY: &str = "0b9e7a3c-58f4-4c1e-9d0f-6a2b1c3d4e5f";
const CARD: &str = "cc321f17-b8d6-4815-abd6-6f767c35ec83";
const SECOND: &str = "8d0c6a52-3e1f-4b7a-9c2d-5f6e7a8b9c0d";
const RILEY: &str = "1b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b";
const SAM: &str = "4a3b2c1d-0e9f-4876-a5b4-c3d2e1f0a9b8";

fn record(id: &str) -> core::CardRecord {
    let mut record = core::CardRecord::new("Lyla".into());
    record.card_id = id.into();
    record.firmware = Some(bios::Firmware::Minui);
    record.firmware_version = Some("MinUI-20251127-1".into());
    record.rom_root = "Roms".into();
    record
}

fn volume(letter: &str, identity: &str, card: Option<&str>) -> Mounted {
    Mounted {
        root: PathBuf::from(format!("{letter}:\\")),
        identity: identity.into(),
        file: core::CardFile {
            status: if card.is_some() { core::CardStatus::Valid } else { core::CardStatus::Missing },
            record: card.map(record),
            revision: None,
            error: None,
        },
    }
}

fn registry() -> BTreeMap<String, CardBinding> {
    BTreeMap::from([
        (CARD.to_owned(), CardBinding { volume_identity: "vol-a".into(), ..CardBinding::default() }),
        (SECOND.to_owned(), CardBinding { volume_identity: "vol-b".into(), ..CardBinding::default() }),
    ])
}

fn ids(changes: &[String]) -> Vec<&str> {
    changes.iter().map(String::as_str).collect()
}

#[test]
fn only_registered_cards_mounted_once_with_their_identity_are_connections() {
    let registry = registry();
    let found = connections(&[volume("E", "vol-a", Some(CARD)), volume("F", "vol-x", None)], &registry);
    assert_eq!(found.keys().map(String::as_str).collect::<Vec<_>>(), vec![CARD]);
    assert_eq!(found[CARD], Connection { identity: "vol-a".into(), root: PathBuf::from("E:\\") });
    // Duplicate IDs, a changed volume identity, an unregistered card and an invalid marker are not connections.
    assert!(connections(&[volume("E", "vol-a", Some(CARD)), volume("F", "vol-c", Some(CARD))], &registry).is_empty());
    assert!(connections(&[volume("E", "vol-new", Some(CARD))], &registry).is_empty());
    let stranger = "2b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b";
    assert!(connections(&[volume("E", "vol-s", Some(stranger))], &registry).is_empty());
    let mut invalid = volume("E", "vol-a", Some(CARD));
    invalid.file.status = core::CardStatus::Invalid;
    assert!(connections(&[invalid.clone()], &registry).is_empty());
    let binding = &registry[CARD];
    assert_eq!(card_status(CARD, binding, &[invalid]).0, cards::CardStatus::InvalidMarker);
    assert_eq!(card_status(CARD, binding, &[volume("E", "vol-new", Some(CARD))]).0, cards::CardStatus::IdentityChanged);
    assert_eq!(card_status(CARD, binding, &[]).0, cards::CardStatus::Disconnected);
}

#[test]
fn the_monitor_counts_startup_once_and_reinsertion_but_not_drive_letter_changes() {
    let registry = registry();
    let mut monitor = Monitor::new();
    let all = |_: &str| true;
    let now = Instant::now();
    let snapshot = |drives: &[Mounted]| connections(drives, &registry);

    // Cards connected at startup count once.
    let queued = monitor.observe(snapshot(&[volume("E", "vol-a", Some(CARD))]), &all, now);
    assert_eq!(ids(&queued), vec![CARD]);
    assert_eq!(monitor.state(CARD), CardState::Queued);
    assert!(monitor.observe(snapshot(&[volume("E", "vol-a", Some(CARD))]), &all, now).is_empty(), "no loop");
    assert_eq!(monitor.next(false, now), Next::Run(CARD.into()));
    assert_eq!(monitor.state(CARD), CardState::Running);
    monitor.finish(CARD);
    assert_eq!(monitor.state(CARD), CardState::WaitingForConnection);

    // A new drive letter for the same mounted volume is not a new connection.
    assert!(monitor.observe(snapshot(&[volume("G", "vol-a", Some(CARD))]), &all, now).is_empty());
    assert_eq!(monitor.state(CARD), CardState::WaitingForConnection);
    assert_eq!(monitor.connections[CARD].root, PathBuf::from("G:\\"));
    assert_eq!(monitor.next(false, now), Next::Nothing);

    // Removal ends the connection; re-insertion is a new one.
    assert!(monitor.observe(snapshot(&[]), &all, now).is_empty());
    assert_eq!(monitor.state(CARD), CardState::Idle);
    assert_eq!(ids(&monitor.observe(snapshot(&[volume("E", "vol-a", Some(CARD))]), &all, now)), vec![CARD]);

    // A disconnected card's queued attempt is dropped.
    monitor.observe(snapshot(&[]), &all, now);
    assert_eq!((monitor.state(CARD), monitor.next(false, now)), (CardState::Idle, Next::Nothing));

    // Duplicates, identity changes and cards without the opt-in are never queued.
    let mut fresh = Monitor::new();
    assert!(fresh.observe(snapshot(&[volume("E", "vol-a", Some(CARD)), volume("F", "vol-c", Some(CARD))]), &all, now).is_empty());
    assert!(fresh.observe(snapshot(&[volume("E", "vol-new", Some(CARD))]), &all, now).is_empty());
    let only_second = |id: &str| id == SECOND;
    let queued = fresh.observe(snapshot(&[volume("E", "vol-a", Some(CARD)), volume("F", "vol-b", Some(SECOND))]), &only_second, now);
    assert_eq!(ids(&queued), vec![SECOND]);
    assert_eq!(fresh.state(CARD), CardState::Idle);
}

#[test]
fn attempts_wait_behind_other_jobs_for_a_bounded_time() {
    let registry = registry();
    let mut monitor = Monitor::new();
    let start = Instant::now();
    monitor.observe(connections(&[volume("E", "vol-a", Some(CARD)), volume("F", "vol-b", Some(SECOND))], &registry), &|_| true, start);
    // A manual job is active: both stay queued.
    assert_eq!(monitor.next(true, start + Duration::from_secs(60)), Next::Wait);
    assert_eq!((monitor.state(CARD), monitor.state(SECOND)), (CardState::Queued, CardState::Queued));
    // The job finishes: one attempt at a time, in card ID order for a shared snapshot.
    assert_eq!(monitor.next(false, start + Duration::from_secs(61)), Next::Run(SECOND.into()));
    assert_eq!((monitor.state(SECOND), monitor.state(CARD)), (CardState::Running, CardState::Queued));
    // An attempt that found a gate taken goes back to the front with its original wait.
    monitor.requeue(SECOND, start);
    assert_eq!(monitor.state(SECOND), CardState::Queued);
    // After the limit the attempt is skipped and the card waits for its next connection.
    assert_eq!(monitor.next(true, start + QUEUE_LIMIT), Next::GaveUp(SECOND.into()));
    assert_eq!(monitor.state(SECOND), CardState::WaitingForConnection);
    assert_eq!(monitor.next(true, start + QUEUE_LIMIT), Next::GaveUp(CARD.into()));
    assert_eq!(monitor.next(false, start + QUEUE_LIMIT), Next::Nothing);
}

#[test]
fn confirming_or_retrying_queues_one_attempt_and_a_new_library_resets_state() {
    let registry = registry();
    let mut monitor = Monitor::new();
    let now = Instant::now();
    monitor.observe(connections(&[volume("E", "vol-a", Some(CARD))], &registry), &|_| false, now);
    assert!(!monitor.confirmed(SECOND, now), "a card that is not connected waits for its connection");
    assert!(monitor.confirmed(CARD, now));
    assert!(!monitor.confirmed(CARD, now), "one attempt");
    assert_eq!(monitor.next(false, now), Next::Run(CARD.into()));
    monitor.finish(CARD);
    // An explicit retry works while waiting for the next connection, ahead of other attempts.
    monitor.observe(connections(&[volume("E", "vol-a", Some(CARD)), volume("F", "vol-b", Some(SECOND))], &registry), &|_| true, now);
    assert!(monitor.retry(CARD, now));
    assert_eq!(monitor.next(false, now), Next::Run(CARD.into()));
    monitor.finish(CARD);

    monitor.set_library(Some(LIBRARY));
    monitor.last_cleanup = Some(SaveCleanupReport::default());
    monitor.set_library(Some(OTHER_LIBRARY));
    assert!(monitor.queue.is_empty() && monitor.states.is_empty() && monitor.last_cleanup.is_none());
    assert!(monitor.observe(connections(&[volume("E", "vol-a", Some(CARD))], &registry), &|_| true, now).is_empty(), "no new connection");
}

// ----- Eligibility -----

fn gamer(id: &str, name: &str, archived: bool) -> store::Gamer {
    store::Gamer {
        id: id.into(),
        name: name.into(),
        color: None,
        avatar: None,
        archived,
        created_at: "2026-11-30T00:00:00Z".into(),
        updated_at: "2026-11-30T00:00:00Z".into(),
        archived_at: archived.then(|| "2026-11-30T00:00:00Z".into()),
    }
}

fn library(gamers: Result<Vec<store::Gamer>, String>) -> gamers::LibraryGamers {
    gamers::LibraryGamers {
        id: LIBRARY.into(),
        gamers: gamers.map(|list| list.into_iter().map(|g| (g.id.clone(), g)).collect()),
    }
}

fn binding(gamer: Option<&str>, shared: bool, auto: bool, confirmed: Option<&str>) -> CardBinding {
    let mut binding = CardBinding { volume_identity: "vol-a".into(), ..CardBinding::default() };
    binding.gamers.insert(LIBRARY.into(), gamers::CardAssignment {
        gamer_id: gamer.map(str::to_owned),
        shared,
        auto_backup: auto,
        confirmed_identity: confirmed.map(str::to_owned),
        updated_at: None,
    });
    binding
}

#[test]
fn only_a_confirmed_assigned_active_gamer_is_backed_up_automatically() {
    let family = || library(Ok(vec![gamer(RILEY, "Riley", false), gamer(SAM, "Sam", true)]));
    let connected = cards::CardStatus::Connected;
    let ready = binding(Some(RILEY), false, true, Some("vol-a"));
    assert_eq!(eligible_gamer(&ready, connected, &family()).unwrap().id, RILEY);

    let reason = |binding: &CardBinding, status, lib: &gamers::LibraryGamers| eligible_gamer(binding, status, lib).unwrap_err();
    assert_eq!(reason(&binding(Some(RILEY), false, false, None), connected, &family()), OFF);
    assert_eq!(reason(&CardBinding::default(), connected, &family()), OFF, "unassigned");
    assert_eq!(reason(&binding(Some(RILEY), true, true, Some("vol-a")), connected, &family()), SHARED);
    assert_eq!(reason(&binding(None, true, true, None), connected, &family()), SHARED);
    assert!(reason(&binding(Some(SAM), false, true, Some("vol-a")), connected, &family()).contains("Sam is archived"));
    let missing = binding(Some("2b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b"), false, true, Some("vol-a"));
    assert_eq!(reason(&missing, connected, &family()), MISSING_GAMER);
    // Reassigned or a newly accepted volume identity: needs confirmation, never a substitute gamer.
    assert_eq!(reason(&binding(Some(RILEY), false, true, Some("vol-old")), connected, &family()), NEEDS_CONFIRMATION);
    // The catalog is unavailable.
    assert_eq!(reason(&ready, connected, &library(Err("offline".into()))), "offline");
    // Assignments of another library do not count.
    let other = gamers::LibraryGamers { id: OTHER_LIBRARY.into(), gamers: family().gamers };
    assert_eq!(reason(&ready, connected, &other), OFF);
    // The card's live status.
    for (status, expected) in [
        (cards::CardStatus::Duplicate, DUPLICATE),
        (cards::CardStatus::IdentityChanged, IDENTITY_CHANGED),
        (cards::CardStatus::InvalidMarker, INVALID_MARKER),
        (cards::CardStatus::Disconnected, NOT_CONNECTED),
    ] {
        assert_eq!(reason(&ready, status, &family()), expected, "{status:?}");
    }
}

fn file(path: &str, location: &str, profile: Option<&str>, subprofile: Option<&str>) -> rom_curator_core::saves::SaveFile {
    rom_curator_core::saves::SaveFile {
        path: path.into(),
        location: location.into(),
        source: LocationSource::Rule,
        profile: profile.map(str::to_owned),
        subprofile: subprofile.map(str::to_owned),
        kind: SaveKind::Save,
        slot: None,
        auto_slot: false,
        name: "Quest.gb".into(),
        core: None,
        tag: None,
        rom_folder: None,
        content_folder: None,
        system: None,
        size: 1,
        modified_ms: None,
        group: path.into(),
        primary: true,
        rom: rom_curator_core::saves::RomMatch {
            status: rom_curator_core::saves::MatchStatus::Unmatched,
            method: None,
            confidence: rom_curator_core::saves::MatchConfidence::None,
            candidates: Vec::new(),
            identity: None,
            note: None,
        },
    }
}

fn discovery(files: Vec<rom_curator_core::saves::SaveFile>) -> Discovery {
    Discovery {
        status: DiscoveryStatus::Scanned,
        catalog_version: rom_curator_core::saves::catalog_version().into(),
        rule: Some(RuleSummary {
            id: "onion".into(),
            label: "OnionOS".into(),
            firmware: bios::Firmware::Onion,
            catalog_version: "1".into(),
            verified_release: "v4.3.1-1".into(),
            release_verified: true,
            card_verified: false,
            sources: Vec::new(),
        }),
        locations: vec![LocationReport {
            id: "onion:saves:current".into(),
            source: LocationSource::Rule,
            root: "Saves/CurrentProfile/saves".into(),
            family: SaveFamily::Save,
            layout: Layout::PerCore,
            profile: Some("current".into()),
            subprofile: None,
            state: LocationState::Found,
            files: 1,
            skipped: 0,
            message: None,
        }],
        files,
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
fn automatic_backups_take_every_active_profile_file_and_skip_unclear_cards() {
    let current = "Saves/CurrentProfile/saves/Gambatte/Quest.srm";
    let legacy = "RetroArch/.retroarch/saves/Gambatte/Old.srm";
    let guest = "Saves/GuestProfile/saves/Gambatte/Quest.srm";
    let found = discovery(vec![
        file(current, "onion:saves:current", Some("current"), Some("main")),
        file(legacy, "onion:legacy-saves", Some("legacy"), None),
        file(guest, "onion:saves:guest", Some("guest"), Some("inactive")),
    ]);
    assert_eq!(auto_selection(&found).unwrap(), BTreeSet::from([current.to_owned(), legacy.to_owned()]), "inactive profiles are left out");

    let mut unclear = found.clone();
    unclear.warnings.push("OnionOS could not tell which profile is active, because more than one inactive profile exists.".into());
    assert_eq!(auto_selection(&unclear).unwrap_err(), AMBIGUOUS);
    let guest_mode = discovery(vec![file(current, "onion:saves:current", Some("current"), Some("guest"))]);
    assert_eq!(auto_selection(&guest_mode).unwrap_err(), GUEST);
    let only_inactive = discovery(vec![file(guest, "onion:saves:guest", Some("guest"), Some("inactive"))]);
    assert_eq!(auto_selection(&only_inactive).unwrap_err(), NO_SAVES);
    assert_eq!(auto_selection(&discovery(Vec::new())).unwrap_err(), NO_SAVES);
    let mut no_rule = found.clone();
    no_rule.rule = None;
    assert!(auto_selection(&no_rule).unwrap_err().contains("no save rule"));
    for status in [DiscoveryStatus::NoSaveFolders, DiscoveryStatus::Inaccessible, DiscoveryStatus::Unsupported, DiscoveryStatus::UnknownFirmware, DiscoveryStatus::NeedsConfiguration] {
        let mut other = found.clone();
        other.status = status;
        assert!(auto_selection(&other).is_err(), "{status:?}");
    }
}

// ----- Running through the backup engine -----

fn fixture() -> tempfile::TempDir {
    let parent = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("target/test-fixtures");
    fs::create_dir_all(&parent).unwrap();
    tempfile::tempdir_in(parent).unwrap()
}

fn put(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn run_auto(library: &Path, gamer: &str, card: &Path, check: &dyn Fn() -> Outcome<()>) -> Outcome<Session> {
    let layout = card_layout(&record(CARD));
    let found = discover(card, &layout, &DiscoveryRequest::default(), None, &|| Ok(())).unwrap();
    let selected = auto_selection(&found).unwrap();
    backup::back_up_as(
        &BackupRequest {
            library_root: library,
            library_id: LIBRARY,
            gamer_id: gamer,
            gamer_source: backup::GamerSource::Assigned,
            card_root: card,
            card: source_card(&record(CARD)),
            discovery: &found,
            selected: &selected,
        },
        SessionPurpose::Automatic,
        check,
        &mut |_| {},
    )
}

#[test]
fn automatic_backups_commit_automatic_sessions_and_ejection_interrupts_them() {
    let library = fixture();
    let (_, riley) = create_gamer(library.path(), LIBRARY, &GamerDraft { name: "Riley".into(), color: None, avatar: None }).unwrap();
    let card = fixture();
    put(card.path(), "Roms/Game Boy (GB)/Quest.gb", b"rom");
    put(card.path(), "Saves/GB/Quest.gb.sav", b"save");
    put(card.path(), "Saves/GB/Garden.gb.sav", b"garden");

    let first = outcome_of(run_auto(library.path(), &riley, card.path(), &|| Ok(())), None);
    assert_eq!((first.outcome, first.reason.as_deref(), first.gamer_id.as_deref()), (AutoBackupOutcome::BackedUp, None, Some(riley.as_str())));
    let session = backup::session(library.path(), LIBRARY, &riley, first.session_id.as_deref().unwrap()).unwrap();
    assert_eq!((session.version, session.purpose), (2, Some(SessionPurpose::Automatic)));
    let again = outcome_of(run_auto(library.path(), &riley, card.path(), &|| Ok(())), None);
    assert_eq!(again.outcome, AutoBackupOutcome::Unchanged);
    assert!(again.succeeded());

    // Ejecting after the first copy: what was captured is committed as interrupted.
    put(card.path(), "Saves/GB/Quest.gb.sav", b"save-2");
    put(card.path(), "Saves/GB/Garden.gb.sav", b"garden-2");
    let root = card.path().to_path_buf();
    let blobs = library.path().join("Saves").join(&riley).join("blobs");
    let before = fs::read_dir(&blobs).unwrap().count();
    let guard = std::cell::RefCell::new(None);
    let check = || {
        if fs::read_dir(&blobs).unwrap().count() > before && guard.borrow().is_none() {
            *guard.borrow_mut() = Some(ejecting(&root));
        }
        if is_ejecting(&root) { Err(EJECTING.to_owned()) } else { Ok(()) }
    };
    let result = run_auto(library.path(), &riley, card.path(), &check);
    let stopped = is_ejecting(&root).then(|| EJECTING.to_owned());
    let interrupted = outcome_of(result, stopped);
    assert_eq!((interrupted.outcome, interrupted.reason.as_deref()), (AutoBackupOutcome::Interrupted, Some(EJECTING)));
    assert!(!interrupted.succeeded());
    drop(guard);
    assert!(!is_ejecting(&root), "the eject guard clears itself");

    // Stopped before anything was copied (app exit): interrupted, without a session.
    let refused = outcome_of(run_auto(library.path(), &riley, card.path(), &|| Err(CLOSING.into())), Some(CLOSING.into()));
    assert_eq!((refused.outcome, refused.session_id), (AutoBackupOutcome::Interrupted, None));
    let failed = outcome_of(Err("The library drive does not have enough free space.".into()), None);
    assert_eq!(failed.outcome, AutoBackupOutcome::Failed);
}

#[test]
fn a_manual_backup_makes_automatic_attempts_wait() {
    // The backup slot is shared, so an automatic attempt sees a manual job and the other way round.
    let manual = saves::start_backup(123_456).unwrap();
    assert!(saves::backup_active());
    assert!(saves::start_backup(AUTO_JOB).is_err());
    drop(manual);
    assert!(!saves::backup_active());
    assert!(!saves_restore::restore_active());
}

// ----- Persistence, status and policy -----

#[test]
fn attempts_and_policies_persist_leniently_and_round_trip() {
    let json = format!(
        r#"{{"cards":{{"{CARD}":{{"volumeIdentity":"vol-a","lastRoot":"E:\\","lastLabel":"CARD",
            "autoBackups":{{"{LIBRARY}":{{"lastAttempt":{{"at":"2026-12-01T00:00:00Z","outcome":"skipped","reason":"No saves found on the card.","sessionId":null,"gamerId":null}}}},
                           "{OTHER_LIBRARY}":{{"lastAttempt":7}}}}}}}},
            "retention":{{"{LIBRARY}":{{"maxVersions":5,"maxAgeDays":null,"autoCleanup":true}},"{OTHER_LIBRARY}":{{"maxVersions":0,"maxAgeDays":null,"autoCleanup":false}}}}}}"#
    );
    let settings: Settings = serde_json::from_str(&json).unwrap();
    let records = &settings.cards[CARD].auto_backups;
    assert_eq!(records.len(), 1, "a malformed record is dropped");
    assert_eq!(records[LIBRARY].last_attempt.as_ref().unwrap().outcome, AutoBackupOutcome::Skipped);
    assert_eq!(settings.retention.len(), 1, "an invalid policy is dropped");
    assert_eq!(settings.retention[LIBRARY].max_versions, Some(5));
    let saved = serde_json::to_value(&settings).unwrap();
    assert_eq!(saved["cards"][CARD]["autoBackups"][LIBRARY]["lastAttempt"]["reason"], NO_SAVES);
    // Settings without the new fields keep their shape.
    let plain: Settings = serde_json::from_str(&format!(r#"{{"cards":{{"{CARD}":{{"volumeIdentity":"v","lastRoot":"E:\\","lastLabel":""}}}}}}"#)).unwrap();
    let value = serde_json::to_value(&plain).unwrap();
    assert!(value.get("retention").is_none() && value["cards"][CARD].get("autoBackups").is_none());
}

#[test]
fn the_status_lists_opted_in_or_attempted_cards_with_their_state() {
    let mut settings = Settings::default();
    let mut ready = binding(Some(RILEY), false, true, Some("vol-a"));
    ready.snapshot = Some(record(CARD));
    settings.cards.insert(CARD.into(), ready);
    let mut attempted = binding(Some(SAM), false, false, None);
    attempted.last_label = "SPARE".into();
    let skipped = AutoBackupAttempt::skipped(SHARED);
    attempted.auto_backups.insert(LIBRARY.into(), AutoBackupRecord { last_attempt: Some(skipped.clone()), last_success: None });
    settings.cards.insert(SECOND.into(), attempted);
    settings.cards.insert("1b4e28ba-2fa1-4d3b-a3f5-000000000003".into(), binding(Some(RILEY), false, false, None));
    let mut monitor = Monitor::new();
    monitor.states.insert(CARD.into(), CardState::Running);
    let cards = card_statuses(&settings, LIBRARY, &monitor);
    assert_eq!(cards.len(), 2, "cards without an opt-in or attempt are left out");
    assert_eq!((cards[0].card_name.as_str(), cards[0].enabled, cards[0].state), ("Lyla", true, CardState::Running));
    assert_eq!((cards[1].card_name.as_str(), cards[1].enabled, cards[1].state), ("SPARE", false, CardState::Idle));
    assert_eq!(cards[1].last_attempt, Some(skipped));
    assert!(card_statuses(&settings, OTHER_LIBRARY, &monitor).is_empty());
    let value = serde_json::to_value(&cards[1]).unwrap();
    assert_eq!(value["lastAttempt"]["outcome"], "skipped");
    assert_eq!(value["lastSuccess"], serde_json::Value::Null);
    assert_eq!(value["state"], "idle");
    assert_eq!(serde_json::to_value(CardState::WaitingForConnection).unwrap(), "waitingForConnection");
    // Without a library the status is paused without opening anything.
    assert_eq!(pause_reason(&Settings::default()).as_deref(), Some(NO_LIBRARY));
}

fn review(token: Option<&str>, limits: RetentionPolicy) -> CleanupReview {
    CleanupReview {
        token: token.map(str::to_owned),
        library_id: LIBRARY.into(),
        policy: limits,
        fingerprint: "f".into(),
        now_ms: 0,
        used: false,
    }
}

#[test]
fn automatic_cleanup_needs_a_review_of_exactly_that_policy() {
    let manual = RetentionPolicy::default();
    let auto = |max: Option<u32>| RetentionPolicy { max_versions: max, max_age_days: None, auto_cleanup: true };
    // Saving a manual policy never needs a review and never deletes.
    assert!(approve(&RetentionPolicy { max_versions: Some(3), ..manual }, &manual, LIBRARY, None, None).is_ok());
    assert!(approve(&RetentionPolicy { max_versions: Some(0), ..manual }, &manual, LIBRARY, None, None).is_err());
    // Turning on automatic cleanup needs a review of the same limits.
    assert_eq!(approve(&auto(Some(20)), &manual, LIBRARY, None, None).unwrap_err(), PREVIEW_FIRST);
    let reviewed = review(Some("t"), auto(Some(20)));
    assert!(approve(&auto(Some(20)), &manual, LIBRARY, Some(&reviewed), Some("t")).is_ok());
    assert!(approve(&auto(Some(20)), &manual, LIBRARY, Some(&reviewed), Some("x")).is_err());
    assert!(approve(&auto(Some(20)), &manual, LIBRARY, Some(&reviewed), None).is_err(), "the review found something");
    assert!(approve(&auto(Some(10)), &manual, LIBRARY, Some(&reviewed), Some("t")).is_err(), "different limits");
    assert!(approve(&auto(Some(20)), &manual, OTHER_LIBRARY, Some(&reviewed), Some("t")).is_err(), "another library");
    // A review that found nothing allows it without a token, even after a cleanup used its token.
    let nothing = review(None, auto(Some(20)));
    assert!(approve(&auto(Some(20)), &manual, LIBRARY, Some(&nothing), None).is_ok());
    let used = CleanupReview { used: true, ..reviewed.clone() };
    assert!(approve(&auto(Some(20)), &manual, LIBRARY, Some(&used), Some("t")).is_ok());
    // Loosening or turning off an automatic policy needs nothing; tightening needs a review.
    assert!(approve(&auto(Some(30)), &auto(Some(20)), LIBRARY, None, None).is_ok());
    assert!(approve(&auto(None), &auto(Some(20)), LIBRARY, None, None).is_ok());
    assert!(approve(&manual, &auto(Some(20)), LIBRARY, None, None).is_ok());
    assert_eq!(approve(&auto(Some(5)), &auto(Some(20)), LIBRARY, None, None).unwrap_err(), PREVIEW_FIRST);
}

#[test]
fn a_cleanup_runs_only_its_latest_unused_review_in_its_library() {
    *REVIEW.lock().unwrap() = Some(review(Some("t1"), RetentionPolicy::default()));
    assert_eq!(take_review("t0", LIBRARY).unwrap_err(), retention::REVIEW_AGAIN);
    assert_eq!(take_review("t1", OTHER_LIBRARY).unwrap_err(), retention::REVIEW_AGAIN);
    assert_eq!(take_review("t1", LIBRARY).unwrap().fingerprint, "f");
    assert!(take_review("t1", LIBRARY).is_err(), "a review runs once");
    assert!(REVIEW.lock().unwrap().as_ref().unwrap().used, "it still approves its policy");
    *REVIEW.lock().unwrap() = None;
    assert!(!cancel_save_maintenance(987_654).unwrap());
}

#[test]
fn wire_shapes_match_the_frontend() {
    let attempt = AutoBackupAttempt {
        at: "2026-12-01T00:00:00Z".into(),
        outcome: AutoBackupOutcome::BackedUp,
        reason: None,
        session_id: Some("s".into()),
        gamer_id: Some("g".into()),
    };
    assert_eq!(
        serde_json::to_value(&attempt).unwrap(),
        serde_json::json!({ "at": "2026-12-01T00:00:00Z", "outcome": "backedUp", "reason": null, "sessionId": "s", "gamerId": "g" })
    );
    let status = SaveAutomationStatus {
        monitor: MonitorState::Paused,
        pause_reason: Some(NO_LIBRARY.into()),
        library_id: None,
        cards: Vec::new(),
        last_cleanup: None,
    };
    assert_eq!(
        serde_json::to_value(&status).unwrap(),
        serde_json::json!({ "monitor": "paused", "pauseReason": NO_LIBRARY, "libraryId": null, "cards": [], "lastCleanup": null })
    );
    let policy: RetentionPolicy = serde_json::from_value(serde_json::json!({ "maxVersions": null, "maxAgeDays": 30, "autoCleanup": false })).unwrap();
    assert_eq!(policy.max_age_days, Some(30));
    let progress = SaveCleanupProgress { phase: retention::CleanupPhase::Contents, done: 1, total: 2 };
    assert_eq!(serde_json::to_value(progress).unwrap(), serde_json::json!({ "phase": "contents", "done": 1, "total": 2 }));
}
