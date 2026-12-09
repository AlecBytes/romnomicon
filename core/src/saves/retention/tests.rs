//! Retention, cleanup, storage and integrity tests. Cards and libraries are
//! synthetic fixtures: tiny placeholder files named like firmware output,
//! never real saves or ROMs.
use super::*;
use crate::bios::Firmware;
use crate::cards::CardSlot;
use crate::gamers::{create_gamer, GamerDraft, SAVES_DIR};
use std::path::PathBuf;
use crate::saves::backup::{
    back_up, back_up_as, back_up_before_restore, entry as session_entry, inject, load_sessions, BackupRequest,
    GamerSource, PreRestore, PreRestoreFile, SessionPurpose, SessionStatus, SourceCard,
};
use crate::saves::history::{annotate, line as line_detail, preview_removal, remove_versions, SaveVersionEdit};
use crate::saves::{discover, CardLayout, Discovery, DiscoveryRequest};
use std::cell::Cell;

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

fn now() -> u64 {
    backup::now_ms()
}

struct Library {
    dir: tempfile::TempDir,
    riley: String,
    sam: String,
    registered: BTreeSet<String>,
}

impl Library {
    fn new() -> Self {
        let dir = fixture();
        let draft = |name: &str| GamerDraft { name: name.into(), color: None, avatar: None };
        let (_, riley) = create_gamer(dir.path(), LIBRARY, &draft("Riley")).unwrap();
        let (_, sam) = create_gamer(dir.path(), LIBRARY, &draft("Sam")).unwrap();
        Self { dir, riley, sam, registered: BTreeSet::from([CARD_A.to_owned(), CARD_B.to_owned()]) }
    }
    fn root(&self) -> &Path {
        self.dir.path()
    }
    fn scope(&self) -> Scope<'_> {
        Scope { library_root: self.root(), library_id: LIBRARY, roms: &[], registered: &self.registered }
    }
    fn blob(&self, gamer: &str, bytes: &[u8]) -> PathBuf {
        self.root().join(SAVES_DIR).join(gamer).join("blobs").join(sha(bytes))
    }
    fn has(&self, gamer: &str, bytes: &[u8]) -> bool {
        self.blob(gamer, bytes).is_file()
    }
    fn blobs(&self, gamer: &str) -> usize {
        fs::read_dir(self.root().join(SAVES_DIR).join(gamer).join("blobs")).map(|dir| dir.count()).unwrap_or(0)
    }
    fn plan(&self, policy: RetentionPolicy) -> CleanupPlan {
        self.plan_at(policy, now())
    }
    fn plan_at(&self, policy: RetentionPolicy, now_ms: u64) -> CleanupPlan {
        plan_cleanup(self.root(), LIBRARY, &policy, None, now_ms).unwrap()
    }
    fn run(&self, policy: RetentionPolicy, expected: Option<&str>) -> Outcome<SaveCleanupReport> {
        self.run_at(policy, expected, now(), &|| Ok(()))
    }
    fn run_at(&self, policy: RetentionPolicy, expected: Option<&str>, now_ms: u64, check: &dyn Fn() -> Outcome<()>) -> Outcome<SaveCleanupReport> {
        let run = CleanupRun { library_root: self.root(), library_id: LIBRARY, policy: &policy, only_gamer: None, expected, now_ms };
        run_cleanup(&run, check, &mut |_| {})
    }
    /// Every file under the gamer's folder except blobs, to prove records are never changed.
    fn records(&self, gamer: &str) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        for sub in ["sessions", "edits", "restores"] {
            let dir = self.root().join(SAVES_DIR).join(gamer).join(sub);
            if let Ok(items) = fs::read_dir(&dir) {
                for item in items.flatten() {
                    out.push((format!("{sub}/{}", item.file_name().to_string_lossy()), fs::read(item.path()).unwrap()));
                }
            }
        }
        out.sort();
        out
    }
}

fn policy(max_versions: Option<u32>, max_age_days: Option<u32>) -> RetentionPolicy {
    RetentionPolicy { max_versions, max_age_days, auto_cleanup: false }
}

fn card(save: &[u8], rtc: &[u8]) -> tempfile::TempDir {
    let card = fixture();
    let r = card.path();
    put(r, "Roms/Game Boy (GB)/Quest.gb", b"rom");
    put(r, SAVE, save);
    put(r, RTC, rtc);
    put(r, HOMEBREW, b"garden");
    card
}

fn layout() -> CardLayout {
    CardLayout { firmware: Some(Firmware::Minui), firmware_version: Some("MinUI-20251127-1".into()), ..CardLayout::default() }
}

fn discovered(card: &Path) -> Discovery {
    discover(card, &layout(), &DiscoveryRequest::default(), None, &|| Ok(())).unwrap()
}

