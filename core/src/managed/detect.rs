//! Decide which system a discovered launch entry belongs to from the file itself,
//! falling back to folder names only when the content cannot tell.
//!
//! Order: the extension limits the possible systems; a unique extension decides.
//! Otherwise a recognisable file header, then a strong-hash match in the bundled
//! reference data, then the nearest folder whose name maps to a possible system.
use super::*;

const SNIFF_BYTES: u64 = 64 * 1024;

pub(super) enum Detected {
    /// System and how it was decided, shown in the review.
    System(String, &'static str),
    /// Inside a folder the owner chose to ignore.
    Ignored,
    /// Not a ROM: a text file with a ROM extension, or a file whose folder belongs
    /// to a system that doesn't use this file type. Reported as excluded, with why.
    Excluded(String),
    /// No basis; the folder to offer for a mapping.
    Unknown(String),
}

fn read_head(path: &Path) -> Outcome<Vec<u8>> {
    let mut bytes = Vec::new();
    native::open_regular(path)?
        .take(SNIFF_BYTES)
        .read_to_end(&mut bytes)
        .map_err(describe)?;
    Ok(bytes)
}

fn at(bytes: &[u8], offset: usize, expected: &[u8]) -> bool {
    bytes.get(offset..offset + expected.len()) == Some(expected)
}

/// Cartridge headers with reliable markers.
pub(super) fn sniff_cartridge(b: &[u8]) -> Option<&'static str> {
    if at(b, 0, b"NES\x1a") {
        return Some("nes");
    }
    if at(b, 0, b"FDS\x1a") {
        return Some("fds");
    }
    if [[0x80, 0x37, 0x12, 0x40], [0x37, 0x80, 0x40, 0x12], [0x40, 0x12, 0x37, 0x80]]
        .iter()
        .any(|magic| at(b, 0, magic))
    {
        return Some("n64");
    }
    const LOGO: [u8; 4] = [0x24, 0xFF, 0xAE, 0x51];
    if at(b, 0x04, &LOGO) && b.get(0xB2) == Some(&0x96) {
        return Some("gba");
    }
    if at(b, 0xC0, &LOGO) && b.len() > 0x15F {
        return Some("nds");
    }
    if at(b, 0x104, &[0xCE, 0xED, 0x66, 0x66]) {
        return Some(if matches!(b.get(0x143), Some(0x80 | 0xC0)) { "gbc" } else { "gb" });
    }
    if at(b, 0, b"LYNX") {
        return Some("lynx");
    }
    if at(b, 1, b"ATARI7800") {
        return Some("atari7800");
    }
    if at(b, 0x100, b"SEGA") {
        let id = b.get(0x100..0x110).unwrap_or_default();
        return Some(if id.windows(3).any(|w| w == b"32X") { "sega32x" } else { "megadrive" });
    }
    for offset in [0x7FF0, 0x3FF0, 0x1FF0] {
        if at(b, offset, b"TMR SEGA") {
            return match b.get(offset + 0xF).map(|r| r >> 4) {
                Some(5..=7) => Some("gg"),
                Some(3 | 4) => Some("sms"),
                _ => None,
            };
        }
    }
    if at(b, 0, b"COPYRIGHT BY SNK CORPORATION") || at(b, 0, b" LICENSED BY SNK CORPORATION") {
        return Some(if b.get(0x23) == Some(&0x10) { "ngpc" } else { "ngp" });
    }
    None
}

/// Disc system identifiers in the first data sectors (raw 2352-byte or ISO images).
pub(super) fn sniff_disc(b: &[u8]) -> Option<&'static str> {
    let has = |needle: &[u8]| b.windows(needle.len()).any(|w| w == needle);
    if has(b"SEGA SEGASATURN") {
        Some("saturn")
    } else if has(b"SEGADISCSYSTEM") || has(b"SEGA MEGA CD") {
        Some("segacd")
    } else if has(b"SEGA SEGAKATANA") {
        Some("dreamcast")
    } else if has(b"PSP GAME") {
        Some("psp")
    } else if has(b"PLAYSTATION") {
        Some("psx")
    } else if has(b"PC Engine CD-ROM SYSTEM") {
        Some("pcecd")
    } else {
        None
    }
}

