//! Bundled, read-only ROM reference database derived from No-Intro (cartridge)
//! and Redump (disc) DAT snapshots.
//!
//! The developer-side builder (`tools/reference-builder`) turns one or more
//! provider sources (DAT archives or directories) into a compact SQLite file using [`build`]. The application embeds a
//! gzip copy, installs it into its data directory with [`install`], and opens it
//! read-only with [`Reference::open`]. It is separate from every managed library.
use crate::{
    fingerprint::{disc_system, raw_extensions, RawHashes},
    native::{describe, Outcome},
};
use quick_xml::{events::Event, Reader};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const FORMAT: &str = "romnomicon-reference";
pub const SCHEMA_VERSION: u32 = 2;
/// Largest DAT file the parser accepts.
pub const MAX_DAT_BYTES: usize = 64 * 1024 * 1024;
const MAX_RECORDS_PER_DAT: usize = 500_000;
const MAX_INSTALLED_BYTES: u64 = 512 * 1024 * 1024;
const SCHEMA: &str = "
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE dataset(id INTEGER PRIMARY KEY, provider TEXT NOT NULL, system TEXT NOT NULL,
  name TEXT NOT NULL, version TEXT NOT NULL, source TEXT NOT NULL, sha256 TEXT NOT NULL,
  records INTEGER NOT NULL);
CREATE TABLE release(system TEXT NOT NULL, size INTEGER NOT NULL, name TEXT NOT NULL,
  game TEXT NOT NULL, crc BLOB NOT NULL, md5 BLOB NOT NULL, sha1 BLOB NOT NULL, sha256 BLOB NOT NULL,
  dataset INTEGER NOT NULL REFERENCES dataset(id));
";

type Check<'a> = &'a dyn Fn() -> Outcome<()>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatRom {
    /// The enclosing `<game>`; for disc DATs, one disc.
    pub game: String,
    pub name: String,
    pub size: u64,
    pub crc: String,
    pub md5: String,
    pub sha1: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Default)]
pub struct DatFile {
    pub name: String,
    pub version: String,
    pub roms: Vec<DatRom>,
    /// ROM records left out because they are marked nodump/baddump or have no digest.
    pub skipped: usize,
}

/// Parse a No-Intro/Logiqx XML DAT. With `header_only`, stop after `</header>`.
/// Input, nesting, attribute and record counts are bounded, and internal entity
/// definitions are rejected; quick-xml never resolves external resources.
pub fn parse_dat(bytes: &[u8], header_only: bool, check: Check) -> Outcome<DatFile> {
    if bytes.len() > MAX_DAT_BYTES {
        return Err("DAT exceeds 64 MiB.".into());
    }
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().expand_empty_elements = true;
    let mut dat = DatFile::default();
    let mut stack: Vec<Vec<u8>> = Vec::new();
    let mut game = String::new();
    loop {
        check()?;
        match reader.read_event().map_err(describe)? {
            Event::Start(e) => {
                let tag = e.name().as_ref().as_bytes().to_vec();
                if stack.len() > 32 || e.len() > 8192 || (stack.is_empty() && tag != b"datafile") {
                    return Err("Invalid DAT structure.".into());
                }
                if stack.len() == 1 && matches!(tag.as_slice(), b"game" | b"machine") {
                    game.clear();
                    for attr in e.attributes() {
                        let attr = attr.map_err(describe)?;
                        if attr.key.as_ref().as_bytes() == b"name" {
                            #[allow(deprecated)]
                            let value = attr.unescape_value().map_err(describe)?;
                            game = value.into_owned();
                        }
                    }
                    if game.len() > 1024 {
                        return Err("Invalid DAT game name.".into());
                    }
                }
                if tag == b"rom"
                    && stack.len() == 2
                    && matches!(stack[1].as_slice(), b"game" | b"machine")
                {
                    let mut attrs = BTreeMap::new();
                    for attr in e.attributes() {
                        let attr = attr.map_err(describe)?;
                        #[allow(deprecated)]
                        let value = attr.unescape_value().map_err(describe)?.into_owned();
                        attrs.insert(attr.key.as_ref().as_bytes().to_vec(), value);
                    }
                    let attr = |key: &[u8]| attrs.get(key).map(String::as_str).unwrap_or("");
                    let size = attr(b"size").parse::<u64>().map_err(|_| "Invalid DAT ROM size.")?;
                    let name = attr(b"name");
                    if name.is_empty() || name.len() > 1024 {
                        return Err("Invalid DAT ROM name.".into());
                    }
                    let mut hashes = Vec::new();
                    for (key, n) in [("crc", 8), ("md5", 32), ("sha1", 40), ("sha256", 64)] {
                        let s = attr(key.as_bytes()).to_ascii_lowercase();
                        if !s.is_empty() && (s.len() != n || !s.bytes().all(|b| b.is_ascii_hexdigit())) {
                            return Err(format!("Invalid {key} digest for {name}."));
                        }
                        hashes.push(s);
                    }
                    let status = attr(b"status");
                    if status == "nodump" || status == "baddump" || hashes.iter().all(String::is_empty) {
                        dat.skipped += 1;
                    } else {
                        let [crc, md5, sha1, sha256]: [String; 4] =
                            hashes.try_into().map_err(|_| "Invalid digests")?;
                        dat.roms.push(DatRom { game: game.clone(), name: name.into(), size, crc, md5, sha1, sha256 });
                    }
                    if dat.roms.len() + dat.skipped > MAX_RECORDS_PER_DAT {
                        return Err("Too many DAT records.".into());
                    }
                }
                stack.push(tag);
            }
            Event::End(e) => {
                stack.pop().ok_or("Invalid DAT closing tag")?;
                if header_only && e.name().as_ref() == "header" {
                    dat.name = dat.name.trim().into();
                    dat.version = dat.version.trim().into();
                    return Ok(dat);
                }
            }
            Event::Text(t) if stack.len() == 3 && stack[1] == b"header" => {
                let value: &str = t.as_ref();
                header_text(&mut dat, &stack[2], value)?;
            }
            Event::GeneralRef(r) if stack.len() == 3 && stack[1] == b"header" => {
                let value = match r.as_ref() {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    _ => return Err("Unsupported entity in DAT header.".into()),
                };
                header_text(&mut dat, &stack[2], value)?;
            }
            Event::DocType(t) if t.as_ref().contains('[') => {
                return Err("DAT internal entity definitions are unsupported.".into())
            }
            Event::Eof => break,
            _ => (),
        }
    }
    if !stack.is_empty() {
        return Err("Truncated DAT.".into());
    }
    dat.name = dat.name.trim().into();
    dat.version = dat.version.trim().into();
    if dat.name.is_empty() {
        return Err("DAT header has no name.".into());
    }
    Ok(dat)
}

