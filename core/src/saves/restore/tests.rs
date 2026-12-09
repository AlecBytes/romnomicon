//! Save restore tests. Cards, libraries and reference data are synthetic
//! fixtures: tiny placeholder files named like firmware output, never real
//! saves, ROMs or DATs.
use super::*;
use crate::bios::Firmware;
use crate::cards::CardSlot;
use crate::gamers::{create_gamer, set_archived, GamerDraft};
use crate::reference::{build, BuildInput, BuildOptions, BuildSource, Mapping};
use crate::saves::backup::{back_up, inject, load_sessions, BackupRequest, Session, SessionPurpose};
use crate::saves::history::{overview, AvailableRom};
use crate::saves::discover;
use sha2::{Digest, Sha256};
use std::cell::Cell;

const LIBRARY: &str = "6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111";
const CARD_A: &str = "cc321f17-b8d6-4815-abd6-6f767c35ec83";
const CARD_B: &str = "8d0c6a52-3e1f-4b7a-9c2d-5f6e7a8b9c0d";

const ROM: &str = "Roms/Game Boy (GB)/Quest.gb";
const SAVE: &str = "Saves/GB/Quest.gb.sav";
const RTC: &str = "Saves/GB/Quest.gb.rtc";
const STATE: &str = ".userdata/shared/GB-gambatte/Quest.gb.st0";
const AUTO_STATE: &str = ".userdata/shared/GB-gambatte/Quest.gb.st9";
/// The synthetic reference entry's bytes (SHA-1 a9993e36…).
const KNOWN: &[u8] = b"abc";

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

fn read(root: &Path, relative: &str) -> Option<Vec<u8>> {
    fs::read(root.join(relative)).ok()
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Every path and its contents below `root`, to prove bytes are unchanged.
fn contents(root: &Path) -> Vec<(String, Option<Vec<u8>>)> {
    let mut out = Vec::new();
    let mut queue = vec![root.to_path_buf()];
    while let Some(folder) = queue.pop() {
        for item in fs::read_dir(&folder).unwrap() {
            let item = item.unwrap();
            let meta = fs::symlink_metadata(item.path()).unwrap();
            let relative = item.path().strip_prefix(root).unwrap().display().to_string();
            if meta.is_dir() && !native::is_link(&meta) {
                out.push((relative, None));
                queue.push(item.path());
            } else {
                out.push((relative, fs::read(item.path()).ok()));
            }
        }
    }
    out.sort();
    out
}

struct World {
    library: tempfile::TempDir,
    _reference_dir: tempfile::TempDir,
    reference: Reference,
    riley: String,
    sam: String,
    roms: Vec<AvailableRom>,
    registered: BTreeSet<String>,
}

impl World {
    fn new() -> Self {
        let library = fixture();
        let draft = |name: &str| GamerDraft { name: name.into(), color: None, avatar: None };
        let (_, riley) = create_gamer(library.path(), LIBRARY, &draft("Riley")).unwrap();
        let (_, sam) = create_gamer(library.path(), LIBRARY, &draft("Sam")).unwrap();
        let reference_dir = fixture();
        let out = reference_dir.path().join("reference.db");
        let mapping = Mapping {
            provider: "Synthetic".into(),
            homepage: String::new(),
            terms: String::new(),
            license: String::new(),
            systems: [("Synthetic gb".to_owned(), "gb".to_owned())].into(),
        };
        let input = BuildInput {
            source: "synthetic.dat".into(),
            bytes: br#"<datafile><header><name>Synthetic gb</name><version>1</version></header><game name="Quest"><rom name="Quest (World).gb" size="3" md5="900150983cd24fb0d6963f7d28e17f72"/></game></datafile>"#.to_vec(),
        };
        let options = BuildOptions {
            snapshot: "Synthetic".into(),
            archive: "synthetic".into(),
            archive_sha256: "0".repeat(64),
            generator: "test".into(),
        };
        build(vec![BuildSource { mapping, options, inputs: vec![Ok(input)] }], &out, &|| Ok(())).unwrap();
        let reference = Reference::open(&out).unwrap();
        Self {
            library,
            _reference_dir: reference_dir,
            reference,
            riley,
            sam,
            roms: Vec::new(),
            registered: BTreeSet::from([CARD_A.to_owned(), CARD_B.to_owned()]),
        }
    }
    fn root(&self) -> &Path {
        self.library.path()
    }
    fn scope(&self) -> Scope<'_> {
        Scope { library_root: self.root(), library_id: LIBRARY, roms: &self.roms, registered: &self.registered }
    }
    fn sessions(&self, gamer: &str) -> Vec<Session> {
        load_sessions(self.root(), gamer).unwrap().0
    }
    fn restores_dir(&self, gamer: &str) -> PathBuf {
        self.root().join(SAVES_DIR).join(gamer).join("restores")
    }
}

fn layout(firmware: Firmware) -> CardLayout {
    let version = match firmware {
        Firmware::Minui => "MinUI-20251127-1",
        Firmware::Onion => "v4.3.1-1",
        Firmware::Tortos => "2.3.0",
        _ => "",
    };
    CardLayout { firmware: Some(firmware), firmware_version: Some(version.into()), ..CardLayout::default() }
}

fn card_details(card_id: &str, firmware: Firmware) -> SourceCard {
    SourceCard {
        card_id: card_id.into(),
        name: if card_id == CARD_A { "Card A".into() } else { "Card B".into() },
        device: None,
        firmware: Some(firmware),
        firmware_version: layout(firmware).firmware_version,
        slot: Some(CardSlot::Single),
    }
}