/// "A", "A and B", "A, B and C", or "A, B, C and 4 others".
fn listing(labels: &[&str]) -> String {
    const SHOWN: usize = 3;
    match labels {
        [] => String::new(),
        [only] => (*only).to_owned(),
        _ if labels.len() > SHOWN + 1 => {
            format!("{} and {} others", labels[..SHOWN].join(", "), labels.len() - SHOWN)
        }
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Why a file in a folder named for `system` was excluded although other systems use its type.
fn wrong_folder(system: &str, ext: &str, candidates: &[String]) -> String {
    let users: Vec<&str> = candidates.iter().map(|id| systems::system_label(id)).collect();
    format!(
        "{} (from the folder name) doesn't use .{ext} files; .{ext} is used by {}",
        systems::system_label(system),
        listing(&users)
    )
}

/// Images, text and metadata that sit beside ROM sets without being part of one.
pub(super) fn incidental(path: &str) -> bool {
    matches!(
        extension(path).as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "txt" | "nfo" | "xml" | "ini" | "db" | "pdf" | "htm" | "html"
    )
}

/// For a file below a folder mapped to a system whose games are only archives (arcade,
/// Neo Geo), and not itself such an archive: the unpacked set it belongs to, which is
/// the folder directly below the system folder ("mame/galaga/"), or a loose file with a
/// known ROM extension directly in the system folder. Returns that path and the system.
/// The nearest mapped folder decides, as it does for detection's folder hint.
pub(super) fn unpacked_set(root_name: &str, path: &str, mappings: &FolderMappings) -> Option<(String, String)> {
    let dirs = parent_dirs(path);
    if dirs.iter().chain([&root_name]).any(|d| systems::folder_ignored(d, mappings)) {
        return None;
    }
    let (depth, system) = dirs
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, d)| systems::mapped_system(d, mappings).map(|s| (Some(i), s)))
        .or_else(|| systems::mapped_system(root_name, mappings).map(|s| (None, s)))?;
    let ext = extension(path);
    if !systems::archive_only(&system) || systems::system_recognizes_extension(&system, &ext) {
        return None;
    }
    let set = depth.map_or(0, |i| i + 1);
    if set < dirs.len() {
        Some((format!("{}/", dirs[..=set].join("/")), system))
    } else {
        systems::known_extension(&ext).then(|| (path.to_owned(), system))
    }
}

fn parent_dirs(path: &str) -> Vec<&str> {
    let mut dirs: Vec<&str> = path.split('/').collect();
    dirs.pop();
    dirs
}

