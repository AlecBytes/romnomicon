//! Versioned, deduplicated manual save backups into a gamer's history.
//!
//! A backup copies the progress files of one reviewed save discovery from a
//! mounted SD card into the managed library's portable Saves store:
//!
//! ```text
//! Saves/catalog.json                     gamer identities (see crate::gamers)
//! Saves/<gamer>/blobs/<sha256>           verified file contents, one per distinct content
//! Saves/<gamer>/sessions/<session>.json  one committed manifest per backup session
//! Saves/<gamer>/staging/                 in-progress copies; cleared at the next backup
//! ```
//!
//! Contents are deduplicated per gamer only. A session manifest records the
//! complete inventory of the card at the time (selected, not selected, failed
//! and missing files) and is committed last with a single verified publish, so a
//! crash leaves either the previous history or the new session, plus at most
//! some unreferenced verified blobs that later sessions reuse after re-hashing.
//!
//! History is derived from the manifests alone; there is no separate index to
//! drift, and ROM index rebuilds or app-data loss never touch it. A history
//! line (lineage) is one source card, firmware profile and card-relative file,
//! so divergent cards keep separate histories. The card is only read: nothing
//! is written to it, including its last-sync time.
//!
//! Callers hold the library's cross-process writer lock for [`back_up`].
use super::{check_root, denied, Discovery, LocationSource, RuleSummary, LocationState, MatchConfidence, MatchStatus, RomIdentity, SaveFile, SaveKind};
use crate::bios::Firmware;
use crate::cards::CardSlot;
use crate::gamers::{self, StoreState, SAVES_DIR};
use crate::native::{self, describe, Entry as Found, Outcome};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

pub const SESSION_FORMAT: &str = "ROMnomicon-SaveSession";
/// Version of ordinary backup manifests.
pub const SESSION_VERSION: u32 = 1;
/// Version of pre-restore and automatic manifests (`purpose`, and `restore` for pre-restore). Readers accept
/// versions up to this one; newer manifests are reported and skipped, never rewritten.
pub const MAX_SESSION_VERSION: u32 = 2;
/// Save files and states larger than this are not backed up.
pub const MAX_SAVE_BYTES: u64 = 256 << 20;
const MAX_SESSION_BYTES: u64 = 32 << 20;
/// Free space kept on the library drive beyond the copied bytes.
pub(crate) const SPACE_MARGIN: u64 = 16 << 20;
const BUFFER: usize = 1 << 16;

// ----- Manifest types -----

/// Whether the gamer was the card's default or chosen for this backup only.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum GamerSource {
    Assigned,
    Override,
}

/// The card's owner-confirmed details when the backup ran.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceCard {
    pub card_id: String,
    pub name: String,
    #[serde(default)]
    pub device: Option<String>,
    #[serde(default)]
    pub firmware: Option<Firmware>,
    #[serde(default)]
    pub firmware_version: Option<String>,
    #[serde(default)]
    pub slot: Option<CardSlot>,
}

/// The save rule the discovery used.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionRule {
    pub id: String,
    pub label: String,
    pub verified_release: String,
    pub release_verified: bool,
    pub card_verified: bool,
}

