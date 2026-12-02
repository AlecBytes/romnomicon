//! Gamer profiles kept in the managed library's portable Saves catalog.
//!
//! The catalog is `Saves/catalog.json` at the library root, beside `Roms` and
//! `.romnomicon`. It is separate from the SQLite ROM index, so rebuilding the
//! index or losing app data never touches gamer identity. The catalog records
//! the library that owns it; a catalog owned by another library is never used
//! until the owner reviews and confirms a reattachment.
//!
//! Callers hold the library's cross-process writer lock for every write.
use crate::native::{self, describe, Outcome};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};
use uuid::Uuid;

/// Folder at the library root that holds the catalog (and, later, save history).
pub const SAVES_DIR: &str = "Saves";
pub const CATALOG_FILE: &str = "catalog.json";
pub const CATALOG_FORMAT: &str = "ROMnomicon-Saves";
/// Current catalog schema version. Older versions are migrated on read.
pub const CATALOG_VERSION: u32 = 1;
const MAX_CATALOG_BYTES: u64 = 1 << 20;
pub const MAX_GAMERS: usize = 200;
pub const MAX_NAME_CHARS: usize = 40;
pub const MAX_AVATAR_CHARS: usize = 8;

/// One local person whose saves are kept apart from everyone else's. There are
/// no accounts or passwords. The UUID is stable across renames and archiving.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Gamer {
    pub id: String,
    pub name: String,
    /// `#rrggbb`, lower case.
    #[serde(default)]
    pub color: Option<String>,
    /// A short emoji or initials shown instead of a picture.
    #[serde(default)]
    pub avatar: Option<String>,
    /// Archived gamers keep their identity and history but cannot be assigned.
    #[serde(default)]
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default)]
    pub archived_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Catalog {
    pub format: String,
    pub version: u32,
    /// The managed library that owns this Saves store.
    pub library_id: String,
    /// Earlier owners, recorded by each reviewed reattachment.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previous_library_ids: Vec<String>,
    pub gamers: Vec<Gamer>,
}

/// Editable gamer fields supplied by the owner.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GamerDraft {
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub avatar: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StoreState {
    /// No catalog yet; the first gamer creates it.
    Missing,
    /// A valid catalog owned by the active library.
    Ready,
    /// A valid catalog owned by a different library; needs a reviewed reattachment.
    ForeignLibrary,
    /// A `Saves` folder ROMnomicon did not create. It is never adopted.
    Unrecognized,
    /// An unreadable catalog. It is preserved.
    Invalid,
    /// A catalog written by a newer ROMnomicon. It is preserved.
    Unsupported,
}

/// What the Settings page shows. Gamers are listed only when the store is ready.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StoreStatus {
    pub state: StoreState,
    pub gamers: Vec<Gamer>,
    /// The owning library ID of a foreign catalog.
    pub owner: Option<String>,
    pub error: Option<String>,
}

/// Read-only review of a foreign catalog before it is reattached.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReattachPreview {
    pub owner: String,
    pub gamers: usize,
    pub archived: usize,
    /// Binds the confirmation to exactly this catalog and library.
    pub token: String,
}

enum Found {
    Missing,
    Unrecognized,
    Catalog(Catalog, Vec<u8>),
    Unsupported(u64),
    Invalid(String),
}

fn now() -> String {
    crate::cards::now_utc()
}

/// Checks a gamer name and returns it trimmed.
pub fn validate_name(name: &str) -> Outcome<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Enter a gamer name.".into());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("Gamer names can have at most {MAX_NAME_CHARS} characters."));
    }
    if name.chars().any(char::is_control) {
        return Err("Gamer names cannot contain control characters.".into());
    }
    Ok(name.to_owned())
}

/// Accepts an empty value (no color) or `#rrggbb`, returned in lower case.
pub fn validate_color(color: Option<&str>) -> Outcome<Option<String>> {
    let Some(color) = color.map(str::trim).filter(|c| !c.is_empty()) else {
        return Ok(None);
    };
    let hex = color.strip_prefix('#').unwrap_or("");
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Choose a color as #RRGGBB.".into());
    }
    Ok(Some(color.to_ascii_lowercase()))
}