fn source(card_id: &str) -> SourceCard {
    SourceCard {
        card_id: card_id.into(),
        name: if card_id == CARD_A { "Card A".into() } else { "Card B".into() },
        device: None,
        firmware: Some(Firmware::Minui),
        firmware_version: Some("MinUI-20251127-1".into()),
        slot: Some(CardSlot::Single),
    }
}

fn backup_with(library: &Library, gamer: &str, card: &Path, card_id: &str, purpose: SessionPurpose) -> Session {
    std::thread::sleep(std::time::Duration::from_millis(3));
    let found = discovered(card);
    let selected = found.files.iter().map(|file| file.path.clone()).collect::<BTreeSet<_>>();
    let request = BackupRequest {
        library_root: library.root(),
        library_id: LIBRARY,
        gamer_id: gamer,
        gamer_source: GamerSource::Assigned,
        card_root: card,
        card: source(card_id),
        discovery: &found,
        selected: &selected,
    };
    back_up_as(&request, purpose, &|| Ok(()), &mut |_| {}).unwrap()
}

fn backup(library: &Library, gamer: &str, card: &Path, card_id: &str) -> Session {
    backup_with(library, gamer, card, card_id, SessionPurpose::Backup)
}

fn line_id(gamer: &str, card_id: &str, path: &str) -> String {
    format!("{gamer}|{card_id}|-|{}", path.to_lowercase())
}

fn visible(library: &Library, line: &str) -> Vec<String> {
    line_detail(&library.scope(), line).unwrap().versions.into_iter().map(|v| v.summary.session_id).collect()
}

/// Backs up `saves` in order on one card, with a constant RTC; returns the sessions.
fn versions(library: &Library, gamer: &str, card_id: &str, saves: &[&[u8]]) -> (tempfile::TempDir, Vec<Session>) {
    let card = card(saves[0], b"clock");
    let mut sessions = Vec::new();
    for save in saves {
        put(card.path(), SAVE, save);
        sessions.push(backup(library, gamer, card.path(), card_id));
    }
    (card, sessions)
}

#[test]
fn policies_validate_and_use_the_frontend_shape() {
    let default = RetentionPolicy::default();
    assert_eq!(serde_json::to_value(default).unwrap(), serde_json::json!({ "maxVersions": 20, "maxAgeDays": null, "autoCleanup": false }));
    let parsed: RetentionPolicy = serde_json::from_value(serde_json::json!({ "maxVersions": null, "maxAgeDays": 30, "autoCleanup": true })).unwrap();
    assert_eq!(parsed, RetentionPolicy { max_versions: None, max_age_days: Some(30), auto_cleanup: true });
    assert!(default.validate().is_ok() && parsed.validate().is_ok());
    for bad in [policy(Some(0), None), policy(Some(1001), None)] {
        assert!(bad.validate().unwrap_err().contains("between 1 and 1000"));
    }
    for bad in [policy(None, Some(0)), policy(None, Some(36501))] {
        assert!(bad.validate().unwrap_err().contains("36500 days"));
    }
    assert!(policy(Some(1), Some(1)).validate().is_ok() && policy(Some(1000), Some(36500)).validate().is_ok());
    assert!(policy(Some(20), None).same_limits(&RetentionPolicy { auto_cleanup: true, ..default }));
    assert!(policy(None, None).keeps_at_least(&default));
    assert!(policy(Some(30), None).keeps_at_least(&default));
    assert!(!policy(Some(10), None).keeps_at_least(&default));
    assert!(!policy(Some(20), Some(5)).keeps_at_least(&default));
    assert!(policy(Some(20), Some(10)).keeps_at_least(&policy(Some(20), Some(5))));
}