impl From<&RuleSummary> for SessionRule {
    fn from(rule: &RuleSummary) -> Self {
        Self {
            id: rule.id.clone(),
            label: rule.label.clone(),
            verified_release: rule.verified_release.clone(),
            release_verified: rule.release_verified,
            card_verified: rule.card_verified,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SessionStatus {
    /// Every selected file was captured and verified.
    Complete,
    /// Some selected files could not be read, or the card inventory was incomplete.
    Partial,
    /// The session stopped early (cancelled, card removed or library unavailable).
    /// Files captured before that point are kept and recorded.
    Interrupted,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum EntryOutcome {
    /// First capture of this history line.
    New,
    /// Contents differ from the line's previous capture. The blob may be reused
    /// (for example when a save returns to an earlier state).
    Changed,
    /// Same contents as the line's previous capture; no new version.
    Unchanged,
    /// Selected but not captured; see the entry message.
    Failed,
    /// Captured before but no longer on the card. The earlier versions are kept.
    Missing,
    /// On the card but not selected for this session.
    NotSelected,
    /// Selected, but the session stopped before this file.
    NotCopied,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionEntry {
    /// Card-relative path.
    pub path: String,
    pub location: String,
    pub source: LocationSource,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub subprofile: Option<String>,
    pub kind: SaveKind,
    #[serde(default)]
    pub slot: Option<String>,
    #[serde(default)]
    pub auto_slot: bool,
    /// The game name the firmware used: a ROM filename or its stem.
    pub name: String,
    #[serde(default)]
    pub core: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub system: Option<String>,
    /// Files of one save or one state slot share a group.
    pub group: String,
    pub primary: bool,
    pub rom_status: MatchStatus,
    pub rom_confidence: MatchConfidence,
    /// The single matched ROM on the card, if any.
    #[serde(default)]
    pub rom_path: Option<String>,
    #[serde(default)]
    pub rom_identity: Option<RomIdentity>,
    #[serde(default)]
    pub size: Option<u64>,
    /// The file's modification time on the card (not the backup time).
    #[serde(default)]
    pub modified_ms: Option<u64>,
    /// The captured contents, stored as `blobs/<sha256>`.
    #[serde(default)]
    pub sha256: Option<String>,
    pub outcome: EntryOutcome,
    /// The contents were already stored for this gamer.
    #[serde(default)]
    pub blob_reused: bool,
    /// The session holding this line's previous capture.
    #[serde(default)]
    pub previous_session: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessionCounts {
    pub new: usize,
    pub changed: usize,
    pub unchanged: usize,
    pub failed: usize,
    pub missing: usize,
    pub not_selected: usize,
    pub not_copied: usize,
}

impl SessionCounts {
    fn tally(entries: &[SessionEntry]) -> Self {
        let mut counts = Self::default();
        for item in entries {
            *match item.outcome {
                EntryOutcome::New => &mut counts.new,
                EntryOutcome::Changed => &mut counts.changed,
                EntryOutcome::Unchanged => &mut counts.unchanged,
                EntryOutcome::Failed => &mut counts.failed,
                EntryOutcome::Missing => &mut counts.missing,
                EntryOutcome::NotSelected => &mut counts.not_selected,
                EntryOutcome::NotCopied => &mut counts.not_copied,
            } += 1;
        }
        counts
    }
}

/// Why a session was recorded.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SessionPurpose {
    /// A manual backup (version 1 manifests have no `purpose`).
    #[default]
    Backup,
    /// A backup started by the app-running monitor when a card connected (version 2).
    Automatic,
    /// The card files a restore replaced, captured just before it (version 2).
    PreRestore,
}

/// One committed backup session: its provenance and the card's complete save inventory.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Session {
    pub format: String,
    pub version: u32,
    pub id: String,
    pub library_id: String,
    pub gamer_id: String,
    pub gamer_source: GamerSource,
    pub card: SourceCard,
    #[serde(default)]
    pub rule: Option<SessionRule>,
    pub catalog_version: String,
    /// UTC capture start and end.
    pub started_at: String,
    pub finished_at: String,
    /// Orders sessions finished within the same second.
    pub finished_ms: u64,
    pub status: SessionStatus,
    #[serde(default)]
    pub interruption: Option<String>,
    pub counts: SessionCounts,
    pub bytes_copied: u64,
    pub blobs_added: usize,
    pub blobs_reused: usize,
    #[serde(default)]
    pub warnings: Vec<String>,
    pub entries: Vec<SessionEntry>,
    /// Absent in version 1 manifests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<SessionPurpose>,
    /// The restore that made a pre-restore session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore: Option<String>,
}

/// A session without its entries, for history lists.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    pub id: String,
    pub gamer_id: String,
    pub gamer_source: GamerSource,
    pub card: SourceCard,
    pub started_at: String,
    pub finished_at: String,
    pub status: SessionStatus,
    pub interruption: Option<String>,
    pub counts: SessionCounts,
    pub bytes_copied: u64,
    pub warnings: usize,
    pub purpose: SessionPurpose,
    pub restore: Option<String>,
}

impl From<&Session> for SessionSummary {
    fn from(session: &Session) -> Self {
        Self {
            id: session.id.clone(),
            gamer_id: session.gamer_id.clone(),
            gamer_source: session.gamer_source,
            card: session.card.clone(),
            started_at: session.started_at.clone(),
            finished_at: session.finished_at.clone(),
            status: session.status,
            interruption: session.interruption.clone(),
            counts: session.counts.clone(),
            bytes_copied: session.bytes_copied,
            warnings: session.warnings.len(),
            purpose: session.purpose.unwrap_or_default(),
            restore: session.restore.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct History {
    /// Newest first.
    pub sessions: Vec<SessionSummary>,
    /// Unreadable or newer manifests, which were preserved and skipped.
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub path: Option<String>,
    pub bytes: u64,
}

// ----- Validation -----

pub(crate) fn canonical_uuid(value: &str) -> bool {
    Uuid::parse_str(value).is_ok_and(|id| id.to_string() == value)
}

pub(crate) fn valid_sha(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn validate_session(session: &Session) -> Outcome<()> {
    if session.format != SESSION_FORMAT {
        return Err("unsupported session format".into());
    }
    match (session.version, session.purpose, session.restore.as_deref()) {
        (1, None, None) | (2, Some(SessionPurpose::Backup | SessionPurpose::Automatic), None) => {}
        (2, Some(SessionPurpose::PreRestore), Some(restore)) if canonical_uuid(restore) => {}
        (1 | 2, ..) => return Err("the session purpose does not match its version".into()),
        _ => return Err("unsupported session format".into()),
    }
    for (value, what) in [
        (&session.id, "session"),
        (&session.library_id, "library"),
        (&session.gamer_id, "gamer"),
        (&session.card.card_id, "card"),
    ] {
        if !canonical_uuid(value) {
            return Err(format!("invalid {what} ID"));
        }
    }
    crate::cards::validate_timestamp("session start", &session.started_at)?;
    crate::cards::validate_timestamp("session end", &session.finished_at)?;
    for entry in &session.entries {
        crate::relative(&entry.path).map_err(|_| "unsafe entry path".to_owned())?;
        if entry.sha256.as_deref().is_some_and(|sha| !valid_sha(sha)) {
            return Err("invalid content hash".into());
        }
        let captured = matches!(entry.outcome, EntryOutcome::New | EntryOutcome::Changed | EntryOutcome::Unchanged);
        if captured != entry.sha256.is_some() {
            return Err("an entry's hash does not match its outcome".into());
        }
    }
    Ok(())
}

// ----- History -----

/// The history line a file belongs to: source card, firmware profile and path.
/// FAT and exFAT ignore case, so paths are compared without it.
pub(crate) fn lineage(card_id: &str, profile: Option<&str>, path: &str) -> String {
    format!("{card_id}|{}|{}", profile.unwrap_or("-"), path.to_lowercase())
}

pub(crate) fn gamer_dir(library_root: &Path, gamer_id: &str) -> PathBuf {
    library_root.join(SAVES_DIR).join(gamer_id)
}

/// Reads one gamer's committed sessions, oldest first. Unreadable, newer or
/// misplaced manifests are reported and skipped; nothing is changed.
pub(crate) fn load_sessions(library_root: &Path, gamer_id: &str) -> Outcome<(Vec<Session>, Vec<String>)> {
    let mut issues = Vec::new();
    let names = record_names(library_root, gamer_id, "sessions", &mut issues).map_err(|error| format!("{error}."))?;
    let dir = gamer_dir(library_root, gamer_id).join("sessions");
    let mut sessions = Vec::new();
    for name in names {
        let label = format!("Saves/{gamer_id}/sessions/{name}");
        let Some(id) = record_id(&name) else {
            issues.push(format!("{label} is not a ROMnomicon session and was ignored."));
            continue;
        };
        match read_versioned(&dir.join(&name), &label, MAX_SESSION_BYTES, MAX_SESSION_VERSION, validate_session) {
            Ok(session) if session.id == id && session.gamer_id == gamer_id => sessions.push(session),
            Ok(_) => issues.push(format!("{label} belongs to another session or gamer; it was skipped.")),
            Err(issue) => issues.push(issue),
        }
    }
    sessions.sort_by(|a, b| (a.finished_ms, &a.id).cmp(&(b.finished_ms, &b.id)));
    Ok((sessions, issues))
}

/// Names Windows, macOS and sync tools leave in folders. Record folders skip
/// them silently, so they never block cleanup.
fn folder_metadata(name: &str) -> bool {
    name.eq_ignore_ascii_case("desktop.ini") || name.eq_ignore_ascii_case("thumbs.db") || name == ".DS_Store" || name.starts_with("._")
}

/// The sorted names in record folder `Saves/<gamer>/<folder>`, without folder
/// metadata files. A missing folder lists nothing; entries that cannot be
/// listed are added to `issues`. `Err` (without a final full stop) means the
/// folder itself is unreadable, a link or not a folder.
pub(crate) fn record_names(library_root: &Path, gamer_id: &str, folder: &str, issues: &mut Vec<String>) -> Outcome<Vec<String>> {
    let gamer = gamer_dir(library_root, gamer_id);
    let dir = gamer.join(folder);
    for (path, label) in [(&gamer, gamer_id.to_owned()), (&dir, format!("{gamer_id}/{folder}"))] {
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(format!("Saves/{label} could not be read ({})", describe(error))),
            Ok(meta) if native::is_link(&meta) || !meta.is_dir() => return Err(format!("Saves/{label} is a link or not a folder")),
            Ok(_) => {}
        }
    }
    let items = fs::read_dir(&dir).map_err(|error| format!("Saves/{gamer_id}/{folder} could not be read ({})", describe(error)))?;
    let mut names = Vec::new();
    for item in items {
        match item {
            Ok(item) => names.push(item.file_name().to_string_lossy().into_owned()),
            Err(error) => issues.push(format!("Saves/{gamer_id}/{folder} could not be listed ({}).", describe(error))),
        }
    }
    names.retain(|name| !folder_metadata(name));
    names.sort();
    Ok(names)
}

/// The id of a record file named `<uuid>.json`.
pub(crate) fn record_id(name: &str) -> Option<&str> {
    name.strip_suffix(".json").filter(|id| canonical_uuid(id))
}

/// The `version` field of a JSON record, if it has one.
pub(crate) fn version_of(bytes: &[u8]) -> Option<u64> {
    serde_json::from_slice::<serde_json::Value>(bytes).ok().and_then(|value| value.get("version").and_then(|v| v.as_u64()))
}

/// Reads record `path` of at most `limit` bytes, written by a ROMnomicon no
/// newer than `max_version` and accepted by `validate`. `Err` is the issue to
/// report, naming the file as `label`.
pub(crate) fn read_versioned<T: serde::de::DeserializeOwned>(
    path: &Path,
    label: &str,
    limit: u64,
    max_version: u32,
    validate: impl FnOnce(&T) -> Outcome<()>,
) -> Result<T, String> {
    let bytes = read_record(path, limit).map_err(|error| format!("{label} could not be read ({error}); it was skipped."))?;
    if version_of(&bytes).is_some_and(|version| version > u64::from(max_version)) {
        return Err(format!("{label} was written by a newer ROMnomicon; it was preserved and skipped."));
    }
    serde_json::from_slice::<T>(&bytes)
        .map_err(describe)
        .and_then(|value| validate(&value).map(|()| value))
        .map_err(|error| format!("{label} is invalid ({error}); it was preserved and skipped."))
}

/// Reads a small regular file (a manifest or edit) of at most `limit` bytes.
/// Links, folders and larger files are refused; nothing is changed.
pub(crate) fn read_record(path: &Path, limit: u64) -> Outcome<Vec<u8>> {
    let meta = fs::symlink_metadata(path).map_err(describe)?;
    if native::is_link(&meta) || !meta.is_file() {
        return Err("it is a link or not a file".into());
    }
    if meta.len() > limit {
        return Err("it is larger than expected".into());
    }
    let mut bytes = Vec::new();
    native::open_regular(path)?.take(limit + 1).read_to_end(&mut bytes).map_err(describe)?;
    if bytes.len() as u64 > limit {
        return Err("it is larger than expected".into());
    }
    Ok(bytes)
}

/// The newest capture of each history line.
struct Latest<'s> {
    lines: BTreeMap<String, (&'s SessionEntry, &'s Session)>,
}

impl<'s> Latest<'s> {
    fn new(sessions: &'s [Session]) -> Self {
        let mut lines = BTreeMap::new();
        for session in sessions {
            for entry in &session.entries {
                if entry.sha256.is_some() {
                    lines.insert(lineage(&session.card.card_id, entry.profile.as_deref(), &entry.path), (entry, session));
                }
            }
        }
        Self { lines }
    }
}

/// The ready catalog's gamers; `None` without a catalog. A foreign, newer or
/// damaged catalog is an error.
pub(crate) fn ready_gamers(library_root: &Path, library_id: &str) -> Outcome<Option<Vec<gamers::Gamer>>> {
    let status = gamers::status(library_root, library_id)?;
    match status.state {
        StoreState::Ready => Ok(Some(status.gamers)),
        StoreState::Missing => Ok(None),
        StoreState::ForeignLibrary => {
            Err("The library's Saves catalog belongs to another library. Review it in Settings > Gamers.".into())
        }
        _ => Err(status.error.unwrap_or_else(|| "The Saves catalog is unavailable.".into())),
    }
}

/// Requires the active library's ready catalog and returns the gamer, if listed.
pub(crate) fn catalog_gamer(library_root: &Path, library_id: &str, gamer_id: &str) -> Outcome<Option<gamers::Gamer>> {
    Ok(ready_gamers(library_root, library_id)?.and_then(|gamers| gamers.into_iter().find(|gamer| gamer.id == gamer_id)))
}

/// Lists committed sessions of the given gamers (all catalog gamers when `None`),
/// optionally for one source card, newest first. Read-only.
pub fn history(library_root: &Path, library_id: &str, card_id: Option<&str>) -> Outcome<History> {
    let Some(gamers) = ready_gamers(library_root, library_id)? else {
        return Ok(History::default());
    };
    let mut result = History::default();
    let mut found = Vec::new();
    for gamer in &gamers {
        let (sessions, issues) = match load_sessions(library_root, &gamer.id) {
            Ok(loaded) => loaded,
            Err(error) => {
                result.issues.push(super::history::unreadable_gamer(&gamer.name, &error));
                continue;
            }
        };
        result.issues.extend(issues);
        found.extend(
            sessions
                .iter()
                .filter(|session| card_id.is_none_or(|card| session.card.card_id == card))
                .map(|session| (session.finished_ms, SessionSummary::from(session))),
        );
    }
    found.sort_by(|(a_ms, a), (b_ms, b)| (b_ms, &b.id).cmp(&(a_ms, &a.id)));
    result.sessions = found.into_iter().map(|(_, summary)| summary).collect();
    Ok(result)
}

/// Reads one committed session with its entries. Read-only.
pub fn session(library_root: &Path, library_id: &str, gamer_id: &str, session_id: &str) -> Outcome<Session> {
    if !canonical_uuid(gamer_id) || !canonical_uuid(session_id) {
        return Err("Invalid backup session.".into());
    }
    catalog_gamer(library_root, library_id, gamer_id)?.ok_or("That gamer is not in this library.")?;
    let (sessions, _) = load_sessions(library_root, gamer_id)?;
    sessions
        .into_iter()
        .find(|session| session.id == session_id)
        .ok_or_else(|| "That backup session was not found.".into())
}

// ----- Writing -----

#[cfg(test)]
thread_local! {
    /// Test-only fault injection: fail the nth hit of a named write step.
    /// Several points may be armed at once; each fires once.
    static FAULT: std::cell::RefCell<Vec<(&'static str, usize)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Arms a fault: the step named `point` fails after `after` successful hits.
#[cfg(test)]
pub(crate) fn inject(point: &'static str, after: usize) {
    FAULT.with(|fault| {
        let mut fault = fault.borrow_mut();
        fault.retain(|(name, _)| *name != point);
        fault.push((point, after));
    });
}

pub(crate) fn fault(point: &'static str) -> Outcome<()> {
    #[cfg(test)]
    {
        let fire = FAULT.with(|fault| {
            let mut fault = fault.borrow_mut();
            let Some(index) = fault.iter().position(|(name, _)| *name == point) else {
                return false;
            };
            if fault[index].1 == 0 {
                fault.remove(index);
                true
            } else {
                fault[index].1 -= 1;
                false
            }
        });
        if fire {
            return Err("There is not enough space on the disk. (os error 112)".into());
        }
    }
    let _ = point;
    Ok(())
}

/// Opens (creating when absent) a real folder and holds it against replacement.
pub(crate) fn ensure_dir(path: &Path) -> Outcome<File> {
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(format!("{}: {}", path.display(), describe(error))),
    }
    native::lock_dir(path)
}

/// Removes `<uuid>.part` copies left in a held staging folder by an interrupted
/// write. Anything else there is left alone.
pub(crate) fn clear_staging(staging: &Path) -> Outcome<()> {
    for item in fs::read_dir(staging).map_err(describe)? {
        let item = item.map_err(describe)?;
        let name = item.file_name().to_string_lossy().into_owned();
        let meta = fs::symlink_metadata(item.path()).map_err(describe)?;
        let leftover = name
            .strip_suffix(".part")
            .is_some_and(|id| Uuid::parse_str(id).is_ok());
        if leftover && meta.is_file() && !native::is_link(&meta) {
            let file = native::open_removable_file(&item.path())?;
            native::delete_open_file(&file)?;
        }
    }
    Ok(())
}

/// A gamer's Saves folders, held open while records and blobs are written.
/// Opening them removes copies an interrupted write left in staging.
pub(crate) struct GamerFolders {
    gamer: PathBuf,
    _guards: Vec<File>,
}

impl GamerFolders {
    /// Holds the gamer's folder, each of `folders` and its staging folder,
    /// creating any that are missing.
    pub(crate) fn open(library_root: &Path, gamer_id: &str, folders: &[&str]) -> Outcome<Self> {
        let mut guards = native::lock_path(&library_root.join(SAVES_DIR))?;
        let gamer = gamer_dir(library_root, gamer_id);
        guards.push(ensure_dir(&gamer)?);
        for folder in folders.iter().chain(&["staging"]) {
            guards.push(ensure_dir(&gamer.join(folder))?);
        }
        clear_staging(&gamer.join("staging"))?;
        Ok(Self { gamer, _guards: guards })
    }

    pub(crate) fn path(&self, folder: &str) -> PathBuf {
        self.gamer.join(folder)
    }

    pub(crate) fn stage(&self) -> Outcome<File> {
        native::stage(&self.path("staging").join(format!("{}.part", Uuid::new_v4())))
    }

    /// Stages, verifies and publishes one JSON record as `folder/name` without
    /// replacing anything. `point` names the test fault fired before the write.
    pub(crate) fn publish_record(&self, folder: &str, name: &str, value: &impl Serialize, point: &'static str, mismatch: &str) -> Outcome<()> {
        let bytes = record_bytes(value)?;
        fault(point)?;
        native::publish_verified(self.stage()?, &bytes, mismatch, |staged| native::publish(staged, &self.path(folder).join(name)))
    }
}

/// A record's stored form: pretty JSON ending in a newline.
pub(crate) fn record_bytes(value: &impl Serialize) -> Outcome<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(describe)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(crate) fn hash_file(file: &mut File, check: &dyn Fn() -> Outcome<()>) -> Outcome<(String, u64)> {
    let (sha256, size) = crate::fingerprint::sha256_file(file, check)?;
    Ok((format!("{sha256:x}"), size))
}

/// Why a file was not captured.
enum Failure {
    /// The card file could not be read safely; the session continues.
    File(String),
    /// The library could not store the copy, or the job was stopped; the session ends.
    Fatal(String),
}

struct Captured {
    sha256: String,
    size: u64,
    modified_ms: Option<u64>,
    reused: bool,
    message: Option<String>,
}

/// Blob totals of one session.
#[derive(Default)]
struct BlobTally {
    bytes_copied: u64,
    added: usize,
    reused: usize,
}

/// Records a captured file in `item`, compared with the previous version of its
/// line, and returns the capture's message.
fn record_capture(item: &mut SessionEntry, previous: Option<&SessionEntry>, captured: Captured, tally: &mut BlobTally) -> Option<String> {
    item.outcome = match previous {
        None => EntryOutcome::New,
        Some(before) if before.sha256.as_deref() == Some(captured.sha256.as_str()) => EntryOutcome::Unchanged,
        Some(_) => EntryOutcome::Changed,
    };
    if captured.reused {
        tally.reused += 1;
    } else {
        tally.added += 1;
        tally.bytes_copied += captured.size;
    }
    item.blob_reused = captured.reused;
    item.size = Some(captured.size);
    item.modified_ms = captured.modified_ms;
    item.sha256 = Some(captured.sha256);
    captured.message
}

/// Copies one card file into the gamer's blobs, verifying the staged bytes
/// and any stored copy it would reuse.
fn capture(
    card_root: &Path,
    relative: &str,
    store: &GamerFolders,
    check: &dyn Fn() -> Outcome<()>,
) -> Result<Captured, Failure> {
    use Failure::{Fatal, File as Unreadable};
    if crate::relative(relative).is_err() || denied(relative) {
        return Err(Unreadable("The path is not a save folder ROMnomicon reads.".into()));
    }
    match native::entry_under(card_root, relative) {
        Ok(Some(Found::File(_))) => {}
        Ok(None) => return Err(Unreadable("The file is no longer on the card.".into())),
        Ok(Some(_)) => return Err(Unreadable("This is no longer a file.".into())),
        Err(issue) => return Err(Unreadable(issue)),
    }
    let parent = relative.rsplit_once('/').map(|(parent, _)| card_root.join(parent));
    let _parents = native::lock_path(parent.as_deref().unwrap_or(card_root)).map_err(Unreadable)?;
    let path = card_root.join(relative);
    let mut source = native::open_regular(&path).map_err(Unreadable)?;
    match native::link_count(&source) {
        Ok(1) => {}
        Ok(_) => return Err(Unreadable("The file is a hard link, so it was not copied.".into())),
        Err(issue) => return Err(Unreadable(issue)),
    }
    let meta = source.metadata().map_err(|e| Unreadable(describe(e)))?;
    if meta.len() > MAX_SAVE_BYTES {
        return Err(Unreadable(format!("The file is larger than {} MiB.", MAX_SAVE_BYTES >> 20)));
    }
    let modified_ms = super::modified_ms(&meta);
    let mut staged = store.stage().map_err(Fatal)?;
    let result = (|| -> Result<Captured, Failure> {
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; BUFFER];
        let mut size = 0u64;
        loop {
            check().map_err(Fatal)?;
            let read = source.read(&mut buffer).map_err(|e| Unreadable(describe(e)))?;
            if read == 0 {
                break;
            }
            fault("blob-write").map_err(Fatal)?;
            staged.write_all(&buffer[..read]).map_err(|e| Fatal(describe(e)))?;
            hasher.update(&buffer[..read]);
            size += read as u64;
        }
        if size != meta.len() {
            return Err(Unreadable("The file changed while it was read.".into()));
        }
        staged.sync_all().map_err(|e| Fatal(describe(e)))?;
        let sha256 = format!("{:x}", hasher.finalize());
        let (check_sha, check_size) = hash_file(&mut staged, check).map_err(Fatal)?;
        if check_sha != sha256 || check_size != size {
            return Err(Fatal("The copy did not verify on the library drive.".into()));
        }
        let blob = store.path("blobs").join(&sha256);
        let (reused, message) = match fs::symlink_metadata(&blob) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fault("blob-publish").map_err(Fatal)?;
                native::publish(&staged, &blob).map_err(Fatal)?;
                (false, None)
            }
            Err(error) => return Err(Fatal(describe(error))),
            Ok(found) if native::is_link(&found) || !found.is_file() => {
                return Err(Fatal(format!("Saves blob {sha256} is a link or not a file.")))
            }
            Ok(_) => {
                let stored = native::open_regular(&blob)
                    .and_then(|mut file| hash_file(&mut file, check))
                    .map_err(Fatal)?;
                if stored == (sha256.clone(), size) {
                    native::delete_open_file(&staged).map_err(Fatal)?;
                    (true, None)
                } else {
                    // Same address, damaged bytes: replace them with the verified copy.
                    native::publish_replacement(&staged, &blob).map_err(Fatal)?;
                    (false, Some("A damaged stored copy of these contents was replaced.".to_owned()))
                }
            }
        };
        Ok(Captured { sha256, size, modified_ms, reused, message })
    })();
    if result.is_err() {
        let _ = native::delete_open_file(&staged);
    }
    result
}

/// Stages, verifies and publishes a session manifest. It never replaces an
/// existing file; the manifest's appearance is the commit point.
fn commit(store: &GamerFolders, session: &Session) -> Outcome<()> {
    validate_session(session)?;
    let bytes = record_bytes(session)?;
    fault("manifest-write")?;
    native::publish_verified(store.stage()?, &bytes, "The backup record did not verify on the library drive.", |staged| {
        fault("manifest-publish")?;
        native::publish(staged, &store.path("sessions").join(format!("{}.json", session.id)))
    })
}

/// One manual backup of the selected files of a reviewed discovery.
pub struct BackupRequest<'a> {
    pub library_root: &'a Path,
    pub library_id: &'a str,
    pub gamer_id: &'a str,
    pub gamer_source: GamerSource,
    pub card_root: &'a Path,
    pub card: SourceCard,
    pub discovery: &'a Discovery,
    /// Card-relative paths from the discovery; whole save groups are always included.
    pub selected: &'a BTreeSet<String>,
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|e| e.as_millis() as u64).unwrap_or_default()
}

/// A finish time after every recorded session, so a PC clock running behind
/// the one that made earlier backups never sorts a new capture before them.
fn finished_after(sessions: &[Session]) -> u64 {
    now_ms().max(sessions.iter().map(|session| session.finished_ms + 1).max().unwrap_or_default())
}

pub(crate) fn entry(file: &SaveFile, outcome: EntryOutcome) -> SessionEntry {
    SessionEntry {
        path: file.path.clone(),
        location: file.location.clone(),
        source: file.source,
        profile: file.profile.clone(),
        subprofile: file.subprofile.clone(),
        kind: file.kind,
        slot: file.slot.clone(),
        auto_slot: file.auto_slot,
        name: file.name.clone(),
        core: file.core.clone(),
        tag: file.tag.clone(),
        system: file.system.clone(),
        group: file.group.clone(),
        primary: file.primary,
        rom_status: file.rom.status,
        rom_confidence: file.rom.confidence,
        rom_path: match file.rom.candidates.as_slice() {
            [only] if file.rom.status == MatchStatus::Matched => Some(only.path.clone()),
            _ => None,
        },
        rom_identity: file.rom.identity.clone(),
        size: Some(file.size),
        modified_ms: file.modified_ms,
        sha256: None,
        outcome,
        blob_reused: false,
        previous_session: None,
        message: None,
    }
}

/// The files a selection covers: every file of each selected file's group.
pub fn expand_selection<'d>(discovery: &'d Discovery, selected: &BTreeSet<String>) -> Outcome<Vec<&'d SaveFile>> {
    let known = discovery.files.iter().map(|file| file.path.as_str()).collect::<BTreeSet<_>>();
    if let Some(unknown) = selected.iter().find(|path| !known.contains(path.as_str())) {
        return Err(format!("{unknown} is not part of the reviewed save list. Review the backup again."));
    }
    let groups = discovery
        .files
        .iter()
        .filter(|file| selected.contains(&file.path))
        .map(|file| file.group.as_str())
        .collect::<BTreeSet<_>>();
    Ok(discovery.files.iter().filter(|file| groups.contains(file.group.as_str())).collect())
}

