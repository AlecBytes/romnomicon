use super::*;

#[cfg(windows)]
mod copy;
#[cfg(all(windows, test))]
pub(crate) use copy::copy_reviewed_bios;
#[cfg(windows)]
mod remove;
#[cfg(windows)]
pub(crate) use copy::same_spelling;
#[cfg(windows)]
pub use copy::{art_upload_targets, copy_missing, copy_missing_with, copy_with_bios, CopyControl};
#[cfg(windows)]
pub use remove::{preview_removal, remove_unlisted};

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RemovalFile {
    pub path: String,
    pub bytes: u64,
    created: std::time::SystemTime,
    modified: std::time::SystemTime,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovalPreview {
    pub files: Vec<RemovalFile>,
    pub total_bytes: u64,
}

#[derive(Default, Serialize)]
pub struct RemovalReport {
    pub removed: usize,
    pub issues: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CopyDirection {
    ToCard,
    ToLibrary,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CopySelection {
    pub index: usize,
    pub direction: CopyDirection,
}

#[derive(Default, Serialize)]
pub struct CopyReport {
    pub copied: usize,
    pub bios_copied: usize,
    pub artwork_copied: usize,
    pub artwork_issues: Vec<String>,
    pub issues: Vec<String>,
    pub cancelled: bool,
}

#[derive(Serialize)]
pub struct CopyProgress {
    pub checked: usize,
    pub total: usize,
    pub current: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonRow {
    pub system: String,
    pub path: String,
    pub left: Vec<String>,
    pub right: Vec<String>,
    pub left_blocked: Vec<String>,
    pub right_blocked: Vec<String>,
    pub left_ambiguous: bool,
    pub right_ambiguous: bool,
    pub status: &'static str,
}

#[derive(Serialize)]
pub struct Comparison {
    pub rows: Vec<ComparisonRow>,
    pub issues: Vec<String>,
    #[serde(skip)]
    pub library_base: PathBuf,
    #[serde(skip)]
    pub card_base: PathBuf,
}

#[derive(Serialize)]
#[serde(tag = "phase", rename_all = "kebab-case")]
pub enum ComparisonProgress {
    ScanSource,
    ScanDestination,
    MatchNames { checked: usize, total: usize },
}

type NameKey = (String, String);

struct Side {
    base: PathBuf,
    inventory: Inventory,
    single: Option<String>,
    names: BTreeMap<NameKey, Vec<String>>,
    blocked: BTreeMap<NameKey, Vec<String>>,
}

impl Side {
    fn open(root: &Path, systems: &BTreeSet<&str>) -> Outcome<Self> {
        Self::open_with(root, systems, &|| Ok(()))
    }

    fn open_with(
        root: &Path,
        systems: &BTreeSet<&str>,
        check: &dyn Fn() -> Outcome<()>,
    ) -> Outcome<Self> {
        check()?;
        let _guard = native::lock_path(root)?;
        let named_system = root
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(known_system);
        let single = if let Some(system) = named_system {
            Some(system)
        } else if systems.len() == 1 {
            let system = *systems.first().unwrap();
            let mut single = None;
            for entry in fs::read_dir(root).map_err(describe)?.filter_map(Result::ok) {
                check()?;
                if entry.file_type().is_ok_and(|kind| kind.is_file())
                    && entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| recognized(&format!("{system}/{name}")))
                {
                    single = Some(system);
                    break;
                }
            }
            single
        } else {
            None
        };
        let mut inventory = Inventory::default();
        let base = if single.is_some() {
            let parent = root
                .parent()
                .ok_or("Choose the system folder within a drive.")?;
            let name = root
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or("Unsupported system folder name.")?;
            systems::folder_name(name)?;
            walk_with(parent, name, &mut inventory, 1, false, check)?;
            parent.to_owned()
        } else {
            walk_with(root, "", &mut inventory, 0, false, check)?;
            root.to_owned()
        };
        let mut names: BTreeMap<NameKey, Vec<String>> = BTreeMap::new();
        for path in inventory.files.values() {
            check()?;
            if let Some(key) = path_key(single, path) {
                names.entry(key).or_default().push(path.clone());
            }
        }
        let blocked = blocked_names(single, &inventory, check)?;
        Ok(Self {
            base,
            inventory,
            single: single.map(str::to_owned),
            names,
            blocked,
        })
    }

    /// Index this side's launch entries (disc descriptors group their tracks)
    /// as logical list items. A descriptor that cannot be resolved blocks its row.
    fn launch_items(&mut self, check: &dyn Fn() -> Outcome<()>) -> Outcome<Vec<ListItem>> {
        let single = self.single.clone();
        let to_logical = |path: &str| {
            let (folder, tail) = path.split_once('/').ok_or("Missing system folder.")?;
            let system = single.clone().unwrap_or_else(|| system_id(folder));
            Ok(format!("{system}/{tail}"))
        };
        group_entries(&self.base, &mut self.inventory, &to_logical, &recognized, check)?;
        self.blocked = blocked_names(self.single.as_deref(), &self.inventory, check)?;
        let mut items = Vec::new();
        for path in self
            .inventory
            .entries
            .values()
            .map(|entry| &entry.path)
            .chain(&self.inventory.blocked)
        {
            check()?;
            let (Some((system, _)), Some((_, tail))) = (
                path_key(self.single.as_deref(), path),
                path.split_once('/'),
            ) else {
                continue;
            };
            let item = ListItem {
                system,
                path: tail.to_owned(),
                pc_hint: None,
            };
            if recognized(&format!("{}/{}", item.system, item.path)) && item.validate().is_ok() {
                items.push(item);
            }
        }
        Ok(items)
    }

    fn paths(&self, key: &NameKey) -> &[String] {
        self.names.get(key).map_or(&[], Vec::as_slice)
    }

    fn blocked_paths(&self, key: &NameKey) -> &[String] {
        self.blocked
            .get(&(key.0.clone(), fold(&key.1)))
            .map_or(&[], Vec::as_slice)
    }

    fn unique_source(&self, item: &ListItem, key: &NameKey) -> Option<&str> {
        let paths = self.paths(key);
        if let [path] = paths {
            return Some(path);
        }
        let mut candidates = paths.iter().filter(|path| {
            path.split_once('/')
                .is_some_and(|(_, tail)| tail == item.path)
        });
        let first = candidates.next()?;
        candidates.next().is_none().then_some(first.as_str())
    }
}

pub(crate) fn bios_rom_paths(
    library: &Path,
    card: &Path,
    items: &[ListItem],
    selections: &[CopySelection],
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<Vec<(String, String)>> {
    let systems = items.iter().map(|item| item.system.as_str()).collect();
    let sd = Side::open_with(card, &systems, check)?;
    let mut present = Vec::new();
    for path in sd.inventory.files.values() {
        check()?;
        if let Some((system, _)) = path_key(sd.single.as_deref(), path) {
            present.push((system, path.clone()));
        }
    }
    if selections
        .iter()
        .any(|entry| entry.direction == CopyDirection::ToCard)
    {
        let local = Side::open_with(library, &systems, check)?;
        for selection in selections
            .iter()
            .filter(|entry| entry.direction == CopyDirection::ToCard)
        {
            check()?;
            let item = items
                .get(selection.index)
                .ok_or("Compare the current list again.")?;
            item.validate()?;
            let key = item_key(item);
            if sd.paths(&key).is_empty()
                && sd.blocked_paths(&key).is_empty()
                && local.blocked_paths(&key).is_empty()
            {
                if let Some(path) = local
                    .unique_source(item, &key)
                    .filter(|path| recognized(path))
                {
                    present.push((item.system.clone(), path.to_owned()));
                }
            }
        }
    }
    Ok(present)
}

fn blocked_names(
    single: Option<&str>,
    inventory: &Inventory,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<BTreeMap<NameKey, Vec<String>>> {
    let mut blocked: BTreeMap<NameKey, Vec<String>> = BTreeMap::new();
    for path in &inventory.blocked {
        check()?;
        if let Some(key) = path_key(single, path) {
            blocked
                .entry((key.0, fold(&key.1)))
                .or_default()
                .push(path.clone());
        }
    }
    Ok(blocked)
}

fn filename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn path_key(single: Option<&str>, path: &str) -> Option<NameKey> {
    let (folder, relative) = path.split_once('/')?;
    let system = single
        .map(str::to_owned)
        .unwrap_or_else(|| system_id(folder));
    Some((system, filename(relative).to_owned()))
}

fn item_key(item: &ListItem) -> NameKey {
    (item.system.clone(), filename(&item.path).to_owned())
}

#[cfg(windows)]
fn check_separate_roots(library: &Path, card: &Path) -> Outcome<()> {
    let canonical = |path: &Path| {
        let path = fs::canonicalize(path).map_err(describe)?;
        if path
            .components()
            .any(|part| part.as_os_str().to_str().is_some_and(protected))
        {
            return Err("Choose a ROM folder outside protected directories.".to_owned());
        }
        Ok(PathBuf::from(fold(&path.to_string_lossy())))
    };
    let library = canonical(library)?;
    let card = canonical(card)?;
    if library.starts_with(&card) || card.starts_with(&library) {
        return Err("Choose separate, non-overlapping ROM folders.".into());
    }
    Ok(())
}

/// Compare the listed titles between two ROM folders. Matching is by canonical
/// system and exact filename; file contents are not compared.
pub fn compare(
    left: &Path,
    right: &Path,
    items: &[ListItem],
    progress: impl FnMut(ComparisonProgress),
) -> Outcome<Comparison> {
    compare_with(
        (left, "Source"),
        (right, "Destination"),
        items,
        progress,
        &|| Ok(()),
    )
}

/// [`compare`] with cancellation and caller-provided side names for errors.
pub fn compare_with(
    (left, left_name): (&Path, &str),
    (right, right_name): (&Path, &str),
    items: &[ListItem],
    mut progress: impl FnMut(ComparisonProgress),
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<Comparison> {
    for entry in items {
        entry.validate()?;
    }
    let systems = items.iter().map(|item| item.system.as_str()).collect();
    progress(ComparisonProgress::ScanSource);
    let left = Side::open_with(left, &systems, check)
        .map_err(|error| format!("{left_name}: {error}"))?;
    progress(ComparisonProgress::ScanDestination);
    let right = Side::open_with(right, &systems, check)
        .map_err(|error| format!("{right_name}: {error}"))?;
    let total = items.len();
    progress(ComparisonProgress::MatchNames { checked: 0, total });
    let mut rows = Vec::with_capacity(total);
    for (index, item) in items.iter().enumerate() {
        check()?;
        let key = item_key(item);
        let left_ambiguous = !left.paths(&key).is_empty()
            && right.paths(&key).is_empty()
            && left.unique_source(item, &key).is_none();
        let right_ambiguous = !right.paths(&key).is_empty()
            && left.paths(&key).is_empty()
            && right.unique_source(item, &key).is_none();
        rows.push(row(item, &left, &right, left_ambiguous, right_ambiguous));
        let checked = index + 1;
        if checked % 128 == 0 || checked == total {
            progress(ComparisonProgress::MatchNames { checked, total });
        }
    }
    Ok(finish(rows, left, left_name, right, right_name))
}

/// One side of a whole-inventory comparison.
pub struct InventorySide<'a> {
    pub root: &'a Path,
    /// Indexed entries (the managed library). `None` scans the folder.
    pub items: Option<Vec<ListItem>>,
    pub name: &'a str,
}

/// Compare everything on both sides. Returns one logical item per row, in row
/// order, so a reviewed transfer can refer to rows by index. A filename found at
/// several paths on one side and nowhere on the other needs review.
pub fn compare_inventories(
    source: InventorySide<'_>,
    destination: InventorySide<'_>,
    mut progress: impl FnMut(ComparisonProgress),
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<(Vec<ListItem>, Comparison)> {
    progress(ComparisonProgress::ScanSource);
    let (left, left_items) = open_inventory(&source, BTreeSet::new(), check)
        .map_err(|error| format!("{}: {error}", source.name))?;
    progress(ComparisonProgress::ScanDestination);
    let source_systems = left_items.iter().map(|item| item.system.clone()).collect();
    let (right, right_items) = open_inventory(&destination, source_systems, check)
        .map_err(|error| format!("{}: {error}", destination.name))?;
    // The source item wins, so a transfer refers to the source's own path.
    let mut union = BTreeMap::<NameKey, ListItem>::new();
    for item in left_items.into_iter().chain(right_items) {
        union.entry(item_key(&item)).or_insert(item);
    }
    let total = union.len();
    progress(ComparisonProgress::MatchNames { checked: 0, total });
    let mut items = Vec::with_capacity(total);
    let mut rows = Vec::with_capacity(total);
    for (index, (key, item)) in union.into_iter().enumerate() {
        check()?;
        let left_ambiguous = left.paths(&key).len() > 1 && right.paths(&key).is_empty();
        let right_ambiguous = right.paths(&key).len() > 1 && left.paths(&key).is_empty();
        rows.push(row(&item, &left, &right, left_ambiguous, right_ambiguous));
        items.push(item);
        let checked = index + 1;
        if checked % 128 == 0 || checked == total {
            progress(ComparisonProgress::MatchNames { checked, total });
        }
    }
    let comparison = finish(rows, left, source.name, right, destination.name);
    Ok((items, comparison))
}

/// Open one side and return its entries. `systems` lets a loose folder holding a
/// single other-side system be read as that system's folder.
fn open_inventory(
    side: &InventorySide<'_>,
    mut systems: BTreeSet<String>,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<(Side, Vec<ListItem>)> {
    for item in side.items.iter().flatten() {
        item.validate()?;
        systems.insert(item.system.clone());
    }
    let systems = systems.iter().map(String::as_str).collect();
    let mut opened = Side::open_with(side.root, &systems, check)?;
    let items = match &side.items {
        Some(items) => items.clone(),
        None => opened.launch_items(check)?,
    };
    Ok((opened, items))
}

fn row(
    item: &ListItem,
    left: &Side,
    right: &Side,
    left_ambiguous: bool,
    right_ambiguous: bool,
) -> ComparisonRow {
    let key = item_key(item);
    let left_paths = left.paths(&key);
    let right_paths = right.paths(&key);
    let left_blocked = left.blocked_paths(&key);
    let right_blocked = right.blocked_paths(&key);
    let status = match (left_paths.is_empty(), right_paths.is_empty()) {
        (false, false) => "matching",
        _ if !left_blocked.is_empty()
            || !right_blocked.is_empty()
            || left_ambiguous
            || right_ambiguous =>
        {
            "needs-review"
        }
        (true, true) => "missing",
        (false, true) => "only-a",
        (true, false) => "only-b",
    };
    ComparisonRow {
        system: item.system.clone(),
        path: item.path.clone(),
        left: left_paths.to_vec(),
        right: right_paths.to_vec(),
        left_blocked: left_blocked.to_vec(),
        right_blocked: right_blocked.to_vec(),
        left_ambiguous,
        right_ambiguous,
        status,
    }
}

fn finish(
    rows: Vec<ComparisonRow>,
    left: Side,
    left_name: &str,
    right: Side,
    right_name: &str,
) -> Comparison {
    let issues = [(left_name, &left), (right_name, &right)]
        .into_iter()
        .flat_map(|(name, side)| {
            side.inventory
                .issues
                .iter()
                .map(move |issue| format!("{name}: {issue}"))
        })
        .collect();
    Comparison {
        rows,
        issues,
        library_base: left.base,
        card_base: right.base,
    }
}
