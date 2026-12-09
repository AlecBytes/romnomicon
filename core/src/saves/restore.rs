//! Reviewed restoration of one saved version to a registered SD card.
//!
//! A restore writes one version of a save line (its primary file plus the
//! companions captured with it, as one group) from the library's Saves history
//! to a mounted card, for an explicitly chosen destination gamer:
//!
//! ```text
//! Saves/<gamer>/restores/<restore>.json         pending record, published before the first card write
//! Saves/<gamer>/restores/<restore>.result.json  final status and per-file outcomes
//! Saves/<gamer>/sessions/<session>.json         the pre-restore backup (version 2, `preRestore`)
//! ```
//!
//! [`preview`] is read-only. It runs a fresh discovery on the destination card,
//! decides the mode and resolves every destination path from the same
//! validated rule or custom mapping data discovery uses:
//!
//! - `sameLine`: the card the version came from, in the same rule location and
//!   profile; the captured card-relative paths are used. Saves and states.
//! - `sameFormat`: any other card (or another location) for a battery save and
//!   its RTC companion only, when the version has a verified ROM identity, the
//!   destination holds exactly one ROM with the same verified SHA-1, and the
//!   destination location uses the same catalog pattern set. Names come from
//!   the destination ROM and the source file's save suffix is kept exactly.
//!   Extension renaming is never treated as compatibility.
//!
//! [`run`] revalidates the reviewed plan (source blobs, every target's state,
//! free space), backs up every file it will replace into the destination
//! gamer's history and commits that session, publishes the pending record,
//! then writes each file through a verified staged copy beside its target. A
//! failure, cancellation or removed card rolls back the files already written
//! (replaced files from the pre-restore blobs, added files only while they
//! still hold the bytes written) and the result is reported honestly. Callers
//! hold the library's writer lock and keep the card from being ejected.
use super::backup::{
    self, back_up_before_restore, canonical_uuid, catalog_gamer, ensure_dir, gamer_dir, hash_file, read_record,
    valid_sha, EntryOutcome, GamerSource, PreRestore, PreRestoreFile, SessionEntry, SessionRule, SourceCard,
    CARD_CHANGED,
};
use super::history::{version_source, Scope, VersionSource};
use super::{
    check_root, denied, discover_detailed, file_name, match_pattern, overlaps, recorded_patterns, rule_label, same_path,
    stem, verified_roms, CardLayout, Discovery, DiscoveryRequest, Layout, LocationInfo, LocationState, MatchStatus,
    Naming, RomIdentity, SaveFamily, SaveKind, VerifiedRom,
};
use crate::gamers::SAVES_DIR;
use crate::native::{self, describe, Entry as Found, Outcome};
use crate::reference::Reference;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use uuid::Uuid;

pub const RECORD_FORMAT: &str = "ROMnomicon-SaveRestore";
pub const RESULT_FORMAT: &str = "ROMnomicon-SaveRestoreResult";
/// Current restore record version. Newer records are reported and skipped, never rewritten.
pub const RECORD_VERSION: u32 = 1;
const MAX_RECORD_BYTES: u64 = 4 << 20;
/// Free space kept on the card beyond the restored bytes.
const CARD_MARGIN: u64 = 1 << 20;
const BUFFER: usize = 1 << 16;
const LEFTOVER: &str = ".romnomicon-restore-";

const REVIEW_AGAIN: &str = "This restore review is no longer current. Review the restore again.";
const STATE_MOVE: &str = "Save states cannot be moved between cards. Export the version instead.";
const NO_IDENTITY: &str =
    "This save has no verified ROM identity, so its game on another card cannot be confirmed.";
const NO_REFERENCE: &str = "Reference data is unavailable, so the destination ROM cannot be verified.";
const DIFFERENT_REVISION: &str = "The destination card has a different revision of this game.";
const SPLIT_GROUP: &str = "This save's files are in different save folders, so they cannot be moved together.";
const UNKNOWN_CORE: &str = "This save's emulator core is unknown, so its folder on the destination cannot be chosen.";
const NO_TAG: &str = "The destination ROM's folder has no system tag, so the save folder cannot be chosen.";
const AMBIGUOUS_LOCATION: &str = "More than one save folder on the destination card could hold this save.";
const PROFILE_CHANGED: &str =
    "The card's active profile changed since this backup, so the save would land in another profile.";
const LAYOUT_CHANGED: &str =
    "The card's save layout changed since this backup, so the state's location cannot be confirmed. Export the version instead.";
const OVERLAP: &str = "Two restored files would use the same card path.";
pub const STATE_RISK: &str = "Save states only load in the same emulator core version that made them.";
pub const AUTO_RISK: &str = "An auto-resume save state for this game may load instead of the restored save. ROMnomicon does not delete it; remove or overwrite it on the handheld if needed.";
pub const UNVERIFIED_RISK: &str = "The destination card's save layout is not verified for its firmware version. Check the save on the handheld after restoring.";

// ----- Wire types -----

/// `sameLine`: back to the card, profile and path the version came from.
/// `sameFormat`: a battery save to another card holding the same verified ROM, with the same save format.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RestoreMode {
    SameLine,
    SameFormat,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RestoreAction {
    Add,
    Replace,
    Unchanged,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FileRole {
    Primary,
    Companion,
}

/// One compatibility check, shown as evidence in the review.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RestoreEvidence {
    pub label: String,
    pub ok: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RestoreFilePlan {
    pub role: FileRole,
    pub kind: SaveKind,
    /// The file's path on the source card when it was backed up.
    pub source_path: String,
    pub sha256: String,
    pub size: u64,
    /// Destination card-relative path.
    pub target: String,
    pub action: RestoreAction,
    pub existing_size: Option<u64>,
    pub existing_sha256: Option<String>,
    pub existing_modified_ms: Option<u64>,
}

/// A file on the destination for the same game that the restore leaves unchanged.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RestoreRelatedFile {
    pub path: String,
    pub kind: SaveKind,
    pub slot: Option<String>,
    pub auto_slot: bool,
}

/// A gamer as the review shows it (the `BackupGamer` wire shape).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RestoreGamer {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub avatar: Option<String>,
}

