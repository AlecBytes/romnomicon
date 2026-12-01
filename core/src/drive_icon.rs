//! Read-only lookup of the volume icon that Windows Explorer shows from a
//! card's root `autorun.inf` (`[autorun]` section, `icon=` key). Display only:
//! never used for identity or safety checks.
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};

const MAX_AUTORUN: u64 = 64 * 1024;
const MAX_ICON: u64 = 1024 * 1024;

/// Returns the card's autorun icon as a `data:` URL, or `None` when there is no
/// usable `.ico` or `.png` icon. Linked files and paths outside the volume root
/// are ignored, and the icon bytes must match their declared format.
pub fn autorun_icon(root: &Path) -> Option<String> {
    let text = read_bounded(root, "autorun.inf", MAX_AUTORUN)?;
    let value = icon_value(&String::from_utf8_lossy(&text))?;
    let relative = icon_path(&value)?;
    let bytes = read_bounded(root, &relative, MAX_ICON)?;
    let mime = if relative.to_ascii_lowercase().ends_with(".png") {
        bytes.starts_with(b"\x89PNG\r\n\x1a\n").then_some("image/png")
    } else {
        bytes.starts_with(&[0, 0, 1, 0]).then_some("image/x-icon")
    }?;
    Some(format!("data:{mime};base64,{}", base64(&bytes)))
}

/// First `icon=` value in the `[autorun]` section (case-insensitive).
fn icon_value(text: &str) -> Option<String> {
    let mut in_autorun = false;
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.starts_with(';') || line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            in_autorun = line.eq_ignore_ascii_case("[autorun]");
            continue;
        }
        if !in_autorun {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("icon") {
            return Some(value.trim().to_owned());
        }
    }
    None
}

/// Normalizes an `icon=` value to a safe volume-relative `/` path to an `.ico`
/// or `.png` file. A trailing `,index` is accepted for `.ico` files only.
fn icon_path(value: &str) -> Option<String> {
    let value = value.trim().trim_matches('"');
    let path = match value.rsplit_once(',') {
        Some((path, index)) if index.trim().parse::<i32>().is_ok() => path.trim().trim_matches('"'),
        _ => value,
    };
    let path = path.replace('\\', "/");
    let path = path.trim_start_matches("./").trim_start_matches('/');
    let lower = path.to_ascii_lowercase();
    if !(lower.ends_with(".ico") || lower.ends_with(".png")) || path.contains(':') {
        return None;
    }
    crate::relative(path).ok().map(|_| path.to_owned())
}

/// Reads a regular file below `root`, refusing links in every path component.
fn read_bounded(root: &Path, relative: &str, limit: u64) -> Option<Vec<u8>> {
    let mut path = root.to_path_buf();
    for part in relative.split('/') {
        path.push(part);
        let meta = fs::symlink_metadata(&path).ok()?;
        if crate::native::is_link(&meta) {
            return None;
        }
    }
    let meta = fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(&path).ok()?.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = u32::from(chunk[0]) << 16
            | u32::from(*chunk.get(1).unwrap_or(&0)) << 8
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICO: &[u8] = &[0, 0, 1, 0, 1, 0, 16, 16];

    #[test]
    fn encodes_base64_with_padding() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn parses_the_autorun_icon_key() {
        let text = "\u{feff}[Other]\nicon=wrong.ico\n; comment\n[AutoRun]\nlabel=Card\nICON = \".\\sdcard.ico\",0\n";
        assert_eq!(icon_value(text).as_deref(), Some("\".\\sdcard.ico\",0"));
        assert_eq!(icon_path("\".\\sdcard.ico\",0").as_deref(), Some("sdcard.ico"));
        assert_eq!(icon_path("./icons/card.png").as_deref(), Some("icons/card.png"));
        for unsafe_value in ["../x.ico", "C:\\x.ico", "game.exe,0", "x.ico/../../y.ico", ""] {
            assert!(icon_path(unsafe_value).is_none(), "{unsafe_value}");
        }
    }

    #[test]
    fn reads_only_valid_icons_from_the_volume() {
        let dir = tempfile::tempdir().unwrap();
        assert!(autorun_icon(dir.path()).is_none());
        fs::write(dir.path().join("autorun.inf"), "[autorun]\nicon=./sdcard.ico\n").unwrap();
        assert!(autorun_icon(dir.path()).is_none());
        fs::write(dir.path().join("sdcard.ico"), b"not an icon").unwrap();
        assert!(autorun_icon(dir.path()).is_none());
        fs::write(dir.path().join("sdcard.ico"), ICO).unwrap();
        assert_eq!(autorun_icon(dir.path()).unwrap(), format!("data:image/x-icon;base64,{}", base64(ICO)));
    }
}
