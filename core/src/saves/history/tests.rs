//! Saves page tests. Cards and libraries are synthetic fixtures: tiny
//! placeholder files named like firmware output, never real saves or ROMs.
use super::*;
use crate::gamers::{create_gamer, set_archived, GamerDraft, CATALOG_FILE};
use crate::saves::backup::{back_up, inject, BackupRequest, GamerSource};
use crate::saves::{discover, CardLayout, Discovery, DiscoveryRequest};
use sha2::{Digest, Sha256};
use std::time::SystemTime;

const LIBRARY: &str = "6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111";
const CARD_A: &str = "cc321f17-b8d6-4815-abd6-6f767c35ec83";
const CARD_B: &str = "8d0c6a52-3e1f-4b7a-9c2d-5f6e7a8b9c0d";

const SAVE: &str = "Saves/GB/Quest.gb.sav";
const RTC: &str = "Saves/GB/Quest.gb.rtc";
const HOMEBREW: &str = "Saves/GB/Pocket Garden.gb.sav";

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

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

struct Library {
    dir: tempfile::TempDir,
    riley: String,
    sam: String,
    roms: Vec<AvailableRom>,
    registered: BTreeSet<String>,
}

impl Library {
    fn new() -> Self {
        let dir = fixture();
        let draft = |name: &str| GamerDraft { name: name.into(), color: None, avatar: None };
        let (_, riley) = create_gamer(dir.path(), LIBRARY, &draft("Riley")).unwrap();
        let (_, sam) = create_gamer(dir.path(), LIBRARY, &draft("Sam")).unwrap();
        let roms = vec![AvailableRom { rom: rom("gb", "Quest (World).gb"), sha1: None }];
        Self { dir, riley, sam, roms, registered: BTreeSet::from([CARD_A.to_owned()]) }
    }
    fn root(&self) -> &Path {
        self.dir.path()
    }
    fn scope(&self) -> Scope<'_> {
        Scope { library_root: self.root(), library_id: LIBRARY, roms: &self.roms, registered: &self.registered }
    }
    fn gamer_dir(&self, gamer: &str) -> PathBuf {
        self.root().join(SAVES_DIR).join(gamer)
    }
    fn edits(&self, gamer: &str) -> usize {
        fs::read_dir(self.gamer_dir(gamer).join("edits")).map(|dir| dir.count()).unwrap_or(0)
    }
    fn overview(&self) -> SavesOverview {
        overview(&self.scope()).unwrap()
    }
}

fn rom(system: &str, path: &str) -> LibraryRom {
    LibraryRom { system: system.into(), path: path.into() }
}

/// A MinUI card with a save and RTC (one group) and an unmatched homebrew save.
fn minui_card() -> tempfile::TempDir {
    let card = fixture();
    let r = card.path();
    put(r, "Roms/Game Boy (GB)/Quest.gb", b"rom");
    put(r, SAVE, b"save-v1");
    put(r, RTC, b"clock");
    put(r, HOMEBREW, b"garden");
    card
}

fn discovered(card: &Path) -> Discovery {
    let layout = CardLayout {
        firmware: Some(Firmware::Minui),
        firmware_version: Some("MinUI-20251127-1".into()),
        ..CardLayout::default()
    };
    discover(card, &layout, &DiscoveryRequest::default(), None, &|| Ok(())).unwrap()
}

fn source(card_id: &str, name: &str) -> SourceCard {
    SourceCard {
        card_id: card_id.into(),
        name: name.into(),
        device: Some("Miyoo Mini Plus".into()),
        firmware: Some(Firmware::Minui),
        firmware_version: Some("MinUI-20251127-1".into()),
        slot: Some(CardSlot::Single),
    }
}