/// Accepts an empty value (no avatar) or a short emoji or initials.
pub fn validate_avatar(avatar: Option<&str>) -> Outcome<Option<String>> {
    let Some(avatar) = avatar.map(str::trim).filter(|a| !a.is_empty()) else {
        return Ok(None);
    };
    if avatar.chars().count() > MAX_AVATAR_CHARS || avatar.chars().any(char::is_control) {
        return Err(format!("Use an emoji or up to {MAX_AVATAR_CHARS} characters for the avatar."));
    }
    Ok(Some(avatar.to_owned()))
}

fn canonical_uuid(value: &str, what: &str) -> Outcome<()> {
    match Uuid::parse_str(value) {
        Ok(id) if id.to_string() == value => Ok(()),
        _ => Err(format!("Invalid {what} ID.")),
    }
}

/// Validates a whole catalog: format, owner, IDs, names, uniqueness and limits.
pub fn validate_catalog(catalog: &Catalog) -> Outcome<()> {
    if catalog.format != CATALOG_FORMAT || catalog.version != CATALOG_VERSION {
        return Err("Unsupported Saves catalog format.".into());
    }
    canonical_uuid(&catalog.library_id, "library")?;
    for previous in &catalog.previous_library_ids {
        canonical_uuid(previous, "previous library")?;
    }
    if catalog.gamers.len() > MAX_GAMERS {
        return Err(format!("A library can have at most {MAX_GAMERS} gamers."));
    }
    let mut ids = std::collections::BTreeSet::new();
    let mut names = std::collections::BTreeSet::new();
    for gamer in &catalog.gamers {
        canonical_uuid(&gamer.id, "gamer")?;
        if !ids.insert(gamer.id.as_str()) {
            return Err("Two gamers share the same ID.".into());
        }
        if validate_name(&gamer.name)? != gamer.name {
            return Err("A gamer name has leading or trailing spaces.".into());
        }
        if !names.insert(gamer.name.to_lowercase()) {
            return Err(format!("More than one gamer is named \"{}\".", gamer.name));
        }
        if validate_color(gamer.color.as_deref())? != gamer.color {
            return Err("A gamer color is not in #rrggbb form.".into());
        }
        if validate_avatar(gamer.avatar.as_deref())? != gamer.avatar {
            return Err("A gamer avatar is not valid.".into());
        }
        crate::cards::validate_timestamp("gamer creation", &gamer.created_at)?;
        crate::cards::validate_timestamp("gamer update", &gamer.updated_at)?;
        if let Some(archived) = &gamer.archived_at {
            crate::cards::validate_timestamp("gamer archive", archived)?;
        }
        if gamer.archived != gamer.archived_at.is_some() {
            return Err("A gamer's archive state is inconsistent.".into());
        }
    }
    Ok(())
}

/// Upgrades an older catalog document to the current schema. Version 1 is the
/// first version, so there is nothing to migrate yet; newer versions are refused
/// by the caller and preserved.
fn migrate(value: serde_json::Value, version: u64) -> Result<serde_json::Value, String> {
    match version {
        1 => Ok(value),
        _ => Err(format!("Saves catalog version {version} is not supported.")),
    }
}

fn parse(bytes: &[u8]) -> Found {
    let value: serde_json::Value = match serde_json::from_slice(bytes) {
        Ok(value) => value,
        Err(error) => return Found::Invalid(format!("The Saves catalog is not valid JSON ({error}).")),
    };
    if value.get("format").and_then(|f| f.as_str()) != Some(CATALOG_FORMAT) {
        return Found::Invalid("Saves/catalog.json is not a ROMnomicon Saves catalog.".into());
    }
    let Some(version) = value.get("version").and_then(|v| v.as_u64()) else {
        return Found::Invalid("The Saves catalog has no version.".into());
    };
    if version > u64::from(CATALOG_VERSION) {
        return Found::Unsupported(version);
    }
    let value = match migrate(value, version) {
        Ok(value) => value,
        Err(error) => return Found::Invalid(error),
    };
    let catalog: Catalog = match serde_json::from_value(value) {
        Ok(catalog) => catalog,
        Err(error) => return Found::Invalid(format!("The Saves catalog could not be read ({error}).")),
    };
    if let Err(error) = validate_catalog(&catalog) {
        return Found::Invalid(format!("The Saves catalog is invalid: {error}"));
    }
    Found::Catalog(catalog, bytes.to_vec())
}

