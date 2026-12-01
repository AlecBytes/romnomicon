use super::*;

impl Library {
    pub fn save_list(&mut self, p: &Profile) -> Outcome<()> {
        let _writer = self.writer()?;
        validate_profile(p)?;
        let tx = self.db.transaction().map_err(describe)?;
        tx.execute("INSERT INTO list(id,name,art) VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET name=excluded.name,art=excluded.art",params![p.id,p.name,json(&p.artwork_type)?]).map_err(describe)?;
        tx.execute("DELETE FROM member WHERE list_id=?", [&p.id])
            .map_err(describe)?;
        for (position, item) in p.items.iter().enumerate() {
            let path = format!("{}/{}", item.system, item.path);
            let entry: String = tx
                .query_row(
                    "SELECT id FROM entry WHERE path=? AND available=1",
                    [path],
                    |r| r.get(0),
                )
                .map_err(|_| "Select an available managed ROM.")?;
            tx.execute(
                "INSERT INTO member VALUES(?,?,?)",
                params![p.id, entry, position],
            )
            .map_err(describe)?;
        }
        tx.commit().map_err(describe)
    }
    pub fn archive_list(&self, id: &str) -> Outcome<()> {
        let _writer = self.writer()?;
        self.db
            .execute("UPDATE list SET archived=1 WHERE id=? AND archived=0", [id])
            .map_err(describe)?;
        Ok(())
    }
    /// Every list ever saved in this library, including archived lists, keyed by
    /// ID. Used to tell an archived assignment apart from a missing one.
    pub fn list_states(&self) -> Outcome<BTreeMap<String, ListState>> {
        let mut stmt = self
            .db
            .prepare("SELECT id,name,archived FROM list")
            .map_err(describe)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    ListState {
                        name: r.get(1)?,
                        archived: r.get::<_, i64>(2)? != 0,
                    },
                ))
            })
            .map_err(describe)?;
        rows.collect::<Result<_, _>>().map_err(describe)
    }
    pub fn lists(&self) -> Outcome<Vec<Profile>> {
        let mut stmt = self
            .db
            .prepare("SELECT id,name,art FROM list WHERE archived=0 ORDER BY rowid")
            .map_err(describe)?;
        let mut rows = stmt.query([]).map_err(describe)?;
        let mut result = Vec::new();
        while let Some(r) = rows.next().map_err(describe)? {
            let id: String = r.get(0).map_err(describe)?;
            let mut mem=self.db.prepare("SELECT e.path FROM member m JOIN entry e ON e.id=m.entry_id WHERE list_id=? ORDER BY position").map_err(describe)?;
            let paths = mem
                .query_map([&id], |r| r.get::<_, String>(0))
                .map_err(describe)?;
            let mut items = Vec::new();
            for path in paths {
                items.push(ListItem::from_library(&path.map_err(describe)?)?);
            }
            result.push(Profile {
                id,
                name: r.get(1).map_err(describe)?,
                schema_version: 2,
                entries: vec![],
                items,
                artwork_type: serde_json::from_str(&r.get::<_, String>(2).map_err(describe)?)
                    .map_err(describe)?,
            });
        }
        Ok(result)
    }
    pub fn check_list(&self, items: &[ListItem]) -> Outcome<()> {
        for item in items {
            let path = format!("{}/{}", item.system, item.path);
            let mut stmt=self.db.prepare("SELECT d.path FROM dependency d JOIN entry e ON e.id=d.entry_id WHERE e.path=? AND e.available=1").map_err(describe)?;
            let mut rows = stmt.query([&path]).map_err(describe)?;
            let mut found = false;
            while let Some(r) = rows.next().map_err(describe)? {
                let p = self
                    .roms()
                    .join(rom_path(&r.get::<_, String>(0).map_err(describe)?)?);
                let _guard = native::lock_path(p.parent().ok_or("Invalid path")?)?;
                native::open_regular(&p)?;
                found = true;
            }
            if !found {
                return Err(format!(
                    "Unavailable list entry: {path}. Scan the managed library."
                ));
            }
        }
        Ok(())
    }
    pub fn scan_changes(
        &mut self,
        force: bool,
        rebuild: bool,
        check: Check,
        progress: &dyn Fn(&str),
    ) -> Outcome<Vec<String>> {
        let _writer = self.writer()?;
        self.scan_locked(force, rebuild, check, progress)
    }
    fn scan_locked(
        &mut self,
        force: bool,
        rebuild: bool,
        check: Check,
        progress: &dyn Fn(&str),
    ) -> Outcome<Vec<String>> {
        let root = self.roms();
        let inventory = scan_mapped_with(&root, |p| Ok(p.into()), None, check)?;
        let mut issues = inventory.issues;
        let records = self.records()?;
        let mut unseen = BTreeMap::<(String, String, u64), Vec<String>>::new();
        let known: BTreeSet<_> = records.iter().map(|r| r.path.clone()).collect();
        let mut updates = Vec::new();
        for entry in inventory.entries.values() {
            check()?;
            progress(&entry.path);
            if !known.contains(&entry.path) && entry.files.len() == 1 {
                let h = self.hash(&root.join(rom_path(&entry.path)?), true, check)?;
                let system = entry.path.split('/').next().unwrap().to_owned();
                unseen
                    .entry((system, h.sha256, h.size))
                    .or_default()
                    .push(entry.path.clone());
            }
        }
        let mut claimed = BTreeSet::new();
        for r in &records {
            check()?;
            progress(&r.path);
            let mut ok = false;
            let mut rename = None;
            if let Some(e) = inventory.entries.get(&fold(&r.path)) {
                let mut stmt=self.db.prepare("SELECT d.path,f.hashes FROM dependency d JOIN file f ON f.path=d.path WHERE entry_id=? ORDER BY position").map_err(describe)?;
                let parts = stmt
                    .query_map([&r.id], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })
                    .map_err(describe)?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(describe)?;
                ok = parts.len() == e.files.len();
                for ((path, h), actual) in parts.iter().zip(&e.files) {
                    let expected: RawHashes = serde_json::from_str(h).map_err(describe)?;
                    if path != actual
                        || self.hash(&root.join(rom_path(path)?), force, check)? != expected
                    {
                        ok = false;
                    }
                }
            } else if issues.is_empty()
                && !root
                    .join(rom_path(&r.path)?)
                    .try_exists()
                    .map_err(describe)?
            {
                let system = r.path.split('/').next().unwrap();
                let key = (system.to_owned(), r.hashes.sha256.clone(), r.hashes.size);
                let single: usize = self
                    .db
                    .query_row(
                        "SELECT count(*) FROM dependency WHERE entry_id=?",
                        [&r.id],
                        |row| row.get(0),
                    )
                    .map_err(describe)?;
                if let Some([path]) = unseen.get(&key).map(Vec::as_slice) {
                    if single == 1
                        && extension(path) == extension(&r.path)
                        && records
                            .iter()
                            .filter(|x| {
                                x.hashes == r.hashes && x.path.starts_with(&format!("{system}/"))
                            })
                            .count()
                            == 1
                    {
                        rename = Some(path.clone());
                        claimed.insert(path.clone());
                        ok = true;
                    }
                }
            }
            if !ok {
                issues.push(format!("Unavailable or changed: {}", r.path))
            }
            updates.push((&r.id, &r.path, rename, ok));
        }
        let mut additions = Vec::new();
        for e in inventory
            .entries
            .values()
            .filter(|e| !known.contains(&e.path) && !claimed.contains(&e.path))
        {
            issues.push(format!("Untracked: {}", e.path));
            if rebuild {
                let mut parts = Vec::new();
                for name in &e.files {
                    check()?;
                    parts.push((
                        name.clone(),
                        self.hash(&root.join(rom_path(name)?), true, check)?,
                    ));
                }
                let system = e.path.split('/').next().unwrap();
                if known_system(system) != Some(system) {
                    continue;
                }
                let ids = parts
                    .iter()
                    .map(|(name, hashes)| Ok(identify::IdPart { path: name, source: root.join(rom_path(name)?), hashes }))
                    .collect::<Outcome<Vec<_>>>()?;
                let (status, _, evidence) = self.identify(system, &ids, check)?;
                additions.push((e.path.clone(), system.to_owned(), status, evidence, parts));
            }
        }
        check()?;
        let tx = self.db.transaction().map_err(describe)?;
        for (id, old, new, ok) in updates {
            if let Some(new) = new {
                tx.execute("UPDATE file SET path=? WHERE path=?", params![new, old])
                    .map_err(describe)?;
            }
            tx.execute("UPDATE entry SET available=? WHERE id=?", params![ok, id])
                .map_err(describe)?;
        }
        for (path, system, status, evidence, parts) in additions {
            let id = uid();
            for (name, h) in &parts {
                tx.execute(
                    "INSERT OR IGNORE INTO file VALUES(?,?,?,?,?)",
                    params![
                        uid(),
                        name,
                        json(h)?,
                        h.size,
                        modified(&root.join(rom_path(name)?))?
                    ],
                )
                .map_err(describe)?;
            }
            let h = &parts.last().unwrap().1;
            let context = if parts.len() == 1 {
                let format = if fingerprint::lookup_format(&system, Path::new(&path)) == Some("rom")
                {
                    "cartridge".into()
                } else {
                    extension(&path)
                };
                format!("{format}:{}:{}", h.size, h.sha256)
            } else {
                format!(
                    "{:x}",
                    Sha256::digest(json(
                        &parts
                            .iter()
                            .map(|(p, h)| (p.split_once('/').unwrap().1, &h.sha256, h.size))
                            .collect::<Vec<_>>()
                    )?)
                )
            };
            tx.execute(
                "INSERT INTO entry VALUES(?,?,?,?,?,?,1)",
                params![id, path, system, context, status, evidence],
            )
            .map_err(describe)?;
            for (i, (name, _)) in parts.iter().enumerate() {
                tx.execute("INSERT INTO dependency VALUES(?,?,?)", params![id, i, name])
                    .map_err(describe)?;
            }
        }
        tx.execute("UPDATE library SET scanned=?", [now()])
            .map_err(describe)?;
        tx.commit().map_err(describe)?;
        Ok(issues)
    }
}

