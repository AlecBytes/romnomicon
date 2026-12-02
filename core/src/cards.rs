//! Portable SD card metadata stored at `<card root>/.romnomicon/card.json`.
//!
//! The record gives a mounted card a stable identity (`cardId`) and owner-assigned
//! configuration that travels with the card regardless of drive letter or mount
//! location. Reads are bounded and strict; writes are staged inside the metadata
//! directory, verified, and published without truncating the previous record.
//! The legacy root-level `roms-curator.txt` file is intentionally ignored.

use crate::bios::Firmware;
use crate::native::{self, describe, Outcome};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

/// Reserved application metadata directory at the card root.
pub const DIRECTORY: &str = ".romnomicon";
/// Card metadata file inside [`DIRECTORY`].
pub const FILE: &str = "card.json";
/// Version written by this build. Version 1 records (without `firmwareVersion`)
/// are still read and are upgraded the next time they are saved.
pub const SCHEMA_VERSION: u32 = 2;
const MAX_RECORD: u64 = 64 * 1024;
const MAX_FIRMWARE_VERSION: usize = 40;
/// Properties required by every supported version; version 2 adds `firmwareVersion`.
const REQUIRED_FIELDS: [&str; 11] = [
    "schemaVersion",
    "cardId",
    "name",
    "device",
    "firmware",
    "slot",
    "role",
    "romRoot",
    "notes",
    "createdAt",
    "lastSyncedAt",
];
const NOT_A_FOLDER: &str =
    "The .romnomicon entry on this card is not a regular folder. Correct it outside ROMnomicon.";

/// Location of the card metadata file for a mounted card root.
pub fn card_path(root: &Path) -> PathBuf {
    root.join(DIRECTORY).join(FILE)
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CardSlot {
    Int,
    Ext,
    Sd1,
    Sd2,
    Single,
    Unknown,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CardRole {
    System,
    Games,
    SystemAndGames,
    Saves,
    Backup,
    Test,
    Unknown,
}

/// Physical handheld associated with a card. The ID is backend-generated.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardDevice {
    pub id: String,
    pub name: String,
    pub variant: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardRecord {
    pub schema_version: u32,
    pub card_id: String,
    pub name: String,
    pub device: Option<CardDevice>,
    pub firmware: Option<Firmware>,
    /// Owner-confirmed firmware version, such as `v4.3.1`. Version 2 only.
    #[serde(default)]
    pub firmware_version: Option<String>,
    pub slot: CardSlot,
    pub role: CardRole,
    pub rom_root: String,
    pub notes: String,
    pub created_at: String,
    pub last_synced_at: Option<String>,
}

impl CardRecord {
    /// A complete, valid record for a newly registered card.
    pub fn new(name: String) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            card_id: uuid::Uuid::new_v4().to_string(),
            name,
            device: None,
            firmware: None,
            firmware_version: None,
            slot: CardSlot::Unknown,
            role: CardRole::Unknown,
            rom_root: String::new(),
            notes: String::new(),
            created_at: now_utc(),
            last_synced_at: None,
        }
    }

    pub fn validate(&self) -> Outcome<()> {
        match (self.schema_version, &self.firmware_version) {
            (1, None) | (2, _) => {}
            (1, Some(_)) => return Err("Version 1 card files have no firmware version.".into()),
            _ => return Err("Unsupported ROMnomicon card file version.".into()),
        }
        if let Some(version) = &self.firmware_version {
            if version.is_empty()
                || version.chars().count() > MAX_FIRMWARE_VERSION
                || version.chars().any(char::is_control)
                || version.trim() != version
            {
                return Err(format!(
                    "The firmware version must be 1 to {MAX_FIRMWARE_VERSION} characters on one line."
                ));
            }
        }
        let id = uuid::Uuid::parse_str(&self.card_id).map_err(|_| "Invalid card ID.")?;
        if id.to_string() != self.card_id {
            return Err("Card ID must be a canonical lowercase UUID.".into());
        }
        validate_text("card name", &self.name, 120, false, false)?;
        if let Some(device) = &self.device {
            if device.id.is_empty() {
                return Err("Invalid device ID.".into());
            }
            validate_device_id(&device.id)?;
            validate_text("device name", &device.name, 120, false, false)?;
            validate_text("device variant", &device.variant, 80, true, false)?;
        }
        validate_text("notes", &self.notes, 1000, true, true)?;
        if !self.rom_root.is_empty() {
            let normalized = self.rom_root.replace('\\', "/");
            if normalized != self.rom_root || crate::relative(&self.rom_root).is_err() {
                return Err(
                    "ROM root must be a safe volume-relative path using / separators.".into(),
                );
            }
        }
        validate_timestamp("creation", &self.created_at)?;
        if let Some(synced) = &self.last_synced_at {
            validate_timestamp("last synchronization", synced)?;
            // The fixed-width UTC format orders correctly as text.
            if synced.as_str() < self.created_at.as_str() {
                return Err(
                    "The last synchronization time is earlier than the creation time.".into(),
                );
            }
        }
        Ok(())
    }

    pub fn normalize(&mut self) {
        self.name = self.name.trim().to_owned();
        if let Some(device) = &mut self.device {
            device.id = device.id.trim().to_owned();
            device.name = device.name.trim().to_owned();
            device.variant = device.variant.trim().to_owned();
        }
        self.rom_root = self.rom_root.trim().trim_matches('/').to_owned();
        self.firmware_version = self
            .firmware_version
            .as_deref()
            .map(str::trim)
            .filter(|version| !version.is_empty())
            .map(str::to_owned);
        self.notes = self
            .notes
            .replace(['\r', '\n'], " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
    }
}

fn validate_text(
    label: &str,
    value: &str,
    max: usize,
    empty: bool,
    allow_tab: bool,
) -> Outcome<()> {
    if (!empty && value.trim().is_empty())
        || value != value.trim()
        || value.chars().count() > max
        || value
            .chars()
            .any(|ch| ch.is_control() && !(allow_tab && ch == '\t'))
    {
        return Err(format!("Invalid {label}."));
    }
    Ok(())
}

fn validate_device_id(value: &str) -> Outcome<()> {
    if value.len() > 80
        || value != value.trim()
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
    {
        return Err("Invalid device ID.".into());
    }
    Ok(())
}

// ---- UTC timestamps (`YYYY-MM-DDTHH:MM:SSZ`) ----

/// Current UTC time in the card file's timestamp format.
pub fn now_utc() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default();
    format_utc(seconds)
}

