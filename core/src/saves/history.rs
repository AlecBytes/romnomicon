//! The Saves page: library-wide save history, owner edits, export and removal.
//!
//! Everything here is derived from the committed backup manifests written by
//! [`super::backup`] plus a gamer's append-only owner edits:
//!
//! ```text
//! Saves/<gamer>/sessions/<session>.json  committed backups (never changed here)
//! Saves/<gamer>/blobs/<sha256>           verified contents (never changed here)
//! Saves/<gamer>/edits/<edit>.json        one immutable owner edit per file
//! Saves/<gamer>/staging/                 in-progress copies; `<uuid>.part` leftovers are cleared
//! ```
//!
//! A save line is one gamer, source card, firmware profile and card-relative
//! primary file (the backup lineage). Companion files of the same save group
//! travel with each version. A version is a distinct capture of the line: a
//! capture with the same contents only extends the current version.
//!
//! An edit file (`ROMnomicon-SaveEdit` version 1) records a version note, label
//! and pin, a manual ROM association, or the removal of historical versions
//! from the history. Edits are folded in (`atMs`, `id`) order: the last note per
//! version and the last association per line win, and removals accumulate. The
//! newest version can never be hidden. Edits naming unknown lines or sessions
//! are kept and ignored; unreadable, invalid, newer or misplaced edit files are
//! reported and skipped, never rewritten. Removal only hides versions; blobs stay
//! on disk until retention cleans them up.
//!
//! Reads never create anything. Callers hold the library's cross-process writer
//! lock for [`annotate`], [`associate`] and [`remove_versions`]. [`export`]
//! writes only into the owner's chosen folder and never replaces a file.
use super::backup::{
    self, canonical_uuid, catalog_gamer, clear_staging, ensure_dir, gamer_dir, hash_file, lineage, load_sessions,
    read_record, valid_sha, EntryOutcome, Session, SessionEntry, SessionStatus, SessionSummary, SourceCard,
};
use super::{MatchConfidence, MatchStatus, RomIdentity, SaveKind};
use crate::bios::Firmware;
use crate::cards::CardSlot;
use crate::gamers::{self, Gamer, StoreState, SAVES_DIR};
use crate::native::{self, describe, Entry as Found, Outcome};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub const EDIT_FORMAT: &str = "ROMnomicon-SaveEdit";
/// Current edit version. Newer edits are reported and skipped, never rewritten.
pub const EDIT_VERSION: u32 = 1;
pub const MAX_SAVE_LABEL: usize = 60;
pub const MAX_SAVE_NOTE: usize = 1000;
const MAX_EDIT_BYTES: u64 = 256 << 10;
const MAX_LINE_CHARS: usize = 8192;
const BUFFER: usize = 1 << 16;

const NOT_FOUND: &str = "That save is not in this library's history.";
const NOT_A_VERSION: &str = "That version is not in this save's history.";
const REVIEW_AGAIN: &str = "Review the removal again.";

// ----- Edit records -----

/// A managed library ROM (`ListItem` system and system-relative path).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LibraryRom {
    pub system: String,
    pub path: String,
}

/// One of the owner's changes, tagged by `type`. `line` is the gamer-relative
/// lineage (`<cardId>|<profile or ->|<lower-case path>`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Change {
    /// The version's label, note and pin; the last one per version wins.
    Note { line: String, session: String, label: Option<String>, note: Option<String>, pinned: bool },
    /// The owner's ROM for an unverified save; `null` clears it.
    Associate { line: String, rom: Option<LibraryRom> },
    /// Hides historical versions from the history. Their contents stay stored
    /// until retention cleanup collects them. `reason` is `retention` for
    /// versions removed by a retention cleanup; edits without it are manual.
    Remove {
        line: String,
        sessions: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<RemovalReason>,
    },
}

/// Why versions were removed; absent for the owner's manual removals.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RemovalReason {
    Retention,
}

impl Change {
    fn line(&self) -> &str {
        match self {
            Change::Note { line, .. } | Change::Associate { line, .. } | Change::Remove { line, .. } => line,
        }
    }
}

/// One immutable owner edit, stored as `Saves/<gamer>/edits/<id>.json`.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edit {
    pub format: String,
    pub version: u32,
    pub id: String,
    pub library_id: String,
    pub gamer_id: String,
    /// UTC, like session times.
    pub at: String,
    /// Orders edits; strictly increasing per gamer when written by ROMnomicon.
    pub at_ms: u64,
    pub change: Change,
}

fn short(value: &str, limit: usize) -> bool {
    !value.is_empty() && value.chars().count() <= limit
}