fn header_text(dat: &mut DatFile, tag: &[u8], value: &str) -> Outcome<()> {
    let field = match tag {
        b"name" => &mut dat.name,
        b"version" => &mut dat.version,
        _ => return Ok(()),
    };
    field.push_str(value);
    if field.len() > 4096 {
        return Err("DAT header is too long.".into());
    }
    Ok(())
}

/// Developer-maintained mapping from DAT header names to canonical system IDs.
#[derive(Clone, Debug, Deserialize)]
pub struct Mapping {
    pub provider: String,
    pub homepage: String,
    pub terms: String,
    pub license: String,
    pub systems: BTreeMap<String, String>,
}

impl Mapping {
    pub fn validate(&self) -> Outcome<()> {
        if self.provider.trim().is_empty() || self.systems.is_empty() {
            return Err("Mapping needs a provider and at least one system.".into());
        }
        for (dat, system) in &self.systems {
            if crate::known_system(system) != Some(system.as_str()) {
                return Err(format!("{dat}: {system} is not a canonical system ID."));
            }
            if raw_extensions(system).is_empty() && !disc_system(system) {
                return Err(format!("{dat}: {system} has no cartridge or disc identification profile."));
            }
        }
        Ok(())
    }
}

pub struct BuildInput {
    /// Path inside the archive or directory, for provenance and reports.
    pub source: String,
    pub bytes: Vec<u8>,
}

/// One provider's DATs with its mapping and provenance.
pub struct BuildSource {
    pub mapping: Mapping,
    pub options: BuildOptions,
    pub inputs: Vec<Outcome<BuildInput>>,
}

#[derive(Clone)]
pub struct BuildOptions {
    /// Human-readable snapshot name, e.g. the archive file stem.
    pub snapshot: String,
    pub archive: String,
    pub archive_sha256: String,
    pub generator: String,
}

#[derive(Debug, Default, Serialize)]
pub struct DatasetReport {
    pub provider: String,
    pub source: String,
    pub name: String,
    pub version: String,
    pub system: String,
    pub records: usize,
    pub skipped: usize,
}

#[derive(Debug, Default, Serialize)]
pub struct BuildReport {
    pub datasets: Vec<DatasetReport>,
    /// DATs whose header has no mapping (system not identified by the app).
    pub unsupported: Vec<String>,
    /// Mapped header names that were not present in the input.
    pub missing: Vec<String>,
    /// Non-DAT files and unreadable unmapped DATs.
    pub ignored: Vec<String>,
    /// Identical digests listed under different filenames; such files are
    /// reported as possible matches, never renamed.
    pub conflicts: Vec<String>,
    pub records: usize,
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2)
        .filter_map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok())
        .collect()
}