impl From<&crate::gamers::Gamer> for RestoreGamer {
    fn from(gamer: &crate::gamers::Gamer) -> Self {
        Self { id: gamer.id.clone(), name: gamer.name.clone(), color: gamer.color.clone(), avatar: gamer.avatar.clone() }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RestoreSource {
    pub gamer: RestoreGamer,
    pub card: SourceCard,
    pub path: String,
    pub kind: SaveKind,
    pub slot: Option<String>,
    pub title: String,
    pub captured_at: String,
    pub rom_identity: Option<RomIdentity>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RestoreDestination {
    pub card_id: String,
    pub card_name: String,
    pub device: Option<String>,
    pub firmware: Option<crate::bios::Firmware>,
    pub firmware_version: Option<String>,
    pub slot: Option<crate::cards::CardSlot>,
    pub gamer: RestoreGamer,
    pub gamer_source: GamerSource,
    /// The destination gamer differs from the save's gamer; the run needs confirmation.
    pub cross_gamer: bool,
    pub rule_label: Option<String>,
    pub rom_path: Option<String>,
    pub rom_identity: Option<RomIdentity>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveRestorePreview {
    /// `None` when blocked: nothing can be restored and no plan was kept.
    pub plan_id: Option<String>,
    pub line_id: String,
    pub session_id: String,
    pub source: RestoreSource,
    pub destination: RestoreDestination,
    pub mode: Option<RestoreMode>,
    pub blocked: Option<String>,
    pub evidence: Vec<RestoreEvidence>,
    pub files: Vec<RestoreFilePlan>,
    pub related: Vec<RestoreRelatedFile>,
    /// Card paths backed up into the destination gamer's history before anything is replaced.
    pub pre_restore_backup: Vec<String>,
    pub risks: Vec<String>,
    pub available_bytes: Option<u64>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RestorePhase {
    Backup,
    Restore,
    Rollback,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RestoreProgress {
    pub phase: RestorePhase,
    pub done: usize,
    pub total: usize,
    pub path: Option<String>,
}

/// `restored`: every planned file is in place; `unchanged`: nothing needed writing;
/// `rolledBack`: a failure or cancellation undid every write; `failed`: some writes could not be undone.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RestoreStatus {
    Restored,
    Unchanged,
    RolledBack,
    Failed,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RestoreFileOutcome {
    Written,
    Unchanged,
    RolledBack,
    NotWritten,
    Failed,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RestoreFileReport {
    pub target: String,
    pub action: RestoreAction,
    pub outcome: RestoreFileOutcome,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveRestoreReport {
    pub id: String,
    pub status: RestoreStatus,
    pub files: Vec<RestoreFileReport>,
    /// The destination gamer's session holding the replaced files, if anything was replaced.
    pub pre_restore_session: Option<String>,
    pub message: Option<String>,
}

/// A recorded restore's status; `incomplete` when it never recorded a result.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RecordedStatus {
    Restored,
    Unchanged,
    RolledBack,
    Failed,
    Incomplete,
}

impl From<RestoreStatus> for RecordedStatus {
    fn from(status: RestoreStatus) -> Self {
        match status {
            RestoreStatus::Restored => Self::Restored,
            RestoreStatus::Unchanged => Self::Unchanged,
            RestoreStatus::RolledBack => Self::RolledBack,
            RestoreStatus::Failed => Self::Failed,
        }
    }
}

/// A restore recorded in the library, for the Saves page.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RestoreSummary {
    pub id: String,
    /// The destination gamer, who owns the record and the pre-restore backup.
    pub gamer_id: String,
    pub source_gamer_id: String,
    pub line_id: String,
    pub session_id: String,
    pub title: String,
    pub card: SourceCard,
    pub mode: RestoreMode,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub status: RecordedStatus,
    pub pre_restore_session: Option<String>,
    pub files: usize,
    #[serde(skip)]
    pub(crate) started_ms: u64,
}

// ----- Library records -----

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RecordTarget {
    target: String,
    role: FileRole,
    kind: SaveKind,
    source_path: String,
    action: RestoreAction,
    sha256: String,
    size: u64,
    #[serde(default)]
    existing_sha256: Option<String>,
    #[serde(default)]
    existing_size: Option<u64>,
}

/// Published before the first card write; never changed afterwards.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RestoreRecord {
    format: String,
    version: u32,
    id: String,
    library_id: String,
    gamer_id: String,
    gamer_source: GamerSource,
    source_gamer_id: String,
    line_id: String,
    session_id: String,
    title: String,
    card: SourceCard,
    mode: RestoreMode,
    started_at: String,
    started_ms: u64,
    #[serde(default)]
    pre_restore_session: Option<String>,
    targets: Vec<RecordTarget>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RestoreResult {
    format: String,
    version: u32,
    id: String,
    finished_at: String,
    finished_ms: u64,
    status: RestoreStatus,
    files: Vec<RestoreFileReport>,
    #[serde(default)]
    message: Option<String>,
}

fn validate_record(record: &RestoreRecord) -> Outcome<()> {
    if record.format != RECORD_FORMAT || record.version != RECORD_VERSION {
        return Err("unsupported restore record".into());
    }
    for value in [&record.id, &record.library_id, &record.gamer_id, &record.source_gamer_id, &record.session_id, &record.card.card_id] {
        if !canonical_uuid(value) {
            return Err("invalid ID".into());
        }
    }
    if record.pre_restore_session.as_deref().is_some_and(|id| !canonical_uuid(id)) {
        return Err("invalid pre-restore session".into());
    }
    crate::cards::validate_timestamp("restore start", &record.started_at)?;
    if record.targets.is_empty() {
        return Err("no targets".into());
    }
    for target in &record.targets {
        crate::relative(&target.target).map_err(|_| "unsafe target".to_owned())?;
        if !valid_sha(&target.sha256) || target.existing_sha256.as_deref().is_some_and(|sha| !valid_sha(sha)) {
            return Err("invalid content hash".into());
        }
    }
    Ok(())
}

fn validate_result(result: &RestoreResult, id: &str) -> Outcome<()> {
    if result.format != RESULT_FORMAT || result.version != RECORD_VERSION {
        return Err("unsupported restore result".into());
    }
    if result.id != id {
        return Err("belongs to another restore".into());
    }
    crate::cards::validate_timestamp("restore end", &result.finished_at)
}

fn version_of(bytes: &[u8]) -> Option<u64> {
    serde_json::from_slice::<serde_json::Value>(bytes).ok().and_then(|value| value.get("version").and_then(|v| v.as_u64()))
}

/// Reads one gamer's recorded restores. Unreadable, invalid, newer or stray
/// files are reported and skipped; nothing is changed or created.
pub(crate) fn load_summaries(library_root: &Path, library_id: &str, gamer_id: &str) -> (Vec<RestoreSummary>, Vec<String>) {
    let gamer = gamer_dir(library_root, gamer_id);
    let dir = gamer.join("restores");
    let mut found = Vec::new();
    let mut issues = Vec::new();
    for (path, label) in [(&gamer, gamer_id.to_owned()), (&dir, format!("{gamer_id}/restores"))] {
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (found, issues),
            Err(error) => {
                issues.push(format!("Saves/{label} could not be read ({}); its restores were skipped.", describe(error)));
                return (found, issues);
            }
            Ok(meta) if native::is_link(&meta) || !meta.is_dir() => {
                issues.push(format!("Saves/{label} is a link or not a folder; its restores were skipped."));
                return (found, issues);
            }
            Ok(_) => {}
        }
    }
    let mut names = BTreeSet::new();
    match fs::read_dir(&dir) {
        Ok(items) => {
            // A record lost here would leave its pre-restore originals unprotected.
            for item in items {
                match item {
                    Ok(item) => {
                        names.insert(item.file_name().to_string_lossy().into_owned());
                    }
                    Err(error) => {
                        issues.push(format!("Saves/{gamer_id}/restores could not be listed ({}).", describe(error)))
                    }
                }
            }
        }
        Err(error) => {
            issues.push(format!("Saves/{gamer_id}/restores could not be read ({}).", describe(error)));
            return (found, issues);
        }
    }
    for name in &names {
        let label = format!("Saves/{gamer_id}/restores/{name}");
        if let Some(id) = name.strip_suffix(".result.json") {
            if !canonical_uuid(id) || !names.contains(&format!("{id}.json")) {
                issues.push(format!("{label} has no restore record and was ignored."));
            }
            continue;
        }
        let Some(id) = name.strip_suffix(".json").filter(|id| canonical_uuid(id)) else {
            issues.push(format!("{label} is not a ROMnomicon restore record and was ignored."));
            continue;
        };
        let bytes = match read_record(&dir.join(name), MAX_RECORD_BYTES) {
            Ok(bytes) => bytes,
            Err(error) => {
                issues.push(format!("{label} could not be read ({error}); it was skipped."));
                continue;
            }
        };
        if version_of(&bytes).is_some_and(|version| version > u64::from(RECORD_VERSION)) {
            issues.push(format!("{label} was written by a newer ROMnomicon; it was preserved and skipped."));
            continue;
        }
        let record = match serde_json::from_slice::<RestoreRecord>(&bytes)
            .map_err(describe)
            .and_then(|record| validate_record(&record).map(|()| record))
        {
            Ok(record) if record.id == id && record.gamer_id == gamer_id && record.library_id == library_id => record,
            Ok(_) => {
                issues.push(format!("{label} belongs to another restore, gamer or library; it was skipped."));
                continue;
            }
            Err(error) => {
                issues.push(format!("{label} is invalid ({error}); it was preserved and skipped."));
                continue;
            }
        };
        let mut status = RecordedStatus::Incomplete;
        let mut finished_at = None;
        let result_name = format!("{id}.result.json");
        if names.contains(&result_name) {
            let label = format!("Saves/{gamer_id}/restores/{result_name}");
            match read_record(&dir.join(&result_name), MAX_RECORD_BYTES) {
                Ok(bytes) if version_of(&bytes).is_some_and(|version| version > u64::from(RECORD_VERSION)) => {
                    issues.push(format!("{label} was written by a newer ROMnomicon; it was preserved and skipped."))
                }
                Ok(bytes) => match serde_json::from_slice::<RestoreResult>(&bytes)
                    .map_err(describe)
                    .and_then(|result| validate_result(&result, id).map(|()| result))
                {
                    Ok(result) => {
                        status = result.status.into();
                        finished_at = Some(result.finished_at);
                    }
                    Err(error) => issues.push(format!("{label} is invalid ({error}); it was preserved and skipped.")),
                },
                Err(error) => issues.push(format!("{label} could not be read ({error}); it was skipped.")),
            }
        }
        found.push(RestoreSummary {
            id: record.id,
            gamer_id: record.gamer_id,
            source_gamer_id: record.source_gamer_id,
            line_id: record.line_id,
            session_id: record.session_id,
            title: record.title,
            card: record.card,
            mode: record.mode,
            started_at: record.started_at,
            finished_at,
            status,
            pre_restore_session: record.pre_restore_session,
            files: record.targets.len(),
            started_ms: record.started_ms,
        });
    }
    (found, issues)
}

/// Stages, verifies and publishes one immutable restore file without replacing anything.
fn write_record(library_root: &Path, gamer_id: &str, name: &str, value: &impl Serialize, point: &'static str) -> Outcome<()> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(describe)?;
    bytes.push(b'\n');
    let mut guards = native::lock_path(&library_root.join(SAVES_DIR))?;
    let gamer = gamer_dir(library_root, gamer_id);
    guards.push(ensure_dir(&gamer)?);
    let restores = gamer.join("restores");
    let staging = gamer.join("staging");
    guards.push(ensure_dir(&restores)?);
    guards.push(ensure_dir(&staging)?);
    let mut staged = native::stage(&staging.join(format!("{}.part", Uuid::new_v4())))?;
    let result = (|| {
        backup::fault(point)?;
        staged.write_all(&bytes).map_err(describe)?;
        staged.sync_all().map_err(describe)?;
        staged.seek(SeekFrom::Start(0)).map_err(describe)?;
        let mut check = Vec::new();
        (&mut staged).take(MAX_RECORD_BYTES + 1).read_to_end(&mut check).map_err(describe)?;
        if check != bytes {
            return Err("the record did not verify on the library drive".to_owned());
        }
        native::publish(&staged, &restores.join(name))
    })();
    if result.is_err() {
        let _ = native::delete_open_file(&staged);
    }
    result
}

// ----- Review -----

/// The current state of a destination path.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Existing {
    Absent,
    File { size: u64, sha256: String, modified_ms: Option<u64> },
}

/// Bytes a pre-restore backup copies: the card files being replaced, never the
/// versions replacing them. Empty files still need a stored blob.
fn existing_bytes<'a>(existing: impl IntoIterator<Item = &'a Existing>) -> u64 {
    existing
        .into_iter()
        .map(|existing| match existing {
            Existing::File { size, .. } => (*size).max(1),
            Existing::Absent => 0,
        })
        .sum()
}

#[derive(Clone, Debug)]
struct PlannedFile {
    role: FileRole,
    kind: SaveKind,
    source_path: String,
    sha256: String,
    size: u64,
    target: String,
    action: RestoreAction,
    existing: Existing,
    /// The found location root the target lies beneath; folders may be created only below it.
    location_root: String,
    /// The destination entry recorded in the pre-restore backup when the file is replaced.
    entry: SessionEntry,
}

/// The backend-owned plan of one reviewed restore. The caller binds it to the
/// card's volume identity and runs it at most once.
#[derive(Clone, Debug)]
pub struct RestorePlan {
    pub id: String,
    pub library_id: String,
    pub line_id: String,
    pub session_id: String,
    pub title: String,
    pub source_gamer_id: String,
    pub source_gamer_name: String,
    pub gamer_id: String,
    pub gamer_name: String,
    pub gamer_source: GamerSource,
    pub cross_gamer: bool,
    /// The destination card's details at the review.
    pub card: SourceCard,
    pub card_root: PathBuf,
    pub mode: RestoreMode,
    files: Vec<PlannedFile>,
    rule: Option<SessionRule>,
    catalog_version: String,
}

impl RestorePlan {
    /// A plan with no files, for binding tests outside the core. Running it writes nothing.
    #[doc(hidden)]
    pub fn placeholder(id: &str, library_id: &str, gamer_id: &str, source_gamer_id: &str, card: SourceCard, card_root: PathBuf) -> Self {
        Self {
            id: id.to_owned(),
            library_id: library_id.to_owned(),
            line_id: format!("{source_gamer_id}|{}|-|saves/gb/quest.gb.sav", card.card_id),
            session_id: Uuid::nil().to_string(),
            title: "Quest".into(),
            source_gamer_id: source_gamer_id.to_owned(),
            source_gamer_name: "Source".into(),
            gamer_id: gamer_id.to_owned(),
            gamer_name: "Destination".into(),
            gamer_source: GamerSource::Override,
            cross_gamer: gamer_id != source_gamer_id,
            card,
            card_root,
            mode: RestoreMode::SameLine,
            files: Vec::new(),
            rule: None,
            catalog_version: super::catalog_version().to_owned(),
        }
    }

    /// Card-relative targets, in write order.
    pub fn targets(&self) -> Vec<String> {
        self.files.iter().map(|file| file.target.clone()).collect()
    }
}

/// One restore review.
pub struct PreviewRequest<'a> {
    pub scope: &'a Scope<'a>,
    pub line_id: &'a str,
    pub session_id: &'a str,
    pub card_root: &'a Path,
    /// The destination card's owner-confirmed details.
    pub card: SourceCard,
    pub layout: CardLayout,
    /// The card's discovery settings, as for a backup review.
    pub request: DiscoveryRequest,
    pub reference: Option<&'a Reference>,
    /// The resolved destination gamer.
    pub gamer_id: &'a str,
    pub gamer_source: GamerSource,
}

pub struct Preview {
    pub preview: SaveRestorePreview,
    /// `None` when blocked.
    pub plan: Option<RestorePlan>,
}

fn blob_path(gamer_id: &str, sha: &str) -> String {
    format!("{SAVES_DIR}/{gamer_id}/blobs/{sha}")
}

/// Whether a stored blob exists as a regular file with exactly these contents.
fn blob_intact(library_root: &Path, gamer_id: &str, sha: &str, size: u64, check: &dyn Fn() -> Outcome<()>) -> Outcome<bool> {
    if !valid_sha(sha) {
        return Ok(false);
    }
    let relative = blob_path(gamer_id, sha);
    match native::entry_under(library_root, &relative) {
        Ok(Some(Found::File(found))) if found == size => {}
        _ => return Ok(false),
    }
    let Ok(mut file) = native::open_regular(&library_root.join(&relative)) else {
        return Ok(false);
    };
    match hash_file(&mut file, check) {
        Ok(found) => Ok(found == (sha.to_owned(), size)),
        Err(error) => {
            check()?;
            let _ = error;
            Ok(false)
        }
    }
}

/// The part of `target` below the location `root`, compared without case.
fn below<'t>(root: &str, target: &'t str) -> Option<&'t str> {
    let count = root.split('/').count();
    let parts = target.splitn(count + 1, '/').collect::<Vec<_>>();
    if parts.len() != count + 1 || parts[count].is_empty() {
        return None;
    }
    root.split('/').zip(&parts[..count]).all(|(a, b)| same_path(a, b)).then_some(parts[count])
}