fn select(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

fn run_found(library: &Library, gamer: &str, card: &Path, card_id: &str, found: &Discovery, paths: &[&str]) -> Session {
    // Keeps session times distinct, as real backups are.
    std::thread::sleep(std::time::Duration::from_millis(3));
    let selected = select(paths);
    let request = BackupRequest {
        library_root: library.root(),
        library_id: LIBRARY,
        gamer_id: gamer,
        gamer_source: GamerSource::Assigned,
        card_root: card,
        card: source(card_id, if card_id == CARD_A { "Card A" } else { "Card B" }),
        discovery: found,
        selected: &selected,
    };
    back_up(&request, &|| Ok(()), &mut |_| {}).unwrap()
}

fn run(library: &Library, gamer: &str, card: &Path, card_id: &str, paths: &[&str]) -> Session {
    run_found(library, gamer, card, card_id, &discovered(card), paths)
}

fn find<'o>(overview: &'o SavesOverview, gamer: &str, card: &str, path: &str) -> &'o SaveLine {
    overview
        .lines
        .iter()
        .find(|line| line.gamer_id == gamer && line.card_id == card && line.path == path)
        .unwrap_or_else(|| panic!("no line for {path}: {:#?}", overview.lines))
}

fn ids(detail: &SaveLineDetail) -> Vec<&str> {
    detail.versions.iter().map(|version| version.summary.session_id.as_str()).collect()
}

/// Every path, size and modification time below `root`, to prove nothing was written.
fn snapshot(root: &Path) -> Vec<(String, u64, SystemTime)> {
    let mut out = Vec::new();
    let mut queue = vec![root.to_path_buf()];
    while let Some(folder) = queue.pop() {
        for item in fs::read_dir(&folder).unwrap() {
            let item = item.unwrap();
            let meta = fs::symlink_metadata(item.path()).unwrap();
            out.push((item.path().display().to_string(), meta.len(), meta.modified().unwrap()));
            if meta.is_dir() {
                queue.push(item.path());
            }
        }
    }
    out.sort();
    out
}

/// Writes a copy of `base` (a later session) whose primary save carries a verified identity.
fn verified_session(library: &Library, base: &Session, identity: &RomIdentity) -> Session {
    let mut session = base.clone();
    session.id = Uuid::new_v4().to_string();
    session.finished_ms += 1_000;
    for entry in session.entries.iter_mut().filter(|entry| entry.path == SAVE) {
        entry.rom_identity = Some(identity.clone());
        entry.rom_status = MatchStatus::Matched;
    }
    let path = library.gamer_dir(&base.gamer_id).join("sessions").join(format!("{}.json", session.id));
    fs::write(path, serde_json::to_vec_pretty(&session).unwrap()).unwrap();
    session
}

fn identity() -> RomIdentity {
    RomIdentity {
        system: "gb".into(),
        reference_name: "Quest (World)".into(),
        sha1: "0123456789abcdef0123456789abcdef01234567".into(),
        provider: "No-Intro".into(),
        snapshot: "synthetic".into(),
    }
}

