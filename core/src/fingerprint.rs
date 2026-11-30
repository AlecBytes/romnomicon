use crate::native::{describe, Outcome};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::Sha256;
use std::{fs::File, io::Read};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RawHashes {
    pub size: u64,
    pub crc: String,
    pub md5: String,
    pub sha1: String,
    pub sha256: String,
}

pub fn read(file: &mut File, check: &impl Fn() -> Outcome<()>) -> Outcome<RawHashes> {
    let before = file.metadata().map_err(describe)?;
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
    if size != before.len()
        || size != after.len()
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

pub fn lookup_format(system: &str, path: &std::path::Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let raw: &[&str] = match system {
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

use std::io::{self, Write};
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