impl Library {
    pub fn rebuild(
        binding: &Binding,
        reference: Option<crate::reference::Reference>,
        check: Check,
        progress: &dyn Fn(&str),
    ) -> Outcome<Self> {
        let root = &binding.root;
        let meta = metadata_dir(root);
        let mut guards = native::lock_path(&meta)?;
        guards.push(native::lock_dir(&root.join("Roms"))?);
        let writer = Self::writer_at(root)?;
        let mut manifest = read_manifest(root)?;
        if manifest.id != binding.id || volume(root)? != binding.volume {
            return Err("Library or volume changed.".into());
        }
        let db_name = format!("index-{}.db", uid());
        let path = meta.join(&db_name);
        File::create_new(&path).map_err(describe)?;
        let db = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(describe)?;
        db.execute_batch(include_str!("schema.sql"))
            .map_err(describe)?;
        db.execute("INSERT INTO library VALUES(?,1,0,0)", [&binding.id])
            .map_err(describe)?;
        let mut lib = Self {
            binding: binding.clone(),
            db,
            _guards: guards,
            reference,
        };
        lib.scan_locked(true, true, check, progress)?;
        check()?;
        if read_manifest(root)?.database != manifest.database {
            return Err("Library index changed during rebuild.".into());
        }
        manifest.database = db_name;
        let mut file = native::stage(&meta.join(format!("{}.part", uid())))?;
        file.write_all(json(&manifest)?.as_bytes())
            .map_err(describe)?;
        file.sync_all().map_err(describe)?;
        native::publish_replacement(&file, &meta.join("library.json"))?;
        drop(file);
        drop(writer);
        Ok(lib)
    }
}