/// Provenance of one provider source, stored as JSON in the `sources` meta key.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SourceInfo {
    pub provider: String,
    pub homepage: String,
    pub terms: String,
    pub license: String,
    pub snapshot: String,
    pub archive: String,
    pub archive_sha256: String,
}

/// Build a reference database at `out` (which must not exist) from one or more
/// provider sources. A mapped DAT that fails to parse aborts the build.
pub fn build(sources: Vec<BuildSource>, out: &Path, check: Check) -> Outcome<BuildReport> {
    File::create_new(out).map_err(describe)?;
    populate(sources, &mut Connection::open(out).map_err(describe)?, check)
}

fn populate(sources: Vec<BuildSource>, db: &mut Connection, check: Check) -> Outcome<BuildReport> {
    if sources.is_empty() {
        return Err("No reference sources.".into());
    }
    let mut providers = BTreeSet::new();
    for s in &sources {
        s.mapping.validate()?;
        if !providers.insert(s.mapping.provider.clone()) {
            return Err(format!("Provider {} is listed twice.", s.mapping.provider));
        }
    }
    db.execute_batch("PRAGMA journal_mode=OFF; PRAGMA synchronous=OFF; PRAGMA page_size=4096;")
        .map_err(describe)?;
    db.execute_batch(SCHEMA).map_err(describe)?;
    let mut report = BuildReport::default();
    let mut generator = String::new();
    let mut found = BTreeSet::new();
    let mut parsed = Vec::new();
    let mut infos = Vec::new();
    for BuildSource { mapping, options, inputs } in sources {
    let provider = mapping.provider.clone();
    for input in inputs {
        check()?;
        let input = input?;
        let lower = input.source.to_ascii_lowercase();
        let path = lower.split(" (oversized").next().unwrap_or_default();
        if !(path.ends_with(".dat") || path.ends_with(".xml")) {
            report.ignored.push(input.source);
            continue;
        }
        let header = match parse_dat(&input.bytes, true, check) {
            Ok(h) => h,
            Err(e) => {
                report.ignored.push(format!("{} ({e})", input.source));
                continue;
            }
        };
        let Some(system) = mapping.systems.get(&header.name) else {
            report.unsupported.push(format!("{provider}: {}", header.name));
            continue;
        };
        let dat = parse_dat(&input.bytes, false, check).map_err(|e| format!("{}: {e}", input.source))?;
        if dat.roms.is_empty() {
            return Err(format!("{}: no usable ROM records.", input.source));
        }
        found.insert((provider.clone(), header.name.clone()));
        let digest = format!("{:x}", Sha256::digest(&input.bytes));
        parsed.push((provider.clone(), input.source, system.clone(), dat, digest));
    }
    report.missing.extend(
        mapping.systems.keys().filter(|k| !found.contains(&(provider.clone(), (*k).clone()))).map(|k| format!("{provider}: {k}")),
    );
    infos.push(SourceInfo {
        provider,
        homepage: mapping.homepage,
        terms: mapping.terms,
        license: mapping.license,
        snapshot: options.snapshot,
        archive: options.archive,
        archive_sha256: options.archive_sha256,
    });
    generator = options.generator;
    }
    // Stable order makes regenerated databases reproducible.
    parsed.sort_by(|a, b| (&a.0, &a.2, &a.3.name, &a.1).cmp(&(&b.0, &b.2, &b.3.name, &b.1)));
    let tx = db.transaction().map_err(describe)?;
    let mut seen = BTreeSet::new();
    for (provider, source, system, dat, digest) in parsed {
        check()?;
        tx.execute(
            "INSERT INTO dataset(provider,system,name,version,source,sha256,records) VALUES(?,?,?,?,?,?,?)",
            params![provider, system, dat.name, dat.version, source, digest, dat.roms.len() as i64],
        )
        .map_err(describe)?;
        let id = tx.last_insert_rowid();
        let mut records = 0;
        let mut roms = dat.roms.clone();
        roms.sort_by(|a, b| (a.size, &a.name, &a.game, &a.sha1, &a.md5).cmp(&(b.size, &b.name, &b.game, &b.sha1, &b.md5)));
        for r in roms {
            let key = (system.clone(), r.size, r.name.clone(), r.game.clone(), r.crc.clone(), r.md5.clone(), r.sha1.clone(), r.sha256.clone());
            if !seen.insert(key) {
                continue;
            }
            tx.execute(
                "INSERT INTO release VALUES(?,?,?,?,?,?,?,?,?)",
                params![system, r.size as i64, r.name, r.game, unhex(&r.crc), unhex(&r.md5), unhex(&r.sha1), unhex(&r.sha256), id],
            )
            .map_err(describe)?;
            records += 1;
        }
        report.records += records;
        report.datasets.push(DatasetReport {
            provider,
            source,
            name: dat.name,
            version: dat.version,
            system,
            records,
            skipped: dat.skipped,
        });
    }
    tx.execute_batch("CREATE INDEX release_lookup ON release(system,size); CREATE INDEX release_game ON release(system,game);")
        .map_err(describe)?;
    {
        let mut stmt = tx
            .prepare(
                "SELECT system, size, hex(sha1), hex(md5), hex(crc), group_concat(DISTINCT name) FROM release
                 GROUP BY system, size, sha1, md5, crc HAVING count(DISTINCT name) > 1 ORDER BY system, size",
            )
            .map_err(describe)?;
        let rows = stmt
            .query_map([], |r| {
                Ok(format!(
                    "{} · {} bytes · {}",
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(5)?
                ))
            })
            .map_err(describe)?;
        for row in rows {
            let row = row.map_err(describe)?;
            if !disc_system(row.split(' ').next().unwrap_or_default()) {
                report.conflicts.push(row);
            }
        }
    }
    report.unsupported.sort();
    report.unsupported.dedup();
    let systems: BTreeSet<_> = report.datasets.iter().map(|d| d.system.clone()).collect();
    let join = |f: fn(&SourceInfo) -> &str| infos.iter().map(f).collect::<Vec<_>>().join("; ");
    for (k, v) in [
        ("format", FORMAT.to_string()),
        ("schema_version", SCHEMA_VERSION.to_string()),
        ("provider", infos.iter().map(|i| i.provider.as_str()).collect::<Vec<_>>().join(", ")),
        ("homepage", join(|i| &i.homepage)),
        ("terms", join(|i| &i.terms)),
        ("license", join(|i| &i.license)),
        ("snapshot", join(|i| &i.snapshot)),
        ("archive", join(|i| &i.archive)),
        ("archive_sha256", join(|i| &i.archive_sha256)),
        ("sources", serde_json::to_string(&infos).map_err(describe)?),
        ("generator", generator.clone()),
        ("records", report.records.to_string()),
        ("systems", systems.into_iter().collect::<Vec<_>>().join(",")),
    ] {
        tx.execute("INSERT INTO meta VALUES(?,?)", params![k, v]).map_err(describe)?;
    }
    tx.commit().map_err(describe)?;
    if report.records == 0 {
        return Err("No mapped DAT records were found.".into());
    }
    db.execute_batch("VACUUM;").map_err(describe)?;
    Ok(report)
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ReferenceInfo {
    pub provider: String,
    pub snapshot: String,
    pub homepage: String,
    pub terms: String,
    pub license: String,
    pub records: u64,
    pub systems: Vec<String>,
    /// Each provider source, in build order.
    pub sources: Vec<SourceInfo>,
    /// Content fingerprint; changes whenever the reference data changes.
    pub id: String,
}

/// Result of [`Reference::disc_games`].
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DiscMatch {
    /// The identified games when `identified`, otherwise every candidate.
    pub games: Vec<String>,
    /// Every track belongs to exactly one fully present game.
    pub identified: bool,
    pub matched_tracks: usize,
}

/// An opened, read-only reference database.
pub struct Reference {
    db: Connection,
    discs: Option<LocalDiscs>,
    pub info: ReferenceInfo,
}

#[derive(Clone)]
pub struct LocalDiscs(std::sync::Arc<std::sync::Mutex<Reference>>);

impl LocalDiscs {
    fn read(&self) -> Outcome<std::sync::MutexGuard<'_, Reference>> {
        self.0.lock().map_err(|_| "Local disc index unavailable.".into())
    }

    /// Only fixed filenames are accepted. No external SQLite databases or archives.
    pub fn load(dir: &Path) -> Outcome<Option<Self>> {
        let _guards = crate::native::lock_path(dir)?;
        let mut inputs = Vec::new();
        for name in ["psx.dat", "segacd.dat"] {
            let path = dir.join(name);
            match fs::symlink_metadata(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(describe(e)),
                Ok(_) => {}
            }
            let mut bytes = Vec::new();
            crate::native::open_regular(&path)?.take(MAX_DAT_BYTES as u64 + 1)
                .read_to_end(&mut bytes).map_err(describe)?;
            inputs.push(BuildInput { source: name.into(), bytes });
        }
        if inputs.is_empty() { return Ok(None); }
        Self::index(inputs).map(Some)
    }

    fn index(inputs: Vec<BuildInput>) -> Outcome<Self> {
        let mapping: Mapping = serde_json::from_str(include_str!("../../reference/redump-systems.json")).map_err(describe)?;
        let mut digest = Sha256::new();
        for input in &inputs {
            digest.update(input.source.as_bytes());
            digest.update(Sha256::digest(&input.bytes));
        }
        let options = BuildOptions {
            snapshot: "Local disc DATs".into(), archive: "Local files".into(),
            archive_sha256: format!("{:x}", digest.finalize()), generator: "local-v1".into(),
        };
        let count = inputs.len();
        let source = BuildSource { mapping, options, inputs: inputs.into_iter().map(Ok).collect() };
        let mut db = Connection::open_in_memory().map_err(describe)?;
        let report = populate(vec![source], &mut db, &|| Ok(()))?;
        if report.datasets.len() != count || report.datasets.iter().any(|d| d.source != format!("{}.dat", d.system)) {
            return Err("Check disc DAT headers and filenames.".into());
        }
        {
            let mut stmt = db.prepare("SELECT DISTINCT game FROM release").map_err(describe)?;
            let games = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(describe)?;
            for game in games {
                let name = game.map_err(describe)?;
                if name.trim().is_empty() || name.contains(['/', '\\']) || crate::relative(&format!("{name}.chd")).is_err() {
                    return Err("Invalid disc title in local DAT.".into());
                }
            }
        }
        let index = Reference::from_db(db, Path::new("local DATs"), true)?;
        Ok(Self(std::sync::Arc::new(std::sync::Mutex::new(index))))
    }
}

