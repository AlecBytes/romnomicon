use super::*;
use sha2::{Digest, Sha256};
use std::io::{Seek, Write};

const CANCELLED: &str = "Copy cancelled.";

pub struct CopyControl<'a> {
    pub cancelled: &'a dyn Fn() -> bool,
    pub progress: &'a dyn Fn(CopyProgress),
    pub destinations: &'a BTreeMap<String, String>,
}

impl CopyControl<'_> {
    fn check(&self) -> Outcome<()> {
        if (self.cancelled)() {
            Err(CANCELLED.into())
        } else {
            Ok(())
        }
    }
}

pub fn copy_missing(
    library: &Path,
    card: &Path,
    items: &[ListItem],
    selections: &[CopySelection],
    check_card: impl Fn() -> Outcome<()>,
) -> Outcome<CopyReport> {
    copy_missing_with(
        library,
        card,
        items,
        selections,
        check_card,
        &CopyControl {
            cancelled: &|| false,
            progress: &|_| {},
            destinations: &BTreeMap::new(),
        },
    )
}

pub fn copy_missing_with(
    library: &Path,
    card: &Path,
    items: &[ListItem],
    selections: &[CopySelection],
    check_card: impl Fn() -> Outcome<()>,
    control: &CopyControl<'_>,
) -> Outcome<CopyReport> {
    finish_copy(run_copy(
        library, card, items, selections, None, check_card, control,
    ))
}

/// Return the card system folder and launch path each selected upload will use.
pub fn art_upload_targets(
    card: &Path,
    items: &[ListItem],
    selections: &[CopySelection],
    comparison: &Comparison,
    control: &CopyControl<'_>,
) -> Outcome<BTreeMap<usize, (PathBuf, PathBuf)>> {
    let systems = items.iter().map(|item| item.system.as_str()).collect();
    let sd = Side::open_with(card, &systems, &|| control.check())?;
    let mut targets = BTreeMap::new();
    for selection in selections
        .iter()
        .filter(|selection| selection.direction == CopyDirection::ToCard)
    {
        let index = selection.index;
        let (Some(item), Some(row)) = (items.get(index), comparison.rows.get(index)) else {
            continue;
        };
        let [source] = row.left.as_slice() else {
            continue;
        };
        let Some((source_folder, tail)) = source.split_once('/') else {
            continue;
        };
        let system = target_folder(
            card,
            &sd,
            &item.system,
            source_folder,
            CopyDirection::ToCard,
            control.destinations,
        )?;
        let path = system.join(rom_path(tail)?);
        targets.insert(index, (system, path));
    }
    Ok(targets)
}

pub fn copy_with_bios(
    inputs: &bios::BiosInputs<'_>,
    approved_id: &str,
    check_card: impl Fn() -> Outcome<()>,
    control: &CopyControl<'_>,
) -> Outcome<CopyReport> {
    copy_reviewed_bios(inputs, approved_id, check_card, control, || {
        bios::preview(inputs, &|| control.check())
    })
}

pub(crate) fn copy_reviewed_bios(
    inputs: &bios::BiosInputs<'_>,
    approved_id: &str,
    check_card: impl Fn() -> Outcome<()>,
    control: &CopyControl<'_>,
    preview: impl FnOnce() -> Outcome<bios::BiosPreview>,
) -> Outcome<CopyReport> {
    finish_copy((|| {
        let _volume_guard = native::lock_path(inputs.card)?;
        let _source_guard = native::lock_path(inputs.local_bios)?;
        check_card()?;
        let plan = preview()?;
        check_card()?;
        if plan.id != approved_id {
            return Err("The BIOS proposal changed. Compare again before copying.".into());
        }
        run_copy(
            inputs.library,
            inputs.sd_roms,
            inputs.items,
            inputs.selections,
            Some((inputs, &plan)),
            check_card,
            control,
        )
    })())
}

fn finish_copy(result: Outcome<CopyReport>) -> Outcome<CopyReport> {
    match result {
        Err(error) if error == CANCELLED => Ok(CopyReport {
            cancelled: true,
            ..CopyReport::default()
        }),
        result => result,
    }
}

