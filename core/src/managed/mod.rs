use crate::{
    fingerprint::{self, RawHashes},
    native::{self, describe, Outcome},
    *,
};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use sha2::{Digest, Sha256};
use std::{
    fs::OpenOptions,
    io::Write,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;
mod delete;
mod detect;
mod identify;
pub use delete::DeletePreview;
mod import;
pub use import::{ImportPlan, ImportResult, Progress};
type Check<'a> = &'a dyn Fn() -> Outcome<()>;
fn uid() -> String {
    Uuid::new_v4().to_string()
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn json(value: &impl Serialize) -> Outcome<String> {
    serde_json::to_string(value).map_err(describe)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Binding {
    pub root: PathBuf,
    pub id: String,
    pub volume: String,
}
/// Name and archive state of a saved list, including archived lists.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ListState {
    pub name: String,
    pub archived: bool,
}
#[derive(Serialize, Deserialize)]
struct Manifest {
    format: String,
    version: u32,
    id: String,
    database: String,
}
pub struct Library {
    pub binding: Binding,
    db: Connection,
    _guards: Vec<File>,
    /// Bundled read-only ROM reference data used for identification.
    reference: Option<crate::reference::Reference>,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct IndexedFile {
    pub path: String,
    pub hashes: RawHashes,
    pub modified_ns: String,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Record {
    pub files: Vec<IndexedFile>,
    pub id: String,
    pub path: String,
    pub status: String,
    pub hashes: RawHashes,
    pub sources: Vec<String>,
    pub available: bool,
    pub evidence: String,
}
fn paths_overlap(a: &Path, b: &Path) -> Outcome<bool> {
    let a = fold(a.to_str().ok_or("Invalid path")?);
    let b = fold(b.to_str().ok_or("Invalid path")?);
    Ok(Path::new(&a).starts_with(&b) || Path::new(&b).starts_with(&a))
}
fn existing_paths_overlap(a: &Path, b: &Path) -> Outcome<bool> {
    paths_overlap(
        &fs::canonicalize(a).map_err(describe)?,
        &fs::canonicalize(b).map_err(describe)?,
    )
}
pub fn separate(a: &Path, b: &Path) -> Outcome<()> {
    if existing_paths_overlap(a, b)? {
        return Err("Folders must be separate and cannot contain one another.".into());
    }
    Ok(())
}
fn separate_source(source: &Path, library: &Path) -> Outcome<()> {
    if existing_paths_overlap(source, library)? {
        return Err(format!(
            "ROM source {} overlaps the library at {}. Choose a source folder that neither contains nor is inside the library.",
            source.display(),
            library.display(),
        ));
    }
    Ok(())
}
fn volume(path: &Path) -> Outcome<String> {
    Ok(native::mounted_drive(path.ancestors().last().ok_or("Missing drive")?)?.identity)
}
fn metadata_dir(root: &Path) -> PathBuf {
    root.join(".romnomicon")
}
fn read_manifest(root: &Path) -> Outcome<Manifest> {
    let mut bytes = Vec::new();
    native::open_regular(&metadata_dir(root).join("library.json"))?
        .take(8193)
        .read_to_end(&mut bytes)
        .map_err(describe)?;
    let m: Manifest = serde_json::from_slice(&bytes).map_err(describe)?;
    if bytes.len() > 8192
        || m.format != "ROMnomicon"
        || m.version != 1
        || Uuid::parse_str(&m.id).is_err()
    {
        return Err("Unsupported managed library manifest.".into());
    }
    Ok(m)
}
fn file_id(f: &File) -> Outcome<(u32, u64, u32)> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } == 0 {
        return Err(describe(io::Error::last_os_error()));
    }
    Ok((
        info.dwVolumeSerialNumber,
        ((info.nFileIndexHigh as u64) << 32) | info.nFileIndexLow as u64,
        info.nNumberOfLinks,
    ))
}
fn modified(path: &Path) -> Outcome<String> {
    let metadata = native::open_regular(path)?.metadata().map_err(describe)?;
    Ok(metadata
        .modified()
        .map_err(describe)?
        .duration_since(UNIX_EPOCH)
        .map_err(describe)?
        .as_nanos()
        .to_string())
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LibraryLocation {
    pub root: PathBuf,
    pub volume: String,
}

pub struct LibraryCreation {
    pub location: LibraryLocation,
    canonical_root: PathBuf,
    _parent_guards: Vec<File>,
}

fn destination_exists(root: &Path) -> String {
    format!(
        "The library path {} is already in use. Choose a different library folder name, or use Open existing library for a completed library.",
        root.display(),
    )
}

impl LibraryCreation {
    pub fn resolve(parent: &Path, name: &str) -> Outcome<Self> {
        if name.trim().is_empty() {
            return Err("Enter a library folder name.".into());
        }
        if name.contains('/') || relative(name).is_err() {
            return Err("Enter one valid Windows folder name. Avoid reserved names, path separators, invalid characters, and trailing spaces or periods.".into());
        }

        let parent_guards = native::lock_path(parent)
            .map_err(|e| format!("Choose a valid parent folder on a mounted local drive. {e}"))?;
        let identity = volume(parent)?;
        let root = parent.join(name);
        match fs::symlink_metadata(&root) {
            Ok(_) => return Err(destination_exists(&root)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => {
                return Err(format!("Cannot check the library path {}. {e}", root.display()));
            }
        }
        Ok(Self {
            location: LibraryLocation {
                root,
                volume: identity,
            },
            canonical_root: fs::canonicalize(parent).map_err(describe)?.join(name),
            _parent_guards: parent_guards,
        })
    }

    pub fn separate_from(&self, folder: &Path, description: &str) -> Outcome<()> {
        if paths_overlap(&self.canonical_root, &fs::canonicalize(folder).map_err(describe)?)? {
            return Err(format!(
                "The library path {} must be separate from {description} at {}.",
                self.location.root.display(),
                folder.display(),
            ));
        }
        Ok(())
    }

    pub fn create(self, expected: &LibraryLocation) -> Outcome<Library> {
        let root = &self.location.root;
        if &self.location != expected || volume(root)? != expected.volume {
            return Err("The library path or drive changed. Review the location again.".into());
        }
        match fs::create_dir(root) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(destination_exists(root)),
            Err(e) => {
                return Err(format!("Could not create the library folder {}. {e}", root.display()));
            }
        }
        Library::initialize(root, true).map_err(|e| {
            format!(
                "Could not finish initializing the library at {}. The folder was kept. Choose another name to retry. {e}",
                root.display(),
            )
        })
    }
}

impl Library {
    pub fn volume_present(binding: &Binding) -> bool {
        native::lock_path(&metadata_dir(&binding.root)).is_ok()
            && volume(&binding.root).ok().as_ref() == Some(&binding.volume)
            && read_manifest(&binding.root).is_ok_and(|m| m.id == binding.id)
    }
    pub fn create(root: &Path) -> Outcome<Self> {
        Self::initialize(root, false)
    }
    fn initialize(root: &Path, fresh: bool) -> Outcome<Self> {
        let _root = native::lock_path(root)?;
        volume(root)?;
        let marker = root.join(".romnomicon-initializing");
        let id = if fs::read_dir(root).map_err(describe)?.next().is_none() {
            let id = uid();
            let mut stage = native::stage(&root.join(format!("{id}.part")))?;
            stage.write_all(id.as_bytes()).map_err(describe)?;
            stage.sync_all().map_err(describe)?;
            native::publish(&stage, &marker)?;
            id
        } else if fresh {
            return Err("The new library folder already contains files.".into());
        } else {
            let mut value = String::new();
            native::open_regular(&marker)
                .map_err(|_| "Choose an empty, dedicated library folder.")?
                .take(37)
                .read_to_string(&mut value)
                .map_err(describe)?;
            if Uuid::parse_str(&value).map_err(describe)?.to_string() != value {
                return Err("Invalid initialization marker.".into());
            }
            for child in fs::read_dir(root).map_err(describe)? {
                let child = child.map_err(describe)?;
                if !matches!(
                    child.file_name().to_str(),
                    Some(".romnomicon-initializing" | "Roms" | ".romnomicon")
                ) {
                    return Err("Unexpected files in the initialization directory.".into());
                }
            }
            value
        };
        let meta = metadata_dir(root);
        let ensure = |path: &Path| -> Outcome<File> {
            match fs::create_dir(path) {
                Ok(()) => (),
                Err(e) if !fresh && e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(describe(e)),
            }
            native::lock_dir(path)
        };
        let _meta = ensure(&meta)?;
        let _writer = Self::writer_at(root)?;
        let _roms = ensure(&root.join("Roms"))?;
        let _stage = ensure(&meta.join("staging"))?;
        if fs::read_dir(root.join("Roms"))
            .map_err(describe)?
            .next()
            .is_some()
        {
            return Err("The initialization ROM folder must be empty.".into());
        }
        if !fresh && meta.join("library.json").try_exists().map_err(describe)? {
            let lib = Self::open(root, None)?;
            if lib.binding.id != id {
                return Err("Library initialization identity changed.".into());
            }
            native::delete_open_file(&native::open_removable_file(&marker)?)?;
            return Ok(lib);
        }
        // A previous attempt may have left an incomplete database. Preserve that
        // file and use a new name until the manifest commits the active index.
        let database = if !fresh && meta.join("library.db").try_exists().map_err(describe)? {
            format!("index-{}.db", uid())
        } else {
            "library.db".into()
        };
        let dbpath = meta.join(&database);
        File::create_new(&dbpath).map_err(describe)?;
        let db = Connection::open_with_flags(&dbpath, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(describe)?;
        db.execute_batch(include_str!("schema.sql"))
            .map_err(describe)?;
        db.execute("INSERT INTO library VALUES(?,1,0,0)", [&id])
            .map_err(describe)?;
        drop(db);
        let mut staged = native::stage(&meta.join(format!("{}.part", uid())))?;
        staged
            .write_all(
                json(&Manifest {
                    format: "ROMnomicon".into(),
                    version: 1,
                    id,
                    database,
                })?
                .as_bytes(),
            )
            .map_err(describe)?;
        staged.sync_all().map_err(describe)?;
        native::publish(&staged, &meta.join("library.json"))?;
        drop(staged);
        native::delete_open_file(&native::open_removable_file(&marker)?)?;
        Self::open(root, None)
    }
    pub fn open(root: &Path, expected: Option<&Binding>) -> Outcome<Self> {
        let meta = metadata_dir(root);
        let mut guards = native::lock_path(&meta)?;
        guards.push(native::lock_dir(&root.join("Roms"))?);
        let manifest = read_manifest(root)?;
        let binding = Binding {
            root: root.to_owned(),
            id: manifest.id,
            volume: volume(root)?,
        };
        if expected.is_some_and(|b| b != &binding) {
            return Err("The selected library or its volume changed.".into());
        }
        let database = &manifest.database;
        if database != "library.db"
            && !database
                .strip_prefix("index-")
                .and_then(|s| s.strip_suffix(".db"))
                .is_some_and(|s| Uuid::parse_str(s).is_ok())
        {
            return Err("Invalid index filename.".into());
        }
        let dbpath = meta.join(database);
        for suffix in ["", "-journal", "-wal", "-shm"] {
            let p = meta.join(format!("{database}{suffix}"));
            match fs::symlink_metadata(&p) {
                Ok(_) => {
                    let f = OpenOptions::new()
                        .read(true)
                        .share_mode(3)
                        .custom_flags(0x00200000)
                        .open(&p)
                        .map_err(describe)?;
                    let m = f.metadata().map_err(describe)?;
                    if !m.is_file() || native::is_link(&m) || file_id(&f)?.2 != 1 {
                        return Err("Unsafe linked database file.".into());
                    }
                    if suffix.is_empty() {
                        guards.push(f);
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound && !suffix.is_empty() => (),
                Err(e) => return Err(describe(e)),
            }
        }
        let db = Connection::open_with_flags(dbpath, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(describe)?;
        db.execute_batch(
            "PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA synchronous=FULL;",
        )
        .map_err(describe)?;
        let valid: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM library WHERE id=? AND version=1)",
                [&binding.id],
                |r| r.get(0),
            )
            .map_err(describe)?;
        if !valid {
            return Err("Index does not belong to this library.".into());
        }
        Ok(Self {
            binding,
            db,
            _guards: guards,
            reference: None,
        })
    }
    pub fn roms(&self) -> PathBuf {
        self.binding.root.join("Roms")
    }
    pub fn writer(&self) -> Outcome<File> {
        Self::writer_at(&self.binding.root)
    }
    fn writer_at(root: &Path) -> Outcome<File> {
        let path = metadata_dir(root).join("writer.lock");
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .custom_flags(0x00200000)
            .open(path)
            .map_err(describe)?;
        if native::is_link(&file.metadata().map_err(describe)?) || file_id(&file)?.2 != 1 {
            return Err("Unsafe library lock.".into());
        }
        Ok(file)
    }
    pub fn records(&self) -> Outcome<Vec<Record>> {
        let mut origins = BTreeMap::<String, Vec<String>>::new();
        let mut stmt = self
            .db
            .prepare("SELECT entry_id,source FROM origin ORDER BY entry_id,source")
            .map_err(describe)?;
        let mut rows = stmt.query([]).map_err(describe)?;
        while let Some(r) = rows.next().map_err(describe)? {
            origins
                .entry(r.get(0).map_err(describe)?)
                .or_default()
                .push(r.get(1).map_err(describe)?);
        }
        let mut parts = BTreeMap::<String, Vec<IndexedFile>>::new();
        let mut stmt=self.db.prepare("SELECT d.entry_id,f.path,f.hashes,f.modified_ns FROM dependency d JOIN file f ON f.path=d.path ORDER BY d.entry_id,d.position").map_err(describe)?;
        let mut rows = stmt.query([]).map_err(describe)?;
        while let Some(r) = rows.next().map_err(describe)? {
            parts
                .entry(r.get(0).map_err(describe)?)
                .or_default()
                .push(IndexedFile {
                    path: r.get(1).map_err(describe)?,
                    hashes: serde_json::from_str(&r.get::<_, String>(2).map_err(describe)?)
                        .map_err(describe)?,
                    modified_ns: r.get(3).map_err(describe)?,
                });
        }
        let mut stmt = self
            .db
            .prepare("SELECT id,path,status,available,evidence FROM entry ORDER BY path")
            .map_err(describe)?;
        let mut rows = stmt.query([]).map_err(describe)?;
        let mut result = Vec::new();
        while let Some(r) = rows.next().map_err(describe)? {
            let id: String = r.get(0).map_err(describe)?;
            let path: String = r.get(1).map_err(describe)?;
            rom_path(&path)?;
            let files = parts.remove(&id).ok_or("Entry has no indexed files")?;
            let hashes = files
                .last()
                .filter(|p| p.path == path)
                .ok_or("Invalid launch path in dependency graph")?
                .hashes
                .clone();
            let sources = origins.remove(&id).unwrap_or_default();
            result.push(Record {
                id,
                path,
                files,
                sources,
                status: r.get(2).map_err(describe)?,
                hashes,
                available: r.get(3).map_err(describe)?,
                evidence: r.get(4).map_err(describe)?,
            });
        }
        Ok(result)
    }
    pub fn last_scan(&self) -> Outcome<u64> {
        self.db
            .query_row("SELECT scanned FROM library", [], |r| r.get(0))
            .map_err(describe)
    }
    pub fn backup(&self) -> Outcome<PathBuf> {
        let _writer = self.writer()?;
        let dest = metadata_dir(&self.binding.root).join(format!("snapshot-{}.db", uid()));
        File::create_new(&dest).map_err(describe)?;
        self.db
            .backup(rusqlite::DatabaseName::Main, &dest, None)
            .map_err(describe)?;
        Ok(dest)
    }
    fn hash(&self, path: &Path, force: bool, check: Check) -> Outcome<RawHashes> {
        let _guards = native::lock_path(path.parent().ok_or("Missing parent")?)?;
        let mut f = native::open_regular(path)?;
        let m = f.metadata().map_err(describe)?;
        let stamp = format!(
            "raw-v1:{:?}:{}:{:?}",
            file_id(&f)?,
            m.len(),
            m.modified().map_err(describe)?
        );
        let key = path.to_str().ok_or("Unsupported path")?;
        if !force {
            let cached: Option<String> = self
                .db
                .query_row(
                    "SELECT hashes FROM cache WHERE path=? AND stamp=?",
                    params![key, stamp],
                    |r| r.get(0),
                )
                .optional()
                .map_err(describe)?;
            if let Some(raw) = cached {
                return serde_json::from_str(&raw).map_err(describe);
            }
        }
        let raw = fingerprint::read(&mut f, &|| check())?;
        self.db
            .execute(
                "INSERT OR REPLACE INTO cache VALUES(?,?,?)",
                params![key, stamp, json(&raw)?],
            )
            .map_err(describe)?;
        Ok(raw)
    }
    /// Per-track digests of a CD CHD, cached like whole-file digests under a
    /// separate key so unchanged CHDs are decompressed only once.
    fn chd_tracks(&self, path: &Path, check: Check) -> Outcome<Vec<RawHashes>> {
        let _guards = native::lock_path(path.parent().ok_or("Missing parent")?)?;
        let mut f = native::open_regular(path)?;
        let m = f.metadata().map_err(describe)?;
        let stamp = format!("chd-v1:{:?}:{}:{:?}", file_id(&f)?, m.len(), m.modified().map_err(describe)?);
        let key = format!("chd-tracks:{}", path.to_str().ok_or("Unsupported path")?);
        let cached: Option<String> = self
            .db
            .query_row("SELECT hashes FROM cache WHERE path=? AND stamp=?", params![key, stamp], |r| r.get(0))
            .optional()
            .map_err(describe)?;
        if let Some(raw) = cached {
            return serde_json::from_str(&raw).map_err(describe);
        }
        let tracks = crate::disc::chd_tracks(&mut f, &|| check())?;
        self.db
            .execute("INSERT OR REPLACE INTO cache VALUES(?,?,?)", params![key, stamp, json(&tracks)?])
            .map_err(describe)?;
        Ok(tracks)
    }
}

mod maintenance;
#[cfg(test)]
mod tests;