fn modified_ms(meta: &fs::Metadata) -> Option<u64> {
    meta.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map(|elapsed| elapsed.as_millis() as u64)
}

/// Probes a destination path beneath a location root without writing. The
/// inner `Err` is a reason the path is unsafe or unusable.
fn probe(card_root: &Path, root: &str, target: &str, check: &dyn Fn() -> Outcome<()>) -> Outcome<Result<Existing, String>> {
    let unsafe_path = |reason: &str| Ok(Err(format!("{target} cannot be written safely: {reason}")));
    if crate::relative(target).is_err() || denied(target) {
        return unsafe_path("it is not a save folder ROMnomicon writes.");
    }
    let Some(rest) = below(root, target) else {
        return unsafe_path("it is outside the card's save folder.");
    };
    match native::entry_under(card_root, root) {
        Ok(Some(Found::Dir)) => {}
        Ok(None) => return Ok(Err(format!("The save folder {root} is not on the card."))),
        Ok(Some(_)) => return unsafe_path("the save folder is not a folder."),
        Err(issue) => {
            check()?;
            return unsafe_path(&issue);
        }
    }
    let parts = rest.split('/').collect::<Vec<_>>();
    let mut prefix = root.to_owned();
    for part in &parts[..parts.len() - 1] {
        prefix = format!("{prefix}/{part}");
        match native::entry_under(card_root, &prefix) {
            Ok(None) => break,
            Ok(Some(Found::Dir)) => {}
            Ok(Some(_)) => return unsafe_path(&format!("{prefix} is not a folder.")),
            Err(issue) => {
                check()?;
                return unsafe_path(&issue);
            }
        }
    }
    match native::entry_under(card_root, target) {
        Ok(None) => Ok(Ok(Existing::Absent)),
        Ok(Some(Found::File(_))) => {
            let mut file = match native::open_regular(&card_root.join(target)) {
                Ok(file) => file,
                Err(issue) => return unsafe_path(&issue),
            };
            match native::link_count(&file) {
                Ok(1) => {}
                Ok(_) => return Ok(Err(format!("{target} is a hard link, so it cannot be replaced."))),
                Err(issue) => return unsafe_path(&issue),
            }
            let modified = file.metadata().ok().as_ref().and_then(modified_ms);
            let (sha256, size) = hash_file(&mut file, check)?;
            Ok(Ok(Existing::File { size, sha256, modified_ms: modified }))
        }
        Ok(Some(_)) => Ok(Err(format!("{target} on the card is not a regular file."))),
        Err(issue) => {
            check()?;
            unsafe_path(&issue)
        }
    }
}