#[test]
fn versions_follow_distinct_contents_and_flag_returning_saves() {
    let library = Library::new();
    let card = minui_card();
    let gamer = library.riley.clone();
    let first = run(&library, &gamer, card.path(), CARD_A, &[SAVE]);
    let same = run(&library, &gamer, card.path(), CARD_A, &[SAVE]);
    put(card.path(), SAVE, b"save-v2");
    let changed = run(&library, &gamer, card.path(), CARD_A, &[SAVE]);
    put(card.path(), SAVE, b"save-v1");
    let reverted = run(&library, &gamer, card.path(), CARD_A, &[SAVE]);

    let overview = library.overview();
    assert_eq!(overview.state, OverviewState::Ready);
    assert_eq!(overview.lines.len(), 1, "the RTC travels with its save: {:#?}", overview.lines);
    let line = find(&overview, &gamer, CARD_A, SAVE);
    assert_eq!((line.versions, line.pinned, line.missing), (3, 0, false));
    assert_eq!(line.latest.session_id, reverted.id);
    assert_eq!(line.last_seen_at, reverted.finished_at);
    assert_eq!(line.title, line.name, "no identity or association");
    assert_eq!(line.library_rom, None);
    assert_eq!(line.id, format!("{gamer}|{CARD_A}|-|{}", SAVE.to_lowercase()));
    assert_eq!(overview.sessions.len(), 4);
    assert_eq!(overview.sessions[0].id, reverted.id, "newest first");

    let detail = super::line(&library.scope(), &line.id).unwrap();
    assert_eq!(ids(&detail), vec![reverted.id.as_str(), changed.id.as_str(), first.id.as_str()]);
    assert_eq!(detail.removed, 0);
    let [newest, middle, oldest] = &detail.versions[..] else { panic!() };
    assert_eq!((oldest.outcome, oldest.reused_contents), (VersionOutcome::New, false));
    assert_eq!(oldest.seen_until, same.finished_at, "an unchanged capture extends the version");
    assert_eq!((middle.outcome, middle.reused_contents), (VersionOutcome::Changed, false));
    assert_eq!((newest.outcome, newest.reused_contents), (VersionOutcome::Changed, true), "A -> B -> A");
    assert!(newest.latest && !middle.latest && !oldest.latest);
    assert_eq!(newest.summary.sha256, sha(b"save-v1"));
    assert_eq!(newest.summary.size, 7);
    assert_eq!(newest.rule_label.as_deref(), Some(first.rule.as_ref().unwrap().label.as_str()));
    assert_eq!(newest.companions.len(), 1);
    assert_eq!((newest.companions[0].path.as_str(), newest.companions[0].sha256.clone()), (RTC, sha(b"clock")));

    // The wire shape is camelCase with nulls, not omitted fields.
    let json = serde_json::to_value(&detail).unwrap();
    let version = &json["versions"][0];
    for key in ["sessionId", "capturedAt", "capturedMs", "modifiedMs", "seenUntil", "reusedContents", "ruleLabel"] {
        assert!(version.get(key).is_some(), "{key} in {version}");
    }
    assert!(version["label"].is_null() && version.get("path").is_none());
    assert!(json["line"]["association"].is_null() && json["line"]["libraryRom"].is_null());
}

#[test]
fn orphan_companions_form_lines_and_missing_files_are_flagged() {
    let library = Library::new();
    let card = minui_card();
    let gamer = library.riley.clone();
    run(&library, &gamer, card.path(), CARD_A, &[SAVE, HOMEBREW]);
    fs::remove_file(card.path().join(HOMEBREW)).unwrap();
    // The save disappears after the review, so only its RTC is captured.
    let found = discovered(card.path());
    fs::remove_file(card.path().join(SAVE)).unwrap();
    let orphan = run_found(&library, &gamer, card.path(), CARD_A, &found, &[SAVE]);

    let overview = library.overview();
    assert!(find(&overview, &gamer, CARD_A, HOMEBREW).missing, "kept, flagged missing");
    assert_eq!(find(&overview, &gamer, CARD_A, HOMEBREW).versions, 1);
    let save = find(&overview, &gamer, CARD_A, SAVE);
    assert!(!save.missing, "a failed capture is not a missing file");
    let rtc = find(&overview, &gamer, CARD_A, RTC);
    assert_eq!((rtc.versions, rtc.latest.session_id.as_str()), (1, orphan.id.as_str()));
    assert_eq!(overview.lines.len(), 3);
    assert_eq!(overview.lines[0].latest.session_id, orphan.id, "newest lines first");
}

#[test]
fn gamers_and_divergent_cards_keep_separate_lines() {
    let library = Library::new();
    let (a, b) = (minui_card(), minui_card());
    put(b.path(), SAVE, b"other-card-progress");
    run(&library, &library.riley, a.path(), CARD_A, &[SAVE]);
    run(&library, &library.sam, a.path(), CARD_A, &[SAVE]);
    run(&library, &library.riley, b.path(), CARD_B, &[SAVE]);
    set_archived(library.root(), LIBRARY, &library.sam, true).unwrap();

    let overview = library.overview();
    assert_eq!(overview.lines.len(), 3);
    let riley_a = find(&overview, &library.riley, CARD_A, SAVE);
    let riley_b = find(&overview, &library.riley, CARD_B, SAVE);
    let sam_a = find(&overview, &library.sam, CARD_A, SAVE);
    assert_ne!(riley_a.latest.sha256, riley_b.latest.sha256);
    assert_eq!((riley_a.versions, riley_b.versions, sam_a.versions), (1, 1, 1));
    assert_ne!(riley_a.id, sam_a.id);
    let gamers = overview.gamers.iter().map(|g| (g.name.as_str(), g.archived)).collect::<Vec<_>>();
    assert_eq!(gamers, vec![("Riley", false), ("Sam", true)], "catalog order, archived kept");
    let cards = overview.cards.iter().map(|c| (c.card_id.as_str(), c.name.as_str(), c.registered)).collect::<Vec<_>>();
    assert_eq!(cards, vec![(CARD_A, "Card A", true), (CARD_B, "Card B", false)]);
}

