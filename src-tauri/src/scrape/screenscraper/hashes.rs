use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, LazyLock, Mutex},
    time::SystemTime,
};

use md5::{Digest, Md5};
use serde_json::Value;
use sha1::Sha1;

use super::{fail, number, ProviderResult, Rom, CACHE_LIMIT};
use crate::scrape::check_cancelled;

static FILE_HASHES: LazyLock<Mutex<HashMap<PathBuf, CachedHashes>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

struct CachedHashes {
    info: FileInfo,
    fingerprints: Fingerprints,
}

#[derive(Eq, PartialEq)]
struct FileInfo {
    size: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
    #[cfg(windows)]
    change_time: Option<i64>,
}

#[derive(Clone, Eq, Hash, PartialEq)]
pub(super) struct Fingerprints {
    pub(super) size: u64,
    pub(super) crc: String,
    pub(super) md5: String,
    pub(super) sha1: String,
}

impl Fingerprints {
    pub(super) fn matches(&self, dump: &Value) -> bool {
        if number(&dump["romsize"]).is_some_and(|size| size != self.size) {
            return false;
        }
        let sha1 = hash_field(dump, "romsha1");
        let md5 = hash_field(dump, "rommd5");
        let crc = hash_field(dump, "romcrc");
        (sha1.is_some() || md5.is_some())
            && sha1.is_none_or(|hex| hex.eq_ignore_ascii_case(&self.sha1))
            && md5.is_none_or(|hex| hex.eq_ignore_ascii_case(&self.md5))
            && crc.is_none_or(|hex| hex.eq_ignore_ascii_case(&self.crc))
    }
}

fn hash_field<'a>(dump: &'a Value, field: &str) -> Option<&'a str> {
    dump[field]
        .as_str()
        .map(str::trim)
        .filter(|hex| !hex.is_empty())
}

pub(super) fn lookup_format(rom: &Rom) -> Option<&'static str> {
    let ext = rom.path.extension()?.to_str()?.to_ascii_lowercase();
    let raw: &[&str] = match rom.system.as_str() {
        "megadrive" => &["md", "gen", "smd", "bin"],
        "sms" => &["sms", "bin"],
        "nes" => &["nes", "unf", "unif"],
        "snes" => &["sfc", "smc", "fig"],
        "gb" => &["gb"],
        "gbc" => &["gbc"],
        "gba" => &["gba"],
        "virtualboy" => &["vb", "vboy"],
        "gg" => &["gg"],
        "n64" => &["z64", "n64", "v64"],
        "nds" => &["nds"],
        "sega32x" => &["32x", "bin"],
        "atari2600" => &["a26", "bin"],
        "lynx" => &["lnx"],
        "atari5200" => &["a52", "bin"],
        "atari7800" => &["a78", "bin"],
        "pce" => &["pce", "sgx"],
        "psx" | "psp" | "saturn" | "segacd" if ext == "iso" => return Some("iso"),
        _ => return None,
    };
    raw.contains(&ext.as_str()).then_some("rom")
}

pub(super) fn hashes(path: &Path, cancelled: &AtomicBool) -> ProviderResult<Fingerprints> {
    check_cancelled(cancelled)?;
    let read_error = || fail("The ROM could not be read for ScreenScraper hashing.");
    let mut file = open_rom(path).map_err(|_| read_error())?;
    let state = file_info(&file).map_err(|_| read_error())?;
    if let Some(cached) = FILE_HASHES.lock().ok().and_then(|cache| {
        cache
            .get(path)
            .filter(|entry| entry.info == state)
            .map(|entry| entry.fingerprints.clone())
    }) {
        return Ok(cached);
    }

    let mut crc = crc32fast::Hasher::new();
    let mut md5 = Md5::new();
    let mut sha1 = Sha1::new();
    let mut buffer = vec![0u8; 128 * 1024];
    let mut size = 0u64;
    loop {
        check_cancelled(cancelled)?;
        let count = file.read(&mut buffer).map_err(|_| read_error())?;
        if count == 0 {
            break;
        }
        size += count as u64;
        crc.update(&buffer[..count]);
        md5.update(&buffer[..count]);
        sha1.update(&buffer[..count]);
    }
    if size != state.size || file_info(&file).map_err(|_| read_error())? != state {
        return Err(fail(
            "The ROM changed during ScreenScraper hashing. Try again.",
        ));
    }
    if size == 0 {
        return Err(fail("The ROM is empty."));
    }
    let fingerprints = Fingerprints {
        size,
        crc: format!("{:08x}", crc.finalize()),
        md5: format!("{:x}", md5.finalize()),
        sha1: format!("{:x}", sha1.finalize()),
    };
    if let Ok(mut cache) = FILE_HASHES.lock() {
        if cache.len() >= CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(
            path.to_owned(),
            CachedHashes {
                info: state,
                fingerprints: fingerprints.clone(),
            },
        );
    }
    Ok(fingerprints)
}

fn open_rom(path: &Path) -> std::io::Result<File> {
    #[cfg(windows)]
    {
        rom_curator_core::native::open_regular(path).map_err(std::io::Error::other)
    }
    #[cfg(not(windows))]
    {
        if !std::fs::symlink_metadata(path)?.is_file() {
            return Err(std::io::Error::other("Expected an ordinary ROM file."));
        }
        File::open(path)
    }
}

fn file_info(file: &File) -> std::io::Result<FileInfo> {
    let metadata = file.metadata()?;
    Ok(FileInfo {
        size: metadata.len(),
        modified: metadata.modified()?,
        created: metadata.created().ok(),
        #[cfg(windows)]
        change_time: change_time(file),
    })
}

#[cfg(windows)]
fn change_time(file: &File) -> Option<i64> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FileBasicInfo, GetFileInformationByHandleEx, FILE_BASIC_INFO,
    };

    // NTFS tracks changes separately from the last-write time, which a copy tool can preserve.
    let mut info = FILE_BASIC_INFO::default();
    let found = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileBasicInfo,
            (&mut info as *mut FILE_BASIC_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    };
    (found != 0 && info.ChangeTime != 0).then_some(info.ChangeTime)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::*;
    use crate::scrape::ProviderError;

    #[test]
    fn hashes_full_raw_bytes_and_invalidates_a_changed_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("renamed.gb");
        std::fs::write(&path, b"abc").unwrap();
        let cancelled = AtomicBool::new(false);
        let initial = hashes(&path, &cancelled).unwrap();
        assert_eq!(initial.size, 3);
        assert_eq!(initial.crc, "352441c2");
        assert_eq!(initial.md5, "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(initial.sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
        std::fs::write(&path, b"abcd").unwrap();
        let changed = hashes(&path, &cancelled).unwrap();
        assert_eq!(changed.size, 4);
        assert_ne!(initial.sha1, changed.sha1);
        cancelled.store(true, Ordering::Relaxed);
        assert!(matches!(
            hashes(&path, &cancelled),
            Err(ProviderError::Cancelled)
        ));
    }

    #[test]
    fn program_never_hashes_container_bytes_as_a_rom() {
        for (system, file, expected) in [
            ("gb", "Game.gb", Some("rom")),
            ("gb", "Game.zip", None),
            ("arcade", "game.7z", None),
            ("psx", "Game.chd", None),
            ("psx", "Game.cue", None),
            ("psx", "Game.m3u", None),
            ("psx", "Game.iso", Some("iso")),
            ("psx", "Game.pbp", None),
        ] {
            let rom = Rom {
                system: system.into(),
                stem: "Game".into(),
                path: file.into(),
            };
            assert_eq!(lookup_format(&rom), expected, "{file}");
        }
    }
}
