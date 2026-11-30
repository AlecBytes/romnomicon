use super::*;

impl RemovalFile {
    fn snapshot(path: &str, file: &File) -> Outcome<Self> {
        let metadata = file.metadata().map_err(describe)?;
        Ok(Self {
            path: path.to_owned(),
            bytes: metadata.len(),
            created: metadata.created().map_err(describe)?,
            modified: metadata.modified().map_err(describe)?,
        })
    }
}

struct Plan {
    base: PathBuf,
    preview: RemovalPreview,
    descriptors: BTreeMap<String, RemovalFile>,
}

pub fn preview_removal(library: &Path, card: &Path, items: &[ListItem]) -> Outcome<RemovalPreview> {
    let _library_guard = native::lock_path(library)?;
    let _card_guard = native::lock_path(card)?;
    check_separate_roots(library, card)?;
    Ok(plan(card, items)?.preview)
}

fn plan(card: &Path, items: &[ListItem]) -> Outcome<Plan> {
    if items.is_empty() {
        return Err("Choose a ROM list with at least one entry before removing files.".into());
    }
    let mut keep_keys = BTreeSet::new();
    for item in items {
        item.validate()?;
        let (system, name) = item_key(item);
        keep_keys.insert((system, fold(&name)));
    }
    let systems = items.iter().map(|item| item.system.as_str()).collect();
    let side = Side::open(card, &systems)?;
    if side.single.as_deref().is_some_and(|system| {
        card.file_name()
            .and_then(|name| name.to_str())
            .and_then(known_system)
            != Some(system)
    }) {
        return Err(
            "Choose a ROM root with system folders or a folder named for a recognized system."
                .into(),
        );
    }
    if let Some(issue) = side.inventory.issues.first() {
        return Err(format!(
            "Removal stopped because the ROM folder could not be checked safely. {issue}"
        ));
    }

    let mut protected_paths = BTreeSet::new();
    let mut candidates = BTreeSet::new();
    let mut descriptors = BTreeMap::new();
    let mut descriptor_sizes = BTreeMap::new();
    for path in side.inventory.files.values() {
        let Some((system, name)) = path_key(side.single.as_deref(), path) else {
            continue;
        };
        let listed = keep_keys.contains(&(system.clone(), fold(&name)));
        let allowed = known_system(&system).is_some();
        if listed {
            protected_paths.insert(path.clone());
        }
        if matches!(
            extension(path).as_str(),
            "ccd" | "gdi" | "toc" | "mds" | "m3u8"
        ) {
            return Err(format!(
                "Removal stopped because {path} uses an unsupported disc descriptor."
            ));
        }
        if matches!(extension(path).as_str(), "cue" | "m3u") {
            let (_guards, file) = read_relative(&side.base, path)?;
            descriptors.insert(path.clone(), RemovalFile::snapshot(path, &file)?);
            let mut files = Vec::new();
            resolve(
                &side.base,
                &side.inventory.files,
                path,
                &mut BTreeSet::new(),
                &mut BTreeSet::new(),
                &mut files,
                0,
            )
            .map_err(|error| {
                format!("Removal stopped because {path} could not be checked. {error}")
            })?;
            descriptor_sizes.insert(path.clone(), files.len());
            if allowed && !listed {
                candidates.extend(files);
            } else {
                protected_paths.extend(files);
            }
        } else if allowed && !listed && recognized(&format!("{system}/{name}")) {
            candidates.insert(path.clone());
        }
    }

    let mut paths: Vec<_> = candidates.difference(&protected_paths).collect();
    // Remove parent playlists and descriptors before their dependencies. A parent has
    // a strictly larger dependency closure, including itself, than any child.
    paths.sort_by(|a, b| {
        descriptor_sizes
            .get(*b)
            .cmp(&descriptor_sizes.get(*a))
            .then_with(|| a.cmp(b))
    });
    let files: Vec<_> = paths
        .into_iter()
        .map(|path| {
            let (_guards, file) = read_relative(&side.base, path)?;
            RemovalFile::snapshot(path, &file)
        })
        .collect::<Outcome<_>>()?;
    let total_bytes = files.iter().map(|file| file.bytes).sum();
    Ok(Plan {
        base: side.base,
        preview: RemovalPreview { files, total_bytes },
        descriptors,
    })
}

pub fn remove_unlisted(
    library: &Path,
    card: &Path,
    items: &[ListItem],
    approved: &RemovalPreview,
    check_card: impl Fn() -> Outcome<()>,
) -> Outcome<RemovalReport> {
    let _library_guard = native::lock_path(library)?;
    let _card_guard = native::lock_path(card)?;
    check_card()?;
    check_separate_roots(library, card)?;
    let plan = plan(card, items)?;
    if &plan.preview != approved {
        return Err(
            "The removal preview has changed. Review a fresh preview before deleting files.".into(),
        );
    }
    let mut descriptors = BTreeMap::new();
    for (path, expected) in plan.descriptors {
        let (guards, file) = read_relative(&plan.base, &path)?;
        if RemovalFile::snapshot(&path, &file)? != expected {
            return Err(format!(
                "{path} changed. Review a fresh preview before deleting files."
            ));
        }
        descriptors.insert(path, (guards, file));
    }
    let mut report = RemovalReport::default();
    for entry in plan.preview.files {
        let result = (|| {
            check_card()?;
            let target = plan.base.join(rom_path(&entry.path)?);
            let _guards =
                native::lock_path(target.parent().ok_or("Missing ROM parent directory.")?)?;
            // Release the read-only descriptor handle immediately before reopening it for deletion.
            drop(descriptors.remove(&entry.path));
            let file = native::open_removable_file(&target)?;
            if RemovalFile::snapshot(&entry.path, &file)? != entry {
                return Err("The file changed after review.".into());
            }
            check_card()?;
            native::delete_open_file(&file)
        })();
        match result {
            Ok(()) => report.removed += 1,
            Err(issue) => {
                report.issues.push(format!("{} — {issue}", entry.path));
                break;
            }
        }
    }
    Ok(report)
}