fn format_utc(seconds: u64) -> String {
    let (year, month, day) = civil_from_days((seconds / 86_400) as i64);
    let rest = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub(crate) fn validate_timestamp(label: &str, value: &str) -> Outcome<()> {
    let error = || format!("Invalid {label} timestamp. Use UTC YYYY-MM-DDTHH:MM:SSZ.");
    let bytes = value.as_bytes();
    let separators = [
        (4, b'-'),
        (7, b'-'),
        (10, b'T'),
        (13, b':'),
        (16, b':'),
        (19, b'Z'),
    ];
    if bytes.len() != 20
        || separators.iter().any(|&(at, ch)| bytes[at] != ch)
        || bytes
            .iter()
            .enumerate()
            .any(|(at, ch)| !separators.iter().any(|&(s, _)| s == at) && !ch.is_ascii_digit())
    {
        return Err(error());
    }
    let number = |range: std::ops::Range<usize>| value[range].parse::<u32>().map_err(|_| error());
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if year < 1970 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return Err(error());
    }
    // Reject impossible dates such as February 30 by round-tripping the day.
    if civil_from_days(days_from_civil(i64::from(year), month, day))
        != (i64::from(year), month, day)
    {
        return Err(error());
    }
    Ok(())
}

// ---- Inspection ----

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum CardStatus {
    Missing,
    Valid,
    Invalid,
    Unsupported,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardFile {
    pub status: CardStatus,
    pub record: Option<CardRecord>,
    pub revision: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardSaveOutcome {
    pub file: CardFile,
    pub warning: Option<String>,
}

impl CardFile {
    fn missing() -> Self {
        Self {
            status: CardStatus::Missing,
            record: None,
            revision: None,
            error: None,
        }
    }

    fn invalid(error: String, revision: Option<String>) -> Self {
        Self {
            status: CardStatus::Invalid,
            record: None,
            revision,
            error: Some(error),
        }
    }
}

pub fn volume_recheck_warning(expected: &str, observed: Outcome<String>) -> Option<String> {
    match observed {
        Ok(identity) if identity == expected => None,
        Ok(_) => Some(
            "The card details were saved and verified, but Windows reported a different card identity afterward. The local card association was not updated.".into(),
        ),
        Err(error) => Some(format!(
            "The card details were saved and verified, but Windows could not recheck the card identity afterward: {error}"
        )),
    }
}

fn revision(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn decode(bytes: &[u8]) -> CardFile {
    let rev = Some(revision(bytes));
    let value: serde_json::Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(error) => {
            return CardFile::invalid(format!("Invalid ROMnomicon card file: {error}"), rev)
        }
    };
    let Some(object) = value.as_object() else {
        return CardFile::invalid(
            "Invalid ROMnomicon card file: expected a JSON object.".into(),
            rev,
        );
    };
    let version = object.get("schemaVersion").and_then(|value| value.as_u64());
    if !matches!(version, Some(1 | 2)) {
        return CardFile {
            status: CardStatus::Unsupported,
            record: None,
            revision: rev,
            error: Some("Unsupported ROMnomicon card file version.".into()),
        };
    }
    // Serde treats an absent Option as None; every property of the version is required.
    let required = REQUIRED_FIELDS
        .iter()
        .chain((version == Some(2)).then_some(&"firmwareVersion"));
    if let Some(missing) = required.into_iter().find(|field| !object.contains_key(**field)) {
        return CardFile::invalid(
            format!("Invalid ROMnomicon card file: missing field `{missing}`"),
            rev,
        );
    }
    match serde_json::from_slice::<CardRecord>(bytes).and_then(|record| {
        record
            .validate()
            .map_err(serde::de::Error::custom)
            .map(|_| record)
    }) {
        Ok(record) => CardFile {
            status: CardStatus::Valid,
            record: Some(record),
            revision: rev,
            error: None,
        },
        Err(error) => CardFile::invalid(format!("Invalid ROMnomicon card file: {error}"), rev),
    }
}

fn read_bytes(path: &Path) -> Outcome<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(describe(error)),
        Ok(_) => (),
    }
    let file = io::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_RECORD + 1)
        .read_to_end(&mut bytes)
        .map_err(describe)?;
    if bytes.len() as u64 > MAX_RECORD {
        return Err("The ROMnomicon card file is larger than 64 KiB.".into());
    }
    Ok(Some(bytes))
}