/// Leftover staging files from an interrupted first write do not make a Saves
/// folder unrecognized.
fn is_staging(name: &str) -> bool {
    name.strip_prefix("catalog-")
        .and_then(|rest| rest.strip_suffix(".part"))
        .is_some_and(|id| Uuid::parse_str(id).is_ok())
}

fn find(root: &Path) -> Outcome<Found> {
    let dir = root.join(SAVES_DIR);
    match fs::symlink_metadata(&dir) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Found::Missing),
        Err(error) => return Err(describe(error)),
        Ok(meta) if native::is_link(&meta) || !meta.is_dir() => {
            return Ok(Found::Invalid("The library's Saves folder is a link or not a folder.".into()))
        }
        Ok(_) => {}
    }
    let path = dir.join(CATALOG_FILE);
    let meta = match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            for entry in fs::read_dir(&dir).map_err(describe)? {
                let entry = entry.map_err(describe)?;
                let file = entry.file_type().map_err(describe)?.is_file();
                if !(file && entry.file_name().to_str().is_some_and(is_staging)) {
                    return Ok(Found::Unrecognized);
                }
            }
            return Ok(Found::Missing);
        }
        Err(error) => return Err(describe(error)),
        Ok(meta) => meta,
    };
    if native::is_link(&meta) || !meta.is_file() {
        return Ok(Found::Invalid("Saves/catalog.json is a link or not a file.".into()));
    }
    if meta.len() > MAX_CATALOG_BYTES {
        return Ok(Found::Invalid("Saves/catalog.json is larger than expected.".into()));
    }
    let mut bytes = Vec::new();
    native::open_regular(&path)?
        .take(MAX_CATALOG_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(describe)?;
    if bytes.len() as u64 > MAX_CATALOG_BYTES {
        return Ok(Found::Invalid("Saves/catalog.json is larger than expected.".into()));
    }
    Ok(parse(&bytes))
}

/// Reads the catalog for the active library. Read-only.
pub fn status(root: &Path, library_id: &str) -> Outcome<StoreStatus> {
    let status = |state, gamers, owner, error| StoreStatus { state, gamers, owner, error };
    Ok(match find(root)? {
        Found::Missing => status(StoreState::Missing, Vec::new(), None, None),
        Found::Catalog(catalog, _) if catalog.library_id == library_id => {
            status(StoreState::Ready, catalog.gamers, None, None)
        }
        Found::Catalog(catalog, _) => status(StoreState::ForeignLibrary, Vec::new(), Some(catalog.library_id), None),
        Found::Unrecognized => status(
            StoreState::Unrecognized,
            Vec::new(),
            None,
            Some("The library folder has a Saves folder that ROMnomicon did not create. Move or rename it before adding gamers; ROMnomicon does not adopt unknown saves.".into()),
        ),
        Found::Unsupported(version) => status(
            StoreState::Unsupported,
            Vec::new(),
            None,
            Some(format!("The Saves catalog uses version {version}, written by a newer ROMnomicon. It was preserved; update ROMnomicon to manage gamers.")),
        ),
        Found::Invalid(error) => status(
            StoreState::Invalid,
            Vec::new(),
            None,
            Some(format!("{error} The file was preserved; fix or move it before changing gamers.")),
        ),
    })
}

fn writable(found: Found, library_id: &str) -> Outcome<Catalog> {
    match found {
        Found::Missing => Ok(Catalog {
            format: CATALOG_FORMAT.into(),
            version: CATALOG_VERSION,
            library_id: library_id.to_owned(),
            previous_library_ids: Vec::new(),
            gamers: Vec::new(),
        }),
        Found::Catalog(catalog, _) if catalog.library_id == library_id => Ok(catalog),
        Found::Catalog(..) => Err("This Saves catalog belongs to another library. Review and reattach it in Settings before changing gamers.".into()),
        Found::Unrecognized => Err("The library folder has a Saves folder that ROMnomicon did not create. Move or rename it before adding gamers; ROMnomicon does not adopt unknown saves.".into()),
        Found::Unsupported(version) => Err(format!("The Saves catalog uses version {version}, written by a newer ROMnomicon. Update ROMnomicon to change gamers.")),
        Found::Invalid(error) => Err(format!("{error} The file was preserved; fix or move it before changing gamers.")),
    }
}

