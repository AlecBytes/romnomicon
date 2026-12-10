#[cfg(windows)]
pub mod art_library;
pub mod disc;
pub mod drive_icon;
pub mod firmware;
pub mod fingerprint;
#[cfg(windows)]
pub mod managed;
#[cfg(windows)]
pub mod gamers;
mod artwork;
pub mod bios;
pub mod cards;
#[cfg(windows)]
pub mod minui;
pub mod native;
pub mod reference;
pub mod saves;
mod systems;
#[cfg(test)]
mod tests;
mod workflow;

#[cfg(windows)]
pub use artwork::{artwork_exists, publish_scraped_artwork, ArtworkPublication, ScrapedArtwork};
pub use artwork::{
    read_artwork, read_artwork_from, ArtworkInventory, ArtworkKind, ArtworkSource,
    MAX_ARTWORK_BYTES,
};
pub use cards::{CardChange, CardDevice, CardFile, CardRecord, CardRole, CardSlot, CardStatus};

pub use systems::{
    active_mappings, classify_folders, known_system, mapped_system, normalize_folder,
    preferred_folder, preview_folder, preview_folder_with_mappings, set_active_mappings,
    system_folder_options, system_id, system_label, system_options, validate_mappings,
    FolderClassification, FolderMappings, FolderPreview, ListItem, SystemDefinition,
};
pub use workflow::{
    compare, compare_inventories, compare_with, Comparison, ComparisonProgress, ComparisonRow,
    CopyDirection, CopyProgress, CopyReport, CopySelection, InventorySide, RemovalPreview,
    RemovalReport,
};
#[cfg(windows)]
pub use workflow::{
    art_upload_targets, copy_bios_only, copy_missing_with, copy_with_bios, CopyControl,
};
#[cfg(windows)]
pub use workflow::{preview_removal, remove_unlisted};

use native::{describe, Outcome};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