fn validate_edit(edit: &Edit) -> Outcome<()> {
    if edit.format != EDIT_FORMAT || edit.version != EDIT_VERSION {
        return Err("unsupported edit format".into());
    }
    for (value, what) in [(&edit.id, "edit"), (&edit.library_id, "library"), (&edit.gamer_id, "gamer")] {
        if !canonical_uuid(value) {
            return Err(format!("invalid {what} ID"));
        }
    }
    crate::cards::validate_timestamp("edit", &edit.at)?;
    if !short(edit.change.line(), MAX_LINE_CHARS) || !edit.change.line().contains('|') {
        return Err("invalid save line".into());
    }
    match &edit.change {
        Change::Note { session, label, note, .. } => {
            if !canonical_uuid(session) {
                return Err("invalid session ID".into());
            }
            if label.as_deref().is_some_and(|label| !short(label, MAX_SAVE_LABEL))
                || note.as_deref().is_some_and(|note| !short(note, MAX_SAVE_NOTE))
            {
                return Err("the label or note is empty or too long".into());
            }
        }
        Change::Associate { rom, .. } => {
            if let Some(rom) = rom {
                if !short(&rom.system, 64) {
                    return Err("invalid ROM system".into());
                }
                crate::relative(&rom.path).map_err(|_| "invalid ROM path".to_owned())?;
            }
        }
        Change::Remove { sessions, .. } => {
            if sessions.is_empty() || sessions.iter().any(|id| !canonical_uuid(id)) {
                return Err("invalid session list".into());
            }
        }
    }
    Ok(())
}

/// Reads one gamer's edits in fold order. Unreadable, newer or misplaced edit
/// files are reported and skipped; nothing is changed or created.
fn load_edits(library_root: &Path, gamer_id: &str) -> (Vec<Edit>, Vec<String>) {
    let gamer = gamer_dir(library_root, gamer_id);
    let dir = gamer.join("edits");
    let mut edits = Vec::new();
    let mut issues = Vec::new();
    for (path, label) in [(&gamer, gamer_id.to_owned()), (&dir, format!("{gamer_id}/edits"))] {
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (edits, issues),
            Err(error) => {
                issues.push(format!("Saves/{label} could not be read ({}); its edits were skipped.", describe(error)));
                return (edits, issues);
            }
            Ok(meta) if native::is_link(&meta) || !meta.is_dir() => {
                issues.push(format!("Saves/{label} is a link or not a folder; its edits were skipped."));
                return (edits, issues);
            }
            Ok(_) => {}
        }
    }
    let mut names = Vec::new();
    match fs::read_dir(&dir) {
        Ok(items) => {
            for item in items {
                match item {
                    Ok(item) => names.push(item.file_name().to_string_lossy().into_owned()),
                    Err(error) => issues.push(format!("Saves/{gamer_id}/edits could not be listed ({}).", describe(error))),
                }
            }
        }
        Err(error) => {
            issues.push(format!("Saves/{gamer_id}/edits could not be read ({}); its edits were skipped.", describe(error)));
            return (edits, issues);
        }
    }
    names.sort();
    for name in names {
        let label = format!("Saves/{gamer_id}/edits/{name}");
        let Some(id) = name.strip_suffix(".json").filter(|id| canonical_uuid(id)) else {
            issues.push(format!("{label} is not a ROMnomicon edit and was ignored."));
            continue;
        };
        let bytes = match read_record(&dir.join(&name), MAX_EDIT_BYTES) {
            Ok(bytes) => bytes,
            Err(error) => {
                issues.push(format!("{label} could not be read ({error}); it was skipped."));
                continue;
            }
        };
        let version = serde_json::from_slice::<serde_json::Value>(&bytes)
            .ok()
            .and_then(|value| value.get("version").and_then(|v| v.as_u64()));
        if version.is_some_and(|version| version > u64::from(EDIT_VERSION)) {
            issues.push(format!("{label} was written by a newer ROMnomicon; it was preserved and skipped."));
            continue;
        }
        match serde_json::from_slice::<Edit>(&bytes)
            .map_err(describe)
            .and_then(|edit| validate_edit(&edit).map(|()| edit))
        {
            Ok(edit) if edit.id == id && edit.gamer_id == gamer_id => edits.push(edit),
            Ok(_) => issues.push(format!("{label} belongs to another edit or gamer; it was skipped.")),
            Err(error) => issues.push(format!("{label} is invalid ({error}); it was preserved and skipped.")),
        }
    }
    edits.sort_by(|a, b| (a.at_ms, &a.id).cmp(&(b.at_ms, &b.id)));
    (edits, issues)
}

// ----- Wire types -----

/// A gamer as the Saves page shows it; archived gamers keep their history.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SavesGamer {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub avatar: Option<String>,
    pub archived: bool,
}

/// A source card seen in any session, with its newest recorded details.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SavesCard {
    pub card_id: String,
    pub name: String,
    pub device: Option<String>,
    pub firmware: Option<Firmware>,
    pub firmware_version: Option<String>,
    pub slot: Option<CardSlot>,
    /// Still in this app's card registry; forgotten cards keep their history.
    pub registered: bool,
}