/// A source file with its resolved destination.
struct Resolved<'s> {
    entry: &'s SessionEntry,
    target: String,
    location: LocationInfo,
}

struct Resolution<'s> {
    mode: Option<RestoreMode>,
    targets: Vec<Resolved<'s>>,
    blocked: Option<String>,
    evidence: Vec<RestoreEvidence>,
    rom_path: Option<String>,
    rom_identity: Option<RomIdentity>,
    /// The game name used for related files.
    game: String,
    system: Option<String>,
}

impl Resolution<'_> {
    fn new(mode: Option<RestoreMode>, game: &str, system: Option<String>) -> Self {
        Self {
            mode,
            targets: Vec::new(),
            blocked: None,
            evidence: Vec::new(),
            rom_path: None,
            rom_identity: None,
            game: game.to_owned(),
            system,
        }
    }
    fn evidence(&mut self, label: impl Into<String>, ok: bool) {
        self.evidence.push(RestoreEvidence { label: label.into(), ok });
    }
    fn block(mut self, reason: impl Into<String>) -> Self {
        self.blocked.get_or_insert(reason.into());
        self
    }
}

fn location_state(discovery: &Discovery, id: &str) -> Option<LocationState> {
    discovery.locations.iter().find(|location| location.id == id).map(|location| location.state)
}

fn location_problem(location: &LocationInfo, state: Option<LocationState>) -> Option<String> {
    match state {
        Some(LocationState::Found) => None,
        Some(LocationState::Missing) | None => Some(format!(
            "The save folder {} is not on the destination card. Start a game once on the handheld to create it, then review again.",
            location.root
        )),
        Some(LocationState::Unreadable) => Some(format!("The save folder {} on the destination card could not be read.", location.root)),
        Some(LocationState::Refused) => Some(format!("The save folder {} on the destination card is a link or reparse point.", location.root)),
    }
}

fn same_line<'s>(files: &[&'s SessionEntry], locations: &[LocationInfo], discovery: &Discovery) -> Option<Resolution<'s>> {
    let primary = files[0];
    let mut resolution = Resolution::new(Some(RestoreMode::SameLine), &primary.name, primary.system.clone());
    let mut found = Vec::new();
    for entry in files {
        let location = locations.iter().find(|l| l.id == entry.location && l.profile == entry.profile)?;
        found.push((*entry, location));
    }
    resolution.evidence("Same card as the backup", true);
    resolution.evidence(format!("Same save location: {}", primary.location), true);
    for (entry, location) in found {
        if let Some(problem) = location_problem(location, location_state(discovery, &location.id)) {
            resolution.evidence(format!("Save folder found: {}", location.root), false);
            return Some(resolution.block(problem));
        }
        if entry.subprofile.is_some() && entry.subprofile != location.subprofile {
            resolution.evidence("Same active profile as the backup", false);
            return Some(resolution.block(PROFILE_CHANGED));
        }
        let fits = below(&location.root, &entry.path).is_some_and(|rest| rest.split('/').count() == location.depth() + 1)
            && match_pattern(&location.patterns, file_name(&entry.path))
                .is_some_and(|(kind, name, _, _)| kind == entry.kind && name == entry.name);
        if !fits {
            resolution.evidence(format!("{} fits the card's save layout", entry.path), false);
            return Some(resolution.block(format!("{} no longer fits the card's save layout.", entry.path)));
        }
        resolution.targets.push(Resolved { entry, target: entry.path.clone(), location: location.clone() });
    }
    let roots = resolution.targets.iter().map(|t| t.location.root.clone()).collect::<BTreeSet<_>>();
    for root in roots {
        resolution.evidence(format!("Save folder found: {root}"), true);
    }
    Some(resolution)
}

struct FormatInputs<'a> {
    card_root: &'a Path,
    layout: &'a CardLayout,
    reference: Option<&'a Reference>,
    source_rule: Option<String>,
}

