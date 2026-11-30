use crate::native::{self, describe, Outcome};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};

pub const MARKER: &str = "roms-curator.txt";
const FORMAT: &str = "roms-curator-card";
const MAX_RECORD: u64 = 64 * 1024;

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

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CardRecord {
    pub format: String,
    pub schema_version: u32,
    pub card_id: String,
    pub card_name: String,
    pub device_id: String,
    pub device_name: String,
    pub device_variant: String,
    pub slot: CardSlot,
    pub role: CardRole,
    pub firmware: String,
    pub rom_root: String,
    pub notes: String,
}

impl CardRecord {
    pub fn new(card_name: String) -> Self {
        Self {
            format: FORMAT.into(),
            schema_version: 1,
            card_id: uuid::Uuid::new_v4().to_string(),
            card_name,
            device_id: String::new(),
            device_name: String::new(),
            device_variant: String::new(),
            slot: CardSlot::Unknown,
            role: CardRole::Unknown,
            firmware: String::new(),
            rom_root: String::new(),
            notes: String::new(),
        }
    }

    pub fn validate(&self) -> Outcome<()> {
        if self.format != FORMAT || self.schema_version != 1 {
            return Err("Unsupported ROMnomicon card file version.".into());
        }
        let id = uuid::Uuid::parse_str(&self.card_id).map_err(|_| "Invalid card ID.")?;
        if id.to_string() != self.card_id {
            return Err("Card ID must be a canonical lowercase UUID.".into());
        }
        validate_text("card name", &self.card_name, 120, false, false)?;
        validate_device_id(&self.device_id)?;
        validate_text("device name", &self.device_name, 120, true, false)?;
        validate_text("device variant", &self.device_variant, 80, true, false)?;
        validate_text("firmware", &self.firmware, 120, true, false)?;
        validate_text("notes", &self.notes, 1000, true, true)?;
        if !self.rom_root.is_empty() {
            let normalized = self.rom_root.replace('\\', "/");
            if normalized != self.rom_root || crate::relative(&self.rom_root).is_err() {
                return Err(
                    "ROM root must be a safe volume-relative path using / separators.".into(),
                );
            }
        }
        Ok(())
    }

    pub fn normalize(&mut self) {
        self.card_name = self.card_name.trim().to_owned();
        self.device_id = self.device_id.trim().to_owned();
        self.device_name = self.device_name.trim().to_owned();
        self.device_variant = self.device_variant.trim().to_owned();
        self.firmware = self.firmware.trim().to_owned();
        self.rom_root = self.rom_root.trim().trim_matches('/').to_owned();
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
}

fn volume_recheck_warning(expected: &str, observed: Outcome<String>) -> Option<String> {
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
    let value: serde_json::Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(error) => {
            return CardFile {
                status: CardStatus::Invalid,
                record: None,
                revision: Some(revision(bytes)),
                error: Some(format!("Invalid ROMnomicon card file: {error}")),
            }
        }
    };
    if value.get("schemaVersion").and_then(|value| value.as_u64()) != Some(1) {
        return CardFile {
            status: CardStatus::Unsupported,
            record: None,
            revision: Some(revision(bytes)),
            error: Some("Unsupported ROMnomicon card file version.".into()),
        };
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
            revision: Some(revision(bytes)),
            error: None,
        },
        Err(error) => CardFile {
            status: CardStatus::Invalid,
            record: None,
            revision: Some(revision(bytes)),
            error: Some(format!("Invalid ROMnomicon card file: {error}")),
        },
    }
}

