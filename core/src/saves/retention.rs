//! Retention of historical save versions and reference-aware cleanup of stored contents.
//!
//! Retention works per history line (one gamer, source card, firmware profile
//! and card-relative primary file, see [`super::history`]). For each line the
//! visible versions are ordered newest first and checked against the library's
//! policy:
//!
//! - always kept: the line's latest version, every pinned version, and every
//!   version of a pre-restore session whose restore `failed` or never recorded
//!   a result (`incomplete`), because that session holds the card's originals;
//! - removed (`count`): versions beyond `maxVersions`, counting the latest;
//! - removed (`age`): historical versions captured more than `maxAgeDays` ago;
//! - collected (`removed`): versions already hidden by an earlier removal whose
//!   stored contents no kept version needs.
//!
//! A version is kept or removed as a whole (its primary file and companions).
//! Removing versions appends one immutable `remove` edit per line with
//! `"reason": "retention"`, exactly like a manual removal.
//!
//! Stored contents (`Saves/<gamer>/blobs/<sha256>`) are collected per gamer
//! only. The referenced set holds every capture (primary and companion) that
//! belongs to a kept version, every capture of a protected pre-restore session
//! and, defensively, every capture that maps to no derived version. A blob is
//! collectable when it is a regular, single-link file with a valid lower-case
//! SHA-256 name that is not referenced. Manifests, edits, restore records, the
//! catalog, other gamers, other files and the SD card are never touched. A
//! gamer whose sessions, edits or restore records could not all be read is
//! skipped with an issue, because an unreadable file may hold a pin or a reference.
//!
//! Crash safety: callers hold the library's writer lock. Per gamer the edits
//! are written first, then a journal `Saves/<gamer>/cleanup/<id>.json` listing
//! the edits and blobs, then the blobs are deleted, then `<id>.result.json` is
//! written. A crash never leaves a visible version without its contents; the
//! next cleanup recomputes the plan, finishes the collection and closes the
//! interrupted journal.
use super::backup::{self, canonical_uuid, clear_staging, ensure_dir, gamer_dir, hash_file, lineage, valid_sha, EntryOutcome, Session, SessionEntry};
use super::history::{self, Change, Derived, Edit, RemovalReason, SaveVersion, Scope};
use super::restore::{load_summaries, RecordedStatus};
use crate::gamers::{self, Gamer, StoreState, SAVES_DIR};
use crate::native::{self, describe, Outcome};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub const JOURNAL_FORMAT: &str = "ROMnomicon-SaveCleanup";
pub const RESULT_FORMAT: &str = "ROMnomicon-SaveCleanupResult";
pub const JOURNAL_VERSION: u32 = 1;
pub const DEFAULT_MAX_VERSIONS: u32 = 20;
pub const MIN_RETENTION_VERSIONS: u32 = 1;
pub const MAX_RETENTION_VERSIONS: u32 = 1000;
pub const MAX_RETENTION_DAYS: u32 = 36500;
/// Versions listed in a preview; `versionCount` has the total.
pub const MAX_LISTED_VERSIONS: usize = 500;
const MAX_JOURNAL_BYTES: u64 = 64 << 20;
const DAY_MS: u64 = 86_400_000;

pub const REVIEW_AGAIN: &str = "Review the cleanup again.";
const MISSING_CONTENTS: &str = "Stored contents of this version are missing, so it is kept. Run Check stored saves.";
const MISSING_COMPANIONS: &str =
    "Some companion files were not captured with this version, so it is kept as an incomplete snapshot.";

// ----- Policy -----

/// Per-library retention for historical versions of each history line.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RetentionPolicy {
    /// Versions kept per line, counting the latest; `None` keeps every version.
    pub max_versions: Option<u32>,
    /// Historical versions older than this many days are removed; `None` has no age limit.
    pub max_age_days: Option<u32>,
    /// Apply the policy after each complete backup.
    #[serde(default)]
    pub auto_cleanup: bool,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self { max_versions: Some(DEFAULT_MAX_VERSIONS), max_age_days: None, auto_cleanup: false }
    }
}

impl RetentionPolicy {
    pub fn validate(&self) -> Outcome<()> {
        if self.max_versions.is_some_and(|max| !(MIN_RETENTION_VERSIONS..=MAX_RETENTION_VERSIONS).contains(&max)) {
            return Err(format!(
                "Keep between {MIN_RETENTION_VERSIONS} and {MAX_RETENTION_VERSIONS} versions per save, or keep every version."
            ));
        }
        if self.max_age_days.is_some_and(|days| !(1..=MAX_RETENTION_DAYS).contains(&days)) {
            return Err(format!("Remove versions older than 1 to {MAX_RETENTION_DAYS} days, or set no age limit."));
        }
        Ok(())
    }

    /// Same version and age limits (the automatic flag is ignored).
    pub fn same_limits(&self, other: &RetentionPolicy) -> bool {
        self.max_versions == other.max_versions && self.max_age_days == other.max_age_days
    }