impl Reference {
    pub fn with_discs(mut self, discs: LocalDiscs) -> Outcome<Self> {
        {
            let local = discs.read()?;
            let info = &local.info;
            self.info.sources.extend(info.sources.clone());
            self.info.systems.extend(info.systems.clone());
            self.info.records += info.records;
            self.info.provider.push_str(", Redump (local)");
            self.info.snapshot.push_str("; Local disc DATs");
            self.info.id = format!("{:x}", Sha256::digest(format!("{}:{}", self.info.id, info.id)));
        }
        self.discs = Some(discs);
        Ok(self)
    }

    /// Opens and fully checks reference data, including its record count.
    pub fn open(path: &Path) -> Outcome<Self> {
        Self::open_with(path, true)
    }

    /// Opens reference data that [`install`] already checked in full this session,
    /// skipping the scan of the whole release table.
    pub fn open_installed(path: &Path) -> Outcome<Self> {
        Self::open_with(path, false)
    }

    fn open_with(path: &Path, count_records: bool) -> Outcome<Self> {
        let invalid = |e: String| format!("Reference data at {} is invalid: {e}", path.display());
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
            .map_err(|e| invalid(e.to_string()))?;
        Self::from_db(db, path, count_records)
    }

    fn from_db(db: Connection, path: &Path, count_records: bool) -> Outcome<Self> {
        let invalid = |e: String| format!("Reference data at {} is invalid: {e}", path.display());
        db.execute_batch("PRAGMA query_only=ON;").map_err(|e| invalid(e.to_string()))?;
        let meta = |key: &str| -> Outcome<String> {
            db.query_row("SELECT value FROM meta WHERE key=?", [key], |r| r.get(0))
                .optional()
                .map_err(|e| invalid(e.to_string()))?
                .ok_or_else(|| invalid(format!("missing {key}")))
        };
        if meta("format")? != FORMAT {
            return Err(invalid("unknown format".into()));
        }
        if meta("schema_version")? != SCHEMA_VERSION.to_string() {
            return Err(invalid("unsupported schema version".into()));
        }
        let records = meta("records")?.parse().map_err(|_| invalid("bad record count".into()))?;
        if count_records {
            let actual: u64 = db
                .query_row("SELECT count(*) FROM release", [], |r| r.get(0))
                .map_err(|e| invalid(e.to_string()))?;
            if actual != records {
                return Err(invalid("record count mismatch".into()));
            }
        }
        let id = format!("{}:{}", meta("archive_sha256")?, meta("generator")?);
        let info = ReferenceInfo {
            provider: meta("provider")?,
            snapshot: meta("snapshot")?,
            homepage: meta("homepage")?,
            terms: meta("terms")?,
            license: meta("license")?,
            records,
            systems: meta("systems")?.split(',').filter(|s| !s.is_empty()).map(String::from).collect(),
            sources: serde_json::from_str(&meta("sources")?).map_err(|e| invalid(e.to_string()))?,
            id: format!("{:x}", Sha256::digest(id.as_bytes())),
        };
        Ok(Self { db, info, discs: None })
    }

