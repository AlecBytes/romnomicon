//! Save backup tests. Cards and libraries are synthetic fixtures: tiny
//! placeholder files named like firmware output, never real saves or ROMs.
use super::*;
use crate::gamers::{create_gamer, set_archived, GamerDraft};
use crate::saves::{discover, CardLayout, DiscoveryRequest};

const LIBRARY: &str = "6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111";
const CARD_A: &str = "cc321f17-b8d6-4815-abd6-6f767c35ec83";
const CARD_B: &str = "8d0c6a52-3e1f-4b7a-9c2d-5f6e7a8b9c0d";

const SAVE: &str = "Saves/GB/Quest.gb.sav";
const RTC: &str = "Saves/GB/Quest.gb.rtc";
const STATE: &str = ".userdata/shared/GB-gambatte/Quest.gb.st0";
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

struct Library {
    dir: tempfile::TempDir,
    riley: String,
    sam: String,
}

impl Library {
    fn new() -> Self {
        let dir = fixture();
        let draft = |name: &str| GamerDraft { name: name.into(), color: None, avatar: None };
        let (_, riley) = create_gamer(dir.path(), LIBRARY, &draft("Riley")).unwrap();
        let (_, sam) = create_gamer(dir.path(), LIBRARY, &draft("Sam")).unwrap();
        Self { dir, riley, sam }
    }
    fn root(&self) -> &Path {
        self.dir.path()
    }
    fn blobs(&self, gamer: &str) -> usize {
        fs::read_dir(self.root().join(SAVES_DIR).join(gamer).join("blobs")).map(|dir| dir.count()).unwrap_or(0)
    }
    fn blob(&self, gamer: &str, sha: &str) -> PathBuf {
        self.root().join(SAVES_DIR).join(gamer).join("blobs").join(sha)
    }
    fn sessions(&self, gamer: &str) -> Vec<Session> {
        load_sessions(self.root(), gamer).unwrap().0
    }
}

/// A MinUI card with a matched save and RTC, a state with its preview, and an unmatched save.
fn minui_card() -> tempfile::TempDir {
    let card = fixture();
    let r = card.path();
    put(r, "Roms/Game Boy (GB)/Quest.gb", b"rom");
    put(r, SAVE, b"save-v1");
    put(r, RTC, b"clock");
    put(r, STATE, b"state-0");
    put(r, ".userdata/shared/.minui/GB/Quest.gb.0.bmp", b"preview");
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

fn source(card_id: &str) -> SourceCard {
    SourceCard {
        card_id: card_id.into(),
        name: "Test Card".into(),
        device: Some("Miyoo Mini Plus".into()),
        firmware: Some(Firmware::Minui),
        firmware_version: Some("MinUI-20251127-1".into()),
        slot: Some(CardSlot::Single),
    }
}

fn select(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

fn all(found: &Discovery) -> BTreeSet<String> {
    found.files.iter().map(|file| file.path.clone()).collect()
}

fn run_with(
    library: &Library,
    gamer: &str,
    card: &Path,
    card_id: &str,
    found: &Discovery,
    selected: &BTreeSet<String>,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<Session> {
    let request = BackupRequest {
        library_root: library.root(),
        library_id: LIBRARY,
        gamer_id: gamer,
        gamer_source: GamerSource::Assigned,
        card_root: card,
        card: source(card_id),
        discovery: found,
        selected,
    };
    back_up(&request, check, &mut |_| {})
}

fn run(library: &Library, gamer: &str, card: &Path, card_id: &str, found: &Discovery, selected: &BTreeSet<String>) -> Session {
    run_with(library, gamer, card, card_id, found, selected, &|| Ok(())).unwrap()
}

fn entry<'s>(session: &'s Session, path: &str) -> &'s SessionEntry {
    session.entries.iter().find(|entry| entry.path == path).unwrap_or_else(|| panic!("{path} not in session"))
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

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[test]
fn first_backup_records_the_complete_inventory_and_never_writes_the_card() {
    let library = Library::new();
    let card = minui_card();
    let found = discovered(card.path());
    let before = snapshot(card.path());
    // Selecting the save brings its RTC companion; the state and homebrew are not selected.
    let session = run(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]));
    assert_eq!(snapshot(card.path()), before, "the card is only read");
    assert_eq!(session.status, SessionStatus::Complete);
    assert_eq!((session.counts.new, session.counts.not_selected), (2, 3), "{:#?}", session.counts);
    let save = entry(&session, SAVE);
    assert_eq!((save.outcome, save.rom_status), (EntryOutcome::New, MatchStatus::Matched));
    assert_eq!(save.rom_path.as_deref(), Some("Roms/Game Boy (GB)/Quest.gb"));
    assert_eq!(save.sha256.as_deref(), Some(sha(b"save-v1").as_str()));
    assert!(save.modified_ms.is_some(), "the card's modification time is kept apart from the capture time");
    assert_eq!(entry(&session, RTC).outcome, EntryOutcome::New);
    assert_eq!(entry(&session, RTC).group, save.group);
    assert_eq!(entry(&session, STATE).outcome, EntryOutcome::NotSelected);
    assert_eq!(fs::read(library.blob(&library.riley, &sha(b"save-v1"))).unwrap(), b"save-v1");
    assert_eq!(library.blobs(&library.riley), 2);
    assert_eq!((session.card.card_id.as_str(), session.gamer_source), (CARD_A, GamerSource::Assigned));
    assert_eq!(session.rule.as_ref().unwrap().id, "minui");
    // The committed manifest is the session that was returned.
    assert_eq!(library.sessions(&library.riley), vec![session]);
    assert!(fs::read_dir(library.root().join("Saves").join(&library.riley).join("staging")).unwrap().next().is_none());
}