/// Backs up the selected files into the gamer's history and commits one manual
/// (version 1) session. See [`back_up_as`].
pub fn back_up(
    request: &BackupRequest<'_>,
    check: &dyn Fn() -> Outcome<()>,
    progress: &mut dyn FnMut(&Progress),
) -> Outcome<Session> {
    back_up_as(request, SessionPurpose::Backup, check, progress)
}

/// Backs up the selected files into the gamer's history and commits one session.
/// `purpose` is [`SessionPurpose::Backup`] (a version 1 manifest) or
/// [`SessionPurpose::Automatic`] (a version 2 manifest); pre-restore sessions
/// are written only by restores.
///
/// `check` is called between disk operations so the caller can cancel or detect
/// a removed card; when it fails, files captured so far are committed as an
/// interrupted session (or nothing, when none were captured) and the error is
/// returned in the session. Unreadable card files fail individually. Errors
/// before any copy (validation, space, store) return `Err` with nothing changed.
pub fn back_up_as(
    request: &BackupRequest<'_>,
    purpose: SessionPurpose,
    check: &dyn Fn() -> Outcome<()>,
    progress: &mut dyn FnMut(&Progress),
) -> Outcome<Session> {
    let started_at = crate::cards::now_utc();
    let (version, purpose) = match purpose {
        SessionPurpose::Backup => (SESSION_VERSION, None),
        SessionPurpose::Automatic => (MAX_SESSION_VERSION, Some(SessionPurpose::Automatic)),
        SessionPurpose::PreRestore => return Err("Pre-restore backups are made by restores only.".into()),
    };
    if !canonical_uuid(request.library_id) || !canonical_uuid(request.gamer_id) || !canonical_uuid(&request.card.card_id) {
        return Err("Invalid library, gamer or card ID.".into());
    }
    match catalog_gamer(request.library_root, request.library_id, request.gamer_id)? {
        None => return Err("That gamer is not in this library. Choose another gamer.".into()),
        Some(gamer) if gamer.archived => {
            return Err(format!("{} is archived. Restore them in Settings or choose another gamer.", gamer.name))
        }
        Some(_) => {}
    }
    check_root(request.card_root)?;
    check()?;
    if request.selected.is_empty() {
        return Err("Choose at least one save to back up.".into());
    }
    let included = expand_selection(request.discovery, request.selected)?;
    let total_bytes = included.iter().map(|file| file.size).sum::<u64>();
    #[cfg(windows)]
    {
        let available = native::available_space(request.library_root)?;
        if available < total_bytes.saturating_add(SPACE_MARGIN) {
            return Err("The library drive does not have enough free space for this backup. Nothing was copied.".into());
        }
    }
    let store = GamerFolders::open(request.library_root, request.gamer_id, &["blobs", "sessions"])?;
    let (sessions, issues) = load_sessions(request.library_root, request.gamer_id)?;
    let latest = Latest::new(&sessions);
    let mut warnings = request.discovery.warnings.clone();
    warnings.extend(issues);
    if request.discovery.truncated {
        warnings.push("The card's save list was incomplete, so files missing from the card were not checked.".into());
    }

    let card_id = request.card.card_id.as_str();
    let included_paths = included.iter().map(|file| file.path.as_str()).collect::<BTreeSet<_>>();
    let mut entries = Vec::new();
    let mut interruption = None;
    let mut tally = BlobTally::default();
    let mut copied = 0usize;
    let total = included.len();
    for (index, file) in included.iter().enumerate() {
        let mut item = entry(file, EntryOutcome::NotCopied);
        if interruption.is_some() {
            entries.push(item);
            continue;
        }
        progress(&Progress { done: index, total, path: Some(file.path.clone()), bytes: tally.bytes_copied });
        if let Err(error) = check() {
            interruption = Some(error);
            entries.push(item);
            continue;
        }
        let previous = latest.lines.get(&lineage(card_id, file.profile.as_deref(), &file.path));
        item.previous_session = previous.map(|(_, session)| session.id.clone());
        match capture(request.card_root, &file.path, &store, check) {
            Ok(captured) => {
                copied += 1;
                let changed_since_review = captured.size != file.size || captured.modified_ms != file.modified_ms;
                item.message = record_capture(&mut item, previous.map(|(before, _)| *before), captured, &mut tally).or_else(|| {
                    changed_since_review.then(|| "The file changed after the review; its current contents were backed up.".to_owned())
                });
            }
            Err(Failure::File(message)) => match check() {
                Err(error) => interruption = Some(error),
                Ok(()) => {
                    item.outcome = EntryOutcome::Failed;
                    item.message = Some(message);
                }
            },
            Err(Failure::Fatal(message)) => interruption = Some(message),
        }
        entries.push(item);
    }
    progress(&Progress { done: total, total, path: None, bytes: tally.bytes_copied });
    if copied == 0 {
        if let Some(error) = interruption {
            return Err(format!("{error} Nothing was backed up."));
        }
    }
    entries.extend(snapshot_entries(request.discovery, card_id, &latest, &included_paths));
    let counts = SessionCounts::tally(&entries);
    let status = if interruption.is_some() {
        SessionStatus::Interrupted
    } else if counts.failed > 0 || request.discovery.truncated {
        SessionStatus::Partial
    } else {
        SessionStatus::Complete
    };
    let session = Session {
        format: SESSION_FORMAT.into(),
        version,
        id: Uuid::new_v4().to_string(),
        library_id: request.library_id.to_owned(),
        gamer_id: request.gamer_id.to_owned(),
        gamer_source: request.gamer_source,
        card: request.card.clone(),
        rule: request.discovery.rule.as_ref().map(SessionRule::from),
        catalog_version: request.discovery.catalog_version.clone(),
        started_at,
        finished_at: crate::cards::now_utc(),
        finished_ms: finished_after(&sessions),
        status,
        interruption,
        counts,
        bytes_copied: tally.bytes_copied,
        blobs_added: tally.added,
        blobs_reused: tally.reused,
        warnings,
        entries,
        purpose,
        restore: None,
    };
    commit(&store, &session).map_err(|error| {
        format!("The backup record could not be saved ({error}). No session was recorded; copied contents are kept and reused by the next backup.")
    })?;
    Ok(session)
}