#[test]
fn notes_and_pins_are_append_only_and_the_last_wins() {
    let library = Library::new();
    let card = minui_card();
    let gamer = library.riley.clone();
    let first = run(&library, &gamer, card.path(), CARD_A, &[SAVE]);
    put(card.path(), SAVE, b"save-v2");
    run(&library, &gamer, card.path(), CARD_A, &[SAVE]);
    let id = find(&library.overview(), &gamer, CARD_A, SAVE).id.clone();
    let scope = library.scope();
    let edit = |label: Option<&str>, note: Option<&str>, pinned| SaveVersionEdit {
        label: label.map(str::to_owned),
        note: note.map(str::to_owned),
        pinned,
    };
    // A leftover staging copy is cleared by the next write.
    let leftover = library.gamer_dir(&gamer).join("staging").join(format!("{}.part", Uuid::new_v4()));
    fs::write(&leftover, b"partial").unwrap();

    let detail = annotate(&scope, &id, &first.id, &edit(Some("  Before the boss "), Some("Full items"), true)).unwrap();
    let version = detail.versions.iter().find(|v| v.summary.session_id == first.id).unwrap();
    assert_eq!((version.label.as_deref(), version.note.as_deref(), version.pinned), (Some("Before the boss"), Some("Full items"), true));
    assert_eq!(detail.line.pinned, 1);
    assert!(!leftover.exists());
    let detail = annotate(&scope, &id, &first.id, &edit(Some("   "), None, false)).unwrap();
    let version = detail.versions.iter().find(|v| v.summary.session_id == first.id).unwrap();
    assert_eq!((version.label.as_deref(), version.note.as_deref(), version.pinned), (None, None, false));
    assert_eq!(library.edits(&gamer), 2, "each edit is its own file");

    let long = "x".repeat(MAX_SAVE_LABEL + 1);
    assert!(annotate(&scope, &id, &first.id, &edit(Some(&long), None, false)).unwrap_err().contains("60 characters"));
    let exact = "é".repeat(MAX_SAVE_LABEL);
    assert!(annotate(&scope, &id, &first.id, &edit(Some(&exact), None, false)).is_ok(), "limits count characters");
    let long = "y".repeat(MAX_SAVE_NOTE + 1);
    assert!(annotate(&scope, &id, &first.id, &edit(None, Some(&long), false)).unwrap_err().contains("1000 characters"));
    let unknown = Uuid::new_v4().to_string();
    assert_eq!(annotate(&scope, &id, &unknown, &edit(None, None, true)).unwrap_err(), NOT_A_VERSION);
    let missing_line = format!("{gamer}|{CARD_B}|-|saves/gb/none.sav");
    assert_eq!(annotate(&scope, &missing_line, &first.id, &edit(None, None, true)).unwrap_err(), NOT_FOUND);
    assert_eq!(library.edits(&gamer), 3);

    // The stored record is the documented portable format.
    let dir = library.gamer_dir(&gamer).join("edits");
    let stored = fs::read_dir(&dir)
        .unwrap()
        .map(|item| serde_json::from_slice::<serde_json::Value>(&fs::read(item.unwrap().path()).unwrap()).unwrap())
        .find(|value| value["change"]["label"] == "Before the boss")
        .unwrap();
    assert_eq!((stored["format"].as_str(), stored["version"].as_u64()), (Some(EDIT_FORMAT), Some(1)));
    assert_eq!(stored["change"]["type"], "note");
    assert_eq!(stored["change"]["line"], format!("{CARD_A}|-|{}", SAVE.to_lowercase()));
    assert_eq!(stored["gamerId"], gamer.as_str());
}