/// Whether the metadata directory exists as a real (non-link) folder.
fn directory_state(dir: &Path) -> Outcome<bool> {
    match fs::symlink_metadata(dir) {
        Ok(meta) if native::is_link(&meta) || !meta.is_dir() => Err(NOT_A_FOLDER.into()),
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(describe(error)),
    }
}

/// Reads and validates the card metadata without write access.
pub fn inspect(root: &Path) -> CardFile {
    let result = (|| {
        let _root = io::lock(root)?;
        let dir = root.join(DIRECTORY);
        if !directory_state(&dir)? {
            return Ok(None);
        }
        let _dir = io::lock_dir(&dir)?;
        read_bytes(&dir.join(FILE))
    })();
    match result {
        Ok(Some(bytes)) => decode(&bytes),
        Ok(None) => CardFile::missing(),
        Err(error) => CardFile::invalid(error, None),
    }
}

pub fn valid_card_file(root: &Path) -> bool {
    inspect(root).status == CardStatus::Valid
}

// ---- Writes ----

/// A requested change to the card metadata.
#[derive(Clone, Debug)]
pub enum CardChange {
    /// Register a new card (no file yet) or update owner-editable details.
    /// The card ID, creation time, and last synchronization time are kept.
    Details(CardRecord),
    /// Give the card a fresh identity, as a newly registered card.
    NewId,
    /// Record a successful synchronization at the current time.
    Synced,
}

fn next_record(change: CardChange, current: Option<&CardRecord>, now: &str) -> Outcome<CardRecord> {
    let mut next = match (change, current) {
        (CardChange::Details(mut proposed), Some(saved)) => {
            if proposed.card_id != saved.card_id {
                return Err(
                    "Card IDs cannot be edited. Use Assign new ID to resolve a clone or duplicate."
                        .into(),
                );
            }
            proposed.created_at.clone_from(&saved.created_at);
            proposed.last_synced_at.clone_from(&saved.last_synced_at);
            proposed
        }
        (CardChange::Details(mut proposed), None) => {
            proposed.card_id = uuid::Uuid::new_v4().to_string();
            proposed.created_at = now.to_owned();
            proposed.last_synced_at = None;
            proposed
        }
        (CardChange::NewId, Some(saved)) => CardRecord {
            card_id: uuid::Uuid::new_v4().to_string(),
            created_at: now.to_owned(),
            last_synced_at: None,
            ..saved.clone()
        },
        (CardChange::Synced, Some(saved)) => {
            let synced = if now < saved.created_at.as_str() {
                saved.created_at.clone()
            } else {
                now.to_owned()
            };
            CardRecord {
                last_synced_at: Some(synced),
                ..saved.clone()
            }
        }
        (CardChange::NewId | CardChange::Synced, None) => {
            return Err("This card has no valid ROMnomicon details.".into())
        }
    };
    next.schema_version = SCHEMA_VERSION;
    next.normalize();
    next.validate()?;
    Ok(next)
}

