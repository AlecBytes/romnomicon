//! Read-only, firmware-specific save discovery for a mounted SD card.
//!
//! Save layouts live in the versioned `save-rules.json` catalog, keyed by the
//! card's [`Firmware`] profile, release and optional device or slot. The catalog
//! is separate from firmware detection: discovery uses the owner-confirmed
//! details of a registered card and never runs the registration scan.
//!
//! Discovery lists only allowlisted progress files (battery saves, RTC files,
//! save states and their previews) in the folders a rule or an explicit custom
//! mapping names. Folders are entered at most two levels deep, links and
//! reparse points are refused in every component, and file contents are never
//! read. Saves are matched to ROMs on the same card by canonical system and
//! exact filename; a ROM identity is reported only when its bytes match the
//! bundled reference data. Nothing is written.
use crate::bios::Firmware;
use crate::cards::CardSlot;
use crate::native::{self, Entry, Outcome};
use crate::reference::Reference;
use crate::systems;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    sync::OnceLock,
    time::UNIX_EPOCH,
};

/// Discovery stops listing after this many files and reports truncation.
const MAX_FILES: usize = 20_000;
/// `retroarch.cfg` files are small text files.
const MAX_CONFIG: u64 = 256 * 1024;
const MAX_CUSTOM: usize = 32;
/// Cartridge ROMs larger than this are not hashed for identity checks.
const MAX_VERIFY_BYTES: u64 = 1 << 30;
/// Folder names that are never entered or mapped, whatever a rule or mapping says.
const DENIED: &[&str] = &[".romnomicon", "wifi", "$recycle.bin", "system volume information"];
/// The only `retroarch.cfg` settings discovery reads. Every other line is ignored.
const RETROARCH_KEYS: &[&str] = &[
    "savefile_directory",
    "savestate_directory",
    "sort_savefiles_enable",
    "sort_savestates_enable",
    "sort_savefiles_by_content_enable",
    "sort_savestates_by_content_enable",
    "savefiles_in_content_dir",
    "savestates_in_content_dir",
];
/// Launchable disc files whose names a firmware may use for a save.
const DISC_COMPONENTS: &[&str] = &["cue", "chd", "m3u", "iso", "pbp"];