fn run_copy(
    library: &Path,
    card: &Path,
    items: &[ListItem],
    selections: &[CopySelection],
    bios_plan: Option<(&bios::BiosInputs<'_>, &bios::BiosPreview)>,
    check_card: impl Fn() -> Outcome<()>,
    control: &CopyControl<'_>,
) -> Outcome<CopyReport> {
    control.check()?;
    let _library_guard = native::lock_path(library)?;
    let _card_guard = native::lock_path(card)?;
    check_card()?;
    check_separate_roots(library, card)?;
    let systems = items.iter().map(|item| item.system.as_str()).collect();
    for selection in selections {
        items
            .get(selection.index)
            .ok_or("Compare the current list again.")?
            .validate()?;
    }
    let local = Side::open_with(library, &systems, &|| control.check())?;
    let sd = Side::open_with(card, &systems, &|| control.check())?;
    let total = selections.len() + bios_plan.map_or(0, |(_, plan)| plan.jobs().count());
    let mut seen = BTreeSet::new();
    let mut report = CopyReport::default();
    for (checked, selection) in selections.iter().enumerate() {
        if (control.cancelled)() {
            report.cancelled = true;
            break;
        }
        let item = &items[selection.index];
        let key = item_key(item);
        if !seen.insert(key.clone()) {
            continue;
        }
        (control.progress)(CopyProgress {
            checked,
            total,
            current: item.path.clone(),
        });
        if let Err(issue) = check_card() {
            report.issues.push(issue);
            break;
        }
        let (source, destination, root) = match selection.direction {
            CopyDirection::ToCard => (&local, &sd, card),
            CopyDirection::ToLibrary => (&sd, &local, library),
        };
        let result = (|| {
            if !destination.paths(&key).is_empty()
                || !destination.blocked_paths(&key).is_empty()
                || !source.blocked_paths(&key).is_empty()
            {
                return Err("The comparison changed or this ROM needs review.".into());
            }
            let path = source
                .unique_source(item, &key)
                .ok_or("Choose a ROM with one source path and compare again.")?;
            if !recognized(&format!("{}/{}", item.system, filename(path))) {
                return Err("Unsupported ROM format for copying.".into());
            }
            let mut files = Vec::new();
            resolve(
                &source.base,
                &source.inventory.files,
                path,
                &mut BTreeSet::new(),
                &mut BTreeSet::new(),
                &mut files,
                0,
            )?;
            copy_entry(
                source,
                destination,
                root,
                item,
                &Entry {
                    path: path.to_owned(),
                    files,
                },
                &check_card,
                control,
                selection.direction,
            )
        })();
        match result {
            Ok(()) => report.copied += 1,
            Err(issue) => {
                if issue != CANCELLED {
                    report.issues.push(format!("{} — {issue}", item.path));
                }
                if (control.cancelled)() {
                    report.cancelled = true;
                    break;
                }
            }
        }
    }
    if let Some((inputs, plan)) = bios_plan {
        if !report.cancelled && report.issues.is_empty() {
            for (index, job) in plan.jobs().enumerate() {
                if (control.cancelled)() {
                    report.cancelled = true;
                    break;
                }
                let target = job.destination.as_deref().expect("ready BIOS destination");
                (control.progress)(CopyProgress {
                    checked: selections.len() + index,
                    total,
                    current: target.into(),
                });
                if let Err(issue) = check_card() {
                    report.issues.push(issue);
                    break;
                }
                match copy_bios_file(inputs, job, &check_card, control) {
                    Ok(()) => report.bios_copied += 1,
                    Err(issue) => {
                        if issue != CANCELLED {
                            report.issues.push(format!("{target} — {issue}"));
                        }
                        report.cancelled = (control.cancelled)();
                        break;
                    }
                }
            }
        }
    }
    Ok(report)
}

fn copy_bios_file(
    inputs: &bios::BiosInputs<'_>,
    job: &bios::BiosRow,
    check_card: &impl Fn() -> Outcome<()>,
    control: &CopyControl<'_>,
) -> Outcome<()> {
    let source = job
        .source
        .as_deref()
        .ok_or("Missing verified BIOS source.")?;
    let expected = job.fingerprint.ok_or("Missing verified BIOS hash.")?;
    let destination = job
        .destination
        .as_deref()
        .ok_or("Missing BIOS destination.")?;
    let (folder, filename) = destination
        .rsplit_once('/')
        .ok_or("Missing BIOS filename.")?;
    relative(filename)?;
    let (_source_guards, mut from) = bios::open_source(inputs.local_bios, source)?;
    if from.metadata().map_err(describe)?.len() != job.bytes
        || digest(&mut from, control)? != expected
    {
        return Err("The source changed. Compare again.".into());
    }
    from.rewind().map_err(describe)?;
    native::check_space(inputs.card, job.bytes, job.bytes)?;
    check_card()?;
    let (parent, _destination_guards) = bios::bios_destination(inputs.card, folder, true)?;
    let parent = parent.ok_or("Missing BIOS destination folder.")?;
    if bios::exact_entry(&parent, filename)?.is_some() {
        return Err("A destination BIOS file already exists. Compare again.".into());
    }
    checked_copy(
        &mut from,
        &parent,
        &parent.join(filename),
        expected,
        &|| {
            check_card()?;
            if bios::exact_entry(&parent, filename)?.is_some() {
                return Err("A destination BIOS file already exists. Compare again.".into());
            }
            Ok(())
        },
        control,
    )
}

fn target_folder(
    root: &Path,
    destination: &Side,
    system: &str,
    source_folder: &str,
    direction: CopyDirection,
    destinations: &BTreeMap<String, String>,
) -> Outcome<PathBuf> {
    if let Some(single) = &destination.single {
        return if single == system {
            Ok(root.to_owned())
        } else {
            Err("The destination is a different system folder.".into())
        };
    }
    let key = format!(
        "{}:{system}",
        match direction {
            CopyDirection::ToCard => "to-card",
            CopyDirection::ToLibrary => "to-library",
        }
    );
    if let Some(chosen) = destinations.get(&key) {
        systems::folder_name(chosen)?;
        let existing = library_systems(root)?
            .into_iter()
            .find(|folder| folder.eq_ignore_ascii_case(chosen));
        if let Some(existing) = existing {
            if system_id(&existing) != system {
                return Err("The approved destination now identifies a different system.".into());
            }
            return Ok(root.join(existing));
        }
        if system_id(chosen) != system {
            return Err(
                "The approved new destination no longer identifies the requested system.".into(),
            );
        }
        return Ok(root.join(chosen));
    }
    let source_folder = if system_id(source_folder) == system {
        source_folder
    } else {
        system
    };
    systems::folder_name(source_folder)?;
    let mut aliases = library_systems(root)?;
    aliases.retain(|folder| system_id(folder) == system);
    if let Some(exact) = aliases
        .iter()
        .find(|folder| folder.eq_ignore_ascii_case(source_folder))
    {
        return Ok(root.join(exact));
    }
    match aliases.as_slice() {
        [] => Err("No destination system folder exists. Review and approve the proposed folder before copying.".into()),
        [alias] => Ok(root.join(alias)),
        _ => {
            Err("Several destination folders match this system. Review their layout first.".into())
        }
    }
}

fn copy_entry(
    source: &Side,
    destination: &Side,
    root: &Path,
    item: &ListItem,
    entry: &Entry,
    check_card: &impl Fn() -> Outcome<()>,
    control: &CopyControl<'_>,
    direction: CopyDirection,
) -> Outcome<()> {
    let (source_folder, _) = entry.path.split_once('/').ok_or("Missing system folder.")?;
    let folder = target_folder(
        root,
        destination,
        &item.system,
        source_folder,
        direction,
        control.destinations,
    )?;
    let mut jobs = Vec::new();
    let mut total = 0u64;
    let mut largest = 0;
    let mut existing = Vec::new();
    for path in &entry.files {
        control.check()?;
        let (_source_guards, mut from) = read_relative(&source.base, path)?;
        let bytes = from.metadata().map_err(describe)?.len();
        let expected = digest(&mut from, control)?;
        let (_, tail) = path.split_once('/').ok_or("Missing system folder.")?;
        let target = folder.join(rom_path(tail)?);
        let parent = target.parent().ok_or("Missing destination parent.")?;
        let (parent_exists, guards) = destination_directories(root, parent, false)?;
        if parent_exists {
            check_parent_spelling(parent, tail)?;
        }
        let metadata = if parent_exists {
            fs::symlink_metadata(&target)
        } else {
            Err(io::ErrorKind::NotFound.into())
        };
        match metadata {
            Ok(_) if path == &entry.path => return Err("A destination ROM already exists.".into()),
            Ok(_) => {
                let mut file = native::open_regular(&target)?;
                if digest(&mut file, control)? != expected || !same_spelling(&target, tail)? {
                    return Err(format!("A destination dependency differs: {tail}."));
                }
                existing.push((guards, file));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                total = total.checked_add(bytes).ok_or("Copy size overflow.")?;
                largest = largest.max(bytes);
                jobs.push((path, tail, target, expected, bytes));
            }
            Err(error) => return Err(describe(error)),
        }
    }
    native::check_space(root, total, largest)?;
    // Inventory dependencies are ordered before any descriptors that reference them.
    for (path, tail, target, expected, bytes) in jobs {
        control.check()?;
        check_card()?;
        let (_source_guards, mut from) = read_relative(&source.base, path)?;
        if from.metadata().map_err(describe)?.len() != bytes {
            return Err("The source changed. Compare again.".into());
        }
        let parent = target.parent().ok_or("Missing destination parent.")?;
        let (_, destination_guards) = destination_directories(root, parent, true)?;
        check_parent_spelling(parent, tail)?;
        checked_copy(&mut from, parent, &target, expected, check_card, control)?;
        if path != &entry.path {
            let mut file = native::open_regular(&target)?;
            if digest(&mut file, control)? != expected {
                return Err(format!("The published dependency changed: {tail}."));
            }
            existing.push((destination_guards, file));
        }
    }
    Ok(())
}

fn check_parent_spelling(parent: &Path, tail: &str) -> Outcome<()> {
    if let Some((relative, _)) = tail.rsplit_once('/') {
        if !same_spelling(parent, relative)? {
            return Err(format!("Destination folder spelling differs: {relative}."));
        }
    }
    Ok(())
}

fn same_spelling(path: &Path, tail: &str) -> Outcome<bool> {
    let actual = fs::canonicalize(path).map_err(describe)?;
    // Match spelling within the system folder, including nested components.
    Ok(actual
        .components()
        .rev()
        .take(tail.split('/').count())
        .map(|part| part.as_os_str())
        .eq(tail.rsplit('/').map(std::ffi::OsStr::new)))
}

fn destination_directories(root: &Path, parent: &Path, create: bool) -> Outcome<(bool, Vec<File>)> {
    let rest = parent
        .strip_prefix(root)
        .map_err(|_| "Destination escapes the ROM folder.")?;
    let mut path = root.to_owned();
    let mut guards = native::lock_path(root)?;
    for part in rest {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(_) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if !create {
                    return Ok((false, guards));
                }
                match fs::create_dir(&path) {
                    Ok(()) => (),
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                    Err(error) => return Err(describe(error)),
                }
            }
            Err(error) => return Err(describe(error)),
        }
        guards.push(native::lock_dir(&path)?);
    }
    Ok((true, guards))
}