fn same_format<'s>(
    files: &[&'s SessionEntry],
    locations: &[LocationInfo],
    discovery: &Discovery,
    inputs: &FormatInputs<'_>,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<Resolution<'s>> {
    let primary = files[0];
    let mut resolution = Resolution::new(Some(RestoreMode::SameFormat), &primary.name, primary.system.clone());
    if files.iter().any(|entry| entry.kind.family() == SaveFamily::State) {
        resolution.evidence("Battery save (save states stay on their card)", false);
        return Ok(resolution.block(STATE_MOVE));
    }
    let Some(identity) = primary.rom_identity.clone() else {
        resolution.evidence("Verified ROM identity", false);
        return Ok(resolution.block(NO_IDENTITY));
    };
    resolution.evidence(
        format!("Verified ROM identity: {} ({} {})", identity.reference_name, identity.provider, identity.snapshot),
        true,
    );
    resolution.system = Some(identity.system.clone());
    if files.iter().any(|entry| entry.location != primary.location || entry.profile != primary.profile) {
        return Ok(resolution.block(SPLIT_GROUP));
    }
    let source_label = inputs.source_rule.clone().unwrap_or_else(|| primary.location.clone());
    let destination_label = discovery.rule.as_ref().map(|rule| rule.label.clone()).unwrap_or_else(|| "custom save folders".into());
    let no_mapping = format!("No validated save format mapping exists from {source_label} to {destination_label}.");
    let Some((patterns, _)) = recorded_patterns(&primary.location) else {
        resolution.evidence("Same save format", false);
        return Ok(resolution.block(no_mapping));
    };
    let same_set = locations
        .iter()
        .filter(|location| location.family == SaveFamily::Save && location.patterns == patterns)
        .collect::<Vec<_>>();
    if same_set.is_empty() {
        resolution.evidence(format!("Same save format ({patterns})"), false);
        return Ok(resolution.block(no_mapping));
    }
    resolution.evidence(format!("Same save format: {patterns} ({source_label} to {destination_label})"), true);
    let found = same_set
        .iter()
        .copied()
        .filter(|location| location_state(discovery, &location.id) == Some(LocationState::Found))
        .collect::<Vec<_>>();
    if found.is_empty() {
        let problem = location_problem(same_set[0], location_state(discovery, &same_set[0].id));
        resolution.evidence(format!("Save folder found: {}", same_set[0].root), false);
        return Ok(resolution.block(problem.unwrap_or_else(|| AMBIGUOUS_LOCATION.into())));
    }
    let same_profile = found.iter().copied().filter(|location| location.profile == primary.profile).collect::<Vec<_>>();
    let candidates = if same_profile.is_empty() {
        found.iter().copied().filter(|location| location.subprofile.as_deref() != Some("inactive")).collect::<Vec<_>>()
    } else {
        same_profile
    };
    let location = match candidates.as_slice() {
        [location] => (*location).clone(),
        _ => return Ok(resolution.block(AMBIGUOUS_LOCATION)),
    };
    resolution.evidence(format!("Save folder found: {}", location.root), true);

    let Some(reference) = inputs.reference else {
        resolution.evidence("Destination ROM verified", false);
        return Ok(resolution.block(NO_REFERENCE));
    };
    let roms = match verified_roms(inputs.card_root, inputs.layout, &identity.system, reference, check)? {
        Ok(roms) => roms,
        Err(issue) => {
            resolution.evidence("Destination ROM verified", false);
            return Ok(resolution.block(issue));
        }
    };
    let matching = roms
        .iter()
        .filter(|rom| rom.identity.as_ref().is_ok_and(|found| found.system == identity.system && found.sha1.eq_ignore_ascii_case(&identity.sha1)))
        .collect::<Vec<_>>();
    let rom: &VerifiedRom = match matching.as_slice() {
        [rom] => rom,
        [] => {
            let names = [Some(stem(&identity.reference_name).to_lowercase()), primary.rom_path.as_deref().map(|p| stem(file_name(p)).to_lowercase())];
            let same_named = roms.iter().any(|rom| {
                let name = stem(file_name(&rom.path)).to_lowercase();
                names.iter().flatten().any(|known| *known == name)
            });
            resolution.evidence(format!("Destination has a verified copy of {}", identity.reference_name), false);
            return Ok(resolution.block(if same_named {
                DIFFERENT_REVISION.to_owned()
            } else {
                format!("The destination card has no verified copy of {}.", identity.reference_name)
            }));
        }
        _ => {
            resolution.evidence(format!("Exactly one verified copy of {} on the destination", identity.reference_name), false);
            return Ok(resolution.block(format!(
                "The destination card has more than one verified copy of {}, so the save's destination is unclear.",
                identity.reference_name
            )));
        }
    };
    resolution.evidence(format!("Destination ROM {} has the same SHA-1", rom.path), true);
    resolution.rom_path = Some(rom.path.clone());
    resolution.rom_identity = rom.identity.clone().ok();

    let launch = file_name(&rom.path);
    let name = match location.naming {
        Naming::FileName => launch.to_owned(),
        Naming::Stem => stem(launch).to_owned(),
    };
    resolution.game = name.clone();
    if location.system.as_deref().is_some_and(|system| Some(system) != rom.system.as_deref()) {
        return Ok(resolution.block("The destination save folder is for another system."));
    }
    let core = primary.core.clone();
    let folder = match location.layout {
        Layout::Flat => {
            if let (Some(fixed), Some(core)) = (&location.core, &core) {
                if fixed != core {
                    resolution.evidence(format!("Same emulator core: {core}"), false);
                    return Ok(resolution.block(format!(
                        "The destination save folder is for the {fixed} core, but this save was made with {core}."
                    )));
                }
            }
            location.root.clone()
        }
        Layout::PerCore | Layout::PerContentDirCore | Layout::PerTagCore if core.is_none() => {
            resolution.evidence("Same emulator core", false);
            return Ok(resolution.block(UNKNOWN_CORE));
        }
        Layout::PerCore => format!("{}/{}", location.root, core.clone().unwrap_or_default()),
        Layout::PerTag | Layout::PerTagCore => {
            let Some(tag) = crate::systems::folder_tag(&rom.top) else {
                return Ok(resolution.block(NO_TAG));
            };
            if location.layout == Layout::PerTag {
                format!("{}/{tag}", location.root)
            } else {
                format!("{}/{tag}-{}", location.root, core.clone().unwrap_or_default())
            }
        }
        Layout::PerRomFolder => format!("{}/{}", location.root, rom.top),
        Layout::PerContentDir => format!("{}/{}", location.root, rom.parent),
        Layout::PerContentDirCore => format!("{}/{}/{}", location.root, rom.parent, core.clone().unwrap_or_default()),
    };
    if let Some(core) = &core {
        if matches!(location.layout, Layout::PerCore | Layout::PerTagCore | Layout::PerContentDirCore) {
            if crate::systems::folder_name(core).is_err() {
                return Ok(resolution.block(UNKNOWN_CORE));
            }
            resolution.evidence(format!("Same emulator core: {core}"), true);
        }
    }
    for entry in files {
        let source_name = file_name(&entry.path);
        let target_name = source_name
            .strip_prefix(entry.name.as_str())
            .filter(|suffix| !suffix.is_empty())
            .map(|suffix| format!("{name}{suffix}"));
        let fits = target_name.as_deref().is_some_and(|target| {
            match_pattern(&location.patterns, target).is_some_and(|(kind, found, _, _)| kind == entry.kind && found == name)
        });
        let Some(target_name) = target_name.filter(|_| fits) else {
            return Ok(resolution.block("The destination ROM's name cannot be used for this save format."));
        };
        resolution.targets.push(Resolved { entry, target: format!("{folder}/{target_name}"), location: location.clone() });
    }
    Ok(resolution)
}

/// Reviews restoring one version to a mounted, registered card. Read-only.
/// `check` is called between disk operations so the caller can cancel or detect
/// a removed card.
pub fn preview(request: &PreviewRequest<'_>, check: &dyn Fn() -> Outcome<()>) -> Outcome<Preview> {
    let scope = request.scope;
    if !canonical_uuid(request.gamer_id) || !canonical_uuid(&request.card.card_id) {
        return Err("Invalid gamer or card ID.".into());
    }
    let source: VersionSource = version_source(scope, request.line_id, request.session_id)?;
    let source_gamer = catalog_gamer(scope.library_root, scope.library_id, &source.gamer_id)?
        .ok_or("That save is not in this library's history.")?;
    let gamer = match catalog_gamer(scope.library_root, scope.library_id, request.gamer_id)? {
        None => return Err("That gamer is not in this library. Choose another gamer.".into()),
        Some(gamer) if gamer.archived => {
            return Err(format!("{} is archived. Restore them in Settings or choose another gamer.", gamer.name))
        }
        Some(gamer) => gamer,
    };
    check_root(request.card_root)?;
    check()?;
    let primary = &source.primary;
    let same_card = source.session.card.card_id == request.card.card_id;
    let mut discovery_request = request.request.clone();
    if primary.rom_identity.is_some() && !same_card {
        discovery_request.verify_roms = true;
    }
    let (discovery, locations) =
        discover_detailed(request.card_root, &request.layout, &discovery_request, request.reference, check)?;
    check()?;

    let mut preview = SaveRestorePreview {
        plan_id: None,
        line_id: request.line_id.to_owned(),
        session_id: request.session_id.to_owned(),
        source: RestoreSource {
            gamer: RestoreGamer::from(&source_gamer),
            card: source.session.card.clone(),
            path: primary.path.clone(),
            kind: primary.kind,
            slot: primary.slot.clone(),
            title: source.title.clone(),
            captured_at: source.session.finished_at.clone(),
            rom_identity: primary.rom_identity.clone(),
        },
        destination: RestoreDestination {
            card_id: request.card.card_id.clone(),
            card_name: request.card.name.clone(),
            device: request.card.device.clone(),
            firmware: request.card.firmware,
            firmware_version: request.card.firmware_version.clone(),
            slot: request.card.slot,
            gamer: RestoreGamer::from(&gamer),
            gamer_source: request.gamer_source,
            cross_gamer: gamer.id != source.gamer_id,
            rule_label: discovery.rule.as_ref().map(|rule| rule.label.clone()),
            rom_path: None,
            rom_identity: None,
        },
        mode: None,
        blocked: None,
        evidence: Vec::new(),
        files: Vec::new(),
        related: Vec::new(),
        pre_restore_backup: Vec::new(),
        risks: Vec::new(),
        available_bytes: native::volume_space(request.card_root).map(|(_, available)| available),
    };

    let files = std::iter::once(primary).chain(source.companions.iter()).collect::<Vec<_>>();
    for entry in &files {
        let (Some(sha), Some(size)) = (entry.sha256.as_deref(), entry.size) else {
            preview.blocked = Some("This version's record is invalid.".into());
            return Ok(Preview { preview, plan: None });
        };
        if !blob_intact(scope.library_root, &source.gamer_id, sha, size, check)? {
            preview.blocked = Some(format!(
                "The stored copy of {} is damaged or missing, so this version cannot be restored.",
                entry.path
            ));
            return Ok(Preview { preview, plan: None });
        }
    }

    let source_rule = source.session.rule.as_ref().map(|rule| rule.label.clone());
    let resolution = match same_card.then(|| same_line(&files, &locations, &discovery)).flatten() {
        Some(resolution) => resolution,
        None if same_card && files.iter().any(|entry| entry.kind.family() == SaveFamily::State) => {
            Resolution::new(None, &primary.name, primary.system.clone()).block(LAYOUT_CHANGED)
        }
        None => same_format(
            &files,
            &locations,
            &discovery,
            &FormatInputs {
                card_root: request.card_root,
                layout: &request.layout,
                reference: request.reference,
                source_rule: source_rule.or_else(|| {
                    primary.location.split(':').next().and_then(rule_label)
                }),
            },
            check,
        )?,
    };
    check()?;
    preview.mode = resolution.mode;
    preview.evidence = resolution.evidence.clone();
    preview.destination.rom_path = resolution.rom_path.clone();
    preview.destination.rom_identity = resolution.rom_identity.clone();
    if let Some(blocked) = resolution.blocked {
        preview.blocked = Some(blocked);
        return Ok(Preview { preview, plan: None });
    }

    // Overlap and safety of every target, then the current contents.
    let mut seen = Vec::<String>::new();
    for resolved in &resolution.targets {
        if seen.iter().any(|other| overlaps(other, &resolved.target)) {
            preview.blocked = Some(OVERLAP.into());
            return Ok(Preview { preview, plan: None });
        }
        seen.push(resolved.target.clone());
    }
    let mut planned = Vec::new();
    for (index, resolved) in resolution.targets.iter().enumerate() {
        // Use the card's own spelling when discovery listed the file.
        let listed = discovery.files.iter().find(|file| same_path(&file.path, &resolved.target));
        let target = listed.map_or_else(|| resolved.target.clone(), |file| file.path.clone());
        let existing = match probe(request.card_root, &resolved.location.root, &target, check)? {
            Ok(existing) => existing,
            Err(reason) => {
                preview.blocked = Some(reason);
                return Ok(Preview { preview, plan: None });
            }
        };
        let entry = resolved.entry;
        let (sha256, size) = (entry.sha256.clone().unwrap_or_default(), entry.size.unwrap_or_default());
        let action = match &existing {
            Existing::Absent => RestoreAction::Add,
            Existing::File { sha256: found, size: found_size, .. } if *found == sha256 && *found_size == size => {
                RestoreAction::Unchanged
            }
            Existing::File { .. } => RestoreAction::Replace,
        };
        let recorded = match listed {
            Some(file) => backup::entry(file, EntryOutcome::NotCopied),
            None => SessionEntry {
                path: target.clone(),
                location: resolved.location.id.clone(),
                profile: resolved.location.profile.clone(),
                subprofile: resolved.location.subprofile.clone(),
                rom_status: MatchStatus::Unmatched,
                rom_confidence: super::MatchConfidence::None,
                rom_path: None,
                rom_identity: None,
                sha256: None,
                outcome: EntryOutcome::NotCopied,
                blob_reused: false,
                previous_session: None,
                message: None,
                ..entry.clone()
            },
        };
        planned.push(PlannedFile {
            role: if index == 0 { FileRole::Primary } else { FileRole::Companion },
            kind: entry.kind,
            source_path: entry.path.clone(),
            sha256,
            size,
            target,
            action,
            existing,
            location_root: resolved.location.root.clone(),
            entry: recorded,
        });
    }

    // The destination ROM for a same-line restore comes from the card's own match.
    if preview.destination.rom_path.is_none() {
        if let Some(file) = discovery.files.iter().find(|file| same_path(&file.path, &planned[0].target)) {
            if let ([only], MatchStatus::Matched) = (file.rom.candidates.as_slice(), file.rom.status) {
                preview.destination.rom_path = Some(only.path.clone());
                preview.destination.rom_identity = file.rom.identity.clone();
            }
        }
    }

    // Related files for the same game; never modified.
    let targets = planned.iter().map(|file| file.target.to_lowercase()).collect::<BTreeSet<_>>();
    let game = stem(&resolution.game).to_lowercase();
    let rom_path = preview.destination.rom_path.clone();
    for file in &discovery.files {
        if targets.contains(&file.path.to_lowercase()) {
            continue;
        }
        let same_rom = rom_path.as_ref().is_some_and(|rom| {
            file.rom.status == MatchStatus::Matched && file.rom.candidates.iter().any(|candidate| &candidate.path == rom)
        });
        let same_name = stem(&file.name).to_lowercase() == game
            && (file.system.is_none() || resolution.system.is_none() || file.system == resolution.system);
        if same_rom || same_name {
            preview.related.push(RestoreRelatedFile {
                path: file.path.clone(),
                kind: file.kind,
                slot: file.slot.clone(),
                auto_slot: file.auto_slot,
            });
        }
    }

    if preview.mode == Some(RestoreMode::SameLine) && files.iter().any(|entry| entry.kind.family() == SaveFamily::State) {
        preview.risks.push(STATE_RISK.into());
    }
    if preview.related.iter().any(|file| file.auto_slot && file.kind == SaveKind::State) {
        preview.risks.push(AUTO_RISK.into());
    }
    if preview.mode == Some(RestoreMode::SameFormat) && discovery.rule.as_ref().is_some_and(|rule| !rule.release_verified) {
        preview.risks.push(UNVERIFIED_RISK.into());
    }
    preview.files = planned
        .iter()
        .map(|file| {
            let (existing_size, existing_sha256, existing_modified_ms) = match &file.existing {
                Existing::Absent => (None, None, None),
                Existing::File { size, sha256, modified_ms } => (Some(*size), Some(sha256.clone()), *modified_ms),
            };
            RestoreFilePlan {
                role: file.role,
                kind: file.kind,
                source_path: file.source_path.clone(),
                sha256: file.sha256.clone(),
                size: file.size,
                target: file.target.clone(),
                action: file.action,
                existing_size,
                existing_sha256,
                existing_modified_ms,
            }
        })
        .collect();
    preview.pre_restore_backup =
        planned.iter().filter(|file| file.action == RestoreAction::Replace).map(|file| file.target.clone()).collect();

    let plan = RestorePlan {
        id: Uuid::new_v4().to_string(),
        library_id: scope.library_id.to_owned(),
        line_id: request.line_id.to_owned(),
        session_id: request.session_id.to_owned(),
        title: source.title.clone(),
        source_gamer_id: source.gamer_id.clone(),
        source_gamer_name: source_gamer.name.clone(),
        gamer_id: gamer.id.clone(),
        gamer_name: gamer.name.clone(),
        gamer_source: request.gamer_source,
        cross_gamer: gamer.id != source.gamer_id,
        card: request.card.clone(),
        card_root: request.card_root.to_owned(),
        mode: preview.mode.unwrap_or(RestoreMode::SameLine),
        files: planned,
        rule: discovery.rule.as_ref().map(|rule| SessionRule {
            id: rule.id.clone(),
            label: rule.label.clone(),
            verified_release: rule.verified_release.clone(),
            release_verified: rule.release_verified,
            card_verified: rule.card_verified,
        }),
        catalog_version: discovery.catalog_version.clone(),
    };
    preview.plan_id = Some(plan.id.clone());
    Ok(Preview { preview, plan: Some(plan) })
}

// ----- Writing -----

/// One reviewed restore run.
pub struct RunRequest<'a> {
    pub library_root: &'a Path,
    pub library_id: &'a str,
    pub card_root: &'a Path,
    pub plan: &'a RestorePlan,
    pub cross_gamer_confirmed: bool,
}