// ----- Catalog -----

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Catalog {
    schema_version: u32,
    catalog_version: String,
    pattern_sets: Vec<PatternSet>,
    rules: Vec<Rule>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PatternSet {
    id: String,
    family: SaveFamily,
    name: Naming,
    files: Vec<FilePattern>,
    sources: Vec<String>,
}

/// Whether a firmware names a file after the ROM's whole filename or its stem.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Naming {
    Stem,
    FileName,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FilePattern {
    pattern: String,
    #[serde(rename = "type")]
    kind: SaveKind,
    #[serde(default)]
    slot: Option<String>,
    #[serde(default)]
    slots: Option<[u32; 2]>,
    #[serde(default)]
    auto: bool,
    /// The compiled pattern, built on first use.
    #[serde(skip)]
    compiled: OnceLock<Option<Matcher>>,
}

impl FilePattern {
    /// The game name and slot of a matching file name, with the pattern's fixed
    /// slot when the name has none.
    fn matches(&self, file: &str) -> Option<(String, Option<String>)> {
        let (name, slot) = self.compiled.get_or_init(|| Matcher::compile(self).ok()).as_ref()?.matches(file)?;
        Some((name, slot.or_else(|| self.slot.clone())))
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Rule {
    id: String,
    label: String,
    firmware: Firmware,
    /// Version prefixes of the release the layout was checked against.
    releases: Vec<String>,
    verified_release: String,
    /// Whether the layout has been confirmed on a mounted card.
    card_verified: bool,
    #[serde(default)]
    device: Option<String>,
    #[serde(default)]
    slot: Option<CardSlot>,
    #[serde(default)]
    rom_root: Option<String>,
    #[serde(default)]
    profiles: Vec<ProfileRule>,
    locations: Vec<LocationRule>,
    /// Locations come from an explicitly named `retroarch.cfg`.
    #[serde(default)]
    retroarch: bool,
    limits: Vec<String>,
    sources: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProfileRule {
    id: String,
    path: String,
    #[serde(default)]
    roles: Vec<RoleRule>,
    #[serde(default)]
    inactive: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RoleRule {
    when_present: String,
    role: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LocationRule {
    id: String,
    #[serde(default)]
    profile: Option<String>,
    root: String,
    layout: Layout,
    patterns: String,
    #[serde(default)]
    exclude: Vec<String>,
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let catalog: Catalog = serde_json::from_str(include_str!("save-rules.json"))
            .expect("invalid bundled save rules");
        validate_catalog(&catalog).expect("invalid bundled save rules");
        catalog
    })
}

/// The bundled catalog version, reported with every discovery.
pub fn catalog_version() -> &'static str {
    &catalog().catalog_version
}

/// The end of the discovery warning given when the active profile's role is unclear.
const AMBIGUOUS_PROFILE: &str = "could not tell which profile is active, because more than one inactive profile exists.";

/// Whether the discovery could not tell which firmware profile is active, so
/// whose saves the active profile holds is unclear.
pub fn ambiguous_profile(discovery: &Discovery) -> bool {
    discovery.warnings.iter().any(|warning| warning.ends_with(AMBIGUOUS_PROFILE))
}

fn denied(path: &str) -> bool {
    path.split('/')
        .any(|part| DENIED.iter().any(|name| part.eq_ignore_ascii_case(name)))
}

fn validate_catalog(catalog: &Catalog) -> Outcome<()> {
    if catalog.schema_version != 1 || catalog.catalog_version.is_empty() {
        return Err("Unsupported save rule catalog.".into());
    }
    let mut sets = BTreeSet::new();
    for set in &catalog.pattern_sets {
        if !sets.insert(set.id.as_str()) {
            return Err(format!("Duplicate pattern set {}.", set.id));
        }
        if set.files.is_empty() || set.sources.is_empty() {
            return Err(format!("Pattern set {} needs files and sources.", set.id));
        }
        for file in &set.files {
            Matcher::compile(file).map_err(|error| format!("{}: {error}", set.id))?;
            if file.kind.family() != set.family {
                return Err(format!("{}: {:?} does not belong to this family.", set.id, file.kind));
            }
        }
    }
    let mut rules = BTreeSet::new();
    for rule in &catalog.rules {
        let fail = |message: &str| Err(format!("Save rule {}: {message}", rule.id));
        if !rules.insert(rule.id.as_str()) {
            return fail("duplicate ID.");
        }
        if rule.sources.is_empty() || rule.verified_release.is_empty() {
            return fail("needs sources and the verified release.");
        }
        if rule.retroarch != rule.locations.is_empty() {
            return fail("needs either locations or RetroArch configuration, not both.");
        }
        if let Some(root) = &rule.rom_root {
            crate::relative(root)?;
        }
        let mut profiles = BTreeSet::new();
        for profile in &rule.profiles {
            if !profiles.insert(profile.id.as_str()) {
                return fail("duplicate profile.");
            }
            crate::relative(&profile.path)?;
            for role in &profile.roles {
                crate::relative(&role.when_present)?;
            }
        }
        let mut locations = BTreeSet::new();
        for location in &rule.locations {
            if !locations.insert(location.id.as_str()) {
                return fail("duplicate location.");
            }
            if !sets.contains(location.patterns.as_str()) {
                return fail("unknown pattern set.");
            }
            if matches!(location.layout, Layout::PerContentDir | Layout::PerContentDirCore) {
                return fail("content-folder layouts come from RetroArch settings only.");
            }
            let root = match location.root.strip_prefix("{profile}/") {
                Some(rest) if !rule.profiles.is_empty() && location.profile.is_none() => format!("profile/{rest}"),
                Some(_) => return fail("{profile} needs profiles and no fixed profile."),
                None => location.root.clone(),
            };
            if root.contains('{') || denied(&root) {
                return fail("invalid location root.");
            }
            crate::relative(&root)?;
            for name in &location.exclude {
                systems::folder_name(name)?;
            }
        }
    }
    Ok(())
}

// ----- File name patterns -----

/// A compiled `{name}…` pattern, optionally with one `{n}` slot number.
#[derive(Debug)]
enum Matcher {
    Literal(String),
    Slot { before: String, after: String, min: u32, max: u32 },
}

impl Matcher {
    fn compile(file: &FilePattern) -> Outcome<Self> {
        let rest = file
            .pattern
            .strip_prefix("{name}")
            .ok_or("A pattern starts with {name}.")?;
        let literal = |text: &str| !text.contains(['{', '}', '/', '\\']);
        match rest.split_once("{n}") {
            Some((before, after)) => {
                let [min, max] = file.slots.ok_or("A {n} pattern needs a slot range.")?;
                if file.slot.is_some() || !literal(before) || !literal(after) || min > max || max > 999 {
                    return Err(format!("Invalid slot pattern {}.", file.pattern));
                }
                Ok(Self::Slot { before: before.into(), after: after.into(), min, max })
            }
            None => {
                if file.slots.is_some() || rest.is_empty() || !literal(rest) {
                    return Err(format!("Invalid pattern {}.", file.pattern));
                }
                Ok(Self::Literal(rest.into()))
            }
        }
    }

    /// The game name and slot number of a matching file name.
    fn matches(&self, file: &str) -> Option<(String, Option<String>)> {
        let (name, slot) = match self {
            Self::Literal(suffix) => (file.strip_suffix(suffix.as_str())?, None),
            Self::Slot { before, after, min, max } => {
                let numbered = file.strip_suffix(after.as_str())?;
                let digits = numbered.len()
                    - numbered.trim_end_matches(|c: char| c.is_ascii_digit()).len();
                let number = &numbered[numbered.len() - digits..];
                if !(1..=3).contains(&digits) || (number.len() > 1 && number.starts_with('0')) {
                    return None;
                }
                let value: u32 = number.parse().ok()?;
                if !(*min..=*max).contains(&value) {
                    return None;
                }
                let name = numbered[..numbered.len() - digits].strip_suffix(before.as_str())?;
                (name, Some(value.to_string()))
            }
        };
        (!name.is_empty() && crate::relative(name).is_ok()).then(|| (name.to_owned(), slot))
    }
}

// ----- Public request and result types -----

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SaveFamily {
    Save,
    State,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SaveKind {
    /// Battery or in-game save (SRAM).
    Save,
    /// Real-time clock data stored beside a battery save.
    Rtc,
    State,
    /// Screenshot of a save state.
    StatePreview,
    /// MinUI's record of which disc a state belongs to.
    StateDisc,
}

impl SaveKind {
    fn family(self) -> SaveFamily {
        match self {
            Self::Save | Self::Rtc => SaveFamily::Save,
            Self::State | Self::StatePreview | Self::StateDisc => SaveFamily::State,
        }
    }
    fn primary(self) -> bool {
        matches!(self, Self::Save | Self::State)
    }
}

/// How a location's folders are organized.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Layout {
    /// Files directly in the location.
    Flat,
    /// One folder per emulator core (RetroArch `sort_save*_enable`).
    PerCore,
    /// One folder per MinUI system tag, such as `GB`.
    PerTag,
    /// One `<tag>-<core>` folder per MinUI system and core.
    PerTagCore,
    /// One folder per ROM folder name, such as TortOS states.
    PerRomFolder,
    /// One folder per content folder (RetroArch `sort_save*_by_content_enable`).
    PerContentDir,
    /// Content folder, then core folder.
    PerContentDirCore,
}

/// The owner-confirmed details of the card being examined.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CardLayout {
    pub firmware: Option<Firmware>,
    pub firmware_version: Option<String>,
    pub device: Option<String>,
    pub slot: Option<CardSlot>,
    /// Card-relative ROM folder; the rule's default is used when empty.
    pub rom_root: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiscoveryRequest {
    #[serde(default)]
    pub custom: Vec<CustomMapping>,
    #[serde(default)]
    pub retroarch: Option<RetroArchConfig>,
    /// Hash matched cartridge ROMs against the bundled reference data.
    #[serde(default)]
    pub verify_roms: bool,
}

/// An owner-defined save folder, relative to the card root.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CustomMapping {
    pub id: String,
    pub root: String,
    #[serde(rename = "type")]
    pub kind: SaveFamily,
    pub layout: Layout,
    /// A catalog pattern set ID, such as `retroarch-savefile`.
    pub patterns: String,
    /// Canonical system of every file in a flat or per-core mapping.
    #[serde(default)]
    pub system: Option<String>,
    #[serde(default)]
    pub core: Option<String>,
    /// Folder or file names to skip.
    #[serde(default)]
    pub exclude: Vec<String>,
}

/// Where to find a generic RetroArch installation's settings on the card.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RetroArchConfig {
    /// Card-relative path of `retroarch.cfg`.
    pub config: String,
    /// The card's mount point on the handheld, such as `/mnt/SDCARD`.
    #[serde(default)]
    pub mount_prefix: Option<String>,
    /// Card-relative RetroArch folder that `:` paths refer to.
    #[serde(default)]
    pub app_dir: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DiscoveryStatus {
    /// At least one save folder was read.
    Scanned,
    /// The layout is known but none of its folders exist on the card.
    NoSaveFolders,
    /// Save folders exist but none could be read safely.
    Inaccessible,
    /// No save rule covers this firmware and no custom folders were given.
    Unsupported,
    /// The card has no firmware profile and no custom folders were given.
    UnknownFirmware,
    /// The rule needs settings (such as `retroarch.cfg`) that are missing.
    NeedsConfiguration,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RuleSummary {
    pub id: String,
    pub label: String,
    pub firmware: Firmware,
    pub catalog_version: String,
    pub verified_release: String,
    /// The card's firmware version matches the release the layout was checked against.
    pub release_verified: bool,
    /// The layout has been confirmed on a mounted card.
    pub card_verified: bool,
    pub sources: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LocationSource {
    Rule,
    RetroArch,
    Custom,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum LocationState {
    Found,
    Missing,
    Unreadable,
    /// A link or reparse point was refused.
    Refused,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocationReport {
    pub id: String,
    pub source: LocationSource,
    pub root: String,
    pub family: SaveFamily,
    pub layout: Layout,
    pub profile: Option<String>,
    pub subprofile: Option<String>,
    pub state: LocationState,
    pub files: usize,
    /// Entries that are not allowlisted progress files, or are nested too deeply.
    pub skipped: usize,
    pub message: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MatchStatus {
    Matched,
    Ambiguous,
    Unmatched,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum MatchMethod {
    /// The save names the ROM's launch file, extension included.
    FileName,
    /// The save names a disc of a multi-disc launch entry, extension included.
    ComponentFileName,
    /// The save names the ROM's launch file without its extension.
    Stem,
    /// The save names a disc of a multi-disc launch entry without its extension.
    ComponentStem,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MatchConfidence {
    /// One ROM by system and full filename, with a verified identity.
    High,
    /// One ROM by full filename, or by stem with a verified identity.
    Medium,
    /// One ROM by stem only.
    Low,
    None,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RomCandidate {
    /// Card-relative launch file path.
    pub path: String,
    pub system: Option<String>,
}

/// A ROM identity confirmed by hashing its bytes against the reference data.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RomIdentity {
    pub system: String,
    pub reference_name: String,
    pub sha1: String,
    pub provider: String,
    pub snapshot: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RomMatch {
    pub status: MatchStatus,
    pub method: Option<MatchMethod>,
    pub confidence: MatchConfidence,
    pub candidates: Vec<RomCandidate>,
    /// Set only for a single candidate whose bytes match the reference data.
    /// Cross-device identity must use this, never a filename.
    pub identity: Option<RomIdentity>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SaveFile {
    /// Card-relative path; unique within a discovery.
    pub path: String,
    pub location: String,
    pub source: LocationSource,
    pub profile: Option<String>,
    pub subprofile: Option<String>,
    pub kind: SaveKind,
    pub slot: Option<String>,
    /// The firmware's automatic resume slot.
    pub auto_slot: bool,
    /// The game name used by the firmware: a ROM filename or its stem.
    pub name: String,
    pub core: Option<String>,
    pub tag: Option<String>,
    pub rom_folder: Option<String>,
    pub content_folder: Option<String>,
    /// Canonical system implied by the location, when it names one.
    pub system: Option<String>,
    pub size: u64,
    pub modified_ms: Option<u64>,
    /// Files of one save or one state slot share a group.
    pub group: String,
    /// Saves and states are primary; RTC, preview and disc files are companions.
    pub primary: bool,
    pub rom: RomMatch,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum InventoryState {
    Scanned,
    Missing,
    Unreadable,
    /// No ROM folder is configured; every save stays unmatched.
    NotConfigured,
    /// No progress files were found, so ROMs were not read.
    NotScanned,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RomInventoryReport {
    pub root: Option<String>,
    pub state: InventoryState,
    pub roms: usize,
    pub verified: bool,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Discovery {
    pub status: DiscoveryStatus,
    pub catalog_version: String,
    pub rule: Option<RuleSummary>,
    pub locations: Vec<LocationReport>,
    pub files: Vec<SaveFile>,
    pub truncated: bool,
    pub rom_inventory: RomInventoryReport,
    pub warnings: Vec<String>,
    pub issues: Vec<String>,
}

// ----- Request validation -----

fn components(path: &str) -> Vec<String> {
    path.split('/').map(str::to_lowercase).collect()
}

/// Whether two card paths or names are the same apart from letter case. Every
/// saves module compares paths this way, so non-ASCII names agree everywhere.
pub(crate) fn same_path(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

fn overlaps(a: &str, b: &str) -> bool {
    components(a).iter().zip(components(b).iter()).all(|(a, b)| a == b)
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn pattern_set<'a>(catalog: &'a Catalog, id: &str) -> Outcome<&'a PatternSet> {
    catalog
        .pattern_sets
        .iter()
        .find(|set| set.id == id)
        .ok_or_else(|| format!("Unknown save pattern set {id}."))
}

/// Checks custom mappings: names, containment and overlap with each other, the
/// ROM folder, the card's metadata folder and the rule's own locations.
fn validate_custom(
    catalog: &Catalog,
    custom: &[CustomMapping],
    rom_root: Option<&str>,
    rule_roots: &[String],
) -> Outcome<()> {
    if custom.len() > MAX_CUSTOM {
        return Err(format!("Use at most {MAX_CUSTOM} custom save folders."));
    }
    let mut ids = BTreeSet::new();
    for (index, mapping) in custom.iter().enumerate() {
        let label = &mapping.id;
        if !valid_id(label) || !ids.insert(label.as_str()) {
            return Err("Each custom save folder needs a unique ID of letters, digits, - or _.".into());
        }
        crate::relative(&mapping.root).map_err(|error| format!("{label}: {error}"))?;
        if mapping.root.split('/').count() > 8 || denied(&mapping.root) {
            return Err(format!("{label}: this folder cannot hold saves ROMnomicon reads."));
        }
        if matches!(mapping.layout, Layout::PerContentDir | Layout::PerContentDirCore) {
            return Err(format!("{label}: content-folder layouts come from RetroArch settings only."));
        }
        let set = pattern_set(catalog, &mapping.patterns).map_err(|error| format!("{label}: {error}"))?;
        if set.family != mapping.kind {
            return Err(format!("{label}: the file patterns do not match the folder type."));
        }
        if let Some(system) = &mapping.system {
            if !systems::system_options().iter().any(|known| &known.id == system) {
                return Err(format!("{label}: unknown system {system}."));
            }
        }
        if let Some(core) = &mapping.core {
            systems::folder_name(core).map_err(|error| format!("{label}: {error}"))?;
        }
        if mapping.exclude.len() > 64 {
            return Err(format!("{label}: too many exclusions."));
        }
        for name in &mapping.exclude {
            systems::folder_name(name).map_err(|error| format!("{label}: {error}"))?;
        }
        if rom_root.is_some_and(|roms| overlaps(roms, &mapping.root)) {
            return Err(format!("{label}: a save folder cannot overlap the ROM folder."));
        }
        if rule_roots.iter().any(|root| overlaps(root, &mapping.root)) {
            return Err(format!("{label}: the firmware rule already reads this folder or one around it."));
        }
        if let Some(other) = custom[..index].iter().find(|other| overlaps(&other.root, &mapping.root)) {
            return Err(format!("{label}: overlaps the custom save folder {}.", other.id));
        }
    }
    Ok(())
}

fn validate_retroarch(config: &RetroArchConfig) -> Outcome<()> {
    crate::relative(&config.config)?;
    if !config.config.to_ascii_lowercase().ends_with(".cfg") || denied(&config.config) {
        return Err("Choose the card's retroarch.cfg file.".into());
    }
    if let Some(prefix) = &config.mount_prefix {
        let inner = prefix.strip_prefix('/').ok_or("The mount prefix is an absolute device path, such as /mnt/SDCARD.")?;
        crate::relative(inner).map_err(|_| "The mount prefix is an absolute device path, such as /mnt/SDCARD.")?;
    }
    if let Some(dir) = &config.app_dir {
        crate::relative(dir)?;
    }
    Ok(())
}

// ----- Locations -----

#[derive(Clone, Debug, PartialEq, Eq)]
enum Constraint {
    None,
    Tag(String),
    RomFolder(String),
    System(String),
    ContentDir(String),
}

struct Location<'a> {
    id: String,
    source: LocationSource,
    root: String,
    layout: Layout,
    set: &'a PatternSet,
    profile: Option<String>,
    subprofile: Option<String>,
    exclude: Vec<String>,
    system: Option<String>,
    core: Option<String>,
}

fn select_rule<'a>(catalog: &'a Catalog, card: &CardLayout, warnings: &mut Vec<String>) -> Option<(&'a Rule, bool)> {
    let firmware = card.firmware?;
    let candidates = catalog
        .rules
        .iter()
        .filter(|rule| {
            rule.firmware == firmware
                && rule.device.as_ref().is_none_or(|device| card.device.as_ref() == Some(device))
                && rule.slot.is_none_or(|slot| card.slot == Some(slot))
        })
        .collect::<Vec<_>>();
    let version = card.firmware_version.as_deref();
    if let Some(rule) = candidates.iter().find(|rule| {
        version.is_some_and(|version| rule.releases.iter().any(|prefix| version.starts_with(prefix.as_str())))
    }) {
        return Some((rule, true));
    }
    let rule = candidates.first()?;
    if !rule.releases.is_empty() {
        warnings.push(match version {
            Some(version) => format!(
                "{} save folders were checked against {}. This card reports {version}, so the layout is unverified for it.",
                rule.label, rule.verified_release
            ),
            None => format!(
                "The card has no firmware version, so the {} save layout (checked against {}) is unverified for it.",
                rule.label, rule.verified_release
            ),
        });
    }
    Some((rule, false))
}

fn present_dir(root: &Path, path: &str, issues: &mut Vec<String>) -> bool {
    match native::entry_under(root, path) {
        Ok(found) => found == Some(Entry::Dir),
        Err(issue) => {
            issues.push(issue);
            false
        }
    }
}

fn rule_locations<'a>(
    catalog: &'a Catalog,
    rule: &'a Rule,
    root: &Path,
    warnings: &mut Vec<String>,
    issues: &mut Vec<String>,
) -> Outcome<Vec<Location<'a>>> {
    // Profiles that exist decide the role of the active profile; they are never combined.
    let mut profiles = Vec::new();
    for profile in &rule.profiles {
        let roles = profile
            .roles
            .iter()
            .filter(|role| present_dir(root, &role.when_present, issues))
            .map(|role| role.role.clone())
            .collect::<Vec<_>>();
        let subprofile = if profile.inactive {
            Some("inactive".to_owned())
        } else {
            match roles.as_slice() {
                [role] => Some(role.clone()),
                [] => None,
                _ => {
                    warnings.push(format!("{} {AMBIGUOUS_PROFILE}", rule.label));
                    None
                }
            }
        };
        profiles.push((profile, subprofile));
    }
    let mut locations = Vec::new();
    for location in &rule.locations {
        let set = pattern_set(catalog, &location.patterns)?;
        let make = |root: String, profile: Option<String>, subprofile: Option<String>| Location {
            id: match &profile {
                Some(profile) => format!("{}:{}:{profile}", rule.id, location.id),
                None => format!("{}:{}", rule.id, location.id),
            },
            source: LocationSource::Rule,
            root,
            layout: location.layout,
            set,
            profile,
            subprofile,
            exclude: location.exclude.clone(),
            system: None,
            core: None,
        };
        match location.root.strip_prefix("{profile}/") {
            Some(rest) => {
                for (profile, subprofile) in &profiles {
                    locations.push(make(format!("{}/{rest}", profile.path), Some(profile.id.clone()), subprofile.clone()));
                }
            }
            None => locations.push(make(location.root.clone(), location.profile.clone(), None)),
        }
    }
    Ok(locations)
}

/// Reads only the allowlisted keys of a `retroarch.cfg`.
fn retroarch_settings(text: &str) -> BTreeMap<&'static str, String> {
    let mut settings = BTreeMap::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let Some(key) = RETROARCH_KEYS.iter().find(|known| **known == key.trim()) else {
            continue;
        };
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|inner| inner.strip_suffix('"'))
            .unwrap_or(value);
        settings.insert(*key, value.to_owned());
    }
    settings
}

/// Maps a RetroArch directory value to a card-relative path, or explains why not.
fn retroarch_dir(value: &str, config: &RetroArchConfig) -> Result<String, String> {
    if value.contains('\\') {
        return Err(format!("{value} is not a handheld path."));
    }
    let relative = if let Some(rest) = value.strip_prefix(':') {
        let dir = config
            .app_dir
            .as_ref()
            .ok_or_else(|| format!("{value} is relative to the RetroArch folder; name that folder to use it."))?;
        format!("{dir}/{}", rest.trim_start_matches('/'))
    } else if value.starts_with('/') {
        let prefix = config
            .mount_prefix
            .as_ref()
            .ok_or_else(|| format!("{value} is a device path; give the card's mount point to use it."))?;
        value
            .strip_prefix(prefix.as_str())
            .and_then(|rest| rest.strip_prefix('/'))
            .ok_or_else(|| format!("{value} is not on this card."))?
            .to_owned()
    } else {
        return Err(format!("{value} cannot be located on the card."));
    };
    let relative = relative
        .split('/')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    crate::relative(&relative).map_err(|_| format!("{value} is not a safe folder on this card."))?;
    if denied(&relative) {
        return Err(format!("{value} is not a save folder ROMnomicon reads."));
    }
    Ok(relative)
}

fn retroarch_locations<'a>(
    catalog: &'a Catalog,
    root: &Path,
    config: &RetroArchConfig,
    warnings: &mut Vec<String>,
) -> Result<Vec<Location<'a>>, String> {
    let bytes = native::read_under(root, &config.config, MAX_CONFIG)?
        .ok_or_else(|| format!("{} was not found on the card.", config.config))?;
    let settings = retroarch_settings(&String::from_utf8_lossy(&bytes));
    let flag = |key: &str, default: bool, warnings: &mut Vec<String>| match settings.get(key).map(String::as_str) {
        Some("true") => true,
        Some("false") => false,
        _ => {
            warnings.push(format!("{key} is not set; RetroArch's default ({default}) was assumed."));
            default
        }
    };
    let mut locations = Vec::new();
    for (family, directory, sort_core, sort_content, in_content, set, label) in [
        (SaveFamily::Save, "savefile_directory", "sort_savefiles_enable", "sort_savefiles_by_content_enable", "savefiles_in_content_dir", "retroarch-savefile", "saves"),
        (SaveFamily::State, "savestate_directory", "sort_savestates_enable", "sort_savestates_by_content_enable", "savestates_in_content_dir", "retroarch-savestate", "states"),
    ] {
        let in_content = flag(in_content, false, warnings);
        let value = settings.get(directory).map(String::as_str).unwrap_or_default();
        if in_content || value.is_empty() || value == "default" {
            warnings.push(format!("RetroArch keeps {label} beside the ROMs on this card; those are not discovered."));
            continue;
        }
        let relative = match retroarch_dir(value, config) {
            Ok(relative) => relative,
            Err(reason) => {
                warnings.push(format!("RetroArch {label} folder: {reason}"));
                continue;
            }
        };
        let layout = match (flag(sort_content, false, warnings), flag(sort_core, true, warnings)) {
            (false, false) => Layout::Flat,
            (false, true) => Layout::PerCore,
            (true, false) => Layout::PerContentDir,
            (true, true) => Layout::PerContentDirCore,
        };
        let set = pattern_set(catalog, set)?;
        debug_assert_eq!(set.family, family);
        locations.push(Location {
            id: format!("retroarch:{label}"),
            source: LocationSource::RetroArch,
            root: relative,
            layout,
            set,
            profile: None,
            subprofile: None,
            exclude: Vec::new(),
            system: None,
            core: None,
        });
    }
    if locations.is_empty() {
        return Err("retroarch.cfg names no save or state folder ROMnomicon can read.".into());
    }
    Ok(locations)
}

// ----- Scanning -----

enum Child {
    File { name: String, size: u64, modified_ms: Option<u64> },
    Dir(String),
    Skipped,
}

struct Scan<'c> {
    root: &'c Path,
    /// The folder mappings when the scan started.
    mappings: crate::FolderMappings,
    check: &'c dyn Fn() -> Outcome<()>,
    files: Vec<SaveFile>,
    issues: Vec<String>,
    truncated: bool,
}

impl Scan<'_> {
    /// Lists one folder without following links. Unsafe or unnamed entries are skipped.
    fn list(&mut self, relative: &str, skipped: &mut usize) -> Outcome<Vec<Child>> {
        (self.check)()?;
        let path = self.root.join(crate::relative(relative)?);
        let mut children = Vec::new();
        for item in fs::read_dir(path).map_err(|error| format!("{relative}: {}", native::describe(error)))? {
            (self.check)()?;
            let item = item.map_err(|error| format!("{relative}: {}", native::describe(error)))?;
            let Some(name) = item.file_name().to_str().map(str::to_owned) else {
                *skipped += 1;
                continue;
            };
            let meta = fs::symlink_metadata(item.path()).map_err(|error| format!("{relative}/{name}: {}", native::describe(error)))?;
            children.push(if native::is_link(&meta) {
                self.issues.push(format!("{relative}/{name}: {}", native::LINK_SKIPPED));
                Child::Skipped
            } else if crate::relative(&name).is_err() {
                Child::Skipped
            } else if meta.is_dir() {
                Child::Dir(name)
            } else if meta.is_file() {
                Child::File { name, size: meta.len(), modified_ms: modified_ms(&meta) }
            } else {
                Child::Skipped
            });
        }
        Ok(children)
    }

    fn location(&mut self, location: &Location<'_>) -> Outcome<LocationReport> {
        let mut report = LocationReport {
            id: location.id.clone(),
            source: location.source,
            root: location.root.clone(),
            family: location.set.family,
            layout: location.layout,
            profile: location.profile.clone(),
            subprofile: location.subprofile.clone(),
            state: LocationState::Missing,
            files: 0,
            skipped: 0,
            message: None,
        };
        (self.check)()?;
        match native::entry_under(self.root, &location.root) {
            Ok(None) => return Ok(report),
            Ok(Some(Entry::Dir)) => {}
            Ok(Some(_)) => {
                report.state = LocationState::Unreadable;
                report.message = Some(format!("{}: expected a folder.", location.root));
                return Ok(report);
            }
            Err(issue) => {
                (self.check)()?;
                report.state = if issue.ends_with(native::LINK_SKIPPED) {
                    LocationState::Refused
                } else {
                    LocationState::Unreadable
                };
                report.message = Some(issue);
                return Ok(report);
            }
        }
        let before = self.files.len();
        match self.walk(location, &mut report.skipped) {
            Ok(()) => report.state = LocationState::Found,
            Err(issue) => {
                (self.check)()?;
                self.files.truncate(before);
                report.state = LocationState::Unreadable;
                report.message = Some(issue);
            }
        }
        report.files = self.files.len() - before;
        Ok(report)
    }

    fn walk(&mut self, location: &Location<'_>, skipped: &mut usize) -> Outcome<()> {
        let excluded = |name: &str| {
            location.exclude.iter().any(|skip| skip.eq_ignore_ascii_case(name))
                || DENIED.iter().any(|deny| deny.eq_ignore_ascii_case(name))
        };
        let depth = match location.layout {
            Layout::Flat => 0,
            Layout::PerContentDirCore => 2,
            _ => 1,
        };
        let mut queue = vec![(location.root.clone(), Vec::<String>::new())];
        while let Some((relative, folders)) = queue.pop() {
            for child in self.list(&relative, skipped)? {
                match child {
                    Child::Dir(name) if folders.len() < depth && !excluded(&name) => {
                        let mut next = folders.clone();
                        next.push(name.clone());
                        queue.push((format!("{relative}/{name}"), next));
                    }
                    Child::File { name, size, modified_ms } if folders.len() == depth && !excluded(&name) => {
                        if !self.file(location, &folders, &relative, &name, size, modified_ms) {
                            *skipped += 1;
                        }
                    }
                    _ => *skipped += 1,
                }
                if self.truncated {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// Records an allowlisted file. Returns false when the name matches no pattern.
    fn file(
        &mut self,
        location: &Location<'_>,
        folders: &[String],
        relative: &str,
        file: &str,
        size: u64,
        modified_ms: Option<u64>,
    ) -> bool {
        let Some((pattern, (name, slot))) =
            location.set.files.iter().find_map(|pattern| Some((pattern, pattern.matches(file)?)))
        else {
            return false;
        };
        let folder = folders.first().cloned();
        let (mut core, mut tag, mut rom_folder, mut content_folder) = (None, None, None, None);
        match location.layout {
            Layout::Flat => {}
            Layout::PerCore => core = folder,
            Layout::PerTag => tag = folder,
            Layout::PerTagCore => {
                let Some((found_tag, found_core)) = folder.as_deref().and_then(|folder| folder.split_once('-')) else {
                    return false;
                };
                if found_tag.is_empty() || found_core.is_empty() {
                    return false;
                }
                tag = Some(found_tag.to_owned());
                core = Some(found_core.to_owned());
            }
            Layout::PerRomFolder => rom_folder = folder,
            Layout::PerContentDir => content_folder = folder,
            Layout::PerContentDirCore => {
                content_folder = folder;
                core = folders.get(1).cloned();
            }
        }
        if location.core.is_some() && core.is_none() {
            core.clone_from(&location.core);
        }
        let system = location
            .system
            .clone()
            .or_else(|| tag.as_deref().and_then(|tag| systems::system_for_tag(tag).map(str::to_owned)))
            .or_else(|| {
                rom_folder
                    .as_deref()
                    .or(content_folder.as_deref())
                    .and_then(|folder| crate::mapped_system(folder, &self.mappings))
            });
        let kind = pattern.kind;
        // Without a tag or ROM folder, the location keeps same-named files of two
        // flat or per-core folders apart.
        let folder_key = tag
            .clone()
            .or(rom_folder.clone())
            .or(content_folder.clone())
            .unwrap_or_else(|| location.id.clone());
        let group = format!(
            "{}|{:?}|{folder_key}|{}|{name}|{}",
            location.profile.as_deref().unwrap_or("-"),
            kind.family(),
            core.as_deref().unwrap_or("-"),
            slot.as_deref().unwrap_or("-"),
        );
        self.files.push(SaveFile {
            path: format!("{relative}/{file}"),
            location: location.id.clone(),
            source: location.source,
            profile: location.profile.clone(),
            subprofile: location.subprofile.clone(),
            kind,
            slot,
            auto_slot: pattern.auto,
            name,
            core,
            tag,
            rom_folder,
            content_folder,
            system,
            size,
            modified_ms,
            group,
            primary: kind.primary(),
            rom: unmatched(None),
        });
        if self.files.len() >= MAX_FILES {
            self.truncated = true;
        }
        true
    }
}

/// A companion without a core (such as a MinUI preview, kept per tag) joins the
/// group of the one primary with the same profile, folder, name and slot.
fn attach_companions(files: &mut [SaveFile]) {
    let base = |group: &str| {
        let parts = group.split('|').collect::<Vec<_>>();
        (parts.len() == 6).then(|| format!("{}|{}|{}|{}|{}", parts[0], parts[1], parts[2], parts[4], parts[5]))
    };
    let mut primaries = BTreeMap::<String, BTreeSet<String>>::new();
    for file in files.iter().filter(|file| file.primary) {
        if let Some(key) = base(&file.group) {
            primaries.entry(key).or_default().insert(file.group.clone());
        }
    }
    for file in files.iter_mut().filter(|file| !file.primary && file.core.is_none()) {
        if let Some(groups) = base(&file.group).and_then(|key| primaries.get(&key)) {
            if let [group] = groups.iter().collect::<Vec<_>>().as_slice() {
                file.group = (*group).clone();
            }
        }
    }
}

// ----- ROM matching -----

struct CardRom {
    /// Card-relative launch file path.
    path: String,
    /// Launch file path relative to the ROM folder.
    launch: String,
    system: Option<String>,
    top: String,
    parent: String,
    /// File name, stem and whether the name belongs to a disc component.
    names: Vec<(String, String, bool)>,
}

/// A file's modification time in milliseconds since the Unix epoch.
pub(crate) fn modified_ms(meta: &fs::Metadata) -> Option<u64> {
    meta.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map(|elapsed| elapsed.as_millis() as u64)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

fn extension(name: &str) -> String {
    name.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()).unwrap_or_default()
}

fn unmatched(note: Option<String>) -> RomMatch {
    RomMatch {
        status: MatchStatus::Unmatched,
        method: None,
        confidence: MatchConfidence::None,
        candidates: Vec::new(),
        identity: None,
        note,
    }
}

/// Reads the card's ROM folder with the shared inventory walker, which skips
/// save, state and other protected folders and refuses links.
fn scan_roms(
    root: &Path,
    rom_root: Option<&str>,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<(RomInventoryReport, Vec<CardRom>)> {
    let mut report = RomInventoryReport {
        root: rom_root.map(str::to_owned),
        state: InventoryState::NotConfigured,
        roms: 0,
        verified: false,
        issues: Vec::new(),
    };
    let Some(rom_root) = rom_root else {
        return Ok((report, Vec::new()));
    };
    match native::entry_under(root, rom_root) {
        Ok(Some(Entry::Dir)) => {}
        Ok(None) => {
            report.state = InventoryState::Missing;
            return Ok((report, Vec::new()));
        }
        Ok(Some(_)) => {
            report.state = InventoryState::Unreadable;
            report.issues.push(format!("{rom_root}: expected a folder."));
            return Ok((report, Vec::new()));
        }
        Err(issue) => {
            check()?;
            report.state = InventoryState::Unreadable;
            report.issues.push(issue);
            return Ok((report, Vec::new()));
        }
    }
    let base = root.join(crate::relative(rom_root)?);
    let scanned = (|| {
        let _parents = native::lock_path(&base)?;
        let mut inventory = crate::Inventory::default();
        crate::walk_with(&base, "", &mut inventory, 0, false, check)?;
        crate::group_entries(
            &base,
            &mut inventory,
            &|path: &str| Ok(path.to_owned()),
            &|path: &str| systems::known_extension(&extension(path)),
            check,
        )?;
        Ok::<_, String>(inventory)
    })();
    let inventory = match scanned {
        Ok(inventory) => inventory,
        Err(issue) => {
            check()?;
            report.state = InventoryState::Unreadable;
            report.issues.push(issue);
            return Ok((report, Vec::new()));
        }
    };
    let mappings = crate::active_mappings();
    let mut roms = Vec::new();
    for entry in inventory.entries.values() {
        let Some((top, _)) = entry.path.split_once('/') else {
            continue;
        };
        let parent = entry.path.rsplit('/').nth(1).unwrap_or(top).to_owned();
        let names = entry
            .files
            .iter()
            .filter(|file| *file == &entry.path || DISC_COMPONENTS.contains(&extension(file).as_str()))
            .map(|file| {
                let name = file_name(file);
                (name.to_owned(), stem(name).to_owned(), file != &entry.path)
            })
            .collect();
        roms.push(CardRom {
            path: format!("{rom_root}/{}", entry.path),
            launch: entry.path.clone(),
            system: crate::mapped_system(top, &mappings),
            top: top.to_owned(),
            parent,
            names,
        });
    }
    report.state = InventoryState::Scanned;
    report.roms = roms.len();
    report.issues.extend(inventory.issues);
    Ok((report, roms))
}

fn constraint(file: &SaveFile) -> Constraint {
    if let Some(folder) = &file.rom_folder {
        Constraint::RomFolder(folder.clone())
    } else if let Some(tag) = &file.tag {
        Constraint::Tag(tag.clone())
    } else if let Some(folder) = &file.content_folder {
        Constraint::ContentDir(folder.clone())
    } else if let Some(system) = &file.system {
        Constraint::System(system.clone())
    } else {
        Constraint::None
    }
}

fn allowed(rom: &CardRom, constraint: &Constraint) -> bool {
    match constraint {
        Constraint::None => true,
        Constraint::Tag(tag) => systems::folder_tag(&rom.top).is_some_and(|found| found.eq_ignore_ascii_case(tag)),
        Constraint::RomFolder(folder) => rom.top.eq_ignore_ascii_case(folder),
        Constraint::ContentDir(folder) => rom.parent.eq_ignore_ascii_case(folder),
        Constraint::System(system) => rom.system.as_deref() == Some(system),
    }
}

fn candidates<'r>(roms: &'r [CardRom], naming: Naming, name: &str, constraint: &Constraint) -> Vec<(&'r CardRom, MatchMethod)> {
    roms.iter()
        .filter(|rom| allowed(rom, constraint))
        .filter_map(|rom| {
            rom.names
                .iter()
                .filter_map(|(file, file_stem, component)| {
                    let method = match (naming, component) {
                        (Naming::FileName, false) if file == name => MatchMethod::FileName,
                        (Naming::FileName, true) if file == name => MatchMethod::ComponentFileName,
                        (Naming::Stem, false) if file_stem == name => MatchMethod::Stem,
                        (Naming::Stem, true) if file_stem == name => MatchMethod::ComponentStem,
                        _ => return None,
                    };
                    Some(method)
                })
                .min()
                .map(|method| (rom, method))
        })
        .collect()
}

/// Hashes a cartridge ROM and looks it up in the reference data.
fn verify(
    root: &Path,
    rom_root: &str,
    rom: &CardRom,
    reference: &Reference,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<Result<RomIdentity, String>> {
    let Some(system) = rom.system.as_deref() else {
        return Ok(Err("The ROM's system is unknown, so its identity was not checked.".into()));
    };
    if crate::fingerprint::lookup_format(system, Path::new(&rom.launch)) != Some("rom") {
        return Ok(Err("Only cartridge ROMs are checked against the reference data.".into()));
    }
    let base = root.join(crate::relative(rom_root)?);
    let opened = crate::read_relative(&base, &rom.launch);
    let (_guards, mut file) = match opened {
        Ok(opened) => opened,
        Err(issue) => {
            check()?;
            return Ok(Err(issue));
        }
    };
    if file.metadata().map_err(native::describe)?.len() > MAX_VERIFY_BYTES {
        return Ok(Err("The ROM is too large to check.".into()));
    }
    let hashes = match crate::fingerprint::read(&mut file, &|| check()) {
        Ok(hashes) => hashes,
        Err(issue) => {
            check()?;
            return Ok(Err(issue));
        }
    };
    let mut found = reference.lookup(system, &hashes)?;
    if found.is_empty() && system == "nes" {
        if let Some(body) = crate::fingerprint::ines_body(&mut file, &|| check())? {
            found = reference.lookup(system, &body)?;
        }
    }
    Ok(match found.as_slice() {
        [(name, true)] => Ok(RomIdentity {
            system: system.to_owned(),
            reference_name: name.clone(),
            sha1: hashes.sha1,
            provider: reference.info.provider.clone(),
            snapshot: reference.info.snapshot.clone(),
        }),
        [] => Err("The ROM does not match the reference data.".into()),
        _ => Err("The ROM matches more than one reference entry.".into()),
    })
}

fn match_files(
    files: &mut [SaveFile],
    roms: &[CardRom],
    namings: &BTreeMap<String, Naming>,
    verifier: &mut dyn FnMut(&CardRom) -> Outcome<Result<RomIdentity, String>>,
    inventory: InventoryState,
) -> Outcome<()> {
    let mut identities = BTreeMap::<String, Result<RomIdentity, String>>::new();
    for file in files.iter_mut() {
        if inventory != InventoryState::Scanned {
            file.rom = unmatched(Some("The card's ROM folder was not read, so this save is unmatched.".into()));
            continue;
        }
        let naming = namings.get(&file.location).copied().unwrap_or(Naming::Stem);
        let found = candidates(roms, naming, &file.name, &constraint(file));
        file.rom = match found.as_slice() {
            [] => unmatched(None),
            [(rom, method)] => {
                let identity = match identities.get(&rom.path) {
                    Some(known) => known.clone(),
                    None => {
                        let checked = verifier(rom)?;
                        identities.insert(rom.path.clone(), checked.clone());
                        checked
                    }
                };
                let exact = matches!(method, MatchMethod::FileName | MatchMethod::ComponentFileName);
                let confidence = match (identity.is_ok(), exact) {
                    (true, true) => MatchConfidence::High,
                    (true, false) | (false, true) => MatchConfidence::Medium,
                    (false, false) => MatchConfidence::Low,
                };
                RomMatch {
                    status: MatchStatus::Matched,
                    method: Some(*method),
                    confidence,
                    candidates: vec![RomCandidate { path: rom.path.clone(), system: rom.system.clone() }],
                    note: identity.as_ref().err().cloned(),
                    identity: identity.ok(),
                }
            }
            several => RomMatch {
                status: MatchStatus::Ambiguous,
                method: None,
                confidence: MatchConfidence::None,
                candidates: several
                    .iter()
                    .map(|(rom, _)| RomCandidate { path: rom.path.clone(), system: rom.system.clone() })
                    .collect(),
                identity: None,
                note: Some("More than one ROM on the card fits this save; choose one manually.".into()),
            },
        };
    }
    Ok(())
}

// ----- Entry point -----

/// Refuses device namespaces, network paths and links: discovery reads a mounted
/// volume through its drive letter only, never a raw partition.
fn check_root(root: &Path) -> Outcome<()> {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if !matches!(root.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
        {
            return Err("Save discovery reads a mounted drive, not a device or network path.".into());
        }
    }
    #[cfg(not(windows))]
    if !root.is_absolute() {
        return Err("Save discovery reads a mounted drive.".into());
    }
    let meta = fs::symlink_metadata(root).map_err(|_| "The SD card is unavailable. Reconnect it and try again.")?;
    if native::is_link(&meta) || !meta.is_dir() {
        return Err("The SD card root is not a real folder.".into());
    }
    Ok(())
}

/// Discovers progress files on the mounted card at `root`. `check` is called
/// between disk operations so the caller can cancel or detect a removed card;
/// its error ends discovery without a result. With `request.verify_roms`, matched
/// cartridge ROMs are hashed against `reference`.
pub fn discover(
    root: &Path,
    card: &CardLayout,
    request: &DiscoveryRequest,
    reference: Option<&Reference>,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<Discovery> {
    discover_with(catalog(), root, card, request, reference, check).map(|(discovery, _)| discovery)
}

/// Discovery plus the resolved locations it read, for writers that must derive
/// destination paths from the same validated rule or custom mapping.
pub(crate) fn discover_detailed(
    root: &Path,
    card: &CardLayout,
    request: &DiscoveryRequest,
    reference: Option<&Reference>,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<(Discovery, Vec<LocationInfo>)> {
    discover_with(catalog(), root, card, request, reference, check)
}

fn discover_with(
    catalog: &Catalog,
    root: &Path,
    card: &CardLayout,
    request: &DiscoveryRequest,
    reference: Option<&Reference>,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<(Discovery, Vec<LocationInfo>)> {
    check_root(root)?;
    check()?;
    if let Some(config) = &request.retroarch {
        validate_retroarch(config)?;
    }
    let mut warnings = Vec::new();
    let mut issues = Vec::new();
    let selected = select_rule(catalog, card, &mut warnings);
    let rom_root = card
        .rom_root
        .clone()
        .filter(|root| !root.is_empty())
        .or_else(|| selected.and_then(|(rule, _)| rule.rom_root.clone()));
    if let Some(rom_root) = &rom_root {
        crate::relative(rom_root)?;
    }
    let mut status = None;
    let mut locations = Vec::new();
    match selected {
        Some((rule, _)) if rule.retroarch => match &request.retroarch {
            Some(config) => match retroarch_locations(catalog, root, config, &mut warnings) {
                Ok(found) => locations = found,
                Err(issue) => {
                    check()?;
                    issues.push(issue);
                    status = Some(DiscoveryStatus::NeedsConfiguration);
                }
            },
            None => status = Some(DiscoveryStatus::NeedsConfiguration),
        },
        Some((rule, _)) => locations = rule_locations(catalog, rule, root, &mut warnings, &mut issues)?,
        None if card.firmware.is_none() => status = Some(DiscoveryStatus::UnknownFirmware),
        None => status = Some(DiscoveryStatus::Unsupported),
    }
    if let Some((rule, _)) = selected {
        warnings.extend(rule.limits.iter().cloned());
    } else if card.firmware.is_some() {
        warnings.push("No save layout is verified for this firmware yet. Custom save folders can still be read.".into());
    }
    let rule_roots = locations.iter().map(|location| location.root.clone()).collect::<Vec<_>>();
    validate_custom(catalog, &request.custom, rom_root.as_deref(), &rule_roots)?;
    for mapping in &request.custom {
        locations.push(Location {
            id: format!("custom:{}", mapping.id),
            source: LocationSource::Custom,
            root: mapping.root.clone(),
            layout: mapping.layout,
            set: pattern_set(catalog, &mapping.patterns)?,
            profile: None,
            subprofile: None,
            exclude: mapping.exclude.clone(),
            system: mapping.system.clone(),
            core: mapping.core.clone(),
        });
    }
    let mut scan = Scan {
        root,
        mappings: crate::active_mappings(),
        check,
        files: Vec::new(),
        issues: Vec::new(),
        truncated: false,
    };
    let mut reports = Vec::new();
    for location in &locations {
        if scan.truncated {
            break;
        }
        reports.push(scan.location(location)?);
    }
    check()?;
    issues.append(&mut scan.issues);
    let found = reports.iter().any(|report| report.state == LocationState::Found);
    let blocked = reports
        .iter()
        .any(|report| matches!(report.state, LocationState::Unreadable | LocationState::Refused));
    let status = if found {
        DiscoveryStatus::Scanned
    } else if blocked {
        DiscoveryStatus::Inaccessible
    } else {
        status.unwrap_or(DiscoveryStatus::NoSaveFolders)
    };
    if scan.truncated {
        issues.push(format!("Discovery stopped after {MAX_FILES} files; the results are incomplete."));
    }
    let mut files = scan.files;
    attach_companions(&mut files);
    let rom_inventory = if files.is_empty() {
        RomInventoryReport {
            root: rom_root.clone(),
            state: InventoryState::NotScanned,
            roms: 0,
            verified: false,
            issues: Vec::new(),
        }
    } else {
        let (mut report, roms) = scan_roms(root, rom_root.as_deref(), check)?;
        let namings = locations
            .iter()
            .map(|location| (location.id.clone(), location.set.name))
            .collect::<BTreeMap<_, _>>();
        let verifying = request.verify_roms.then_some(reference).flatten();
        if request.verify_roms && reference.is_none() {
            report.issues.push("Reference data is unavailable, so ROM identities were not checked.".into());
        }
        report.verified = verifying.is_some();
        let rom_root_value = rom_root.clone().unwrap_or_default();
        let mut verifier = |rom: &CardRom| match verifying {
            Some(reference) => verify(root, &rom_root_value, rom, reference, check),
            None => Ok(Err("ROM identity was not checked.".to_owned())),
        };
        match_files(&mut files, &roms, &namings, &mut verifier, report.state)?;
        report
    };
    check()?;
    files.sort_by(|a, b| a.path.cmp(&b.path));
    let infos = locations
        .iter()
        .map(|location| LocationInfo {
            id: location.id.clone(),
            root: location.root.clone(),
            layout: location.layout,
            patterns: location.set.id.clone(),
            naming: location.set.name,
            family: location.set.family,
            profile: location.profile.clone(),
            subprofile: location.subprofile.clone(),
            core: location.core.clone(),
            system: location.system.clone(),
        })
        .collect();
    let discovery = Discovery {
        status,
        catalog_version: catalog.catalog_version.clone(),
        rule: selected.map(|(rule, release_verified)| RuleSummary {
            id: rule.id.clone(),
            label: rule.label.clone(),
            firmware: rule.firmware,
            catalog_version: catalog.catalog_version.clone(),
            verified_release: rule.verified_release.clone(),
            release_verified,
            card_verified: rule.card_verified,
            sources: rule
                .sources
                .iter()
                .chain(
                    rule.locations
                        .iter()
                        .filter_map(|location| pattern_set(catalog, &location.patterns).ok())
                        .flat_map(|set| set.sources.iter()),
                )
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
        }),
        locations: reports,
        files,
        truncated: scan.truncated,
        rom_inventory,
        warnings,
        issues,
    };
    Ok((discovery, infos))
}

// ----- Helpers for restore (paths come from the same validated rules) -----

/// A location as discovery resolved it, with its pattern set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LocationInfo {
    pub id: String,
    pub root: String,
    pub layout: Layout,
    pub patterns: String,
    pub naming: Naming,
    pub family: SaveFamily,
    pub profile: Option<String>,
    pub subprofile: Option<String>,
    /// A custom mapping's fixed core.
    pub core: Option<String>,
    /// A custom mapping's fixed system.
    pub system: Option<String>,
}

impl LocationInfo {
    /// Folder levels between the location root and its files.
    pub(crate) fn depth(&self) -> usize {
        match self.layout {
            Layout::Flat => 0,
            Layout::PerContentDirCore => 2,
            _ => 1,
        }
    }
}

/// What a file name means in a pattern set: kind, game name, slot and auto slot.
pub(crate) fn match_pattern(set_id: &str, file: &str) -> Option<(SaveKind, String, Option<String>, bool)> {
    let set = pattern_set(catalog(), set_id).ok()?;
    set.files.iter().find_map(|pattern| {
        let (name, slot) = pattern.matches(file)?;
        Some((pattern.kind, name, slot, pattern.auto))
    })
}

/// The catalog pattern set and naming of a rule or RetroArch location ID as a
/// backup recorded it. Custom mappings are not recorded, so they return `None`.
pub(crate) fn recorded_patterns(location_id: &str) -> Option<(String, Naming)> {
    let catalog = catalog();
    let set_id = match location_id.split(':').collect::<Vec<_>>().as_slice() {
        ["custom", ..] => return None,
        ["retroarch", "saves"] => "retroarch-savefile".to_owned(),
        ["retroarch", "states"] => "retroarch-savestate".to_owned(),
        [rule, location] | [rule, location, _] => {
            let rule = catalog.rules.iter().find(|found| found.id == *rule)?;
            rule.locations.iter().find(|found| found.id == *location)?.patterns.clone()
        }
        _ => return None,
    };
    let set = pattern_set(catalog, &set_id).ok()?;
    Some((set.id.clone(), set.name))
}

/// The label of a catalog rule, when it exists.
pub(crate) fn rule_label(rule_id: &str) -> Option<String> {
    catalog().rules.iter().find(|rule| rule.id == rule_id).map(|rule| rule.label.clone())
}

/// A ROM on a card of one system, with its verified identity or the reason it has none.
#[derive(Clone, Debug)]
pub(crate) struct VerifiedRom {
    /// Card-relative launch file path.
    pub path: String,
    pub top: String,
    pub parent: String,
    pub system: Option<String>,
    pub identity: Result<RomIdentity, String>,
}

/// Hashes every cartridge ROM of `system` in the card's ROM folder against the
/// reference data. Read-only. The inner `Err` explains why the ROM folder
/// could not be read; the outer one ends the job (cancelled or card removed).
pub(crate) fn verified_roms(
    root: &Path,
    card: &CardLayout,
    system: &str,
    reference: &Reference,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<Result<Vec<VerifiedRom>, String>> {
    let Some(rom_root) = card
        .rom_root
        .clone()
        .filter(|root| !root.is_empty())
        .or_else(|| select_rule(catalog(), card, &mut Vec::new()).and_then(|(rule, _)| rule.rom_root.clone()))
    else {
        return Ok(Err("The destination card has no ROM folder configured, so its ROMs cannot be checked.".into()));
    };
    if crate::relative(&rom_root).is_err() {
        return Ok(Err("The destination card's ROM folder is not a safe folder.".into()));
    }
    let (report, roms) = scan_roms(root, Some(&rom_root), check)?;
    if report.state != InventoryState::Scanned {
        return Ok(Err(report
            .issues
            .first()
            .cloned()
            .unwrap_or_else(|| "The destination card's ROM folder could not be read.".into())));
    }
    let mut found = Vec::new();
    for rom in roms.iter().filter(|rom| rom.system.as_deref() == Some(system)) {
        check()?;
        found.push(VerifiedRom {
            path: rom.path.clone(),
            top: rom.top.clone(),
            parent: rom.parent.clone(),
            system: rom.system.clone(),
            identity: verify(root, &rom_root, rom, reference, check)?,
        });
    }
    Ok(Ok(found))
}

pub mod backup;
pub mod history;
pub mod restore;
pub mod retention;

#[cfg(test)]
mod tests;