fn transfer(from: &mut File, to: &mut impl Write, control: &CopyControl<'_>) -> Outcome<()> {
    let mut buffer = vec![0; 256 * 1024];
    loop {
        control.check()?;
        match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(bytes) => {
                control.check()?;
                to.write_all(&buffer[..bytes]).map_err(describe)?;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => (),
            Err(error) => return Err(describe(error)),
        }
    }
}

fn digest(file: &mut File, control: &CopyControl<'_>) -> Outcome<[u8; 32]> {
    file.rewind().map_err(describe)?;
    let mut hash = Sha256::new();
    transfer(file, &mut hash, control)?;
    Ok(hash.finalize().into())
}

fn checked_copy(
    from: &mut File,
    parent: &Path,
    target: &Path,
    expected: [u8; 32],
    check_card: &impl Fn() -> Outcome<()>,
    control: &CopyControl<'_>,
) -> Outcome<()> {
    control.check()?;
    let temp = parent.join(format!(".{}.romcurator-part", uuid::Uuid::new_v4()));
    let mut staged = native::stage(&temp)?;
    let result = (|| {
        transfer(from, &mut staged, control)?;
        control.check()?;
        staged.flush().map_err(describe)?;
        staged.sync_all().map_err(describe)?;
        if digest(&mut staged, control)? != expected {
            return Err("Copied bytes did not match the comparison.".into());
        }
        check_card()?;
        control.check()?;
        native::publish(&staged, target)
    })();
    if let Err(issue) = result {
        return match native::delete_open_file(&staged) {
            Ok(()) => Err(issue),
            Err(cleanup) => Err(format!(
                "{issue} Partial file at {}: {cleanup}",
                temp.display()
            )),
        };
    }
    Ok(())
}
