//! MinUI collection files: one absolute card path per line, such as
//! `/Roms/01) Game Boy (GB)/Tetris (World).gb`.
use super::display_key;

/// Text as MinUI reads it: UTF-8 without a byte order mark, LF line endings,
/// no blank lines, ending with a newline. A BOM would become part of the first
/// path, and a CR part of every path.
pub(crate) fn normalize(bytes: &[u8]) -> Result<String, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "A collection file is not UTF-8 text.".to_owned())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = String::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r').trim();
        if !line.is_empty() {
            out.push_str(line);
            out.push('\n');
        }
    }
    Ok(out)
}

/// Rewrites each `/Roms/<folder>/...` line to the card folder with the same
/// display name, so a collection written for one folder layout works on another.
/// Lines for folders the card does not have are kept unchanged.
pub(crate) fn rewrite(text: &str, card_folder: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let rewritten = line
            .strip_prefix("/Roms/")
            .and_then(|rest| rest.split_once('/'))
            .and_then(|(folder, tail)| {
                card_folder(&display_key(folder)).map(|target| format!("/Roms/{target}/{tail}"))
            });
        out.push_str(rewritten.as_deref().unwrap_or(line));
        out.push('\n');
    }
    out
}

/// A loose key for pairing collection images with collections whose names
/// differ only by case or spacing (`FinalFantasies.txt.png` and
/// `Final Fantasies.txt`).
pub(crate) fn loose_key(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_bom_crlf_and_blank_lines() {
        let text = normalize(b"\xEF\xBB\xBF/Roms/A (GB)/x.gb\r\n\r\n/Roms/B (FC)/y.nes").unwrap();
        assert_eq!(text, "/Roms/A (GB)/x.gb\n/Roms/B (FC)/y.nes\n");
        assert!(normalize(&[0xff, 0xfe]).is_err());
    }

    #[test]
    fn rewrites_folders_by_display_name() {
        let text = "/Roms/01) Game Boy (MGBA)/Tetris.gb\n/Roms/07) SNES (SUPA)/Mario.sfc\n/Roms/PORTS/x.sh\n";
        let rewritten = rewrite(text, |key| match key {
            "game boy" => Some("01) Game Boy (GB)".into()),
            "snes" => Some("07) SNES (SFC)".into()),
            _ => None,
        });
        assert_eq!(
            rewritten,
            "/Roms/01) Game Boy (GB)/Tetris.gb\n/Roms/07) SNES (SFC)/Mario.sfc\n/Roms/PORTS/x.sh\n"
        );
    }

    #[test]
    fn pairs_names_loosely() {
        assert_eq!(loose_key("FinalFantasies.txt"), loose_key("Final Fantasies.txt"));
        assert_eq!(loose_key("zeldas.txt"), loose_key("Zeldas.txt"));
    }
}