/// How a staged card file is published.
#[derive(Clone, Copy)]
enum Publish<'a> {
    /// Never replaces anything.
    Add,
    /// Replaces the target, which must still hold `expect` when given.
    Replace { expect: Option<&'a str> },
}

/// A verified blob and the contents it must hold.
#[derive(Clone, Copy)]
struct Contents<'a> {
    blob: &'a Path,
    sha: &'a str,
    size: u64,
}

/// Fault points of one write: the staged write and the publication.
type Points = (&'static str, &'static str);
const RESTORE_POINTS: Points = ("restore-write", "restore-publish");
const ROLLBACK_POINTS: Points = ("rollback-write", "rollback-publish");

fn parent(target: &str) -> &str {
    target.rsplit_once('/').map_or("", |(parent, _)| parent)
}

fn folder(card_root: &Path, relative: &str) -> Outcome<PathBuf> {
    Ok(if relative.is_empty() { card_root.to_owned() } else { card_root.join(crate::relative(relative)?) })
}

/// Copies a verified blob to a card target through a staged file beside it.
/// The `bool` of an error tells whether the target was already replaced or added.
fn write_file(
    card_root: &Path,
    target: &str,
    contents: Contents<'_>,
    publish: Publish<'_>,
    points: Points,
    check: &dyn Fn() -> Outcome<()>,
) -> Result<(), (bool, String)> {
    let Contents { blob, sha, size } = contents;
    let early = |error: String| (false, error);
    let dir = folder(card_root, parent(target)).map_err(early)?;
    let path = card_root.join(crate::relative(target).map_err(early)?);
    let _guards = native::lock_path(&dir).map_err(early)?;
    let mut source = native::open_regular(blob).map_err(|error| early(format!("its stored copy could not be read ({error})")))?;
    if hash_file(&mut source, check).map_err(early)? != (sha.to_owned(), size) {
        return Err(early("its stored copy is damaged".into()));
    }
    source.seek(SeekFrom::Start(0)).map_err(|error| early(describe(error)))?;
    let staged_path = dir.join(format!(".{}{LEFTOVER}{}.part", file_name(target), Uuid::new_v4()));
    let mut staged = native::stage(&staged_path).map_err(early)?;
    let result = (|| -> Outcome<()> {
        let mut buffer = vec![0u8; BUFFER];
        loop {
            check()?;
            let read = source.read(&mut buffer).map_err(describe)?;
            if read == 0 {
                break;
            }
            backup::fault(points.0)?;
            staged.write_all(&buffer[..read]).map_err(describe)?;
        }
        staged.sync_all().map_err(describe)?;
        if hash_file(&mut staged, check)? != (sha.to_owned(), size) {
            return Err("the copy did not verify on the card".into());
        }
        check()?;
        match publish {
            Publish::Add => {
                if native::entry_under(card_root, target)?.is_some() {
                    return Err("a file appeared at the destination".into());
                }
                backup::fault(points.1)?;
                native::publish(&staged, &path)
            }
            Publish::Replace { expect } => {
                if native::entry_under(card_root, target)?.is_none() {
                    return Err("the file was removed from the card".into());
                }
                let mut existing = native::open_replaceable(&path)?;
                if native::link_count(&existing)? != 1 {
                    return Err("the file is a hard link".into());
                }
                if let Some(expect) = expect {
                    if hash_file(&mut existing, check)?.0 != expect {
                        return Err("the file on the card changed".into());
                    }
                }
                backup::fault(points.1)?;
                native::publish_replacement_holding(&staged, &path, Some(existing))
            }
        }
    })();
    if let Err(error) = result {
        let _ = native::delete_open_file(&staged);
        return Err((false, error));
    }
    drop(staged);
    let none = || Ok(());
    match native::open_regular(&path).and_then(|mut file| hash_file(&mut file, &none)) {
        Ok(found) if found == (sha.to_owned(), size) => Ok(()),
        Ok(_) => Err((true, "the written file did not verify on the card".into())),
        Err(error) => Err((true, format!("the written file could not be checked ({error})"))),
    }
}