/// A MinUI card with a verified ROM, a save with its RTC and a state with its preview.
fn minui_card() -> tempfile::TempDir {
    let card = fixture();
    let r = card.path();
    put(r, ROM, KNOWN);
    put(r, SAVE, b"save-v1");
    put(r, RTC, b"clock-v1");
    put(r, STATE, b"state-0");
    put(r, ".userdata/shared/.minui/GB/Quest.gb.0.bmp", b"preview");
    card
}

/// Backs up the whole card (with verified identities unless `verify` is off).
fn back_up_card(world: &World, gamer: &str, card: &Path, card_id: &str, firmware: Firmware, verify: bool) -> Session {
    std::thread::sleep(std::time::Duration::from_millis(3));
    let request = DiscoveryRequest { verify_roms: verify, ..DiscoveryRequest::default() };
    let found = discover(card, &layout(firmware), &request, Some(&world.reference), &|| Ok(())).unwrap();
    let selected = found.files.iter().map(|file| file.path.clone()).collect::<BTreeSet<_>>();
    back_up(
        &BackupRequest {
            library_root: world.root(),
            library_id: LIBRARY,
            gamer_id: gamer,
            gamer_source: GamerSource::Assigned,
            card_root: card,
            card: card_details(card_id, firmware),
            discovery: &found,
            selected: &selected,
        },
        &|| Ok(()),
        &mut |_| {},
    )
    .unwrap()
}

fn line(gamer: &str, card_id: &str, path: &str) -> String {
    format!("{gamer}|{card_id}|-|{}", path.to_lowercase())
}

struct Review<'a> {
    world: &'a World,
    line: String,
    session: String,
    card: &'a Path,
    card_id: &'a str,
    firmware: Firmware,
    gamer: String,
    reference: bool,
}

impl<'a> Review<'a> {
    fn new(world: &'a World, line: String, session: &str, card: &'a Path, card_id: &'a str, gamer: &str) -> Self {
        Self {
            world,
            line,
            session: session.to_owned(),
            card,
            card_id,
            firmware: Firmware::Minui,
            gamer: gamer.to_owned(),
            reference: true,
        }
    }
    fn firmware(mut self, firmware: Firmware) -> Self {
        self.firmware = firmware;
        self
    }
    fn preview(&self) -> Outcome<Preview> {
        let scope = self.world.scope();
        preview(
            &PreviewRequest {
                scope: &scope,
                line_id: &self.line,
                session_id: &self.session,
                card_root: self.card,
                card: card_details(self.card_id, self.firmware),
                layout: layout(self.firmware),
                request: DiscoveryRequest::default(),
                reference: self.reference.then_some(&self.world.reference),
                gamer_id: &self.gamer,
                gamer_source: GamerSource::Assigned,
            },
            &|| Ok(()),
        )
    }
    fn ok(&self) -> Preview {
        let reviewed = self.preview().unwrap();
        assert_eq!(reviewed.preview.blocked, None, "{:#?}", reviewed.preview);
        reviewed
    }
    fn blocked(&self) -> SaveRestorePreview {
        let reviewed = self.preview().unwrap();
        assert!(reviewed.plan.is_none() && reviewed.preview.plan_id.is_none());
        assert!(reviewed.preview.blocked.is_some(), "{:#?}", reviewed.preview);
        reviewed.preview
    }
}

fn run_with(
    world: &World,
    plan: &RestorePlan,
    confirmed: bool,
    check: &dyn Fn() -> Outcome<()>,
    progress: &mut dyn FnMut(&RestoreProgress),
) -> Outcome<SaveRestoreReport> {
    run(
        &RunRequest {
            library_root: world.root(),
            library_id: LIBRARY,
            card_root: &plan.card_root,
            plan,
            cross_gamer_confirmed: confirmed,
        },
        check,
        progress,
    )
}

fn run_plan(world: &World, plan: &RestorePlan) -> Outcome<SaveRestoreReport> {
    run_with(world, plan, false, &|| Ok(()), &mut |_| {})
}

fn file<'p>(preview: &'p SaveRestorePreview, target: &str) -> &'p RestoreFilePlan {
    preview.files.iter().find(|file| file.target == target).unwrap_or_else(|| panic!("{target}: {:#?}", preview.files))
}

fn outcome(report: &SaveRestoreReport, target: &str) -> RestoreFileOutcome {
    report.files.iter().find(|file| file.target == target).unwrap().outcome
}

/// The same-card rollback: a changed save goes back to the backed-up version.
fn changed_save(world: &World) -> (tempfile::TempDir, Session) {
    let card = minui_card();
    let session = back_up_card(world, &world.riley, card.path(), CARD_A, Firmware::Minui, true);
    put(card.path(), SAVE, b"save-v2-longer");
    (card, session)
}