#[test]
fn unchanged_and_reverted_saves_reuse_stored_contents() {
    let library = Library::new();
    let card = minui_card();
    let gamer = library.riley.clone();
    let everything = all(&discovered(card.path()));
    run(&library, &gamer, card.path(), CARD_A, &discovered(card.path()), &everything);
    let stored = library.blobs(&gamer);

    let again = run(&library, &gamer, card.path(), CARD_A, &discovered(card.path()), &everything);
    assert_eq!(again.counts.unchanged, everything.len());
    assert_eq!((again.blobs_added, again.bytes_copied), (0, 0));
    assert!(entry(&again, SAVE).blob_reused);
    assert_eq!(library.blobs(&gamer), stored, "identical runs add no versions");

    put(card.path(), SAVE, b"save-v2");
    let changed = run(&library, &gamer, card.path(), CARD_A, &discovered(card.path()), &everything);
    assert_eq!(entry(&changed, SAVE).outcome, EntryOutcome::Changed);
    assert_eq!(entry(&changed, SAVE).previous_session.as_deref(), Some(again.id.as_str()));
    assert_eq!(library.blobs(&gamer), stored + 1);

    // A -> B -> A records a new observation that points at the existing blob.
    put(card.path(), SAVE, b"save-v1");
    let reverted = run(&library, &gamer, card.path(), CARD_A, &discovered(card.path()), &everything);
    let save = entry(&reverted, SAVE);
    assert_eq!((save.outcome, save.blob_reused), (EntryOutcome::Changed, true));
    assert_eq!(save.sha256.as_deref(), Some(sha(b"save-v1").as_str()));
    assert_eq!(library.blobs(&gamer), stored + 1);
    assert_eq!(library.sessions(&gamer).len(), 4);
}

#[test]
fn two_gamers_on_one_card_keep_separate_histories() {
    let library = Library::new();
    let card = minui_card();
    let found = discovered(card.path());
    let riley = run(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]));
    let sam = run(&library, &library.sam, card.path(), CARD_A, &found, &select(&[SAVE]));
    assert_eq!(entry(&sam, SAVE).outcome, EntryOutcome::New, "dedup and history are per gamer");
    assert!(!entry(&sam, SAVE).blob_reused);
    assert_eq!((library.blobs(&library.riley), library.blobs(&library.sam)), (2, 2));
    assert_eq!(library.sessions(&library.riley), vec![riley]);
    assert_eq!(library.sessions(&library.sam), vec![sam]);
    let listed = history(library.root(), LIBRARY, Some(CARD_A)).unwrap();
    assert_eq!(listed.sessions.len(), 2);
    assert_eq!(
        listed.sessions.iter().map(|s| s.gamer_id.as_str()).collect::<BTreeSet<_>>(),
        BTreeSet::from([library.riley.as_str(), library.sam.as_str()])
    );
}

