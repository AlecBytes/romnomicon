use super::*;
use std::sync::{OnceLock, RwLock};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SystemDefinition {
    pub id: String,
    pub label: String,
    pub preferred_folder: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub extensions: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SystemCatalogue {
    schema_version: u32,
    systems: Vec<SystemDefinition>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FolderMappings {
    #[serde(default)]
    pub aliases: BTreeMap<String, Option<String>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderClassification {
    pub name: String,
    pub system: Option<String>,
    pub status: &'static str,
    pub rom_like_files: usize,
}

static CATALOGUE: OnceLock<SystemCatalogue> = OnceLock::new();
static ACTIVE_MAPPINGS: OnceLock<RwLock<FolderMappings>> = OnceLock::new();

pub fn normalize_folder(value: &str) -> String {
    value
        .chars()
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn load_catalogue() -> SystemCatalogue {
    let catalogue: SystemCatalogue = serde_json::from_str(include_str!("system-folders.json"))
        .expect("invalid bundled system folder catalogue");
    assert_eq!(
        catalogue.schema_version, 1,
        "unsupported system folder catalogue"
    );
    let mut ids = BTreeSet::new();
    let mut aliases = BTreeMap::new();
    for system in &catalogue.systems {
        assert!(ids.insert(system.id.clone()), "duplicate system id");
        folder_name(&system.id).expect("invalid system id");
        folder_name(&system.preferred_folder).expect("invalid preferred folder");
        for alias in std::iter::once(&system.id).chain(system.aliases.iter()) {
            let key = normalize_folder(alias);
            if let Some(previous) = aliases.insert(key, system.id.clone()) {
                assert_eq!(
                    previous, system.id,
                    "folder alias assigned to multiple systems"
                );
            }
        }
        for tag in &system.tags {
            let key = format!("tag:{}", normalize_folder(tag));
            if let Some(previous) = aliases.insert(key, system.id.clone()) {
                assert_eq!(
                    previous, system.id,
                    "folder tag assigned to multiple systems"
                );
            }
        }
        assert!(!system.extensions.is_empty(), "system has no extensions");
    }
    catalogue
}

fn catalogue() -> &'static SystemCatalogue {
    CATALOGUE.get_or_init(load_catalogue)
}

pub fn system_options() -> &'static [SystemDefinition] {
    &catalogue().systems
}

fn terminal_tag(folder: &str) -> Option<&str> {
    let body = folder.trim_end().strip_suffix(')')?;
    let (_, tag) = body.rsplit_once('(')?;
    let tag = tag.trim();
    (!tag.is_empty()
        && tag
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-'))
    .then_some(tag)
}

/// The terminal `(TAG)` of a folder name, such as `GB` in `Game Boy (GB)`.
pub(crate) fn folder_tag(folder: &str) -> Option<&str> {
    terminal_tag(folder)
}

/// The canonical system whose catalogue tags include `tag` (case-insensitive).
pub(crate) fn system_for_tag(tag: &str) -> Option<&'static str> {
    catalogue()
        .systems
        .iter()
        .find(|system| system.tags.iter().any(|candidate| candidate.eq_ignore_ascii_case(tag)))
        .map(|system| system.id.as_str())
}

/// Removes a leading sort prefix such as `01) ` used to order folders on MinUI cards.
pub(crate) fn strip_sort_prefix(folder: &str) -> &str {
    let trimmed = folder.trim_start();
    let digits = trimmed.len() - trimmed.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 {
        return folder;
    }
    match trimmed[digits..].strip_prefix(')') {
        Some(rest) if !rest.trim().is_empty() => rest.trim_start(),
        _ => folder,
    }
}

/// The display name before a terminal `(TAG)`, e.g. `Game Boy` from `Game Boy (MGBA)`.
pub(crate) fn name_before_tag(folder: &str) -> Option<&str> {
    terminal_tag(folder)?;
    let (name, _) = folder.trim_end().rsplit_once('(')?;
    let name = name.trim();
    (!name.is_empty()).then_some(name)
}

fn alias_system(folder: &str) -> Option<&'static str> {
    let key = normalize_folder(folder);
    catalogue()
        .systems
        .iter()
        .find(|system| {
            normalize_folder(&system.id) == key
                || system
                    .aliases
                    .iter()
                    .any(|alias| normalize_folder(alias) == key)
        })
        .map(|system| system.id.as_str())
}

fn bundled_system(folder: &str) -> Option<&'static str> {
    if let Some(system) = alias_system(folder) {
        return Some(system);
    }
    // An emulator tag such as MGBA can be shared by several systems, so the
    // display name (without a sort prefix) takes precedence over the tag.
    let unprefixed = strip_sort_prefix(folder);
    if let Some(system) = alias_system(unprefixed)
        .or_else(|| name_before_tag(unprefixed).and_then(alias_system))
    {
        return Some(system);
    }
    let tag = terminal_tag(folder)?;
    catalogue()
        .systems
        .iter()
        .find(|system| {
            system
                .tags
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(tag))
        })
        .map(|system| system.id.as_str())
}

