//! File helpers shared by desktop commands.

use rom_curator_core::native::{describe, Outcome};
use std::{fs, io::Write, path::Path};
use uuid::Uuid;

/// Writes `bytes` to a uniquely named temporary file beside `path`, syncs it and
/// renames it over `path`. The temporary file is removed when any step fails.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Outcome<()> {
    let name = path.file_name().ok_or("Missing file name.")?.to_string_lossy();
    let temp = path.with_file_name(format!("{name}.{}.tmp", Uuid::new_v4()));
    let result = (|| {
        let mut file = fs::File::create_new(&temp).map_err(describe)?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(describe)?;
        drop(file);
        fs::rename(&temp, path).map_err(describe)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// [`write_atomic`] for a pretty-printed JSON document.
pub(crate) fn write_json_atomic(path: &Path, value: &impl serde::Serialize) -> Outcome<()> {
    write_atomic(path, &serde_json::to_vec_pretty(value).map_err(describe)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_the_file_and_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, b"old").unwrap();
        write_atomic(&path, b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_failed_write_removes_its_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        // Renaming over a directory fails after the temporary file was written.
        let path = dir.path().join("taken");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("inside"), b"x").unwrap();
        assert!(write_atomic(&path, b"new").is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