/// Session entries for the rest of the card, so a session is a complete
/// snapshot: unselected files, and files captured before from this card that
/// its readable save folders no longer hold.
fn snapshot_entries(discovery: &Discovery, card_id: &str, latest: &Latest<'_>, included: &BTreeSet<&str>) -> Vec<SessionEntry> {
    let mut entries = Vec::new();
    for file in discovery.files.iter().filter(|file| !included.contains(file.path.as_str())) {
        let mut item = entry(file, EntryOutcome::NotSelected);
        item.previous_session = latest
            .lines
            .get(&lineage(card_id, file.profile.as_deref(), &file.path))
            .map(|(_, session)| session.id.clone());
        entries.push(item);
    }
    if discovery.truncated {
        return entries;
    }
    let scanned = discovery
        .locations
        .iter()
        .filter(|location| location.state == LocationState::Found)
        .map(|location| location.id.as_str())
        .collect::<BTreeSet<_>>();
    let present = discovery
        .files
        .iter()
        .map(|file| lineage(card_id, file.profile.as_deref(), &file.path))
        .collect::<BTreeSet<_>>();
    for (line, (before, session)) in &latest.lines {
        if session.card.card_id != card_id || present.contains(line) || !scanned.contains(before.location.as_str()) {
            continue;
        }
        entries.push(SessionEntry {
            size: None,
            modified_ms: None,
            sha256: None,
            outcome: EntryOutcome::Missing,
            blob_reused: false,
            previous_session: Some(session.id.clone()),
            message: Some("No longer on the card. Earlier versions are kept.".into()),
            ..(*before).clone()
        });
    }
    entries
}

