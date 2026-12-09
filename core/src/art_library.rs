use super::*;
use crate::artwork::create_artwork_dir;
use image::{ImageFormat, ImageReader, Limits};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Write};

#[derive(Clone)]
pub struct ArtLibrary {
    directory: PathBuf,
    slots: Option<BTreeMap<String,String>>,
}

impl ArtLibrary {
    pub fn new(app_data: &Path, library: &Path) -> Outcome<Self> {
        let key = library_key(library)?;
        let app_key = library_key(app_data)?;
        let directory = Path::new(&app_key).join("ARTWORK");
        if directory.starts_with(Path::new(&key)) || Path::new(&key).starts_with(&directory) {
            return Err("Choose a ROM library outside ROMnomicon's artwork store.".into());
        }
        Ok(Self {
            slots: None,
            directory: app_data
                .join("artwork")
                .join(format!("{:x}", Sha256::digest(key))),
        })
    }

    pub fn managed(root:&Path, slots:BTreeMap<String,String>)->Self {
        Self { directory:root.join(".romnomicon").join("artwork"), slots:Some(slots) }
    }

    pub fn source(&self, relative_rom: &str, kind: ArtworkKind) -> Option<ArtworkSource> {
        rom_path(relative_rom).ok()?;
        let relative = relative_rom;
        let key = match &self.slots { Some(slots)=>uuid::Uuid::parse_str(slots.get(relative)?).ok()?.to_string(), None=>format!("{:x}", Sha256::digest(fold(relative))) };
        let name = format!("{kind:?}.png");
        ArtworkSource::in_system_folder(&self.directory.join(key), &name)
    }

    pub fn has(&self, relative_rom: &str, kind: ArtworkKind) -> bool {
        self.source(relative_rom, kind).is_some_and(|source| {
            source.key().0.is_dir()
                && artwork::artwork_exists(&source, ArtworkKind::BoxArt).unwrap_or(false)
        })
    }

    /// Stored kinds for one ROM, read with one directory listing per artwork folder.
    /// Agrees with `has` for every kind; writes still recheck each file through `has`.
    pub fn kinds(&self, relative_rom: &str) -> Vec<ArtworkKind> {
        let Some(slot) = self
            .source(relative_rom, ArtworkKind::BoxArt)
            .map(|source| source.key().0)
        else {
            return Vec::new();
        };
        if !fs::symlink_metadata(&slot).is_ok_and(|meta| meta.is_dir() && !native::is_link(&meta)) {
            return Vec::new();
        }
        let Ok(_slot) = native::lock_path(&slot) else {
            return Vec::new();
        };
        // `has` treats an unreadable folder or an unsafe matching entry as "not stored".
        let mut found = BTreeSet::new();
        let mut unsafe_kinds = BTreeSet::new();
        for base in ["Imgs", ".previews"] {
            let folder = slot.join(base);
            match fs::symlink_metadata(&folder) {
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => return Vec::new(),
            }
            let Ok(_folder) = native::lock_dir(&folder) else {
                return Vec::new();
            };
            let Ok(entries) = fs::read_dir(&folder) else {
                return Vec::new();
            };
            for entry in entries.filter_map(Result::ok) {
                let path = entry.path();
                let (Some(stem), Some(extension)) = (
                    path.file_stem().and_then(|s| s.to_str()),
                    path.extension().and_then(|s| s.to_str()),
                ) else {
                    continue;
                };
                if !["png", "jpg", "jpeg", "webp"].contains(&extension.to_ascii_lowercase().as_str()) {
                    continue;
                }
                let stem = fold(stem);
                let Some(kind) = ArtworkKind::ALL.into_iter().find(|kind| fold(&format!("{kind:?}")) == stem) else {
                    continue;
                };
                if fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file() && !native::is_link(&meta)) {
                    found.insert(kind as usize);
                } else {
                    unsafe_kinds.insert(kind as usize);
                }
            }
        }
        ArtworkKind::ALL
            .into_iter()
            .filter(|&kind| found.contains(&(kind as usize)) && !unsafe_kinds.contains(&(kind as usize)))
            .collect()
    }

    pub fn save(
        &self,
        relative_rom: &str,
        kind: ArtworkKind,
        image: &ScrapedArtwork,
        replace: bool,
        cancelled: impl Fn() -> bool,
    ) -> Outcome<ArtworkPublication> {
        let source = self
            .source(relative_rom, kind)
            .ok_or("Invalid artwork identity.")?;
        let root = self.directory.parent().ok_or("Missing artwork root.")?;
        let app_data = root.parent().ok_or("Missing application data folder.")?;
        if cancelled() {
            return Ok(ArtworkPublication::Cancelled);
        }
        let _app = native::lock_path(app_data)?;
        let _root = create_artwork_dir(root)?;
        let _library = create_artwork_dir(&self.directory)?;
        let _slot = create_artwork_dir(source.key().0.as_path())?;
        publish_scraped_artwork(&source, ArtworkKind::BoxArt, image, replace, cancelled)
    }

    pub fn png(&self, relative_rom: &str, kind: ArtworkKind) -> Option<Vec<u8>> {
        read_artwork(&self.source(relative_rom, kind)?)
    }
}