#[test]
fn the_count_limit_keeps_the_latest_and_pinned_versions_per_line() {
    let library = Library::new();
    let riley = &library.riley;
    let (_card, sessions) = versions(&library, riley, CARD_A, &[b"v1", b"v2", b"v3", b"v4", b"v5"]);
    let line = line_id(riley, CARD_A, SAVE);
    annotate(&library.scope(), &line, &sessions[1].id, &SaveVersionEdit { pinned: true, ..Default::default() }).unwrap();
    // Another card's copy of the same path is its own line.
    let (_other, other) = versions(&library, riley, CARD_B, &[b"b1", b"b2"]);

    let plan = library.plan(policy(Some(2), None));
    let listed = plan.versions.iter().map(|v| (v.session_id.as_str(), v.reason)).collect::<Vec<_>>();
    assert_eq!(listed, vec![(sessions[2].id.as_str(), CleanupReason::Count), (sessions[0].id.as_str(), CleanupReason::Count)]);
    assert!(plan.versions.iter().all(|v| v.line_id == line && v.card_name == "Card A" && v.size == 2 + 5));
    assert_eq!((plan.kept_pinned, plan.kept_latest), (1, 0));
    assert_eq!(plan.blob_count(), 2, "only v1 and v3; the shared RTC and homebrew save stay");
    assert!(plan.incomplete.is_empty());
    let preview = plan.preview(Some("t".into()));
    assert_eq!((preview.version_count, preview.blobs, preview.bytes), (2, 2, 4));

    let report = library.run(policy(Some(2), None), Some(&plan.fingerprint)).unwrap();
    assert_eq!((report.versions_removed, report.blobs_deleted, report.bytes_freed), (2, 2, 4), "{report:#?}");
    assert!(report.issues.is_empty(), "{:?}", report.issues);
    assert_eq!(visible(&library, &line), vec![sessions[4].id.clone(), sessions[3].id.clone(), sessions[1].id.clone()]);
    assert!(!library.has(riley, b"v1") && !library.has(riley, b"v3"));
    for kept in [&b"v2"[..], b"v4", b"v5", b"clock", b"garden", b"b1", b"b2"] {
        assert!(library.has(riley, kept), "{}", String::from_utf8_lossy(kept));
    }
    assert_eq!(visible(&library, &line_id(riley, CARD_B, SAVE)), vec![other[1].id.clone(), other[0].id.clone()]);

    // The retention edit is an ordinary removal marked with its reason.
    let edits = library.root().join(SAVES_DIR).join(riley).join("edits");
    let marked = fs::read_dir(&edits)
        .unwrap()
        .flatten()
        .map(|item| fs::read_to_string(item.path()).unwrap())
        .filter(|text| text.contains("\"reason\": \"retention\""))
        .count();
    assert_eq!(marked, 1);
    // A journal and its result were written; nothing is left to do.
    let cleanup = library.root().join(SAVES_DIR).join(riley).join("cleanup");
    assert_eq!(fs::read_dir(&cleanup).unwrap().count(), 2);
    assert!(pending_journals(library.root(), riley).unwrap().is_empty());
    assert!(library.plan(policy(Some(2), None)).is_empty());
}

#[test]
fn contents_shared_by_a_kept_version_are_never_deleted() {
    let library = Library::new();
    let riley = &library.riley;
    // v3 returns to v1's contents; both share one blob.
    let (_card, sessions) = versions(&library, riley, CARD_A, &[b"same", b"other", b"same", b"newest"]);
    let plan = library.plan(policy(Some(2), None));
    assert_eq!(plan.versions.iter().map(|v| v.session_id.clone()).collect::<Vec<_>>(), vec![sessions[1].id.clone(), sessions[0].id.clone()]);
    assert_eq!(plan.blob_count(), 1, "only `other` is collectable");
    library.run(policy(Some(2), None), Some(&plan.fingerprint)).unwrap();
    assert!(library.has(riley, b"same") && library.has(riley, b"newest") && !library.has(riley, b"other"));
}

#[test]
fn multi_file_groups_are_kept_or_removed_whole() {
    let library = Library::new();
    let riley = &library.riley;
    let card = card(b"s1", b"r1");
    let r = card.path();
    let first = backup(&library, riley, r, CARD_A);
    put(r, SAVE, b"s2");
    put(r, RTC, b"r2");
    let second = backup(&library, riley, r, CARD_A);
    // Only the clock changes: the save's version is extended and the new RTC belongs to it.
    put(r, RTC, b"r3");
    backup(&library, riley, r, CARD_A);
    let line = line_id(riley, CARD_A, SAVE);
    assert_eq!(visible(&library, &line), vec![second.id.clone(), first.id.clone()]);

    let plan = library.plan(policy(Some(1), None));
    assert_eq!(plan.versions.len(), 1);
    assert_eq!((plan.versions[0].session_id.as_str(), plan.versions[0].size), (first.id.as_str(), 4));
    library.run(policy(Some(1), None), Some(&plan.fingerprint)).unwrap();
    assert!(!library.has(riley, b"s1") && !library.has(riley, b"r1"), "the removed version's whole group goes");
    for kept in [&b"s2"[..], b"r2", b"r3"] {
        assert!(library.has(riley, kept), "{}", String::from_utf8_lossy(kept));
    }
}