/// Stages, verifies and publishes the catalog. The previous catalog is replaced
/// only after the staged bytes read back identically.
fn write(root: &Path, catalog: &Catalog) -> Outcome<()> {
    validate_catalog(catalog)?;
    let dir = root.join(SAVES_DIR);
    match fs::create_dir(&dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(describe(error)),
    }
    let _dir = native::lock_dir(&dir)?;
    let bytes = serde_json::to_vec_pretty(catalog).map_err(describe)?;
    let mut staged = native::stage(&dir.join(format!("catalog-{}.part", Uuid::new_v4())))?;
    let result = (|| {
        staged.write_all(&bytes).map_err(describe)?;
        staged.sync_all().map_err(describe)?;
        staged.seek(SeekFrom::Start(0)).map_err(describe)?;
        let mut check = Vec::new();
        (&mut staged).take(MAX_CATALOG_BYTES + 1).read_to_end(&mut check).map_err(describe)?;
        if check != bytes {
            return Err("The staged Saves catalog did not verify. Nothing was changed.".to_owned());
        }
        native::publish_replacement(&staged, &dir.join(CATALOG_FILE))
    })();
    if result.is_err() {
        let _ = native::delete_open_file(&staged);
    }
    result?;
    drop(staged);
    match find(root)? {
        Found::Catalog(_, published) if published == bytes => Ok(()),
        _ => Err("The Saves catalog changed while it was being saved. Refresh and try again.".into()),
    }
}

fn modify<T>(root: &Path, library_id: &str, edit: impl FnOnce(&mut Catalog) -> Outcome<T>) -> Outcome<(Catalog, T)> {
    canonical_uuid(library_id, "library")?;
    let _guards = native::lock_path(root)?;
    let mut catalog = writable(find(root)?, library_id)?;
    let value = edit(&mut catalog)?;
    write(root, &catalog)?;
    Ok((catalog, value))
}

fn check_unique(catalog: &Catalog, name: &str, except: Option<&str>) -> Outcome<()> {
    let folded = name.to_lowercase();
    if let Some(other) = catalog
        .gamers
        .iter()
        .find(|g| Some(g.id.as_str()) != except && g.name.to_lowercase() == folded)
    {
        return Err(if other.archived {
            format!("An archived gamer is already named \"{}\". Restore that gamer or choose another name.", other.name)
        } else {
            format!("A gamer named \"{}\" already exists.", other.name)
        });
    }
    Ok(())
}

/// Adds a gamer with a new UUID, creating the catalog on first use.
pub fn create_gamer(root: &Path, library_id: &str, draft: &GamerDraft) -> Outcome<(Catalog, String)> {
    let name = validate_name(&draft.name)?;
    let color = validate_color(draft.color.as_deref())?;
    let avatar = validate_avatar(draft.avatar.as_deref())?;
    modify(root, library_id, |catalog| {
        if catalog.gamers.len() >= MAX_GAMERS {
            return Err(format!("A library can have at most {MAX_GAMERS} gamers."));
        }
        check_unique(catalog, &name, None)?;
        let id = Uuid::new_v4().to_string();
        let time = now();
        catalog.gamers.push(Gamer {
            id: id.clone(),
            name,
            color,
            avatar,
            archived: false,
            created_at: time.clone(),
            updated_at: time,
            archived_at: None,
        });
        Ok(id)
    })
}

fn gamer_mut<'a>(catalog: &'a mut Catalog, id: &str) -> Outcome<&'a mut Gamer> {
    catalog
        .gamers
        .iter_mut()
        .find(|g| g.id == id)
        .ok_or_else(|| "That gamer no longer exists.".into())
}