/// Deletes an added file while it still holds the bytes written (when known).
fn remove_added(card_root: &Path, target: &str, expect: Option<(&str, u64)>) -> Outcome<()> {
    let path = card_root.join(crate::relative(target)?);
    match native::entry_under(card_root, target)? {
        None => return Ok(()),
        Some(Found::File(_)) => {}
        Some(_) => return Err("it is no longer a file".into()),
    }
    let _guards = native::lock_path(&folder(card_root, parent(target))?)?;
    let mut file = native::open_removable_file(&path)?;
    if native::link_count(&file)? != 1 {
        return Err("it is a hard link".into());
    }
    if let Some((sha, size)) = expect {
        if hash_file(&mut file, &|| Ok(()))? != (sha.to_owned(), size) {
            return Err("it changed after the restore wrote it".into());
        }
    }
    native::delete_open_file(&file)?;
    drop(file);
    match native::entry_under(card_root, target)? {
        None => Ok(()),
        Some(_) => Err("it could not be removed".into()),
    }
}

/// Creates missing folders between a found location root and `parent`.
fn ensure_folders(card_root: &Path, root: &str, parent: &str, created: &mut Vec<String>) -> Outcome<()> {
    if same_path(parent, root) {
        return Ok(());
    }
    let rest = below(root, parent).ok_or("the folder is outside the card's save folder")?;
    match native::entry_under(card_root, root)? {
        Some(Found::Dir) => {}
        _ => return Err(format!("the save folder {root} is no longer on the card")),
    }
    let mut prefix = root.to_owned();
    for part in rest.split('/') {
        prefix = format!("{prefix}/{part}");
        match native::entry_under(card_root, &prefix)? {
            Some(Found::Dir) => {}
            Some(_) => return Err(format!("{prefix} is not a folder")),
            None => {
                backup::fault("restore-folder")?;
                fs::create_dir(folder(card_root, &prefix)?).map_err(|error| format!("{prefix}: {}", describe(error)))?;
                created.push(prefix.clone());
                if native::entry_under(card_root, &prefix)? != Some(Found::Dir) {
                    return Err(format!("{prefix} could not be created safely"));
                }
            }
        }
    }
    Ok(())
}

/// Whether a file name is a staged copy an earlier restore left behind.
fn leftover(name: &str) -> bool {
    let Some(inner) = name.strip_prefix('.').and_then(|rest| rest.strip_suffix(".part")) else {
        return false;
    };
    inner.rfind(LEFTOVER).is_some_and(|at| at > 0 && Uuid::parse_str(&inner[at + LEFTOVER.len()..]).is_ok())
}

/// Removes leftover staged copies (regular files only) from a card folder.
fn clear_leftovers(card_root: &Path, relative: &str) {
    if !matches!(native::entry_under(card_root, relative), Ok(Some(Found::Dir))) && !relative.is_empty() {
        return;
    }
    let Ok(dir) = folder(card_root, relative) else { return };
    let Ok(_guards) = native::lock_path(&dir) else { return };
    let Ok(items) = fs::read_dir(&dir) else { return };
    for item in items.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        let Ok(meta) = fs::symlink_metadata(item.path()) else { continue };
        if leftover(&name) && meta.is_file() && !native::is_link(&meta) {
            if let Ok(file) = native::open_removable_file(&item.path()) {
                let _ = native::delete_open_file(&file);
            }
        }
    }
}

fn report(
    id: &str,
    status: RestoreStatus,
    plan: &RestorePlan,
    outcomes: &[(RestoreFileOutcome, Option<String>)],
    pre_restore_session: Option<String>,
    message: Option<String>,
) -> SaveRestoreReport {
    SaveRestoreReport {
        id: id.to_owned(),
        status,
        files: plan
            .files
            .iter()
            .zip(outcomes)
            .map(|(file, (outcome, message))| RestoreFileReport {
                target: file.target.clone(),
                action: file.action,
                outcome: *outcome,
                message: message.clone(),
            })
            .collect(),
        pre_restore_session,
        message,
    }
}

