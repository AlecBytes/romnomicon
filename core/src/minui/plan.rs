//! Reviewed MinUI card plans.
//!
//! `preview` only reads the card and the kit, and returns a plan of operations
//! with one row per item for the owner to review. `apply` runs exactly those
//! operations: it adds files and folders that are still absent, replaces a file
//! only when it still has the bytes the preview saw, and renames a tool folder
//! only when its target name is still free. Any difference stops the run with a
//! request to preview again. Nothing is ever deleted from the card.
use super::{bootlogo, collections, config, device, display_key, folder_tag, minarch, tool_name, Device};
use super::kit::{layout_folders, Kit, Manifest, MENU_IMAGES};
use crate::native::{self, describe, Entry, Outcome};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_CONFIG_BYTES: u64 = 1024 * 1024;
const CHANGED: &str = "The card changed since the preview. Preview again before applying.";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PlanAction {
    Install,
    BootLogo,
    Customizations,
    Tools,
    Shortcuts,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanRequest {
    pub action: PlanAction,
    pub device: String,
    #[serde(default)]
    pub logo_id: Option<String>,
    /// Tools to leave enabled; the bundled defaults when absent.
    #[serde(default)]
    pub keep_tools: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PlanRowKind {
    Add,
    Keep,
    Replace,
    Rename,
    Note,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlanRow {
    pub kind: PlanRowKind,
    pub path: String,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewView {
    pub plan_id: String,
    pub action: PlanAction,
    pub device: String,
    pub rows: Vec<PlanRow>,
    pub adds: usize,
    pub replaces: usize,
    pub renames: usize,
    pub keeps: usize,
    /// Bytes written by the plan.
    pub bytes: u64,
}

#[derive(Clone, Debug)]
enum Source {
    Kit(PathBuf),
    Bytes(Vec<u8>),
}

#[derive(Clone, Debug)]
enum Op {
    Dir(String),
    File { rel: String, source: Source, digest: [u8; 32], bytes: u64 },
    Replace { rel: String, source: Source, digest: [u8; 32], bytes: u64, previous: [u8; 32] },
    Rename { from: String, to: String },
}

/// A reviewed plan. The backend keeps it and applies it by ID.
#[derive(Clone, Debug)]
pub struct Plan {
    pub view: PreviewView,
    ops: Vec<Op>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyProgress {
    pub done: usize,
    pub total: usize,
    pub path: String,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyReport {
    pub folders: usize,
    pub files: usize,
    pub replaced: usize,
    pub renamed: usize,
}

/// Builds a plan by reading `card` and the kit. Read-only.
pub fn preview(kit: &Kit, card: &Path, request: &PlanRequest) -> Outcome<Plan> {
    let device = device(&request.device)?;
    let manifest = kit.prepared()?;
    let mut builder = Builder { card, ops: Vec::new(), rows: Vec::new(), planned: BTreeMap::new() };
    match request.action {
        PlanAction::Install => install(&mut builder, kit, &manifest, device, keep_list(request))?,
        PlanAction::BootLogo => boot_logo(&mut builder, kit, &manifest, device, request.logo_id.as_deref())?,
        PlanAction::Customizations => customizations(&mut builder, kit, &manifest, device)?,
        PlanAction::Tools => tools(&mut builder, device, keep_list(request))?,
        PlanAction::Shortcuts => shortcuts(&mut builder, &manifest, device)?,
    }
    let count = |kind| builder.rows.iter().filter(|row| row.kind == kind).count();
    let bytes = builder
        .ops
        .iter()
        .map(|op| match op {
            Op::File { bytes, .. } | Op::Replace { bytes, .. } => *bytes,
            _ => 0,
        })
        .sum();
    let view = PreviewView {
        plan_id: uuid::Uuid::new_v4().to_string(),
        action: request.action,
        device: device.id.clone(),
        adds: count(PlanRowKind::Add),
        replaces: count(PlanRowKind::Replace),
        renames: count(PlanRowKind::Rename),
        keeps: count(PlanRowKind::Keep),
        rows: builder.rows,
        bytes,
    };
    Ok(Plan { view, ops: builder.ops })
}

fn keep_list(request: &PlanRequest) -> Vec<String> {
    request.keep_tools.clone().unwrap_or_else(|| config().keep_tools.clone())
}

struct Builder<'a> {
    card: &'a Path,
    ops: Vec<Op>,
    rows: Vec<PlanRow>,
    /// Paths this plan creates, so later steps see them as present.
    planned: BTreeMap<String, Entry>,
}

impl Builder<'_> {
    fn entry(&self, rel: &str) -> Outcome<Option<Entry>> {
        if let Some(entry) = self.planned.get(rel) {
            return Ok(Some(*entry));
        }
        native::entry_under(self.card, rel)
    }

    fn row(&mut self, kind: PlanRowKind, path: impl Into<String>, detail: Option<String>) {
        self.rows.push(PlanRow { kind, path: path.into(), detail });
    }

    fn dir(&mut self, rel: &str) -> Outcome<bool> {
        match self.entry(rel)? {
            Some(Entry::Dir) => Ok(false),
            Some(_) => Err(format!("{rel} exists on the card but is not a folder.")),
            None => {
                self.ops.push(Op::Dir(rel.to_owned()));
                self.planned.insert(rel.to_owned(), Entry::Dir);
                Ok(true)
            }
        }
    }

    /// Plans a new file; `false` when the card already has it.
    fn file(&mut self, rel: &str, source: Source) -> Outcome<bool> {
        match self.entry(rel)? {
            Some(Entry::File(_)) => Ok(false),
            Some(_) => Err(format!("{rel} exists on the card but is not a file.")),
            None => {
                let (digest, bytes) = measure(&source)?;
                self.ops.push(Op::File { rel: rel.to_owned(), source, digest, bytes });
                self.planned.insert(rel.to_owned(), Entry::File(bytes));
                Ok(true)
            }
        }
    }

    /// Plans the files of a kit folder below `rel`; returns (added, total) file counts.
    fn tree(&mut self, from: &Path, rel: &str) -> Outcome<(usize, usize)> {
        self.dir(rel)?;
        let mut added = 0;
        let mut total = 0;
        let mut names: Vec<_> = fs::read_dir(from)
            .map_err(describe)?
            .map(|entry| entry.map_err(describe))
            .collect::<Outcome<_>>()?;
        names.sort_by_key(|entry| entry.file_name());
        for entry in names {
            let name = entry.file_name().to_str().ok_or("Unsupported kit file name.")?.to_owned();
            let child = format!("{rel}/{name}");
            let kind = entry.file_type().map_err(describe)?;
            if kind.is_dir() {
                let (a, t) = self.tree(&entry.path(), &child)?;
                added += a;
                total += t;
            } else if kind.is_file() {
                total += 1;
                if self.file(&child, Source::Kit(entry.path()))? {
                    added += 1;
                }
            }
        }
        Ok((added, total))
    }

    /// A row for a kit folder copied by `tree`.
    fn tree_row(&mut self, path: &str, (added, total): (usize, usize), note: Option<&str>) {
        let note = note.map(str::to_owned);
        if added == 0 {
            self.row(PlanRowKind::Keep, path, note.or(Some("Already on the card".into())));
        } else if added == total {
            self.row(PlanRowKind::Add, path, note);
        } else {
            let missing = format!("{added} of {total} files are missing and will be added");
            self.row(PlanRowKind::Add, path, Some(note.map_or(missing.clone(), |note| format!("{note}. {missing}"))));
        }
    }

    /// Adds a single file with a row: `Add`, or `Keep` when present (noting a difference).
    fn single(&mut self, rel: &str, source: Source, detail: Option<String>) -> Outcome<()> {
        if self.file(rel, source.clone())? {
            self.row(PlanRowKind::Add, rel, detail);
        } else {
            let same = native::read_under(self.card, rel, 64 * 1024 * 1024)?
                .is_some_and(|bytes| Sha256::digest(&bytes)[..] == measure(&source).map(|(digest, _)| digest).unwrap_or_default()[..]);
            let note = if same { "Already on the card" } else { "A different file is on the card; it is kept" };
            self.row(PlanRowKind::Keep, rel, Some(note.into()));
        }
        Ok(())
    }

    fn card_dirs(&self, rel: &str) -> Outcome<Vec<String>> {
        let mut found = Vec::new();
        if self.entry(rel)? != Some(Entry::Dir) || !self.card.join(rel).is_dir() {
            return Ok(found);
        }
        for entry in fs::read_dir(self.card.join(rel)).map_err(describe)? {
            let entry = entry.map_err(describe)?;
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
            if native::entry_under(self.card, &format!("{rel}/{name}"))? == Some(Entry::Dir) {
                found.push(name);
            }
        }
        found.sort();
        Ok(found)
    }
}

fn measure(source: &Source) -> Outcome<([u8; 32], u64)> {
    let bytes = read_source(source)?;
    Ok((Sha256::digest(&bytes).into(), bytes.len() as u64))
}

fn read_source(source: &Source) -> Outcome<Vec<u8>> {
    match source {
        Source::Bytes(bytes) => Ok(bytes.clone()),
        Source::Kit(path) => fs::read(path).map_err(|error| format!("The MinUI kit is incomplete ({}): {}", path.display(), describe(error))),
    }
}

fn kit_file(kit: &Kit, rel: &str) -> Option<PathBuf> {
    let path = kit.path(rel);
    path.is_file().then_some(path)
}

fn install(builder: &mut Builder, kit: &Kit, manifest: &Manifest, device: &Device, keep: Vec<String>) -> Outcome<()> {
    let release = manifest.release().ok_or("Import your MinUI release into the kit first.")?;
    let platform = &device.platform;

    // MinUI itself. MinUI unpacks MinUI.zip on boot and deletes it, so an
    // installed card is recognized by `.system/version.txt`; copying MinUI.zip
    // again is how MinUI updates.
    let version = &release.version;
    let installed = native::read_under(builder.card, ".system/version.txt", 4096)?
        .and_then(|bytes| String::from_utf8_lossy(&bytes).lines().next().map(|line| line.trim().to_owned()));
    match installed.as_deref() {
        Some(current) if current == version => {
            builder.row(PlanRowKind::Keep, ".system/version.txt", Some(format!("{current} is installed")));
        }
        Some(current) => {
            builder.single(
                "MinUI.zip",
                Source::Kit(kit.release_path(release, "MinUI.zip")),
                Some(format!("Updates {current} to {version} on the next boot")),
            )?;
        }
        None => {
            builder.single("MinUI.zip", Source::Kit(kit.release_path(release, "MinUI.zip")), Some(format!("MinUI unpacks {version} on first boot")))?;
            let counts = builder.tree(&kit.release_path(release, &device.bootstrap), &device.bootstrap)?;
            builder.tree_row(&format!("{}/", device.bootstrap), counts, Some(&format!("Boots MinUI on the {}", device.label)));
        }
    }
    for top in ["Bios", "Saves"] {
        if kit.release_path(release, top).is_dir() {
            let counts = builder.tree(&kit.release_path(release, top), top)?;
            builder.tree_row(&format!("{top}/"), counts, None);
        }
    }
    let emus = kit.release_path(release, &format!("Emus/{platform}"));
    if emus.is_dir() {
        builder.dir("Emus")?;
        for pak in sorted_dirs(&emus)? {
            let rel = format!("Emus/{platform}/{pak}");
            let counts = builder.tree(&emus.join(&pak), &rel)?;
            builder.tree_row(&rel, counts, None);
        }
    }

    // Tools: those not kept go on the card disabled. A tool already on the card,
    // enabled or disabled, keeps its state and only gets missing files.
    builder.dir("Tools")?;
    builder.dir(&format!("Tools/{platform}"))?;
    let mut tool_sources: Vec<(String, PathBuf)> = Vec::new();
    let stock = kit.release_path(release, &format!("Tools/{platform}"));
    if stock.is_dir() {
        for pak in sorted_dirs(&stock)? {
            if let Some((name, _)) = tool_name(&pak) {
                if !tool_sources.iter().any(|(existing, _)| existing == name) {
                    tool_sources.push((name.to_owned(), stock.join(&pak)));
                }
            }
        }
    }
    // Tools the release does not include (bundled, or the owner's newer copy).
    for (name, dir) in kit.extra_paks(manifest, platform) {
        if !tool_sources.iter().any(|(existing, _)| existing == &name) {
            tool_sources.push((name, dir));
        }
    }
    for (name, source) in tool_sources {
        let enabled = format!("Tools/{platform}/{name}.pak");
        let disabled = format!("{enabled}.disabled");
        let (rel, note) = if builder.entry(&disabled)? == Some(Entry::Dir) {
            (disabled, Some("Disabled on the card; stays disabled"))
        } else if builder.entry(&enabled)? == Some(Entry::Dir) {
            (enabled, None)
        } else if keep.iter().any(|kept| kept == &name) {
            (enabled, Some("Enabled"))
        } else if name == "Bootlogo" {
            (disabled, Some("Disabled until you set a boot logo"))
        } else {
            (disabled, Some("Disabled (not in your tool list)"))
        };
        let counts = builder.tree(&source, &rel)?;
        builder.tree_row(&rel, counts, note);
    }

    // ROM folders, each with its map.txt and system image.
    builder.dir("Roms")?;
    let existing = builder.card_dirs("Roms")?;
    let mut targets: BTreeMap<String, String> = BTreeMap::new();
    for folder in &config().folders {
        let key = display_key(folder);
        if let Some(found) = existing.iter().find(|name| name.eq_ignore_ascii_case(folder)) {
            builder.row(PlanRowKind::Keep, format!("Roms/{found}"), Some("Already on the card".into()));
            targets.insert(key, found.clone());
        } else if let Some(found) = existing.iter().find(|name| display_key(name) == key) {
            builder.row(
                PlanRowKind::Note,
                format!("Roms/{found}"),
                Some(format!("Used for {folder}; it is not renamed. Its (TAG) decides which emulator runs.")),
            );
            targets.insert(key, found.clone());
        } else {
            builder.dir(&format!("Roms/{folder}"))?;
            builder.row(PlanRowKind::Add, format!("Roms/{folder}"), None);
            targets.insert(key, folder.clone());
        }
    }
    for layout in layout_folders() {
        let folder = &layout.folder;
        let key = layout.key;
        let target = targets[&key].clone();
        if let Some((map, source)) = kit.map_file(manifest, &key) {
            let detail = if source == "custom" { "Your map.txt: display names for this folder" } else { "Display names for this folder" };
            builder.single(&format!("Roms/{target}/map.txt"), Source::Kit(map), Some(detail.into()))?;
        }
        let tag = folder_tag(folder).unwrap_or("").to_lowercase();
        let image = kit
            .custom_image(manifest, &format!("system/{key}"), device)
            .or_else(|| kit.system_default(&layout.name).map(|(_, path)| path))
            .or_else(|| kit_file(kit, &format!("assets/generic/{tag}.png")));
        if let Some(image) = image {
            builder.dir("Roms/.res")?;
            builder.single(&format!("Roms/.res/{target}.png"), Source::Kit(image), None)?;
        }
    }

    // Collections, rewritten to the card's folder names.
    if let Some(assets) = &manifest.assets {
        if !assets.collections.is_empty() {
            builder.dir("Collections")?;
        }
        for name in &assets.collections {
            let text = fs::read_to_string(kit.path(&format!("assets/Collections/{name}"))).map_err(describe)?;
            let rewritten = collections::rewrite(&text, |key| targets.get(key).cloned());
            builder.single(&format!("Collections/{name}"), Source::Bytes(rewritten.into_bytes()), None)?;
            if let Some(image) = kit_file(kit, &format!("assets/Collections/.res/{name}.png")) {
                builder.dir("Collections/.res")?;
                builder.single(&format!("Collections/.res/{name}.png"), Source::Kit(image), None)?;
            }
        }
    }

    // Menu and Tools images: the owner's chosen image first, then the MinUI
    // folder's, then the bundled one.
    for name in MENU_IMAGES {
        let image = kit
            .custom_image(manifest, &format!("menu/{name}"), device)
            .or_else(|| kit.imported_menu_file(name).map(|(_, path)| path));
        if let Some(image) = image {
            builder.dir(".res")?;
            builder.single(&format!(".res/{name}"), Source::Kit(image), None)?;
        }
    }
    let tools_image = format!("{platform}.png");
    if let Some(image) = kit_file(kit, &format!("assets/tools/{tools_image}")) {
        builder.dir("Tools/.res")?;
        builder.single(&format!("Tools/.res/{tools_image}"), Source::Kit(image), None)?;
    }

    for flag in &device.flags {
        let parent = flag.rsplit_once('/').map(|(parent, _)| parent).unwrap_or("");
        let mut path = String::new();
        for part in parent.split('/').filter(|part| !part.is_empty()) {
            path = if path.is_empty() { part.to_owned() } else { format!("{path}/{part}") };
            builder.dir(&path)?;
        }
        builder.single(flag, Source::Bytes(Vec::new()), Some("Turns on the clock chip (MinUI README)".into()))?;
    }
    Ok(())
}

/// Puts the owner's own images, `map.txt` files and tools on a card that is
/// already set up. A different file on the card is replaced only after review.
fn customizations(builder: &mut Builder, kit: &Kit, manifest: &Manifest, device: &Device) -> Outcome<()> {
    let platform = &device.platform;
    let mut any = false;
    for name in MENU_IMAGES {
        let slot = format!("menu/{name}");
        if let Some(file) = kit.custom_image(manifest, &slot, device) {
            any = true;
            builder.dir(".res")?;
            place(builder, &format!(".res/{name}"), Source::Kit(file), &manifest.images[&slot].source_name)?;
        }
    }
    let existing = builder.card_dirs("Roms")?;
    for folder in layout_folders() {
        let slot = format!("system/{}", folder.key);
        let image = kit.custom_image(manifest, &slot, device);
        let map = manifest.maps.get(&folder.key).and_then(|file| kit.map_file(manifest, &folder.key).map(|(path, _)| (path, file)));
        if image.is_none() && map.is_none() {
            continue;
        }
        any = true;
        let Some(target) = existing.iter().find(|name| display_key(name) == folder.key) else {
            builder.row(PlanRowKind::Note, format!("Roms/{}", folder.folder), Some("Not on this card; Install MinUI creates it".into()));
            continue;
        };
        if let Some(file) = image {
            builder.dir("Roms/.res")?;
            place(builder, &format!("Roms/.res/{target}.png"), Source::Kit(file), &manifest.images[&slot].source_name)?;
        }
        if let Some((path, file)) = map {
            place(builder, &format!("Roms/{target}/map.txt"), Source::Kit(path), &file.source_name)?;
        }
    }
    for (name, dir) in kit.extra_paks(manifest, platform) {
        let Some(file) = manifest.paks.get(&format!("{platform}/{name}")) else { continue };
        any = true;
        let enabled = format!("Tools/{platform}/{name}.pak");
        let disabled = format!("{enabled}.disabled");
        let rel = if builder.entry(&disabled)? == Some(Entry::Dir) { disabled } else { enabled };
        builder.dir("Tools")?;
        builder.dir(&format!("Tools/{platform}"))?;
        place_tree(builder, &dir, &rel, &file.source_name)?;
    }
    if !any {
        return Err("Nothing to update: you have not chosen your own images, map.txt files or tools. Install MinUI already uses the defaults.".into());
    }
    Ok(())
}

/// Adds a file, keeps it when the card has the same bytes, or replaces a
/// different one (listed for review).
fn place(builder: &mut Builder, target: &str, source: Source, label: &str) -> Outcome<()> {
    let (digest, bytes) = measure(&source)?;
    match native::read_under(builder.card, target, MAX_IMAGE_BYTES)? {
        None => {
            builder.ops.push(Op::File { rel: target.to_owned(), source, digest, bytes });
            builder.planned.insert(target.to_owned(), Entry::File(bytes));
            builder.row(PlanRowKind::Add, target, Some(format!("From {label}")));
        }
        Some(existing) if Sha256::digest(&existing)[..] == digest[..] => {
            builder.row(PlanRowKind::Keep, target, Some(format!("{label} is already in place")));
        }
        Some(existing) => {
            builder.ops.push(Op::Replace { rel: target.to_owned(), source, digest, bytes, previous: Sha256::digest(&existing).into() });
            builder.row(PlanRowKind::Replace, target, Some(format!("Replaced with {label}")));
        }
    }
    Ok(())
}

/// `place` for every file of a kit folder below `rel`.
fn place_tree(builder: &mut Builder, from: &Path, rel: &str, label: &str) -> Outcome<()> {
    builder.dir(rel)?;
    for name in sorted_entries(from)? {
        let child = format!("{rel}/{name}");
        let path = from.join(&name);
        if path.is_dir() {
            place_tree(builder, &path, &child, label)?;
        } else if path.is_file() {
            place(builder, &child, Source::Kit(path), label)?;
        }
    }
    Ok(())
}

fn sorted_entries(dir: &Path) -> Outcome<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir).map_err(describe)? {
        let entry = entry.map_err(describe)?;
        names.push(entry.file_name().to_str().ok_or("Unsupported kit file name.")?.to_owned());
    }
    names.sort();
    Ok(names)
}

/// The largest existing image file read for comparison.
const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;

fn boot_logo(builder: &mut Builder, kit: &Kit, manifest: &Manifest, device: &Device, logo_id: Option<&str>) -> Outcome<()> {
    let logo = manifest
        .logos
        .iter()
        .find(|logo| Some(logo.id.as_str()) == logo_id)
        .ok_or("Choose a boot logo from the kit.")?;
    let file = kit.logo_file(logo, device)?;
    let tools = format!("Tools/{}", device.platform);
    let enabled = format!("{tools}/Bootlogo.pak");
    let disabled = format!("{enabled}.disabled");
    let current = if builder.entry(&enabled)? == Some(Entry::Dir) {
        enabled.clone()
    } else if builder.entry(&disabled)? == Some(Entry::Dir) {
        builder.ops.push(Op::Rename { from: disabled.clone(), to: enabled.clone() });
        builder.row(
            PlanRowKind::Rename,
            format!("{disabled} → Bootlogo.pak"),
            Some("Enabled so you can run it on the device; it disables itself after flashing".into()),
        );
        disabled
    } else {
        return Err("The Bootlogo tool is not on this card. Install MinUI on it first.".into());
    };
    let name = &device.boot_logo.file;
    let source = Source::Kit(file);
    let (digest, bytes) = measure(&source)?;
    let target = format!("{enabled}/{name}");
    match native::read_under(builder.card, &format!("{current}/{name}"), 64 * 1024 * 1024)? {
        None => {
            builder.ops.push(Op::File { rel: target.clone(), source, digest, bytes });
            builder.row(PlanRowKind::Add, target, Some(format!("{} boot logo", logo.name)));
        }
        Some(existing) if Sha256::digest(&existing)[..] == digest[..] => {
            builder.row(PlanRowKind::Keep, target, Some(format!("{} is already in place", logo.name)));
        }
        Some(existing) => {
            builder.ops.push(Op::Replace { rel: target.clone(), source, digest, bytes, previous: Sha256::digest(&existing).into() });
            builder.row(PlanRowKind::Replace, target, Some(format!("Replaced with {}", logo.name)));
        }
    }
    // The stock pak refuses current Miyoo firmware; comment out its version check.
    let script = format!("{enabled}/launch.sh");
    if let Some(existing) = native::read_under(builder.card, &format!("{current}/launch.sh"), 64 * 1024)? {
        let edited = std::str::from_utf8(&existing).ok().and_then(bootlogo::without_version_check);
        if let Some(edited) = edited {
            let source = Source::Bytes(edited.into_bytes());
            let (digest, bytes) = measure(&source)?;
            builder.ops.push(Op::Replace { rel: script.clone(), source, digest, bytes, previous: Sha256::digest(&existing).into() });
            builder.row(
                PlanRowKind::Replace,
                script,
                Some("Firmware version check commented out so the tool runs on current Miyoo firmware".into()),
            );
        }
    }
    builder.row(
        PlanRowKind::Note,
        enabled.clone(),
        Some("On the device, open Tools > Bootlogo to flash the logo.".into()),
    );
    Ok(())
}

fn tools(builder: &mut Builder, device: &Device, keep: Vec<String>) -> Outcome<()> {
    let tools = format!("Tools/{}", device.platform);
    if builder.entry(&tools)? != Some(Entry::Dir) {
        return Err("This card has no MinUI tools folder for this device. Install MinUI on it first.".into());
    }
    let entries = builder.card_dirs(&tools)?;
    let mut seen = Vec::new();
    for entry in &entries {
        let Some((name, disabled)) = tool_name(entry) else { continue };
        let path = format!("{tools}/{entry}");
        if name == "Bootlogo" {
            builder.row(PlanRowKind::Note, path, Some("Left as it is; Set boot logo enables it and it disables itself after flashing".into()));
            continue;
        }
        let twin = if disabled { format!("{name}.pak") } else { format!("{name}.pak.disabled") };
        if entries.contains(&twin) {
            builder.row(PlanRowKind::Note, path, Some(format!("Both {name}.pak and {name}.pak.disabled exist; left as they are")));
            continue;
        }
        let wanted = keep.iter().any(|kept| kept == name);
        seen.push(name.to_owned());
        if wanted == disabled {
            let to = format!("{tools}/{twin}");
            builder.ops.push(Op::Rename { from: path.clone(), to });
            builder.row(PlanRowKind::Rename, format!("{path} → {twin}"), Some(if wanted { "Enable".into() } else { "Disable".into() }));
        } else {
            builder.row(PlanRowKind::Keep, path, Some(if wanted { "Enabled".into() } else { "Disabled".into() }));
        }
    }
    for kept in keep.iter().filter(|kept| !seen.contains(kept)) {
        builder.row(PlanRowKind::Note, format!("{tools}/{kept}.pak"), Some("Not on this card".into()));
    }
    Ok(())
}

fn shortcuts(builder: &mut Builder, manifest: &Manifest, device: &Device) -> Outcome<()> {
    let release = manifest.release().ok_or("Import your MinUI release into the kit first.")?;
    let cores = release.cores.get(&device.platform).cloned().unwrap_or_default();
    let shortcuts = &config().shortcuts;
    let summary = shortcuts.binds.iter().map(|bind| format!("{} = {}", bind.name, bind.button)).collect::<Vec<_>>().join(", ");
    // Use the tag of the card's own folder for each system: a card whose Game
    // Boy folder is `01) Game Boy (MGBA)` runs mGBA, whose settings live in MGBA-mgba.
    let existing = builder.card_dirs("Roms")?;
    let mut tags: Vec<String> = Vec::new();
    for folder in config().folders.iter().filter(|folder| folder_tag(folder).is_some_and(|tag| shortcuts.tags.iter().any(|wanted| wanted == tag))) {
        let key = display_key(folder);
        let tag = existing
            .iter()
            .find(|name| display_key(name) == key)
            .and_then(|name| folder_tag(name))
            .or_else(|| folder_tag(folder))
            .unwrap_or_default()
            .to_owned();
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    for tag in &tags {
        let Some(core) = cores.get(tag) else {
            builder.row(PlanRowKind::Note, tag.clone(), Some(format!("The release has no {tag} emulator for the {}", device.label)));
            continue;
        };
        let dir = format!(".userdata/{}/{tag}-{core}", device.platform);
        let rel = format!("{dir}/minarch.cfg");
        let existing = native::read_under(builder.card, &rel, MAX_CONFIG_BYTES)?;
        let text = existing.as_deref().map(|bytes| String::from_utf8_lossy(bytes).into_owned());
        let merged = minarch::merge(text.as_deref(), &shortcuts.binds);
        let mut detail = summary.clone();
        if !merged.cleared.is_empty() {
            detail.push_str(&format!(". Set to NONE: {}", merged.cleared.join(", ")));
        }
        let source = Source::Bytes(merged.text.clone().into_bytes());
        match existing {
            None => {
                let mut path = String::new();
                for part in dir.split('/') {
                    path = if path.is_empty() { part.to_owned() } else { format!("{path}/{part}") };
                    builder.dir(&path)?;
                }
                builder.file(&rel, source)?;
                builder.row(PlanRowKind::Add, rel, Some(detail));
            }
            Some(_) if text.as_deref() == Some(merged.text.as_str()) => {
                builder.row(PlanRowKind::Keep, rel, Some(format!("Already set: {summary}")));
            }
            Some(bytes) => {
                let (digest, size) = measure(&source)?;
                builder.ops.push(Op::Replace { rel: rel.clone(), source, digest, bytes: size, previous: Sha256::digest(&bytes).into() });
                builder.row(PlanRowKind::Replace, rel, Some(detail));
            }
        }
    }
    Ok(())
}

fn sorted_dirs(dir: &Path) -> Outcome<Vec<String>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).map_err(describe)? {
        let entry = entry.map_err(describe)?;
        if entry.file_type().map_err(describe)?.is_dir() {
            if let Some(name) = entry.file_name().to_str() {
                found.push(name.to_owned());
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Applies a reviewed plan to `card`. `check` revalidates the card (identity and
/// record) and runs before every operation.
pub fn apply(
    card: &Path,
    plan: &Plan,
    check: impl Fn() -> Outcome<()>,
    progress: impl Fn(ApplyProgress),
) -> Outcome<ApplyReport> {
    let _card_guard = native::lock_path(card)?;
    check()?;
    let (total, largest) = plan.ops.iter().fold((0u64, 0u64), |(total, largest), op| match op {
        Op::File { bytes, .. } | Op::Replace { bytes, .. } => (total + bytes, largest.max(*bytes)),
        _ => (total, largest),
    });
    if total > 0 {
        native::check_space(card, total, largest)?;
    }
    let mut report = ApplyReport::default();
    let count = plan.ops.len();
    for (index, op) in plan.ops.iter().enumerate() {
        check()?;
        let path = match op {
            Op::Dir(rel) | Op::File { rel, .. } | Op::Replace { rel, .. } => rel.clone(),
            Op::Rename { from, .. } => from.clone(),
        };
        progress(ApplyProgress { done: index, total: count, path: path.clone() });
        match op {
            Op::Dir(rel) => {
                if ensure_dir(card, rel)? {
                    report.folders += 1;
                }
            }
            Op::File { rel, source, digest, .. } => {
                let bytes = verified_source(source, digest)?;
                write_new(card, rel, &bytes, &check)?;
                report.files += 1;
            }
            Op::Replace { rel, source, digest, previous, .. } => {
                let bytes = verified_source(source, digest)?;
                replace(card, rel, &bytes, previous, &check)?;
                report.replaced += 1;
            }
            Op::Rename { from, to } => {
                rename_dir(card, from, to)?;
                report.renamed += 1;
            }
        }
    }
    progress(ApplyProgress { done: count, total: count, path: String::new() });
    Ok(report)
}

fn verified_source(source: &Source, digest: &[u8; 32]) -> Outcome<Vec<u8>> {
    let bytes = read_source(source)?;
    if Sha256::digest(&bytes)[..] != digest[..] {
        return Err("The MinUI kit changed since the preview. Preview again before applying.".into());
    }
    Ok(bytes)
}

/// Creates each missing folder of `rel` below `card`; `true` when the last was created.
fn ensure_dir(card: &Path, rel: &str) -> Outcome<bool> {
    let mut path = String::new();
    let mut created = false;
    for part in rel.split('/') {
        path = if path.is_empty() { part.to_owned() } else { format!("{path}/{part}") };
        match native::entry_under(card, &path)? {
            Some(Entry::Dir) => created = false,
            Some(_) => return Err(format!("{path} exists on the card but is not a folder.")),
            None => {
                fs::create_dir(card.join(crate::relative(&path)?)).map_err(|error| format!("{path}: {}", describe(error)))?;
                created = true;
            }
        }
    }
    Ok(created)
}

fn parent_of(rel: &str) -> Option<&str> {
    rel.rsplit_once('/').map(|(parent, _)| parent)
}

fn lock_parent(card: &Path, rel: &str) -> Outcome<(PathBuf, Vec<fs::File>)> {
    let parent = match parent_of(rel) {
        Some(parent) => {
            ensure_dir(card, parent)?;
            card.join(crate::relative(parent)?)
        }
        None => card.to_owned(),
    };
    let guards = native::lock_path(&parent)?;
    Ok((parent, guards))
}

fn write_new(card: &Path, rel: &str, bytes: &[u8], check: &impl Fn() -> Outcome<()>) -> Outcome<()> {
    let (parent, _guards) = lock_parent(card, rel)?;
    if native::entry_under(card, rel)?.is_some() {
        return Err(format!("{rel}: {CHANGED}"));
    }
    let target = card.join(crate::relative(rel)?);
    let staged = native::stage(&parent.join(format!(".romnomicon-{}.part", uuid::Uuid::new_v4())))?;
    native::publish_verified(staged, bytes, "The written file did not match. Nothing was published.", |file| {
        check()?;
        native::publish(file, &target)
    })
    .map_err(|error| format!("{rel}: {error}"))
}

fn replace(card: &Path, rel: &str, bytes: &[u8], previous: &[u8; 32], check: &impl Fn() -> Outcome<()>) -> Outcome<()> {
    let (parent, _guards) = lock_parent(card, rel)?;
    let target = card.join(crate::relative(rel)?);
    if !matches!(native::entry_under(card, rel)?, Some(Entry::File(_))) {
        return Err(format!("{rel}: {CHANGED}"));
    }
    let mut held = native::open_replaceable(&target)?;
    let mut current = Vec::new();
    (&mut held).take(64 * 1024 * 1024).read_to_end(&mut current).map_err(describe)?;
    if Sha256::digest(&current)[..] != previous[..] {
        return Err(format!("{rel}: {CHANGED}"));
    }
    let staged = native::stage(&parent.join(format!(".romnomicon-{}.part", uuid::Uuid::new_v4())))?;
    native::publish_verified(staged, bytes, "The written file did not match. Nothing was replaced.", |file| {
        check()?;
        native::publish_replacement_holding(file, &target, Some(held))
    })
    .map_err(|error| format!("{rel}: {error}"))
}

fn rename_dir(card: &Path, from: &str, to: &str) -> Outcome<()> {
    if native::entry_under(card, from)? != Some(Entry::Dir) || native::entry_under(card, to)?.is_some() {
        return Err(format!("{from}: {CHANGED}"));
    }
    if parent_of(from) != parent_of(to) {
        return Err("A tool can only be renamed within its folder.".into());
    }
    let parent = parent_of(from).map(|parent| card.join(crate::relative(parent).unwrap_or_default())).unwrap_or_else(|| card.to_owned());
    let _guard = native::lock_path(&parent)?;
    fs::rename(card.join(crate::relative(from)?), card.join(crate::relative(to)?)).map_err(|error| format!("{from}: {}", describe(error)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::minui::kit::tests::{bundled, imported_kit, png};
    use crate::tests::windows::{fixture, put};
    use std::cell::RefCell;

    fn request(action: PlanAction) -> PlanRequest {
        PlanRequest { action, device: "miyoo-mini-plus".into(), logo_id: None, keep_tools: None }
    }

    fn run(card: &Path, plan: &Plan) -> ApplyReport {
        apply(card, plan, || Ok(()), |_| {}).unwrap()
    }

    fn row<'a>(plan: &'a Plan, path: &str) -> &'a PlanRow {
        plan.view.rows.iter().find(|row| row.path == path).unwrap_or_else(|| panic!("no row {path}: {:#?}", plan.view.rows))
    }

    #[test]
    fn install_after_reset_uses_local_artwork_only_for_the_configured_system() {
        let (temp, card, source) = fixture();
        let kit = imported_kit(temp.path());
        let local = png(95, 72);
        put(&kit.path(""), "local-defaults/systems/Game Boy.png", &local);
        put(&source, "override.png", &png(49, 30));
        kit.set_image("system/game boy", &source.join("override.png")).unwrap();
        kit.reset_image("system/game boy").unwrap();
        let plan = preview(&kit, &card, &request(PlanAction::Install)).unwrap();
        run(&card, &plan);
        assert_eq!(fs::read(card.join("Roms/.res/01) Game Boy (GB).png")).unwrap(), local);
        assert_eq!(fs::read(card.join("Roms/.res/07) SNES (SFC).png")).unwrap(), bundled("systems/SNES.png"));
    }

    #[test]
    fn install_adds_minui_and_customizations_then_keeps_them() {
        let (temp, card, _) = fixture();
        let kit = imported_kit(temp.path());
        let plan = preview(&kit, &card, &request(PlanAction::Install)).unwrap();
        assert!(card.read_dir().unwrap().next().is_none(), "preview must not write");
        assert_eq!(row(&plan, "MinUI.zip").kind, PlanRowKind::Add);
        assert!(plan.view.rows.iter().all(|row| !row.path.starts_with("miyoo285")));
        let progress = RefCell::new(Vec::new());
        apply(&card, &plan, || Ok(()), |step| progress.borrow_mut().push(step.done)).unwrap();
        assert!(!progress.borrow().is_empty());

        assert!(card.join("MinUI.zip").is_file());
        assert!(card.join("miyoo354/app/.tmp_update/updater").is_file());
        assert!(!card.join("miyoo285").exists());
        assert!(card.join("Emus/miyoomini/GG.pak/launch.sh").is_file());
        // Kept tools are enabled; the rest are disabled.
        assert!(card.join("Tools/miyoomini/Clock.pak").is_dir());
        assert!(card.join("Tools/miyoomini/Toggle 560p.pak").is_dir());
        assert!(card.join("Tools/miyoomini/Files.pak.disabled").is_dir());
        assert!(card.join("Tools/miyoomini/Bootlogo.pak.disabled/logowrite.elf").is_file());
        for folder in &config().folders {
            assert!(card.join("Roms").join(folder).is_dir(), "{folder}");
        }
        assert_eq!(fs::read(card.join("Roms/06) NES (FC)/map.txt")).unwrap(), bundled("maps/NES.txt"));
        assert!(!card.join("Roms/01) Game Boy (GB)/map.txt").exists());
        assert_eq!(fs::read(card.join("Roms/.res/01) Game Boy (GB).png")).unwrap(), bundled("systems/Game Boy.png"));
        assert_eq!(fs::read(card.join("Roms/.res/07) SNES (SFC).png")).unwrap(), bundled("systems/SNES.png"));
        assert_eq!(
            fs::read_to_string(card.join("Collections/Marios.txt")).unwrap(),
            "/Roms/01) Game Boy (GB)/Mario.gb\n/Roms/06) NES (FC)/SMB.nes\n"
        );
        assert_eq!(fs::read_to_string(card.join("Collections/Final Fantasies.txt")).unwrap(), "/Roms/07) SNES (SFC)/FF.sfc\n");
        assert_eq!(fs::read(card.join("Collections/.res/Final Fantasies.txt.png")).unwrap(), b"ff image");
        assert_eq!(fs::read(card.join(".res/Recently Played.png")).unwrap(), bundled("menu/Recently Played.png"));
        assert_eq!(fs::read(card.join(".res/Collections.png")).unwrap(), b"collections");
        assert_eq!(fs::read(card.join("Tools/.res/miyoomini.png")).unwrap(), b"tools image");
        assert!(card.join(".userdata/miyoomini/enable-rtc").is_file());
        assert!(!card.read_dir().unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().ends_with(".part")));

        // Running it again finds nothing to add.
        let again = preview(&kit, &card, &request(PlanAction::Install)).unwrap();
        assert_eq!(again.view.adds, 0, "{:#?}", again.view.rows);
        assert_eq!(run(&card, &again).files, 0);
    }

    #[test]
    fn install_keeps_existing_files_and_folders() {
        let (temp, card, _) = fixture();
        let kit = imported_kit(temp.path());
        put(&card, "Roms/01) Game Boy (MGBA)/Tetris.gb", b"rom");
        put(&card, "Roms/06) NES (FC)/map.txt", b"mine");
        put(&card, "Collections/Marios.txt", b"my own");
        put(&card, "Tools/miyoomini/Files.pak/launch.sh", b"enabled by owner");
        let plan = preview(&kit, &card, &request(PlanAction::Install)).unwrap();
        assert_eq!(row(&plan, "Roms/01) Game Boy (MGBA)").kind, PlanRowKind::Note);
        assert_eq!(row(&plan, "Roms/06) NES (FC)/map.txt").kind, PlanRowKind::Keep);
        run(&card, &plan);
        assert!(!card.join("Roms/01) Game Boy (GB)").exists());
        assert_eq!(fs::read(card.join("Roms/06) NES (FC)/map.txt")).unwrap(), b"mine");
        assert_eq!(fs::read(card.join("Collections/Marios.txt")).unwrap(), b"my own");
        assert!(card.join("Tools/miyoomini/Files.pak").is_dir());
        assert!(!card.join("Tools/miyoomini/Files.pak.disabled").exists());
        assert_eq!(fs::read(card.join("Roms/.res/01) Game Boy (MGBA).png")).unwrap(), bundled("systems/Game Boy.png"));
    }

    #[test]
    fn apply_stops_when_the_card_changed() {
        let (temp, card, _) = fixture();
        let kit = imported_kit(temp.path());
        let plan = preview(&kit, &card, &request(PlanAction::Install)).unwrap();
        assert!(apply(&card, &plan, || Err("The selected SD card changed.".into()), |_| {}).is_err());
        assert!(!card.join("MinUI.zip").exists());
        put(&card, "MinUI.zip", b"appeared later");
        let error = apply(&card, &plan, || Ok(()), |_| {}).unwrap_err();
        assert!(error.contains("Preview again"), "{error}");
        assert_eq!(fs::read(card.join("MinUI.zip")).unwrap(), b"appeared later");
    }

    #[test]
    fn tools_are_renamed_both_ways() {
        let (temp, card, _) = fixture();
        for tool in ["Clock.pak.disabled", "Files.pak", "Input.pak", "Bootlogo.pak", "IP.pak.disabled"] {
            put(&card, &format!("Tools/miyoomini/{tool}/launch.sh"), b"#!/bin/sh");
        }
        let kit = Kit::new(&temp.path().join("appdata"));
        let plan = preview(&kit, &card, &request(PlanAction::Tools)).unwrap();
        assert_eq!(plan.view.renames, 2, "{:#?}", plan.view.rows);
        assert_eq!(row(&plan, "Tools/miyoomini/Bootlogo.pak").kind, PlanRowKind::Note);
        run(&card, &plan);
        assert!(card.join("Tools/miyoomini/Clock.pak").is_dir());
        assert!(card.join("Tools/miyoomini/Files.pak.disabled").is_dir());
        assert!(card.join("Tools/miyoomini/Input.pak").is_dir());
        assert!(card.join("Tools/miyoomini/Bootlogo.pak").is_dir());
        assert!(card.join("Tools/miyoomini/IP.pak.disabled").is_dir());
        assert_eq!(preview(&kit, &card, &request(PlanAction::Tools)).unwrap().view.renames, 0);
    }

    #[test]
    fn shortcuts_create_and_merge_minarch_configs() {
        let (temp, card, _) = fixture();
        let kit = imported_kit(temp.path());
        put(&card, ".userdata/miyoomini/GB-gambatte/minarch.cfg", b"minarch_max_ff_speed = 4x\nbind Save State = Y\nbind Hold FF = X\n");
        let plan = preview(&kit, &card, &request(PlanAction::Shortcuts)).unwrap();
        let gb = row(&plan, ".userdata/miyoomini/GB-gambatte/minarch.cfg");
        assert_eq!(gb.kind, PlanRowKind::Replace);
        assert!(gb.detail.as_deref().unwrap().contains("Save State (was Y)"));
        assert_eq!(row(&plan, ".userdata/miyoomini/GBA-gpsp/minarch.cfg").kind, PlanRowKind::Add);
        run(&card, &plan);
        assert_eq!(
            fs::read_to_string(card.join(".userdata/miyoomini/GB-gambatte/minarch.cfg")).unwrap(),
            "minarch_max_ff_speed = 4x\nbind Save State = NONE\nbind Hold FF = Y\nbind Toggle FF = X\n"
        );
        assert_eq!(
            fs::read_to_string(card.join(".userdata/miyoomini/GBC-gambatte/minarch.cfg")).unwrap(),
            "bind Hold FF = Y\nbind Toggle FF = X\n"
        );
        let again = preview(&kit, &card, &request(PlanAction::Shortcuts)).unwrap();
        assert_eq!(again.view.keeps, 3);
        assert!(again.ops.is_empty());
    }

    #[test]
    fn shortcuts_follow_the_card_folder_tags() {
        let (temp, card, _) = fixture();
        let kit = imported_kit(temp.path());
        put(&card, "Roms/01) Game Boy (MGBA)/Tetris.gb", b"rom");
        put(&card, "Roms/02) Game Boy Color (MGBA)/x.gbc", b"rom");
        let plan = preview(&kit, &card, &request(PlanAction::Shortcuts)).unwrap();
        let paths: Vec<_> = plan.view.rows.iter().map(|row| row.path.as_str()).collect();
        // The fixture release has no MGBA pak, so the card's MGBA folders get a note.
        assert_eq!(paths, ["MGBA", ".userdata/miyoomini/GBA-gpsp/minarch.cfg"]);
    }

    #[test]
    fn installed_cards_get_minui_zip_only_as_an_update() {
        let (temp, card, _) = fixture();
        let kit = imported_kit(temp.path());
        put(&card, ".system/version.txt", b"MinUI-20990101-1\nabc");
        let plan = preview(&kit, &card, &request(PlanAction::Install)).unwrap();
        assert_eq!(row(&plan, ".system/version.txt").kind, PlanRowKind::Keep);
        assert!(!plan.view.rows.iter().any(|row| row.path == "MinUI.zip" || row.path.starts_with("miyoo354")));
        put(&card, ".system/version.txt", b"MinUI-20240101-1");
        let plan = preview(&kit, &card, &request(PlanAction::Install)).unwrap();
        assert!(row(&plan, "MinUI.zip").detail.as_deref().unwrap().contains("Updates MinUI-20240101-1 to MinUI-20990101-1"));
        assert!(!plan.view.rows.iter().any(|row| row.path.starts_with("miyoo354")));
    }

    #[test]
    fn shortcut_replacement_stops_when_the_file_changed() {
        let (temp, card, _) = fixture();
        let kit = imported_kit(temp.path());
        put(&card, ".userdata/miyoomini/GB-gambatte/minarch.cfg", b"bind Hold FF = X\n");
        let plan = preview(&kit, &card, &request(PlanAction::Shortcuts)).unwrap();
        put(&card, ".userdata/miyoomini/GB-gambatte/minarch.cfg", b"saved on device\n");
        assert!(apply(&card, &plan, || Ok(()), |_| {}).unwrap_err().contains("Preview again"));
        assert_eq!(fs::read(card.join(".userdata/miyoomini/GB-gambatte/minarch.cfg")).unwrap(), b"saved on device\n");
    }

    #[test]
    fn boot_logo_enables_the_pak_and_places_the_device_file() {
        let (temp, card, folder) = fixture();
        let kit = imported_kit(temp.path());
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(32, 24, image::Rgb([200, 0, 0])))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        put(&folder, "logo.png", &png.into_inner());
        kit.add_logos(&[folder.join("logo.png")]).unwrap();
        let id = kit.status().unwrap().logos[0].id.clone();
        let mut logo = request(PlanAction::BootLogo);
        logo.logo_id = Some(id.clone());
        assert!(preview(&kit, &card, &logo).unwrap_err().contains("Install MinUI"));

        run(&card, &preview(&kit, &card, &request(PlanAction::Install)).unwrap());
        // The stock pak's firmware version check is commented out in the same reviewed step.
        let check = "#!/bin/sh\nSUPPORTED_VERSION=\"202304280000\"\nif [ $MIYOO_VERSION -gt $SUPPORTED_VERSION ]; then\n\texit 1\nfi\n./logowrite.elf\n";
        fs::write(card.join("Tools/miyoomini/Bootlogo.pak.disabled/launch.sh"), check).unwrap();
        let plan = preview(&kit, &card, &logo).unwrap();
        assert_eq!((plan.view.renames, plan.view.replaces), (1, 1), "{:#?}", plan.view.rows);
        assert_eq!(row(&plan, "Tools/miyoomini/Bootlogo.pak/launch.sh").kind, PlanRowKind::Replace);
        run(&card, &plan);
        let written = fs::read(card.join("Tools/miyoomini/Bootlogo.pak/logo.jpg")).unwrap();
        assert_eq!(image::load_from_memory(&written).unwrap().width(), 640);
        assert!(!card.join("Tools/miyoomini/Bootlogo.pak.disabled").exists());
        assert_eq!(
            fs::read_to_string(card.join("Tools/miyoomini/Bootlogo.pak/launch.sh")).unwrap(),
            "#!/bin/sh\nSUPPORTED_VERSION=\"202304280000\"\n# if [ $MIYOO_VERSION -gt $SUPPORTED_VERSION ]; then\n# \texit 1\n# fi\n./logowrite.elf\n"
        );
        let again = preview(&kit, &card, &logo).unwrap();
        assert_eq!((again.view.renames, again.view.replaces, again.view.adds), (0, 0, 0));

        // The Mini Flip uses the same pak with a larger logo, replaced only after review.
        let mut flip = logo.clone();
        flip.device = "miyoo-mini-flip".into();
        run(&card, &preview(&kit, &card, &PlanRequest { device: "miyoo-mini-flip".into(), ..request(PlanAction::Install) }).unwrap());
        let plan = preview(&kit, &card, &flip).unwrap();
        assert_eq!(plan.view.replaces, 1, "{:#?}", plan.view.rows);
        run(&card, &plan);
        let written = fs::read(card.join("Tools/miyoomini/Bootlogo.pak/logo.jpg")).unwrap();
        assert_eq!(image::load_from_memory(&written).unwrap().to_rgb8().dimensions(), (752, 560));
    }

    #[test]
    fn customizations_replace_earlier_files_after_review() {
        let (temp, card, folder) = fixture();
        let kit = imported_kit(temp.path());
        assert!(preview(&kit, &card, &request(PlanAction::Customizations)).unwrap_err().contains("Nothing to update"));
        // A tool added before the install goes on the card disabled (it is not in the keep list).
        put(&folder, "Tool.pak/launch.sh", b"#!/bin/sh\n");
        put(&folder, "Tool.pak/tool", b"elf");
        kit.add_pak("miyoomini", &folder.join("Tool.pak")).unwrap();
        run(&card, &preview(&kit, &card, &request(PlanAction::Install)).unwrap());

        put(&folder, "recent.png", &png(420, 560));
        put(&folder, "nes.png", &png(300, 300));
        put(&folder, "nes map.txt", b"SMB.nes\tMario\n");
        put(&folder, "v2/Tool.pak/launch.sh", b"#!/bin/sh\n# v2\n");
        put(&folder, "v2/Tool.pak/notes.txt", b"new file");
        put(&folder, "Extra.pak/launch.sh", b"#!/bin/sh\n");
        kit.set_image("menu/Recently Played.png", &folder.join("recent.png")).unwrap();
        kit.set_image("system/nes", &folder.join("nes.png")).unwrap();
        kit.set_image("system/game boy", &folder.join("nes.png")).unwrap();
        kit.set_map("nes", &folder.join("nes map.txt")).unwrap();
        kit.set_pak("miyoomini", "Tool", &folder.join("v2/Tool.pak")).unwrap();
        kit.add_pak("miyoomini", &folder.join("Extra.pak")).unwrap();
        // The card's Game Boy folder is gone; its image is noted, not placed.
        fs::remove_dir_all(card.join("Roms/01) Game Boy (GB)")).unwrap();

        let plan = preview(&kit, &card, &request(PlanAction::Customizations)).unwrap();
        assert_eq!((plan.view.adds, plan.view.replaces), (2, 4), "{:#?}", plan.view.rows);
        assert_eq!(row(&plan, "Tools/miyoomini/Extra.pak/launch.sh").kind, PlanRowKind::Add);
        for path in [".res/Recently Played.png", "Roms/.res/06) NES (FC).png", "Roms/06) NES (FC)/map.txt", "Tools/miyoomini/Tool.pak.disabled/launch.sh"] {
            assert_eq!(row(&plan, path).kind, PlanRowKind::Replace, "{path}");
        }
        assert_eq!(row(&plan, "Tools/miyoomini/Tool.pak.disabled/notes.txt").kind, PlanRowKind::Add);
        assert_eq!(row(&plan, "Roms/01) Game Boy (GB)").kind, PlanRowKind::Note);
        assert_eq!(fs::read(card.join(".res/Recently Played.png")).unwrap(), bundled("menu/Recently Played.png"), "preview must not write");
        run(&card, &plan);
        let written = image::load_from_memory(&fs::read(card.join(".res/Recently Played.png")).unwrap()).unwrap();
        assert_eq!((written.width(), written.height()), (360, 480), "fitted to the Mini Plus screen");
        assert_eq!(fs::read(card.join("Roms/06) NES (FC)/map.txt")).unwrap(), b"SMB.nes\tMario\n");
        assert_eq!(fs::read(card.join("Tools/miyoomini/Tool.pak.disabled/launch.sh")).unwrap(), b"#!/bin/sh\n# v2\n");
        assert!(card.join("Tools/miyoomini/Tool.pak.disabled/tool").is_file(), "other files are left in place");
        assert!(!card.join("Tools/miyoomini/Tool.pak").exists());
        assert_eq!(fs::read(card.join("Roms/.res/01) Game Boy (GB).png")).unwrap(), bundled("systems/Game Boy.png"), "noted, not replaced");
        let again = preview(&kit, &card, &request(PlanAction::Customizations)).unwrap();
        assert_eq!((again.view.adds, again.view.replaces), (0, 0), "{:#?}", again.view.rows);

        // A fresh install uses the owner's choices directly.
        let (_temp2, blank, _) = fixture();
        run(&blank, &preview(&kit, &blank, &request(PlanAction::Install)).unwrap());
        assert_eq!(fs::read(blank.join(".res/Recently Played.png")).unwrap(), fs::read(card.join(".res/Recently Played.png")).unwrap());
        assert_eq!(fs::read(blank.join("Roms/06) NES (FC)/map.txt")).unwrap(), b"SMB.nes\tMario\n");
        assert_eq!(fs::read(blank.join("Tools/miyoomini/Tool.pak.disabled/notes.txt")).unwrap(), b"new file");
        // An added tool outside the keep list is installed disabled.
        assert!(blank.join("Tools/miyoomini/Extra.pak.disabled/launch.sh").is_file());
        assert_ne!(fs::read(blank.join("Roms/.res/01) Game Boy (GB).png")).unwrap(), bundled("systems/Game Boy.png"));
    }
}