/// Applies `change` to `<root>/.romnomicon/card.json`, creating the directory and
/// file when registering. `expected_revision` must match the file the caller read
/// (`None` when no file existed). Invalid or unsupported files are never replaced.
///
/// The caller is responsible for revalidating the mounted volume identity; see
/// [`update_on_volume`].
pub fn update(
    root: &Path,
    change: CardChange,
    expected_revision: Option<&str>,
) -> Outcome<CardFile> {
    let root_guard = io::lock(root)?;
    let dir = root.join(DIRECTORY);
    let target = dir.join(FILE);
    let existed = directory_state(&dir)?;
    let mut dir_guard = if existed {
        Some(io::lock_dir(&dir)?)
    } else {
        None
    };
    let previous = if existed { read_bytes(&target)? } else { None };
    if previous.as_deref().map(revision).as_deref() != expected_revision {
        return Err("The card details changed. Refresh before saving.".into());
    }
    let current =
        match previous.as_deref().map(decode) {
            Some(file) if file.status != CardStatus::Valid => return Err(
                "Preserving the invalid or unsupported card file. Correct it outside ROMnomicon."
                    .into(),
            ),
            Some(file) => file.record,
            None => None,
        };
    let record = next_record(change, current.as_ref(), &now_utc())?;
    let mut bytes = serde_json::to_vec_pretty(&record).map_err(describe)?;
    bytes.push(b'\n');
    if bytes.len() as u64 > MAX_RECORD {
        return Err("The ROMnomicon card file is larger than 64 KiB.".into());
    }

    if !existed {
        fs::create_dir(&dir).map_err(describe)?;
        let locked = directory_state(&dir).and_then(|real| {
            if real {
                io::lock_dir(&dir)
            } else {
                Err(NOT_A_FOLDER.into())
            }
        });
        match locked {
            Ok(guard) => dir_guard = Some(guard),
            Err(error) => {
                let _ = fs::remove_dir(&dir);
                return Err(error);
            }
        }
    }

    let result = publish(&dir, &target, previous.as_deref(), &bytes);
    if result.is_err() && !existed {
        // Only remove the folder this save created, and only while it is empty.
        drop(dir_guard.take());
        let _ = fs::remove_dir(&dir);
    }
    result?;
    drop(dir_guard);
    drop(root_guard);

    let published = inspect(root);
    if published.status != CardStatus::Valid || published.record.as_ref() != Some(&record) {
        return Err(format!(
            "The card details were published, but could not be verified: {}",
            published
                .error
                .as_deref()
                .unwrap_or("the saved record does not match the proposed details.")
        ));
    }
    Ok(published)
}

fn publish(dir: &Path, target: &Path, previous: Option<&[u8]>, bytes: &[u8]) -> Outcome<()> {
    io::check_space(dir, bytes.len() as u64)?;
    let partial = dir.join(format!(".card-{}.romcurator-part", uuid::Uuid::new_v4()));
    let mut staged = io::stage(&partial)?;
    let result = (|| {
        staged.file.write_all(bytes).map_err(describe)?;
        staged.file.sync_all().map_err(describe)?;
        staged.file.seek(SeekFrom::Start(0)).map_err(describe)?;
        let mut verified = Vec::new();
        staged.file.read_to_end(&mut verified).map_err(describe)?;
        if verified != bytes || decode(&verified).status != CardStatus::Valid {
            return Err("Could not verify the staged card details.".into());
        }
        if let Some(old_bytes) = previous {
            let current = io::open_current(target)?;
            let mut current_bytes = Vec::new();
            (&current)
                .take(MAX_RECORD + 1)
                .read_to_end(&mut current_bytes)
                .map_err(describe)?;
            if current_bytes != old_bytes {
                return Err("The card details changed before publication.".into());
            }
            io::replace(&staged, target, current)
        } else {
            io::publish(&staged, target)
        }
    })();
    if result.is_err() {
        io::discard(&staged);
    }
    io::close(staged);
    result
}

/// Revalidates the mounted volume identity around [`update`].
pub fn update_on_volume(
    root: &Path,
    identity: &str,
    change: CardChange,
    expected_revision: Option<&str>,
) -> Outcome<CardSaveOutcome> {
    if native::mounted_drive(root)?.identity != identity {
        return Err("The selected SD card changed. Refresh the drive list.".into());
    }
    let file = update(root, change, expected_revision)?;
    let warning = volume_recheck_warning(
        identity,
        native::mounted_drive(root).map(|drive| drive.identity),
    );
    Ok(CardSaveOutcome { file, warning })
}

/// Platform file primitives. Windows uses the guarded native helpers (no delete
/// sharing, reparse-point checks, handle-based no-replace rename); other
/// platforms use the closest standard-library equivalents.
mod io {
    use super::*;

    pub struct Staged {
        pub file: File,
        #[cfg_attr(windows, allow(dead_code))]
        pub path: PathBuf,
    }