/// Renames a gamer or changes their color or avatar. The UUID never changes.
pub fn update_gamer(root: &Path, library_id: &str, id: &str, draft: &GamerDraft) -> Outcome<Catalog> {
    let name = validate_name(&draft.name)?;
    let color = validate_color(draft.color.as_deref())?;
    let avatar = validate_avatar(draft.avatar.as_deref())?;
    Ok(modify(root, library_id, |catalog| {
        check_unique(catalog, &name, Some(id))?;
        let gamer = gamer_mut(catalog, id)?;
        if gamer.archived {
            return Err("Restore this gamer before editing.".into());
        }
        gamer.name = name;
        gamer.color = color;
        gamer.avatar = avatar;
        gamer.updated_at = now();
        Ok(())
    })?
    .0)
}

/// Archives or restores a gamer. Nothing is deleted.
pub fn set_archived(root: &Path, library_id: &str, id: &str, archived: bool) -> Outcome<Catalog> {
    Ok(modify(root, library_id, |catalog| {
        let gamer = gamer_mut(catalog, id)?;
        if gamer.archived == archived {
            return Err(if archived { "This gamer is already archived." } else { "This gamer is not archived." }.into());
        }
        let time = now();
        gamer.archived = archived;
        gamer.archived_at = archived.then(|| time.clone());
        gamer.updated_at = time;
        Ok(())
    })?
    .0)
}