#[test]
fn one_gamer_with_divergent_cards_keeps_a_line_per_card() {
    let library = Library::new();
    let (a, b) = (minui_card(), minui_card());
    put(b.path(), SAVE, b"other-card-progress");
    let gamer = library.riley.clone();
    run(&library, &gamer, a.path(), CARD_A, &discovered(a.path()), &select(&[SAVE]));
    let second = run(&library, &gamer, b.path(), CARD_B, &discovered(b.path()), &select(&[SAVE]));
    assert_eq!(entry(&second, SAVE).outcome, EntryOutcome::New, "another card is another history line");
    assert!(entry(&second, RTC).blob_reused, "identical companion bytes are stored once per gamer");
    assert_eq!(entry(&second, RTC).outcome, EntryOutcome::New);
    let again = run(&library, &gamer, a.path(), CARD_A, &discovered(a.path()), &select(&[SAVE]));
    assert_eq!(entry(&again, SAVE).outcome, EntryOutcome::Unchanged, "card B never overwrote card A's line");
    assert_eq!(history(library.root(), LIBRARY, Some(CARD_B)).unwrap().sessions.len(), 1);
}

#[test]
fn unmatched_saves_are_kept_and_deleted_card_files_stay_backed_up() {
    let library = Library::new();
    let card = minui_card();
    let gamer = library.riley.clone();
    let first = run(&library, &gamer, card.path(), CARD_A, &discovered(card.path()), &select(&[HOMEBREW, SAVE]));
    let homebrew = entry(&first, HOMEBREW);
    assert_eq!((homebrew.outcome, homebrew.rom_status), (EntryOutcome::New, MatchStatus::Unmatched));
    let blob = library.blob(&gamer, homebrew.sha256.as_ref().unwrap());

    fs::remove_file(card.path().join(HOMEBREW)).unwrap();
    let next = run(&library, &gamer, card.path(), CARD_A, &discovered(card.path()), &select(&[SAVE]));
    let missing = entry(&next, HOMEBREW);
    assert_eq!((missing.outcome, missing.previous_session.as_deref()), (EntryOutcome::Missing, Some(first.id.as_str())));
    assert_eq!(next.counts.missing, 1);
    assert_eq!(next.status, SessionStatus::Complete);
    assert_eq!(fs::read(blob).unwrap(), b"garden", "a deletion on the card never deletes a backup");
}

#[test]
fn unreadable_and_raced_files_fail_individually_and_the_session_is_partial() {
    let library = Library::new();
    let card = minui_card();
    let found = discovered(card.path());
    fs::remove_file(card.path().join(RTC)).unwrap();
    put(card.path(), SAVE, b"changed after the review");
    let session = run(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]));
    assert_eq!(session.status, SessionStatus::Partial, "a partial backup is never complete");
    let rtc = entry(&session, RTC);
    assert_eq!((rtc.outcome, rtc.sha256.as_deref()), (EntryOutcome::Failed, None));
    assert!(rtc.message.as_deref().unwrap().contains("no longer on the card"));
    let save = entry(&session, SAVE);
    assert_eq!(save.outcome, EntryOutcome::New);
    assert!(save.message.as_deref().unwrap().contains("changed after the review"));
    assert_eq!(save.sha256.as_deref(), Some(sha(b"changed after the review").as_str()));
}

#[test]
fn hard_links_on_the_card_are_refused() {
    let library = Library::new();
    let card = minui_card();
    fs::remove_file(card.path().join(RTC)).unwrap();
    if fs::hard_link(card.path().join(SAVE), card.path().join(RTC)).is_err() {
        return; // The fixture volume does not support hard links.
    }
    let found = discovered(card.path());
    let session = run(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]));
    for path in [SAVE, RTC] {
        let item = entry(&session, path);
        assert_eq!(item.outcome, EntryOutcome::Failed);
        assert!(item.message.as_deref().unwrap().contains("hard link"));
    }
    assert_eq!(library.blobs(&library.riley), 0);
}

