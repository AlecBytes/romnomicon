use super::*;

pub const MAX_ARTWORK_BYTES: u64 = 4 * 1024 * 1024;
const DIRECTORIES: [&str; 2] = ["Imgs", ".previews"];
const FORMATS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ArtworkKind {
    #[default]
    BoxArt,
    Screenshot,
    TitleScreen,
    Box3d,
    Cartridge,
    Logo,
}

impl ArtworkKind {
    pub const ALL: [Self; 6] = [
        Self::BoxArt,
        Self::Screenshot,
        Self::TitleScreen,
        Self::Box3d,
        Self::Cartridge,
        Self::Logo,
    ];

    pub(crate) fn directory(self, base: PathBuf) -> PathBuf {
        match self {
            Self::BoxArt => base,
            Self::Screenshot => base.join("Named_Snaps"),
            Self::TitleScreen => base.join("Named_Titles"),
            Self::Box3d => base.join("Box3D"),
            Self::Cartridge => base.join("Cartridges"),
            Self::Logo => base.join("Logos"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ArtworkSource {
    system_folder: PathBuf,
    stem: String,
}

impl ArtworkSource {
    pub fn key(&self) -> (PathBuf, String) {
        (self.system_folder.clone(), fold(&self.stem))
    }

    fn directory(&self, base: &str, kind: ArtworkKind) -> PathBuf {
        kind.directory(self.system_folder.join(base))
    }

    pub fn is_on_drive(&self, root: &Path) -> bool {
        let mut root_parts = root.components();
        let mut folder_parts = self.system_folder.components();
        root_parts.all(|part| {
            folder_parts
                .next()
                .is_some_and(|folder| part.as_os_str().eq_ignore_ascii_case(folder.as_os_str()))
        })
    }

    pub fn from_scanned(base: &Path, relative_path: &str) -> Option<Self> {
        let (system, path) = relative_path.split_once('/')?;
        systems::folder_name(system).ok()?;
        Self::in_system_folder(&base.join(system), path)
    }

    pub fn in_system_folder(folder: &Path, rom: &str) -> Option<Self> {
        let path = rom_path(rom).ok()?;
        let stem = path.file_stem()?.to_str()?.to_owned();
        Some(Self {
            system_folder: folder.to_owned(),
            stem,
        })
    }
}

/// Index each artwork folder once per library view. Recheck from disk before every write.
#[derive(Default)]
pub struct ArtworkInventory {
    folders: BTreeMap<PathBuf, BTreeSet<String>>,
}

impl ArtworkInventory {
    pub fn kinds(&mut self, source: &ArtworkSource) -> Vec<ArtworkKind> {
        let stem = fold(&source.stem);
        ArtworkKind::ALL
            .into_iter()
            .filter(|&kind| {
                DIRECTORIES.into_iter().any(|base| {
                    self.folders
                        .entry(source.directory(base, kind))
                        .or_insert_with_key(|folder| {
                            let Ok(_guard) = native::lock_path(folder) else {
                                return BTreeSet::new();
                            };
                            fs::read_dir(folder)
                                .into_iter()
                                .flatten()
                                .filter_map(Result::ok)
                                .filter_map(|entry| {
                                    let path = entry.path();
                                    let format = path.extension()?.to_str()?.to_ascii_lowercase();
                                    let stem = path.file_stem()?.to_str()?;
                                    let meta = fs::symlink_metadata(&path).ok()?;
                                    (FORMATS.contains(&format.as_str())
                                        && meta.is_file()
                                        && !native::is_link(&meta))
                                    .then(|| fold(stem))
                                })
                                .collect()
                        })
                        .contains(&stem)
                })
            })
            .collect()
    }
}

#[cfg(windows)]
pub enum ArtworkPublication {
    Downloaded,
    Skipped,
    Cancelled,
}

#[cfg(windows)]
pub struct ScrapedArtwork(pub(crate) Vec<u8>);

#[cfg(windows)]
impl ScrapedArtwork {
    pub fn from_png(bytes: Vec<u8>) -> Outcome<Self> {
        validate_scraped_png(&bytes)?;
        Ok(Self(bytes))
    }
}

#[cfg(windows)]
fn artwork_directories(source: &ArtworkSource, kind: ArtworkKind) -> Outcome<Vec<(PathBuf, File)>> {
    let mut directories = Vec::new();
    for base in DIRECTORIES {
        let parent = source.system_folder.join(base);
        if let Some(parent_guard) = existing_artwork_dir(&parent)? {
            let folder = source.directory(base, kind);
            if folder == parent {
                directories.push((folder, parent_guard));
            } else if let Some(guard) = existing_artwork_dir(&folder)? {
                directories.push((folder, guard));
            }
        }
    }
    Ok(directories)
}

#[cfg(windows)]
fn existing_artwork_dir(path: &Path) -> Outcome<Option<File>> {
    match fs::symlink_metadata(path) {
        Ok(_) => native::lock_dir(path).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(describe(error)),
    }
}

#[cfg(windows)]
fn artwork_entries(source: &ArtworkSource, kind: ArtworkKind) -> Outcome<Vec<(PathBuf, bool)>> {
    let mut entries = Vec::new();
    for (folder, _guard) in artwork_directories(source, kind)? {
        for extension in FORMATS {
            let name = relative(&format!("{}.{extension}", source.stem))?;
            let path = folder.join(name);
            match fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_file() && !native::is_link(&meta) => {
                    entries.push((path, extension == "png"));
                }
                Ok(_) => return Err(format!("Artwork path is unsafe: {}.", path.display())),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(describe(error)),
            }
        }
    }
    Ok(entries)
}

#[cfg(windows)]
pub fn artwork_exists(source: &ArtworkSource, kind: ArtworkKind) -> Outcome<bool> {
    let _guard = native::lock_path(&source.system_folder)?;
    Ok(!artwork_entries(source, kind)?.is_empty())
}

#[cfg(windows)]
pub(crate) fn create_artwork_dir(path: &Path) -> Outcome<File> {
    match fs::create_dir(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(describe(error)),
    }
    native::lock_dir(path)
}

#[cfg(windows)]
pub fn publish_scraped_artwork(
    source: &ArtworkSource,
    kind: ArtworkKind,
    artwork: &ScrapedArtwork,
    replace: bool,
    cancelled: impl Fn() -> bool,
) -> Outcome<ArtworkPublication> {
    use io::Write;

    let bytes = &artwork.0;
    let name = relative(&format!("{}.png", source.stem))?;
    let _system = native::lock_path(&source.system_folder)?;
    let entries = artwork_entries(source, kind)?;
    if !replace && !entries.is_empty() {
        return Ok(ArtworkPublication::Skipped);
    }
    if cancelled() {
        return Ok(ArtworkPublication::Cancelled);
    }

    let established = artwork_directories(source, kind)?;
    let folder = if let Some((path, _)) = entries.first() {
        path.parent()
            .ok_or("Artwork folder is unavailable.")?
            .to_path_buf()
    } else if let Some((path, _)) = established.first() {
        path.clone()
    } else {
        let imgs = source.system_folder.join(DIRECTORIES[0]);
        let base = if existing_artwork_dir(&imgs)?.is_some() {
            DIRECTORIES[0]
        } else {
            DIRECTORIES[1]
        };
        source.directory(base, kind)
    };
    let parent = if kind == ArtworkKind::BoxArt {
        &source.system_folder
    } else {
        folder.parent().ok_or("Artwork folder is unavailable.")?
    };
    if cancelled() {
        return Ok(ArtworkPublication::Cancelled);
    }
    let _parent = create_artwork_dir(parent)?;
    let _folder = create_artwork_dir(&folder)?;
    let destination = folder.join(name);
    let partial = folder.join(format!(".rom-curator-{}.partial", uuid::Uuid::new_v4()));
    let mut staged = native::stage(&partial)?;
    let result = (|| {
        staged.write_all(bytes).map_err(describe)?;
        staged.sync_all().map_err(describe)?;
        let mut verified = Vec::with_capacity(bytes.len());
        use io::{Seek, SeekFrom};
        staged.seek(SeekFrom::Start(0)).map_err(describe)?;
        staged.read_to_end(&mut verified).map_err(describe)?;
        if bytes != &verified {
            return Err("Staged artwork verification failed.".into());
        }
        if cancelled() {
            return Ok(ArtworkPublication::Cancelled);
        }
        let current = artwork_entries(source, kind)?;
        if !replace && !current.is_empty() {
            return Ok(ArtworkPublication::Skipped);
        }
        if replace
            && current
                .iter()
                .any(|(path, png)| *png && path == &destination)
        {
            let existing = native::open_replaceable(&destination)?;
            native::publish_replacement_holding(&staged, &destination, Some(existing))?;
        } else if let Err(error) = native::publish(&staged, &destination) {
            if !replace && artwork_exists(source, kind)? {
                return Ok(ArtworkPublication::Skipped);
            }
            return Err(error);
        }
        Ok(ArtworkPublication::Downloaded)
    })();
    if !matches!(result, Ok(ArtworkPublication::Downloaded)) {
        let deleted = native::delete_open_file(&staged);
        drop(staged);
        if let Err(error) = deleted {
            return Err(format!(
                "Could not remove staged artwork {}: {error}",
                partial.display()
            ));
        }
    }
    result
}

#[cfg(windows)]
fn validate_scraped_png(bytes: &[u8]) -> Outcome<()> {
    if bytes.len() as u64 > MAX_ARTWORK_BYTES {
        return Err("Artwork exceeds the 4 MiB limit.".into());
    }
    let mut decoder = png::Decoder::new_with_limits(
        io::Cursor::new(bytes),
        png::Limits {
            bytes: 16 * 1024 * 1024,
        },
    );
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let mut image = decoder
        .read_info()
        .map_err(|_| "The provider returned an invalid PNG image.")?;
    let (width, height) = image.info().size();
    if width > 4096 || height > 4096 || u64::from(width) * u64::from(height) > 4_194_304 {
        return Err("Artwork exceeds the supported image dimensions.".into());
    }
    if image.info().animation_control.is_some() {
        return Err("Animated PNG artwork is unsupported.".into());
    }
    let size = image
        .output_buffer_size()
        .ok_or("Artwork dimensions are invalid.")?;
    image
        .next_frame(&mut vec![0; size])
        .and_then(|_| image.finish())
        .map_err(|_| "The provider returned an incomplete or invalid PNG image.".into())
}

pub fn read_artwork(source: &ArtworkSource) -> Option<Vec<u8>> {
    read_artwork_from(std::slice::from_ref(source), 0).map(|(_, bytes)| bytes)
}

// The cursor identifies the next folder/format candidate after a browser decode failure.
pub fn read_artwork_from(sources: &[ArtworkSource], cursor: usize) -> Option<(usize, Vec<u8>)> {
    let stride = DIRECTORIES.len() * FORMATS.len();
    for (index, source) in sources.iter().enumerate().skip(cursor / stride) {
        let base = index * stride;
        if let Some((next, bytes)) = read_source(source, cursor.saturating_sub(base)) {
            return Some((base + next, bytes));
        }
    }
    None
}

fn read_source(source: &ArtworkSource, cursor: usize) -> Option<(usize, Vec<u8>)> {
    let _system = native::lock_path(&source.system_folder).ok()?;
    for (dir_index, directory) in DIRECTORIES
        .into_iter()
        .enumerate()
        .skip(cursor / FORMATS.len())
    {
        let folder = source.system_folder.join(directory);
        let Ok(_artwork_folder) = native::lock_dir(&folder) else {
            continue;
        };
        let base = dir_index * FORMATS.len();
        for (format_index, extension) in FORMATS
            .into_iter()
            .enumerate()
            .skip(cursor.saturating_sub(base))
        {
            let name = format!("{}.{extension}", source.stem);
            if relative(&name).is_err() {
                continue;
            }
            if let Some(bytes) = read_image(&folder.join(name), extension) {
                return Some((base + format_index + 1, bytes));
            }
        }
    }
    None
}

fn read_image(path: &Path, extension: &str) -> Option<Vec<u8>> {
    let file = native::open_regular(path).ok()?;
    if file.metadata().ok()?.len() > MAX_ARTWORK_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_ARTWORK_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_ARTWORK_BYTES {
        return None;
    }
    let correct_type = match extension {
        "png" => {
            bytes.len() >= 45
                && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                && bytes.get(12..16) == Some(b"IHDR")
        }
        "jpg" | "jpeg" => bytes.starts_with(b"\xff\xd8\xff") && bytes.ends_with(b"\xff\xd9"),
        "webp" => {
            bytes.len() >= 20 && bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")
        }
        _ => false,
    };
    correct_type.then_some(bytes)
}

#[cfg(all(test, windows))]
mod scraper_tests {
    use super::*;
    use std::cell::Cell;

    fn png(color: u8) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut writer = png::Encoder::new(&mut bytes, 1, 1).write_header().unwrap();
            writer.write_image_data(&[color]).unwrap();
        }
        bytes
    }

    #[test]
    fn publishes_validated_artwork_with_the_existing_primary_conventions() {
        let (_temp, library, _) = tests::windows::fixture();
        let imgs = library.join("Imgs");
        fs::create_dir(&imgs).unwrap();
        let source = ArtworkSource::in_system_folder(&library, "disc/Game (USA).cue").unwrap();
        let original = png(100);
        let art = ScrapedArtwork::from_png(original.clone()).unwrap();
        assert!(matches!(
            publish_scraped_artwork(&source, ArtworkKind::BoxArt, &art, false, || false).unwrap(),
            ArtworkPublication::Downloaded
        ));
        assert_eq!(read_artwork(&source), Some(original.clone()));
        assert_eq!(fs::read(imgs.join("Game (USA).png")).unwrap(), original);
        assert!(matches!(
            publish_scraped_artwork(&source, ArtworkKind::Screenshot, &art, false, || false)
                .unwrap(),
            ArtworkPublication::Downloaded
        ));
        assert!(imgs.join("Named_Snaps/Game (USA).png").exists());
        assert_eq!(
            ArtworkInventory::default().kinds(&source),
            [ArtworkKind::BoxArt, ArtworkKind::Screenshot]
        );
        let updated = png(150);
        let artwork = ScrapedArtwork::from_png(updated.clone()).unwrap();
        assert!(matches!(
            publish_scraped_artwork(&source, ArtworkKind::BoxArt, &artwork, true, || false)
                .unwrap(),
            ArtworkPublication::Downloaded
        ));
        assert_eq!(read_artwork(&source), Some(updated));
    }

    #[test]
    fn preserves_artwork_that_appears_before_publication_and_cleans_staging() {
        let (_temp, library, _) = tests::windows::fixture();
        let source = ArtworkSource::in_system_folder(&library, "Game.gb").unwrap();
        let artwork = ScrapedArtwork::from_png(png(200)).unwrap();
        let existing = png(50);
        let dest = library.join(".previews/Game.png");
        let checkpoints = Cell::new(0);
        let publish =
            publish_scraped_artwork(&source, ArtworkKind::BoxArt, &artwork, false, || {
                checkpoints.set(checkpoints.get() + 1);
                if checkpoints.get() == 3 {
                    fs::write(&dest, &existing).unwrap();
                }
                false
            });
        assert!(matches!(publish.unwrap(), ArtworkPublication::Skipped));
        assert_eq!(fs::read(&dest).unwrap(), existing);
        assert_eq!(fs::read_dir(dest.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn cancelled_publication_cleans_staging_and_leaves_rom_bytes_intact() {
        let (_temp, library, _) = tests::windows::fixture();
        let source = ArtworkSource::in_system_folder(&library, "Game.gb").unwrap();
        let rom = library.join("Game.gb");
        fs::write(&rom, b"synthetic ROM").unwrap();
        let artwork = ScrapedArtwork::from_png(png(200)).unwrap();
        let checkpoints = Cell::new(0);
        assert!(matches!(
            publish_scraped_artwork(&source, ArtworkKind::BoxArt, &artwork, false, || {
                checkpoints.set(checkpoints.get() + 1);
                checkpoints.get() == 3
            })
            .unwrap(),
            ArtworkPublication::Cancelled
        ));
        assert_eq!(fs::read_dir(library.join(".previews")).unwrap().count(), 0);
        assert_eq!(fs::read(rom).unwrap(), b"synthetic ROM");
    }

    #[test]
    fn rejects_invalid_and_oversized_pngs_and_preserves_other_primary_formats() {
        assert!(ScrapedArtwork::from_png(b"<html>not an image</html>".to_vec()).is_err());
        let mut broken = png(25);
        broken.truncate(broken.len() - 10);
        assert!(ScrapedArtwork::from_png(broken).is_err());
        assert!(ScrapedArtwork::from_png(vec![0; MAX_ARTWORK_BYTES as usize + 1]).is_err());
        let (_temp, library, _) = tests::windows::fixture();
        let source = ArtworkSource::in_system_folder(&library, "Game.gb").unwrap();
        let previews = library.join(".previews");
        fs::create_dir(&previews).unwrap();
        let jpeg = previews.join("Game.jpg");
        fs::write(&jpeg, b"previous artwork").unwrap();
        let art = ScrapedArtwork::from_png(png(70)).unwrap();
        assert!(matches!(
            publish_scraped_artwork(&source, ArtworkKind::BoxArt, &art, false, || false).unwrap(),
            ArtworkPublication::Skipped
        ));
        assert!(!previews.join("Game.png").exists());
        assert_eq!(fs::read(&jpeg).unwrap(), b"previous artwork");
    }
}
