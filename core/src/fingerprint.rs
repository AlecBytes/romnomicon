use crate::native::{describe, Outcome};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::Sha256;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RawHashes {
    pub size: u64,
    pub crc: String,
    pub md5: String,
    pub sha1: String,
    pub sha256: String,
}

pub fn read(file: &mut File, check: &impl Fn() -> Outcome<()>) -> Outcome<RawHashes> {
    read_from(file, 0, check)
}

/// Length of the iNES / NES 2.0 header that No-Intro's headerless NES sets omit.
pub const INES_HEADER: u64 = 16;

/// Hashes of an NES ROM's content after its iNES header, or `None` when the file
/// does not start with the `NES\x1a` magic or holds nothing after the header.
/// The file itself is only read.
pub fn ines_body(file: &mut File, check: &impl Fn() -> Outcome<()>) -> Outcome<Option<RawHashes>> {
    let mut magic = [0u8; 4];
    file.seek(SeekFrom::Start(0)).map_err(describe)?;
    if file.read_exact(&mut magic).is_err()
        || &magic != b"NES\x1a"
        || file.metadata().map_err(describe)?.len() <= INES_HEADER
    {
        return Ok(None);
    }
    read_from(file, INES_HEADER, check).map(Some)
}

fn read_from(file: &mut File, skip: u64, check: &impl Fn() -> Outcome<()>) -> Outcome<RawHashes> {
    let before = file.metadata().map_err(describe)?;
    file.seek(SeekFrom::Start(skip)).map_err(describe)?;
    let (mut crc, mut md5, mut sha1, mut sha256) = (
        crc32fast::Hasher::new(),
        Md5::new(),
        Sha1::new(),
        Sha256::new(),
    );
    let mut buf = vec![0; 128 * 1024];
    let mut size = 0;
    loop {
        check()?;
        let count = file.read(&mut buf).map_err(describe)?;
        if count == 0 {
            break;
        }
        let chunk = &buf[..count];
        crc.update(chunk);
        md5.update(chunk);
        sha1.update(chunk);
        sha256.update(chunk);
        size += count as u64;
    }
    let after = file.metadata().map_err(describe)?;
    if size + skip != before.len()
        || size + skip != after.len()
        || before.modified().map_err(describe)? != after.modified().map_err(describe)?
    {
        return Err("File changed while hashing.".into());
    }
    Ok(RawHashes {
        size,
        crc: format!("{:08x}", crc.finalize()),
        md5: format!("{:x}", md5.finalize()),
        sha1: format!("{:x}", sha1.finalize()),
        sha256: format!("{:x}", sha256.finalize()),
    })
}

/// File extensions that hold raw cartridge bytes identifiable by a reference DAT.
pub fn raw_extensions(system: &str) -> &'static [&'static str] {
    match system {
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
        _ => &[],
    }
}

/// Systems identified per disc against Redump-style DATs (raw `.bin` tracks).
pub fn disc_system(system: &str) -> bool {
    matches!(system, "psx" | "segacd")
}

/// `"rom"` for raw cartridge files, `"disc"` for cue/bin sets, CHDs and their
/// M3U playlists on disc systems, `"iso"` for standalone ISOs (not identified).
pub fn lookup_format(system: &str, path: &std::path::Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if disc_system(system) && matches!(ext.as_str(), "cue" | "chd" | "m3u") {
        return Some("disc");
    }
    if matches!(system, "psx" | "psp" | "saturn" | "segacd") && ext == "iso" {
        return Some("iso");
    }
    raw_extensions(system).contains(&ext.as_str()).then_some("rom")
}

pub(crate) fn transfer(
    from: &mut File,
    to: &mut impl Write,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<()> {
    let mut buffer = vec![0; 256 * 1024];
    loop {
        check()?;
        match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(bytes) => {
                check()?;
                to.write_all(&buffer[..bytes]).map_err(describe)?;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => (),
            Err(error) => return Err(describe(error)),
        }
    }
}

/// The SHA-256 and length of a whole file, read from its start; `check` can
/// stop the read between chunks.
pub(crate) fn sha256_file(
    file: &mut File,
    check: &dyn Fn() -> Outcome<()>,
) -> Outcome<(sha2::digest::Output<Sha256>, u64)> {
    struct Counting {
        hash: Sha256,
        bytes: u64,
    }
    impl Write for Counting {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.hash.update(data);
            self.bytes += data.len() as u64;
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    file.seek(SeekFrom::Start(0)).map_err(describe)?;
    let mut counting = Counting { hash: Sha256::new(), bytes: 0 };
    transfer(file, &mut counting, check)?;
    Ok((counting.hash.finalize(), counting.bytes))
}