    #[cfg(windows)]
    pub fn lock(root: &Path) -> Outcome<Vec<File>> {
        native::lock_path(root)
    }
    #[cfg(windows)]
    pub fn lock_dir(dir: &Path) -> Outcome<File> {
        native::lock_dir(dir)
    }
    #[cfg(windows)]
    pub fn open(path: &Path) -> Outcome<File> {
        native::open_regular(path)
    }
    #[cfg(windows)]
    pub fn open_current(path: &Path) -> Outcome<File> {
        native::open_replaceable(path)
    }
    #[cfg(windows)]
    pub fn check_space(dir: &Path, bytes: u64) -> Outcome<()> {
        native::check_space(dir, bytes, bytes)
    }
    #[cfg(windows)]
    pub fn stage(path: &Path) -> Outcome<Staged> {
        Ok(Staged {
            file: native::stage(path)?,
            path: path.to_owned(),
        })
    }
    #[cfg(windows)]
    pub fn publish(staged: &Staged, target: &Path) -> Outcome<()> {
        native::publish(&staged.file, target)
    }
    /// Replaces `target`, handing over the caller's handle to the old file so
    /// the FAT32/exFAT fallback can close it first.
    #[cfg(windows)]
    pub fn replace(staged: &Staged, target: &Path, current: File) -> Outcome<()> {
        native::publish_replacement_holding(&staged.file, target, Some(current))
    }
    #[cfg(windows)]
    pub fn discard(staged: &Staged) {
        let _ = native::delete_open_file(&staged.file);
    }
    #[cfg(windows)]
    pub fn close(staged: Staged) {
        drop(staged);
    }

    #[cfg(not(windows))]
    fn real_dir(path: &Path) -> Outcome<File> {
        let meta = fs::symlink_metadata(path).map_err(describe)?;
        if native::is_link(&meta) || !meta.is_dir() {
            return Err(format!("Choose a real directory: {}.", path.display()));
        }
        File::open(path).map_err(describe)
    }
    #[cfg(not(windows))]
    pub fn lock(root: &Path) -> Outcome<Vec<File>> {
        Ok(vec![real_dir(root)?])
    }
    #[cfg(not(windows))]
    pub fn lock_dir(dir: &Path) -> Outcome<File> {
        real_dir(dir)
    }
    #[cfg(not(windows))]
    pub fn open(path: &Path) -> Outcome<File> {
        let meta = fs::symlink_metadata(path).map_err(describe)?;
        if native::is_link(&meta) || !meta.is_file() {
            return Err("File is not a regular file.".into());
        }
        File::open(path).map_err(describe)
    }
    #[cfg(not(windows))]
    pub fn open_current(path: &Path) -> Outcome<File> {
        open(path)
    }
    #[cfg(not(windows))]
    pub fn check_space(_: &Path, _: u64) -> Outcome<()> {
        Ok(())
    }
    #[cfg(not(windows))]
    pub fn stage(path: &Path) -> Outcome<Staged> {
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(describe)?;
        Ok(Staged {
            file,
            path: path.to_owned(),
        })
    }
    #[cfg(not(windows))]
    pub fn publish(staged: &Staged, target: &Path) -> Outcome<()> {
        // A hard link fails if the target appeared, so nothing is replaced.
        fs::hard_link(&staged.path, target).map_err(describe)?;
        fs::remove_file(&staged.path).map_err(describe)
    }
    #[cfg(not(windows))]
    pub fn replace(staged: &Staged, target: &Path, current: File) -> Outcome<()> {
        drop(current);
        fs::rename(&staged.path, target).map_err(describe)
    }
    #[cfg(not(windows))]
    pub fn discard(staged: &Staged) {
        let _ = fs::remove_file(&staged.path);
    }
    #[cfg(not(windows))]
    pub fn close(staged: Staged) {
        drop(staged);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CREATED: &str = "2026-11-30T18:04:05Z";

    fn record() -> CardRecord {
        CardRecord {
            schema_version: SCHEMA_VERSION,
            card_id: "cc321f17-b8d6-4815-abd6-6f767c35ec83".into(),
            name: "RG280V Silver INT".into(),
            device: Some(CardDevice {
                id: "f2895748-0d18-4a52-a723-1e63cfe2a504".into(),
                name: "Anbernic RG280V".into(),
                variant: "Silver".into(),
            }),
            firmware: Some(Firmware::Minui),
            firmware_version: Some("MinUI-20250126-0".into()),
            slot: CardSlot::Int,
            role: CardRole::SystemAndGames,
            rom_root: "ROMS".into(),
            notes: "Primary card.".into(),
            created_at: CREATED.into(),
            last_synced_at: None,
        }
    }

    fn status(json: &serde_json::Value) -> CardStatus {
        decode(&serde_json::to_vec(json).unwrap()).status
    }

    #[test]
    fn current_version_round_trips_with_documented_shape() {
        let value = record();
        let bytes = serde_json::to_vec_pretty(&value).unwrap();
        let parsed = decode(&bytes);
        assert_eq!(parsed.status, CardStatus::Valid);
        assert_eq!(parsed.record, Some(value));
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["firmware"], "minui");
        assert_eq!(json["device"]["name"], "Anbernic RG280V");
        assert!(json["lastSyncedAt"].is_null());
        assert_eq!(json["schemaVersion"], 2);
        assert_eq!(json["firmwareVersion"], "MinUI-20250126-0");
        assert_eq!(json.as_object().unwrap().len(), REQUIRED_FIELDS.len() + 1);
    }