/// Runs a reviewed restore. Every check happens before the first card write;
/// errors before then (`Err`) leave the card untouched. Once writing starts,
/// the outcome is reported in the returned report, including rollback.
pub fn run(
    request: &RunRequest<'_>,
    check: &dyn Fn() -> Outcome<()>,
    progress: &mut dyn FnMut(&RestoreProgress),
) -> Outcome<SaveRestoreReport> {
    let plan = request.plan;
    if plan.library_id != request.library_id || plan.card_root != request.card_root {
        return Err(REVIEW_AGAIN.into());
    }
    if plan.cross_gamer && !request.cross_gamer_confirmed {
        return Err(format!("Confirm restoring {}'s save for {}.", plan.source_gamer_name, plan.gamer_name));
    }
    match catalog_gamer(request.library_root, request.library_id, &plan.gamer_id)? {
        None => return Err("That gamer is not in this library. Choose another gamer.".into()),
        Some(gamer) if gamer.archived => {
            return Err(format!("{} is archived. Restore them in Settings or choose another gamer.", gamer.name))
        }
        Some(_) => {}
    }
    check_root(request.card_root)?;
    check()?;

    // Revalidate the source contents and every target against the review.
    for file in &plan.files {
        if !blob_intact(request.library_root, &plan.source_gamer_id, &file.sha256, file.size, check)? {
            return Err(format!(
                "The stored copy of {} is damaged or missing. Nothing was written to the card.",
                file.source_path
            ));
        }
    }
    for file in &plan.files {
        let found = probe(request.card_root, &file.location_root, &file.target, check)?;
        let same = match (&found, &file.existing) {
            (Ok(Existing::Absent), Existing::Absent) => true,
            (Ok(Existing::File { size, sha256, .. }), Existing::File { size: was, sha256: was_sha, .. }) => {
                size == was && sha256 == was_sha
            }
            _ => false,
        };
        if !same {
            return Err(CARD_CHANGED.into());
        }
    }
    let id = Uuid::new_v4().to_string();
    let writes = plan.files.iter().filter(|file| file.action != RestoreAction::Unchanged).count();
    let mut outcomes = plan
        .files
        .iter()
        .map(|file| match file.action {
            RestoreAction::Unchanged => (RestoreFileOutcome::Unchanged, None),
            _ => (RestoreFileOutcome::NotWritten, None),
        })
        .collect::<Vec<_>>();
    if writes == 0 {
        return Ok(report(
            &id,
            RestoreStatus::Unchanged,
            plan,
            &outcomes,
            None,
            Some("The card already holds these exact files, so nothing was written.".into()),
        ));
    }
    let replaced = plan.files.iter().filter(|file| file.action == RestoreAction::Replace).collect::<Vec<_>>();
    #[cfg(windows)]
    {
        let needed = plan
            .files
            .iter()
            .filter(|file| file.action != RestoreAction::Unchanged)
            .map(|file| file.size)
            .sum::<u64>();
        if native::available_space(request.card_root)? < needed.saturating_add(CARD_MARGIN) {
            return Err("The card does not have enough free space for this restore. Nothing was written.".into());
        }
        let backup_bytes = existing_bytes(replaced.iter().map(|file| &file.existing));
        if native::available_space(request.library_root)? < backup_bytes.saturating_add(backup::SPACE_MARGIN) {
            return Err(
                "The library drive does not have enough free space for the pre-restore backup. Nothing was written to the card."
                    .into(),
            );
        }
    }
    #[cfg(not(windows))]
    let _ = CARD_MARGIN;

    // Back up everything that will be replaced, into the destination gamer's history.
    let started_at = crate::cards::now_utc();
    let started_ms = backup::now_ms();
    let mut pre_restore_session = None;
    if !replaced.is_empty() {
        let files = replaced
            .iter()
            .map(|file| {
                let Existing::File { sha256, size, .. } = &file.existing else { unreachable!("replaced files exist") };
                PreRestoreFile { entry: file.entry.clone(), sha256: sha256.clone(), size: *size }
            })
            .collect::<Vec<_>>();
        let session = back_up_before_restore(
            &PreRestore {
                library_root: request.library_root,
                library_id: request.library_id,
                gamer_id: &plan.gamer_id,
                gamer_source: plan.gamer_source,
                card_root: request.card_root,
                card: plan.card.clone(),
                rule: plan.rule.clone(),
                catalog_version: plan.catalog_version.clone(),
                restore_id: &id,
            },
            &files,
            check,
            &mut |done, total, path| {
                progress(&RestoreProgress {
                    phase: RestorePhase::Backup,
                    done,
                    total,
                    path: (!path.is_empty()).then(|| path.to_owned()),
                })
            },
        )
        .map_err(|error| format!("{error} Nothing was written to the card."))?;
        pre_restore_session = Some(session.id);
    }

    // The pending record: published before the first card write.
    let record = RestoreRecord {
        format: RECORD_FORMAT.into(),
        version: RECORD_VERSION,
        id: id.clone(),
        library_id: request.library_id.to_owned(),
        gamer_id: plan.gamer_id.clone(),
        gamer_source: plan.gamer_source,
        source_gamer_id: plan.source_gamer_id.clone(),
        line_id: plan.line_id.clone(),
        session_id: plan.session_id.clone(),
        title: plan.title.clone(),
        card: plan.card.clone(),
        mode: plan.mode,
        started_at,
        started_ms,
        pre_restore_session: pre_restore_session.clone(),
        targets: plan
            .files
            .iter()
            .map(|file| {
                let (existing_sha256, existing_size) = match &file.existing {
                    Existing::Absent => (None, None),
                    Existing::File { sha256, size, .. } => (Some(sha256.clone()), Some(*size)),
                };
                RecordTarget {
                    target: file.target.clone(),
                    role: file.role,
                    kind: file.kind,
                    source_path: file.source_path.clone(),
                    action: file.action,
                    sha256: file.sha256.clone(),
                    size: file.size,
                    existing_sha256,
                    existing_size,
                }
            })
            .collect(),
    };
    validate_record(&record)?;
    if let Err(error) = write_record(request.library_root, &plan.gamer_id, &format!("{id}.json"), &record, "restore-record") {
        let kept = pre_restore_session
            .as_ref()
            .map(|session| format!(" The pre-restore backup {session} was kept."))
            .unwrap_or_default();
        return Err(format!("The restore record could not be saved ({error}). Nothing was written to the card.{kept}"));
    }

    // Card writes, file by file.
    let folders = plan.files.iter().map(|file| parent(&file.target).to_owned()).collect::<BTreeSet<_>>();
    for relative in &folders {
        clear_leftovers(request.card_root, relative);
    }
    let blob = |gamer: &str, sha: &str| request.library_root.join(blob_path(gamer, sha));
    let mut written = Vec::<(usize, bool)>::new();
    let mut created = Vec::new();
    let mut failure = None;
    let mut done = 0;
    for (index, file) in plan.files.iter().enumerate() {
        if file.action == RestoreAction::Unchanged {
            continue;
        }
        progress(&RestoreProgress { phase: RestorePhase::Restore, done, total: writes, path: Some(file.target.clone()) });
        if let Err(error) = check() {
            failure = Some(error);
            break;
        }
        if let Err(error) = ensure_folders(request.card_root, &file.location_root, parent(&file.target), &mut created) {
            outcomes[index].1 = Some(error.clone());
            failure = Some(error);
            break;
        }
        let publish = match (&file.action, &file.existing) {
            (RestoreAction::Replace, Existing::File { sha256, .. }) => Publish::Replace { expect: Some(sha256.as_str()) },
            _ => Publish::Add,
        };
        let source = blob(&plan.source_gamer_id, &file.sha256);
        match write_file(
            request.card_root,
            &file.target,
            Contents { blob: &source, sha: &file.sha256, size: file.size },
            publish,
            RESTORE_POINTS,
            check,
        ) {
            Ok(()) => {
                outcomes[index] = (RestoreFileOutcome::Written, None);
                written.push((index, true));
                done += 1;
            }
            Err((published, error)) => {
                if published {
                    written.push((index, false));
                }
                outcomes[index].1 = Some(error.clone());
                failure = Some(error);
                break;
            }
        }
    }

    let (status, message) = match failure {
        None => {
            progress(&RestoreProgress { phase: RestorePhase::Restore, done, total: writes, path: None });
            (RestoreStatus::Restored, None)
        }
        Some(failure) => {
            // Roll back in reverse order without the job's check: a cancelled job must still undo.
            let none = || Ok(());
            let mut stuck = Vec::new();
            for (step, (index, verified)) in written.iter().rev().enumerate() {
                let file = &plan.files[*index];
                progress(&RestoreProgress {
                    phase: RestorePhase::Rollback,
                    done: step,
                    total: written.len(),
                    path: Some(file.target.clone()),
                });
                let undone = match &file.existing {
                    Existing::File { sha256, size, .. } => write_file(
                        request.card_root,
                        &file.target,
                        Contents { blob: &blob(&plan.gamer_id, sha256), sha: sha256, size: *size },
                        Publish::Replace { expect: verified.then_some(file.sha256.as_str()) },
                        ROLLBACK_POINTS,
                        &none,
                    )
                    .map_err(|(_, error)| error),
                    Existing::Absent => {
                        backup::fault(ROLLBACK_POINTS.1).and_then(|()| {
                            remove_added(request.card_root, &file.target, verified.then_some((file.sha256.as_str(), file.size)))
                        })
                    }
                };
                match undone {
                    Ok(()) => outcomes[*index].0 = RestoreFileOutcome::RolledBack,
                    Err(error) => {
                        let earlier = outcomes[*index].1.take();
                        outcomes[*index] = (
                            RestoreFileOutcome::Failed,
                            Some(match earlier {
                                Some(earlier) => format!("{earlier}; it could not be put back ({error})"),
                                None => format!("It could not be put back ({error})."),
                            }),
                        );
                        stuck.push(file.target.clone());
                    }
                }
            }
            progress(&RestoreProgress { phase: RestorePhase::Rollback, done: written.len(), total: written.len(), path: None });
            if stuck.is_empty() {
                for relative in created.iter().rev() {
                    if let Ok(path) = folder(request.card_root, relative) {
                        let _ = fs::remove_dir(path);
                    }
                }
                let message = if written.is_empty() {
                    format!("The restore stopped before changing the card ({failure}). Nothing on the card changed.")
                } else {
                    format!("The restore stopped ({failure}). Every file it wrote was put back as it was.")
                };
                (RestoreStatus::RolledBack, Some(message))
            } else {
                stuck.reverse();
                let originals = match &pre_restore_session {
                    Some(session) => format!(
                        " The original files are kept in {}'s pre-restore backup session {session}.",
                        plan.gamer_name
                    ),
                    None => String::new(),
                };
                (
                    RestoreStatus::Failed,
                    Some(format!(
                        "The restore stopped ({failure}) and {} could not be put back.{originals}",
                        stuck.join(", ")
                    )),
                )
            }
        }
    };

    let mut message = message;
    let result = RestoreResult {
        format: RESULT_FORMAT.into(),
        version: RECORD_VERSION,
        id: id.clone(),
        finished_at: crate::cards::now_utc(),
        finished_ms: backup::now_ms(),
        status,
        files: report(&id, status, plan, &outcomes, None, None).files,
        message: message.clone(),
    };
    if let Err(error) = write_record(request.library_root, &plan.gamer_id, &format!("{id}.result.json"), &result, "restore-result") {
        let note = format!(
            "The restore result could not be recorded ({error}); the Saves page lists this restore as incomplete."
        );
        message = Some(match message {
            Some(message) => format!("{message} {note}"),
            None => note,
        });
    }
    Ok(report(&id, status, plan, &outcomes, pre_restore_session, message))
}

#[cfg(test)]
mod tests;