pub fn known_system(folder: &str) -> Option<&'static str> {
    bundled_system(folder)
}

pub fn mapped_system(folder: &str, mappings: &FolderMappings) -> Option<String> {
    bundled_system(folder).map(str::to_owned).or_else(|| {
        mappings
            .aliases
            .get(&normalize_folder(folder))
            .cloned()
            .flatten()
    })
}

pub fn set_active_mappings(mappings: FolderMappings) -> Outcome<()> {
    validate_mappings(&mappings)?;
    *ACTIVE_MAPPINGS
        .get_or_init(Default::default)
        .write()
        .map_err(|_| "Folder mappings are unavailable.")? = mappings;
    Ok(())
}

pub fn active_mappings() -> FolderMappings {
    ACTIVE_MAPPINGS
        .get_or_init(Default::default)
        .read()
        .map(|mappings| mappings.clone())
        .unwrap_or_default()
}

pub fn system_id(folder: &str) -> String {
    mapped_system(folder, &active_mappings()).unwrap_or_else(|| normalize_folder(folder))
}

pub fn system_label(id: &str) -> &str {
    catalogue()
        .systems
        .iter()
        .find(|system| system.id == id)
        .map(|system| system.label.as_str())
        .unwrap_or(id)
}

pub fn preferred_folder(id: &str) -> Option<&str> {
    catalogue()
        .systems
        .iter()
        .find(|system| system.id == id)
        .map(|system| system.preferred_folder.as_str())
}

pub fn system_folder_options(id: &str) -> Vec<String> {
    let Some(system) = catalogue().systems.iter().find(|system| system.id == id) else {
        return Vec::new();
    };
    let mut result = vec![system.preferred_folder.clone()];
    for alias in &system.aliases {
        if folder_name(alias).is_ok()
            && !result.iter().any(|value| value.eq_ignore_ascii_case(alias))
        {
            result.push(alias.clone());
        }
    }
    result
}

pub fn system_recognizes_extension(system: &str, extension: &str) -> bool {
    catalogue()
        .systems
        .iter()
        .find(|entry| entry.id == system)
        .is_some_and(|entry| {
            entry
                .extensions
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(extension))
        })
}

/// True for systems whose games are only ever archives, such as arcade ROM sets.
pub fn archive_only(system: &str) -> bool {
    catalogue()
        .systems
        .iter()
        .find(|entry| entry.id == system)
        .is_some_and(|entry| {
            !entry.extensions.is_empty()
                && entry
                    .extensions
                    .iter()
                    .all(|candidate| matches!(candidate.to_ascii_lowercase().as_str(), "zip" | "7z"))
        })
}

/// Canonical systems whose catalogue lists this file extension.
pub fn systems_for_extension(extension: &str) -> Vec<String> {
    catalogue()
        .systems
        .iter()
        .filter(|system| system.extensions.iter().any(|candidate| candidate.eq_ignore_ascii_case(extension)))
        .map(|system| system.id.clone())
        .collect()
}

/// True when the owner chose to ignore this folder name (a mapping to no system).
pub fn folder_ignored(folder: &str, mappings: &FolderMappings) -> bool {
    bundled_system(folder).is_none()
        && matches!(mappings.aliases.get(&normalize_folder(folder)), Some(None))
}

pub fn known_extension(extension: &str) -> bool {
    catalogue().systems.iter().any(|system| {
        system
            .extensions
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(extension))
    })
}

