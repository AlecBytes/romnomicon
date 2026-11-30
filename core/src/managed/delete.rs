//! Permanent deletion of an entire managed library after a confirmed preview.
//! Only the library's own `Roms` and `.romnomicon` trees are removed; anything
//! else in the library folder is kept. Source folders are never involved.
use super::*;

#[derive(Clone, Debug, Serialize)]
pub struct DeletePreview {
    pub root: PathBuf,
    /// Files under `Roms` (managed ROMs and their dependencies).
    pub rom_files: usize,
    /// Files under `.romnomicon` (index, backups, artwork, staging).
    pub metadata_files: usize,
    pub bytes: u64,
    /// Top-level items in the library folder that are not part of the library; kept.
    pub kept: Vec<String>,
    /// Binds a confirmation to exactly this inventory.
    pub token: String,
}

struct Inventory {
    preview: DeletePreview,
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
}

fn check_identity(binding: &Binding) -> Outcome<()> {
    if read_manifest(&binding.root)?.id != binding.id {
        return Err("This folder no longer holds the active library.".into());
    }
    if volume(&binding.root)? != binding.volume {
        return Err("The library drive changed.".into());
    }
    Ok(())
}

fn inventory(binding: &Binding) -> Outcome<Inventory> {
    let root = &binding.root;
    native::lock_path(root)?;
    check_identity(binding)?;
    let mut kept = Vec::new();
    for entry in fs::read_dir(root).map_err(describe)? {
        let name = entry.map_err(describe)?.file_name();
        let name = name.to_string_lossy();
        if name != "Roms" && name != ".romnomicon" {
            kept.push(name.into_owned());
        }
    }
    kept.sort();
    let (mut files, mut dirs, mut bytes) = (Vec::new(), Vec::new(), 0u64);
    let mut counts = [0usize; 2];
    let mut hasher = Sha256::new();
    hasher.update(binding.id.as_bytes());
    for (slot, top) in ["Roms", ".romnomicon"].into_iter().enumerate() {
        let mut pending = vec![root.join(top)];
        while let Some(dir) = pending.pop() {
            let meta = fs::symlink_metadata(&dir).map_err(describe)?;
            if native::is_link(&meta) || !meta.is_dir() {
                return Err(format!("{} is a link or not a folder. Delete the library manually.", dir.display()));
            }
            dirs.push(dir.clone());
            let mut entries = fs::read_dir(&dir)
                .map_err(describe)?
                .map(|e| e.map(|e| e.path()).map_err(describe))
                .collect::<Outcome<Vec<_>>>()?;
            entries.sort();
            for path in entries {
                let meta = fs::symlink_metadata(&path).map_err(describe)?;
                if native::is_link(&meta) {
                    return Err(format!("{} is a link or junction. Delete the library manually.", path.display()));
                }
                if meta.is_dir() {
                    pending.push(path);
                } else {
                    let rel = path.strip_prefix(root).map_err(describe)?.to_string_lossy().into_owned();
                    hasher.update(rel.as_bytes());
                    hasher.update(meta.len().to_le_bytes());
                    bytes = bytes.saturating_add(meta.len());
                    counts[slot] += 1;
                    files.push(path);
                }
            }
        }
    }
    Ok(Inventory {
        preview: DeletePreview {
            root: root.clone(),
            rom_files: counts[0],
            metadata_files: counts[1],
            bytes,
            kept,
            token: format!("{:x}", hasher.finalize()),
        },
        files,
        dirs,
    })
}

impl Library {
    /// List what deleting the library would remove. Writes nothing.
    pub fn delete_preview(binding: &Binding) -> Outcome<DeletePreview> {
        Ok(inventory(binding)?.preview)
    }

    /// Permanently delete the library whose preview produced `token`. Refuses if
    /// the library, drive or file inventory changed since the preview. ROM files go
    /// first and the manifest last, so an interrupted delete can be previewed and
    /// confirmed again.
    pub fn delete(binding: &Binding, token: &str, check: Check) -> Outcome<DeletePreview> {
        let writer = Self::writer_at(&binding.root)?;
        let found = inventory(binding)?;
        if found.preview.token != token {
            return Err("The library changed since the preview. Review the deletion again.".into());
        }
        let meta = metadata_dir(&binding.root);
        let last = [meta.join("writer.lock"), meta.join("library.json")];
        let remove = |path: &Path| -> Outcome<()> {
            let m = fs::symlink_metadata(path).map_err(describe)?;
            if native::is_link(&m) || !m.is_file() {
                return Err(format!("{} changed during deletion.", path.display()));
            }
            if m.permissions().readonly() {
                let mut p = m.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                p.set_readonly(false);
                fs::set_permissions(path, p).map_err(describe)?;
            }
            fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))
        };
        for (i, path) in found.files.iter().filter(|p| !last.contains(p)).enumerate() {
            check()?;
            if i % 64 == 0 {
                check_identity(binding)?;
            }
            remove(path)?;
        }
        drop(writer);
        for path in &last {
            if path.try_exists().map_err(describe)? {
                remove(path)?;
            }
        }
        for dir in found.dirs.iter().rev() {
            fs::remove_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        if found.preview.kept.is_empty() {
            fs::remove_dir(&binding.root).map_err(|e| format!("{}: {e}", binding.root.display()))?;
        }
        Ok(found.preview)
    }
}