// ----- Pre-restore backups -----

/// A card file a restore will replace, with the contents seen at its review.
pub(crate) struct PreRestoreFile {
    /// The file's discovery entry; its outcome and hash are filled in here.
    pub entry: SessionEntry,
    pub sha256: String,
    pub size: u64,
}

/// What a pre-restore backup needs besides the files.
pub(crate) struct PreRestore<'a> {
    pub library_root: &'a Path,
    pub library_id: &'a str,
    pub gamer_id: &'a str,
    pub gamer_source: GamerSource,
    pub card_root: &'a Path,
    pub card: SourceCard,
    pub rule: Option<SessionRule>,
    pub catalog_version: String,
    pub restore_id: &'a str,
}

/// The review no longer matches the card.
pub(crate) const CARD_CHANGED: &str = "The card changed since the review. Review the restore again.";

/// Captures the files a restore will replace into the destination gamer's
/// history and commits them as one version 2 `preRestore` session. Every file
/// must be captured with exactly the reviewed contents; otherwise nothing is
/// committed and the error is returned (captured blobs stay for reuse).
pub(crate) fn back_up_before_restore(
    request: &PreRestore<'_>,
    files: &[PreRestoreFile],
    check: &dyn Fn() -> Outcome<()>,
    progress: &mut dyn FnMut(usize, usize, &str),
) -> Outcome<Session> {
    let started_at = crate::cards::now_utc();
    if files.is_empty() {
        return Err("Nothing needs backing up before this restore.".into());
    }
    check_root(request.card_root)?;
    let store = GamerFolders::open(request.library_root, request.gamer_id, &["blobs", "sessions"])?;
    let (sessions, _) = load_sessions(request.library_root, request.gamer_id)?;
    let latest = Latest::new(&sessions);
    let card_id = request.card.card_id.as_str();
    let mut entries = Vec::new();
    let mut tally = BlobTally::default();
    for (index, file) in files.iter().enumerate() {
        progress(index, files.len(), &file.entry.path);
        check()?;
        let mut item = file.entry.clone();
        let previous = latest.lines.get(&lineage(card_id, item.profile.as_deref(), &item.path));
        item.previous_session = previous.map(|(_, session)| session.id.clone());
        let captured = match capture(request.card_root, &item.path, &store, check) {
            Ok(captured) => captured,
            Err(Failure::File(message) | Failure::Fatal(message)) => {
                return Err(format!("{} could not be backed up ({message}).", item.path))
            }
        };
        if captured.sha256 != file.sha256 || captured.size != file.size {
            return Err(CARD_CHANGED.into());
        }
        item.message = record_capture(&mut item, previous.map(|(before, _)| *before), captured, &mut tally);
        entries.push(item);
    }
    progress(files.len(), files.len(), "");
    check()?;
    let session = Session {
        format: SESSION_FORMAT.into(),
        version: MAX_SESSION_VERSION,
        id: Uuid::new_v4().to_string(),
        library_id: request.library_id.to_owned(),
        gamer_id: request.gamer_id.to_owned(),
        gamer_source: request.gamer_source,
        card: request.card.clone(),
        rule: request.rule.clone(),
        catalog_version: request.catalog_version.clone(),
        started_at,
        finished_at: crate::cards::now_utc(),
        finished_ms: finished_after(&sessions),
        status: SessionStatus::Complete,
        interruption: None,
        counts: SessionCounts::tally(&entries),
        bytes_copied: tally.bytes_copied,
        blobs_added: tally.added,
        blobs_reused: tally.reused,
        warnings: Vec::new(),
        entries,
        purpose: Some(SessionPurpose::PreRestore),
        restore: Some(request.restore_id.to_owned()),
    };
    commit(&store, &session).map_err(|error| format!("The pre-restore backup could not be saved ({error})."))?;
    Ok(session)
}

#[cfg(test)]
mod tests;
