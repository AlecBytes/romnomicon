use super::*;
use std::io::{Seek, SeekFrom};
#[derive(Clone, Serialize, Deserialize)]
pub struct Part {
    pub source: PathBuf,
    pub path: String,
    pub hashes: RawHashes,
    pub existing: bool,
    pub(crate) identity: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Art {
    pub source: PathBuf,
    pub kind: ArtworkKind,
    pub digest: String,
    pub size: u64,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Item {
    pub system: String,
    pub source: PathBuf,
    pub path: String,
    pub status: String,
    pub duplicate: bool,
    pub parts: Vec<Part>,
    pub artwork: Vec<Art>,
    context: String,
    evidence: String,
    /// How the system was decided: "file type", "file header", "reference match" or "folder name".
    #[serde(default)]
    pub detected: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct ImportPlan {
    pub id: String,
    pub items: Vec<Item>,
    pub issues: Vec<String>,
    pub unmapped: Vec<String>,
    pub bytes: u64,
    pub largest: u64,
    pub free: u64,
    /// Bundled reference dataset per canonical system, e.g. "No-Intro 20261127-011146".
    #[serde(default)]
    pub datasets: BTreeMap<String, String>,
    /// Fingerprint of the reference data used for this preview.
    #[serde(default)]
    reference: String,
    binding: Binding,
    roots: Vec<(PathBuf, String)>,
    mapping_revision: String,
    revision: u64,
}
impl ImportPlan {
    pub fn sources(&self) -> impl Iterator<Item = &Path> {
        self.roots.iter().map(|(p, _)| p.as_path())
    }
}
/// Progress for long library jobs. Byte totals are zero while still unknown.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Progress {
    /// "discover", "hash" or "import".
    pub phase: &'static str,
    pub current: String,
    pub items_done: usize,
    pub items_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
}
#[derive(Default, Serialize)]
pub struct ImportResult {
    pub imported: usize,
    pub duplicates: usize,
    pub issues: Vec<String>,
}
fn suffix(name: &str, hash: &str, n: usize) -> Outcome<String> {
    if !hash.is_ascii()||hash.len()!=64{return Err("Invalid SHA-256 fingerprint.".into())}
    let (stem, ext) = name.rsplit_once('.').ok_or("Missing extension")?;
    Ok(format!("{stem}-{}.{ext}", &hash[..n]))
}
fn tail(name: &str) -> Outcome<&str> {
    name.split_once('/')
        .map(|(_, tail)| tail)
        .ok_or_else(|| "Missing system folder".into())
}
fn directories(root: &Path, path: &str) -> Outcome<Vec<File>> {
    let rel = rom_path(path)?;
    let mut guards = native::lock_path(root)?;
    let mut parent = root.to_owned();
    for part in rel.parent().ok_or("Missing parent")?.components() {
        parent.push(part);
        match fs::create_dir(&parent) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(describe(e)),
        }
        guards.push(native::lock_dir(&parent)?);
        if !crate::workflow::same_spelling(
            &parent,
            parent
                .strip_prefix(root)
                .map_err(describe)?
                .to_str()
                .ok_or("Invalid path")?
                .replace('\\', "/")
                .as_str(),
        )? {
            return Err("Destination directory spelling changed.".into());
        }
    }
    Ok(guards)
}
impl Library {
    pub fn preview(
        &self,
        mut roots: Vec<PathBuf>,
        art: bool,
        check: Check,
        progress: &dyn Fn(&Progress),
    ) -> Outcome<ImportPlan> {
        let _writer = self.writer()?;
        if roots.is_empty() {
            return Err("Choose at least one source folder.".into());
        }
        let mut plan = ImportPlan {
            id: uid(),
            items: vec![],
            issues: vec![],
            unmapped: vec![],
            bytes: 0,
            largest: 0,
            free: native::available_space(&self.binding.root).map_err(describe)?,
            datasets: self.reference_datasets()?,
            reference: self.reference_id(),
            binding: self.binding.clone(),
            roots: vec![],
            mapping_revision: json(&active_mappings())?,
            revision: self.revision()?,
        };
        if self.reference.is_none() {
            plan.issues.push(
                "Bundled ROM reference data is unavailable, so ROMs cannot be identified. See Settings for details.".into(),
            );
        }
        let mut reserved = BTreeMap::<String, (String, String)>::new();
        let mut stmt=self.db.prepare("SELECT path,hashes FROM file").map_err(describe)?;
        let mut rows=stmt.query([]).map_err(describe)?;
        while let Some(r)=rows.next().map_err(describe)?{
            let path:String=r.get(0).map_err(describe)?;
            let h:RawHashes=serde_json::from_str(&r.get::<_,String>(1).map_err(describe)?).map_err(describe)?;
            reserved.insert(fold(&path),(h.sha256,path));
        }
        let mut contexts = BTreeMap::<(String, String), String>::new();
        let mut candidates = Vec::new();
        roots.sort();
        roots.dedup();
        for root in roots {
            check()?;
            separate_source(&root, &self.binding.root)?;
            let _guards = native::lock_path(&root)?;
            if root
                .components()
                .any(|part| part.as_os_str().to_str().is_some_and(protected))
            {
                return Err("Choose a ROM source outside protected folders.".into());
            }
            plan.roots.push((root.clone(), volume(&root)?));
            progress(&Progress {
                phase: "discover",
                current: root.display().to_string(),
                items_done: candidates.len(),
                ..Progress::default()
            });
            // Systems are detected from each file, so a source can be a single
            // system folder, a folder of system folders, or loose files.
            let inv = crate::scan_tree_with(&root, check)?;
            plan.issues.extend(inv.issues);
            let root_name = root.file_name().and_then(|n| n.to_str()).unwrap_or("").to_owned();
            // Unzipped arcade-style sets are reported once per set, not once per chip file.
            let mappings = active_mappings();
            let mut unpacked = BTreeMap::<String, (String, usize)>::new();
            let mut in_unpacked = BTreeSet::new();
            for path in inv.files.values() {
                if detect::incidental(path) {
                    continue;
                }
                if let Some((set, system)) = detect::unpacked_set(&root_name, path, &mappings) {
                    unpacked.entry(set).or_insert((system, 0)).1 += 1;
                    in_unpacked.insert(path.clone());
                }
            }
            for (set, (system, files)) in unpacked {
                let label = systems::system_label(&system);
                plan.issues.push(match set.strip_suffix('/') {
                    Some(folder) => format!(
                        "Excluded: {set} — an unzipped {label} set ({files} file{}). {label} games must be one .zip or .7z per game, named after the set, such as {}.zip.",
                        if files == 1 { "" } else { "s" },
                        folder.rsplit('/').next().unwrap_or(folder),
                    ),
                    None => format!("Excluded: {set} — {label} games must be zipped sets (.zip or .7z), not loose files."),
                });
            }
            let used: BTreeSet<_> = inv.entries.values().flat_map(|e| e.files.iter()).collect();
            for path in inv.files.values() {
                if !used.contains(path) && !in_unpacked.contains(path) && systems::known_extension(&extension(path)) {
                    plan.issues.push(format!("Excluded: {path} — it could not be grouped into a game; see its other note."))
                }
            }
            let mut unknown = BTreeSet::new();
            for entry in inv.entries.into_values() {
                check()?;
                match self.detect(&root, &root_name, &entry, check)? {
                    detect::Detected::System(system, basis) => {
                        let (base, tails) = detect::placement(&root, &root_name, &entry, &system)?;
                        let files: Vec<String> = tails.iter().map(|t| format!("{system}/{t}")).collect();
                        let path = files.last().cloned().ok_or("Empty launch group")?;
                        if candidates.len() % 50 == 0 {
                            progress(&Progress {
                                phase: "discover",
                                current: root.join(rom_path(&entry.path)?).display().to_string(),
                                items_done: candidates.len(),
                                ..Progress::default()
                            });
                        }
                        candidates.push((base, system, Entry { path, files }, basis));
                    }
                    detect::Detected::Ignored => {}
                    detect::Detected::Excluded(_) if in_unpacked.contains(&entry.path) => {}
                    detect::Detected::Excluded(reason) => plan.issues.push(format!("Excluded: {} — {reason}.", entry.path)),
                    detect::Detected::Unknown(folder) => {
                        plan.issues.push(format!("Unknown system: {}", entry.path));
                        unknown.insert(folder);
                    }
                }
            }
            plan.unmapped.extend(unknown);
        }
        candidates.sort_by(|a, b| (&a.0, &a.2.path).cmp(&(&b.0, &b.2.path)));
        let mut counted = BTreeSet::new();
        // Sizes for the progress estimate only; hashing re-reads and verifies metadata.
        let size_of = |folder: &Path, file: &str| -> u64 {
            tail(file)
                .and_then(rom_path)
                .ok()
                .and_then(|rel| fs::symlink_metadata(folder.join(rel)).ok())
                .map_or(0, |m| m.len())
        };
        let mut status = Progress {
            phase: "hash",
            items_total: candidates.len(),
            bytes_total: candidates
                .iter()
                .flat_map(|(folder, _, e, _)| e.files.iter().map(move |f| size_of(folder, f)))
                .sum(),
            ..Progress::default()
        };
        for (folder, system, entry, basis) in candidates {
            check()?;
            let original = folder.join(rom_path(tail(&entry.path)?)?);
            status.current = original.display().to_string();
            progress(&status);
            status.items_done += 1;
            status.bytes_done += entry.files.iter().map(|f| size_of(&folder, f)).sum::<u64>();
            let mut parts = Vec::new();
            for file in entry.files {
                let rel = tail(&file)?;
                let source = folder.join(rom_path(rel)?);
                let hashes = self.hash(&source, false, check)?;
                parts.push(Part {
                    source,
                    path: rel.into(),
                    hashes,
                    existing: false,
                    identity: None,
                });
            }
            let launch = parts.last().ok_or("Empty launch group")?;
            let ext = extension(&launch.path);
            let (status, canonical, evidence) =
                self.identify(&system, &parts.iter().map(|p| identify::IdPart { path: &p.path, source: p.source.clone(), hashes: &p.hashes }).collect::<Vec<_>>(), check)?;
            let mut name = canonical.unwrap_or_else(|| {
                launch
                    .source
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            });
            if relative(&name).is_err() || name.contains('/') {
                plan.issues
                    .push(format!("Unsafe proposed name for {}", original.display()));
                continue;
            }
            if !systems::system_recognizes_extension(&system, &extension(&name))
                || (status == "identified"
                    && !matches!(fingerprint::lookup_format(&system, Path::new(&name)), Some("rom" | "disc")))
            {
                plan.issues
                    .push(format!("Unsupported canonical filename: {name}"));
                continue;
            }
            let group = parts.len() > 1;
            let raw = launch.hashes.sha256.clone();
            let base_name = name.clone();
            let context = if group {
                format!(
                    "{:x}",
                    Sha256::digest(json(
                        &parts
                            .iter()
                            .map(|p| (&p.path, &p.hashes.sha256, p.hashes.size))
                            .collect::<Vec<_>>()
                    )?)
                )
            } else if system == "arcade" {
                format!("arcade:{}:{}:{raw}", fold(&name), launch.hashes.size)
            } else {
                let format = if crate::fingerprint::lookup_format(&system, Path::new(&launch.path))
                    == Some("rom")
                {
                    "cartridge"
                } else {
                    &ext
                };
                format!("{format}:{}:{raw}", launch.hashes.size)
            };
            let key = (system.clone(), context.clone());
            let stored: Option<String> = self
                .db
                .query_row(
                    "SELECT path FROM entry WHERE system=? AND context=? AND available=1 LIMIT 1",
                    params![system, context],
                    |r| r.get(0),
                )
                .optional()
                .map_err(describe)?;
            let prior = stored.or_else(|| contexts.get(&key).cloned());
            let duplicate = prior.is_some();
            let mut found = false;
            for n in std::iter::once(0).chain(8..=64) {
                let prefix = if group && n > 0 {
                    format!("{system}/set-{}/", &context[..n])
                } else {
                    format!("{system}/")
                };
                if !group && n > 0 {
                    name = suffix(&base_name, &raw, n)?;
                }
                let dests: Vec<String> = parts
                    .iter()
                    .map(|p| {
                        if group {
                            format!("{prefix}{}", p.path)
                        } else {
                            prior.clone().unwrap_or_else(|| format!("{prefix}{name}"))
                        }
                    })
                    .collect();
                let mut existing = Vec::new();
                let mut collision = false;
                for (dest, p) in dests.iter().zip(&parts) {
                    let target = self.roms().join(rom_path(dest)?);
                    let same = match fs::symlink_metadata(&target) {
                        Ok(m) if m.is_file() && !native::is_link(&m) => {
                            if !crate::workflow::same_spelling(&target, dest)?
                                || self.hash(&target, true, check)? != p.hashes
                            {
                                collision = true;
                            }
                            true
                        }
                        Ok(_) => {
                            collision = true;
                            false
                        }
                        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                        Err(e) => return Err(describe(e)),
                    };
                    if reserved
                        .get(&fold(dest))
                        .is_some_and(|h| h.0 != p.hashes.sha256 || h.1 != *dest)
                    {
                        collision = true
                    }
                    existing.push(same);
                }
                if group
                    && prior
                        .as_ref()
                        .is_some_and(|previous| dests.last() != Some(previous))
                {
                    continue;
                }
                if collision {
                    if prior.is_some() && !group {
                        break;
                    }
                    continue;
                }
                for ((p, dest), exists) in parts.iter_mut().zip(dests).zip(existing) {
                    p.path = dest;
                    p.existing = exists;
                    if exists {
                        let target = self.roms().join(rom_path(&p.path)?);
                        p.identity = Some(json(&file_id(&native::open_regular(&target)?)?)?);
                    }
                    reserved.insert(fold(&p.path), (p.hashes.sha256.clone(), p.path.clone()));
                    if !exists && counted.insert(fold(&p.path)) {
                        plan.bytes = plan
                            .bytes
                            .checked_add(p.hashes.size)
                            .ok_or("Batch too large")?;
                        plan.largest = plan.largest.max(p.hashes.size)
                    }
                }
                found = true;
                break;
            }
            if !found {
                plan.issues
                    .push(format!("Destination conflict: {}", original.display()));
                continue;
            }
            let path = parts.last().unwrap().path.clone();
            contexts.insert(key, path.clone());
            let mut artwork = Vec::new();
            if art {
                for kind in ArtworkKind::ALL {
                    match art_library::import_candidates(&folder, &original, kind) {
                        Ok(paths) if paths.len() == 1 => {
                            match art_library::local_image(&paths[0]) {
                                Ok(image) => artwork.push(Art {
                                    source: paths[0].clone(),
                                    kind,
                                    size: image.0.len() as u64,
                                    digest: format!("{:x}", Sha256::digest(image.0)),
                                }),
                                Err(e) => plan.issues.push(format!("{}: {e}", paths[0].display())),
                            }
                        }
                        Ok(paths) if paths.is_empty() => (),
                        Ok(paths) => plan.issues.push(format!(
                            "Ambiguous {kind:?} artwork for {}: {}",
                            original.display(),
                            paths
                                .iter()
                                .map(|p| p.display().to_string())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )),
                        Err(e) => plan
                            .issues
                            .push(format!("Artwork for {}: {e}", original.display())),
                    }
                }
            }
            plan.items.push(Item {
                system,
                source: original,
                path,
                status,
                duplicate,
                parts,
                artwork,
                context,
                evidence,
                detected: basis.to_owned(),
            });
        }
        let mut uses = BTreeMap::new();
        for item in &plan.items {
            for image in &item.artwork {
                *uses.entry(image.source.clone()).or_insert(0) += 1
            }
        }
        for item in &mut plan.items {
            item.artwork.retain(|a| {
                if uses[&a.source] > 1 {
                    plan.issues.push(format!(
                        "Shared artwork needs review: {}",
                        a.source.display()
                    ));
                    false
                } else {
                    true
                }
            })
        }
        for item in &plan.items {
            for a in &item.artwork {
                plan.bytes = plan.bytes.checked_add(a.size).ok_or("Batch too large")?;
                plan.largest = plan.largest.max(a.size);
            }
        }
        Ok(plan)
    }
    fn revision(&self) -> Outcome<u64> {
        self.db
            .query_row("SELECT dat_revision FROM library", [], |r| r.get(0))
            .map_err(describe)
    }
    fn index_item(&mut self, item: &Item) -> Outcome<(String, bool)> {
        let roms = self.roms();
        let tx = self.db.transaction().map_err(describe)?;
        for p in &item.parts {
            let current: Option<String> = tx
                .query_row("SELECT hashes FROM file WHERE path=?", [&p.path], |r| {
                    r.get(0)
                })
                .optional()
                .map_err(describe)?;
            if current.is_some_and(|h| {
                serde_json::from_str::<RawHashes>(&h).ok().as_ref() != Some(&p.hashes)
            }) {
                return Err(format!("Indexed file changed: {}", p.path));
            }
            tx.execute(
                "INSERT OR IGNORE INTO file VALUES(?,?,?,?,?)",
                params![
                    uid(),
                    p.path,
                    json(&p.hashes)?,
                    p.hashes.size,
                    modified(&roms.join(rom_path(&p.path)?))?
                ],
            )
            .map_err(describe)?;
        }
        let existing: Option<String> = tx
            .query_row(
                "SELECT id FROM entry WHERE path=? AND context=?",
                params![item.path, item.context],
                |r| r.get(0),
            )
            .optional()
            .map_err(describe)?;
        let id = existing.clone().unwrap_or_else(uid);
        if existing.is_none() {
            tx.execute(
                "INSERT INTO entry VALUES(?,?,?,?,?,?,1)",
                params![
                    id,
                    item.path,
                    item.system,
                    item.context,
                    item.status,
                    item.evidence
                ],
            )
            .map_err(describe)?;
            for (i, p) in item.parts.iter().enumerate() {
                tx.execute(
                    "INSERT INTO dependency VALUES(?,?,?)",
                    params![id, i, p.path],
                )
                .map_err(describe)?;
            }
        }
        tx.execute(
            "INSERT OR IGNORE INTO origin VALUES(?,?)",
            params![id, item.source.to_str()],
        )
        .map_err(describe)?;
        tx.execute("UPDATE entry SET available=1 WHERE id=?", [&id])
            .map_err(describe)?;
        tx.commit().map_err(describe)?;
        Ok((id, existing.is_some()))
    }
    pub fn execute(
        &mut self,
        plan: &ImportPlan,
        indices: &[usize],
        check: Check,
        progress: &dyn Fn(&Progress),
    ) -> Outcome<ImportResult> {
        let _writer = self.writer()?;
        if self.binding != plan.binding
            || self.revision()? != plan.revision
            || self.reference_id() != plan.reference
            || plan.mapping_revision != json(&active_mappings())?
        {
            return Err("Library or reference data changed. Review again.".into());
        }
        for (root, identity) in &plan.roots {
            if volume(root)? != *identity {
                return Err("Source volume changed.".into());
            }
            separate_source(root, &self.binding.root)?;
        }
        let selected = indices
            .iter()
            .map(|i| plan.items.get(*i).ok_or("Invalid selection"))
            .collect::<Result<Vec<_>, _>>()?;
        let mut sizes = BTreeMap::new();
        for item in &selected {
            for p in &item.parts {
                if !p.existing {
                    sizes.insert(&p.path, p.hashes.size);
                }
            }
        }
        let images = selected
            .iter()
            .flat_map(|item| &item.artwork)
            .map(|a| a.size);
        let mut required = 0u64;
        let mut largest = 0;
        for n in sizes.values().copied().chain(images) {
            required = required.checked_add(n).ok_or("Batch size overflow")?;
            largest = largest.max(n);
        }
        native::check_space(&self.binding.root, required, largest)?;
        self.db
            .execute(
                "INSERT OR IGNORE INTO job VALUES(?,?,0)",
                params![plan.id, json(&(plan, indices))?],
            )
            .map_err(describe)?;
        let staging = metadata_dir(&self.binding.root).join("staging");
        let _stage = native::lock_dir(&staging)?;
        let mut result = ImportResult::default();
        let mut failed = 0;
        let mut status = Progress {
            phase: "import",
            items_total: selected.len(),
            bytes_total: selected.iter().flat_map(|i| &i.parts).map(|p| p.hashes.size).sum(),
            ..Progress::default()
        };
        for item in selected {
            status.current = item.path.clone();
            progress(&status);
            status.items_done += 1;
            status.bytes_done += item.parts.iter().map(|p| p.hashes.size).sum::<u64>();
            let outcome: Outcome<()> = (|| {
                check()?;
                // Verify the entire source graph before publishing its first dependency.
                let mut source_guards = Vec::new();
                for p in &item.parts {
                    source_guards.extend(native::lock_path(
                        p.source.parent().ok_or("Missing source folder")?,
                    )?);
                    source_guards.push(native::open_regular(&p.source)?);
                    if self.hash(&p.source, true, check)? != p.hashes {
                        return Err(format!("Source changed: {}", p.source.display()));
                    }
                }
                for p in &item.parts {
                    check()?;
                    let target = self.roms().join(rom_path(&p.path)?);
                    let _dirs = directories(&self.roms(), &p.path)?;
                    if target.try_exists().map_err(describe)? {
                        let owner: Option<String> = self
                            .db
                            .query_row(
                                "SELECT owner FROM publication WHERE job=? AND path=? AND digest=?",
                                params![plan.id, p.path, p.hashes.sha256],
                                |r| r.get(0),
                            )
                            .optional()
                            .map_err(describe)?
                            .flatten();
                        let expected = p.identity.as_ref().or(owner.as_ref());
                        if expected != Some(&json(&file_id(&native::open_regular(&target)?)?)?)
                            || self.hash(&target, true, check)? != p.hashes
                        {
                            return Err(format!("Destination changed: {}", p.path));
                        }
                        continue;
                    }
                    if p.existing {
                        return Err(format!("Reviewed file disappeared: {}", p.path));
                    }
                    let temporary = uid();
                    self.db.execute("INSERT OR REPLACE INTO publication(job,path,digest,temporary,state) VALUES(?,?,?,?,'staging')",params![plan.id,p.path,p.hashes.sha256,temporary]).map_err(describe)?;
                    let mut stage = native::stage(&staging.join(&temporary))?;
                    self.db
                        .execute(
                            "UPDATE publication SET owner=? WHERE job=? AND path=?",
                            params![json(&file_id(&stage)?)?, plan.id, p.path],
                        )
                        .map_err(describe)?;
                    let output = (|| {
                        let _parents =
                            native::lock_path(p.source.parent().ok_or("Invalid source")?)?;
                        let mut input = native::open_regular(&p.source)?;
                        fingerprint::transfer(&mut input, &mut stage, check)?;
                        stage.sync_all().map_err(describe)?;
                        stage.seek(SeekFrom::Start(0)).map_err(describe)?;
                        if fingerprint::read(&mut stage, &|| check())? != p.hashes {
                            return Err("Staged bytes changed.".into());
                        }
                        check()?;
                        if volume(&self.binding.root)? != self.binding.volume {
                            return Err("Destination volume changed.".into());
                        }
                        native::publish(&stage, &target)
                    })();
                    if let Err(err) = output {
                        return native::discard_staged(&stage, err);
                    }
                    drop(stage);
                    self.db
                        .execute(
                            "UPDATE publication SET state='published' WHERE job=? AND path=?",
                            params![plan.id, p.path],
                        )
                        .map_err(describe)?;
                }
                let mut published = Vec::new();
                for p in &item.parts {
                    let dest = self.roms().join(rom_path(&p.path)?);
                    published.extend(native::lock_path(
                        dest.parent().ok_or("Missing destination folder")?,
                    )?);
                    published.push(native::open_regular(&dest)?);
                    if self.hash(&dest, true, check)? != p.hashes {
                        return Err(format!("File changed before indexing: {}", p.path));
                    }
                }
                let (id, already_present) = self.index_item(item)?;
                if already_present {
                    result.duplicates += 1
                } else {
                    result.imported += 1
                }
                let store = art_library::ArtLibrary::managed(
                    &self.binding.root,
                    [(item.path.clone(), id)].into_iter().collect(),
                );
                for a in &item.artwork {
                    let outcome: Outcome<()> = (|| {
                        let image = art_library::local_image(&a.source)?;
                        if format!("{:x}", Sha256::digest(&image.0)) != a.digest {
                            return Err("Source artwork changed.".into());
                        }
                        if store.has(&item.path, a.kind) {
                            return Err("Existing artwork preserved.".into());
                        }
                        store.save(&item.path, a.kind, &image, false, || check().is_err())?;
                        Ok(())
                    })();
                    if let Err(e) = outcome {
                        result.issues.push(format!("{}: {e}", a.source.display()))
                    }
                }
                Ok(())
            })();
            if let Err(error) = outcome {
                check()?;
                failed += 1;
                result.issues.push(format!("{}: {error}", item.path));
            }
        }
        if failed == 0 {
            self.db
                .execute("UPDATE job SET completed=1 WHERE id=?", [&plan.id])
                .map_err(describe)?;
        }
        if failed > 0 && result.imported + result.duplicates == 0 {
            return Err(result.issues.join("\n"));
        }
        Ok(result)
    }
}

impl Library {
    /// Whether an unindexed item can never be retried: a source file is gone and
    /// none of its new files reached the library, so nothing is left to reconcile.
    fn unrecoverable(&self, item: &Item) -> Outcome<bool> {
        for part in item.parts.iter().filter(|part| !part.existing) {
            if self.roms().join(rom_path(&part.path)?).try_exists().map_err(describe)? {
                return Ok(false);
            }
        }
        for part in &item.parts {
            if !part.source.try_exists().map_err(describe)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Reconcile metadata using only verified files under this library. A new preview
    /// is required to read source media or publish any further files after restart.
    pub fn recover(&mut self, check: Check) -> Outcome<Vec<PathBuf>> {
        let _writer = self.writer()?;
        let pending = self
            .db
            .prepare("SELECT plan FROM job WHERE completed=0")
            .map_err(describe)?
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(describe)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(describe)?;
        let mut retry = BTreeSet::new();
        for raw in pending {
            check()?;
            let (plan, indices): (ImportPlan, Vec<usize>) =
                serde_json::from_str(&raw).map_err(describe)?;
            if plan.binding.id != self.binding.id {
                return Err("Invalid journal library identity.".into());
            }
            let staging = metadata_dir(&self.binding.root).join("staging");
            let _guards = native::lock_path(&staging)?;
            let mut stmt = self
                .db
                .prepare(
                    "SELECT temporary,owner FROM publication WHERE job=? AND owner IS NOT NULL",
                )
                .map_err(describe)?;
            let owned = stmt
                .query_map([&plan.id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(describe)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(describe)?;
            drop(stmt);
            for (name, owner) in owned {
                if Uuid::parse_str(&name).is_err() {
                    return Err("Invalid staging journal.".into());
                }
                let path = staging.join(relative(&name)?);
                if path.try_exists().map_err(describe)? {
                    let file = native::open_removable_file(&path)?;
                    if json(&file_id(&file)?)? == owner {
                        native::delete_open_file(&file)?;
                    }
                }
            }
            let mut complete = true;
            for index in indices {
                let item = plan.items.get(index).ok_or("Invalid journal selection")?;
                let indexed:bool=self.db.query_row("SELECT EXISTS(SELECT 1 FROM entry JOIN origin ON entry.id=origin.entry_id WHERE entry.context=? AND entry.system=? AND origin.source=?)",params![item.context,item.system,item.source.to_str()],|r|r.get(0)).map_err(describe)?;
                if indexed && item.artwork.is_empty() {
                    continue;
                }
                if !indexed && self.unrecoverable(item)? {
                    continue;
                }
                let mut verified = !item.parts.is_empty()
                    && item.parts.last().is_some_and(|p| p.path == item.path);
                for p in &item.parts {
                    let path = self.roms().join(rom_path(&p.path)?);
                    if !path.try_exists().map_err(describe)? {
                        verified = false;
                        break;
                    }
                    if self.hash(&path, true, check)? != p.hashes {
                        verified = false;
                        break;
                    }
                    if !p.existing {
                        let owner: Option<String> = self
                            .db
                            .query_row(
                                "SELECT owner FROM publication WHERE job=? AND path=? AND digest=?",
                                params![plan.id, p.path, p.hashes.sha256],
                                |r| r.get(0),
                            )
                            .optional()
                            .map_err(describe)?
                            .flatten();
                        let file = native::open_regular(&path)?;
                        if owner.as_deref() != Some(&json(&file_id(&file)?)?) {
                            verified = false;
                            break;
                        }
                    }
                }
                if verified {
                    let (id, _) = self.index_item(item)?;
                    let store = art_library::ArtLibrary::managed(
                        &self.binding.root,
                        [(item.path.clone(), id)].into_iter().collect(),
                    );
                    if item
                        .artwork
                        .iter()
                        .any(|art| !store.has(&item.path, art.kind))
                    {
                        complete = false;
                    }
                } else {
                    complete = false;
                }
            }
            if complete {
                self.db
                    .execute("UPDATE job SET completed=1 WHERE id=?", [plan.id])
                    .map_err(describe)?;
            } else {
                retry.extend(plan.roots.into_iter().map(|(root, _)| root));
            }
        }
        Ok(retry.into_iter().collect())
    }
}