#[test]
fn same_card_rollback_backs_up_the_replaced_save_first() {
    let world = World::new();
    let (card, session) = changed_save(&world);
    let r = card.path();
    let leftover_name = format!("Saves/GB/.Quest.gb.sav{LEFTOVER}{}.part", Uuid::new_v4());
    put(r, &leftover_name, b"partial");
    put(r, "Saves/GB/.notes.part", b"keep");
    let reviewed = Review::new(&world, line(&world.riley, CARD_A, SAVE), &session.id, r, CARD_A, &world.riley).ok();
    let shown = &reviewed.preview;
    assert_eq!(shown.mode, Some(RestoreMode::SameLine));
    assert!(!shown.destination.cross_gamer);
    assert!(shown.evidence.iter().all(|evidence| evidence.ok));
    assert!(shown.evidence.iter().any(|evidence| evidence.label == "Same card as the backup"));
    let save = file(shown, SAVE);
    assert_eq!((save.role, save.action, save.existing_sha256.clone()), (FileRole::Primary, RestoreAction::Replace, Some(sha(b"save-v2-longer"))));
    assert_eq!(file(shown, RTC).action, RestoreAction::Unchanged);
    assert_eq!(shown.pre_restore_backup, vec![SAVE.to_owned()]);
    assert_eq!(shown.destination.rom_path.as_deref(), Some(ROM));
    assert!(shown.risks.is_empty(), "{:?}", shown.risks);
    let state = shown.related.iter().find(|related| related.path == STATE).expect("the state is related");
    assert_eq!((state.kind, state.slot.as_deref()), (SaveKind::State, Some("0")));

    let plan = reviewed.plan.unwrap();
    let mut phases = Vec::new();
    let report = run_with(&world, &plan, false, &|| Ok(()), &mut |update| phases.push(update.phase)).unwrap();
    assert_eq!(report.status, RestoreStatus::Restored, "{report:#?}");
    assert_eq!((outcome(&report, SAVE), outcome(&report, RTC)), (RestoreFileOutcome::Written, RestoreFileOutcome::Unchanged));
    assert_eq!(read(r, SAVE).unwrap(), b"save-v1");
    assert!(phases.contains(&RestorePhase::Backup) && phases.contains(&RestorePhase::Restore));
    assert!(read(r, &leftover_name).is_none(), "an earlier restore's staged copy is removed");
    assert_eq!(read(r, "Saves/GB/.notes.part").unwrap(), b"keep", "other files are left alone");

    // The pre-restore backup is a committed version 2 session of the destination gamer.
    let pre = world.sessions(&world.riley).into_iter().find(|s| s.purpose == Some(SessionPurpose::PreRestore)).unwrap();
    assert_eq!(report.pre_restore_session.as_deref(), Some(pre.id.as_str()));
    assert_eq!((pre.version, pre.restore.as_deref(), pre.card.card_id.as_str()), (2, Some(report.id.as_str()), CARD_A));
    assert_eq!(pre.entries.len(), 1);
    assert_eq!(pre.entries[0].sha256.as_deref(), Some(sha(b"save-v2-longer").as_str()));
    let stored = fs::read(world.root().join(SAVES_DIR).join(&world.riley).join("blobs").join(sha(b"save-v2-longer"))).unwrap();
    assert_eq!(stored, b"save-v2-longer");
    let raw: serde_json::Value = serde_json::from_slice(
        &fs::read(world.root().join(SAVES_DIR).join(&world.riley).join("sessions").join(format!("{}.json", pre.id))).unwrap(),
    )
    .unwrap();
    assert_eq!((raw["version"].as_u64(), raw["purpose"].as_str()), (Some(2), Some("preRestore")));
    let ordinary: serde_json::Value = serde_json::from_slice(
        &fs::read(world.root().join(SAVES_DIR).join(&world.riley).join("sessions").join(format!("{}.json", session.id))).unwrap(),
    )
    .unwrap();
    assert_eq!(ordinary["version"].as_u64(), Some(1));
    assert!(ordinary.get("purpose").is_none(), "ordinary backups stay version 1");

    // The Saves page lists the restore, the pre-restore session and the original as a version.
    let listed = overview(&world.scope()).unwrap();
    assert_eq!(listed.restores.len(), 1);
    let summary = &listed.restores[0];
    assert_eq!((summary.status, summary.mode, summary.files), (RecordedStatus::Restored, RestoreMode::SameLine, 2));
    assert_eq!((summary.gamer_id.as_str(), summary.pre_restore_session.as_deref()), (world.riley.as_str(), Some(pre.id.as_str())));
    let pre_summary = listed.sessions.iter().find(|s| s.id == pre.id).unwrap();
    assert_eq!((pre_summary.purpose, pre_summary.restore.as_deref()), (SessionPurpose::PreRestore, Some(report.id.as_str())));
    assert!(listed.sessions.iter().filter(|s| s.id != pre.id).all(|s| s.purpose == SessionPurpose::Backup && s.restore.is_none()));
    let detail = crate::saves::history::line(&world.scope(), &line(&world.riley, CARD_A, SAVE)).unwrap();
    assert_eq!(detail.versions[0].summary.sha256, sha(b"save-v2-longer"), "the replaced original stays recoverable");
    assert!(listed.issues.is_empty(), "{:?}", listed.issues);
}

#[test]
fn a_deleted_save_is_added_back_on_its_line() {
    let world = World::new();
    let card = minui_card();
    let r = card.path();
    let session = back_up_card(&world, &world.riley, r, CARD_A, Firmware::Minui, false);
    fs::remove_dir_all(r.join("Saves/GB")).unwrap();
    let reviewed = Review::new(&world, line(&world.riley, CARD_A, SAVE), &session.id, r, CARD_A, &world.riley).ok();
    assert_eq!(reviewed.preview.mode, Some(RestoreMode::SameLine));
    assert!(reviewed.preview.files.iter().all(|file| file.action == RestoreAction::Add));
    assert!(reviewed.preview.pre_restore_backup.is_empty());
    let report = run_plan(&world, &reviewed.plan.unwrap()).unwrap();
    assert_eq!((report.status, report.pre_restore_session.clone()), (RestoreStatus::Restored, None));
    assert_eq!((read(r, SAVE).unwrap(), read(r, RTC).unwrap()), (b"save-v1".to_vec(), b"clock-v1".to_vec()));
    assert!(world.sessions(&world.riley).iter().all(|s| s.purpose.is_none()), "nothing replaced, nothing backed up");
}

