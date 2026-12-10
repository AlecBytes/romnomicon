use crate::*;
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Firmware {
    Onion,
    Allium,
    Minui,
    Tortos,
    Adam,
    Generic,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BiosOptions {
    pub firmware: Firmware,
    pub generic_folder: Option<PathBuf>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct BiosFile {
    pub path: String,
    pub systems: BTreeSet<String>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct BiosInventory {
    pub files: Vec<BiosFile>,
    pub issues: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BiosRow {
    pub system: String,
    pub destination: Option<String>,
    pub source: Option<String>,
    pub status: &'static str,
    pub detail: Option<String>,
    #[serde(skip)]
    pub(crate) fingerprint: Option<[u8; 32]>,
    #[serde(skip)]
    pub(crate) bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BiosPreview {
    pub id: String,
    pub folder: String,
    pub rows: Vec<BiosRow>,
    pub issues: Vec<String>,
}

impl BiosPreview {
    pub(crate) fn jobs(&self) -> impl Iterator<Item = &BiosRow> {
        self.rows.iter().filter(|row| row.status == "ready")
    }
}

#[derive(Clone, Copy)]
struct Reference {
    system: &'static str,
    name: &'static str,
    size: u64,
    sha1: &'static str,
    md5: &'static str,
}

fn catalog() -> &'static [Reference] {
    static CATALOG: std::sync::OnceLock<Vec<Reference>> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| {
        include_str!("bios-reference-v1.txt")
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| {
                let [system, name, size, sha1, md5]: [&str; 5] = line
                    .split('|')
                    .collect::<Vec<_>>()
                    .try_into()
                    .expect("bundled BIOS record fields");
                Reference {
                    system,
                    name,
                    size: size.parse().expect("bundled BIOS size"),
                    sha1,
                    md5,
                }
            })
            .collect()
    })
}

struct IdentifiedFile {
    path: String,
    references: Vec<Reference>,
    sha256: Option<[u8; 32]>,
}

pub fn scan(root: &Path) -> Outcome<BiosInventory> {
    let (files, issues) = index(root, catalog(), &|| Ok(()))?;
    Ok(BiosInventory {
        files: files
            .into_iter()
            .map(|file| BiosFile {
                path: file.path,
                systems: file
                    .references
                    .iter()
                    .map(|entry| entry.system.to_owned())
                    .collect(),
            })
            .collect(),
        issues,
    })
}

fn index(
    root: &Path,
    references: &[Reference],
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<(Vec<IdentifiedFile>, Vec<String>)> {
    let _guard = native::lock_path(root)?;
    let mut files = Vec::new();
    let mut issues = Vec::new();
    let mut pending = vec![String::new()];
    while let Some(prefix) = pending.pop() {
        check()?;
        let folder = root.join(&prefix);
        let entries = native::lock_path(&folder)
            .and_then(|guards| Ok((guards, fs::read_dir(&folder).map_err(describe)?)));
        let (_guards, entries) = match entries {
            Ok(entries) => entries,
            Err(error) if prefix.is_empty() => return Err(error),
            Err(error) => {
                issues.push(format!("{prefix}: {error}"));
                continue;
            }
        };
        for entry in entries {
            check()?;
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    issues.push(format!("{}: {error}", folder.display()));
                    continue;
                }
            };
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                issues.push(format!("Skipped a non-UTF-8 name in {}.", folder.display()));
                continue;
            };
            let path = if prefix.is_empty() {
                name.to_owned()
            } else {
                format!("{prefix}/{name}")
            };
            if relative(&path).is_err() {
                issues.push(format!("Skipped an unsafe BIOS path: {path}."));
                continue;
            }
            let result = (|| -> Outcome<()> {
                let meta = fs::symlink_metadata(entry.path()).map_err(describe)?;
                if native::is_link(&meta) {
                    return Err("Skipped a link or reparse point.".into());
                }
                if meta.is_dir() {
                    pending.push(path.clone());
                } else if meta.is_file() {
                    let mut file = native::open_regular(&entry.path())?;
                    let (references, sha256) = identify(&mut file, references, check)?;
                    files.push(IdentifiedFile {
                        path: path.clone(),
                        references,
                        sha256,
                    });
                }
                Ok(())
            })();
            if let Err(error) = result {
                check()?;
                issues.push(format!("{path}: {error}"));
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    issues.sort();
    Ok((files, issues))
}

fn identify(
    file: &mut File,
    reference: &[Reference],
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<(Vec<Reference>, Option<[u8; 32]>)> {
    let size = file.metadata().map_err(describe)?.len();
    let candidates: Vec<_> = reference
        .iter()
        .filter(|entry| entry.size == size)
        .collect();
    if candidates.is_empty() {
        return Ok((Vec::new(), None));
    }
    let needs_md5 = candidates.iter().any(|entry| entry.sha1.is_empty());
    let (mut sha1, mut md5, mut sha256) = (Sha1::new(), md5::Md5::new(), Sha256::new());
    let mut buffer = [0; 64 * 1024];
    let mut read_bytes = 0;
    loop {
        check()?;
        let bytes = file.read(&mut buffer).map_err(describe)?;
        if bytes == 0 {
            break;
        }
        read_bytes += bytes as u64;
        if read_bytes > size {
            return Err("The BIOS file changed during scanning.".into());
        }
        sha1.update(&buffer[..bytes]);
        if needs_md5 {
            md5.update(&buffer[..bytes]);
        }
        sha256.update(&buffer[..bytes]);
    }
    if read_bytes != size {
        return Err("The BIOS file changed during scanning.".into());
    }
    let sha1 = format!("{:x}", sha1.finalize());
    let md5 = format!("{:x}", md5.finalize());
    let matches: Vec<_> = candidates
        .into_iter()
        .copied()
        .filter(|entry| {
            if entry.sha1.is_empty() {
                entry.md5 == md5
            } else {
                entry.sha1 == sha1
            }
        })
        .collect();
    let fingerprint = (!matches.is_empty()).then(|| sha256.finalize().into());
    Ok((matches, fingerprint))
}

type Choice = (&'static str, &'static str); // Reference filename and exact on-card filename.

const GB: &[Choice] = &[("gb_bios.bin", "gb_bios.bin")];
const GBC: &[Choice] = &[("gbc_bios.bin", "gbc_bios.bin")];
const GBA: &[Choice] = &[("gba_bios.bin", "gba_bios.bin")];
const PCE: &[Choice] = &[("syscard3.pce", "syscard3.pce")];
const SEGA_US: &[Choice] = &[("bios_CD_U.bin", "bios_CD_U.bin")];
const SEGA_EU: &[Choice] = &[("bios_CD_E.bin", "bios_CD_E.bin")];
const SEGA_JP: &[Choice] = &[("bios_CD_J.bin", "bios_CD_J.bin")];
const ADAM_PS: &[Choice] = &[("scph1001.bin", "SCPH1001.BIN")];
const MINUI_PS: &[Choice] = &[("psxonpsp660.bin", "psxonpsp660.bin")];
const FDS: &[Choice] = &[("disksys.rom", "disksys.rom")];
const PKM: &[Choice] = &[("bios.min", "bios.min")];
const SGB: &[Choice] = &[("sgb_bios.bin", "sgb.bios")];
const ONION_PS: &[Choice] = &[
    ("psxonpsp660.bin", "PSXONPSP660.bin"),
    ("scph101.bin", "scph101.bin"),
    ("scph7001.bin", "scph7001.bin"),
    ("scph5501.bin", "scph5501.bin"),
    ("scph1001.bin", "scph1001.bin"),
];
const RETROARCH_PS: &[Choice] = &[
    ("psxonpsp660.bin", "psxonpsp660.bin"),
    ("scph5501.bin", "scph5501.bin"),
    ("scph5500.bin", "scph5500.bin"),
    ("scph5502.bin", "scph5502.bin"),
];

fn rules(firmware: Firmware, system: &str) -> &'static [&'static [Choice]] {
    if firmware == Firmware::Tortos {
        return match system {
            "gba" => &[GBA],
            "pcecd" => &[PCE],
            _ => &[],
        };
    }
    match system {
        "fds" if firmware == Firmware::Minui => &[FDS],
        "pokemini" if firmware == Firmware::Minui => &[PKM],
        "sgb" if firmware == Firmware::Minui => &[SGB],
        "gb" => &[GB],
        "gbc" => &[GBC],
        "gba" => &[GBA],
        "pcecd" => &[PCE],
        "segacd" => &[SEGA_US, SEGA_EU, SEGA_JP],
        "psx" => match firmware {
            Firmware::Onion => &[ONION_PS],
            Firmware::Adam => &[ADAM_PS],
            Firmware::Minui => &[MINUI_PS],
            _ => &[RETROARCH_PS],
        },
        _ => &[],
    }
}

fn system_bios_folder(firmware: Firmware, root: &str, system: &str) -> String {
    let subfolder = match (firmware, system) {
        (Firmware::Minui, "gb") => "GB",
        (Firmware::Minui, "gbc") => "GBC",
        (Firmware::Minui, "gba") => "GBA",
        (Firmware::Minui, "segacd") => "MD",
        (Firmware::Minui, "psx") => "PS",
        (Firmware::Minui, "pcecd") => "PCE",
        (Firmware::Minui, "fds") => "FC",
        (Firmware::Minui, "pokemini") => "PKM",
        (Firmware::Minui, "sgb") => "SGB",
        _ => return root.to_owned(),
    };
    format!("{root}/{subfolder}")
}

pub fn check_local_folder(bios: &Path, roms: &Path) -> Outcome<()> {
    let _bios = native::lock_path(bios)?;
    let _roms = native::lock_path(roms)?;
    if nested(&canonical_folded(bios)?, &canonical_folded(roms)?) {
        return Err("Choose a local BIOS folder separate from the ROM library.".into());
    }
    Ok(())
}

fn destination_folder(card: &Path, roms: &Path, options: &BiosOptions) -> Outcome<String> {
    let name = match options.firmware {
        Firmware::Onion | Firmware::Allium => "BIOS",
        Firmware::Minui | Firmware::Tortos => "Bios",
        Firmware::Adam => "bios",
        Firmware::Generic => {
            let selected = options
                .generic_folder
                .as_deref()
                .ok_or("Choose the SD card BIOS folder.")?;
            let _guards = native::lock_path(selected)?;
            let selected = fs::canonicalize(selected).map_err(describe)?;
            let card = fs::canonicalize(card).map_err(describe)?;
            let relative = selected
                .strip_prefix(&card)
                .map_err(|_| "Choose a BIOS folder on the selected SD card.")?;
            return validate_destination_folder(
                &card,
                roms,
                &relative
                    .iter()
                    .map(|part| part.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/"),
            );
        }
    };
    validate_destination_folder(card, roms, name)
}

fn validate_destination_folder(card: &Path, roms: &Path, folder: &str) -> Outcome<String> {
    let relative_folder = relative(folder)?;
    if folder.split('/').any(|part| {
        (protected(part) && !part.eq_ignore_ascii_case("bios")) || known_system(part).is_some()
    }) {
        return Err("Choose a dedicated BIOS folder outside protected card folders.".into());
    }
    let card = canonical_folded(card)?;
    let target = card.join(fold(&relative_folder.to_string_lossy()));
    let roms = canonical_folded(roms)?;
    let protected_in_root = roms == card
        && folder
            .split('/')
            .next()
            .is_some_and(|part| part.eq_ignore_ascii_case("bios"));
    if !protected_in_root && nested(&target, &roms) {
        return Err("Choose a BIOS folder separate from the ROM folder on this card.".into());
    }
    Ok(folder.to_owned())
}

pub(crate) fn exact_entry(parent: &Path, expected: &str) -> Outcome<Option<PathBuf>> {
    let mut found = None;
    for entry in fs::read_dir(parent).map_err(describe)? {
        let entry = entry.map_err(describe)?;
        let name = entry.file_name();
        if name
            .to_str()
            .is_some_and(|name| fold(name) == fold(expected))
        {
            if name != expected || found.is_some() {
                return Err(format!(
                    "A differently spelled or duplicate entry occupies {expected}."
                ));
            }
            found = Some(entry.path());
        }
    }
    Ok(found)
}

// Hold each existing directory open until the caller finishes inspecting its contents.
pub(crate) fn bios_destination(
    root: &Path,
    folder: &str,
    create: bool,
) -> Outcome<(Option<PathBuf>, Vec<File>)> {
    let mut path = root.to_owned();
    let mut guards = native::lock_path(root)?;
    relative(folder)?;
    for part in folder.split('/') {
        let next = path.join(part);
        if exact_entry(&path, part)?.is_none() {
            if !create {
                return Ok((None, guards));
            }
            match fs::create_dir(&next) {
                Ok(()) => (),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(describe(error)),
            }
            if exact_entry(&path, part)?.is_none() {
                return Err("The BIOS destination changed during directory creation.".into());
            }
        }
        guards.push(native::lock_dir(&next)?);
        path = next;
    }
    Ok((Some(path), guards))
}

pub(crate) fn open_source(root: &Path, path: &str) -> Outcome<(Vec<File>, File)> {
    let path = root.join(relative(path)?);
    let guards = native::lock_path(path.parent().ok_or("Missing BIOS source parent.")?)?;
    Ok((guards, native::open_regular(&path)?))
}

fn effective_system(firmware: Firmware, system: String, path: &str) -> String {
    if firmware == Firmware::Minui {
        match system.as_str() {
            "megadrive" if disc_extension(path) => return "segacd".into(),
            "nes" if extension(path) == "fds" => return "fds".into(),
            _ => (),
        }
    }
    let folder = path
        .split('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if matches!(
        folder.as_str(),
        "pcecd" | "pc engine cd" | "turbografx cd" | "turbografx-cd"
    ) || (system == "pce" && disc_extension(path))
    {
        return "pcecd".into();
    }
    system
}

fn disc_extension(path: &str) -> bool {
    matches!(
        extension(path).as_str(),
        "chd" | "cue" | "m3u" | "ccd" | "iso" | "img" | "toc"
    )
}

fn is_rom(system: &str, path: &str) -> bool {
    let ext = extension(path);
    match system {
        "pcecd" => disc_extension(path),
        "psx" => {
            disc_extension(path) || matches!(ext.as_str(), "bin" | "img" | "mdf" | "pbp" | "cbn")
        }
        "segacd" => disc_extension(path) || ext == "bin",
        "gb" => matches!(ext.as_str(), "gb" | "dmg" | "zip" | "7z"),
        "gbc" => matches!(ext.as_str(), "gbc" | "cgb" | "zip" | "7z"),
        "gba" => matches!(ext.as_str(), "gba" | "agb" | "zip" | "7z"),
        "pce" => matches!(ext.as_str(), "pce" | "sgx" | "zip" | "7z"),
        _ => known_system(system).is_some() && recognized(&format!("{system}/{path}")),
    }
}

pub struct BiosInputs<'a> {
    pub local_bios: &'a Path,
    pub library: &'a Path,
    pub card: &'a Path,
    pub identity: &'a str,
    pub sd_roms: &'a Path,
    pub items: &'a [ListItem],
    pub selections: &'a [CopySelection],
    pub options: &'a BiosOptions,
}

pub fn preview(inputs: &BiosInputs<'_>, check: &dyn Fn() -> Outcome<()>) -> Outcome<BiosPreview> {
    preview_with_catalog(inputs, catalog(), check)
}

fn preview_with_catalog(
    inputs: &BiosInputs<'_>,
    reference: &[Reference],
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<BiosPreview> {
    check()?;
    check_local_folder(inputs.local_bios, inputs.library)?;
    check_local_folder(inputs.local_bios, inputs.card)?;
    let folder = destination_folder(inputs.card, inputs.sd_roms, inputs.options)?;
    let firmware = inputs.options.firmware;
    let systems: BTreeSet<_> = workflow::bios_rom_paths(
        inputs.library,
        inputs.sd_roms,
        inputs.items,
        inputs.selections,
        check,
    )?
    .into_iter()
    .filter_map(|(system, path)| {
        let system = effective_system(firmware, system, &path);
        is_rom(&system, &path).then_some(system)
    })
    .collect();
    let (local, issues) = index(inputs.local_bios, reference, check)?;
    let mut rows = Vec::new();
    for system in systems {
        check()?;
        let groups = rules(firmware, &system);
        if groups.is_empty() {
            rows.push(BiosRow {
                system,
                destination: None,
                source: None,
                status: "no-mapping",
                detail: None,
                fingerprint: None,
                bytes: 0,
            });
        } else {
            let system_folder = system_bios_folder(firmware, &folder, &system);
            let destination = bios_destination(inputs.card, &system_folder, false);
            for group in groups {
                rows.extend(plan_group(
                    &system_folder,
                    &system,
                    group,
                    &local,
                    &destination,
                    reference,
                    check,
                )?);
            }
        }
    }
    let signature = format!(
        "{:?}",
        (
            inputs.local_bios,
            inputs.library,
            inputs.card,
            inputs.identity,
            inputs.sd_roms,
            inputs.options,
            inputs.items,
            inputs.selections,
            &folder,
            &rows,
        )
    );
    Ok(BiosPreview {
        id: format!("{:x}", Sha256::digest(signature)),
        folder,
        rows,
        issues,
    })
}

fn plan_group(
    folder: &str,
    system: &str,
    choices: &[Choice],
    local: &[IdentifiedFile],
    destination: &Outcome<(Option<PathBuf>, Vec<File>)>,
    reference: &[Reference],
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<Vec<BiosRow>> {
    let mut ready = None;
    let mut conflicts = Vec::new();
    let mut missing = None;
    for &(name, filename) in choices {
        check()?;
        let mut row = BiosRow {
            system: system.into(),
            destination: Some(format!("{folder}/{filename}")),
            source: None,
            status: "missing",
            detail: None,
            fingerprint: None,
            bytes: 0,
        };
        let occupancy = (|| -> Outcome<bool> {
            let Some(directory) = &destination.as_ref().map_err(Clone::clone)?.0 else {
                return Ok(false);
            };
            let Some(target) = exact_entry(directory, filename)? else {
                return Ok(false);
            };
            let mut target = native::open_regular(&target)?;
            let (matches, _) = identify(&mut target, reference, check)?;
            if matches
                .iter()
                .any(|entry| entry.system == system && entry.name == name)
            {
                return Ok(true);
            }
            Err("The existing file does not match an accepted BIOS hash.".into())
        })();
        match occupancy {
            Ok(true) => {
                row.status = "present";
                conflicts.push(row);
                return Ok(conflicts);
            }
            Ok(false) => {
                let candidate = local.iter().find_map(|file| {
                    file.references
                        .iter()
                        .find(|entry| entry.system == system && entry.name == name)
                        .map(|entry| (file, entry))
                });
                if let Some((file, entry)) = candidate {
                    row.source = Some(file.path.clone());
                    row.bytes = entry.size;
                    row.fingerprint = file.sha256;
                    row.status = "ready";
                    ready.get_or_insert(row);
                } else {
                    missing.get_or_insert(row);
                }
            }
            Err(error) => {
                check()?;
                row.detail = Some(error);
                row.status = "conflict";
                conflicts.push(row);
            }
        }
    }
    if let Some(row) = ready.or_else(|| if conflicts.is_empty() { missing } else { None }) {
        conflicts.push(row);
    }
    Ok(conflicts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_catalog_covers_every_profile_choice() {
        assert!(catalog().len() > 100);
        for entry in catalog() {
            assert!(entry.size > 0, "{}", entry.name);
            assert!(
                entry.sha1.is_empty()
                    || (entry.sha1.len() == 40
                        && entry.sha1.bytes().all(|byte| byte.is_ascii_hexdigit()))
            );
            assert!(
                entry.md5.len() == 32 && entry.md5.bytes().all(|byte| byte.is_ascii_hexdigit())
            );
        }
        for firmware in [
            Firmware::Onion,
            Firmware::Allium,
            Firmware::Minui,
            Firmware::Tortos,
            Firmware::Adam,
            Firmware::Generic,
        ] {
            for system in [
                "gb", "gbc", "gba", "pcecd", "segacd", "psx", "fds", "pokemini", "sgb",
            ] {
                for group in rules(firmware, system) {
                    for (reference, destination) in *group {
                        assert!(catalog()
                            .iter()
                            .any(|entry| entry.system == system && entry.name == *reference));
                        systems::folder_name(destination).unwrap();
                    }
                }
            }
        }
    }

    #[cfg(windows)]
    mod windows {
        use super::*;
        use crate::workflow::{copy_reviewed_bios, copy_reviewed_bios_with};
        use std::cell::Cell;

        // Ordinary text fixtures with synthetic reference hashes.
        const GBA_BYTES: &[u8] = b"fake gba BIOS";
        const PS_BYTES: &[u8] = b"fake PlayStation BIOS";
        const CD_BYTES: &[u8] = b"fake System Card";

        fn references() -> [Reference; 3] {
            fn fixture(
                system: &'static str,
                name: &'static str,
                bytes: &[u8],
                sha1: bool,
            ) -> Reference {
                let sha1 = if sha1 {
                    Box::leak(format!("{:x}", Sha1::digest(bytes)).into_boxed_str())
                } else {
                    ""
                };
                Reference {
                    system,
                    name,
                    size: bytes.len() as u64,
                    sha1,
                    md5: Box::leak(format!("{:x}", md5::Md5::digest(bytes)).into_boxed_str()),
                }
            }
            [
                fixture("gba", "gba_bios.bin", GBA_BYTES, false),
                fixture("psx", "scph1001.bin", PS_BYTES, true),
                fixture("pcecd", "syscard3.pce", CD_BYTES, true),
            ]
        }

        fn put(root: &Path, path: &str, bytes: &[u8]) {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, bytes).unwrap();
        }

        struct Fixture {
            _temp: tempfile::TempDir,
            bios: PathBuf,
            library: PathBuf,
            card: PathBuf,
            roms: PathBuf,
        }

        impl Fixture {
            fn new() -> Self {
                let parent = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .parent()
                    .unwrap()
                    .join("target/test-fixtures");
                fs::create_dir_all(&parent).unwrap();
                let temp = tempfile::tempdir_in(parent).unwrap();
                let bios = temp.path().join("Local BIOS");
                let library = temp.path().join("Library");
                let card = temp.path().join("Card");
                let roms = card.join("Roms");
                for path in [&bios, &library, &roms] {
                    fs::create_dir_all(path).unwrap();
                }
                Self {
                    _temp: temp,
                    bios,
                    library,
                    card,
                    roms,
                }
            }

            fn inputs<'a>(
                &'a self,
                items: &'a [ListItem],
                selections: &'a [CopySelection],
                options: &'a BiosOptions,
            ) -> BiosInputs<'a> {
                BiosInputs {
                    local_bios: &self.bios,
                    library: &self.library,
                    card: &self.card,
                    identity: "fixture volume",
                    sd_roms: &self.roms,
                    items,
                    selections,
                    options,
                }
            }
        }

        #[test]
        fn verifies_renamed_nested_files_by_hash_and_groups_unknowns() {
            let fixture = Fixture::new();
            put(&fixture.bios, "A/B/renamed", PS_BYTES);
            put(&fixture.bios, "Another copy.bin", PS_BYTES);
            put(&fixture.bios, "GBA/alias", GBA_BYTES);
            put(&fixture.bios, "scph1001.bin", &[0; PS_BYTES.len()]);
            let (files, issues) = index(&fixture.bios, &references(), &|| Ok(())).unwrap();
            assert!(issues.is_empty());
            assert_eq!(files.len(), 4);
            assert_eq!(files[0].path, "A/B/renamed");
            assert_eq!(files[0].references[0].system, "psx");
            assert_eq!(files[0].sha256, files[1].sha256);
            assert_eq!(files[2].references[0].system, "gba");
            assert!(files[3].references.is_empty());
        }

        #[test]
        fn compares_unlisted_card_games_and_only_the_requested_roms() {
            let fixture = Fixture::new();
            put(&fixture.roms, "TurboGrafx-16/Cartridge.pce", b"rom");
            put(&fixture.roms, "Game Boy Advance/Unlisted.zip", b"rom");
            put(&fixture.library, "PS1/Selected.chd", b"rom");
            put(&fixture.library, "PCECD/Unselected.chd", b"rom");
            put(&fixture.bios, "local/GBA firmware", GBA_BYTES);
            put(&fixture.bios, "local/PS firmware", PS_BYTES);
            put(&fixture.bios, "local/CD firmware", CD_BYTES);
            let items = ["PS1/Selected.chd", "PCECD/Unselected.chd"]
                .map(|path| ListItem::from_library(path).unwrap());
            let selections = [CopySelection {
                index: 0,
                direction: CopyDirection::ToCard,
            }];
            let options = BiosOptions {
                firmware: Firmware::Adam,
                generic_folder: None,
            };
            let inputs = fixture.inputs(&items, &selections, &options);
            let plan = preview_with_catalog(&inputs, &references(), &|| Ok(())).unwrap();
            assert_eq!(
                plan.jobs()
                    .map(|row| row.destination.as_deref().unwrap())
                    .collect::<Vec<_>>(),
                ["bios/gba_bios.bin", "bios/SCPH1001.BIN"]
            );
            assert!(!fixture.card.join("bios").exists());
            let reverse = [CopySelection {
                index: 0,
                direction: CopyDirection::ToLibrary,
            }];
            let plan = preview_with_catalog(
                &fixture.inputs(&items, &reverse, &options),
                &references(),
                &|| Ok(()),
            )
            .unwrap();
            assert_eq!(
                plan.jobs()
                    .map(|row| row.system.as_str())
                    .collect::<Vec<_>>(),
                ["gba"]
            );
            put(&fixture.roms, "TurboGrafx-16/Disc.chd", b"rom");
            let plan = preview_with_catalog(
                &fixture.inputs(&items, &[], &options),
                &references(),
                &|| Ok(()),
            )
            .unwrap();
            assert!(plan.jobs().any(|row| row.system == "pcecd"));
        }

        #[test]
        fn bios_for_selected_roms_can_be_copied_with_them_or_on_its_own() {
            let fixture = Fixture::new();
            put(&fixture.library, "PS1/Selected.chd", b"rom");
            put(&fixture.bios, "local/PS firmware", PS_BYTES);
            let items = [ListItem::from_library("PS1/Selected.chd").unwrap()];
            let selections = [CopySelection {
                index: 0,
                direction: CopyDirection::ToCard,
            }];
            let options = BiosOptions {
                firmware: Firmware::Adam,
                generic_folder: None,
            };
            let inputs = fixture.inputs(&items, &selections, &options);
            let reference = references();
            let preview = || preview_with_catalog(&inputs, &reference, &|| Ok(()));
            let plan = preview().unwrap();
            assert_eq!(plan.jobs().map(|row| row.system.as_str()).collect::<Vec<_>>(), ["psx"]);
            let control = CopyControl {
                cancelled: &|| false,
                progress: &|_| {},
                destinations: &BTreeMap::new(),
            };
            // BIOS only: the selected ROM's BIOS is added and the ROM is not copied.
            let report = copy_reviewed_bios_with(&inputs, &plan.id, || Ok(()), &control, false, preview).unwrap();
            assert_eq!((report.copied, report.bios_copied), (0, 1), "{:?}", report.issues);
            assert_eq!(fs::read(fixture.card.join("bios/SCPH1001.BIN")).unwrap(), PS_BYTES);
            assert!(!fixture.roms.join("PS1").exists() && !fixture.roms.join("PS").exists());
            // With the ROMs: the same proposal (now present) copies the ROM.
            let destinations = BTreeMap::from([("to-card:psx".to_owned(), "PS".to_owned())]);
            let control = CopyControl { destinations: &destinations, ..control };
            let plan = preview().unwrap();
            let report = copy_reviewed_bios(&inputs, &plan.id, || Ok(()), &control, preview).unwrap();
            assert_eq!((report.copied, report.bios_copied), (1, 0), "{:?}", report.issues);
        }

        #[test]
        fn minui_previews_and_copies_bios_in_system_subfolders() {
            let fixture = Fixture::new();
            for rom in [
                "Game Boy (GB)/Game.gb",
                "Game Boy Color (GBC)/Game.gbc",
                "Game Boy Advance (GBA)/Game.gba",
                "Sony PlayStation (PS)/Game.chd",
                "Sega Genesis (MD)/Game.chd",
                "TurboGrafx-16 (PCE)/Game.chd",
                "Nintendo Entertainment System (FC)/Game.fds",
                "Pokemon Mini (PKM)/Game.min",
                "Super Game Boy (SGB)/Game.gb",
            ] {
                put(&fixture.roms, rom, b"rom");
            }
            put(&fixture.bios, "Renamed GBA firmware", GBA_BYTES);
            put(&fixture.bios, "Renamed CD firmware", CD_BYTES);
            put(&fixture.bios, "Alternate PlayStation BIOS", PS_BYTES);
            let options = BiosOptions {
                firmware: Firmware::Minui,
                generic_folder: None,
            };
            let inputs = fixture.inputs(&[], &[], &options);
            let reference = references();
            let preview = || preview_with_catalog(&inputs, &reference, &|| Ok(()));
            let approved = preview().unwrap();
            assert_eq!(approved.folder, "Bios");
            assert_eq!(
                approved
                    .rows
                    .iter()
                    .filter_map(|row| row.destination.as_deref())
                    .collect::<BTreeSet<_>>(),
                BTreeSet::from([
                    "Bios/FC/disksys.rom",
                    "Bios/GB/gb_bios.bin",
                    "Bios/GBA/gba_bios.bin",
                    "Bios/GBC/gbc_bios.bin",
                    "Bios/MD/bios_CD_E.bin",
                    "Bios/MD/bios_CD_J.bin",
                    "Bios/MD/bios_CD_U.bin",
                    "Bios/PCE/syscard3.pce",
                    "Bios/PKM/bios.min",
                    "Bios/PS/psxonpsp660.bin",
                    "Bios/SGB/sgb.bios",
                ]),
            );
            assert!(!fixture.card.join("Bios").exists());
            let control = CopyControl {
                cancelled: &|| false,
                progress: &|_| {},
                destinations: &BTreeMap::new(),
            };
            let report =
                copy_reviewed_bios(&inputs, &approved.id, || Ok(()), &control, preview).unwrap();
            assert_eq!(report.bios_copied, 2, "{:?}", report.issues);
            assert_eq!(
                fs::read(fixture.card.join("Bios/GBA/gba_bios.bin")).unwrap(),
                GBA_BYTES
            );
            assert_eq!(
                fs::read(fixture.card.join("Bios/PCE/syscard3.pce")).unwrap(),
                CD_BYTES
            );
            assert_eq!(
                preview()
                    .unwrap()
                    .rows
                    .iter()
                    .filter(|row| row.status == "present")
                    .count(),
                2
            );
        }

        #[test]
        fn generic_destination_stays_outside_roms_and_protected_folders() {
            let fixture = Fixture::new();
            let valid = fixture.card.join("RetroArch/System");
            let protected = fixture.card.join("Saves");
            for path in [&valid, &protected] {
                fs::create_dir_all(path).unwrap();
            }
            let resolve = |path| {
                destination_folder(
                    &fixture.card,
                    &fixture.roms,
                    &BiosOptions {
                        firmware: Firmware::Generic,
                        generic_folder: Some(path),
                    },
                )
            };
            assert_eq!(resolve(valid).unwrap(), "RetroArch/System");
            for invalid in [
                protected,
                fixture.card.clone(),
                fixture.roms.clone(),
                fixture.bios.clone(),
            ] {
                assert!(resolve(invalid).is_err());
            }
        }

        #[test]
        fn scan_and_preview_do_not_follow_junctions() {
            let fixture = Fixture::new();
            put(&fixture.library, "external/verified.bin", GBA_BYTES);
            put(&fixture.roms, "GBA/Game.gba", b"rom");
            put(&fixture.bios, "source", GBA_BYTES);
            let library_target = fixture.library.join("external");
            for link in [fixture.bios.join("redirect"), fixture.card.join("BIOS")] {
                let output = std::process::Command::new("cmd.exe")
                    .args(["/D", "/C", "mklink", "/J"])
                    .arg(link.to_str().unwrap().replace('/', "\\"))
                    .arg(library_target.to_str().unwrap().replace('/', "\\"))
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
            }
            let reference = references();
            let (files, issues) = index(&fixture.bios, &reference, &|| Ok(())).unwrap();
            assert_eq!(files.len(), 1);
            assert!(issues.iter().any(|issue| issue.contains("reparse point")));

            let options = BiosOptions {
                firmware: Firmware::Onion,
                generic_folder: None,
            };
            let inputs = fixture.inputs(&[], &[], &options);
            let preview = || preview_with_catalog(&inputs, &reference, &|| Ok(()));
            let plan = preview().unwrap();
            assert_eq!(plan.rows[0].status, "conflict");
            let control = CopyControl {
                cancelled: &|| false,
                progress: &|_| {},
                destinations: &BTreeMap::new(),
            };
            let report =
                copy_reviewed_bios(&inputs, &plan.id, || Ok(()), &control, preview).unwrap();
            assert_eq!(report.bios_copied, 0);
            assert!(!library_target.join("gba_bios.bin").exists());
            assert_eq!(
                fs::read(library_target.join("verified.bin")).unwrap(),
                GBA_BYTES
            );
        }

        #[test]
        fn adds_only_approved_bios_and_rejects_stale_or_occupied_paths() {
            let fixture = Fixture::new();
            put(&fixture.roms, "PS/Unlisted.chd", b"rom");
            put(&fixture.bios, "nested/renamed.bios", PS_BYTES);
            put(&fixture.card, "Saves/Keep.sav", b"existing save");
            let options = BiosOptions {
                firmware: Firmware::Adam,
                generic_folder: None,
            };
            let inputs = fixture.inputs(&[], &[], &options);
            let reference = references();
            let preview = || preview_with_catalog(&inputs, &reference, &|| Ok(()));
            let approved = preview().unwrap();
            let control = CopyControl {
                cancelled: &|| false,
                progress: &|_| {},
                destinations: &BTreeMap::new(),
            };
            let target = fixture.card.join("bios/SCPH1001.BIN");
            let copy = |id| copy_reviewed_bios(&inputs, id, || Ok(()), &control, preview);

            put(&fixture.card, "bios/scph1001.bin", b"keep");
            let conflict = preview().unwrap();
            assert_eq!(conflict.rows[0].status, "conflict");
            assert!(copy(&approved.id)
                .err()
                .unwrap()
                .contains("proposal changed"));
            assert_eq!(fs::read(&target).unwrap(), b"keep");
            fs::remove_file(&target).unwrap();

            put(&fixture.bios, "nested/renamed.bios", &[0; PS_BYTES.len()]);
            assert!(copy(&approved.id).is_err());
            put(&fixture.bios, "nested/renamed.bios", PS_BYTES);
            assert!(copy_with_bios(
                &BiosInputs {
                    identity: "replacement",
                    ..inputs
                },
                &approved.id,
                || Err("The selected SD card changed.".into()),
                &control
            )
            .is_err());
            assert!(!target.exists());

            let report = copy(&approved.id).unwrap();
            assert_eq!(
                (report.copied, report.bios_copied),
                (0, 1),
                "{:?}",
                report.issues
            );
            assert_eq!(fs::read(&target).unwrap(), PS_BYTES);
            let present = preview().unwrap();
            assert_eq!(present.rows[0].status, "present");
            assert_eq!(copy(&present.id).unwrap().bios_copied, 0);
            assert_eq!(
                fs::read(fixture.bios.join("nested/renamed.bios")).unwrap(),
                PS_BYTES
            );
            assert_eq!(
                fs::read(fixture.card.join("Saves/Keep.sav")).unwrap(),
                b"existing save"
            );
        }

        #[test]
        fn cancellation_and_disconnect_clean_staging_and_keep_completed_bios() {
            let fixture = Fixture::new();
            put(&fixture.roms, "GBA/Game.gba", b"rom");
            put(&fixture.roms, "PS/Game.chd", b"rom");
            put(&fixture.bios, "GBA source", GBA_BYTES);
            put(&fixture.bios, "PS source", PS_BYTES);
            let options = BiosOptions {
                firmware: Firmware::Adam,
                generic_folder: None,
            };
            let inputs = fixture.inputs(&[], &[], &options);
            let reference = references();
            let preview = || preview_with_catalog(&inputs, &reference, &|| Ok(()));
            let approved = preview().unwrap();
            let cancelling = Cell::new(false);
            let control = CopyControl {
                cancelled: &|| cancelling.get(),
                progress: &|update| cancelling.set(update.checked == 1),
                destinations: &BTreeMap::new(),
            };
            let report =
                copy_reviewed_bios(&inputs, &approved.id, || Ok(()), &control, preview).unwrap();
            assert!(report.cancelled);
            assert_eq!(report.bios_copied, 1);
            let folder = fixture.card.join("bios");
            let retry = preview().unwrap();
            let disconnect = || {
                if fs::read_dir(&folder).unwrap().any(|entry| {
                    entry
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .ends_with(".romcurator-part")
                }) {
                    return Err("Simulated disconnect before publishing.".into());
                }
                Ok(())
            };
            let control = CopyControl {
                cancelled: &|| false,
                progress: &|_| {},
                destinations: &BTreeMap::new(),
            };
            let report =
                copy_reviewed_bios(&inputs, &retry.id, disconnect, &control, preview).unwrap();
            assert_eq!(report.bios_copied, 0);
            assert_eq!(report.issues.len(), 1);
            assert!(report.issues[0].contains("disconnect"));
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
            assert_eq!(fs::read(folder.join("gba_bios.bin")).unwrap(), GBA_BYTES);
            assert!(!folder.join("SCPH1001.BIN").exists());
        }
    }
}