#[test]
fn removing_the_card_mid_backup_commits_only_what_was_captured() {
    let library = Library::new();
    let card = minui_card();
    let found = discovered(card.path());
    // The card disappears right after the first file is stored.
    let blobs = library.root().join("Saves").join(&library.riley).join("blobs");
    let check = || match fs::read_dir(&blobs).map(|dir| dir.count()) {
        Ok(count) if count >= 1 => Err("The selected SD card changed. Refresh the drive list.".to_owned()),
        _ => Ok(()),
    };
    let session = run_with(&library, &library.riley, card.path(), CARD_A, &found, &all(&found), &check).unwrap();
    assert_eq!(session.status, SessionStatus::Interrupted);
    assert!(session.interruption.as_deref().unwrap().contains("SD card changed"));
    let captured = session.counts.new;
    assert!(captured >= 1 && session.counts.not_copied >= 1, "{:#?}", session.counts);
    assert_eq!(library.blobs(&library.riley), captured);
    assert_eq!(library.sessions(&library.riley).len(), 1);

    // Cancelled before anything was copied: nothing is recorded.
    let refused = run_with(&library, &library.sam, card.path(), CARD_A, &found, &all(&found), &|| {
        Err("Save backup cancelled.".into())
    });
    assert!(refused.unwrap_err().contains("cancelled"));
    assert!(library.sessions(&library.sam).is_empty());
}

#[test]
fn a_full_library_drive_interrupts_without_losing_verified_copies() {
    let library = Library::new();
    let card = minui_card();
    let found = discovered(card.path());
    inject("blob-write", 1);
    let session = run(&library, &library.riley, card.path(), CARD_A, &found, &all(&found));
    assert_eq!(session.status, SessionStatus::Interrupted);
    assert!(session.interruption.as_deref().unwrap().contains("not enough space"));
    assert_eq!(session.counts.new, 1);
    assert_eq!(library.blobs(&library.riley), 1);
    let staging = library.root().join("Saves").join(&library.riley).join("staging");
    assert!(fs::read_dir(&staging).unwrap().next().is_none(), "the failed staging copy was removed");
}

#[test]
fn a_crash_before_the_manifest_commit_leaves_reusable_copies_and_no_session() {
    let library = Library::new();
    let card = minui_card();
    let found = discovered(card.path());
    inject("manifest-publish", 0);
    let error = run_with(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]), &|| Ok(())).unwrap_err();
    assert!(error.contains("No session was recorded"), "{error}");
    assert!(library.sessions(&library.riley).is_empty());
    assert_eq!(library.blobs(&library.riley), 2, "verified contents stay for reuse");
    // A leftover staging file from a crash is cleared by the next backup.
    let staging = library.root().join("Saves").join(&library.riley).join("staging");
    put(&staging, &format!("{}.part", Uuid::new_v4()), b"partial");
    let retry = run(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]));
    assert_eq!(entry(&retry, SAVE).outcome, EntryOutcome::New, "the uncommitted session is not history");
    assert!(entry(&retry, SAVE).blob_reused);
    assert!(fs::read_dir(&staging).unwrap().next().is_none());
}

#[test]
fn a_damaged_stored_copy_is_detected_and_replaced() {
    let library = Library::new();
    let card = minui_card();
    let found = discovered(card.path());
    run(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]));
    let blob = library.blob(&library.riley, &sha(b"save-v1"));
    fs::write(&blob, b"bit rot").unwrap();
    let session = run(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]));
    let save = entry(&session, SAVE);
    assert_eq!((save.outcome, save.blob_reused), (EntryOutcome::Unchanged, false));
    assert!(save.message.as_deref().unwrap().contains("damaged"));
    assert_eq!(fs::read(&blob).unwrap(), b"save-v1");
}