#[test]
fn a_battery_save_moves_to_another_card_with_the_same_verified_rom() {
    let world = World::new();
    let card_a = minui_card();
    let session = back_up_card(&world, &world.riley, card_a.path(), CARD_A, Firmware::Minui, true);
    let saved = session.entries.iter().find(|entry| entry.path == SAVE).unwrap();
    assert!(saved.rom_identity.is_some(), "the fixture records a verified identity");
    let card_b = fixture();
    let b = card_b.path();
    put(b, "Roms/Game Boy (GB)/Quest Renamed.gb", KNOWN);
    put(b, "Saves/GBA/Other.gba.sav", b"other");
    put(b, ".userdata/shared/GB-gambatte/Quest Renamed.gb.st9", b"auto");
    let reviewed = Review::new(&world, line(&world.riley, CARD_A, SAVE), &session.id, b, CARD_B, &world.riley).ok();
    let shown = &reviewed.preview;
    assert_eq!(shown.mode, Some(RestoreMode::SameFormat));
    assert!(shown.evidence.iter().all(|evidence| evidence.ok), "{:#?}", shown.evidence);
    assert!(shown.evidence.iter().any(|evidence| evidence.label.starts_with("Verified ROM identity: Quest (World).gb")));
    assert!(shown.evidence.iter().any(|evidence| evidence.label.starts_with("Same save format: minui-save")));
    assert_eq!(shown.destination.rom_path.as_deref(), Some("Roms/Game Boy (GB)/Quest Renamed.gb"));
    assert_eq!(shown.destination.rom_identity.as_ref().unwrap().sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
    let targets = shown.files.iter().map(|file| (file.target.as_str(), file.action)).collect::<Vec<_>>();
    assert_eq!(targets, [
        ("Saves/GB/Quest Renamed.gb.sav", RestoreAction::Add),
        ("Saves/GB/Quest Renamed.gb.rtc", RestoreAction::Add),
    ]);
    assert!(shown.related.iter().any(|related| related.auto_slot && related.kind == SaveKind::State));
    assert_eq!(shown.risks, vec![AUTO_RISK.to_owned()]);
    let report = run_plan(&world, &reviewed.plan.unwrap()).unwrap();
    assert_eq!(report.status, RestoreStatus::Restored);
    assert_eq!(read(b, "Saves/GB/Quest Renamed.gb.sav").unwrap(), b"save-v1");
    assert_eq!(read(b, "Saves/GB/Quest Renamed.gb.rtc").unwrap(), b"clock-v1");
    assert_eq!(read(b, ".userdata/shared/GB-gambatte/Quest Renamed.gb.st9").unwrap(), b"auto", "related states are never touched");
    assert!(read(card_a.path(), SAVE).is_some(), "the source card is never written");
}

#[test]
fn per_core_layouts_keep_the_source_core_folder() {
    let world = World::new();
    let card_a = fixture();
    let a = card_a.path();
    put(a, "Roms/GB/Quest.gb", KNOWN);
    put(a, "Saves/CurrentProfile/saves/Gambatte/Quest.srm", b"onion-save");
    let session = back_up_card(&world, &world.riley, a, CARD_A, Firmware::Onion, true);
    let path = "Saves/CurrentProfile/saves/Gambatte/Quest.srm";
    let card_b = fixture();
    let b = card_b.path();
    put(b, "Roms/GB/Quest (World).gb", KNOWN);
    fs::create_dir_all(b.join("Saves/CurrentProfile/saves")).unwrap();
    let id = format!("{}|{CARD_A}|current|{}", world.riley, path.to_lowercase());
    let reviewed = Review::new(&world, id, &session.id, b, CARD_B, &world.riley).firmware(Firmware::Onion).ok();
    assert_eq!(reviewed.preview.files[0].target, "Saves/CurrentProfile/saves/Gambatte/Quest (World).srm");
    assert!(reviewed.preview.evidence.iter().any(|evidence| evidence.label == "Same emulator core: Gambatte" && evidence.ok));
    let report = run_plan(&world, &reviewed.plan.unwrap()).unwrap();
    assert_eq!(report.status, RestoreStatus::Restored);
    assert_eq!(read(b, "Saves/CurrentProfile/saves/Gambatte/Quest (World).srm").unwrap(), b"onion-save");
}

#[test]
fn a_cross_gamer_restore_needs_confirmation_and_backs_up_for_the_destination_gamer() {
    let world = World::new();
    let card_a = minui_card();
    let session = back_up_card(&world, &world.riley, card_a.path(), CARD_A, Firmware::Minui, true);
    let card_b = fixture();
    let b = card_b.path();
    put(b, "Roms/Game Boy (GB)/Quest.gb", KNOWN);
    put(b, SAVE, b"sams-save");
    let reviewed = Review::new(&world, line(&world.riley, CARD_A, SAVE), &session.id, b, CARD_B, &world.sam).ok();
    assert!(reviewed.preview.destination.cross_gamer);
    assert_eq!((reviewed.preview.source.gamer.name.as_str(), reviewed.preview.destination.gamer.name.as_str()), ("Riley", "Sam"));
    assert_eq!(file(&reviewed.preview, SAVE).action, RestoreAction::Replace);
    let plan = reviewed.plan.unwrap();
    let before = contents(b);
    let refused = run_plan(&world, &plan).unwrap_err();
    assert_eq!(refused, "Confirm restoring Riley's save for Sam.");
    assert_eq!(contents(b), before);

    let report = run_with(&world, &plan, true, &|| Ok(()), &mut |_| {}).unwrap();
    assert_eq!(report.status, RestoreStatus::Restored);
    assert_eq!(read(b, SAVE).unwrap(), b"save-v1");
    let pre = world.sessions(&world.sam).into_iter().find(|s| s.purpose == Some(SessionPurpose::PreRestore)).unwrap();
    assert_eq!((pre.gamer_id.as_str(), pre.card.card_id.as_str()), (world.sam.as_str(), CARD_B));
    assert_eq!(pre.entries[0].sha256.as_deref(), Some(sha(b"sams-save").as_str()));
    assert!(world.sessions(&world.riley).iter().all(|s| s.purpose.is_none()), "the source gamer gets nothing");
    assert!(world.restores_dir(&world.sam).join(format!("{}.json", report.id)).exists());
    assert!(!world.restores_dir(&world.riley).exists());
    let listed = overview(&world.scope()).unwrap();
    assert_eq!((listed.restores[0].gamer_id.as_str(), listed.restores[0].source_gamer_id.as_str()), (world.sam.as_str(), world.riley.as_str()));
}

#[test]
fn incompatible_restores_are_refused_without_a_plan() {
    let world = World::new();
    let card_a = minui_card();
    let r = card_a.path();
    put(r, AUTO_STATE, b"auto");
    let session = back_up_card(&world, &world.riley, r, CARD_A, Firmware::Minui, true);
    let card_b = fixture();
    let b = card_b.path();
    put(b, "Roms/Game Boy (GB)/Quest.gb", b"xyz");
    put(b, SAVE, b"keep");

    // A save state never leaves its card.
    let blocked = Review::new(&world, line(&world.riley, CARD_A, STATE), &session.id, b, CARD_B, &world.riley).blocked();
    assert_eq!((blocked.blocked.as_deref(), blocked.mode), (Some(STATE_MOVE), Some(RestoreMode::SameFormat)));
    // A different revision (same name, other bytes) is refused.
    let id = line(&world.riley, CARD_A, SAVE);
    let blocked = Review::new(&world, id.clone(), &session.id, b, CARD_B, &world.riley).blocked();
    assert_eq!(blocked.blocked.as_deref(), Some(DIFFERENT_REVISION));
    assert!(blocked.evidence.iter().any(|evidence| !evidence.ok));
    // No copy at all.
    fs::remove_file(b.join("Roms/Game Boy (GB)/Quest.gb")).unwrap();
    put(b, "Roms/Game Boy (GB)/Another.gb", b"zzz");
    let blocked = Review::new(&world, id.clone(), &session.id, b, CARD_B, &world.riley).blocked();
    assert_eq!(blocked.blocked.as_deref(), Some("The destination card has no verified copy of Quest (World).gb."));
    // Two verified copies make the destination unclear.
    put(b, "Roms/Game Boy (GB)/One.gb", KNOWN);
    put(b, "Roms/Game Boy (GB)/Two.gb", KNOWN);
    let blocked = Review::new(&world, id.clone(), &session.id, b, CARD_B, &world.riley).blocked();
    assert!(blocked.blocked.unwrap().contains("more than one verified copy"));
    fs::remove_file(b.join("Roms/Game Boy (GB)/Two.gb")).unwrap();
    // Without reference data nothing can be verified.
    let mut no_reference = Review::new(&world, id.clone(), &session.id, b, CARD_B, &world.riley);
    no_reference.reference = false;
    assert_eq!(no_reference.blocked().blocked.as_deref(), Some(NO_REFERENCE));
    // A different save format (TortOS) has no validated mapping.
    let tortos = fixture();
    let t = tortos.path();
    put(t, "Roms/Game Boy/Quest.gb", KNOWN);
    fs::create_dir_all(t.join("Saves")).unwrap();
    let blocked = Review::new(&world, id, &session.id, t, CARD_B, &world.riley).firmware(Firmware::Tortos).blocked();
    assert_eq!(blocked.blocked.as_deref(), Some("No validated save format mapping exists from MinUI to TortOS."));
    assert_eq!(read(b, SAVE).unwrap(), b"keep", "refused reviews never write");
}

#[test]
fn an_unverified_save_cannot_move_between_cards() {
    let world = World::new();
    let card_a = minui_card();
    let session = back_up_card(&world, &world.riley, card_a.path(), CARD_A, Firmware::Minui, false);
    let card_b = fixture();
    put(card_b.path(), "Roms/Game Boy (GB)/Quest.gb", KNOWN);
    let blocked =
        Review::new(&world, line(&world.riley, CARD_A, SAVE), &session.id, card_b.path(), CARD_B, &world.riley).blocked();
    assert_eq!(blocked.blocked.as_deref(), Some(NO_IDENTITY));
}

#[test]
fn a_state_restores_on_its_own_line_with_the_core_version_risk() {
    let world = World::new();
    let card = minui_card();
    let r = card.path();
    let session = back_up_card(&world, &world.riley, r, CARD_A, Firmware::Minui, false);
    put(r, STATE, b"state-later");
    put(r, AUTO_STATE, b"auto");
    let reviewed = Review::new(&world, line(&world.riley, CARD_A, STATE), &session.id, r, CARD_A, &world.riley).ok();
    assert_eq!(reviewed.preview.mode, Some(RestoreMode::SameLine));
    assert!(reviewed.preview.risks.contains(&STATE_RISK.to_owned()));
    assert!(reviewed.preview.risks.contains(&AUTO_RISK.to_owned()));
    let preview_file = ".userdata/shared/.minui/GB/Quest.gb.0.bmp";
    assert_eq!(file(&reviewed.preview, preview_file).role, FileRole::Companion);
    let report = run_plan(&world, &reviewed.plan.unwrap()).unwrap();
    assert_eq!(report.status, RestoreStatus::Restored);
    assert_eq!(read(r, STATE).unwrap(), b"state-0");
    assert_eq!(read(r, AUTO_STATE).unwrap(), b"auto");
}

#[test]
fn a_changed_destination_after_review_writes_nothing() {
    let world = World::new();
    let (card, session) = changed_save(&world);
    let r = card.path();
    let id = line(&world.riley, CARD_A, SAVE);
    let plan = Review::new(&world, id.clone(), &session.id, r, CARD_A, &world.riley).ok().plan.unwrap();
    put(r, SAVE, b"played-again");
    let before = contents(r);
    assert_eq!(run_plan(&world, &plan).unwrap_err(), CARD_CHANGED);
    assert_eq!(contents(r), before);
    assert!(world.sessions(&world.riley).iter().all(|s| s.purpose.is_none()));
    assert!(!world.restores_dir(&world.riley).exists());

    // A file that appears where the review planned an addition is refused too.
    fs::remove_file(r.join(SAVE)).unwrap();
    let plan = Review::new(&world, id, &session.id, r, CARD_A, &world.riley).ok().plan.unwrap();
    put(r, SAVE, b"new-game");
    let before = contents(r);
    assert_eq!(run_plan(&world, &plan).unwrap_err(), CARD_CHANGED);
    assert_eq!(contents(r), before);
}

#[test]
fn a_damaged_source_copy_is_refused() {
    let world = World::new();
    let (card, session) = changed_save(&world);
    let r = card.path();
    let id = line(&world.riley, CARD_A, SAVE);
    let plan = Review::new(&world, id.clone(), &session.id, r, CARD_A, &world.riley).ok().plan.unwrap();
    let blob = world.root().join(SAVES_DIR).join(&world.riley).join("blobs").join(sha(b"save-v1"));
    fs::write(&blob, b"save-v9").unwrap();
    let before = contents(r);
    assert!(run_plan(&world, &plan).unwrap_err().contains("damaged or missing"));
    assert_eq!(contents(r), before);
    let blocked = Review::new(&world, id, &session.id, r, CARD_A, &world.riley).blocked();
    assert!(blocked.blocked.unwrap().contains("damaged or missing"));
}

#[test]
fn an_uncommittable_pre_restore_backup_leaves_the_card_untouched() {
    let world = World::new();
    let (card, session) = changed_save(&world);
    let r = card.path();
    let id = line(&world.riley, CARD_A, SAVE);
    let plan = Review::new(&world, id.clone(), &session.id, r, CARD_A, &world.riley).ok().plan.unwrap();
    let before = contents(r);
    inject("manifest-publish", 0);
    let error = run_plan(&world, &plan).unwrap_err();
    assert!(error.contains("pre-restore backup could not be saved") && error.contains("Nothing was written to the card"), "{error}");
    assert_eq!(contents(r), before);
    assert!(world.sessions(&world.riley).iter().all(|s| s.purpose.is_none()));
    assert!(!world.restores_dir(&world.riley).exists());

    // The pending record must be saved before any card write, too.
    let plan = Review::new(&world, id, &session.id, r, CARD_A, &world.riley).ok().plan.unwrap();
    inject("restore-record", 0);
    let error = run_plan(&world, &plan).unwrap_err();
    assert!(error.contains("restore record could not be saved") && error.contains("Nothing was written"), "{error}");
    assert_eq!(contents(r), before);
}

/// Both files of the group differ from the version, so both are replaced.
fn changed_group(world: &World) -> (tempfile::TempDir, RestorePlan) {
    let (card, session) = changed_save(world);
    put(card.path(), RTC, b"clock-v2");
    let plan = Review::new(world, line(&world.riley, CARD_A, SAVE), &session.id, card.path(), CARD_A, &world.riley)
        .ok()
        .plan
        .unwrap();
    assert_eq!(plan.targets(), vec![SAVE.to_owned(), RTC.to_owned()]);
    (card, plan)
}

#[test]
fn a_full_disk_mid_group_rolls_back_every_write() {
    let world = World::new();
    let (card, plan) = changed_group(&world);
    let r = card.path();
    let before = contents(r);
    inject("restore-write", 1);
    let report = run_plan(&world, &plan).unwrap();
    assert_eq!(report.status, RestoreStatus::RolledBack, "{report:#?}");
    assert_eq!((outcome(&report, SAVE), outcome(&report, RTC)), (RestoreFileOutcome::RolledBack, RestoreFileOutcome::NotWritten));
    assert!(report.files[1].message.as_deref().unwrap().contains("not enough space"));
    assert!(report.message.as_deref().unwrap().contains("put back"));
    assert_eq!(contents(r), before, "the originals are byte-identical");
    let listed = overview(&world.scope()).unwrap();
    assert_eq!(listed.restores[0].status, RecordedStatus::RolledBack);
}

#[test]
fn an_unplugged_card_or_cancellation_between_files_rolls_back() {
    for stop in ["The selected SD card changed. Refresh the drive list.", "Save restore cancelled."] {
        let world = World::new();
        let (card, plan) = changed_group(&world);
        let r = card.path().to_owned();
        let before = contents(&r);
        // Stops as soon as the first file holds the restored bytes.
        let check = || if read(&r, SAVE).as_deref() == Some(b"save-v1") { Err(stop.to_owned()) } else { Ok(()) };
        let report = run_with(&world, &plan, false, &check, &mut |_| {}).unwrap();
        assert_eq!(report.status, RestoreStatus::RolledBack, "{report:#?}");
        assert!(report.message.as_deref().unwrap().contains(stop));
        assert_eq!(contents(&r), before);
    }

    // Cancelled before the first write: nothing changes.
    let world = World::new();
    let (card, plan) = changed_group(&world);
    let before = contents(card.path());
    let writing = Cell::new(false);
    let check = || if writing.get() { Err("Save restore cancelled.".to_owned()) } else { Ok(()) };
    let report = run_with(&world, &plan, false, &check, &mut |update| {
        if update.phase == RestorePhase::Restore {
            writing.set(true);
        }
    })
    .unwrap();
    assert_eq!(report.status, RestoreStatus::RolledBack);
    assert!(report.files.iter().all(|file| file.outcome == RestoreFileOutcome::NotWritten));
    assert!(report.message.unwrap().contains("Nothing on the card changed"));
    assert_eq!(contents(card.path()), before);
}

#[test]
fn a_failed_rollback_is_reported_with_the_pre_restore_session() {
    let world = World::new();
    let (card, plan) = changed_group(&world);
    inject("restore-write", 1);
    inject("rollback-publish", 0);
    let report = run_plan(&world, &plan).unwrap();
    assert_eq!(report.status, RestoreStatus::Failed, "{report:#?}");
    assert_eq!(outcome(&report, SAVE), RestoreFileOutcome::Failed);
    let session = report.pre_restore_session.clone().unwrap();
    let message = report.message.unwrap();
    assert!(message.contains(SAVE) && message.contains(&session) && message.contains("Riley"), "{message}");
    assert_eq!(read(card.path(), SAVE).unwrap(), b"save-v1", "the restored file stays when it cannot be undone");
    assert_eq!(read(card.path(), RTC).unwrap(), b"clock-v2");
    let pre = world.sessions(&world.riley).into_iter().find(|s| s.id == session).unwrap();
    assert!(pre.entries.iter().any(|entry| entry.path == SAVE && entry.sha256.as_deref() == Some(sha(b"save-v2-longer").as_str())));
    assert_eq!(overview(&world.scope()).unwrap().restores[0].status, RecordedStatus::Failed);
}

#[test]
fn an_added_file_is_removed_on_rollback() {
    let world = World::new();
    let card = minui_card();
    let r = card.path();
    let session = back_up_card(&world, &world.riley, r, CARD_A, Firmware::Minui, false);
    fs::remove_dir_all(r.join("Saves/GB")).unwrap();
    let before = contents(r);
    let plan = Review::new(&world, line(&world.riley, CARD_A, SAVE), &session.id, r, CARD_A, &world.riley).ok().plan.unwrap();
    inject("restore-publish", 1);
    let report = run_plan(&world, &plan).unwrap();
    assert_eq!(report.status, RestoreStatus::RolledBack, "{report:#?}");
    assert_eq!(contents(r), before, "added files and created folders are removed");
}

#[test]
fn identical_contents_write_nothing() {
    let world = World::new();
    let card = minui_card();
    let r = card.path();
    let session = back_up_card(&world, &world.riley, r, CARD_A, Firmware::Minui, false);
    let reviewed = Review::new(&world, line(&world.riley, CARD_A, SAVE), &session.id, r, CARD_A, &world.riley).ok();
    assert!(reviewed.preview.files.iter().all(|file| file.action == RestoreAction::Unchanged));
    let before = contents(r);
    let report = run_plan(&world, &reviewed.plan.unwrap()).unwrap();
    assert_eq!(report.status, RestoreStatus::Unchanged);
    assert!(report.files.iter().all(|file| file.outcome == RestoreFileOutcome::Unchanged));
    assert_eq!(contents(r), before);
    assert_eq!(world.sessions(&world.riley).len(), 1);
    assert!(!world.restores_dir(&world.riley).exists());
}

#[test]
fn links_hard_links_and_escapes_are_refused() {
    let world = World::new();
    let (card, session) = changed_save(&world);
    let r = card.path();
    let id = line(&world.riley, CARD_A, SAVE);

    // A hard link to the target is never replaced.
    fs::hard_link(r.join(SAVE), r.join("elsewhere.sav")).unwrap();
    let blocked = Review::new(&world, id.clone(), &session.id, r, CARD_A, &world.riley).blocked();
    assert!(blocked.blocked.unwrap().contains("hard link"));
    fs::remove_file(r.join("elsewhere.sav")).unwrap();

    // A junction in the target folder is refused.
    let outside = fixture();
    put(outside.path(), "Quest.gb.sav", b"outside");
    put(outside.path(), "Quest.gb.rtc", b"outside");
    fs::remove_dir_all(r.join("Saves/GB")).unwrap();
    let output = std::process::Command::new("cmd.exe")
        .args(["/D", "/C", "mklink", "/J"])
        .arg(r.join("Saves").join("GB").to_str().unwrap().replace('/', "\\"))
        .arg(outside.path().to_str().unwrap().replace('/', "\\"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let before = contents(outside.path());
    let blocked = Review::new(&world, id, &session.id, r, CARD_A, &world.riley).blocked();
    assert!(blocked.blocked.unwrap().contains("link or reparse point"));
    assert_eq!(contents(outside.path()), before);

    // Paths outside the location root, or unsafe, are refused by the probe.
    let none = || Ok(());
    for target in ["Other/Quest.gb.sav", "Saves/../Quest.gb.sav", "Saves/.romnomicon/x.sav", "Saves"] {
        let reason = probe(r, "Saves", target, &none).unwrap().unwrap_err();
        assert!(reason.contains("cannot be written safely"), "{target}: {reason}");
    }
    assert_eq!(below("Saves", "saves/GB/a.sav"), Some("GB/a.sav"));
    assert_eq!(below("Saves/GB", "Saves/GBA/a.sav"), None);
}

#[test]
fn leftover_names_match_only_restore_copies() {
    let id = Uuid::new_v4();
    assert!(leftover(&format!(".Quest.gb.sav{LEFTOVER}{id}.part")));
    assert!(!leftover(&format!("Quest.gb.sav{LEFTOVER}{id}.part")));
    assert!(!leftover(&format!(".Quest.gb.sav{LEFTOVER}not-a-uuid.part")));
    assert!(!leftover(&format!(".{LEFTOVER}{id}.part")));
    assert!(!leftover(&format!("{id}.part")));
}

#[test]
fn a_restore_without_a_result_is_listed_as_incomplete() {
    let world = World::new();
    let (card, session) = changed_save(&world);
    let plan = Review::new(&world, line(&world.riley, CARD_A, SAVE), &session.id, card.path(), CARD_A, &world.riley)
        .ok()
        .plan
        .unwrap();
    inject("restore-result", 0);
    let report = run_plan(&world, &plan).unwrap();
    assert_eq!(report.status, RestoreStatus::Restored);
    assert!(report.message.unwrap().contains("incomplete"));
    let listed = overview(&world.scope()).unwrap();
    assert_eq!((listed.restores[0].status, listed.restores[0].finished_at.clone()), (RecordedStatus::Incomplete, None));

    // Stray, newer and invalid records are reported and preserved.
    let dir = world.restores_dir(&world.riley);
    fs::write(dir.join("notes.txt"), b"x").unwrap();
    fs::write(dir.join(format!("{}.json", Uuid::new_v4())), br#"{"format":"ROMnomicon-SaveRestore","version":5}"#).unwrap();
    fs::write(dir.join(format!("{}.json", Uuid::new_v4())), br#"{"format":"ROMnomicon-SaveRestore","version":1}"#).unwrap();
    fs::write(dir.join(format!("{}.result.json", Uuid::new_v4())), b"{}").unwrap();
    let listed = overview(&world.scope()).unwrap();
    assert_eq!(listed.restores.len(), 1);
    for expected in ["not a ROMnomicon restore record", "newer ROMnomicon", "is invalid", "has no restore record"] {
        assert!(listed.issues.iter().any(|issue| issue.contains(expected)), "{expected}: {:?}", listed.issues);
    }
}

#[test]
fn session_versions_one_and_two_are_read_and_newer_ones_skipped() {
    let world = World::new();
    let card = minui_card();
    let session = back_up_card(&world, &world.riley, card.path(), CARD_A, Firmware::Minui, false);
    let dir = world.root().join(SAVES_DIR).join(&world.riley).join("sessions");
    let write = |version: u64, purpose: Option<&str>, restore: Option<String>| {
        let mut value = serde_json::to_value(&session).unwrap();
        let id = Uuid::new_v4().to_string();
        value["id"] = id.clone().into();
        value["version"] = version.into();
        if let Some(purpose) = purpose {
            value["purpose"] = purpose.into();
        }
        if let Some(restore) = restore {
            value["restore"] = restore.into();
        }
        fs::write(dir.join(format!("{id}.json")), serde_json::to_vec(&value).unwrap()).unwrap();
        id
    };
    let pre = write(2, Some("preRestore"), Some(Uuid::new_v4().to_string()));
    let plain_v2 = write(2, Some("backup"), None);
    write(3, Some("preRestore"), None);
    write(1, Some("preRestore"), Some(Uuid::new_v4().to_string()));
    write(2, None, None);
    let (sessions, issues) = load_sessions(world.root(), &world.riley).unwrap();
    let ids = sessions.iter().map(|s| s.id.as_str()).collect::<BTreeSet<_>>();
    assert!(ids.contains(session.id.as_str()) && ids.contains(pre.as_str()) && ids.contains(plain_v2.as_str()));
    assert_eq!(sessions.len(), 3);
    assert_eq!(issues.iter().filter(|issue| issue.contains("newer ROMnomicon")).count(), 1);
    assert_eq!(issues.iter().filter(|issue| issue.contains("is invalid")).count(), 2, "{issues:?}");
}

#[test]
fn archived_or_unknown_destination_gamers_are_refused() {
    let world = World::new();
    let card = minui_card();
    let session = back_up_card(&world, &world.riley, card.path(), CARD_A, Firmware::Minui, false);
    let id = line(&world.riley, CARD_A, SAVE);
    let unknown = Review::new(&world, id.clone(), &session.id, card.path(), CARD_A, &Uuid::new_v4().to_string());
    assert!(unknown.preview().err().unwrap().contains("not in this library"));
    let plan = Review::new(&world, id.clone(), &session.id, card.path(), CARD_A, &world.sam).ok().plan.unwrap();
    set_archived(world.root(), LIBRARY, &world.sam, true).unwrap();
    assert!(Review::new(&world, id, &session.id, card.path(), CARD_A, &world.sam).preview().err().unwrap().contains("archived"));
    assert!(run_with(&world, &plan, true, &|| Ok(()), &mut |_| {}).unwrap_err().contains("archived"));
}

#[test]
fn the_pre_restore_space_check_counts_the_files_on_the_card() {
    let file = |size| Existing::File { size, sha256: String::new(), modified_ms: None };
    assert_eq!(existing_bytes(&[file(32_768), file(0), Existing::Absent]), 32_769);
}