fn reattach_token(library_id: &str, bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(library_id.as_bytes());
    hasher.update([0]);
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

fn foreign(found: Found, library_id: &str) -> Outcome<(Catalog, Vec<u8>)> {
    match found {
        Found::Catalog(catalog, bytes) if catalog.library_id != library_id => Ok((catalog, bytes)),
        Found::Catalog(..) => Err("This Saves catalog already belongs to the active library.".into()),
        _ => Err("There is no Saves catalog from another library to reattach.".into()),
    }
}

/// Describes a catalog owned by another library. Writes nothing.
pub fn reattach_preview(root: &Path, library_id: &str) -> Outcome<ReattachPreview> {
    canonical_uuid(library_id, "library")?;
    let (catalog, bytes) = foreign(find(root)?, library_id)?;
    Ok(ReattachPreview {
        owner: catalog.library_id,
        gamers: catalog.gamers.iter().filter(|g| !g.archived).count(),
        archived: catalog.gamers.iter().filter(|g| g.archived).count(),
        token: reattach_token(library_id, &bytes),
    })
}

/// Makes the active library the owner of the reviewed catalog. Refuses when the
/// catalog changed since the preview. Gamers and their IDs are kept unchanged.
pub fn reattach(root: &Path, library_id: &str, token: &str) -> Outcome<Catalog> {
    canonical_uuid(library_id, "library")?;
    let _guards = native::lock_path(root)?;
    let (mut catalog, bytes) = foreign(find(root)?, library_id)?;
    if reattach_token(library_id, &bytes) != token {
        return Err("The Saves catalog changed since the review. Review the reattachment again.".into());
    }
    let previous = std::mem::replace(&mut catalog.library_id, library_id.to_owned());
    catalog.previous_library_ids.retain(|id| id != &previous && id != library_id);
    catalog.previous_library_ids.push(previous);
    write(root, &catalog)?;
    Ok(catalog)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIBRARY: &str = "6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111";
    const OTHER: &str = "0b9e7a3c-58f4-4c1e-9d0f-6a2b1c3d4e5f";

    fn tempdir() -> tempfile::TempDir {
        let parent = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("target/test-fixtures");
        fs::create_dir_all(&parent).unwrap();
        tempfile::tempdir_in(parent).unwrap()
    }

    fn draft(name: &str) -> GamerDraft {
        GamerDraft { name: name.into(), color: Some("#B13E53".into()), avatar: Some("🦊".into()) }
    }

    #[test]
    fn missing_store_lists_no_gamers_and_first_gamer_creates_the_catalog() {
        let dir = tempdir();
        let root = dir.path();
        assert_eq!(status(root, LIBRARY).unwrap().state, StoreState::Missing);
        assert!(!root.join(SAVES_DIR).exists(), "reading never creates the Saves folder");
        let (catalog, id) = create_gamer(root, LIBRARY, &draft("  Riley ")).unwrap();
        assert_eq!(catalog.library_id, LIBRARY);
        let gamer = &catalog.gamers[0];
        assert_eq!((gamer.id.as_str(), gamer.name.as_str()), (id.as_str(), "Riley"));
        assert_eq!(gamer.color.as_deref(), Some("#b13e53"));
        let saved: Catalog = serde_json::from_slice(&fs::read(root.join("Saves/catalog.json")).unwrap()).unwrap();
        assert_eq!(saved, catalog);
        let ready = status(root, LIBRARY).unwrap();
        assert_eq!((ready.state, ready.gamers.len()), (StoreState::Ready, 1));
        // No stray staging files remain.
        assert_eq!(fs::read_dir(root.join(SAVES_DIR)).unwrap().count(), 1);
    }

    #[test]
    fn uuid_is_stable_across_rename_and_archive_keeps_the_gamer() {
        let dir = tempdir();
        let root = dir.path();
        let (_, id) = create_gamer(root, LIBRARY, &draft("Sam")).unwrap();
        let renamed = update_gamer(root, LIBRARY, &id, &GamerDraft { name: "Samantha".into(), ..GamerDraft::default() }).unwrap();
        assert_eq!(renamed.gamers[0].id, id);
        assert_eq!(renamed.gamers[0].name, "Samantha");
        assert_eq!(renamed.gamers[0].color, None);
        let archived = set_archived(root, LIBRARY, &id, true).unwrap();
        assert!(archived.gamers[0].archived && archived.gamers[0].archived_at.is_some());
        assert_eq!(archived.gamers.len(), 1, "archiving never deletes");
        assert!(update_gamer(root, LIBRARY, &id, &draft("Sam")).is_err());
        assert!(set_archived(root, LIBRARY, &id, true).is_err());
        let restored = set_archived(root, LIBRARY, &id, false).unwrap();
        assert!(!restored.gamers[0].archived && restored.gamers[0].archived_at.is_none());
        assert_eq!(restored.gamers[0].id, id);
        assert!(update_gamer(root, LIBRARY, "1b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b", &draft("X")).is_err());
    }

    #[test]
    fn names_are_validated_and_unique_including_archived_gamers() {
        let dir = tempdir();
        let root = dir.path();
        let (_, alex) = create_gamer(root, LIBRARY, &draft("Alex")).unwrap();
        assert!(create_gamer(root, LIBRARY, &draft("ALEX")).is_err());
        set_archived(root, LIBRARY, &alex, true).unwrap();
        let error = create_gamer(root, LIBRARY, &draft("alex")).unwrap_err();
        assert!(error.contains("archived"), "{error}");
        for bad in ["", "   ", "Bad\u{7}name", &"x".repeat(MAX_NAME_CHARS + 1)] {
            assert!(create_gamer(root, LIBRARY, &draft(bad)).is_err(), "{bad:?}");
        }
        let bad_color = GamerDraft { color: Some("red".into()), ..draft("Jordan") };
        assert!(create_gamer(root, LIBRARY, &bad_color).is_err());
        let bad_avatar = GamerDraft { avatar: Some("way too long avatar".into()), ..draft("Jordan") };
        assert!(create_gamer(root, LIBRARY, &bad_avatar).is_err());
        let (_, jordan) = create_gamer(root, LIBRARY, &draft("Jordan")).unwrap();
        // Renaming to your own name in a different case is allowed.
        update_gamer(root, LIBRARY, &jordan, &draft("JORDAN")).unwrap();
        assert!(update_gamer(root, LIBRARY, &jordan, &draft("Alex")).is_err());
        assert!(create_gamer(root, "not-a-uuid", &draft("Casey")).is_err());
    }

    #[test]
    fn invalid_newer_and_unrecognized_stores_are_preserved_and_block_writes() {
        let dir = tempdir();
        let root = dir.path();
        let saves = root.join(SAVES_DIR);
        fs::create_dir(&saves).unwrap();
        fs::write(saves.join("Pokemon.sav"), b"someone else's save").unwrap();
        let unknown = status(root, LIBRARY).unwrap();
        assert_eq!(unknown.state, StoreState::Unrecognized);
        assert!(create_gamer(root, LIBRARY, &draft("Riley")).is_err());
        assert!(!saves.join(CATALOG_FILE).exists());
        fs::remove_file(saves.join("Pokemon.sav")).unwrap();

        // A leftover staging file from an interrupted first write is not foreign content.
        fs::write(saves.join(format!("catalog-{}.part", Uuid::new_v4())), b"partial").unwrap();
        assert_eq!(status(root, LIBRARY).unwrap().state, StoreState::Missing);

        let newer = br#"{"format":"ROMnomicon-Saves","version":7,"libraryId":"6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111","gamers":[]}"#;
        fs::write(saves.join(CATALOG_FILE), newer).unwrap();
        assert_eq!(status(root, LIBRARY).unwrap().state, StoreState::Unsupported);
        assert!(create_gamer(root, LIBRARY, &draft("Riley")).is_err());
        assert_eq!(fs::read(saves.join(CATALOG_FILE)).unwrap(), newer);

        for broken in [
            &b"not json"[..],
            br#"{"format":"Other","version":1}"#,
            br#"{"format":"ROMnomicon-Saves","version":1,"libraryId":"6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111","gamers":[{"id":"x","name":"A","createdAt":"2026-11-30T00:00:00Z","updatedAt":"2026-11-30T00:00:00Z"}]}"#,
            br#"{"format":"ROMnomicon-Saves","version":1,"libraryId":"6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111","gamers":[],"surprise":true}"#,
        ] {
            fs::write(saves.join(CATALOG_FILE), broken).unwrap();
            let found = status(root, LIBRARY).unwrap();
            assert_eq!(found.state, StoreState::Invalid, "{}", String::from_utf8_lossy(broken));
            assert!(found.error.is_some());
            assert!(create_gamer(root, LIBRARY, &draft("Riley")).is_err());
            assert_eq!(fs::read(saves.join(CATALOG_FILE)).unwrap(), broken);
        }
    }

    #[test]
    fn version_one_catalogs_round_trip_through_migration() {
        let json = r#"{"format":"ROMnomicon-Saves","version":1,"libraryId":"6f1f6f0e-6a55-4a59-8a2f-0e4b8d3cf111","gamers":[{"id":"1b4e28ba-2fa1-4d3b-a3f5-ef19b5a7633b","name":"Avery","createdAt":"2026-11-30T00:00:00Z","updatedAt":"2026-11-30T00:00:00Z"}]}"#;
        let Found::Catalog(catalog, _) = parse(json.as_bytes()) else { panic!("version 1 must load") };
        assert_eq!(catalog.gamers[0].name, "Avery");
        assert!(catalog.gamers[0].color.is_none() && !catalog.gamers[0].archived);
        assert!(migrate(serde_json::json!({}), 0).is_err());
    }

    #[test]
    fn a_foreign_store_is_hidden_until_a_reviewed_reattachment() {
        let dir = tempdir();
        let root = dir.path();
        let (_, id) = create_gamer(root, OTHER, &draft("Riley")).unwrap();
        let foreign_status = status(root, LIBRARY).unwrap();
        assert_eq!(foreign_status.state, StoreState::ForeignLibrary);
        assert!(foreign_status.gamers.is_empty(), "another library's gamers are never listed");
        assert_eq!(foreign_status.owner.as_deref(), Some(OTHER));
        assert!(create_gamer(root, LIBRARY, &draft("Sam")).is_err());
        assert!(reattach_preview(root, OTHER).is_err(), "the owner has nothing to reattach");

        let preview = reattach_preview(root, LIBRARY).unwrap();
        assert_eq!((preview.owner.as_str(), preview.gamers, preview.archived), (OTHER, 1, 0));
        assert!(reattach(root, LIBRARY, "stale").is_err());
        // A change after the review invalidates the confirmation.
        create_gamer(root, OTHER, &draft("Sam")).unwrap();
        assert!(reattach(root, LIBRARY, &preview.token).is_err());
        let preview = reattach_preview(root, LIBRARY).unwrap();
        let catalog = reattach(root, LIBRARY, &preview.token).unwrap();
        assert_eq!(catalog.library_id, LIBRARY);
        assert_eq!(catalog.previous_library_ids, vec![OTHER.to_owned()]);
        assert_eq!(catalog.gamers[0].id, id, "gamer identity survives reattachment");
        assert_eq!(status(root, LIBRARY).unwrap().state, StoreState::Ready);
        assert_eq!(status(root, OTHER).unwrap().state, StoreState::ForeignLibrary);
    }
}