#[test]
fn associations_apply_only_to_unverified_saves_and_never_change_detection() {
    let library = Library::new();
    let card = minui_card();
    let gamer = library.riley.clone();
    let first = run(&library, &gamer, card.path(), CARD_A, &[SAVE, HOMEBREW]);
    let overview = library.overview();
    let homebrew = find(&overview, &gamer, CARD_A, HOMEBREW).clone();
    let scope = library.scope();
    let quest = rom("gb", "Quest (World).gb");

    assert!(associate(&scope, &homebrew.id, None).unwrap_err().contains("no ROM association"));
    assert!(associate(&scope, &homebrew.id, Some(&rom("gb", "Unknown.gb"))).unwrap_err().contains("not available"));
    let detail = associate(&scope, &homebrew.id, Some(&quest)).unwrap();
    let association = detail.line.association.as_ref().unwrap();
    assert_eq!(association.rom, quest);
    assert_eq!((detail.line.title.as_str(), detail.line.library_rom.as_ref()), ("Quest (World)", Some(&quest)));
    assert_eq!((detail.line.name.as_str(), detail.line.rom_status), (homebrew.name.as_str(), homebrew.rom_status));
    let cleared = associate(&scope, &homebrew.id, None).unwrap();
    assert_eq!((cleared.line.association.clone(), cleared.line.title.clone()), (None, homebrew.title.clone()));

    // A verified save resolves its library ROM and refuses manual associations.
    verified_session(&library, &first, &identity());
    let save = find(&library.overview(), &gamer, CARD_A, SAVE).clone();
    assert_eq!((save.title.as_str(), save.library_rom.as_ref()), ("Quest (World)", Some(&quest)));
    assert_eq!(associate(&scope, &save.id, Some(&quest)).unwrap_err(), "This save already matches a verified ROM.");
    let mut by_hash = library.roms.clone();
    by_hash.push(AvailableRom { rom: rom("gb", "Renamed.gb"), sha1: Some(identity().sha1.to_uppercase()) });
    let scope = Scope { roms: &by_hash, ..library.scope() };
    assert_eq!(line(&scope, &save.id).unwrap().line.library_rom, Some(rom("gb", "Renamed.gb")), "SHA-1 first");
    let scope = Scope { roms: &[], ..library.scope() };
    assert_eq!(line(&scope, &save.id).unwrap().line.library_rom, None);
    // A same-named ROM whose known SHA-1 differs is another dump, not this save's ROM.
    let other_dump = [AvailableRom { rom: quest.clone(), sha1: Some("0".repeat(40)) }];
    let scope = Scope { roms: &other_dump, ..library.scope() };
    assert_eq!(line(&scope, &save.id).unwrap().line.library_rom, None);
}