/// Case-folded canonical library path used to key the artwork store.
pub fn library_key(library: &Path) -> Outcome<String> {
    let _guards = native::lock_path(library)?;
    let path = fs::canonicalize(library).map_err(describe)?;
    Ok(fold(path.to_str().ok_or("Unsupported library path.")?))
}

fn decode(bytes: &[u8]) -> Outcome<image::DynamicImage> {
    let format = image::guess_format(bytes).map_err(describe)?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP
    ) {
        return Err("Use PNG, JPEG or WebP artwork.".into());
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(describe)?;
    if u64::from(image.width()) * u64::from(image.height()) > 4_194_304 {
        return Err("Artwork exceeds the supported pixel count.".into());
    }
    Ok(image)
}

fn encode(image: image::DynamicImage) -> Outcome<ScrapedArtwork> {
    let mut png = Cursor::new(Vec::new());
    image
        .write_to(&mut png, ImageFormat::Png)
        .map_err(describe)?;
    ScrapedArtwork::from_png(png.into_inner())
}

pub fn local_image(path: &Path) -> Outcome<ScrapedArtwork> {
    let _guard = native::lock_path(path.parent().ok_or("Missing artwork folder.")?)?;
    let file = native::open_regular(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_ARTWORK_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(describe)?;
    if bytes.len() as u64 > MAX_ARTWORK_BYTES {
        return Err("Artwork exceeds the 4 MiB limit.".into());
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return ScrapedArtwork::from_png(bytes);
    }
    encode(decode(&bytes)?)
}

pub fn import_candidates(system: &Path, rom: &Path, kind: ArtworkKind) -> Outcome<Vec<PathBuf>> {
    let stem = rom
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("Invalid ROM name.")?;
    let name = rom
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Invalid ROM name.")?;
    let mut candidates = Vec::new();
    for base in ["Imgs", ".previews"] {
        let folder = kind.directory(system.join(base));
        for extension in ["png", "jpg", "jpeg", "webp"] {
            candidates.push(folder.join(relative(&format!("{stem}.{extension}"))?));
        }
    }
    if kind == ArtworkKind::BoxArt {
        let parent = rom.parent().ok_or("Missing ROM folder.")?;
        candidates.push(parent.join(".res").join(relative(&format!("{name}.png"))?));
        if let Some(folder) = disc_folder(rom, system) {
            let launcher = folder
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("Invalid disc folder.")?;
            candidates.push(
                folder
                    .parent()
                    .unwrap()
                    .join(".res")
                    .join(relative(&format!("{launcher}.png"))?),
            );
        }
    }
    let mut found = Vec::new();
    for candidate in candidates {
        match fs::symlink_metadata(&candidate) {
            Ok(meta) if meta.is_file() && !native::is_link(&meta) => {
                let _guard = native::lock_path(candidate.parent().unwrap())?;
                found.push(candidate);
            }
            Ok(_) => return Err("An artwork path is unsafe.".into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(describe(error)),
        }
    }
    Ok(found)
}

fn disc_folder<'a>(rom: &'a Path, system: &Path) -> Option<&'a Path> {
    let parent = rom.parent()?;
    (parent != system
        && matches!(
            rom.extension()?.to_str()?.to_ascii_lowercase().as_str(),
            "cue" | "m3u"
        )
        && parent.file_name()?.eq_ignore_ascii_case(rom.file_stem()?))
    .then_some(parent)
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CardArt {
    pub status: &'static str,
    pub destination: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip)]
    pub digest: Option<[u8; 32]>,
}