pub fn validate_mappings(mappings: &FolderMappings) -> Outcome<()> {
    if mappings.aliases.len() > 10_000 {
        return Err("Too many custom folder mappings.".into());
    }
    for (folder, system) in &mappings.aliases {
        folder_name(folder)?;
        if bundled_system(folder).is_some() {
            return Err(format!(
                "A custom mapping cannot override bundled folder {folder}."
            ));
        }
        if let Some(system) = system {
            if !catalogue().systems.iter().any(|entry| &entry.id == system) {
                return Err(format!("Unknown system in custom mapping: {system}."));
            }
        }
    }
    Ok(())
}

fn count_rom_like_files(root: &Path, limit: usize) -> Outcome<usize> {
    fn visit(path: &Path, depth: usize, count: &mut usize, limit: usize) -> Outcome<()> {
        if depth > 8 || *count >= limit {
            return Ok(());
        }
        let _guard = native::lock_dir(path)?;
        for entry in fs::read_dir(path).map_err(describe)? {
            let entry = entry.map_err(describe)?;
            let meta = fs::symlink_metadata(entry.path()).map_err(describe)?;
            if native::is_link(&meta) {
                continue;
            }
            if meta.is_dir() {
                visit(&entry.path(), depth + 1, count, limit)?;
            } else if meta.is_file() {
                let path = entry.path();
                let ext = path
                    .extension()
                    .and_then(|value| value.to_str())
                    .unwrap_or_default();
                let name = path
                    .file_name()
                    .and_then(|value| value.to_str())
                    .unwrap_or_default();
                if known_extension(ext)
                    && (!ext.eq_ignore_ascii_case("png")
                        || name.to_ascii_lowercase().ends_with(".p8.png"))
                {
                    *count += 1;
                }
            }
            if *count >= limit {
                break;
            }
        }
        Ok(())
    }
    let mut count = 0;
    visit(root, 0, &mut count, limit)?;
    Ok(count)
}

pub fn classify_folders(
    root: &Path,
    mappings: &FolderMappings,
) -> Outcome<Vec<FolderClassification>> {
    validate_mappings(mappings)?;
    let _guard = native::lock_path(root)?;
    let mut result = Vec::new();
    for entry in fs::read_dir(root).map_err(describe)? {
        let entry = entry.map_err(describe)?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let meta = fs::symlink_metadata(entry.path()).map_err(describe)?;
        if !meta.is_dir() || native::is_link(&meta) || protected(name) {
            continue;
        }
        let mapped = mappings.aliases.get(&normalize_folder(name));
        let system = mapped_system(name, mappings);
        let rom_like_files = if system.is_some() || matches!(mapped, Some(None)) {
            0
        } else {
            count_rom_like_files(&entry.path(), 32)?
        };
        let status = if bundled_system(name).is_some() {
            "recognized"
        } else if mapped.is_some() {
            if system.is_some() {
                "custom"
            } else {
                "non-rom"
            }
        } else if rom_like_files > 0 {
            "unresolved"
        } else {
            "ignored"
        };
        result.push(FolderClassification {
            name: name.to_owned(),
            system,
            status,
            rom_like_files,
        });
    }
    result.sort_by(|a, b| normalize_folder(&a.name).cmp(&normalize_folder(&b.name)));
    Ok(result)
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListItem {
    pub system: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pc_hint: Option<String>,
}

impl ListItem {
    pub fn from_library(path: &str) -> Outcome<Self> {
        let (folder, tail) = path.split_once('/').ok_or("Choose a system folder.")?;
        Ok(Self {
            system: system_id(folder),
            path: tail.to_owned(),
            pc_hint: Some(path.to_owned()),
        })
    }
    pub fn validate(&self) -> Outcome<()> {
        folder_name(&self.system)?;
        rom_path(&self.path)?;
        if system_id(&self.system) != self.system {
            return Err("Use a canonical system ID.".into());
        }
        if let Some(hint) = &self.pc_hint {
            let legacy = Self::from_library(hint)?;
            rom_path(hint)?;
            if legacy.system != self.system || legacy.path != self.path {
                return Err("The library path does not match this list entry.".into());
            }
        }
        Ok(())
    }
    pub fn identity(&self) -> String {
        fold(&format!("{}/{}", self.system, self.path))
    }
}

pub(crate) fn folder_name(folder: &str) -> Outcome<()> {
    if folder.contains('/') {
        return Err("Enter one folder name.".into());
    }
    rom_path(folder)?;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderPreview {
    pub items: Vec<ListItem>,
    pub issues: Vec<String>,
    pub needs_system: bool,
    #[serde(skip)]
    pub artwork_sources: Vec<Option<ArtworkSource>>,
}

pub fn preview_folder(root: &Path, forced_system: Option<&str>) -> Outcome<FolderPreview> {
    preview_folder_with_mappings(root, forced_system, &active_mappings())
}

pub fn preview_folder_with_mappings(
    root: &Path,
    forced_system: Option<&str>,
    mappings: &FolderMappings,
) -> Outcome<FolderPreview> {
    if let Some(system) = forced_system {
        folder_name(system)?;
    }
    let single = forced_system.map(system_id).or_else(|| {
        root.file_name()
            .and_then(|v| v.to_str())
            .and_then(|folder| mapped_system(folder, mappings))
    });
    let mut items = Vec::new();
    let mut skipped = Vec::new();
    let inventory = if let Some(system) = &single {
        scan_single(root, system)?
    } else {
        let mut recognized_folders = BTreeMap::new();
        for folder in library_systems(root)? {
            if let Some(system) = mapped_system(&folder, mappings) {
                recognized_folders.insert(folder, system);
            } else {
                skipped.push(format!(
                    "Skipped unassigned folder {folder}. Map it to a system before using its ROMs."
                ));
            }
        }
        if recognized_folders.is_empty() {
            return Ok(FolderPreview {
                items,
                issues: Vec::new(),
                needs_system: true,
                artwork_sources: Vec::new(),
            });
        }
        scan_selected(root, &recognized_folders)?
    };
    let mut seen = BTreeMap::new();
    let mut issues = inventory.issues;
    issues.extend(skipped);
    for entry in inventory.entries.into_values() {
        let (folder, tail) = entry.path.split_once('/').ok_or("Missing system folder.")?;
        let system = single.as_ref().cloned().unwrap_or_else(|| {
            mapped_system(folder, mappings).unwrap_or_else(|| system_id(folder))
        });
        let item = ListItem {
            system,
            path: tail.to_owned(),
            pc_hint: None,
        };
        match seen.entry(item.identity()) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert((item, entry.path));
            }
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                let (_, original): &(ListItem, String) = slot.get();
                issues.push(format!("Duplicate logical entry: {} and {}. The list keeps one reference; comparison checks the actual contents.", original, entry.path));
                slot.get_mut().0.pc_hint = None;
            }
        }
    }
    let mut artwork_sources = Vec::with_capacity(seen.len());
    for (item, path) in seen.into_values() {
        let source = if single.is_some() {
            ArtworkSource::in_system_folder(root, &item.path)
        } else {
            ArtworkSource::from_scanned(root, &path)
        };
        artwork_sources.push(source);
        items.push(item);
    }
    Ok(FolderPreview {
        items,
        issues,
        needs_system: false,
        artwork_sources,
    })
}

