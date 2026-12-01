//! Optional, read-only firmware detection for a mounted SD card.
//!
//! Signatures live in `firmware-signatures.json`, each with its upstream
//! evidence. Detection only probes the listed paths with bounded reads below the
//! card root, refuses links and reparse points, and never writes, creates or
//! executes anything. A result is a suggestion for the owner to confirm; it never
//! identifies the handheld model.
use crate::bios::Firmware;
use crate::native::{self, Entry, Outcome};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path, sync::OnceLock};

/// Version and marker files are tiny; anything larger is treated as malformed.
const MAX_MARKER: u64 = 4 * 1024;
/// Matches the `firmwareVersion` limit in `card.json`.
const MAX_VERSION: usize = 40;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Signatures {
    schema_version: u32,
    rules: Vec<Rule>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Rule {
    id: String,
    label: String,
    family: String,
    #[serde(default)]
    profile: Option<Firmware>,
    confidence: Confidence,
    required: Vec<Marker>,
    #[serde(default)]
    any_of: Vec<Marker>,
    #[serde(default)]
    version: Option<VersionRule>,
    #[serde(default)]
    rom_root: Option<String>,
    #[serde(default)]
    bios_folder: Option<String>,
    #[serde(default)]
    corroborating: Vec<String>,
    #[serde(default)]
    warnings: Vec<String>,
    #[serde(default)]
    label_hints: Vec<LabelHint>,
    sources: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Marker {
    path: String,
    kind: Kind,
    #[serde(default)]
    first_line_starts_with: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Kind {
    File,
    Dir,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct VersionRule {
    path: String,
    shape: Shape,
}

/// Accepted forms of a version line.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Shape {
    /// `v4.3.1`, `4.4.0-beta-20260120`: digits and dots, then a safe suffix.
    Version,
    /// `MinUI-20250126-0`: a product name, a hyphen and an eight-digit date.
    Release,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LabelHint {
    starts_with: String,
    note: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Confidence {
    /// A self-identifying marker of one firmware.
    Strong,
    /// Evidence shared by a family of related firmwares.
    Family,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// One firmware with a ROMnomicon profile; its fields may be prefilled.
    Match,
    /// Conflicting, family-only or profile-less evidence; nothing is prefilled.
    Ambiguous,
    /// No known firmware signature.
    Unknown,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub id: String,
    pub label: String,
    pub profile: Option<Firmware>,
    pub confidence: Confidence,
    pub version: Option<String>,
    /// Card-relative paths that matched, then corroborating paths found.
    pub evidence: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Detection {
    pub status: Status,
    pub candidates: Vec<Candidate>,
    /// Set only for [`Status::Match`].
    pub profile: Option<Firmware>,
    /// Version of the matched firmware, when its version file is well formed.
    pub firmware_version: Option<String>,
    /// The matched firmware's ROM folder, only when it exists on the card.
    pub rom_root: Option<String>,
    /// Weak hints such as volume labels. They never select anything.
    pub notes: Vec<String>,
    /// Paths that could not be read safely.
    pub issues: Vec<String>,
}

fn signatures() -> &'static Signatures {
    static SIGNATURES: OnceLock<Signatures> = OnceLock::new();
    SIGNATURES.get_or_init(|| {
        let signatures: Signatures = serde_json::from_str(include_str!("firmware-signatures.json"))
            .expect("invalid bundled firmware signatures");
        validate(&signatures).expect("invalid bundled firmware signatures");
        signatures
    })
}

fn validate(signatures: &Signatures) -> Outcome<()> {
    if signatures.schema_version != 1 {
        return Err("Unsupported firmware signature file.".into());
    }
    let mut ids = BTreeSet::new();
    for rule in &signatures.rules {
        if !ids.insert(rule.id.as_str()) {
            return Err(format!("Duplicate firmware rule {}.", rule.id));
        }
        if rule.required.is_empty() || rule.sources.is_empty() {
            return Err(format!("Firmware rule {} needs markers and sources.", rule.id));
        }
        if rule.confidence == Confidence::Family && rule.profile.is_some() {
            return Err(format!("Family rule {} cannot select a profile.", rule.id));
        }
        let paths = rule
            .required
            .iter()
            .chain(&rule.any_of)
            .map(|marker| marker.path.as_str())
            .chain(rule.version.iter().map(|version| version.path.as_str()))
            .chain(rule.rom_root.as_deref())
            .chain(rule.bios_folder.as_deref())
            .chain(rule.corroborating.iter().map(String::as_str));
        for path in paths {
            crate::relative(path).map_err(|error| format!("{}: {error}", rule.id))?;
        }
        for marker in rule.required.iter().chain(&rule.any_of) {
            if marker.first_line_starts_with.is_some() && marker.kind != Kind::File {
                return Err(format!("{}: only files have a first line.", rule.id));
            }
        }
    }
    Ok(())
}

/// First line of a small text file, without a byte-order mark or line ending.
fn first_line(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.trim_start_matches('\u{feff}')
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn shaped(line: &str, shape: Shape) -> bool {
    let safe = |c: char| c.is_ascii_alphanumeric() || "._+-".contains(c);
    if line.is_empty() || line.chars().count() > MAX_VERSION || !line.chars().all(safe) {
        return false;
    }
    match shape {
        Shape::Version => {
            let rest = line.strip_prefix('v').unwrap_or(line);
            let numeric = rest
                .split(|c: char| !(c.is_ascii_digit() || c == '.'))
                .next()
                .unwrap_or_default();
            let parts = numeric.split('.').collect::<Vec<_>>();
            parts.len() >= 2 && parts.iter().all(|part| !part.is_empty())
        }
        Shape::Release => line.split_once('-').is_some_and(|(name, rest)| {
            !name.is_empty()
                && rest.len() >= 8
                && rest.as_bytes()[..8].iter().all(u8::is_ascii_digit)
                && rest.as_bytes().get(8).is_none_or(|next| matches!(next, b'-' | b'_' | b'.'))
        }),
    }
}

/// Probes the card for one rule. Read errors are recorded and treated as absent.
struct Probe<'a> {
    root: &'a Path,
    issues: &'a mut Vec<String>,
}

impl Probe<'_> {
    fn entry(&mut self, path: &str) -> Option<Entry> {
        native::entry_under(self.root, path)
            .unwrap_or_else(|issue| {
                self.note(issue);
                None
            })
    }

    fn read(&mut self, path: &str) -> Option<String> {
        native::read_under(self.root, path, MAX_MARKER)
            .unwrap_or_else(|issue| {
                self.note(issue);
                None
            })
            .map(|bytes| first_line(&bytes))
    }

    fn note(&mut self, issue: String) {
        if !self.issues.contains(&issue) {
            self.issues.push(issue);
        }
    }

    fn present(&mut self, path: &str, kind: Kind) -> bool {
        matches!(
            (self.entry(path), kind),
            (Some(Entry::File(_)), Kind::File) | (Some(Entry::Dir), Kind::Dir)
        )
    }

    fn matches(&mut self, marker: &Marker) -> bool {
        match &marker.first_line_starts_with {
            None => self.present(&marker.path, marker.kind),
            Some(prefix) => self
                .read(&marker.path)
                .is_some_and(|line| line.starts_with(prefix.as_str())),
        }
    }
}

fn evaluate(rule: &Rule, probe: &mut Probe<'_>, label: &str, notes: &mut Vec<String>) -> Option<Candidate> {
    let mut evidence = Vec::new();
    for marker in &rule.required {
        if !probe.matches(marker) {
            return None;
        }
        evidence.push(marker.path.clone());
    }
    if !rule.any_of.is_empty() {
        let found = rule.any_of.iter().find(|marker| probe.matches(marker))?;
        evidence.push(found.path.clone());
    }
    let mut warnings = rule.warnings.clone();
    let version = rule.version.as_ref().and_then(|version| {
        let line = probe.read(&version.path)?;
        if shaped(&line, version.shape) {
            Some(line)
        } else {
            warnings.push(format!("{} has an unrecognized version format, so no version was read.", version.path));
            None
        }
    });
    for path in &rule.corroborating {
        if probe.entry(path).is_some() {
            evidence.push(path.clone());
        }
    }
    for hint in &rule.label_hints {
        if label.trim().to_lowercase().starts_with(&hint.starts_with.to_lowercase()) {
            notes.push(hint.note.clone());
        }
    }
    Some(Candidate {
        id: rule.id.clone(),
        label: rule.label.clone(),
        profile: rule.profile,
        confidence: rule.confidence,
        version,
        evidence,
        warnings,
    })
}

/// Looks for known firmware signatures on the mounted card at `root`. `label` is
/// the volume label, used only for weak hints. `check` is called between probes
/// so the caller can cancel or detect a removed card.
pub fn detect(root: &Path, label: &str, check: &dyn Fn() -> Outcome<()>) -> Outcome<Detection> {
    detect_with(signatures(), root, label, check)
}

fn detect_with(
    signatures: &Signatures,
    root: &Path,
    label: &str,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<Detection> {
    let mut issues = Vec::new();
    let mut notes = Vec::new();
    let mut found = Vec::new();
    for rule in &signatures.rules {
        check()?;
        let mut probe = Probe { root, issues: &mut issues };
        if let Some(candidate) = evaluate(rule, &mut probe, label, &mut notes) {
            found.push((rule, candidate));
        }
    }
    check()?;
    // Family-level evidence adds nothing once a specific member of that family matched.
    let strong_families = found
        .iter()
        .filter(|(_, candidate)| candidate.confidence == Confidence::Strong)
        .map(|(rule, _)| rule.family.clone())
        .collect::<BTreeSet<_>>();
    found.retain(|(rule, candidate)| {
        candidate.confidence == Confidence::Strong || !strong_families.contains(&rule.family)
    });
    // Only a single, specific match with a ROMnomicon profile is prefilled.
    let selected = match found.as_slice() {
        [(rule, candidate)] if candidate.confidence == Confidence::Strong && candidate.profile.is_some() => {
            Some(*rule)
        }
        _ => None,
    };
    let status = match (selected, found.is_empty()) {
        (Some(_), _) => Status::Match,
        (None, true) => Status::Unknown,
        (None, false) => Status::Ambiguous,
    };
    let mut candidates = found.into_iter().map(|(_, candidate)| candidate).collect::<Vec<_>>();
    let (mut profile, mut firmware_version, mut rom_root) = (None, None, None);
    if let Some(rule) = selected {
        let mut probe = Probe { root, issues: &mut issues };
        rom_root = rule.rom_root.clone().filter(|folder| probe.present(folder, Kind::Dir));
        let bios = rule.bios_folder.clone().filter(|folder| probe.present(folder, Kind::Dir));
        let candidate = &mut candidates[0];
        candidate.evidence.extend(bios);
        profile = candidate.profile;
        firmware_version.clone_from(&candidate.version);
    }
    check()?;
    Ok(Detection {
        status,
        candidates,
        profile,
        firmware_version,
        rom_root,
        notes,
        issues,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn put(root: &Path, relative: &str, bytes: &[u8]) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn dir(root: &Path, relative: &str) {
        fs::create_dir_all(root.join(relative)).unwrap();
    }

    fn scan(root: &Path) -> Detection {
        detect(root, "", &|| Ok(())).unwrap()
    }

    fn ids(detection: &Detection) -> Vec<&str> {
        detection.candidates.iter().map(|candidate| candidate.id.as_str()).collect()
    }

    #[test]
    fn bundled_signatures_are_valid_and_cite_sources() {
        let signatures = signatures();
        assert!(signatures.rules.len() >= 6);
        for id in ["onion", "minui", "tortos", "allium"] {
            assert!(signatures.rules.iter().any(|rule| rule.id == id && rule.profile.is_some()), "{id}");
        }
        let mut broken: Signatures = serde_json::from_str(include_str!("firmware-signatures.json")).unwrap();
        broken.rules[0].required[0].path = "../outside".into();
        assert!(validate(&broken).is_err());
        let mut duplicate: Signatures = serde_json::from_str(include_str!("firmware-signatures.json")).unwrap();
        duplicate.rules[1].id = duplicate.rules[0].id.clone();
        assert!(validate(&duplicate).is_err());
    }

    #[test]
    fn detects_onion_with_its_version_rom_folder_and_fork_warning() {
        let card = fixture();
        put(card.path(), ".tmp_update/onionVersion/version.txt", b"v4.3.1-1");
        dir(card.path(), "Roms/GB");
        dir(card.path(), "BIOS");
        let found = detect(card.path(), "RedOnion-v4.5.0", &|| Ok(())).unwrap();
        assert_eq!(found.status, Status::Match);
        assert_eq!(found.profile, Some(Firmware::Onion));
        assert_eq!(found.firmware_version.as_deref(), Some("v4.3.1-1"));
        assert_eq!(found.rom_root.as_deref(), Some("Roms"));
        assert!(found.candidates[0].evidence.contains(&"BIOS".to_owned()));
        assert!(found.candidates[0].warnings[0].contains("RedOnion"));
        assert!(found.notes[0].contains("only a hint"));
    }

    #[test]
    fn detects_minui_tortos_and_allium() {
        let minui = fixture();
        put(minui.path(), ".system/version.txt", b"MinUI-20250126-0\r\nabc1234\r\n");
        dir(minui.path(), ".system/res");
        let found = scan(minui.path());
        assert_eq!((found.status, found.profile), (Status::Match, Some(Firmware::Minui)));
        assert_eq!(found.firmware_version.as_deref(), Some("MinUI-20250126-0"));
        assert_eq!(ids(&found), ["minui"], "family evidence is folded into the specific match");
        assert!(found.rom_root.is_none(), "no Roms folder exists");

        let tortos = fixture();
        put(tortos.path(), "TortOS/systems.cfg", b"NES");
        put(tortos.path(), "TortOS/VERSION", b"2.1.0\n");
        let found = scan(tortos.path());
        assert_eq!((found.profile, found.firmware_version.as_deref()), (Some(Firmware::Tortos), Some("2.1.0")));

        let allium = fixture();
        dir(allium.path(), ".allium");
        assert_eq!(scan(allium.path()).profile, Some(Firmware::Allium));
    }

    #[test]
    fn malformed_or_missing_versions_still_match_without_a_version() {
        let card = fixture();
        put(card.path(), ".tmp_update/onionVersion/version.txt", b"<script>run()</script>");
        let found = scan(card.path());
        assert_eq!((found.status, found.firmware_version.clone()), (Status::Match, None));
        assert!(found.candidates[0].warnings.iter().any(|warning| warning.contains("unrecognized version")));

        let tortos = fixture();
        put(tortos.path(), "TortOS/tortos.elf", b"\x7fELF");
        let found = scan(tortos.path());
        assert_eq!((found.profile, found.firmware_version), (Some(Firmware::Tortos), None));
    }

    #[test]
    fn forks_family_only_layouts_and_conflicts_are_ambiguous() {
        let nextui = fixture();
        put(nextui.path(), ".system/version.txt", b"NextUI-20250512-1\nabc\n");
        let found = scan(nextui.path());
        assert_eq!((found.status, found.profile), (Status::Ambiguous, None));
        assert_eq!(ids(&found), ["nextui"]);
        assert_eq!(found.candidates[0].version.as_deref(), Some("NextUI-20250512-1"));

        let family = fixture();
        dir(family.path(), ".system/res");
        put(family.path(), ".system/version.txt", b"SomethingElse 1\n");
        let found = scan(family.path());
        assert_eq!((found.status, ids(&found)), (Status::Ambiguous, vec!["minui-family"]));

        let both = fixture();
        put(both.path(), ".tmp_update/onionVersion/version.txt", b"v4.3.1");
        put(both.path(), ".system/version.txt", b"MinUI-20250126-0\n");
        let found = scan(both.path());
        assert_eq!((found.status, found.profile, found.firmware_version.clone()), (Status::Ambiguous, None, None));
        assert_eq!(ids(&found), ["onion", "minui"]);

        // A TortOS folder without its program files is not enough.
        let empty = fixture();
        dir(empty.path(), "TortOS");
        assert_eq!(scan(empty.path()).status, Status::Unknown);
    }

    #[test]
    fn rom_only_cards_and_unsafe_or_oversized_markers_are_unknown() {
        let roms = fixture();
        dir(roms.path(), "Roms/GBA");
        dir(roms.path(), "BIOS");
        dir(roms.path(), "Saves");
        let found = scan(roms.path());
        assert_eq!((found.status, found.candidates.len(), found.issues.len()), (Status::Unknown, 0, 0));

        let wrong_kind = fixture();
        dir(wrong_kind.path(), ".tmp_update/onionVersion/version.txt");
        dir(wrong_kind.path(), ".allium-not");
        assert_eq!(scan(wrong_kind.path()).status, Status::Unknown);

        let large = fixture();
        put(large.path(), ".system/version.txt", &[b'M'; 5000]);
        let found = scan(large.path());
        assert_eq!(found.status, Status::Unknown);
        assert!(found.issues[0].contains("larger than expected"));
    }

    #[cfg(windows)]
    #[test]
    fn markers_behind_links_are_refused() {
        let outside = fixture();
        put(outside.path(), "onionVersion/version.txt", b"v4.3.1");
        let linked = fixture();
        let link = linked.path().join(".tmp_update");
        let created = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(outside.path())
            .output()
            .unwrap();
        assert!(created.status.success(), "{}", String::from_utf8_lossy(&created.stderr));
        let found = scan(linked.path());
        assert_eq!(found.status, Status::Unknown);
        assert!(found.issues.iter().any(|issue| issue.contains("link or reparse point")));
        fs::remove_dir(&link).unwrap();
    }

    #[test]
    fn cancellation_and_failures_stop_without_a_result() {
        let card = fixture();
        put(card.path(), ".tmp_update/onionVersion/version.txt", b"v4.3.1");
        let calls = std::cell::Cell::new(0);
        let cancelled = detect(card.path(), "", &|| {
            calls.set(calls.get() + 1);
            if calls.get() > 2 { Err("Scan cancelled.".into()) } else { Ok(()) }
        });
        assert_eq!(cancelled.unwrap_err(), "Scan cancelled.");
        let missing = card.path().join("removed");
        let found = scan(&missing);
        assert_eq!(found.status, Status::Unknown);
    }

    #[test]
    fn version_shapes_accept_release_strings_only() {
        for line in ["v4.3.1", "4.4.0-beta-20260120", "v4.5.0-20261106", "2.1"] {
            assert!(shaped(line, Shape::Version), "{line}");
        }
        for line in ["v4", "four", "4..1", "v4.3 extra", ""] {
            assert!(!shaped(line, Shape::Version), "{line}");
        }
        for line in ["MinUI-20250126-0", "NextUI-20250512-main", "MinUI-20250126"] {
            assert!(shaped(line, Shape::Release), "{line}");
        }
        for line in ["MinUI-2025", "MinUI-202501261", "-20250126"] {
            assert!(!shaped(line, Shape::Release), "{line}");
        }
    }
}