    /// Candidate filenames matching size and every digest present in both the file
    /// and the record. The flag is true when the record carries a strong digest.
    pub fn lookup(&self, system: &str, h: &RawHashes) -> Outcome<Vec<(String, bool)>> {
        let mut stmt = self
            .db
            .prepare_cached(
                "SELECT name, length(md5)+length(sha1)+length(sha256) > 0 FROM release
                 WHERE system=?1 AND size=?2
                 AND (length(crc)=0 OR crc=?3) AND (length(md5)=0 OR md5=?4)
                 AND (length(sha1)=0 OR sha1=?5) AND (length(sha256)=0 OR sha256=?6)
                 LIMIT 64",
            )
            .map_err(describe)?;
        let rows = stmt
            .query_map(
                params![system, h.size as i64, unhex(&h.crc), unhex(&h.md5), unhex(&h.sha1), unhex(&h.sha256)],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)),
            )
            .map_err(describe)?;
        let mut merged = BTreeMap::<String, bool>::new();
        for row in rows {
            let (name, strong) = row.map_err(describe)?;
            *merged.entry(name).or_default() |= strong;
        }
        Ok(merged.into_iter().collect())
    }

    /// Disc games whose data tracks are exactly the given tracks. Each track is
    /// matched by size and every shared digest (a strong one required), cue
    /// sheets are ignored, and a game counts only when all of its tracks are
    /// present. `tracks` may span several discs of one set.
    pub fn disc_games(&self, system: &str, tracks: &[RawHashes]) -> Outcome<DiscMatch> {
        if let Some(local) = &self.discs { return local.read()?.disc_games(system, tracks); }
        let mut by_track = Vec::with_capacity(tracks.len());
        {
            let mut stmt = self
                .db
                .prepare_cached(
                    "SELECT DISTINCT game FROM release
                     WHERE system=?1 AND size=?2 AND lower(name) NOT LIKE '%.cue'
                     AND length(md5)+length(sha1)+length(sha256) > 0
                     AND (length(crc)=0 OR crc=?3) AND (length(md5)=0 OR md5=?4)
                     AND (length(sha1)=0 OR sha1=?5) AND (length(sha256)=0 OR sha256=?6)
                     LIMIT 64",
                )
                .map_err(describe)?;
            for h in tracks {
                let rows = stmt
                    .query_map(
                        params![system, h.size as i64, unhex(&h.crc), unhex(&h.md5), unhex(&h.sha1), unhex(&h.sha256)],
                        |r| r.get::<_, String>(0),
                    )
                    .map_err(describe)?;
                by_track.push(rows.collect::<Result<BTreeSet<_>, _>>().map_err(describe)?);
            }
        }
        let candidates: BTreeSet<String> = by_track.iter().flatten().cloned().collect();
        // Track content key: MD5 when the record lists one, otherwise SHA-1.
        let key = |size: u64, sha1: &str, md5: &str| {
            if md5.is_empty() { (size, format!("sha1:{}", sha1.to_ascii_lowercase())) } else { (size, format!("md5:{}", md5.to_ascii_lowercase())) }
        };
        let mut supply = BTreeMap::<_, usize>::new();
        for h in tracks {
            *supply.entry(key(h.size, "", &h.md5)).or_default() += 1;
            *supply.entry(key(h.size, &h.sha1, "")).or_default() += 1;
        }
        let mut stmt = self
            .db
            .prepare_cached(
                "SELECT size, lower(hex(sha1)), lower(hex(md5)) FROM release
                 WHERE system=?1 AND game=?2 AND lower(name) NOT LIKE '%.cue'",
            )
            .map_err(describe)?;
        // A game is complete when every one of its tracks is present (with multiplicity).
        let mut complete = BTreeMap::<String, BTreeMap<(u64, String), usize>>::new();
        for game in &candidates {
            let mut need = BTreeMap::<_, usize>::new();
            let rows = stmt
                .query_map(params![system, game], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
                .map_err(describe)?;
            for row in rows {
                let (size, sha1, md5) = row.map_err(describe)?;
                *need.entry(key(size as u64, &sha1, &md5)).or_default() += 1;
            }
            if !need.is_empty() && need.iter().all(|(k, n)| supply.get(k).is_some_and(|s| s >= n)) {
                complete.insert(game.clone(), need);
            }
        }
        // Identified when the complete games account for every track exactly once
        // and no two of them are interchangeable.
        let mut demand = BTreeMap::<_, usize>::new();
        for need in complete.values() {
            for (k, n) in need {
                *demand.entry(k.clone()).or_default() += n;
            }
        }
        let distinct: BTreeSet<_> = complete.values().collect();
        let identified = !tracks.is_empty()
            && demand.values().sum::<usize>() == tracks.len()
            && demand.iter().all(|(k, n)| supply.get(k) == Some(n))
            && distinct.len() == complete.len();
        Ok(DiscMatch {
            games: if identified { complete.into_keys().collect() } else { candidates.into_iter().collect() },
            identified,
            matched_tracks: by_track.iter().filter(|g| !g.is_empty()).count(),
        })
    }

    /// Dataset label per canonical system, e.g. "No-Intro 20261127-011146".
    pub fn datasets(&self) -> Outcome<BTreeMap<String, String>> {
        let mut stmt = self
            .db
            .prepare("SELECT system, provider, group_concat(DISTINCT version) FROM dataset GROUP BY system, provider ORDER BY system, provider")
            .map_err(describe)?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
            .map_err(describe)?;
        let mut out = BTreeMap::<String, String>::new();
        for row in rows {
            let (system, provider, versions) = row.map_err(describe)?;
            let label = format!("{provider} {}", versions.replace(',', ", "));
            out.entry(system).and_modify(|l| *l = format!("{l}; {label}")).or_insert(label);
        }
        if let Some(local) = &self.discs { out.extend(local.read()?.datasets()?); }
        Ok(out)
    }
}