#[cfg(test)]
mod catalogue_tests {
    use super::*;
    #[test]
    fn bundled_catalogue_handles_common_and_structured_names() {
        assert!(system_options().len() >= 40);
        assert_eq!(known_system("Sega Genesis (MD)"), Some("megadrive"));
        assert_eq!(known_system("My renamed Nintendo shelf (FC)"), Some("nes"));
        assert_eq!(known_system("Game Boy Advance (MGBA)"), Some("gba"));
        assert_eq!(preferred_folder("psx"), Some("PS"));
    }
    #[test]
    fn sort_prefixes_and_shared_emulator_tags_use_the_display_name() {
        assert_eq!(known_system("01) Game Boy (MGBA)"), Some("gb"));
        assert_eq!(known_system("02) Game Boy Color (MGBA)"), Some("gbc"));
        assert_eq!(known_system("03) Game Boy Advance (MGBA)"), Some("gba"));
        assert_eq!(known_system("01) Game Boy (GB)"), Some("gb"));
        assert_eq!(known_system("04) Sega Game Gear (GG)"), Some("gg"));
        assert_eq!(known_system("08) Nintendo 64 (N64)"), Some("n64"));
        assert_eq!(known_system("09) Sony Playstation 1 (PS)"), Some("psx"));
        assert_eq!(known_system("05) Sega Genesis (MD)"), Some("megadrive"));
        assert_eq!(known_system("09) Sega 32X (MD)"), Some("sega32x"));
        assert_eq!(known_system("10) Sega CD (MD)"), Some("segacd"));
        assert_eq!(known_system("Unknown shelf (MGBA)"), Some("gba"));
        assert_eq!(known_system("2048"), None);
    }
}