#[test]
fn stray_invalid_and_newer_edits_are_reported_and_preserved() {
    let library = Library::new();
    let card = minui_card();
    let gamer = library.riley.clone();
    let first = run(&library, &gamer, card.path(), CARD_A, &[SAVE]);
    let id = find(&library.overview(), &gamer, CARD_A, SAVE).id.clone();
    let scope = library.scope();
    annotate(&scope, &id, &first.id, &SaveVersionEdit { label: Some("Kept".into()), note: None, pinned: true }).unwrap();
    let dir = library.gamer_dir(&gamer).join("edits");
    let valid = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    let mut misplaced: serde_json::Value = serde_json::from_slice(&fs::read(&valid).unwrap()).unwrap();
    misplaced["change"]["label"] = "Misplaced".into();
    let files = [
        ("notes.txt".to_owned(), b"owner notes".to_vec()),
        (format!("{}.json", Uuid::new_v4()), b"{ not json".to_vec()),
        (format!("{}.json", Uuid::new_v4()), br#"{"format":"ROMnomicon-SaveEdit","version":7}"#.to_vec()),
        (format!("{}.json", Uuid::new_v4()), serde_json::to_vec(&misplaced).unwrap()),
    ];
    for (name, bytes) in &files {
        fs::write(dir.join(name), bytes).unwrap();
    }
    // An edit for a line this library no longer derives is kept and ignored.
    let mut unknown = misplaced.clone();
    let unknown_id = Uuid::new_v4().to_string();
    unknown["id"] = unknown_id.clone().into();
    unknown["change"]["line"] = format!("{CARD_B}|-|saves/gb/gone.sav").into();
    fs::write(dir.join(format!("{unknown_id}.json")), serde_json::to_vec(&unknown).unwrap()).unwrap();

    let overview = library.overview();
    assert_eq!(overview.issues.len(), 4, "{:#?}", overview.issues);
    assert!(overview.issues.iter().any(|issue| issue.contains("newer ROMnomicon")));
    assert!(overview.issues.iter().any(|issue| issue.contains("another edit")));
    assert!(overview.issues.iter().any(|issue| issue.contains("not a ROMnomicon edit")));
    assert_eq!(overview.lines.len(), 1);
    let detail = line(&scope, &id).unwrap();
    assert_eq!(detail.versions[0].label.as_deref(), Some("Kept"));
    // Further edits still work and leave every other file untouched.
    annotate(&scope, &id, &first.id, &SaveVersionEdit::default()).unwrap();
    for (name, bytes) in &files {
        assert_eq!(&fs::read(dir.join(name)).unwrap(), bytes);
    }
}

#[test]
fn removal_keeps_the_latest_and_pinned_versions_and_revalidates() {
    let library = Library::new();
    let card = minui_card();
    let gamer = library.riley.clone();
    let v1 = run(&library, &gamer, card.path(), CARD_A, &[SAVE]);
    put(card.path(), SAVE, b"save-v2");
    let v2 = run(&library, &gamer, card.path(), CARD_A, &[SAVE]);
    put(card.path(), SAVE, b"save-v3");
    let v3 = run(&library, &gamer, card.path(), CARD_A, &[SAVE]);
    let id = find(&library.overview(), &gamer, CARD_A, SAVE).id.clone();
    let scope = library.scope();
    let pin = |session: &str, pinned| {
        annotate(&scope, &id, session, &SaveVersionEdit { label: None, note: None, pinned }).unwrap()
    };
    pin(&v2.id, true);

    let all = vec![v1.id.clone(), v2.id.clone(), v3.id.clone()];
    let preview = preview_removal(&scope, &id, &all).unwrap();
    assert_eq!(preview.line_id, id);
    assert_eq!(preview.removable.iter().map(|v| v.summary.session_id.as_str()).collect::<Vec<_>>(), vec![v1.id.as_str()]);
    let kept = preview.kept.iter().map(|k| (k.session_id.as_str(), k.reason)).collect::<Vec<_>>();
    assert_eq!(kept, vec![(v3.id.as_str(), KeptReason::Latest), (v2.id.as_str(), KeptReason::Pinned)]);
    assert!(Uuid::parse_str(&preview.token).is_ok());
    assert_eq!(preview_removal(&scope, &id, &[Uuid::new_v4().to_string()]).unwrap_err(), NOT_A_VERSION);
    assert!(preview_removal(&scope, &id, &[]).is_err());

    let edits = library.edits(&gamer);
    assert_eq!(remove_versions(&scope, &id, std::slice::from_ref(&v3.id)).unwrap_err(), REVIEW_AGAIN, "the latest stays");
    assert_eq!(remove_versions(&scope, &id, std::slice::from_ref(&v2.id)).unwrap_err(), REVIEW_AGAIN, "pinned stays");
    assert_eq!(remove_versions(&scope, &id, &[]).unwrap_err(), REVIEW_AGAIN);
    assert_eq!(library.edits(&gamer), edits, "refusals write nothing");

    let detail = remove_versions(&scope, &id, std::slice::from_ref(&v1.id)).unwrap();
    assert_eq!(ids(&detail), vec![v3.id.as_str(), v2.id.as_str()]);
    assert_eq!((detail.removed, detail.line.versions), (1, 2));
    assert_eq!(remove_versions(&scope, &id, std::slice::from_ref(&v1.id)).unwrap_err(), REVIEW_AGAIN, "already removed");
    assert!(library.gamer_dir(&gamer).join("blobs").join(sha(b"save-v1")).exists(), "blobs stay until retention");
    assert!(library.gamer_dir(&gamer).join("sessions").join(format!("{}.json", v1.id)).exists());

    pin(&v2.id, false);
    let detail = remove_versions(&scope, &id, std::slice::from_ref(&v2.id)).unwrap();
    assert_eq!((ids(&detail), detail.removed), (vec![v3.id.as_str()], 2));
    // A hand-written removal of the newest version is ignored: it can never be hidden.
    let dir = library.gamer_dir(&gamer).join("edits");
    let edit = Edit {
        format: EDIT_FORMAT.into(),
        version: EDIT_VERSION,
        id: Uuid::new_v4().to_string(),
        library_id: LIBRARY.into(),
        gamer_id: gamer.clone(),
        at: crate::cards::now_utc(),
        at_ms: u64::MAX / 2,
        change: Change::Remove { line: id.split_once('|').unwrap().1.into(), sessions: vec![v3.id.clone()], reason: None },
    };
    fs::write(dir.join(format!("{}.json", edit.id)), serde_json::to_vec(&edit).unwrap()).unwrap();
    assert_eq!(ids(&line(&scope, &id).unwrap()), vec![v3.id.as_str()]);
}

#[test]
fn export_writes_verified_copies_and_never_replaces_files() {
    let library = Library::new();
    let card = minui_card();
    let gamer = library.riley.clone();
    let first = run(&library, &gamer, card.path(), CARD_A, &[SAVE]);
    let id = find(&library.overview(), &gamer, CARD_A, SAVE).id.clone();
    let scope = library.scope();
    let out = fixture();
    let dest = out.path();

    let report = export(&scope, &id, &first.id, true, dest).unwrap();
    assert_eq!(report.written, vec![dest.join("Quest.gb.sav").display().to_string(), dest.join("Quest.gb.rtc").display().to_string()]);
    assert_eq!(report.bytes, 7 + 5);
    assert_eq!(fs::read(dest.join("Quest.gb.sav")).unwrap(), b"save-v1");
    assert_eq!(fs::read(dest.join("Quest.gb.rtc")).unwrap(), b"clock");
    assert_eq!(fs::read_dir(dest).unwrap().count(), 2, "no staging copies remain");

    // An existing name refuses the whole export.
    fs::remove_file(dest.join("Quest.gb.sav")).unwrap();
    let before = snapshot(dest);
    let refused = export(&scope, &id, &first.id, true, dest).unwrap_err();
    assert!(refused.contains("Quest.gb.rtc") && refused.contains("nothing was exported"), "{refused}");
    assert_eq!(snapshot(dest), before);

    let other = fixture();
    let report = export(&scope, &id, &first.id, false, other.path()).unwrap();
    assert_eq!((report.written.len(), report.bytes), (1, 7), "companions are optional");

    for inside in [library.root().to_path_buf(), library.root().join(SAVES_DIR), library.gamer_dir(&gamer)] {
        assert!(export(&scope, &id, &first.id, false, &inside).unwrap_err().contains("outside the managed library"));
    }
    assert!(export(&scope, &id, &first.id, false, Path::new("relative")).is_err());
    assert!(export(&scope, &id, &first.id, false, &dest.join("absent")).is_err());
    assert_eq!(export(&scope, &id, &Uuid::new_v4().to_string(), false, dest).unwrap_err(), NOT_A_VERSION);

    // A damaged stored copy is detected and nothing is written.
    fs::write(library.gamer_dir(&gamer).join("blobs").join(sha(b"save-v1")), b"bit rot").unwrap();
    let empty = fixture();
    assert!(export(&scope, &id, &first.id, true, empty.path()).unwrap_err().contains("damaged"));
    assert_eq!(fs::read_dir(empty.path()).unwrap().count(), 0);
    fs::write(library.gamer_dir(&gamer).join("blobs").join(sha(b"save-v1")), b"save-v1").unwrap();

    // A failure part way keeps the published files and says so.
    let partial = fixture();
    inject("export-write", 1);
    let error = export(&scope, &id, &first.id, true, partial.path()).unwrap_err();
    assert!(error.contains("Already exported and kept") && error.contains("Quest.gb.sav"), "{error}");
    assert_eq!(fs::read_dir(partial.path()).unwrap().count(), 1);

    // Links are refused where the fixture volume allows creating one.
    #[cfg(windows)]
    {
        let holder = fixture();
        let link = holder.path().join("link");
        let made = std::os::windows::fs::symlink_dir(other.path(), &link).is_ok()
            || std::process::Command::new("cmd")
                .arg("/C")
                .arg("mklink")
                .arg("/J")
                .arg(&link)
                .arg(other.path())
                .output()
                .is_ok_and(|output| output.status.success());
        if made {
            assert!(export(&scope, &id, &first.id, false, &link).unwrap_err().contains("link"));
            let _ = fs::remove_dir(&link);
        }
    }
}

#[test]
fn reads_create_nothing_and_need_the_libraries_own_catalog() {
    let library = Library::new();
    let card = minui_card();
    let gamer = library.riley.clone();
    let first = run(&library, &gamer, card.path(), CARD_A, &[SAVE]);
    let scope = library.scope();
    let before = snapshot(library.root());
    let id = find(&library.overview(), &gamer, CARD_A, SAVE).id.clone();
    line(&scope, &id).unwrap();
    session(&scope, &gamer, &first.id).unwrap();
    preview_removal(&scope, &id, std::slice::from_ref(&first.id)).unwrap();
    assert!(line(&scope, "not-a-line").is_err());
    assert!(line(&scope, &format!("{}|x", library.sam)).is_err());
    assert_eq!(snapshot(library.root()), before, "no edits or staging folders appear");
    assert!(!library.gamer_dir(&gamer).join("edits").exists());

    let foreign = Scope { library_id: "0b9e7a3c-58f4-4c1e-9d0f-6a2b1c3d4e5f", ..scope };
    assert!(overview(&foreign).unwrap_err().contains("another library"));

    // Without its catalog, the Saves folder is unknown content and is never read as history.
    fs::remove_file(library.root().join(SAVES_DIR).join(CATALOG_FILE)).unwrap();
    assert!(overview(&scope).unwrap_err().contains("did not create"));
    assert!(line(&scope, &id).is_err());

    let empty = fixture();
    let scope = Scope { library_root: empty.path(), ..scope };
    let missing = overview(&scope).unwrap();
    assert_eq!((missing.state, missing.lines.len(), missing.gamers.len()), (OverviewState::NoCatalog, 0, 0));
    assert_eq!(fs::read_dir(empty.path()).unwrap().count(), 0, "nothing is created");
    let json = serde_json::to_value(no_library()).unwrap();
    assert_eq!(json, serde_json::json!({
        "state": "noLibrary", "gamers": [], "cards": [], "lines": [], "sessions": [], "restores": [], "issues": []
    }));
}

#[test]
fn one_unreadable_gamer_folder_does_not_hide_the_others() {
    let library = Library::new();
    let card = minui_card();
    run(&library, &library.riley, card.path(), CARD_A, &[SAVE]);
    // Sam's sessions folder is a file, so Sam's history cannot be listed.
    let sessions = library.gamer_dir(&library.sam).join("sessions");
    let _ = fs::remove_dir_all(&sessions);
    fs::create_dir_all(library.gamer_dir(&library.sam)).unwrap();
    fs::write(&sessions, b"not a folder").unwrap();
    let overview = library.overview();
    assert!(!find(&overview, &library.riley, CARD_A, SAVE).id.is_empty());
    assert!(overview.issues.iter().any(|issue| issue.contains("Sam")), "{:#?}", overview.issues);
    let storage = crate::saves::retention::storage_report(library.root(), LIBRARY).unwrap();
    assert_eq!(storage.gamers.len(), 1);
    assert!(storage.issues.iter().any(|issue| issue.contains("Sam")));
    let listed = crate::saves::backup::history(library.root(), LIBRARY, None).unwrap();
    assert_eq!(listed.sessions.len(), 1);
}
