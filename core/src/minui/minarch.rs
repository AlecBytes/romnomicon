//! Button bindings in minarch's per-emulator `minarch.cfg`
//! (`.userdata/<platform>/<TAG>-<core>/minarch.cfg`), whose lines read
//! `bind Hold FF = X`. minarch writes the whole file when the owner saves
//! settings on the device; the defaults in a pak's `default.cfg` use
//! `NONE:X` (current:default), so a value is read up to its first `:`.
use super::Bind;

/// The result of setting `binds` in a config file.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Merge {
    pub text: String,
    /// Other bindings that used one of the buttons and were set to `NONE`.
    pub cleared: Vec<String>,
}

/// Sets each bind in `existing` (or a new file when `None`), keeping every
/// other line. Another binding on one of the same buttons is set to `NONE` so
/// one button does not trigger two actions. Line endings follow the file.
pub(crate) fn merge(existing: Option<&str>, binds: &[Bind]) -> Merge {
    let existing = existing.unwrap_or("");
    let newline = if existing.contains("\r\n") { "\r\n" } else { "\n" };
    let mut pending: Vec<&Bind> = binds.iter().collect();
    let mut cleared = Vec::new();
    let mut lines = Vec::new();
    for line in existing.lines() {
        let line = line.trim_end_matches('\r');
        let Some((name, value)) = parse(line) else {
            lines.push(line.to_owned());
            continue;
        };
        if let Some(index) = pending.iter().position(|bind| bind.name == name) {
            let bind = pending.remove(index);
            lines.push(format!("bind {} = {}", bind.name, bind.button));
            continue;
        }
        let button = value.split(':').next().unwrap_or("").trim();
        if binds.iter().any(|bind| bind.button.eq_ignore_ascii_case(button)) {
            cleared.push(format!("{name} (was {button})"));
            lines.push(format!("bind {name} = NONE"));
        } else {
            lines.push(line.to_owned());
        }
    }
    for bind in pending {
        lines.push(format!("bind {} = {}", bind.name, bind.button));
    }
    let mut text = lines.join(newline);
    text.push_str(newline);
    Merge { text, cleared }
}

fn parse(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("bind ")?;
    let (name, value) = rest.split_once('=')?;
    Some((name.trim(), value.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binds() -> Vec<Bind> {
        vec![
            Bind { name: "Hold FF".into(), button: "Y".into() },
            Bind { name: "Toggle FF".into(), button: "X".into() },
        ]
    }

    #[test]
    fn creates_a_file_with_only_the_binds() {
        let merge = merge(None, &binds());
        assert_eq!(merge.text, "bind Hold FF = Y\nbind Toggle FF = X\n");
        assert!(merge.cleared.is_empty());
    }

    #[test]
    fn updates_binds_and_clears_conflicts() {
        let existing = "minarch_max_ff_speed = 4x\nbind A Button = A\nbind Save State = Y\nbind Toggle FF = R2\nbind Hold FF = X\n";
        let merge = merge(Some(existing), &binds());
        assert_eq!(
            merge.text,
            "minarch_max_ff_speed = 4x\nbind A Button = A\nbind Save State = NONE\nbind Toggle FF = X\nbind Hold FF = Y\n"
        );
        assert_eq!(merge.cleared, ["Save State (was Y)"]);
    }

    #[test]
    fn keeps_crlf_and_is_stable() {
        let first = merge(Some("a = 1\r\nbind Hold FF = Y\r\nbind Toggle FF = X\r\n"), &binds());
        assert_eq!(first.text, "a = 1\r\nbind Hold FF = Y\r\nbind Toggle FF = X\r\n");
        assert_eq!(merge(Some(&first.text), &binds()).text, first.text);
    }
}