    #[test]
    fn version_one_records_still_read_and_upgrade_on_save() {
        let mut json = serde_json::to_value(record()).unwrap();
        json["schemaVersion"] = 1.into();
        json.as_object_mut().unwrap().remove("firmwareVersion");
        let parsed = decode(&serde_json::to_vec(&json).unwrap());
        assert_eq!(parsed.status, CardStatus::Valid, "{:?}", parsed.error);
        let saved = parsed.record.unwrap();
        assert_eq!((saved.schema_version, saved.firmware_version.as_deref()), (1, None));
        // A version 1 file must not carry the version 2 property.
        json["firmwareVersion"] = "v1".into();
        assert_eq!(status(&json), CardStatus::Invalid);
        let mut edit = saved.clone();
        edit.firmware_version = Some(" v4.3.1 ".into());
        let next = next_record(CardChange::Details(edit), Some(&saved), "2026-12-01T00:00:00Z").unwrap();
        assert_eq!(next.schema_version, SCHEMA_VERSION);
        assert_eq!(next.firmware_version.as_deref(), Some("v4.3.1"));
        assert_eq!(next.card_id, saved.card_id);
        assert_eq!(next.created_at, saved.created_at);
        let unchanged = next_record(CardChange::Synced, Some(&saved), "2026-12-01T00:00:00Z").unwrap();
        assert_eq!((unchanged.schema_version, unchanged.firmware_version), (SCHEMA_VERSION, None));
    }

    #[test]
    fn firmware_versions_are_short_single_lines() {
        let mut value = record();
        for bad in ["", " v1", "v1\nv2", &"9".repeat(41)] {
            value.firmware_version = Some(bad.into());
            assert!(value.validate().is_err(), "accepted {bad:?}");
        }
        value.firmware_version = Some("v4.4.0-beta-20260120".into());
        assert!(value.validate().is_ok());
        let mut json = serde_json::to_value(record()).unwrap();
        json.as_object_mut().unwrap().remove("firmwareVersion");
        assert_eq!(status(&json), CardStatus::Invalid, "version 2 requires the property");
    }

    #[test]
    fn nullable_fields_are_accepted_but_must_be_present() {
        let mut value = record();
        value.device = None;
        value.firmware = None;
        assert_eq!(
            status(&serde_json::to_value(&value).unwrap()),
            CardStatus::Valid
        );
        for field in ["device", "firmware", "lastSyncedAt", "name"] {
            let mut json = serde_json::to_value(record()).unwrap();
            json.as_object_mut().unwrap().remove(field);
            assert_eq!(
                status(&json),
                CardStatus::Invalid,
                "accepted missing {field}"
            );
        }
    }

    #[test]
    fn rejects_unknown_duplicate_and_malformed_values() {
        let mut json = serde_json::to_value(record()).unwrap();
        json["extra"] = true.into();
        assert_eq!(status(&json), CardStatus::Invalid);
        let mut json = serde_json::to_value(record()).unwrap();
        json["device"]["serial"] = "x".into();
        assert_eq!(status(&json), CardStatus::Invalid);
        let duplicate = br#"{"schemaVersion":1,"cardId":"cc321f17-b8d6-4815-abd6-6f767c35ec83","cardId":"cc321f17-b8d6-4815-abd6-6f767c35ec83","name":"Card","device":null,"firmware":null,"slot":"unknown","role":"unknown","romRoot":"","notes":"","createdAt":"2026-11-30T18:04:05Z","lastSyncedAt":null}"#;
        assert_eq!(decode(duplicate).status, CardStatus::Invalid);
        assert_eq!(decode(b"not json").status, CardStatus::Invalid);
        assert_eq!(decode(b"[1]").status, CardStatus::Invalid);
        for (field, bad) in [
            ("firmware", "OpenDingux"),
            ("slot", "side"),
            ("role", "archive"),
        ] {
            let mut json = serde_json::to_value(record()).unwrap();
            json[field] = bad.into();
            assert_eq!(status(&json), CardStatus::Invalid, "accepted {field} {bad}");
        }
    }

    #[test]
    fn higher_and_missing_versions_are_unsupported() {
        let mut json = serde_json::to_value(record()).unwrap();
        json["schemaVersion"] = 3.into();
        assert_eq!(status(&json), CardStatus::Unsupported);
        json.as_object_mut().unwrap().remove("schemaVersion");
        assert_eq!(status(&json), CardStatus::Unsupported);
    }