impl CardArt {
    pub fn status(status: &'static str) -> Self {
        Self {
            status,
            destination: None,
            message: None,
            digest: None,
        }
    }

    pub fn conflict(message: String) -> Self {
        Self {
            message: Some(message),
            ..Self::status("conflict")
        }
    }
}

pub fn card_art(
    system: &Path,
    rom: &Path,
    bytes: &[u8],
    minui: bool,
) -> Outcome<(CardArt, Vec<u8>)> {
    let mut bytes = ScrapedArtwork::from_png(bytes.to_vec())?.0;
    let mut candidates = Vec::new();
    let target = if minui {
        let entry = disc_folder(rom, system).unwrap_or(rom);
        let name = entry
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("Invalid card ROM name.")?;
        let image = decode(&bytes)?;
        if image.width() > 200 || image.height() > 200 {
            bytes = encode(image.resize(200, 200, image::imageops::FilterType::Lanczos3))?.0;
        }
        entry
            .parent()
            .ok_or("Missing launcher folder.")?
            .join(".res")
            .join(relative(&format!("{name}.png"))?)
    } else {
        let stem = rom
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("Invalid card ROM name.")?;
        let mut target = None;
        for name in ["Imgs", ".previews"] {
            let folder = system.join(name);
            match fs::symlink_metadata(&folder) {
                Ok(_) => {
                    let _guard = native::lock_path(&folder)?;
                    if target.is_none() {
                        target = Some(folder.join(relative(&format!("{stem}.png"))?));
                    }
                    for ext in ["png", "jpg", "jpeg", "webp"] {
                        candidates.push(folder.join(relative(&format!("{stem}.{ext}"))?));
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(describe(error)),
            }
        }
        target.unwrap_or(system.join("Imgs").join(relative(&format!("{stem}.png"))?))
    };
    candidates.push(target.clone());
    let mut status = "ready";
    for candidate in candidates {
        match fs::symlink_metadata(&candidate) {
            Ok(_) => {
                let _guard = native::lock_path(candidate.parent().unwrap())?;
                let file = native::open_regular(&candidate)?;
                let mut actual = Vec::new();
                file.take(MAX_ARTWORK_BYTES + 1)
                    .read_to_end(&mut actual)
                    .map_err(describe)?;
                if actual != bytes {
                    status = "conflict";
                    break;
                }
                status = "present";
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(describe(error)),
        }
    }
    let digest = Some(Sha256::digest(&bytes).into());
    Ok((
        CardArt {
            status,
            destination: Some(target),
            message: None,
            digest,
        },
        bytes,
    ))
}

pub fn upload(
    card: &Path,
    target: &Path,
    bytes: &[u8],
    revalidate: impl Fn() -> Outcome<()>,
) -> Outcome<()> {
    let parent = target
        .parent()
        .ok_or("Missing artwork destination folder.")?;
    let relative_parent = parent.strip_prefix(card).map_err(describe)?;
    let _card = native::lock_path(card)?;
    revalidate()?;
    native::check_space(card, bytes.len() as u64, bytes.len() as u64)?;
    let mut directory = card.to_owned();
    let mut guards = Vec::new();
    for component in relative_parent {
        directory.push(component);
        guards.push(create_artwork_dir(&directory)?);
    }
    let partial = parent.join(format!(".rom-curator-{}.partial", uuid::Uuid::new_v4()));
    let mut file = native::stage(&partial)?;
    let result = (|| {
        file.write_all(bytes).map_err(describe)?;
        file.sync_all().map_err(describe)?;
        use io::{Seek, SeekFrom};
        file.seek(SeekFrom::Start(0)).map_err(describe)?;
        let mut actual = Vec::new();
        file.read_to_end(&mut actual).map_err(describe)?;
        if actual != bytes {
            return Err("Staged artwork verification failed.".into());
        }
        revalidate()?;
        native::publish(&file, target)
    })();
    match result {
        Err(error) => native::discard_staged(&file, error),
        published => published,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::windows::{fixture, put};
    use std::cell::Cell;

    fn png(width: u32, height: u32, value: u8) -> ScrapedArtwork {
        encode(image::DynamicImage::ImageLuma8(
            image::GrayImage::from_pixel(width, height, image::Luma([value])),
        ))
        .unwrap()
    }

    #[test]
    fn import_copies_and_refreshes_only_the_selected_slot() {
        let (temp, library, _) = fixture();
        let mut jpeg = Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(3, 2)
            .write_to(&mut jpeg, ImageFormat::Jpeg)
            .unwrap();
        let original = jpeg.into_inner();
        put(&library, "GB/Imgs/Example.jpg", &original);
        let file = library.join("GB/Imgs/Example.jpg");
        let candidates = import_candidates(
            &library.join("GB"),
            &library.join("GB/Example.gb"),
            ArtworkKind::BoxArt,
        )
        .unwrap();
        assert_eq!(candidates, [file.clone()]);
        let store = ArtLibrary::new(temp.path(), &library).unwrap();
        let art = local_image(&file).unwrap();
        store
            .save("GB/Example.gb", ArtworkKind::BoxArt, &art, false, || false)
            .unwrap();
        store
            .save(
                "GB/Example.zip",
                ArtworkKind::BoxArt,
                &png(1, 1, 10),
                false,
                || false,
            )
            .unwrap();
        store
            .save(
                "GB/Example.gb",
                ArtworkKind::Screenshot,
                &png(1, 1, 20),
                false,
                || false,
            )
            .unwrap();
        let other_rom = store.png("GB/Example.zip", ArtworkKind::BoxArt).unwrap();
        let screenshot = store.png("GB/Example.gb", ArtworkKind::Screenshot).unwrap();
        let replacement = png(1, 1, 30);
        store
            .save(
                "GB/Example.gb",
                ArtworkKind::BoxArt,
                &replacement,
                true,
                || false,
            )
            .unwrap();
        assert_eq!(
            store.png("GB/Example.gb", ArtworkKind::BoxArt).unwrap(),
            replacement.0
        );
        assert_eq!(
            store.png("GB/Example.gb", ArtworkKind::Screenshot).unwrap(),
            screenshot
        );
        assert_eq!(
            store.png("GB/Example.zip", ArtworkKind::BoxArt).unwrap(),
            other_rom
        );
        assert_eq!(fs::read(file).unwrap(), original);
    }

    #[test]
    fn kinds_lists_each_slot_once_and_agrees_with_has() {
        let (temp, _, _) = fixture();
        let root = temp.path().join("managed");
        let id = uuid::Uuid::new_v4().to_string();
        let empty = uuid::Uuid::new_v4().to_string();
        let store = ArtLibrary::managed(
            &root,
            BTreeMap::from([("GB/Game.gb".into(), id.clone()), ("GB/None.gb".into(), empty)]),
        );
        let slot = root.join(".romnomicon/artwork").join(&id);
        put(&slot, "Imgs/BoxArt.png", b"box");
        put(&slot, "Imgs/screenshot.JPG", b"snap");
        put(&slot, ".previews/Logo.webp", b"logo");
        put(&slot, "Imgs/Unrelated.png", b"other");
        put(&slot, "Imgs/Cartridge.txt", b"not an image");
        fs::create_dir_all(slot.join("Imgs/TitleScreen.png")).unwrap();
        put(&slot, ".previews/Box3d.png", b"3d");
        fs::create_dir_all(slot.join("Imgs/Box3d.jpg")).unwrap();
        let expected: Vec<_> = ArtworkKind::ALL
            .into_iter()
            .filter(|&kind| store.has("GB/Game.gb", kind))
            .collect();
        assert_eq!(expected, [ArtworkKind::BoxArt, ArtworkKind::Screenshot, ArtworkKind::Logo]);
        assert_eq!(store.kinds("GB/Game.gb"), expected);
        assert!(store.kinds("GB/None.gb").is_empty());
        assert!(store.kinds("GB/Unknown.gb").is_empty());
    }

    #[test]
    fn minui_preview_and_upload_use_the_actual_launcher_entry_and_fit_the_image() {
        let (_temp, _, card) = fixture();
        let art = png(400, 240, 80);
        put(&card, "PS/Game/Game.m3u", b"Disc.cue\n");
        let system = card.join("PS");
        let rom = system.join("Game/Game.m3u");
        let (plan, bytes) = card_art(&system, &rom, &art.0, true).unwrap();
        assert_eq!(
            (
                decode(&bytes).unwrap().width(),
                decode(&bytes).unwrap().height()
            ),
            (200, 120)
        );
        let destination = system.join(".res/Game.png");
        assert_eq!(plan.destination.as_ref(), Some(&destination));
        assert_eq!(
            card_art(&system, &system.join("Renamed.chd"), &art.0, true)
                .unwrap()
                .0
                .destination,
            Some(system.join(".res/Renamed.chd.png"))
        );
        assert_eq!(plan.status, "ready");
        upload(&card, &destination, &bytes, || Ok(())).unwrap();
        assert_eq!(
            card_art(&system, &rom, &art.0, true).unwrap().0.status,
            "present"
        );
        let other = png(20, 20, 50);
        assert_eq!(
            card_art(&system, &rom, &other.0, true).unwrap().0.status,
            "conflict"
        );
        assert_eq!(fs::read(destination).unwrap(), bytes);
        assert_eq!(fs::read(rom).unwrap(), b"Disc.cue\n");
    }

    #[test]
    fn card_layout_reuses_existing_folders_and_reports_differing_images() {
        let (_temp, _, card) = fixture();
        let art = png(4, 4, 60);
        let system = card.join("GB");
        put(&card, "GB/Game.gb", b"rom");
        let rom = system.join("Game.gb");

        // Neither folder exists: default to Imgs.
        let (plan, _) = card_art(&system, &rom, &art.0, false).unwrap();
        assert_eq!(plan.status, "ready");
        assert_eq!(plan.destination, Some(system.join("Imgs/Game.png")));

        // Only .previews exists: reuse it.
        fs::create_dir(system.join(".previews")).unwrap();
        let (plan, bytes) = card_art(&system, &rom, &art.0, false).unwrap();
        assert_eq!(plan.destination, Some(system.join(".previews/Game.png")));
        assert_eq!(bytes, art.0);

        // A different image under another extension is a conflict and stays put.
        put(&card, "GB/Imgs/Game.jpg", b"existing jpeg");
        let (plan, _) = card_art(&system, &rom, &art.0, false).unwrap();
        assert_eq!(plan.status, "conflict");
        assert_eq!(fs::read(system.join("Imgs/Game.jpg")).unwrap(), b"existing jpeg");
    }

    #[test]
    fn import_finds_minui_res_images_for_files_and_disc_folders() {
        let (_temp, library, _) = fixture();
        put(&library, "GB/Game.gb", b"rom");
        put(&library, "GB/.res/Game.gb.png", b"file art");
        put(&library, "PS/Disc Game/Disc Game.m3u", b"Disc Game.cue\n");
        put(&library, "PS/.res/Disc Game.png", b"folder art");
        assert_eq!(
            import_candidates(
                &library.join("GB"),
                &library.join("GB").join("Game.gb"),
                ArtworkKind::BoxArt
            )
            .unwrap(),
            [library.join("GB").join(".res").join("Game.gb.png")]
        );
        let ps = library.join("PS");
        assert_eq!(
            import_candidates(
                &ps,
                &ps.join("Disc Game").join("Disc Game.m3u"),
                ArtworkKind::BoxArt
            )
            .unwrap(),
            [ps.join(".res").join("Disc Game.png")]
        );
        assert!(import_candidates(
            &ps,
            &ps.join("Disc Game").join("Disc Game.m3u"),
            ArtworkKind::Screenshot
        )
        .unwrap()
        .is_empty());
    }

    #[test]
    fn stale_review_and_cancellation_discard_staging() {
        let (_temp, _, card) = fixture();
        let art = png(1, 1, 90);
        let target = card.join("GB/Imgs/Game.png");
        let checks = Cell::new(0);
        let result = upload(&card, &target, &art.0, || {
            checks.set(checks.get() + 1);
            if checks.get() == 2 {
                return Err("Review changed or copy cancelled.".into());
            }
            Ok(())
        });
        assert!(result.is_err());
        assert!(!target.exists());
        assert_eq!(fs::read_dir(target.parent().unwrap()).unwrap().count(), 0);
    }

    #[test]
    fn old_lists_default_to_box_art_and_preserve_explicit_no_art() {
        let mut profile: Profile =
            serde_json::from_str(r#"{"schemaVersion":2,"id":"test","name":"List"}"#).unwrap();
        assert_eq!(
            profile.artwork_type.unwrap_or_default().kind(),
            Some(ArtworkKind::BoxArt)
        );
        profile.artwork_type = Some(ListArtwork::None);
        assert_eq!(
            serde_json::to_value(profile).unwrap()["artworkType"],
            "none"
        );
    }

    #[test]
    fn transfer_artwork_resolves_the_selected_image_and_exports_its_bytes() {
        let (temp, library, card) = fixture();
        let rom = "GB/Game.gb";
        let store = ArtLibrary::new(temp.path(), &library).unwrap();
        let box_art = png(2, 2, 10);
        let screenshot = png(2, 2, 20);
        for (kind, art) in [
            (ArtworkKind::BoxArt, &box_art),
            (ArtworkKind::Screenshot, &screenshot),
        ] {
            store.save(rom, kind, art, false, || false).unwrap();
        }
        let list = Some(ListArtwork::Screenshot);
        let firmware = Some(bios::Firmware::Minui);
        for (choice, expected, fallback) in [
            ("firmware-default", &box_art, true),
            ("use-list-setting", &screenshot, false),
        ] {
            let card = card.join(choice);
            let choice: TransferArtwork = serde_json::from_value(serde_json::json!(choice)).unwrap();
            let resolved = choice.resolve(firmware, list);
            assert_eq!(resolved.app_fallback, fallback);
            let bytes = store.png(rom, resolved.kind.unwrap()).unwrap();
            assert_eq!(bytes, expected.0);

            let system = card.join("GB");
            fs::create_dir_all(&system).unwrap();
            let (preview, rendered) = card_art(&system, &card.join(rom), &bytes, true).unwrap();
            let destination = preview.destination.unwrap();
            assert_eq!(destination, system.join(".res/Game.gb.png"));
            assert!(!destination.exists());
            upload(&card, &destination, &rendered, || Ok(())).unwrap();
            assert_eq!(fs::read(&destination).unwrap(), rendered);
        }
    }

    #[test]
    fn transfer_artwork_distinguishes_fallback_legacy_and_explicit_choices() {
        let list_choice = TransferArtwork::Mode(TransferArtworkMode::UseListSetting);
        assert_eq!(
            list_choice.resolve(None, None).kind,
            Some(ArtworkKind::BoxArt)
        );
        assert_eq!(list_choice.resolve(None, Some(ListArtwork::None)).kind, None);
        for firmware in [bios::Firmware::Allium, bios::Firmware::Tortos] {
            let resolved =
                TransferArtwork::default().resolve(Some(firmware), Some(ListArtwork::None));
            assert_eq!(resolved.kind, Some(ArtworkKind::BoxArt));
            assert!(!resolved.app_fallback);
        }
        for (wire, kind) in [
            ("boxArt", Some(ArtworkKind::BoxArt)),
            ("screenshot", Some(ArtworkKind::Screenshot)),
            ("titleScreen", Some(ArtworkKind::TitleScreen)),
            ("box3d", Some(ArtworkKind::Box3d)),
            ("cartridge", Some(ArtworkKind::Cartridge)),
            ("logo", Some(ArtworkKind::Logo)),
            ("none", None),
        ] {
            let choice: TransferArtwork = serde_json::from_value(serde_json::json!(wire)).unwrap();
            assert_eq!(choice.resolve(None, Some(ListArtwork::Screenshot)).kind, kind);
        }
    }
}