impl Library {
    /// `entry` paths are relative to `root`; `root_name` is the source folder's name.
    pub(super) fn detect(&self, root: &Path, root_name: &str, entry: &Entry, check: Check) -> Outcome<Detected> {
        let mappings = active_mappings();
        let mut ancestors: Vec<&str> = parent_dirs(&entry.path);
        ancestors.reverse();
        ancestors.push(root_name);
        if ancestors.iter().any(|a| systems::folder_ignored(a, &mappings)) {
            return Ok(Detected::Ignored);
        }
        let hint = ancestors.iter().find_map(|a| systems::mapped_system(a, &mappings));
        let launch = Path::new(&entry.path);
        let mut candidates = systems::systems_for_extension(&extension(&entry.path));
        // Super Game Boy is a folder convention, not a file type.
        if candidates.len() > 1 && hint.as_deref() != Some("sgb") {
            candidates.retain(|s| s != "sgb");
        }
        // ".md" is also Markdown; Mega Drive images are binary.
        if extension(&entry.path) == "md" {
            let head = read_head(&root.join(rom_path(&entry.path)?))?;
            if !head.contains(&0) && std::str::from_utf8(&head).is_ok() {
                return Ok(Detected::Excluded("a text file, not a Mega Drive ROM".into()));
            }
        }
        if let [only] = candidates.as_slice() {
            return Ok(Detected::System(only.clone(), "file type"));
        }
        let unknown = || {
            Detected::Unknown(parent_dirs(&entry.path).last().copied().unwrap_or(root_name).to_owned())
        };
        if candidates.is_empty() {
            return Ok(unknown());
        }
        let descriptor = matches!(extension(&entry.path).as_str(), "cue" | "m3u");
        let sniffed = if descriptor {
            let mut found = None;
            for file in entry.files.iter().filter(|f| !matches!(extension(f).as_str(), "cue" | "m3u")) {
                check()?;
                if let Some(s) = sniff_disc(&read_head(&root.join(rom_path(file)?))?) {
                    found = Some(s);
                    break;
                }
            }
            found
        } else {
            let head = read_head(&root.join(rom_path(&entry.path)?))?;
            sniff_cartridge(&head).or_else(|| sniff_disc(&head))
        };
        if let Some(system) = sniffed.filter(|s| candidates.iter().any(|c| c == s)) {
            return Ok(Detected::System(system.to_owned(), "file header"));
        }
        if let (Some(reference), [_]) = (&self.reference, entry.files.as_slice()) {
            let raw: Vec<&String> = candidates
                .iter()
                .filter(|s| fingerprint::lookup_format(s, launch) == Some("rom"))
                .collect();
            if !raw.is_empty() {
                let hashes = self.hash(&root.join(rom_path(&entry.path)?), false, check)?;
                let mut hits = Vec::new();
                for system in raw {
                    if reference.lookup(system, &hashes)?.iter().any(|(_, strong)| *strong) {
                        hits.push(system.clone());
                    }
                }
                if let [only] = hits.as_slice() {
                    return Ok(Detected::System(only.clone(), "reference match"));
                }
            }
        }
        match hint {
            Some(system) if candidates.contains(&system) => Ok(Detected::System(system, "folder name")),
            // A loose track or chip file inside another system's folder.
            Some(system) => Ok(Detected::Excluded(wrong_folder(&system, &extension(&entry.path), &candidates))),
            None => Ok(unknown()),
        }
    }
}

/// Where an entry lands in the library. Returns the source folder the managed paths
/// are relative to and each file's path below `Roms/<system>/`, in entry order.
/// Inside a folder named for the system the existing sub-layout is kept; a loose
/// single file goes straight into the system folder; a loose multi-file set keeps
/// its own folder so descriptor references stay valid.
pub(super) fn placement(root: &Path, root_name: &str, entry: &Entry, system: &str) -> Outcome<(PathBuf, Vec<String>)> {
    let mappings = active_mappings();
    let dirs = parent_dirs(&entry.path);
    let strip = |prefix: &str| -> Outcome<Vec<String>> {
        entry
            .files
            .iter()
            .map(|f| {
                if prefix.is_empty() {
                    Ok(f.clone())
                } else {
                    f.strip_prefix(&format!("{prefix}/"))
                        .map(str::to_owned)
                        .ok_or_else(|| format!("{f} is outside the game folder {prefix}."))
                }
            })
            .collect()
    };
    let base = |prefix: &str| -> Outcome<PathBuf> {
        Ok(if prefix.is_empty() { root.to_owned() } else { root.join(rom_path(prefix)?) })
    };
    for i in (0..dirs.len()).rev() {
        if systems::mapped_system(dirs[i], &mappings).as_deref() == Some(system) {
            let prefix = dirs[..=i].join("/");
            return Ok((base(&prefix)?, strip(&prefix)?));
        }
    }
    if systems::mapped_system(root_name, &mappings).as_deref() == Some(system) {
        return Ok((root.to_owned(), strip("")?));
    }
    let prefix = if entry.files.len() == 1 {
        dirs.join("/")
    } else {
        dirs.get(..dirs.len().saturating_sub(1)).unwrap_or_default().join("/")
    };
    Ok((base(&prefix)?, strip(&prefix)?))
}