    /// Every version `previous` keeps is also kept by this policy.
    pub fn keeps_at_least(&self, previous: &RetentionPolicy) -> bool {
        let wider = |new: Option<u32>, old: Option<u32>| match (new, old) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(new), Some(old)) => new >= old,
        };
        wider(self.max_versions, previous.max_versions) && wider(self.max_age_days, previous.max_age_days)
    }
}

// ----- Wire types -----

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum CleanupReason {
    Count,
    Age,
    Removed,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CleanupVersion {
    pub gamer_id: String,
    pub line_id: String,
    pub session_id: String,
    pub title: String,
    pub card_name: String,
    pub captured_at: String,
    /// The version's primary file plus its companions.
    pub size: u64,
    pub reason: CleanupReason,
    /// Orders versions captured within the same second.
    #[serde(skip)]
    pub captured_ms: u64,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IncompleteVersion {
    pub line_id: String,
    pub session_id: String,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveCleanupPreview {
    pub token: Option<String>,
    pub policy: RetentionPolicy,
    pub versions: Vec<CleanupVersion>,
    pub version_count: usize,
    pub blobs: usize,
    pub bytes: u64,
    pub kept_pinned: usize,
    pub kept_latest: usize,
    pub incomplete: Vec<IncompleteVersion>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum CleanupPhase {
    Versions,
    Contents,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveCleanupProgress {
    pub phase: CleanupPhase,
    pub done: usize,
    pub total: usize,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveCleanupReport {
    pub at: String,
    pub versions_removed: usize,
    pub blobs_deleted: usize,
    pub bytes_freed: u64,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveStorageGamer {
    pub gamer_id: String,
    pub name: String,
    pub archived: bool,
    pub sessions: usize,
    pub versions: usize,
    pub blobs: usize,
    pub bytes: u64,
    pub unreferenced_blobs: usize,
    pub unreferenced_bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveStorageReport {
    pub gamers: Vec<SaveStorageGamer>,
    pub total_bytes: u64,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveIntegrityProgress {
    pub done: usize,
    pub total: usize,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BlobIssue {
    pub gamer_id: String,
    pub sha256: String,
    pub line_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveIntegrityReport {
    pub checked: usize,
    pub damaged: Vec<BlobIssue>,
    pub missing: Vec<BlobIssue>,
    pub unreferenced: usize,
    pub issues: Vec<String>,
}

// ----- Journal records -----

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct JournalPolicy {
    max_versions: Option<u32>,
    max_age_days: Option<u32>,
}

/// Published before any blob of the gamer is deleted.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Journal {
    format: String,
    version: u32,
    id: String,
    library_id: String,
    gamer_id: String,
    started_at: String,
    policy: JournalPolicy,
    /// Retention edits written by this cleanup.
    edits: Vec<String>,
    /// Blobs this cleanup deletes.
    blobs: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum JournalStatus {
    Completed,
    Cancelled,
    /// An interrupted cleanup that a later cleanup finished.
    Recovered,
}

/// Published after the gamer's deletions.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct JournalResult {
    format: String,
    version: u32,
    id: String,
    finished_at: String,
    status: JournalStatus,
    blobs_deleted: usize,
    bytes_freed: u64,
    #[serde(default)]
    issues: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recovered_by: Option<String>,
}

// ----- Plan -----

/// What one gamer's cleanup does.
#[derive(Clone, Debug)]
struct GamerPlan {
    gamer_id: String,
    name: String,
    edits: Vec<Edit>,
    /// Lines (gamer-relative lineage) and the version sessions to hide.
    removals: Vec<(String, Vec<String>)>,
    /// Collectable blobs and their sizes.
    blobs: Vec<(String, u64)>,
    /// Journals without a result.
    pending: Vec<String>,
}

/// A computed cleanup. Its `fingerprint` binds a preview to the exact versions
/// and contents; [`run_cleanup`] recomputes it before changing anything.
#[derive(Clone, Debug)]
pub struct CleanupPlan {
    pub library_id: String,
    pub policy: RetentionPolicy,
    pub fingerprint: String,
    /// Every version that leaves the history or whose contents are collected.
    pub versions: Vec<CleanupVersion>,
    pub kept_pinned: usize,
    pub kept_latest: usize,
    pub incomplete: Vec<IncompleteVersion>,
    /// Gamers skipped, interrupted earlier cleanups and unreadable files.
    pub issues: Vec<String>,
    gamers: Vec<GamerPlan>,
}

impl CleanupPlan {
    pub fn blob_count(&self) -> usize {
        self.gamers.iter().map(|gamer| gamer.blobs.len()).sum()
    }

    pub fn bytes(&self) -> u64 {
        self.gamers.iter().flat_map(|gamer| &gamer.blobs).map(|(_, size)| size).sum()
    }

    /// Nothing would be removed or deleted.
    pub fn is_empty(&self) -> bool {
        self.versions.is_empty() && self.blob_count() == 0
    }

    pub fn preview(&self, token: Option<String>) -> SaveCleanupPreview {
        SaveCleanupPreview {
            token,
            policy: self.policy,
            versions: self.versions.iter().take(MAX_LISTED_VERSIONS).cloned().collect(),
            version_count: self.versions.len(),
            blobs: self.blob_count(),
            bytes: self.bytes(),
            kept_pinned: self.kept_pinned,
            kept_latest: self.kept_latest,
            incomplete: self.incomplete.clone(),
        }
    }
}

/// The ready catalog's gamers; empty without a catalog.
fn catalog(library_root: &Path, library_id: &str) -> Outcome<Vec<Gamer>> {
    let status = gamers::status(library_root, library_id)?;
    match status.state {
        StoreState::Ready => Ok(status.gamers),
        StoreState::Missing => Ok(Vec::new()),
        StoreState::ForeignLibrary => {
            Err("The library's Saves catalog belongs to another library. Review it in Settings > Gamers.".into())
        }
        _ => Err(status.error.unwrap_or_else(|| "The Saves catalog is unavailable.".into())),
    }
}

/// Checks that `path` is absent (`false`) or a real folder (`true`).
fn real_dir(path: &Path, label: &str) -> Outcome<bool> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(describe(error)),
        Ok(meta) if native::is_link(&meta) || !meta.is_dir() => Err(format!("{label} is a link or not a folder.")),
        Ok(_) => Ok(true),
    }
}

/// Stored blobs of one gamer by SHA-256 with their sizes. Files that are not
/// named like blobs are ignored; links and folders with blob names are reported.
fn list_blobs(library_root: &Path, gamer_id: &str, issues: &mut Vec<String>) -> Outcome<BTreeMap<String, u64>> {
    let gamer = gamer_dir(library_root, gamer_id);
    let blobs = gamer.join("blobs");
    let mut found = BTreeMap::new();
    if !real_dir(&gamer, &format!("Saves/{gamer_id}"))? || !real_dir(&blobs, &format!("Saves/{gamer_id}/blobs"))? {
        return Ok(found);
    }
    for item in fs::read_dir(&blobs).map_err(describe)? {
        let item = item.map_err(describe)?;
        let name = item.file_name().to_string_lossy().into_owned();
        if !valid_sha(&name) {
            continue;
        }
        match fs::symlink_metadata(item.path()) {
            Ok(meta) if meta.is_file() && !native::is_link(&meta) => {
                found.insert(name, meta.len());
            }
            Ok(_) => issues.push(format!("Saves/{gamer_id}/blobs/{name} is a link or not a file; it was left alone.")),
            Err(error) => issues.push(format!("Saves/{gamer_id}/blobs/{name} could not be read ({}).", describe(error))),
        }
    }
    Ok(found)
}

/// Cleanup journals of one gamer that never recorded a result.
fn pending_journals(library_root: &Path, gamer_id: &str) -> Outcome<Vec<String>> {
    let gamer = gamer_dir(library_root, gamer_id);
    let dir = gamer.join("cleanup");
    if !real_dir(&gamer, &format!("Saves/{gamer_id}"))? || !real_dir(&dir, &format!("Saves/{gamer_id}/cleanup"))? {
        return Ok(Vec::new());
    }
    let mut names = BTreeSet::new();
    for item in fs::read_dir(&dir).map_err(describe)? {
        names.insert(item.map_err(describe)?.file_name().to_string_lossy().into_owned());
    }
    Ok(names
        .iter()
        .filter_map(|name| name.strip_suffix(".json"))
        .filter(|id| canonical_uuid(id) && !names.contains(&format!("{id}.result.json")))
        .map(str::to_owned)
        .collect())
}

fn interrupted_message(name: &str) -> String {
    format!("An earlier cleanup of {name}'s saves was interrupted. The next cleanup finishes it.")
}

/// Pre-restore sessions per destination gamer whose restore failed or never
/// recorded a result, and gamers whose restore records could not all be read.
fn restore_protections(
    library_root: &Path,
    library_id: &str,
    gamers: &[Gamer],
    issues: &mut Vec<String>,
) -> (BTreeMap<String, BTreeSet<String>>, BTreeSet<String>) {
    let mut protected = BTreeMap::<String, BTreeSet<String>>::new();
    let mut unreadable = BTreeSet::new();
    for gamer in gamers {
        let (summaries, found) = load_summaries(library_root, library_id, &gamer.id);
        if !found.is_empty() {
            unreadable.insert(gamer.id.clone());
            issues.extend(found);
        }
        for summary in summaries {
            if matches!(summary.status, RecordedStatus::Failed | RecordedStatus::Incomplete) {
                if let Some(session) = summary.pre_restore_session {
                    protected.entry(summary.gamer_id).or_default().insert(session);
                }
            }
        }
    }
    (protected, unreadable)
}

fn version_size(version: &SaveVersion) -> u64 {
    version.summary.size + version.companions.iter().map(|companion| companion.size).sum::<u64>()
}

fn version_shas(version: &SaveVersion) -> impl Iterator<Item = &str> {
    std::iter::once(version.summary.sha256.as_str()).chain(version.companions.iter().map(|c| c.sha256.as_str()))
}

/// The line keys a captured entry belongs to: its own line, or the lines of
/// the captured primaries of its group.
fn entry_lines(session: &Session, entry: &SessionEntry) -> Vec<String> {
    let card = session.card.card_id.as_str();
    let primaries = session
        .entries
        .iter()
        .filter(|other| other.primary && other.sha256.is_some() && other.group == entry.group)
        .collect::<Vec<_>>();
    if entry.primary || primaries.is_empty() {
        vec![lineage(card, entry.profile.as_deref(), &entry.path)]
    } else {
        primaries.iter().map(|primary| lineage(card, primary.profile.as_deref(), &primary.path)).collect()
    }
}

/// Every captured hash of the gamer's sessions.
fn session_shas(sessions: &[Session]) -> BTreeSet<String> {
    sessions.iter().flat_map(|session| &session.entries).filter_map(|entry| entry.sha256.clone()).collect()
}

struct GamerDecision {
    removals: Vec<(String, Vec<String>)>,
    versions: Vec<CleanupVersion>,
    referenced: BTreeSet<String>,
    kept_pinned: usize,
    kept_latest: usize,
    incomplete: Vec<IncompleteVersion>,
}

/// Decides one gamer's lines. Pure: reads nothing from disk.
fn decide(
    gamer_id: &str,
    sessions: &[Session],
    lines: &[Derived],
    policy: &RetentionPolicy,
    protected: &BTreeSet<String>,
    stored: &BTreeMap<String, u64>,
    now_ms: u64,
) -> GamerDecision {
    let cutoff = policy.max_age_days.map(|days| now_ms.saturating_sub(u64::from(days) * DAY_MS));
    let mut decision = GamerDecision {
        removals: Vec::new(),
        versions: Vec::new(),
        referenced: BTreeSet::new(),
        kept_pinned: 0,
        kept_latest: 0,
        incomplete: Vec::new(),
    };
    // (line key, any spanned session) -> the version's first session, and kept versions.
    let mut version_of = BTreeMap::<(String, String), String>::new();
    let mut kept = BTreeSet::<(String, String)>::new();
    let is_protected = |version: &SaveVersion| version.spanned_sessions().iter().any(|id| protected.contains(id));
    let entry = |version: &SaveVersion, reason| CleanupVersion {
        gamer_id: gamer_id.to_owned(),
        line_id: String::new(),
        session_id: version.summary.session_id.clone(),
        title: String::new(),
        card_name: version.card.name.clone(),
        captured_at: version.summary.captured_at.clone(),
        size: version_size(version),
        reason,
        captured_ms: version.summary.captured_ms,
    };
    let mut hidden_candidates = Vec::new();
    for line in lines {
        for version in line.visible.iter().chain(&line.hidden) {
            for session in version.spanned_sessions() {
                version_of.insert((line.key.clone(), session.clone()), version.summary.session_id.clone());
            }
        }
        let mut removed = Vec::new();
        for (index, version) in line.visible.iter().rev().enumerate() {
            let over_count = policy.max_versions.is_some_and(|max| index >= max as usize);
            let over_age = cutoff.is_some_and(|cutoff| version.summary.captured_ms < cutoff);
            let keep = if !over_count && !over_age {
                true
            } else if version.latest {
                decision.kept_latest += 1;
                true
            } else if version.pinned {
                decision.kept_pinned += 1;
                true
            } else {
                is_protected(version)
            };
            if keep {
                kept.insert((line.key.clone(), version.summary.session_id.clone()));
                decision.referenced.extend(version_shas(version).map(str::to_owned));
                continue;
            }
            let mut item = entry(version, if over_count { CleanupReason::Count } else { CleanupReason::Age });
            item.line_id = line.line.id.clone();
            item.title = line.line.title.clone();
            decision.versions.push(item);
            removed.push(version.summary.session_id.clone());
        }
        for version in &line.hidden {
            if is_protected(version) {
                kept.insert((line.key.clone(), version.summary.session_id.clone()));
                decision.referenced.extend(version_shas(version).map(str::to_owned));
            } else {
                hidden_candidates.push((line, version));
            }
        }
        if !removed.is_empty() {
            removed.sort();
            decision.removals.push((line.key.clone(), removed));
        }
    }

    // Captures belonging to kept versions, protected sessions or no version stay referenced.
    for session in sessions {
        let protected_session = protected.contains(&session.id);
        for item in session.entries.iter().filter(|entry| entry.sha256.is_some()) {
            let sha = item.sha256.clone().unwrap_or_default();
            let keep = protected_session
                || entry_lines(session, item).into_iter().any(|key| {
                    match version_of.get(&(key.clone(), session.id.clone())) {
                        None => true,
                        Some(version) => kept.contains(&(key, version.clone())),
                    }
                });
            if keep {
                decision.referenced.insert(sha);
            }
        }
    }

    // Already hidden versions whose contents are now collectable.
    for (line, version) in hidden_candidates {
        if version_shas(version).any(|sha| stored.contains_key(sha) && !decision.referenced.contains(sha)) {
            let mut item = entry(version, CleanupReason::Removed);
            item.line_id = line.line.id.clone();
            item.title = line.line.title.clone();
            decision.versions.push(item);
        }
    }

    // Kept versions whose group is not complete in storage are flagged.
    for line in lines {
        for version in line.visible.iter().rev() {
            if !kept.contains(&(line.key.clone(), version.summary.session_id.clone())) {
                continue;
            }
            let message = if version_shas(version).any(|sha| !stored.contains_key(sha)) {
                Some(MISSING_CONTENTS)
            } else if companions_not_captured(sessions, version) {
                Some(MISSING_COMPANIONS)
            } else {
                None
            };
            if let Some(message) = message {
                decision.incomplete.push(IncompleteVersion {
                    line_id: line.line.id.clone(),
                    session_id: version.summary.session_id.clone(),
                    title: line.line.title.clone(),
                    message: message.into(),
                });
            }
        }
    }
    decision
}

/// The version's session lists companions of its group that were not captured.
fn companions_not_captured(sessions: &[Session], version: &SaveVersion) -> bool {
    let Some(session) = sessions.iter().find(|session| session.id == version.summary.session_id) else {
        return false;
    };
    let Some(primary) = session
        .entries
        .iter()
        .find(|entry| entry.path == version.path() && entry.sha256.as_deref() == Some(version.summary.sha256.as_str()))
    else {
        return false;
    };
    primary.primary
        && session.entries.iter().any(|other| {
            !other.primary
                && other.group == primary.group
                && matches!(other.outcome, EntryOutcome::Failed | EntryOutcome::NotCopied)
        })
}

fn fingerprint(library_id: &str, policy: &RetentionPolicy, gamers: &[GamerPlan]) -> String {
    let value = serde_json::json!({
        "library": library_id,
        "maxVersions": policy.max_versions,
        "maxAgeDays": policy.max_age_days,
        "gamers": gamers.iter().map(|gamer| serde_json::json!({
            "id": gamer.gamer_id,
            "removals": gamer.removals,
            "blobs": gamer.blobs.iter().map(|(sha, _)| sha).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    });
    format!("{:x}", Sha256::digest(value.to_string().as_bytes()))
}

/// Computes the cleanup of every gamer (or only `only_gamer`) under `policy`.
/// Read-only; creates nothing. `now_ms` is the current time in milliseconds.
pub fn plan_cleanup(
    library_root: &Path,
    library_id: &str,
    policy: &RetentionPolicy,
    only_gamer: Option<&str>,
    now_ms: u64,
) -> Outcome<CleanupPlan> {
    policy.validate()?;
    let gamers = catalog(library_root, library_id)?;
    let mut plan = CleanupPlan {
        library_id: library_id.to_owned(),
        policy: *policy,
        fingerprint: String::new(),
        versions: Vec::new(),
        kept_pinned: 0,
        kept_latest: 0,
        incomplete: Vec::new(),
        issues: Vec::new(),
        gamers: Vec::new(),
    };
    let (protected, unreadable_restores) = restore_protections(library_root, library_id, &gamers, &mut plan.issues);
    let empty = BTreeSet::new();
    for gamer in gamers.iter().filter(|gamer| only_gamer.is_none_or(|id| id == gamer.id)) {
        let not_cleaned = |error: String| format!("{}'s saves were not cleaned up: {error}", gamer.name);
        let mut issues = Vec::new();
        let history = match history::load_gamer(library_root, &gamer.id, &mut issues) {
            Ok(history) => history,
            Err(error) => {
                plan.issues.push(not_cleaned(error));
                continue;
            }
        };
        // An unreadable session, edit or restore record may hold a reference or a pin.
        if !issues.is_empty() || unreadable_restores.contains(&gamer.id) {
            plan.issues.extend(issues);
            plan.issues.push(format!(
                "{}'s save history has files ROMnomicon could not read, so it was not cleaned up. Check Saves/{} first.",
                gamer.name, gamer.id
            ));
            continue;
        }
        let stored = match list_blobs(library_root, &gamer.id, &mut plan.issues) {
            Ok(stored) => stored,
            Err(error) => {
                plan.issues.push(not_cleaned(error));
                continue;
            }
        };
        let pending = match pending_journals(library_root, &gamer.id) {
            Ok(pending) => pending,
            Err(error) => {
                plan.issues.push(not_cleaned(error));
                continue;
            }
        };
        if !pending.is_empty() {
            plan.issues.push(interrupted_message(&gamer.name));
        }
        let lines = history::derive(&gamer.id, &history.sessions, &history.edits, &[]);
        let decision = decide(
            &gamer.id,
            &history.sessions,
            &lines,
            policy,
            protected.get(&gamer.id).unwrap_or(&empty),
            &stored,
            now_ms,
        );
        plan.kept_pinned += decision.kept_pinned;
        plan.kept_latest += decision.kept_latest;
        plan.incomplete.extend(decision.incomplete);
        plan.versions.extend(decision.versions);
        let blobs = stored
            .iter()
            .filter(|(sha, _)| !decision.referenced.contains(*sha))
            .map(|(sha, size)| (sha.clone(), *size))
            .collect::<Vec<_>>();
        plan.gamers.push(GamerPlan {
            gamer_id: gamer.id.clone(),
            name: gamer.name.clone(),
            edits: history.edits,
            removals: decision.removals,
            blobs,
            pending,
        });
    }
    // Grouped by gamer and line, newest version first within a line.
    plan.versions.sort_by(|a, b| {
        (&a.gamer_id, a.title.to_lowercase(), &a.line_id)
            .cmp(&(&b.gamer_id, b.title.to_lowercase(), &b.line_id))
            .then_with(|| b.captured_ms.cmp(&a.captured_ms))
            .then_with(|| a.session_id.cmp(&b.session_id))
    });
    plan.fingerprint = fingerprint(library_id, policy, &plan.gamers);
    Ok(plan)
}

// ----- Running -----

/// One cleanup run. `expected` is the reviewed plan's fingerprint; `None` for
/// an automatic cleanup under an approved policy.
pub struct CleanupRun<'a> {
    pub library_root: &'a Path,
    pub library_id: &'a str,
    pub policy: &'a RetentionPolicy,
    pub only_gamer: Option<&'a str>,
    pub expected: Option<&'a str>,
    pub now_ms: u64,
}

/// Stages, verifies and publishes one JSON record in a held folder without replacing anything.
fn publish_json(dir: &Path, staging: &Path, name: &str, value: &impl Serialize, point: &'static str) -> Outcome<()> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(describe)?;
    bytes.push(b'\n');
    let mut staged = native::stage(&staging.join(format!("{}.part", Uuid::new_v4())))?;
    let result = (|| {
        backup::fault(point)?;
        staged.write_all(&bytes).map_err(describe)?;
        staged.sync_all().map_err(describe)?;
        staged.seek(SeekFrom::Start(0)).map_err(describe)?;
        let mut check = Vec::new();
        (&mut staged).take(MAX_JOURNAL_BYTES + 1).read_to_end(&mut check).map_err(describe)?;
        if check != bytes {
            return Err("the record did not verify on the library drive".to_owned());
        }
        native::publish(&staged, &dir.join(name))
    })();
    if result.is_err() {
        let _ = native::delete_open_file(&staged);
    }
    result
}

/// The gamer's held folders for journals and blob deletions.
struct Folders {
    blobs: PathBuf,
    cleanup: PathBuf,
    staging: PathBuf,
    _guards: Vec<fs::File>,
}

impl Folders {
    fn open(library_root: &Path, gamer_id: &str) -> Outcome<Self> {
        let mut guards = native::lock_path(&library_root.join(SAVES_DIR))?;
        let gamer = gamer_dir(library_root, gamer_id);
        guards.push(ensure_dir(&gamer)?);
        let blobs = gamer.join("blobs");
        let cleanup = gamer.join("cleanup");
        let staging = gamer.join("staging");
        for dir in [&blobs, &cleanup, &staging] {
            guards.push(ensure_dir(dir)?);
        }
        clear_staging(&staging)?;
        Ok(Self { blobs, cleanup, staging, _guards: guards })
    }

    fn result(&self, id: &str, status: JournalStatus, deleted: usize, freed: u64, issues: Vec<String>, recovered_by: Option<String>) -> Outcome<()> {
        let result = JournalResult {
            format: RESULT_FORMAT.into(),
            version: JOURNAL_VERSION,
            id: id.to_owned(),
            finished_at: crate::cards::now_utc(),
            status,
            blobs_deleted: deleted,
            bytes_freed: freed,
            issues,
            recovered_by,
        };
        publish_json(&self.cleanup, &self.staging, &format!("{id}.result.json"), &result, "cleanup-result")
    }
}

/// Deletes one unreferenced blob in the held blobs folder after checking it is
/// a regular, single-link file. Returns the bytes freed (0 when already gone).
fn delete_blob(blobs: &Path, sha: &str) -> Outcome<u64> {
    if !valid_sha(sha) {
        return Err("it is not a stored blob".into());
    }
    let path = blobs.join(sha);
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(describe(error)),
        Ok(meta) if native::is_link(&meta) || !meta.is_file() => return Err("it is a link or not a file".into()),
        Ok(_) => {}
    }
    let file = native::open_removable_file(&path)?;
    if native::link_count(&file)? != 1 {
        return Err("it has other hard links".into());
    }
    let size = file.metadata().map_err(describe)?.len();
    backup::fault("blob-delete")?;
    native::delete_open_file(&file)?;
    Ok(size)
}

/// Recomputes the plan, checks it against `expected`, then removes versions and
/// deletes unreferenced blobs, gamer by gamer. Callers hold the library's
/// writer lock. Cancellation (a failing `check`) stops between steps and is
/// reported in `issues`; what was done stays done and is safe.
pub fn run_cleanup(
    run: &CleanupRun<'_>,
    check: &dyn Fn() -> Outcome<()>,
    progress: &mut dyn FnMut(&SaveCleanupProgress),
) -> Outcome<SaveCleanupReport> {
    let plan = plan_cleanup(run.library_root, run.library_id, run.policy, run.only_gamer, run.now_ms)?;
    if run.expected.is_some_and(|expected| expected != plan.fingerprint) {
        return Err(REVIEW_AGAIN.into());
    }
    let mut report = SaveCleanupReport { at: crate::cards::now_utc(), issues: plan.issues.clone(), ..SaveCleanupReport::default() };
    let registered = BTreeSet::new();
    let scope = Scope { library_root: run.library_root, library_id: run.library_id, roms: &[], registered: &registered };
    let line_total = plan.gamers.iter().map(|gamer| gamer.removals.len()).sum::<usize>();
    let blob_total = plan.blob_count();
    let (mut lines_done, mut blobs_done) = (0usize, 0usize);
    let stopped = |error: String| format!("The cleanup stopped ({error}). What it removed stays removed; the next cleanup finishes the rest.");

    for gamer in &plan.gamers {
        if gamer.removals.is_empty() && gamer.blobs.is_empty() && gamer.pending.is_empty() {
            continue;
        }
        // 1. Edits first, so no visible version ever loses its contents.
        let mut existing = gamer.edits.clone();
        let mut edit_ids = Vec::new();
        for (line, sessions) in &gamer.removals {
            progress(&SaveCleanupProgress { phase: CleanupPhase::Versions, done: lines_done, total: line_total });
            if let Err(error) = check() {
                report.issues.push(stopped(error));
                return Ok(report);
            }
            let change = Change::Remove { line: line.clone(), sessions: sessions.clone(), reason: Some(RemovalReason::Retention) };
            let edit = history::write_edit(&scope, &gamer.gamer_id, &existing, change).map_err(stopped)?;
            report.versions_removed += sessions.len();
            edit_ids.push(edit.id.clone());
            existing.push(edit);
            lines_done += 1;
        }
        progress(&SaveCleanupProgress { phase: CleanupPhase::Versions, done: lines_done, total: line_total });

        // 2. The journal, then 3. the deletions, then 4. the result.
        let folders = Folders::open(run.library_root, &gamer.gamer_id).map_err(stopped)?;
        let id = Uuid::new_v4().to_string();
        let journal = Journal {
            format: JOURNAL_FORMAT.into(),
            version: JOURNAL_VERSION,
            id: id.clone(),
            library_id: run.library_id.to_owned(),
            gamer_id: gamer.gamer_id.clone(),
            started_at: crate::cards::now_utc(),
            policy: JournalPolicy { max_versions: run.policy.max_versions, max_age_days: run.policy.max_age_days },
            edits: edit_ids,
            blobs: gamer.blobs.iter().map(|(sha, _)| sha.clone()).collect(),
        };
        publish_json(&folders.cleanup, &folders.staging, &format!("{id}.json"), &journal, "cleanup-journal").map_err(stopped)?;
        let (mut deleted, mut freed, mut issues) = (0usize, 0u64, Vec::new());
        let mut status = JournalStatus::Completed;
        for (sha, _) in &gamer.blobs {
            progress(&SaveCleanupProgress { phase: CleanupPhase::Contents, done: blobs_done, total: blob_total });
            if let Err(error) = check() {
                issues.push(stopped(error));
                status = JournalStatus::Cancelled;
                break;
            }
            match delete_blob(&folders.blobs, sha) {
                Ok(size) => {
                    deleted += 1;
                    freed += size;
                }
                Err(error) => issues.push(format!("Saves/{}/blobs/{sha} was left alone ({error}).", gamer.gamer_id)),
            }
            blobs_done += 1;
        }
        report.blobs_deleted += deleted;
        report.bytes_freed += freed;
        report.issues.extend(issues.iter().cloned());
        folders.result(&id, status, deleted, freed, issues, None).map_err(stopped)?;
        if status == JournalStatus::Cancelled {
            return Ok(report);
        }
        for earlier in &gamer.pending {
            folders.result(earlier, JournalStatus::Recovered, 0, 0, Vec::new(), Some(id.clone())).map_err(stopped)?;
        }
        if !gamer.pending.is_empty() {
            let message = interrupted_message(&gamer.name);
            report.issues.retain(|issue| issue != &message);
            report.issues.push(format!("This cleanup finished an interrupted cleanup of {}'s saves.", gamer.name));
        }
    }
    progress(&SaveCleanupProgress { phase: CleanupPhase::Contents, done: blobs_done, total: blob_total });
    Ok(report)
}

// ----- Storage report and integrity -----

/// Storage use per gamer. Read-only.
pub fn storage_report(library_root: &Path, library_id: &str) -> Outcome<SaveStorageReport> {
    let mut report = SaveStorageReport::default();
    for gamer in catalog(library_root, library_id)? {
        let loaded = history::load_gamer(library_root, &gamer.id, &mut report.issues).and_then(|history| {
            let stored = list_blobs(library_root, &gamer.id, &mut report.issues)?;
            Ok((history, stored, pending_journals(library_root, &gamer.id)?))
        });
        let (history, stored, pending) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                report.issues.push(history::unreadable_gamer(&gamer.name, &error));
                continue;
            }
        };
        if !pending.is_empty() {
            report.issues.push(interrupted_message(&gamer.name));
        }
        let referenced = session_shas(&history.sessions);
        let lines = history::derive(&gamer.id, &history.sessions, &history.edits, &[]);
        let unreferenced = stored.iter().filter(|(sha, _)| !referenced.contains(*sha)).collect::<Vec<_>>();
        let bytes = stored.values().sum::<u64>();
        report.total_bytes += bytes;
        report.gamers.push(SaveStorageGamer {
            gamer_id: gamer.id.clone(),
            name: gamer.name.clone(),
            archived: gamer.archived,
            sessions: history.sessions.len(),
            versions: lines.iter().map(|line| line.visible.len()).sum(),
            blobs: stored.len(),
            bytes,
            unreferenced_blobs: unreferenced.len(),
            unreferenced_bytes: unreferenced.iter().map(|(_, size)| **size).sum(),
        });
    }
    Ok(report)
}

/// Re-hashes every stored blob and lists damaged and missing contents with the
/// lines whose visible versions need them. Read-only; `check` cancels.
pub fn verify_storage(
    library_root: &Path,
    library_id: &str,
    check: &dyn Fn() -> Outcome<()>,
    progress: &mut dyn FnMut(&SaveIntegrityProgress),
) -> Outcome<SaveIntegrityReport> {
    let mut report = SaveIntegrityReport::default();
    let mut work = Vec::new();
    for gamer in catalog(library_root, library_id)? {
        let loaded = history::load_gamer(library_root, &gamer.id, &mut report.issues)
            .and_then(|history| Ok((history, list_blobs(library_root, &gamer.id, &mut report.issues)?)));
        let (history, stored) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                report.issues.push(history::unreadable_gamer(&gamer.name, &error));
                continue;
            }
        };
        let mut needed = BTreeMap::<String, BTreeSet<String>>::new();
        for line in history::derive(&gamer.id, &history.sessions, &history.edits, &[]) {
            for version in &line.visible {
                for sha in version_shas(version) {
                    needed.entry(sha.to_owned()).or_default().insert(line.line.id.clone());
                }
            }
        }
        let referenced = session_shas(&history.sessions);
        report.unreferenced += stored.keys().filter(|sha| !referenced.contains(*sha)).count();
        for (sha, lines) in &needed {
            if !stored.contains_key(sha) {
                report.missing.push(BlobIssue { gamer_id: gamer.id.clone(), sha256: sha.clone(), line_ids: lines.iter().cloned().collect() });
            }
        }
        work.push((gamer.id, stored, needed));
    }
    let total = work.iter().map(|(_, stored, _)| stored.len()).sum();
    for (gamer_id, stored, needed) in work {
        let blobs = gamer_dir(library_root, &gamer_id).join("blobs");
        for sha in stored.keys() {
            progress(&SaveIntegrityProgress { done: report.checked, total });
            check()?;
            let hashed = native::open_regular(&blobs.join(sha)).and_then(|mut file| hash_file(&mut file, check));
            match hashed {
                Ok((actual, _)) if &actual == sha => {}
                Ok(_) => report.damaged.push(BlobIssue {
                    gamer_id: gamer_id.clone(),
                    sha256: sha.clone(),
                    line_ids: needed.get(sha).map(|lines| lines.iter().cloned().collect()).unwrap_or_default(),
                }),
                Err(error) => {
                    check()?;
                    report.issues.push(format!("Saves/{gamer_id}/blobs/{sha} could not be read ({error})."));
                }
            }
            report.checked += 1;
        }
    }
    progress(&SaveIntegrityProgress { done: report.checked, total });
    Ok(report)
}

#[cfg(test)]
mod tests;