fn read_bytes(path: &Path) -> Outcome<Option<Vec<u8>>> {
    let file = match native::open_regular(path) {
        Ok(file) => file,
        Err(_error) if !path.exists() => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(MAX_RECORD + 1)
        .read_to_end(&mut bytes)
        .map_err(describe)?;
    if bytes.len() as u64 > MAX_RECORD {
        return Err("The ROMnomicon card file is larger than 64 KiB.".into());
    }
    Ok(Some(bytes))
}

pub fn inspect(root: &Path) -> CardFile {
    let result = (|| {
        let _root = native::lock_path(root)?;
        read_bytes(&root.join(MARKER))
    })();
    match result {
        Ok(Some(bytes)) => decode(&bytes),
        Ok(None) => CardFile::missing(),
        Err(error) => CardFile {
            status: CardStatus::Invalid,
            record: None,
            revision: None,
            error: Some(error),
        },
    }
}

pub fn valid_marker(root: &Path) -> bool {
    inspect(root).status == CardStatus::Valid
}

#[cfg(windows)]
pub fn save(
    root: &Path,
    identity: &str,
    mut record: CardRecord,
    expected_revision: Option<&str>,
) -> Outcome<CardSaveOutcome> {
    record.normalize();
    record.validate()?;
    if native::mounted_drive(root)?.identity != identity {
        return Err("The selected SD card changed. Refresh the drive list.".into());
    }
    let _root = native::lock_path(root)?;
    let target = root.join(MARKER);
    let previous = read_bytes(&target)?;
    let actual_revision = previous.as_deref().map(revision);
    if actual_revision.as_deref() != expected_revision {
        return Err("The card details changed. Refresh before saving.".into());
    }
    if let Some(bytes) = previous.as_deref() {
        if decode(bytes).status != CardStatus::Valid {
            return Err(
                "Preserving the invalid or unsupported card file. Correct it outside ROMnomicon."
                    .into(),
            );
        }
    }
    let mut bytes = serde_json::to_vec_pretty(&record).map_err(describe)?;
    bytes.push(b'\n');
    if bytes.len() as u64 > MAX_RECORD {
        return Err("The ROMnomicon card file is larger than 64 KiB.".into());
    }
    native::check_space(root, bytes.len() as u64, bytes.len() as u64)?;
    let partial = root.join(format!(
        ".roms-curator-{}.romcurator-part",
        uuid::Uuid::new_v4()
    ));
    let mut staged = native::stage(&partial)?;
    let result = (|| {
        staged.write_all(&bytes).map_err(describe)?;
        staged.sync_all().map_err(describe)?;
        staged.seek(SeekFrom::Start(0)).map_err(describe)?;
        let mut verified = Vec::new();
        staged.read_to_end(&mut verified).map_err(describe)?;
        if verified != bytes || decode(&verified).status != CardStatus::Valid {
            return Err("Could not verify the staged card details.".into());
        }
        if let Some(old_bytes) = previous.as_deref() {
            let current = native::open_replaceable(&target)?;
            let mut current_bytes = Vec::new();
            (&current)
                .take(MAX_RECORD + 1)
                .read_to_end(&mut current_bytes)
                .map_err(describe)?;
            if current_bytes != old_bytes {
                return Err("The card details changed before publication.".into());
            }
            native::publish_replacement(&staged, &target)
        } else {
            native::publish(&staged, &target)
        }
    })();
    if result.is_err() {
        let _ = native::delete_open_file(&staged);
    }
    result?;
    drop(staged);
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
    let warning = volume_recheck_warning(
        identity,
        native::mounted_drive(root).map(|drive| drive.identity),
    );
    Ok(CardSaveOutcome {
        file: published,
        warning,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> CardRecord {
        CardRecord {
            format: FORMAT.into(),
            schema_version: 1,
            card_id: "cc321f17-b8d6-4815-abd6-6f767c35ec83".into(),
            card_name: "RG280V Silver INT".into(),
            device_id: "Anbernic_RG280V_silver".into(),
            device_name: "Anbernic RG280V".into(),
            device_variant: "Silver".into(),
            slot: CardSlot::Int,
            role: CardRole::SystemAndGames,
            firmware: "OpenDingux".into(),
            rom_root: "ROMS".into(),
            notes: "Primary card.".into(),
        }
    }

    #[test]
    fn version_one_round_trips() {
        let value = record();
        let bytes = serde_json::to_vec_pretty(&value).unwrap();
        let parsed = decode(&bytes);
        assert_eq!(parsed.status, CardStatus::Valid);
        assert_eq!(parsed.record, Some(value));
    }

    #[test]
    fn rejects_unknown_duplicate_and_unsafe_values() {
        let mut value = serde_json::to_value(record()).unwrap();
        value["extra"] = true.into();
        assert_eq!(
            decode(&serde_json::to_vec(&value).unwrap()).status,
            CardStatus::Invalid
        );
        let duplicate = br#"{"format":"roms-curator-card","schemaVersion":1,"schemaVersion":1,"cardId":"cc321f17-b8d6-4815-abd6-6f767c35ec83","cardName":"Card","deviceId":"","deviceName":"","deviceVariant":"","slot":"unknown","role":"unknown","firmware":"","romRoot":"","notes":""}"#;
        assert_eq!(decode(duplicate).status, CardStatus::Invalid);
        let mut unsafe_path = record();
        unsafe_path.rom_root = "../ROMS".into();
        assert!(unsafe_path.validate().is_err());
    }

    #[test]
    fn higher_versions_are_preserved_as_unsupported() {
        let mut value = serde_json::to_value(record()).unwrap();
        value["schemaVersion"] = 2.into();
        assert_eq!(
            decode(&serde_json::to_vec(&value).unwrap()).status,
            CardStatus::Unsupported
        );
    }

    #[test]
    fn validates_owner_text_enums_and_relative_roots() {
        let mut value = record();
        value.card_name = "Miyoo Mini – Pokémon".into();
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

        let mut json = serde_json::to_value(record()).unwrap();
        json["slot"] = "side".into();
        assert_eq!(
            decode(&serde_json::to_vec(&json).unwrap()).status,
            CardStatus::Invalid
        );
        json = serde_json::to_value(record()).unwrap();
        json["role"] = "archive".into();
        assert_eq!(
            decode(&serde_json::to_vec(&json).unwrap()).status,
            CardStatus::Invalid
        );
    }

    #[test]
    fn rejects_wrong_format_missing_fields_and_noncanonical_ids() {
        let mut json = serde_json::to_value(record()).unwrap();
        json["format"] = "something-else".into();
        assert_eq!(
            decode(&serde_json::to_vec(&json).unwrap()).status,
            CardStatus::Invalid
        );
        let mut json = serde_json::to_value(record()).unwrap();
        json.as_object_mut().unwrap().remove("cardName");
        assert_eq!(
            decode(&serde_json::to_vec(&json).unwrap()).status,
            CardStatus::Invalid
        );
        let mut value = record();
        value.card_id = value.card_id.to_uppercase();
        assert!(value.validate().is_err());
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
}