#[test]
fn incomplete_companion_groups_are_flagged_and_kept() {
    let library = Library::new();
    let riley = &library.riley;
    let (card, sessions) = versions(&library, riley, CARD_A, &[b"v1", b"v2"]);
    // A partial session: the RTC disappears after the review, so the group is incomplete.
    let found = discovered(card.path());
    fs::remove_file(card.path().join(RTC)).unwrap();
    put(card.path(), SAVE, b"v3");
    std::thread::sleep(std::time::Duration::from_millis(3));
    let selected = BTreeSet::from([SAVE.to_owned()]);
    let partial = back_up(
        &BackupRequest {
            library_root: library.root(),
            library_id: LIBRARY,
            gamer_id: riley,
            gamer_source: GamerSource::Assigned,
            card_root: card.path(),
            card: source(CARD_A),
            discovery: &found,
            selected: &selected,
        },
        &|| Ok(()),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(partial.status, SessionStatus::Partial);
    // A stored companion of v2 goes missing too.
    fs::remove_file(library.blob(riley, b"clock")).unwrap();

    let plan = library.plan(policy(None, None));
    let flagged = plan.incomplete.iter().map(|i| (i.session_id.as_str(), i.message.as_str())).collect::<Vec<_>>();
    assert!(flagged.contains(&(partial.id.as_str(), MISSING_COMPANIONS)), "{flagged:?}");
    assert!(flagged.contains(&(sessions[1].id.as_str(), MISSING_CONTENTS)), "{flagged:?}");
    assert!(plan.versions.is_empty(), "incomplete versions are kept");
}

#[test]
fn partial_sessions_and_interrupted_leftovers_are_handled_safely() {
    let library = Library::new();
    let riley = &library.riley;
    let (card, _) = versions(&library, riley, CARD_A, &[b"v1"]);
    // A crash before the manifest commit leaves verified but unreferenced blobs.
    put(card.path(), SAVE, b"lost");
    inject("manifest-publish", 0);
    let found = discovered(card.path());
    let selected = BTreeSet::from([SAVE.to_owned()]);
    let request = BackupRequest {
        library_root: library.root(),
        library_id: LIBRARY,
        gamer_id: riley,
        gamer_source: GamerSource::Assigned,
        card_root: card.path(),
        card: source(CARD_A),
        discovery: &found,
        selected: &selected,
    };
    assert!(back_up(&request, &|| Ok(()), &mut |_| {}).is_err());
    assert!(library.has(riley, b"lost"));
    let storage = storage_report(library.root(), LIBRARY).unwrap();
    let riley_storage = storage.gamers.iter().find(|g| &g.gamer_id == riley).unwrap();
    assert_eq!((riley_storage.unreferenced_blobs, riley_storage.unreferenced_bytes), (1, 4));

    // An unlimited policy removes no version but collects the leftover.
    let plan = library.plan(policy(None, None));
    assert!(plan.versions.is_empty());
    assert_eq!((plan.blob_count(), plan.bytes()), (1, 4));
    library.run(policy(None, None), Some(&plan.fingerprint)).unwrap();
    assert!(!library.has(riley, b"lost") && library.has(riley, b"v1"));

    // An interrupted session's captures are versions like any other. Two files
    // change, so whichever is copied first, the next check interrupts the session.
    put(card.path(), SAVE, b"v2");
    put(card.path(), HOMEBREW, b"garden-2");
    let blobs = library.root().join(SAVES_DIR).join(riley).join("blobs");
    let before = library.blobs(riley);
    let check = || match fs::read_dir(&blobs).map(|dir| dir.count()) {
        Ok(count) if count > before => Err("The selected SD card changed. Refresh the drive list.".to_owned()),
        _ => Ok(()),
    };
    let found = discovered(card.path());
    let all = found.files.iter().map(|f| f.path.clone()).collect::<BTreeSet<_>>();
    let interrupted = back_up(&BackupRequest { discovery: &found, selected: &all, ..request }, &check, &mut |_| {}).unwrap();
    assert_eq!(interrupted.status, SessionStatus::Interrupted);
    assert!(library.plan(policy(None, None)).is_empty(), "nothing an interrupted session captured is collectable");
}

#[test]
fn failed_or_incomplete_restore_originals_are_protected() {
    let library = Library::new();
    let riley = &library.riley;
    let (card, _) = versions(&library, riley, CARD_A, &[b"v1", b"v2"]);
    // The card's file just before a restore, captured as a pre-restore session.
    put(card.path(), SAVE, b"original");
    let found = discovered(card.path());
    let file = found.files.iter().find(|file| file.path == SAVE).unwrap();
    let restore_id = Uuid::new_v4().to_string();
    let pre = back_up_before_restore(
        &PreRestore {
            library_root: library.root(),
            library_id: LIBRARY,
            gamer_id: riley,
            gamer_source: GamerSource::Assigned,
            card_root: card.path(),
            card: source(CARD_A),
            rule: None,
            catalog_version: found.catalog_version.clone(),
            restore_id: &restore_id,
        },
        &[PreRestoreFile { entry: session_entry(file, EntryOutcome::New), sha256: sha(b"original"), size: 8 }],
        &|| Ok(()),
        &mut |_, _, _| {},
    )
    .unwrap();
    put(card.path(), SAVE, b"v3");
    backup(&library, riley, card.path(), CARD_A);
    // The restore never recorded a result.
    let line = line_id(riley, CARD_A, SAVE);
    let record = serde_json::json!({
        "format": "ROMnomicon-SaveRestore", "version": 1, "id": restore_id, "libraryId": LIBRARY, "gamerId": riley,
        "gamerSource": "assigned", "sourceGamerId": riley, "lineId": line, "sessionId": pre.id, "title": "Quest",
        "card": source(CARD_A), "mode": "sameLine", "startedAt": "2026-12-01T00:00:00Z", "startedMs": 1,
        "preRestoreSession": pre.id,
        "targets": [{ "target": SAVE, "role": "primary", "kind": "save", "sourcePath": SAVE, "action": "replace",
                      "sha256": sha(b"v1"), "size": 2, "existingSha256": sha(b"original"), "existingSize": 8 }]
    });
    let restores = library.root().join(SAVES_DIR).join(riley).join("restores");
    fs::create_dir_all(&restores).unwrap();
    fs::write(restores.join(format!("{restore_id}.json")), serde_json::to_vec(&record).unwrap()).unwrap();

    let plan = library.plan(policy(Some(1), None));
    assert!(plan.issues.is_empty(), "{:?}", plan.issues);
    assert!(plan.versions.iter().all(|v| v.session_id != pre.id), "the original stays: {:#?}", plan.versions);
    assert_eq!(plan.versions.len(), 2);
    library.run(policy(Some(1), None), Some(&plan.fingerprint)).unwrap();
    assert!(library.has(riley, b"original"));
    assert!(visible(&library, &line).contains(&pre.id));

    // Once the restore records a successful result, the original is ordinary history.
    let result = serde_json::json!({
        "format": "ROMnomicon-SaveRestoreResult", "version": 1, "id": restore_id, "finishedAt": "2026-12-01T00:00:01Z",
        "finishedMs": 2, "status": "restored", "files": []
    });
    fs::write(restores.join(format!("{restore_id}.result.json")), serde_json::to_vec(&result).unwrap()).unwrap();
    let plan = library.plan(policy(Some(1), None));
    assert_eq!(plan.versions.iter().map(|v| v.session_id.clone()).collect::<Vec<_>>(), vec![pre.id.clone()]);

    // An unreadable restore record could hold a reference, so the gamer is skipped.
    fs::write(restores.join(format!("{}.json", Uuid::new_v4())), b"{}").unwrap();
    let plan = library.plan(policy(Some(1), None));
    assert!(plan.versions.is_empty() && plan.blob_count() == 0);
    assert!(plan.issues.iter().any(|issue| issue.contains("could not read")), "{:?}", plan.issues);
}

#[test]
fn the_age_limit_removes_old_historical_versions_but_keeps_the_latest() {
    let library = Library::new();
    let riley = &library.riley;
    let (_card, sessions) = versions(&library, riley, CARD_A, &[b"v1", b"v2", b"v3"]);
    assert!(library.plan(policy(None, Some(5))).is_empty(), "nothing is old yet");
    let later = now() + 10 * DAY_MS;
    let plan = library.plan_at(policy(None, Some(5)), later);
    let reasons = plan.versions.iter().map(|v| (v.session_id.as_str(), v.reason)).collect::<Vec<_>>();
    assert_eq!(reasons, vec![(sessions[1].id.as_str(), CleanupReason::Age), (sessions[0].id.as_str(), CleanupReason::Age)]);
    // The save line's latest and the homebrew line's only version are old but kept.
    assert_eq!(plan.kept_latest, 2);
    library.run_at(policy(None, Some(5)), Some(&plan.fingerprint), later, &|| Ok(())).unwrap();
    assert_eq!(visible(&library, &line_id(riley, CARD_A, SAVE)), vec![sessions[2].id.clone()]);
}

#[test]
fn an_unlimited_policy_changes_nothing() {
    let library = Library::new();
    let riley = &library.riley;
    versions(&library, riley, CARD_A, &[b"v1", b"v2", b"v3"]);
    let before = library.records(riley);
    let plan = library.plan(policy(None, None));
    assert!(plan.is_empty() && plan.issues.is_empty());
    let report = library.run(policy(None, None), Some(&plan.fingerprint)).unwrap();
    assert_eq!((report.versions_removed, report.blobs_deleted), (0, 0));
    assert_eq!(library.records(riley), before);
    assert!(!library.root().join(SAVES_DIR).join(riley).join("cleanup").exists(), "nothing to journal");
}

#[test]
fn versions_already_removed_by_hand_are_collected() {
    let library = Library::new();
    let riley = &library.riley;
    let (_card, sessions) = versions(&library, riley, CARD_A, &[b"v1", b"v2", b"v3"]);
    let line = line_id(riley, CARD_A, SAVE);
    let preview = preview_removal(&library.scope(), &line, std::slice::from_ref(&sessions[1].id)).unwrap();
    assert_eq!(preview.removable.len(), 1);
    remove_versions(&library.scope(), &line, std::slice::from_ref(&sessions[1].id)).unwrap();
    assert!(library.has(riley, b"v2"), "a manual removal keeps the contents");

    let plan = library.plan(policy(None, None));
    assert_eq!(plan.versions.iter().map(|v| (v.session_id.as_str(), v.reason)).collect::<Vec<_>>(), vec![(sessions[1].id.as_str(), CleanupReason::Removed)]);
    assert_eq!(plan.blob_count(), 1);
    let report = library.run(policy(None, None), Some(&plan.fingerprint)).unwrap();
    assert_eq!((report.versions_removed, report.blobs_deleted), (0, 1));
    assert!(!library.has(riley, b"v2"));
    assert!(library.plan(policy(None, None)).is_empty(), "collected versions are not listed again");
}

#[test]
fn a_crash_after_the_edits_recovers_on_the_next_cleanup() {
    let library = Library::new();
    let riley = &library.riley;
    let (_card, sessions) = versions(&library, riley, CARD_A, &[b"v1", b"v2", b"v3"]);
    let line = line_id(riley, CARD_A, SAVE);
    inject("cleanup-journal", 0);
    let error = library.run(policy(Some(1), None), None).unwrap_err();
    assert!(error.contains("stopped"), "{error}");
    assert_eq!(visible(&library, &line), vec![sessions[2].id.clone()], "the edits were written first");
    assert!(library.has(riley, b"v1") && library.has(riley, b"v2"), "no contents were deleted");

    let plan = library.plan(policy(Some(1), None));
    assert!(plan.versions.iter().all(|v| v.reason == CleanupReason::Removed) && plan.versions.len() == 2);
    library.run(policy(Some(1), None), Some(&plan.fingerprint)).unwrap();
    assert!(!library.has(riley, b"v1") && !library.has(riley, b"v2") && library.has(riley, b"v3"));

    // A crash after the deletions but before the result leaves a pending journal.
    put(_card.path(), SAVE, b"v4");
    backup(&library, riley, _card.path(), CARD_A);
    inject("cleanup-result", 0);
    assert!(library.run(policy(Some(1), None), None).is_err());
    assert!(!library.has(riley, b"v3"));
    assert_eq!(pending_journals(library.root(), riley).unwrap().len(), 1);
    let storage = storage_report(library.root(), LIBRARY).unwrap();
    assert!(storage.issues.iter().any(|issue| issue.contains("interrupted")), "{:?}", storage.issues);
    let plan = library.plan(policy(Some(1), None));
    assert!(plan.issues.iter().any(|issue| issue.contains("interrupted")));
    let report = library.run(policy(Some(1), None), None).unwrap();
    assert!(report.issues.iter().any(|issue| issue.contains("finished an interrupted cleanup")), "{:?}", report.issues);
    assert!(pending_journals(library.root(), riley).unwrap().is_empty());
}

#[test]
fn cleanup_never_touches_other_gamers_other_files_or_links() {
    let library = Library::new();
    let (riley, sam) = (&library.riley, &library.sam);
    let (card, _) = versions(&library, riley, CARD_A, &[b"v1", b"v2"]);
    // Sam backs up contents identical to Riley's removed version into Sam's own namespace.
    put(card.path(), SAVE, b"v1");
    backup(&library, sam, card.path(), CARD_A);
    let sam_records = library.records(sam);
    let sam_blobs = library.blobs(sam);

    let blobs = library.root().join(SAVES_DIR).join(riley).join("blobs");
    fs::write(blobs.join("notes.txt"), b"mine").unwrap();
    let upper = sha(b"upper").to_uppercase();
    fs::write(blobs.join(&upper), b"upper").unwrap();
    // A hard-linked unreferenced blob is left alone.
    let outside = fixture();
    fs::write(outside.path().join("kept.bin"), b"linked").unwrap();
    let linked = fs::hard_link(outside.path().join("kept.bin"), blobs.join(sha(b"linked"))).is_ok();
    // A junction named like a blob is never followed or deleted.
    let target = fixture();
    fs::write(target.path().join("inside"), b"x").unwrap();
    let junction = blobs.join(sha(b"junction"));
    let made = std::process::Command::new("cmd")
        .args(["/D", "/C", "mklink", "/J"])
        .arg(junction.to_str().unwrap().replace('/', "\\"))
        .arg(target.path().to_str().unwrap().replace('/', "\\"))
        .output()
        .is_ok_and(|output| output.status.success());

    let plan = library.plan(policy(Some(1), None));
    if made {
        assert!(plan.issues.iter().any(|issue| issue.contains("link or not a file")), "{:?}", plan.issues);
    }
    let report = library.run(policy(Some(1), None), None).unwrap();
    assert!(!library.has(riley, b"v1"));
    assert!(blobs.join("notes.txt").is_file() && blobs.join(&upper).is_file());
    if linked {
        assert!(blobs.join(sha(b"linked")).is_file());
        assert!(report.issues.iter().any(|issue| issue.contains("other hard links")), "{:?}", report.issues);
    }
    if made {
        assert!(target.path().join("inside").is_file());
        assert!(fs::symlink_metadata(&junction).is_ok());
    }
    assert!(library.has(sam, b"v1"), "identical contents in another gamer's namespace are separate");
    assert_eq!((library.records(sam), library.blobs(sam)), (sam_records, sam_blobs));
    assert!(!library.root().join(SAVES_DIR).join(sam).join("cleanup").exists());
}

#[test]
fn one_gamer_cleanup_and_other_gamers_untouched() {
    let library = Library::new();
    let (riley, sam) = (&library.riley, &library.sam);
    let (_a, _) = versions(&library, riley, CARD_A, &[b"r1", b"r2"]);
    let (_b, _) = versions(&library, sam, CARD_B, &[b"s1", b"s2"]);
    let sam_records = library.records(sam);
    let run = CleanupRun {
        library_root: library.root(),
        library_id: LIBRARY,
        policy: &policy(Some(1), None),
        only_gamer: Some(riley),
        expected: None,
        now_ms: now(),
    };
    let report = run_cleanup(&run, &|| Ok(()), &mut |_| {}).unwrap();
    assert_eq!(report.versions_removed, 1);
    assert!(!library.has(riley, b"r1") && library.has(sam, b"s1"));
    assert_eq!(library.records(sam), sam_records);
}

#[test]
fn a_changed_history_invalidates_the_review_and_cancellation_stops_safely() {
    let library = Library::new();
    let riley = &library.riley;
    let (card, _) = versions(&library, riley, CARD_A, &[b"v1", b"v2", b"v3"]);
    let plan = library.plan(policy(Some(1), None));
    put(card.path(), SAVE, b"v4");
    backup(&library, riley, card.path(), CARD_A);
    let before = library.records(riley);
    assert_eq!(library.run(policy(Some(1), None), Some(&plan.fingerprint)).unwrap_err(), REVIEW_AGAIN);
    assert_eq!(library.records(riley), before, "nothing changed");
    // A different policy is a different review.
    let plan = library.plan(policy(Some(1), None));
    assert_eq!(library.run(policy(Some(2), None), Some(&plan.fingerprint)).unwrap_err(), REVIEW_AGAIN);

    // Cancelled before the first edit: nothing changes.
    let report = library.run_at(policy(Some(1), None), Some(&plan.fingerprint), now(), &|| Err("Cleanup cancelled.".into())).unwrap();
    assert!(report.issues.iter().any(|issue| issue.contains("Cleanup cancelled.")));
    assert_eq!(library.records(riley), before);
    // Cancelled during the deletions: edits stay, the journal closes as cancelled, the rest waits.
    let deleting = Cell::new(0);
    let check = || {
        deleting.set(deleting.get() + 1);
        if deleting.get() > 2 { Err("Cleanup cancelled.".to_owned()) } else { Ok(()) }
    };
    let report = library.run_at(policy(Some(1), None), Some(&plan.fingerprint), now(), &check).unwrap();
    assert_eq!(report.versions_removed, 3);
    assert_eq!(report.blobs_deleted, 1, "{report:#?}");
    assert!(pending_journals(library.root(), riley).unwrap().is_empty());
    let rest = library.plan(policy(Some(1), None));
    assert_eq!(rest.blob_count(), 2);
}

#[test]
fn unreadable_history_files_skip_that_gamer() {
    let library = Library::new();
    let riley = &library.riley;
    versions(&library, riley, CARD_A, &[b"v1", b"v2"]);
    let edits = library.root().join(SAVES_DIR).join(riley).join("edits");
    fs::create_dir_all(&edits).unwrap();
    // This could have been a pin.
    fs::write(edits.join(format!("{}.json", Uuid::new_v4())), b"not json").unwrap();
    let plan = library.plan(policy(Some(1), None));
    assert!(plan.is_empty());
    assert!(plan.issues.iter().any(|issue| issue.contains("could not read")), "{:?}", plan.issues);
}

#[test]
fn windows_folder_metadata_files_do_not_block_cleanup() {
    let library = Library::new();
    let riley = &library.riley;
    versions(&library, riley, CARD_A, &[b"v1", b"v2"]);
    let gamer = library.root().join(SAVES_DIR).join(riley);
    fs::create_dir_all(gamer.join("edits")).unwrap();
    for (folder, name) in [("sessions", "desktop.ini"), ("sessions", "Thumbs.db"), ("edits", ".DS_Store"), ("edits", "._notes.json")] {
        fs::write(gamer.join(folder).join(name), b"folder metadata").unwrap();
    }
    let plan = library.plan(policy(Some(1), None));
    assert!(plan.issues.is_empty(), "{:?}", plan.issues);
    assert_eq!(plan.versions.len(), 1);
}

#[test]
fn storage_report_and_integrity_check() {
    let library = Library::new();
    let riley = &library.riley;
    let (_card, _) = versions(&library, riley, CARD_A, &[b"v1", b"v2"]);
    let report = storage_report(library.root(), LIBRARY).unwrap();
    let riley_storage = report.gamers.iter().find(|g| &g.gamer_id == riley).unwrap();
    // v1, v2, clock and garden.
    assert_eq!((riley_storage.sessions, riley_storage.versions, riley_storage.blobs, riley_storage.bytes), (2, 3, 4, 2 + 2 + 5 + 6));
    assert_eq!((riley_storage.name.as_str(), riley_storage.archived, riley_storage.unreferenced_blobs), ("Riley", false, 0));
    assert_eq!(report.total_bytes, 15);
    assert_eq!(serde_json::to_value(riley_storage).unwrap()["unreferencedBytes"], 0);

    let clean = verify_storage(library.root(), LIBRARY, &|| Ok(()), &mut |_| {}).unwrap();
    assert_eq!((clean.checked, clean.damaged.len(), clean.missing.len(), clean.unreferenced), (4, 0, 0, 0));

    fs::write(library.blob(riley, b"v2"), b"bitrot").unwrap();
    fs::remove_file(library.blob(riley, b"clock")).unwrap();
    fs::write(library.root().join(SAVES_DIR).join(riley).join("blobs").join(sha(b"stray")), b"stray").unwrap();
    let mut updates = 0;
    let checked = verify_storage(library.root(), LIBRARY, &|| Ok(()), &mut |_| updates += 1).unwrap();
    assert!(updates > 0);
    let line = line_id(riley, CARD_A, SAVE);
    assert_eq!(checked.damaged, vec![BlobIssue { gamer_id: riley.clone(), sha256: sha(b"v2"), line_ids: vec![line.clone()] }]);
    assert_eq!(checked.missing, vec![BlobIssue { gamer_id: riley.clone(), sha256: sha(b"clock"), line_ids: vec![line] }]);
    assert_eq!(checked.unreferenced, 1);
    let cancelled = verify_storage(library.root(), LIBRARY, &|| Err("The check was cancelled.".into()), &mut |_| {});
    assert_eq!(cancelled.unwrap_err(), "The check was cancelled.");
}

#[test]
fn automatic_sessions_are_version_two_and_read_back() {
    let library = Library::new();
    let riley = &library.riley;
    let card = card(b"v1", b"clock");
    let session = backup_with(&library, riley, card.path(), CARD_A, SessionPurpose::Automatic);
    assert_eq!((session.version, session.purpose), (2, Some(SessionPurpose::Automatic)));
    let (loaded, issues) = load_sessions(library.root(), riley).unwrap();
    assert!(issues.is_empty());
    assert_eq!(loaded[0], session);
    let history = backup::history(library.root(), LIBRARY, Some(CARD_A)).unwrap();
    assert_eq!(history.sessions[0].purpose, SessionPurpose::Automatic);
    assert_eq!(serde_json::to_value(&history.sessions[0]).unwrap()["purpose"], "automatic");
    // Manual backups stay version 1; pre-restore sessions are written only by restores.
    let manual = backup(&library, riley, card.path(), CARD_A);
    assert_eq!((manual.version, manual.purpose), (1, None));
    let found = discovered(card.path());
    let selected = BTreeSet::from([SAVE.to_owned()]);
    let request = BackupRequest {
        library_root: library.root(),
        library_id: LIBRARY,
        gamer_id: riley,
        gamer_source: GamerSource::Assigned,
        card_root: card.path(),
        card: source(CARD_A),
        discovery: &found,
        selected: &selected,
    };
    assert!(back_up_as(&request, SessionPurpose::PreRestore, &|| Ok(()), &mut |_| {}).is_err());
    // Automatic versions take part in retention like any other.
    assert_eq!(visible(&library, &line_id(riley, CARD_A, SAVE)), vec![session.id.clone()]);
}