/// The owner's manual ROM choice. The detected identity is kept.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveAssociation {
    pub rom: LibraryRom,
    pub at: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveVersionSummary {
    pub session_id: String,
    pub captured_at: String,
    pub captured_ms: u64,
    pub modified_ms: Option<u64>,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveCompanion {
    pub path: String,
    pub kind: SaveKind,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum VersionOutcome {
    New,
    Changed,
}

/// One distinct capture of a line.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveVersion {
    #[serde(flatten)]
    pub summary: SaveVersionSummary,
    pub card: SourceCard,
    pub rule_label: Option<String>,
    pub kind: SaveKind,
    pub slot: Option<String>,
    pub rom_confidence: MatchConfidence,
    pub session_status: SessionStatus,
    pub outcome: VersionOutcome,
    /// These contents were stored earlier (the save returned to an earlier state).
    pub reused_contents: bool,
    /// The newest session in which the card still held these contents.
    pub seen_until: String,
    pub companions: Vec<SaveCompanion>,
    pub label: Option<String>,
    pub note: Option<String>,
    pub pinned: bool,
    /// The line's newest version; never removable.
    pub latest: bool,
    /// The card-relative primary path as this version captured it.
    #[serde(skip)]
    path: String,
    /// Every session whose capture of the line belongs to this version, oldest first.
    #[serde(skip)]
    sessions: Vec<String>,
}

impl SaveVersion {
    /// The card-relative primary path as this version captured it.
    pub(crate) fn path(&self) -> &str {
        &self.path
    }
    /// Every session whose capture of the line belongs to this version.
    pub(crate) fn spanned_sessions(&self) -> &[String] {
        &self.sessions
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveLine {
    /// `<gamerId>|<cardId>|<profile or ->|<lower-case path>`.
    pub id: String,
    pub gamer_id: String,
    pub card_id: String,
    pub profile: Option<String>,
    pub subprofile: Option<String>,
    pub path: String,
    pub kind: SaveKind,
    pub slot: Option<String>,
    pub auto_slot: bool,
    pub name: String,
    pub system: Option<String>,
    pub core: Option<String>,
    pub rom_status: MatchStatus,
    pub rom_confidence: MatchConfidence,
    pub rom_identity: Option<RomIdentity>,
    pub rom_path: Option<String>,
    pub association: Option<SaveAssociation>,
    pub library_rom: Option<LibraryRom>,
    pub title: String,
    /// Visible versions.
    pub versions: usize,
    pub pinned: usize,
    pub latest: SaveVersionSummary,
    pub last_seen_at: String,
    pub missing: bool,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum OverviewState {
    Ready,
    NoLibrary,
    NoCatalog,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SavesOverview {
    pub state: OverviewState,
    pub gamers: Vec<SavesGamer>,
    pub cards: Vec<SavesCard>,
    /// Newest lines first.
    pub lines: Vec<SaveLine>,
    /// Newest first. Pre-restore backups are included (see `SessionSummary::purpose`).
    pub sessions: Vec<SessionSummary>,
    /// Restores recorded in the library, newest first.
    pub restores: Vec<super::restore::RestoreSummary>,
    /// Unreadable, newer or stray session, edit and restore files, which were preserved and skipped.
    pub issues: Vec<String>,
}

impl SavesOverview {
    fn empty(state: OverviewState) -> Self {
        Self {
            state,
            gamers: Vec::new(),
            cards: Vec::new(),
            lines: Vec::new(),
            sessions: Vec::new(),
            restores: Vec::new(),
            issues: Vec::new(),
        }
    }
}

/// The overview when no managed library is active.
pub fn no_library() -> SavesOverview {
    SavesOverview::empty(OverviewState::NoLibrary)
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveLineDetail {
    pub line: SaveLine,
    /// Newest first; removed versions are left out.
    pub versions: Vec<SaveVersion>,
    pub removed: usize,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveExportReport {
    /// Absolute paths written, in order.
    pub written: Vec<String>,
    pub bytes: u64,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum KeptReason {
    Latest,
    Pinned,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct KeptVersion {
    pub session_id: String,
    pub reason: KeptReason,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveRemovalPreview {
    /// One-time confirmation token; the caller binds it to the line and `removable`.
    pub token: String,
    pub line_id: String,
    pub removable: Vec<SaveVersion>,
    /// Selected versions that stay, with the reason.
    pub kept: Vec<KeptVersion>,
}

/// The owner's label, note and pin for one version.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveVersionEdit {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub pinned: bool,
}

// ----- Inputs -----

/// An available ROM of the active library, supplied by the caller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AvailableRom {
    pub rom: LibraryRom,
    /// Lower- or upper-case hex SHA-1 of the ROM, when the index carries it.
    pub sha1: Option<String>,
}

/// The active library and the caller's plain data the history needs.
#[derive(Clone, Copy, Debug)]
pub struct Scope<'a> {
    pub library_root: &'a Path,
    pub library_id: &'a str,
    /// Available ROMs of the active library, for `libraryRom` and associations.
    pub roms: &'a [AvailableRom],
    /// Card IDs in this app's card registry.
    pub registered: &'a BTreeSet<String>,
}

// ----- Derivation -----

/// A version's label, note and pin.
type Annotation = (Option<String>, Option<String>, bool);

/// Edits folded in order.
#[derive(Default)]
struct Folded {
    /// Keyed by line and session.
    notes: BTreeMap<(String, String), Annotation>,
    associations: BTreeMap<String, Option<SaveAssociation>>,
    removed: BTreeMap<String, BTreeSet<String>>,
}

impl Folded {
    fn new(edits: &[Edit]) -> Self {
        let mut folded = Self::default();
        for edit in edits {
            match &edit.change {
                Change::Note { line, session, label, note, pinned } => {
                    folded.notes.insert((line.clone(), session.clone()), (label.clone(), note.clone(), *pinned));
                }
                Change::Associate { line, rom } => {
                    let association = rom.clone().map(|rom| SaveAssociation { rom, at: edit.at.clone() });
                    folded.associations.insert(line.clone(), association);
                }
                Change::Remove { line, sessions, .. } => {
                    folded.removed.entry(line.clone()).or_default().extend(sessions.iter().cloned());
                }
            }
        }
        folded
    }
}

/// One derived line with every version (oldest first) and the hidden ones.
pub(crate) struct Derived {
    /// The gamer-relative lineage.
    pub(crate) key: String,
    pub(crate) line: SaveLine,
    /// Visible versions, oldest first.
    pub(crate) visible: Vec<SaveVersion>,
    /// Versions hidden by removals, oldest first.
    pub(crate) hidden: Vec<SaveVersion>,
    pub(crate) removed: usize,
}

impl Derived {
    fn detail(&self) -> SaveLineDetail {
        SaveLineDetail { line: self.line.clone(), versions: self.visible.iter().rev().cloned().collect(), removed: self.removed }
    }
    fn version(&self, session_id: &str) -> Option<&SaveVersion> {
        self.visible.iter().find(|version| version.summary.session_id == session_id)
    }
}

fn stem(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_owned(),
        _ => name.to_owned(),
    }
}

fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The library ROM a verified identity names: by SHA-1 when known, else by
/// system and reference name among ROMs whose SHA-1 is unknown.
fn resolve_rom(identity: &RomIdentity, roms: &[AvailableRom]) -> Option<LibraryRom> {
    let same_system = || roms.iter().filter(|rom| rom.rom.system == identity.system);
    same_system()
        .find(|rom| rom.sha1.as_deref().is_some_and(|sha| sha.eq_ignore_ascii_case(&identity.sha1)))
        .or_else(|| {
            same_system().find(|rom| rom.sha1.is_none() && stem(&rom.rom.path) == identity.reference_name)
        })
        .map(|rom| rom.rom.clone())
}

fn companion(entry: &SessionEntry) -> SaveCompanion {
    SaveCompanion {
        path: entry.path.clone(),
        kind: entry.kind,
        size: entry.size.unwrap_or_default(),
        sha256: entry.sha256.clone().unwrap_or_default(),
    }
}

struct Capture<'s> {
    session: &'s Session,
    entry: &'s SessionEntry,
    companions: Vec<&'s SessionEntry>,
}

/// Derives one gamer's lines from its sessions (oldest first) and edits.
pub(crate) fn derive(gamer_id: &str, sessions: &[Session], edits: &[Edit], roms: &[AvailableRom]) -> Vec<Derived> {
    let folded = Folded::new(edits);
    let mut captures = BTreeMap::<String, Vec<Capture<'_>>>::new();
    let mut mentioned = BTreeMap::<String, EntryOutcome>::new();
    for session in sessions {
        let card = session.card.card_id.as_str();
        let primary_groups = session
            .entries
            .iter()
            .filter(|entry| entry.primary && entry.sha256.is_some())
            .map(|entry| entry.group.as_str())
            .collect::<BTreeSet<_>>();
        for entry in &session.entries {
            let key = lineage(card, entry.profile.as_deref(), &entry.path);
            mentioned.insert(key.clone(), entry.outcome);
            if entry.sha256.is_none() || (!entry.primary && primary_groups.contains(entry.group.as_str())) {
                continue;
            }
            let companions = if entry.primary {
                session
                    .entries
                    .iter()
                    .filter(|other| !other.primary && other.sha256.is_some() && other.group == entry.group)
                    .collect()
            } else {
                Vec::new()
            };
            captures.entry(key).or_default().push(Capture { session, entry, companions });
        }
    }

    let mut lines = Vec::new();
    for (key, captured) in captures {
        let mut versions: Vec<SaveVersion> = Vec::new();
        let mut seen = BTreeSet::new();
        for Capture { session, entry, companions } in &captured {
            let sha = entry.sha256.clone().unwrap_or_default();
            if let Some(current) = versions.last_mut().filter(|version| version.summary.sha256 == sha) {
                current.seen_until = session.finished_at.clone();
                current.sessions.push(session.id.clone());
                continue;
            }
            let reused = seen.contains(&sha) || (entry.blob_reused && entry.outcome == EntryOutcome::Changed);
            seen.insert(sha.clone());
            let (label, note, pinned) =
                folded.notes.get(&(key.clone(), session.id.clone())).cloned().unwrap_or_default();
            versions.push(SaveVersion {
                summary: SaveVersionSummary {
                    session_id: session.id.clone(),
                    captured_at: session.finished_at.clone(),
                    captured_ms: session.finished_ms,
                    modified_ms: entry.modified_ms,
                    size: entry.size.unwrap_or_default(),
                    sha256: sha,
                },
                card: session.card.clone(),
                rule_label: session.rule.as_ref().map(|rule| rule.label.clone()),
                kind: entry.kind,
                slot: entry.slot.clone(),
                rom_confidence: entry.rom_confidence,
                session_status: session.status,
                outcome: if versions.is_empty() { VersionOutcome::New } else { VersionOutcome::Changed },
                reused_contents: reused,
                seen_until: session.finished_at.clone(),
                companions: companions.iter().map(|entry| companion(entry)).collect(),
                label,
                note,
                pinned,
                latest: false,
                path: entry.path.clone(),
                sessions: vec![session.id.clone()],
            });
        }
        let Some(newest) = captured.last() else { continue };
        let Some(latest) = versions.last_mut() else { continue };
        latest.latest = true;
        let latest = latest.summary.clone();
        let hidden = folded.removed.get(&key);
        let (visible, hidden): (Vec<_>, Vec<_>) = versions
            .into_iter()
            .partition(|version| version.latest || hidden.is_none_or(|hidden| !hidden.contains(&version.summary.session_id)));
        let entry = newest.entry;
        let association = folded.associations.get(&key).cloned().flatten();
        let library_rom = association
            .as_ref()
            .map(|association| association.rom.clone())
            .or_else(|| entry.rom_identity.as_ref().and_then(|identity| resolve_rom(identity, roms)));
        let title = association
            .as_ref()
            .map(|association| stem(&association.rom.path))
            .or_else(|| entry.rom_identity.as_ref().map(|identity| identity.reference_name.clone()))
            .unwrap_or_else(|| entry.name.clone());
        let line = SaveLine {
            id: format!("{gamer_id}|{key}"),
            gamer_id: gamer_id.to_owned(),
            card_id: newest.session.card.card_id.clone(),
            profile: entry.profile.clone(),
            subprofile: entry.subprofile.clone(),
            path: entry.path.clone(),
            kind: entry.kind,
            slot: entry.slot.clone(),
            auto_slot: entry.auto_slot,
            name: entry.name.clone(),
            system: entry.system.clone(),
            core: entry.core.clone(),
            rom_status: entry.rom_status,
            rom_confidence: entry.rom_confidence,
            rom_identity: entry.rom_identity.clone(),
            rom_path: entry.rom_path.clone(),
            association,
            library_rom,
            title,
            versions: visible.len(),
            pinned: visible.iter().filter(|version| version.pinned).count(),
            latest,
            last_seen_at: newest.session.finished_at.clone(),
            missing: mentioned.get(&key) == Some(&EntryOutcome::Missing),
        };
        lines.push(Derived { removed: hidden.len(), key, line, visible, hidden });
    }
    lines
}

// ----- Loading -----

/// The ready catalog's gamers; `None` without a catalog.
fn ready_gamers(library_root: &Path, library_id: &str) -> Outcome<Option<Vec<Gamer>>> {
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

#[derive(Default)]
pub(crate) struct GamerHistory {
    pub(crate) sessions: Vec<Session>,
    pub(crate) edits: Vec<Edit>,
}

/// The message for a gamer whose save folders could not be listed at all.
pub(crate) fn unreadable_gamer(name: &str, error: &str) -> String {
    format!("{name}'s save history could not be read ({error}); it was skipped.")
}

/// One gamer's committed sessions and edits; unreadable files are added to `issues`.
pub(crate) fn load_gamer(library_root: &Path, gamer_id: &str, issues: &mut Vec<String>) -> Outcome<GamerHistory> {
    let (sessions, session_issues) = load_sessions(library_root, gamer_id)?;
    let (edits, edit_issues) = load_edits(library_root, gamer_id);
    issues.extend(session_issues);
    issues.extend(edit_issues);
    Ok(GamerHistory { sessions, edits })
}

fn parse_line_id(line_id: &str) -> Outcome<(&str, &str)> {
    let (gamer_id, key) = line_id.split_once('|').ok_or(NOT_FOUND)?;
    if !canonical_uuid(gamer_id) || key.is_empty() {
        return Err(NOT_FOUND.into());
    }
    Ok((gamer_id, key))
}

/// One line's gamer history and derivation. Read-only.
fn find_line(scope: &Scope<'_>, line_id: &str) -> Outcome<(GamerHistory, Derived)> {
    let (gamer_id, key) = parse_line_id(line_id)?;
    catalog_gamer(scope.library_root, scope.library_id, gamer_id)?.ok_or(NOT_FOUND)?;
    let history = load_gamer(scope.library_root, gamer_id, &mut Vec::new())?;
    let line = derive(gamer_id, &history.sessions, &history.edits, scope.roms)
        .into_iter()
        .find(|line| line.key == key)
        .ok_or(NOT_FOUND)?;
    Ok((history, line))
}

/// The library-wide save history. Read-only; creates nothing.
pub fn overview(scope: &Scope<'_>) -> Outcome<SavesOverview> {
    let Some(catalog) = ready_gamers(scope.library_root, scope.library_id)? else {
        return Ok(SavesOverview::empty(OverviewState::NoCatalog));
    };
    let mut result = SavesOverview::empty(OverviewState::Ready);
    let mut cards = BTreeMap::<String, (u64, &str, SourceCard)>::new();
    let mut sessions = Vec::new();
    let mut histories = Vec::new();
    let mut restores = Vec::new();
    for gamer in &catalog {
        // One unreadable gamer folder must not hide everyone else's saves.
        let history = load_gamer(scope.library_root, &gamer.id, &mut result.issues).unwrap_or_else(|error| {
            result.issues.push(unreadable_gamer(&gamer.name, &error));
            GamerHistory::default()
        });
        histories.push(history);
        let (found, issues) = super::restore::load_summaries(scope.library_root, scope.library_id, &gamer.id);
        restores.extend(found);
        result.issues.extend(issues);
    }
    restores.sort_by(|a, b| (b.started_ms, &b.id).cmp(&(a.started_ms, &a.id)));
    result.restores = restores;
    for (gamer, history) in catalog.iter().zip(&histories) {
        result.gamers.push(SavesGamer {
            id: gamer.id.clone(),
            name: gamer.name.clone(),
            color: gamer.color.clone(),
            avatar: gamer.avatar.clone(),
            archived: gamer.archived,
        });
        for session in &history.sessions {
            sessions.push((session.finished_ms, SessionSummary::from(session)));
            let newer = cards
                .get(&session.card.card_id)
                .is_none_or(|(ms, id, _)| (session.finished_ms, session.id.as_str()) > (*ms, *id));
            if newer {
                cards.insert(session.card.card_id.clone(), (session.finished_ms, &session.id, session.card.clone()));
            }
        }
        result
            .lines
            .extend(derive(&gamer.id, &history.sessions, &history.edits, scope.roms).into_iter().map(|line| line.line));
    }
    sessions.sort_by(|(a_ms, a), (b_ms, b)| (b_ms, &b.id).cmp(&(a_ms, &a.id)));
    result.sessions = sessions.into_iter().map(|(_, summary)| summary).collect();
    result.lines.sort_by(|a, b| {
        b.latest
            .captured_ms
            .cmp(&a.latest.captured_ms)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
    result.cards = cards
        .into_values()
        .map(|(_, _, card)| SavesCard {
            registered: scope.registered.contains(&card.card_id),
            card_id: card.card_id,
            name: card.name,
            device: card.device,
            firmware: card.firmware,
            firmware_version: card.firmware_version,
            slot: card.slot,
        })
        .collect();
    result
        .cards
        .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.card_id.cmp(&b.card_id)));
    Ok(result)
}

/// The files of one visible version: what a restore writes.
pub(crate) struct VersionSource {
    pub gamer_id: String,
    pub title: String,
    pub session: Session,
    /// The version's own file (the line's primary file, or an orphan companion).
    pub primary: SessionEntry,
    pub companions: Vec<SessionEntry>,
}

/// One visible version of a line with its session entries. Read-only.
pub(crate) fn version_source(scope: &Scope<'_>, line_id: &str, session_id: &str) -> Outcome<VersionSource> {
    let (history, derived) = find_line(scope, line_id)?;
    let version = derived.version(session_id).ok_or(NOT_A_VERSION)?;
    let session = history.sessions.iter().find(|session| session.id == session_id).ok_or(NOT_A_VERSION)?;
    let primary = session
        .entries
        .iter()
        .find(|entry| entry.path == version.path && entry.sha256.as_deref() == Some(version.summary.sha256.as_str()))
        .ok_or(NOT_A_VERSION)?
        .clone();
    let companions = if primary.primary {
        session
            .entries
            .iter()
            .filter(|other| !other.primary && other.sha256.is_some() && other.group == primary.group)
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    Ok(VersionSource {
        gamer_id: derived.line.gamer_id.clone(),
        title: derived.line.title.clone(),
        session: session.clone(),
        primary,
        companions,
    })
}

/// One line with its visible versions, newest first. Read-only.
pub fn line(scope: &Scope<'_>, line_id: &str) -> Outcome<SaveLineDetail> {
    Ok(find_line(scope, line_id)?.1.detail())
}

/// One committed session with its entries. Read-only.
pub fn session(scope: &Scope<'_>, gamer_id: &str, session_id: &str) -> Outcome<Session> {
    backup::session(scope.library_root, scope.library_id, gamer_id, session_id)
}

// ----- Writing edits -----

/// Stages, verifies and publishes one edit without replacing anything.
/// Returns the published edit.
pub(crate) fn write_edit(scope: &Scope<'_>, gamer_id: &str, existing: &[Edit], change: Change) -> Outcome<Edit> {
    let at_ms = backup::now_ms().max(existing.iter().map(|edit| edit.at_ms + 1).max().unwrap_or_default());
    let edit = Edit {
        format: EDIT_FORMAT.into(),
        version: EDIT_VERSION,
        id: Uuid::new_v4().to_string(),
        library_id: scope.library_id.to_owned(),
        gamer_id: gamer_id.to_owned(),
        at: crate::cards::now_utc(),
        at_ms,
        change,
    };
    validate_edit(&edit)?;
    let mut bytes = serde_json::to_vec_pretty(&edit).map_err(describe)?;
    bytes.push(b'\n');

    let mut guards = native::lock_path(&scope.library_root.join(SAVES_DIR))?;
    let gamer = gamer_dir(scope.library_root, gamer_id);
    guards.push(ensure_dir(&gamer)?);
    let edits = gamer.join("edits");
    let staging = gamer.join("staging");
    for dir in [&edits, &staging] {
        guards.push(ensure_dir(dir)?);
    }
    clear_staging(&staging)?;
    let mut staged = native::stage(&staging.join(format!("{}.part", Uuid::new_v4())))?;
    let result = (|| {
        backup::fault("edit-write")?;
        staged.write_all(&bytes).map_err(describe)?;
        staged.sync_all().map_err(describe)?;
        staged.seek(SeekFrom::Start(0)).map_err(describe)?;
        let mut check = Vec::new();
        (&mut staged).take(MAX_EDIT_BYTES + 1).read_to_end(&mut check).map_err(describe)?;
        if check != bytes {
            return Err("The change did not verify on the library drive.".to_owned());
        }
        native::publish(&staged, &edits.join(format!("{}.json", edit.id)))
    })();
    if result.is_err() {
        let _ = native::delete_open_file(&staged);
    }
    result.map_err(|error| format!("The change could not be saved ({error}). Nothing was changed."))?;
    Ok(edit)
}

fn tidy(value: Option<&str>, limit: usize, what: &str) -> Outcome<Option<String>> {
    let value = value.map(str::trim).filter(|value| !value.is_empty());
    match value {
        Some(value) if value.chars().count() > limit => Err(format!("Keep the {what} to {limit} characters or fewer.")),
        value => Ok(value.map(str::to_owned)),
    }
}

/// Records a version's label, note and pin. Returns the refreshed line.
pub fn annotate(scope: &Scope<'_>, line_id: &str, session_id: &str, edit: &SaveVersionEdit) -> Outcome<SaveLineDetail> {
    let label = tidy(edit.label.as_deref(), MAX_SAVE_LABEL, "label")?;
    let note = tidy(edit.note.as_deref(), MAX_SAVE_NOTE, "note")?;
    let (history, derived) = find_line(scope, line_id)?;
    derived.version(session_id).ok_or(NOT_A_VERSION)?;
    let (gamer_id, key) = parse_line_id(line_id)?;
    let change = Change::Note { line: key.to_owned(), session: session_id.to_owned(), label, note, pinned: edit.pinned };
    write_edit(scope, gamer_id, &history.edits, change)?;
    line(scope, line_id)
}

/// Associates an unverified save with an available library ROM, or clears the
/// association. The detected identity and name are never changed.
pub fn associate(scope: &Scope<'_>, line_id: &str, rom: Option<&LibraryRom>) -> Outcome<SaveLineDetail> {
    let (history, derived) = find_line(scope, line_id)?;
    if derived.line.rom_identity.is_some() {
        return Err("This save already matches a verified ROM.".into());
    }
    match rom {
        Some(rom) if !scope.roms.iter().any(|available| &available.rom == rom) => {
            return Err("That ROM is not available in the active library.".into())
        }
        None if derived.line.association.is_none() => {
            return Err("This save has no ROM association to clear.".into())
        }
        _ => {}
    }
    let (gamer_id, key) = parse_line_id(line_id)?;
    let change = Change::Associate { line: key.to_owned(), rom: rom.cloned() };
    write_edit(scope, gamer_id, &history.edits, change)?;
    line(scope, line_id)
}

// ----- Removal -----

/// Reviews hiding versions from a line's history. The newest and pinned
/// versions are kept. Read-only; the caller binds the token to `removable`.
pub fn preview_removal(scope: &Scope<'_>, line_id: &str, session_ids: &[String]) -> Outcome<SaveRemovalPreview> {
    if session_ids.is_empty() {
        return Err("Choose at least one version to remove.".into());
    }
    let (_, derived) = find_line(scope, line_id)?;
    let selected = session_ids.iter().map(String::as_str).collect::<BTreeSet<_>>();
    if selected.iter().any(|id| derived.version(id).is_none()) {
        return Err(NOT_A_VERSION.into());
    }
    let mut preview = SaveRemovalPreview {
        token: Uuid::new_v4().to_string(),
        line_id: line_id.to_owned(),
        removable: Vec::new(),
        kept: Vec::new(),
    };
    for version in derived.visible.iter().rev().filter(|version| selected.contains(version.summary.session_id.as_str())) {
        let session_id = version.summary.session_id.clone();
        if version.latest {
            preview.kept.push(KeptVersion { session_id, reason: KeptReason::Latest });
        } else if version.pinned {
            preview.kept.push(KeptVersion { session_id, reason: KeptReason::Pinned });
        } else {
            preview.removable.push(version.clone());
        }
    }
    Ok(preview)
}

/// Hides the reviewed versions after checking that each is still a visible,
/// unpinned, historical version. Blobs stay on disk.
pub fn remove_versions(scope: &Scope<'_>, line_id: &str, removable: &[String]) -> Outcome<SaveLineDetail> {
    if removable.is_empty() {
        return Err(REVIEW_AGAIN.into());
    }
    let (history, derived) = find_line(scope, line_id).map_err(|_| REVIEW_AGAIN.to_owned())?;
    let still = removable
        .iter()
        .all(|id| derived.version(id).is_some_and(|version| !version.latest && !version.pinned));
    if !still {
        return Err(REVIEW_AGAIN.into());
    }
    let (gamer_id, key) = parse_line_id(line_id)?;
    let mut sessions = removable.to_vec();
    sessions.sort();
    sessions.dedup();
    write_edit(scope, gamer_id, &history.edits, Change::Remove { line: key.to_owned(), sessions, reason: None })?;
    line(scope, line_id)
}

// ----- Export -----

fn folded_path(path: &Path) -> Outcome<PathBuf> {
    let canonical = fs::canonicalize(path).map_err(|error| format!("{}: {}", path.display(), describe(error)))?;
    Ok(PathBuf::from(canonical.to_string_lossy().to_lowercase()))
}

/// Copies one verified blob to `target` through a staged file in its folder.
fn export_file(blob: &Path, sha256: &str, size: u64, folder: &Path, target: &Path) -> Outcome<()> {
    let mut source = native::open_regular(blob)?;
    let none = || Ok(());
    if hash_file(&mut source, &none)? != (sha256.to_owned(), size) {
        return Err("its stored copy is damaged".into());
    }
    source.seek(SeekFrom::Start(0)).map_err(describe)?;
    let mut staged = native::stage(&folder.join(format!(".romnomicon-export-{}.part", Uuid::new_v4())))?;
    let result = (|| {
        let mut buffer = vec![0u8; BUFFER];
        loop {
            let read = source.read(&mut buffer).map_err(describe)?;
            if read == 0 {
                break;
            }
            backup::fault("export-write")?;
            staged.write_all(&buffer[..read]).map_err(describe)?;
        }
        staged.sync_all().map_err(describe)?;
        if hash_file(&mut staged, &none)? != (sha256.to_owned(), size) {
            return Err("the copy did not verify".to_owned());
        }
        native::publish(&staged, target)
    })();
    if result.is_err() {
        let _ = native::delete_open_file(&staged);
    }
    result
}

/// Exports one version (and optionally its companions) to an existing folder
/// outside the library, named by each file's card basename. Refuses before
/// writing anything when a name is taken; never replaces a file.
pub fn export(
    scope: &Scope<'_>,
    line_id: &str,
    session_id: &str,
    include_companions: bool,
    destination: &Path,
) -> Outcome<SaveExportReport> {
    if !destination.is_absolute() {
        return Err("Choose an existing folder to export to.".into());
    }
    match fs::symlink_metadata(destination) {
        Ok(meta) if native::is_link(&meta) => return Err("Choose a real folder, not a link.".into()),
        Ok(meta) if meta.is_dir() => {}
        _ => return Err("Choose an existing folder to export to.".into()),
    }
    let (gamer_id, _) = parse_line_id(line_id)?;
    let folder = folded_path(destination)?;
    let library = folded_path(scope.library_root)?;
    if folder.starts_with(&library) {
        return Err("Choose a folder outside the managed library.".into());
    }
    let (_, derived) = find_line(scope, line_id)?;
    let version = derived.version(session_id).ok_or(NOT_A_VERSION)?;
    let mut files = vec![(base_name(&version.path).to_owned(), version.summary.sha256.clone(), version.summary.size)];
    if include_companions {
        files.extend(version.companions.iter().map(|c| (base_name(&c.path).to_owned(), c.sha256.clone(), c.size)));
    }
    let mut names = BTreeSet::new();
    for (name, sha, _) in &files {
        crate::relative(name).map_err(|_| format!("{name} cannot be exported with its card name."))?;
        if !names.insert(name.to_lowercase()) {
            return Err(format!("Two files of this version are named {name}. Export them without companions."));
        }
        if !valid_sha(sha) {
            return Err("This version's record is invalid.".into());
        }
    }
    let _guards = native::lock_path(destination)?;
    let taken = files
        .iter()
        .filter(|(name, _, _)| !matches!(fs::symlink_metadata(destination.join(name)), Err(e) if e.kind() == std::io::ErrorKind::NotFound))
        .map(|(name, _, _)| name.as_str())
        .collect::<Vec<_>>();
    if !taken.is_empty() {
        return Err(format!(
            "The folder already has {}. Choose another folder or move those files; nothing was exported.",
            taken.join(", ")
        ));
    }
    #[cfg(windows)]
    {
        let total = files.iter().map(|(_, _, size)| *size).sum::<u64>();
        if native::available_space(destination)? < total {
            return Err("The destination does not have enough free space. Nothing was exported.".into());
        }
    }
    let mut report = SaveExportReport { written: Vec::new(), bytes: 0 };
    for (name, sha, size) in &files {
        let relative = format!("{SAVES_DIR}/{gamer_id}/blobs/{sha}");
        let blob = scope.library_root.join(&relative);
        let target = destination.join(name);
        let outcome = match native::entry_under(scope.library_root, &relative) {
            Ok(Some(Found::File(_))) => export_file(&blob, sha, *size, destination, &target),
            Ok(_) => Err("its stored copy is missing".into()),
            Err(error) => Err(error),
        };
        if let Err(error) = outcome {
            let mut message = format!("{name} could not be exported ({error}).");
            if !report.written.is_empty() {
                message.push_str(&format!(" Already exported and kept: {}.", report.written.join(", ")));
            } else {
                message.push_str(" Nothing was exported.");
            }
            return Err(message);
        }
        report.written.push(target.display().to_string());
        report.bytes += size;
    }
    Ok(report)
}

#[cfg(test)]
mod tests;