#[test]
fn invalid_requests_change_nothing() {
    let library = Library::new();
    let card = minui_card();
    let found = discovered(card.path());
    let attempt = |gamer: &str, selected: &BTreeSet<String>| {
        run_with(&library, gamer, card.path(), CARD_A, &found, selected, &|| Ok(()))
    };
    assert!(attempt(&library.riley, &BTreeSet::new()).unwrap_err().contains("at least one"));
    assert!(attempt(&library.riley, &select(&["Saves/GB/../../outside.sav"])).unwrap_err().contains("not part of the reviewed"));
    assert!(attempt(&library.riley, &select(&["card.json"])).is_err());
    assert!(attempt("1b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b", &select(&[SAVE])).unwrap_err().contains("not in this library"));
    assert!(attempt("not-a-uuid", &select(&[SAVE])).is_err());
    assert!(!library.root().join("Saves").join(&library.riley).exists(), "refusals create nothing");
}

#[test]
fn archived_gamers_cannot_receive_backups_but_keep_their_history() {
    let library = Library::new();
    let card = minui_card();
    let found = discovered(card.path());
    let kept = run(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]));
    set_archived(library.root(), LIBRARY, &library.riley, true).unwrap();
    let refused = run_with(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]), &|| Ok(()));
    assert!(refused.unwrap_err().contains("archived"));
    let listed = history(library.root(), LIBRARY, Some(CARD_A)).unwrap();
    assert_eq!(listed.sessions, vec![SessionSummary::from(&kept)]);
    // History is keyed by the card's portable ID, so a forgotten card's history stays readable.
    assert_eq!(session(library.root(), LIBRARY, &library.riley, &kept.id).unwrap(), kept);
}

#[test]
fn unreadable_or_newer_manifests_are_preserved_and_skipped() {
    let library = Library::new();
    let card = minui_card();
    let found = discovered(card.path());
    let good = run(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]));
    let sessions = library.root().join("Saves").join(&library.riley).join("sessions");
    let broken = sessions.join(format!("{}.json", Uuid::new_v4()));
    fs::write(&broken, b"{ not json").unwrap();
    let newer = sessions.join(format!("{}.json", Uuid::new_v4()));
    fs::write(&newer, br#"{"format":"ROMnomicon-SaveSession","version":9}"#).unwrap();
    fs::write(sessions.join("notes.txt"), b"owner notes").unwrap();
    let listed = history(library.root(), LIBRARY, None).unwrap();
    assert_eq!(listed.sessions, vec![SessionSummary::from(&good)]);
    assert_eq!(listed.issues.len(), 3, "{:#?}", listed.issues);
    assert!(listed.issues.iter().any(|issue| issue.contains("newer ROMnomicon")));
    // A backup still works and leaves the unreadable files untouched.
    let next = run(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]));
    assert_eq!(entry(&next, SAVE).outcome, EntryOutcome::Unchanged);
    assert!(next.warnings.iter().any(|warning| warning.contains("invalid")));
    assert_eq!(fs::read(&broken).unwrap(), b"{ not json");
}

#[test]
fn the_history_needs_the_libraries_own_catalog() {
    let library = Library::new();
    let card = minui_card();
    let found = discovered(card.path());
    run(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]));
    let other = "0b9e7a3c-58f4-4c1e-9d0f-6a2b1c3d4e5f";
    assert!(history(library.root(), other, None).unwrap_err().contains("another library"));
    // Without the catalog, the gamer folders are unknown content and are never written.
    let catalog = library.root().join("Saves").join(crate::gamers::CATALOG_FILE);
    fs::remove_file(&catalog).unwrap();
    let before = snapshot(library.root());
    let refused = run_with(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]), &|| Ok(()));
    assert!(refused.is_err());
    assert_eq!(snapshot(library.root()), before);
}

#[test]
fn a_clock_running_behind_still_records_the_newest_session_last() {
    let library = Library::new();
    let card = minui_card();
    let found = discovered(card.path());
    let first = run(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]));
    // The first backup was made on a PC whose clock ran a day ahead.
    let path = library.root().join("Saves").join(&library.riley).join("sessions").join(format!("{}.json", first.id));
    let mut record: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    record["finishedMs"] = serde_json::json!(first.finished_ms + 86_400_000);
    fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
    let next = run(&library, &library.riley, card.path(), CARD_A, &found, &select(&[SAVE]));
    let sessions = library.sessions(&library.riley);
    assert_eq!(sessions.last().unwrap().id, next.id);
    assert!(next.finished_ms > first.finished_ms + 86_400_000);
}