const MAX_DESCRIPTOR: u64 = 128 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profile {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork_type: Option<ListArtwork>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<ListItem>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ListArtwork {
    None,
    #[default]
    BoxArt,
    Screenshot,
    TitleScreen,
    Box3d,
    Cartridge,
    Logo,
}

impl ListArtwork {
    pub fn kind(self) -> Option<ArtworkKind> {
        Some(match self {
            Self::None => return None,
            Self::BoxArt => ArtworkKind::BoxArt,
            Self::Screenshot => ArtworkKind::Screenshot,
            Self::TitleScreen => ArtworkKind::TitleScreen,
            Self::Box3d => ArtworkKind::Box3d,
            Self::Cartridge => ArtworkKind::Cartridge,
            Self::Logo => ArtworkKind::Logo,
        })
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum TransferArtwork {
    Mode(TransferArtworkMode),
    Explicit(ListArtwork),
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum TransferArtworkMode {
    FirmwareDefault,
    UseListSetting,
}

impl Default for TransferArtwork {
    fn default() -> Self {
        Self::Mode(TransferArtworkMode::FirmwareDefault)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedTransferArtwork {
    pub kind: Option<ArtworkKind>,
    pub app_fallback: bool,
}

pub const FIRMWARE_ARTWORK_DEFAULTS: &[(bios::Firmware, ArtworkKind)] = &[
    // https://github.com/goweiwen/Allium/blob/main/README.md
    (bios::Firmware::Allium, ArtworkKind::BoxArt),
    // https://github.com/ericreinsmidt/TortOS/blob/main/docs/guide.md
    (bios::Firmware::Tortos, ArtworkKind::BoxArt),
];

impl TransferArtwork {
    pub fn resolve(
        self,
        firmware: Option<bios::Firmware>,
        list: Option<ListArtwork>,
    ) -> ResolvedTransferArtwork {
        let mut app_fallback = false;
        let kind = match self {
            Self::Explicit(artwork) => artwork.kind(),
            Self::Mode(TransferArtworkMode::UseListSetting) => list.unwrap_or_default().kind(),
            Self::Mode(TransferArtworkMode::FirmwareDefault) => {
                let preferred = FIRMWARE_ARTWORK_DEFAULTS
                    .iter()
                    .find_map(|&(profile, kind)| (Some(profile) == firmware).then_some(kind));
                app_fallback = preferred.is_none();
                Some(preferred.unwrap_or(ArtworkKind::BoxArt))
            }
        };
        ResolvedTransferArtwork { kind, app_fallback }
    }
}

pub fn relative(path: &str) -> Outcome<PathBuf> {
    if path.is_empty() || path.len() > 4096 {
        return Err("Empty or excessively long relative path.".into());
    }
    let mut result = PathBuf::new();
    for part in path.split('/') {
        let stem = part
            .split('.')
            .next()
            .unwrap_or("")
            .trim_end()
            .to_ascii_uppercase();
        let reserved = matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
        if part.is_empty()
            || matches!(part, "." | "..")
            || part.ends_with(['.', ' '])
            || part.encode_utf16().count() > 255
            || reserved
            || part
                .chars()
                .any(|c| c.is_control() || "<>:\"\\|?*".contains(c))
        {
            return Err(format!("Unsafe path component: {part:?}."));
        }
        result.push(part);
    }
    Ok(result)
}

fn fold(path: &str) -> String {
    path.to_uppercase()
}

/// The case-folded canonical form of an existing path, for overlap checks.
pub(crate) fn canonical_folded(path: &Path) -> Outcome<PathBuf> {
    Ok(PathBuf::from(fold(
        &fs::canonicalize(path).map_err(describe)?.to_string_lossy(),
    )))
}

/// Whether either folded path contains the other.
pub(crate) fn nested(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

fn protected(part: &str) -> bool {
    matches!(
        part.to_ascii_lowercase().as_str(),
        "saves"
            | "save"
            | "bios"
            | "firmware"
            | "settings"
            | "states"
            | "savestates"
            | ".romnomicon"
            | ".userdata"
            | ".tmp_update"
            | ".previews"
            | ".res"
            | ".media"
            | "imgs"
            | "images"
            | "thumbnails"
            | "system volume information"
            | "$recycle.bin"
    )
}

fn rom_path(path: &str) -> Outcome<PathBuf> {
    let result = relative(path)?;
    if path.split('/').any(protected) {
        return Err("This path enters a protected directory.".into());
    }
    Ok(result)
}

pub fn validate_profile(profile: &Profile) -> Outcome<()> {
    if !matches!(profile.schema_version, 1 | 2)
        || (profile.schema_version == 1 && !profile.items.is_empty())
        || (profile.schema_version == 2 && !profile.entries.is_empty())
        || uuid::Uuid::parse_str(&profile.id).is_err()
        || profile.name.trim().is_empty()
        || profile.name.len() > 160
        || profile.entries.len().max(profile.items.len()) > 100_000
    {
        return Err("Invalid ROM list.".into());
    }
    let mut paths = BTreeSet::new();
    for entry in &profile.entries {
        rom_path(entry)?;
        if !entry.contains('/') || !paths.insert(fold(entry)) {
            return Err(format!("Invalid or duplicate ROM entry: {entry}."));
        }
    }
    let mut item_keys = BTreeSet::new();
    for item in &profile.items {
        item.validate()?;
        let key = (
            item.identity(),
            item.pc_hint.as_ref().map(|value| fold(value)),
        );
        if !item_keys.insert(key) {
            return Err("Duplicate ROM list entry.".into());
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
struct Entry {
    path: String,
    files: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Inventory {
    files: BTreeMap<String, String>,
    entries: BTreeMap<String, Entry>,
    pub issues: Vec<String>,
    blocked: BTreeSet<String>,
}

pub fn catalogue_single_system(root: &Path) -> Option<String> {
    root.file_name()
        .and_then(|folder| folder.to_str())
        .and_then(|folder| mapped_system(folder, &active_mappings()))
}

pub fn catalogue(root: &Path) -> Outcome<Vec<String>> {
    if let Some(system) = catalogue_single_system(root) {
        return Ok(preview_folder(root, Some(&system))?
            .items
            .into_iter()
            .map(|item| format!("{}/{}", item.system, item.path))
            .collect());
    }
    Ok(scan(root)?.entries.into_values().map(|e| e.path).collect())
}

fn extension(path: &str) -> String {
    path.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

fn recognized(logical: &str) -> bool {
    let system = system_id(logical.split('/').next().unwrap_or_default());
    systems::system_recognizes_extension(&system, &extension(logical))
}

pub fn library_systems(root: &Path) -> Outcome<Vec<String>> {
    let _parents = native::lock_path(root)?;
    let mut systems = Vec::new();
    for item in fs::read_dir(root).map_err(describe)? {
        let item = item.map_err(describe)?;
        let name = item.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let meta = fs::symlink_metadata(item.path()).map_err(describe)?;
        if meta.is_dir() && !native::is_link(&meta) && rom_path(name).is_ok() {
            systems.push(name.to_owned());
        }
    }
    systems.sort();
    Ok(systems)
}

pub fn matching_system_folders(root: &Path, system: &str) -> Outcome<Vec<String>> {
    let mut folders = library_systems(root)?
        .into_iter()
        .filter(|folder| system_id(folder) == system)
        .collect::<Vec<_>>();
    folders.sort_by_key(|folder| fold(folder));
    Ok(folders)
}

fn scan(root: &Path) -> Outcome<Inventory> {
    scan_mapped(root, |p| Ok(p.to_owned()), None)
}

fn scan_selected(root: &Path, folders: &BTreeMap<String, String>) -> Outcome<Inventory> {
    scan_mapped(
        root,
        |p| {
            let (folder, tail) = p.split_once('/').ok_or("Missing system folder.")?;
            let system = folders.get(folder).ok_or("Unmapped system folder.")?;
            Ok(format!("{system}/{tail}"))
        },
        Some(folders),
    )
}

fn scan_single(root: &Path, system: &str) -> Outcome<Inventory> {
    let folder = root
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or("Choose a folder within a drive.")?;
    systems::folder_name(folder)?;
    scan_selected(
        root.parent().ok_or("Missing parent folder.")?,
        &BTreeMap::from([(folder.to_owned(), system.to_owned())]),
    )
}

fn scan_mapped(
    root: &Path,
    to_pc: impl Fn(&str) -> Outcome<String>,
    selected: Option<&BTreeMap<String, String>>,
) -> Outcome<Inventory> {
    scan_mapped_with(root,to_pc,selected,&||Ok(()))
}

fn scan_mapped_with(root:&Path,to_pc:impl Fn(&str)->Outcome<String>,selected:Option<&BTreeMap<String,String>>,check:&dyn Fn()->Outcome<()>)->Outcome<Inventory>{
    let _parents = native::lock_path(root)?;
    let mut inventory = Inventory::default();
    if let Some(selected) = selected {
        for folder in selected.keys() {
            systems::folder_name(folder)?;
            let path = root.join(folder);
            match fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_dir() && !native::is_link(&meta) => {
                    walk_with(root, folder, &mut inventory, 1, false, check)?
                }
                Ok(_) => {
                    inventory.blocked.insert(folder.clone());
                    inventory
                        .issues
                        .push(format!("Unsafe system folder: {folder}."));
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(describe(error)),
            }
        }
    } else {
        walk_with(root, "", &mut inventory, 0, false, check)?;
    }
    group_entries(root, &mut inventory, &to_pc, &recognized, check)?;
    Ok(inventory)
}

/// Walk every file under `root`, including files directly in it, and group launch
/// entries by descriptor references. Accepts any extension a known system uses;
/// the caller decides each entry's system. Paths stay relative to `root`.
pub(crate) fn scan_tree_with(root: &Path, check: &dyn Fn() -> Outcome<()>) -> Outcome<Inventory> {
    let _parents = native::lock_path(root)?;
    let mut inventory = Inventory::default();
    walk_with(root, "", &mut inventory, 0, true, check)?;
    group_entries(
        root,
        &mut inventory,
        &|p: &str| Ok(p.to_owned()),
        &|p: &str| systems::known_extension(&extension(p)),
        check,
    )?;
    Ok(inventory)
}

fn group_entries(
    root: &Path,
    inventory: &mut Inventory,
    to_pc: &dyn Fn(&str) -> Outcome<String>,
    accept: &dyn Fn(&str) -> bool,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<()> {
    let mut components = BTreeSet::new();
    let mut entries = BTreeMap::new();
    for (key, name) in &inventory.files {
        check()?;
        let logical = match to_pc(name) {
            Ok(p) => p,
            Err(e) => {
                inventory.issues.push(e);
                inventory.blocked.insert(name.clone());
                continue;
            }
        };
        let ext = extension(name);
        if matches!(ext.as_str(), "ccd" | "gdi" | "toc" | "mds" | "m3u8") {
            inventory.issues.push(format!(
                "Unsupported descriptor {name}. Removals are blocked."
            ));
            inventory.blocked.insert(name.clone());
        }
        if !accept(&logical) {
            continue;
        }
        let mut files = Vec::new();
        let mut visiting = BTreeSet::new();
        let mut seen = BTreeSet::new();
        match resolve(
            root,
            &inventory.files,
            name,
            &mut visiting,
            &mut seen,
            &mut files,
            0,
        ) {
            Ok(()) => {
                components.extend(
                    files
                        .iter()
                        .filter(|file| fold(file) != *key)
                        .map(|file| fold(file)),
                );
                entries.insert(
                    key.clone(),
                    Entry {
                        path: name.clone(),
                        files,
                    },
                );
            }
            Err(error) => {
                inventory.issues.push(format!("{name}: {error}"));
                inventory.blocked.insert(name.clone());
            }
        }
    }
    entries.retain(|key, _| !components.contains(key));
    inventory.entries.extend(entries);
    Ok(())
}

fn walk_with(
    root: &Path,
    prefix: &str,
    inventory: &mut Inventory,
    depth: usize,
    root_files: bool,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<()> {
    check()?;
    if depth > 48 {
        return Err("The ROM directory is nested too deeply.".into());
    }
    let directory = if prefix.is_empty() {
        root.into()
    } else {
        root.join(rom_path(prefix)?)
    };
    let _guard = native::lock_dir(&directory)?;
    for item in fs::read_dir(&directory).map_err(describe)? {
        check()?;
        let item = item.map_err(describe)?;
        let name = item.file_name();
        let Some(name) = name.to_str() else {
            inventory
                .issues
                .push("Skipped a non-UTF-8 filename.".into());
            continue;
        };
        if name.ends_with(".romcurator-part") {
            inventory.issues.push(format!(
                "Unfinished temporary file: {}",
                item.path().display()
            ));
            continue;
        }
        if protected(name) {
            continue;
        }
        let rel = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}/{name}")
        };
        if rom_path(&rel).is_err() {
            inventory
                .issues
                .push(format!("Skipped an invalid path: {rel}."));
            inventory.blocked.insert(rel);
            continue;
        }
        let meta = fs::symlink_metadata(item.path()).map_err(describe)?;
        if native::is_link(&meta) {
            inventory
                .issues
                .push(format!("Skipped a link or reparse point: {rel}."));
            inventory.blocked.insert(rel);
        } else if meta.is_dir() {
            walk_with(root, &rel, inventory, depth + 1, root_files, check)?;
        } else if meta.is_file() && (root_files || !prefix.is_empty()) {
            if let Some(first) = inventory.files.insert(fold(&rel), rel.clone()) {
                return Err(format!("Ambiguous filenames: {first} and {rel}."));
            }
        }
    }
    Ok(())
}

fn read_relative(root: &Path, path: &str) -> Outcome<(Vec<File>, File)> {
    let full = root.join(rom_path(path)?);
    let guards = native::lock_path(full.parent().ok_or("Missing parent folder.")?)?;
    let file = native::open_regular(&full).map_err(|e| format!("{path}: {e}"))?;
    Ok((guards, file))
}

fn descriptor_refs(ext: &str, content: &str) -> Outcome<Vec<String>> {
    let mut result = Vec::new();
    for line in content
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
    {
        let path = if ext == "m3u" {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            line
        } else {
            let Some((keyword, suffix)) = line.split_once(char::is_whitespace) else {
                if line.eq_ignore_ascii_case("FILE") {
                    return Err("CUE FILE has no value.".into());
                }
                continue;
            };
            if !keyword.eq_ignore_ascii_case("FILE") {
                continue;
            }
            let value = suffix.trim_start();
            if let Some(quoted) = value.strip_prefix('"') {
                quoted
                    .split_once('"')
                    .filter(|(_, kind)| !kind.trim().is_empty())
                    .ok_or("Invalid quoted CUE FILE statement.")?
                    .0
            } else {
                value
                    .rsplit_once(char::is_whitespace)
                    .ok_or("Invalid CUE FILE statement.")?
                    .0
                    .trim_end()
            }
        };
        let path = path.replace('\\', "/");
        rom_path(&path)?;
        result.push(path);
        if result.len() > 1024 {
            return Err("Too many descriptor references.".into());
        }
    }
    if result.is_empty() {
        return Err("Descriptor has no file references.".into());
    }
    Ok(result)
}

fn resolve(
    root: &Path,
    files: &BTreeMap<String, String>,
    name: &str,
    visiting: &mut BTreeSet<String>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<String>,
    depth: usize,
) -> Outcome<()> {
    let key = fold(name);
    if depth > 8 || !visiting.insert(key.clone()) {
        return Err("Cyclic or overly nested descriptor.".into());
    }
    let ext = extension(name);
    if matches!(ext.as_str(), "cue" | "m3u") {
        let (_guards, file) = read_relative(root, name)?;
        let mut bytes = Vec::new();
        file.take(MAX_DESCRIPTOR + 1)
            .read_to_end(&mut bytes)
            .map_err(describe)?;
        if bytes.len() as u64 > MAX_DESCRIPTOR {
            return Err("Descriptor is too large.".into());
        }
        let content = std::str::from_utf8(&bytes).map_err(|_| "Descriptor must use UTF-8.")?;
        // Descriptors directly in a source folder reference files beside them.
        let parent = name.rsplit_once('/').map_or("", |(parent, _)| parent);
        for target in descriptor_refs(&ext, content)? {
            let kind = extension(&target);
            if (ext == "cue" && kind != "bin")
                || (ext == "m3u" && !matches!(kind.as_str(), "cue" | "chd" | "m3u"))
            {
                return Err(format!("Unsupported {ext} reference: {target}."));
            }
            let requested = if parent.is_empty() { target.clone() } else { format!("{parent}/{target}") };
            let actual = files
                .get(&fold(&requested))
                .ok_or_else(|| format!("Missing dependency {requested}."))?;
            if actual != &requested {
                return Err(format!("Dependency spelling does not match {requested}."));
            }
            resolve(root, files, actual, visiting, seen, out, depth + 1)?;
        }
    }
    visiting.remove(&key);
    if seen.insert(key) {
        out.push(name.to_owned());
    }
    Ok(())
}