/// Install gzip-compressed bundled reference data into `dir` and return its path.
/// The file is named by content digest, written to a partial file, verified, and
/// published without replacing an existing file. A damaged earlier install is
/// removed and installed again. User library data is never touched.
pub fn install(bundled: &[u8], dir: &Path) -> Outcome<PathBuf> {
    if bundled.is_empty() {
        return Err("This build has no bundled reference data.".into());
    }
    let digest = format!("{:x}", Sha256::digest(bundled));
    let path = dir.join(format!("reference-{}.db", &digest[..16]));
    if path.try_exists().map_err(describe)? {
        if Reference::open(&path).is_ok() {
            return Ok(path);
        }
        // A damaged install only ever holds this app's own copy of the bundled data.
        fs::remove_file(&path).map_err(describe)?;
    }
    fs::create_dir_all(dir).map_err(describe)?;
    let partial = dir.join(format!("reference-{}-{}.partial", &digest[..16], uuid::Uuid::new_v4()));
    let result = (|| {
        let mut out = File::create_new(&partial).map_err(describe)?;
        let mut decoder = flate2::read::GzDecoder::new(bundled).take(MAX_INSTALLED_BYTES + 1);
        let written = std::io::copy(&mut decoder, &mut out).map_err(|e| format!("Bundled reference data is damaged: {e}"))?;
        if written > MAX_INSTALLED_BYTES {
            return Err("Bundled reference data is too large.".into());
        }
        out.flush().map_err(describe)?;
        out.sync_all().map_err(describe)?;
        drop(out);
        Reference::open(&partial)?;
        match fs::hard_link(&partial, &path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Reference::open(&path).map(|_| ()),
            Err(e) => Err(describe(e)),
        }
    })();
    let _ = fs::remove_file(&partial);
    result.map(|_| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapping() -> Mapping {
        Mapping {
            provider: "Test".into(),
            homepage: "https://example.invalid".into(),
            terms: "https://example.invalid/terms".into(),
            license: "Synthetic".into(),
            systems: [("Synthetic GB".to_string(), "gb".to_string()), ("Missing NES".to_string(), "nes".to_string())].into(),
        }
    }

    fn opts() -> BuildOptions {
        BuildOptions { snapshot: "Snap".into(), archive: "a.zip".into(), archive_sha256: "00".into(), generator: "t".into() }
    }

    fn dat(name: &str, body: &str) -> BuildInput {
        BuildInput {
            source: format!("{name}.dat"),
            bytes: format!("<?xml version=\"1.0\"?><datafile><header><name>{name}</name><version>7</version></header>{body}</datafile>").into_bytes(),
        }
    }

    #[test]
    fn builds_reports_and_looks_up_reference_data() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("ref.db");
        let abc_md5 = "900150983cd24fb0d6963f7d28e17f72";
        let inputs = vec![
            Ok(dat("Synthetic GB", &format!(
                r#"<game name="A"><rom name="Known.gb" size="3" crc="352441c2" md5="{abc_md5}"/></game>
                   <game name="B"><rom name="Twin A.gb" size="4" md5="11111111111111111111111111111111"/></game>
                   <game name="C"><rom name="Twin B.gb" size="4" md5="11111111111111111111111111111111"/></game>
                   <game name="D"><rom name="Bad.gb" size="9" status="baddump" md5="22222222222222222222222222222222"/></game>"#))),
            Ok(dat("Nintendo - Wii U (Digital)", r#"<game name="x"><rom name="x" size="1" crc="00000000"/></game>"#)),
            Ok(BuildInput { source: "index.txt".into(), bytes: b"listing".to_vec() }),
        ];
        let options = opts();
        let report = build(vec![BuildSource { mapping: mapping(), options, inputs }], &out, &|| Ok(())).unwrap();
        assert_eq!(report.records, 3);
        assert_eq!(report.datasets[0].skipped, 1);
        assert_eq!(report.unsupported, vec!["Test: Nintendo - Wii U (Digital)"]);
        assert_eq!(report.missing, vec!["Test: Missing NES"]);
        assert_eq!(report.ignored, vec!["index.txt"]);
        assert_eq!(report.conflicts.len(), 1);
        assert!(build(vec![BuildSource { mapping: mapping(), options: opts(), inputs: vec![] }], &out, &|| Ok(())).is_err(), "never overwrites");

        let r = Reference::open(&out).unwrap();
        assert_eq!(r.info.snapshot, "Snap");
        assert_eq!(r.info.systems, vec!["gb"]);
        assert_eq!(r.datasets().unwrap()["gb"], "Test 7");
        let known = RawHashes { size: 3, crc: "352441c2".into(), md5: abc_md5.into(), sha1: "a".repeat(40), sha256: "b".repeat(64) };
        assert_eq!(r.lookup("gb", &known).unwrap(), vec![("Known.gb".to_string(), true)]);
        assert!(r.lookup("gbc", &known).unwrap().is_empty());
        let twin = RawHashes { size: 4, crc: "0".repeat(8), md5: "1".repeat(32), sha1: "c".repeat(40), sha256: "d".repeat(64) };
        assert_eq!(r.lookup("gb", &twin).unwrap().len(), 2);
    }

    #[test]
    fn local_discs_check_headers_titles_and_track_hashes() {
        let input = |name: &str| BuildInput {
            source: "psx.dat".into(),
            bytes: dat("Sony - PlayStation", &format!(
                r#"<game name="{name}"><rom name="track.bin" size="3" md5="900150983cd24fb0d6963f7d28e17f72"/></game>"#
            )).bytes,
        };
        let mut wrong = input("Sample");
        wrong.source = "segacd.dat".into();
        assert!(LocalDiscs::index(vec![wrong]).is_err());
        assert!(LocalDiscs::index(vec![input("../escape")]).is_err());
        let local = LocalDiscs::index(vec![input("Sample")]).unwrap();
        let r = local.read().unwrap();
        let mut track = RawHashes { size: 3, crc: "352441c2".into(), md5: "900150983cd24fb0d6963f7d28e17f72".into(), sha1: "a".repeat(40), sha256: "b".repeat(64) };
        assert!(r.disc_games("psx", &[track.clone()]).unwrap().identified);
        track.size += 1;
        assert!(!r.disc_games("psx", &[track]).unwrap().identified);
    }

    #[test]
    fn rejects_unsafe_or_malformed_dats_and_mappings() {
        let ok = |s: &str| parse_dat(s.as_bytes(), false, &|| Ok(()));
        assert!(ok(r#"<!DOCTYPE d [<!ENTITY x "y">]><datafile><header><name>n</name></header></datafile>"#).is_err());
        assert!(ok(r#"<other/>"#).is_err());
        assert!(ok(r#"<datafile><header><name>n</name></header><game><rom name="a" size="x" crc="00000000"/></game></datafile>"#).is_err());
        assert!(ok(r#"<datafile><header><name>n</name></header><game><rom name="a" size="1" crc="zz"/></game></datafile>"#).is_err());
        assert!(ok(r#"<datafile><header><name>n</name></header><game><rom name="a" size="1" crc="00000000"/></game>"#).is_err());
        let named = ok(r#"<datafile><header><name> Nintendo - Game &amp; Watch </name></header></datafile>"#).unwrap();
        assert_eq!(named.name, "Nintendo - Game & Watch");
        let mut m = mapping();
        m.systems.insert("Saturn".into(), "saturn".into());
        assert!(m.validate().is_err(), "systems without cartridge or disc identification are rejected");
        let mut m = mapping();
        m.systems.insert("Bogus".into(), "not-a-system".into());
        assert!(m.validate().is_err());
    }

    #[test]
    fn install_publishes_verified_copy_and_rejects_damage() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("src.db");
        let options = BuildOptions { snapshot: "S".into(), archive: "a".into(), archive_sha256: "1".into(), generator: "t".into() };
        build(vec![BuildSource { mapping: mapping(), options, inputs: vec![Ok(dat("Synthetic GB", r#"<game name="A"><rom name="A.gb" size="1" crc="00000000"/></game>"#))] }], &db, &|| Ok(())).unwrap();
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        gz.write_all(&fs::read(&db).unwrap()).unwrap();
        let gz = gz.finish().unwrap();
        let home = dir.path().join("app");
        let first = install(&gz, &home).unwrap();
        assert_eq!(install(&gz, &home).unwrap(), first);
        assert_eq!(Reference::open(&first).unwrap().info.snapshot, "S");
        assert!(install(&gz[..gz.len() / 2], &home).is_err());
        assert!(install(&[], &home).is_err());
        let leftovers = fs::read_dir(&home).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "partial")).count();
        assert_eq!(leftovers, 0);

        // A damaged installed copy is replaced by a fresh install from the bundled data.
        fs::write(&first, b"damaged").unwrap();
        assert_eq!(install(&gz, &home).unwrap(), first);
        assert_eq!(Reference::open(&first).unwrap().info.snapshot, "S");
    }
}