    #[test]
    fn validates_text_device_and_relative_roots() {
        let mut value = record();
        value.name = "Miyoo Mini – Pokémon".into();
        value.notes = "Owner’s primary card".into();
        value.rom_root = "Emus/roms".into();
        assert!(value.validate().is_ok());
        for path in [
            "C:/ROMS",
            "/ROMS",
            "ROMS\\GBA",
            "ROMS/../GBA",
            "ROMS//GBA",
            "ROMS:stream",
        ] {
            value.rom_root = path.into();
            assert!(value.validate().is_err(), "accepted unsafe root {path}");
        }
        value.rom_root.clear();
        value.notes = "line one\nline two".into();
        assert!(value.validate().is_err());
        let mut value = record();
        value.name = "x".repeat(121);
        assert!(value.validate().is_err());
        let mut value = record();
        value.device.as_mut().unwrap().id.clear();
        assert!(value.validate().is_err());
        let mut value = record();
        value.device.as_mut().unwrap().name.clear();
        assert!(value.validate().is_err());
        let mut value = record();
        value.card_id = value.card_id.to_uppercase();
        assert!(value.validate().is_err());
    }

    #[test]
    fn timestamps_are_strict_utc_and_ordered() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(format_utc(1_796_061_845), "2026-11-30T18:04:05Z");
        assert!(validate_timestamp("t", &now_utc()).is_ok());
        assert!(validate_timestamp("t", "2028-02-29T23:59:59Z").is_ok());
        for bad in [
            "2026-02-29T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-11-30T24:00:00Z",
            "2026-11-30 18:04:05Z",
            "2026-11-30T18:04:05+00:00",
            "2026-11-30T18:04:05.123Z",
            "1969-12-31T23:59:59Z",
            "２026-11-30T18:04:05Z",
        ] {
            assert!(validate_timestamp("t", bad).is_err(), "accepted {bad}");
        }
        let mut value = record();
        value.last_synced_at = Some("2026-11-30T18:04:04Z".into());
        assert!(value.validate().is_err());
        value.last_synced_at = Some(CREATED.into());
        assert!(value.validate().is_ok());
    }

    #[test]
    fn changes_preserve_identity_and_creation_time() {
        let mut saved = record();
        saved.last_synced_at = Some("2026-12-01T00:00:00Z".into());
        let later = "2026-12-02T00:00:00Z";

        let mut proposed = saved.clone();
        proposed.name = "  Renamed  ".into();
        proposed.created_at = "2030-01-01T00:00:00Z".into();
        proposed.last_synced_at = None;
        let next = next_record(CardChange::Details(proposed), Some(&saved), later).unwrap();
        assert_eq!(next.name, "Renamed");
        assert_eq!(next.card_id, saved.card_id);
        assert_eq!(next.created_at, saved.created_at);
        assert_eq!(next.last_synced_at, saved.last_synced_at);

        let mut forged = saved.clone();
        forged.card_id = uuid::Uuid::new_v4().to_string();
        assert!(next_record(CardChange::Details(forged), Some(&saved), later).is_err());

        let fresh = next_record(CardChange::Details(record()), None, later).unwrap();
        assert_ne!(fresh.card_id, record().card_id);
        assert_eq!(fresh.created_at, later);
        assert_eq!(fresh.last_synced_at, None);

        let synced = next_record(CardChange::Synced, Some(&saved), later).unwrap();
        assert_eq!(synced.last_synced_at.as_deref(), Some(later));
        assert_eq!(synced.created_at, saved.created_at);
        let skewed = next_record(CardChange::Synced, Some(&saved), "2020-01-01T00:00:00Z").unwrap();
        assert_eq!(skewed.last_synced_at.as_deref(), Some(CREATED));

        let renewed = next_record(CardChange::NewId, Some(&saved), later).unwrap();
        assert_ne!(renewed.card_id, saved.card_id);
        assert_eq!(
            (renewed.name.as_str(), renewed.created_at.as_str()),
            (saved.name.as_str(), later)
        );
        assert_eq!(renewed.last_synced_at, None);

        assert!(next_record(CardChange::Synced, None, later).is_err());
        assert!(next_record(CardChange::NewId, None, later).is_err());
    }

    #[test]
    fn reports_post_publish_volume_recheck_failures_as_warnings() {
        assert_eq!(
            volume_recheck_warning("volume-a", Ok("volume-a".into())),
            None
        );
        assert!(volume_recheck_warning("volume-a", Ok("volume-b".into()))
            .unwrap()
            .contains("different card identity"));
        assert!(
            volume_recheck_warning("volume-a", Err("The parameter is incorrect.".into()))
                .unwrap()
                .contains("The parameter is incorrect.")
        );
    }

    // ---- Synthetic fixture writes (never a real card) ----

    fn fixture() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn parts(root: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(root.join(DIRECTORY))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn registering_creates_directory_and_file() {
        let card = fixture();
        assert_eq!(inspect(card.path()).status, CardStatus::Missing);
        let file = update(card.path(), CardChange::Details(record()), None).unwrap();
        assert_eq!(file.status, CardStatus::Valid);
        let saved = file.record.unwrap();
        assert_ne!(saved.card_id, record().card_id);
        assert!(validate_timestamp("t", &saved.created_at).is_ok());
        assert_eq!(saved.last_synced_at, None);
        assert!(card_path(card.path()).is_file());
        assert_eq!(parts(card.path()), [FILE]);
        let bytes = fs::read(card_path(card.path())).unwrap();
        assert!(bytes.ends_with(b"}\n"));
        assert_eq!(file.revision, Some(revision(&bytes)));
    }

    #[test]
    fn updates_and_sync_preserve_identity_and_reject_stale_revisions() {
        let card = fixture();
        let first = update(card.path(), CardChange::Details(record()), None).unwrap();
        let saved = first.record.clone().unwrap();

        let mut edit = saved.clone();
        edit.name = "Renamed".into();
        edit.firmware = Some(Firmware::Onion);
        let second = update(
            card.path(),
            CardChange::Details(edit),
            first.revision.as_deref(),
        )
        .unwrap();
        let edited = second.record.clone().unwrap();
        assert_eq!(
            (edited.card_id.as_str(), edited.created_at.as_str()),
            (saved.card_id.as_str(), saved.created_at.as_str())
        );
        assert_eq!(edited.firmware, Some(Firmware::Onion));

        let before = fs::read(card_path(card.path())).unwrap();
        assert!(update(card.path(), CardChange::Synced, first.revision.as_deref()).is_err());
        assert!(update(card.path(), CardChange::Details(record()), None).is_err());
        assert_eq!(fs::read(card_path(card.path())).unwrap(), before);

        let synced = update(card.path(), CardChange::Synced, second.revision.as_deref()).unwrap();
        let synced = synced.record.unwrap();
        assert!(synced.last_synced_at.is_some());
        assert_eq!(synced.name, "Renamed");
        assert_eq!(synced.card_id, saved.card_id);
        assert_eq!(parts(card.path()), [FILE]);
    }

    #[test]
    fn invalid_and_unsupported_files_are_preserved() {
        let card = fixture();
        fs::create_dir(card.path().join(DIRECTORY)).unwrap();
        for bytes in [&b"{ broken"[..], br#"{"schemaVersion":3,"future":true}"#] {
            fs::write(card_path(card.path()), bytes).unwrap();
            let file = inspect(card.path());
            assert_ne!(file.status, CardStatus::Valid);
            assert!(update(
                card.path(),
                CardChange::Details(record()),
                file.revision.as_deref()
            )
            .is_err());
            assert_eq!(fs::read(card_path(card.path())).unwrap(), bytes);
        }
        fs::write(card_path(card.path()), vec![b' '; MAX_RECORD as usize + 1]).unwrap();
        assert_eq!(inspect(card.path()).status, CardStatus::Invalid);
    }

    #[test]
    fn metadata_entry_that_is_a_file_is_rejected_and_kept() {
        let card = fixture();
        fs::write(card.path().join(DIRECTORY), b"not a folder").unwrap();
        let file = inspect(card.path());
        assert_eq!(file.status, CardStatus::Invalid);
        assert!(update(card.path(), CardChange::Details(record()), None).is_err());
        assert_eq!(
            fs::read(card.path().join(DIRECTORY)).unwrap(),
            b"not a folder"
        );
    }

    #[test]
    fn failed_registration_does_not_leave_an_empty_directory() {
        let card = fixture();
        let mut bad = record();
        bad.name = "   ".into();
        assert!(update(card.path(), CardChange::Details(bad), None).is_err());
        assert!(!card.path().join(DIRECTORY).exists());
    }

    #[test]
    fn legacy_root_file_is_ignored() {
        let card = fixture();
        let legacy = br#"{"format":"roms-curator-card","schemaVersion":1,"cardId":"cc321f17-b8d6-4815-abd6-6f767c35ec83","cardName":"Old","deviceId":"","deviceName":"","deviceVariant":"","slot":"unknown","role":"unknown","firmware":"","romRoot":"","notes":""}"#;
        fs::write(card.path().join("roms-curator.txt"), legacy).unwrap();
        assert_eq!(inspect(card.path()).status, CardStatus::Missing);
        update(card.path(), CardChange::Details(record()), None).unwrap();
        assert_eq!(
            fs::read(card.path().join("roms-curator.txt")).unwrap(),
            legacy
        );
    }
}
