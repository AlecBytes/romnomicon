//! The MinUI kit: the owner's MinUI releases and customizations, kept in the
//! app data folder so card setup never depends on where the originals live.
//!
//! ```text
//! minui-kit/
//!   manifest.json
//!   releases/<version>/      card tree: MinUI.zip, miyoo354/, miyoo285/, Bios/, Saves/,
//!                            Emus/<platform>/, Tools/<platform>/ (README.txt for reference)
//!   assets/Collections/      normalized collection .txt files and .res/<file>.txt.png
//!   assets/menu/             Collections.png, Recently Played.png from the MinUI folder
//!   assets/tools/            <platform>.png (card Tools/.res/)
//!   assets/generic/          <tag>.png generic system images
//!   local-defaults/          persistent user PNGs in systems/ and menu/
//!   defaults/                the bundled defaults (core/minui-defaults): maps/, systems/,
//!                            menu/, paks/<platform>/<Name>.pak/, rewritten when they change
//!   custom/maps/<key>.txt    map.txt files the owner uploaded
//!   custom/paks/<platform>/  tools the owner loaded, replacing a bundled one
//!   images/<slot>/           an image the owner chose: source, thumb.png, <device>.png
//!   logos/<id>/              source image, upright thumb.png and <device>.jpg
//! ```
//!
//! Sources are only read. Imports build their part in a staging folder and swap
//! it in whole, so a failed import leaves the previous kit unchanged.
use super::{bootlogo, collections, config, display_key, platforms, tool_name, Config};
use crate::cards::now_utc;
use crate::native::{describe, is_link, Outcome};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/minui_defaults.rs"));
}

/// Serializes kit changes within the app.
static KIT_LOCK: Mutex<()> = Mutex::new(());
const MANIFEST: &str = "manifest.json";
const MAX_TEXT_BYTES: u64 = 1024 * 1024;
const MAX_PAK_BYTES: u64 = 64 * 1024 * 1024;
/// The menu images MinUI reads from the card's `.res` folder.
pub const MENU_IMAGES: [&str; 2] = ["Collections.png", "Recently Played.png"];

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Manifest {
    /// Kits from before release selection kept one release in `release/`;
    /// it is moved to `releases/<version>` when the kit is next opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<Release>,
    #[serde(default)]
    pub releases: Vec<Release>,
    /// The release card setup uses.
    #[serde(default)]
    pub default_release: Option<String>,
    pub assets: Option<Assets>,
    #[serde(default)]
    pub logos: Vec<Logo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_logo_id: Option<String>,
    /// Image slot (`menu/<name>` or `system/<key>`) → the owner's chosen image.
    #[serde(default)]
    pub images: BTreeMap<String, CustomImage>,
    /// Layout display key → the owner's uploaded `map.txt`.
    #[serde(default)]
    pub maps: BTreeMap<String, CustomFile>,
    /// `<platform>/<Name>` → a tool the owner loaded.
    #[serde(default)]
    pub paks: BTreeMap<String, CustomFile>,
    /// Every menu image the owner chose, kept so it can be chosen again.
    #[serde(default)]
    pub saved_images: Vec<SavedImage>,
    /// Set once menu images chosen before the saved list existed were added to it.
    #[serde(default)]
    pub saved_backfilled: bool,
}

impl Manifest {
    /// The release card setup uses: the default one, else the newest import.
    pub(crate) fn release(&self) -> Option<&Release> {
        let wanted = self.default_release.as_deref();
        self.releases.iter().find(|release| Some(release.version.as_str()) == wanted).or_else(|| self.releases.last())
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Release {
    pub version: String,
    pub source: String,
    pub imported_at: String,
    /// platform → emulator tag → libretro core, from each pak's `launch.sh`.
    pub cores: BTreeMap<String, BTreeMap<String, String>>,
    /// platform → tool names the release includes.
    pub stock_tools: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Assets {
    pub source: String,
    pub imported_at: String,
    pub collections: Vec<String>,
    pub collection_images: usize,
    pub generic_images: usize,
    pub menu_images: Vec<String>,
    pub tool_images: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CustomImage {
    pub source_file: String,
    pub source_name: String,
    /// Turned 180° because the chosen file is stored upside down.
    #[serde(default)]
    pub flipped: bool,
    pub added_at: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedImage {
    pub id: String,
    pub source_name: String,
    pub source_file: String,
    /// SHA-256 of the file, so the same image is kept once.
    pub digest: String,
    pub added_at: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CustomFile {
    pub source_name: String,
    pub added_at: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Logo {
    pub id: String,
    pub name: String,
    pub source_file: String,
    /// Turned 180° because the chosen file is stored upside down.
    #[serde(default)]
    pub flipped: bool,
    pub added_at: String,
    /// device ID → why the logo cannot be used on it (absent when ready).
    #[serde(default)]
    pub issues: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KitStatus {
    pub config: Config,
    /// The release card setup uses.
    pub release: Option<ReleaseView>,
    pub releases: Vec<ReleaseView>,
    pub assets: Option<AssetsView>,
    pub logos: Vec<BootLogoView>,
    pub selected_logo_id: Option<String>,
    pub menu: Vec<ImageSlotView>,
    /// Menu images chosen before, newest first, to choose again for either menu image.
    pub saved_images: Vec<SavedImageView>,
    pub systems: Vec<ImageSlotView>,
    pub maps: Vec<MapView>,
    pub paks: Vec<PakView>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseView {
    pub version: String,
    pub source: String,
    pub imported_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetsView {
    pub source: String,
    pub imported_at: String,
    pub collections: Vec<String>,
    pub collection_images: usize,
    pub generic_images: usize,
    pub menu_images: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootLogoView {
    pub id: String,
    pub name: String,
    pub flipped: bool,
    /// A PNG preview as a data URL, the way the logo looks on the device's screen.
    pub thumbnail: Option<String>,
    pub devices: Vec<LogoDevice>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogoDevice {
    pub device: String,
    pub issue: Option<String>,
}

/// A menu or system image and where it comes from.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageSlotView {
    /// `menu/<name>` or `system/<key>`.
    pub slot: String,
    pub name: String,
    /// `custom` (chosen on the page), `folder` (the MinUI folder), `default` (bundled) or `none`.
    pub source: &'static str,
    pub source_name: Option<String>,
    pub flipped: bool,
    pub thumbnail: Option<String>,
}

/// A menu image kept from an earlier choice.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedImageView {
    pub id: String,
    pub name: String,
    pub thumbnail: Option<String>,
    pub added_at: String,
}

/// A layout folder's `map.txt`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapView {
    pub key: String,
    pub folder: String,
    pub name: String,
    /// `custom`, `default` or `none`.
    pub source: &'static str,
    pub source_name: Option<String>,
    pub entries: usize,
}

/// A tool the MinUI release does not include.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PakView {
    pub platform: String,
    pub name: String,
    /// Built into the app; resetting goes back to the built-in copy instead of removing it.
    pub bundled: bool,
    /// `custom` or `default`.
    pub source: &'static str,
    pub source_name: Option<String>,
    pub added_at: Option<String>,
}

/// What an import did, for the page's notice.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub imported: Vec<String>,
    pub skipped: Vec<String>,
}

/// A layout folder: its name, display name and display key.
pub(crate) struct LayoutFolder {
    pub folder: String,
    pub name: String,
    pub key: String,
}

pub(crate) fn layout_folders() -> Vec<LayoutFolder> {
    config()
        .folders
        .iter()
        .map(|folder| {
            let unprefixed = crate::systems::strip_sort_prefix(folder);
            let name = crate::systems::name_before_tag(unprefixed).unwrap_or(unprefixed).trim().to_owned();
            LayoutFolder { folder: folder.clone(), name, key: display_key(folder) }
        })
        .collect()
}

fn layout_folder(key: &str) -> Outcome<LayoutFolder> {
    layout_folders().into_iter().find(|folder| folder.key == key).ok_or_else(|| "That ROM folder is not in the layout.".to_owned())
}

/// A fingerprint of the bundled defaults, written beside them in the kit.
fn defaults_stamp() -> &'static str {
    static STAMP: OnceLock<String> = OnceLock::new();
    STAMP.get_or_init(|| {
        let mut hash = Sha256::new();
        for (path, bytes) in embedded::FILES {
            hash.update(path.as_bytes());
            hash.update([0]);
            hash.update(bytes);
        }
        hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
    })
}

pub struct Kit {
    root: PathBuf,
}

impl Kit {
    pub fn new(app_data: &Path) -> Self {
        Self { root: app_data.join("minui-kit") }
    }

    pub(crate) fn path(&self, relative: &str) -> PathBuf {
        let mut path = self.root.clone();
        path.extend(relative.split('/').filter(|part| !part.is_empty()));
        path
    }

    /// A path inside a release's card tree.
    pub(crate) fn release_path(&self, release: &Release, relative: &str) -> PathBuf {
        self.path(&format!("releases/{}/{relative}", release.version))
    }

    pub(crate) fn manifest(&self) -> Outcome<Manifest> {
        match fs::read(self.path(MANIFEST)) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| format!("The MinUI kit manifest is unreadable: {error}")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Manifest::default()),
            Err(error) => Err(describe(error)),
        }
    }

    fn save_manifest(&self, manifest: &Manifest) -> Outcome<()> {
        fs::create_dir_all(&self.root).map_err(describe)?;
        let bytes = serde_json::to_vec_pretty(manifest).map_err(describe)?;
        write_replacing(&self.path(MANIFEST), &bytes)
    }

    /// Preserve only known legacy artwork, never promoting a generic cache to a user preference.
    fn migrate_art(&self, legacy: &BTreeMap<String, String>) -> Outcome<()> {
        use crate::native::{publish, publish_verified, stage};
        if !is_dir(&self.path("defaults"))? { return Ok(()); }
        for (name, hash) in legacy {
            let (part, _) = name.split_once('/').unwrap();
            let from = self.path(&format!("defaults/{name}"));
            if !is_dir(&self.path(&format!("defaults/{part}")))? || !is_file(&from)? { continue; }
            let bytes = read_limited(&from, bootlogo::MAX_SOURCE_BYTES)?;
            if format!("{:x}", Sha256::digest(&bytes)) != *hash { continue; }
            for dir in [self.path("local-defaults"), self.path(&format!("local-defaults/{part}"))] {
                if !is_dir(&dir)? { fs::create_dir(dir).map_err(describe)?; }
            }
            let dest = self.path(&format!("local-defaults/{name}"));
            if metadata(&dest)?.is_some() { continue; }
            let staged = stage(&dest.with_extension(format!("{}.tmp", uuid::Uuid::new_v4())))?;
            publish_verified(staged, &bytes, "Could not verify the local artwork copy.", |file| publish(file, &dest))?;
        }
        Ok(())
    }

    /// The manifest after moving an older kit's single release into `releases/`
    /// and writing the bundled defaults if they are missing or out of date.
    /// Call with `KIT_LOCK` held.
    fn load(&self) -> Outcome<Manifest> {
        let mut manifest = self.manifest()?;
        if let Some(old) = manifest.release.take() {
            safe_version(&old.version)?;
            let from = self.path("release");
            let to = self.path(&format!("releases/{}", old.version));
            if is_dir(&from)? && !to.exists() {
                fs::create_dir_all(self.path("releases")).map_err(describe)?;
                fs::rename(&from, &to).map_err(describe)?;
            }
            if !manifest.releases.iter().any(|release| release.version == old.version) {
                manifest.default_release.get_or_insert_with(|| old.version.clone());
                manifest.releases.push(old);
            }
            self.save_manifest(&manifest)?;
        }
        if !manifest.saved_backfilled {
            for name in MENU_IMAGES {
                let slot = format!("menu/{name}");
                let Some(image) = manifest.images.get(&slot).cloned() else { continue };
                let extension = image.source_file.rsplit('.').next().unwrap_or("png").to_owned();
                if let Ok(bytes) = read_limited(&self.path(&format!("{}/{}", slot_dir(&slot), image.source_file)), bootlogo::MAX_SOURCE_BYTES) {
                    self.save_image(&mut manifest, &bytes, &extension, &image.source_name)?;
                }
            }
            manifest.saved_backfilled = true;
            self.save_manifest(&manifest)?;
        }
        let stamp = self.path("defaults/.stamp");
        if fs::read_to_string(&stamp).ok().as_deref() != Some(defaults_stamp()) {
            self.migrate_art(&serde_json::from_str(include_str!("legacy-art.json")).unwrap())?;
            let staging = Staging::new(&self.root)?;
            let part = staging.part("defaults")?;
            for (relative, bytes) in embedded::FILES {
                let path = relative.split('/').fold(part.clone(), |path, piece| path.join(piece));
                fs::create_dir_all(path.parent().unwrap_or(&part)).map_err(describe)?;
                fs::write(&path, bytes).map_err(describe)?;
            }
            fs::write(part.join(".stamp"), defaults_stamp()).map_err(describe)?;
            staging.publish(&["defaults"])?;
        }
        Ok(manifest)
    }

    /// The manifest, ready for planning card work.
    pub(crate) fn prepared(&self) -> Outcome<Manifest> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        self.load()
    }

    pub fn status(&self) -> Outcome<KitStatus> {
        let manifest = self.prepared()?;
        let data_url = |bytes: Vec<u8>| format!("data:image/png;base64,{}", base64(&bytes));
        let logos = manifest
            .logos
            .iter()
            .map(|logo| BootLogoView {
                id: logo.id.clone(),
                name: logo.name.clone(),
                flipped: logo.flipped,
                thumbnail: fs::read(self.path(&format!("logos/{}/thumb.png", logo.id))).ok().map(data_url),
                devices: config()
                    .devices
                    .iter()
                    .map(|device| LogoDevice { device: device.id.clone(), issue: logo.issues.get(&device.id).cloned() })
                    .collect(),
            })
            .collect();
        let slot_view = |slot: String, name: String, fallback: Option<(&'static str, PathBuf)>| {
            let custom = manifest.images.get(&slot);
            let (source, thumbnail) = match (custom, &fallback) {
                (Some(_), _) => ("custom", fs::read(self.path(&format!("{}/thumb.png", slot_dir(&slot)))).ok()),
                (None, Some((source, path))) => (*source, preview_of(path)),
                (None, None) => ("none", None),
            };
            ImageSlotView {
                source,
                source_name: custom.map(|image| image.source_name.clone()),
                flipped: custom.is_some_and(|image| image.flipped),
                thumbnail: thumbnail.map(data_url),
                slot,
                name,
            }
        };
        let menu = MENU_IMAGES
            .iter()
            .map(|name| slot_view(format!("menu/{name}"), (*name).to_owned(), self.imported_menu_file(name)))
            .collect();
        let saved_images = manifest
            .saved_images
            .iter()
            .rev()
            .map(|image| SavedImageView {
                id: image.id.clone(),
                name: image.source_name.clone(),
                thumbnail: fs::read(self.path(&format!("saved/{}/thumb.png", image.id))).ok().map(data_url),
                added_at: image.added_at.clone(),
            })
            .collect();
        let folders = layout_folders();
        let systems = folders
            .iter()
            .map(|folder| {
                let fallback = self.system_default(&folder.name);
                slot_view(format!("system/{}", folder.key), folder.name.clone(), fallback)
            })
            .collect();
        let maps = folders
            .iter()
            .map(|folder| {
                let found = self.map_file(&manifest, &folder.key);
                MapView {
                    key: folder.key.clone(),
                    folder: folder.folder.clone(),
                    name: folder.name.clone(),
                    source: found.as_ref().map_or("none", |(_, source)| *source),
                    source_name: manifest.maps.get(&folder.key).map(|file| file.source_name.clone()),
                    entries: found
                        .and_then(|(path, _)| read_limited(&path, MAX_TEXT_BYTES).ok())
                        .map_or(0, |bytes| String::from_utf8_lossy(&bytes).lines().filter(|line| !line.trim().is_empty()).count()),
                }
            })
            .collect();
        let mut paks = Vec::new();
        for device in platforms() {
            for (name, _) in self.extra_paks(&manifest, &device.platform) {
                let custom = manifest.paks.get(&format!("{}/{name}", device.platform));
                paks.push(PakView {
                    bundled: self.path(&format!("defaults/paks/{}/{name}.pak", device.platform)).is_dir(),
                    platform: device.platform.clone(),
                    source: if custom.is_some() { "custom" } else { "default" },
                    source_name: custom.map(|file| file.source_name.clone()),
                    added_at: custom.map(|file| file.added_at.clone()),
                    name,
                });
            }
        }
        let view = |release: &Release| ReleaseView {
            version: release.version.clone(),
            source: release.source.clone(),
            imported_at: release.imported_at.clone(),
        };
        Ok(KitStatus {
            config: config().clone(),
            release: manifest.release().map(view),
            releases: manifest.releases.iter().map(view).collect(),
            assets: manifest.assets.clone().map(|assets| AssetsView {
                source: assets.source,
                imported_at: assets.imported_at,
                collections: assets.collections,
                collection_images: assets.collection_images,
                generic_images: assets.generic_images,
                menu_images: assets.menu_images,
            }),
            selected_logo_id: manifest.selected_logo_id.clone(),
            logos,
            menu,
            saved_images,
            systems,
            maps,
            paks,
        })
    }

    /// Imports a MinUI release (`MinUI-<version>-base` and `-extras`) and the
    /// owner's collections and images from a folder laid out like
    /// `MinUI/`. The release becomes the default.
    pub fn import_folder(&self, folder: &Path) -> Outcome<ImportSummary> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        let (base, extras) = release_folders(folder)?;
        let mut summary = ImportSummary::default();
        let staging = Staging::new(&self.root)?;

        // Release.
        let release = staging.part("release")?;
        for file in ["MinUI.zip", "README.txt"] {
            copy_file(&base.join(file), &release.join(file), file == "MinUI.zip")?;
        }
        let devices = &config().devices;
        for device in devices {
            copy_tree(&base.join(&device.bootstrap), &release.join(&device.bootstrap), true)?;
        }
        for top in ["Bios", "Saves"] {
            copy_tree(&base.join(top), &release.join(top), false)?;
            copy_tree(&extras.join(top), &release.join(top), false)?;
        }
        let mut cores = BTreeMap::new();
        let mut stock_tools = BTreeMap::new();
        let zip_cores = zip_cores(&base.join("MinUI.zip"))?;
        for device in platforms() {
            let platform = &device.platform;
            copy_tree(&extras.join("Emus").join(platform), &release.join("Emus").join(platform), false)?;
            copy_tree(&extras.join("Tools").join(platform), &release.join("Tools").join(platform), false)?;
            let mut platform_cores = zip_cores.1.get(platform).cloned().unwrap_or_default();
            for (tag, core) in pak_cores(&release.join("Emus").join(platform))? {
                platform_cores.insert(tag, core);
            }
            if platform_cores.is_empty() {
                return Err(format!("MinUI.zip has no emulators for {}.", device.label));
            }
            cores.insert(platform.clone(), platform_cores);
            stock_tools.insert(platform.clone(), tool_names(&release.join("Tools").join(platform))?);
        }
        let version = zip_cores.0.unwrap_or_else(|| {
            base.file_name().and_then(|name| name.to_str()).unwrap_or("").trim_end_matches("-base").to_owned()
        });
        safe_version(&version)?;
        summary.imported.push(format!("MinUI release {version}"));

        // Collections and images (each optional).
        let assets = staging.part("assets")?;
        let mut names = Vec::new();
        let collections_dir = folder.join("Collections");
        if is_dir(&collections_dir)? {
            fs::create_dir_all(assets.join("Collections")).map_err(describe)?;
            for (name, path) in files(&collections_dir)? {
                if !name.to_lowercase().ends_with(".txt") {
                    continue;
                }
                let text = collections::normalize(&read_limited(&path, MAX_TEXT_BYTES)?)
                    .map_err(|error| format!("{name}: {error}"))?;
                if text.is_empty() {
                    summary.skipped.push(format!("Collection {name} is empty."));
                    continue;
                }
                fs::write(assets.join("Collections").join(&name), text).map_err(describe)?;
                names.push(name);
            }
        }
        let mut collection_images = 0;
        let images = folder.join("images");
        let collection_res = images.join("Collections").join(".res");
        if is_dir(&collection_res)? && !names.is_empty() {
            let target = assets.join("Collections").join(".res");
            fs::create_dir_all(&target).map_err(describe)?;
            for (image, path) in files(&collection_res)? {
                let Some(stem) = image.strip_suffix(".png") else { continue };
                match names.iter().find(|name| collections::loose_key(name) == collections::loose_key(stem)) {
                    Some(name) => {
                        copy_file(&path, &target.join(format!("{name}.png")), false)?;
                        collection_images += 1;
                    }
                    None => summary.skipped.push(format!("Collection image {image} matches no collection.")),
                }
            }
        }
        let mut menu_images = Vec::new();
        for name in MENU_IMAGES {
            // An import without menu artwork must not erase a previous menu image.
            let mut source = images.join(name);
            if !is_file(&source)? { source = self.path(&format!("assets/menu/{name}")); }
            if is_file(&source)? {
                fs::create_dir_all(assets.join("menu")).map_err(describe)?;
                copy_file(&source, &assets.join("menu").join(name), false)?;
                menu_images.push(name.to_owned());
            }
        }
        let mut tool_images = Vec::new();
        for device in platforms() {
            let name = format!("{}.png", device.platform);
            if is_file(&images.join(&name))? {
                fs::create_dir_all(assets.join("tools")).map_err(describe)?;
                copy_file(&images.join(&name), &assets.join("tools").join(&name), false)?;
                tool_images.push(name);
            }
        }
        let mut generic_images = 0;
        let generic = images.join("systems").join("396w@3x");
        if is_dir(&generic)? {
            fs::create_dir_all(assets.join("generic")).map_err(describe)?;
            for (image, path) in files(&generic)? {
                if let Some(tag) = image.strip_suffix("@396.png") {
                    copy_file(&path, &assets.join("generic").join(format!("{}.png", tag.to_lowercase())), false)?;
                    generic_images += 1;
                }
            }
        }
        summary.imported.push(format!(
            "{} collections, {collection_images} collection images, {} menu images, {generic_images} generic system images",
            names.len(),
            menu_images.len() + tool_images.len()
        ));

        fs::create_dir_all(self.path("releases")).map_err(describe)?;
        staging.publish_as(&[("release", &format!("releases/{version}")), ("assets", "assets")])?;
        manifest.releases.retain(|release| release.version != version);
        manifest.releases.push(Release { version: version.clone(), source: base.display().to_string(), imported_at: now_utc(), cores, stock_tools });
        manifest.default_release = Some(version);
        manifest.assets = Some(Assets {
            source: folder.display().to_string(),
            imported_at: now_utc(),
            collections: names,
            collection_images,
            generic_images,
            menu_images,
            tool_images,
        });
        self.save_manifest(&manifest)?;
        Ok(summary)
    }

    /// Chooses the release card setup uses.
    pub fn set_default_release(&self, version: &str) -> Outcome<()> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        if !manifest.releases.iter().any(|release| release.version == version) {
            return Err("That MinUI release is not in the kit.".into());
        }
        manifest.default_release = Some(version.to_owned());
        self.save_manifest(&manifest)
    }

    /// Adds images as boot logos. Each is kept as given and rendered for every
    /// device; one that cannot be used on a device records why.
    pub fn add_logos(&self, paths: &[PathBuf]) -> Outcome<ImportSummary> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        let mut summary = ImportSummary::default();
        for path in paths {
            let name = path.file_stem().and_then(|name| name.to_str()).unwrap_or("Boot logo").to_owned();
            let result = (|| {
                let bytes = read_limited(path, bootlogo::MAX_SOURCE_BYTES)?;
                bootlogo::decode(&bytes)?;
                let extension = image_extension(path)?;
                let id = uuid::Uuid::new_v4().to_string();
                let dir = self.path(&format!("logos/{id}"));
                fs::create_dir_all(&dir).map_err(describe)?;
                let source_file = format!("source.{extension}");
                fs::write(dir.join(&source_file), &bytes).map_err(describe)?;
                let mut logo = Logo { id, name: name.clone(), source_file, flipped: false, added_at: now_utc(), issues: BTreeMap::new() };
                if let Err(error) = self.render(&mut logo) {
                    let _ = fs::remove_dir_all(&dir);
                    return Err(error);
                }
                Ok(logo)
            })();
            match result {
                Ok(logo) => {
                    summary.imported.push(name);
                    manifest.selected_logo_id.get_or_insert_with(|| logo.id.clone());
                    manifest.logos.push(logo);
                }
                Err(error) => summary.skipped.push(format!("{name}: {error}")),
            }
        }
        self.save_manifest(&manifest)?;
        Ok(summary)
    }

    pub fn select_logo(&self, id: &str) -> Outcome<()> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        if !manifest.logos.iter().any(|logo| logo.id == id) {
            return Err("That boot logo is no longer in the kit.".into());
        }
        manifest.selected_logo_id = Some(id.to_owned());
        self.save_manifest(&manifest)
    }

    /// Turns a logo 180° (or back) for a file that is stored upside down, and renders it again.
    pub fn flip_logo(&self, id: &str) -> Outcome<()> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        let logo = manifest.logos.iter_mut().find(|logo| logo.id == id).ok_or("That boot logo is no longer in the kit.")?;
        logo.flipped = !logo.flipped;
        self.render(logo)?;
        self.save_manifest(&manifest)
    }

    pub fn remove_logo(&self, id: &str) -> Outcome<()> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        let before = manifest.logos.len();
        manifest.logos.retain(|logo| logo.id != id);
        if manifest.logos.len() == before {
            return Err("That boot logo is no longer in the kit.".into());
        }
        if manifest.selected_logo_id.as_deref() == Some(id) { manifest.selected_logo_id = None; }
        self.save_manifest(&manifest)?;
        // The logo is already gone from the manifest; a leftover folder is harmless.
        let _ = fs::remove_dir_all(self.path(&format!("logos/{id}")));
        Ok(())
    }

    /// The rendered device file for a logo.
    pub(crate) fn logo_file(&self, logo: &Logo, device: &super::Device) -> Outcome<PathBuf> {
        if let Some(issue) = logo.issues.get(&device.id) {
            return Err(format!("{} cannot be used on the {}: {issue}", logo.name, device.label));
        }
        Ok(self.path(&format!("logos/{}/{}.jpg", logo.id, device.id)))
    }

    fn render(&self, logo: &mut Logo) -> Outcome<()> {
        let dir = self.path(&format!("logos/{}", logo.id));
        let source = read_limited(&dir.join(&logo.source_file), bootlogo::MAX_SOURCE_BYTES)?;
        // The owner supplies an upright image (or flips one stored upside down);
        // rendering turns it for each device.
        let decoded = bootlogo::decode(&source)?;
        let upright = if logo.flipped { bootlogo::rotate(decoded, 180) } else { decoded };
        fs::write(dir.join("thumb.png"), bootlogo::thumbnail(&upright)?).map_err(describe)?;
        logo.issues.clear();
        for device in &config().devices {
            let file = dir.join(format!("{}.jpg", device.id));
            match bootlogo::render(&upright, &device.boot_logo) {
                Ok(bytes) => fs::write(&file, bytes).map_err(describe)?,
                Err(issue) => {
                    let _ = fs::remove_file(&file);
                    logo.issues.insert(device.id.clone(), issue);
                }
            }
        }
        Ok(())
    }

    /// Uses an image of the owner's choice for a menu or system image slot,
    /// rendered for every device.
    pub fn set_image(&self, slot: &str, path: &Path) -> Outcome<()> {
        check_slot(slot)?;
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        let bytes = read_limited(path, bootlogo::MAX_SOURCE_BYTES)?;
        bootlogo::decode(&bytes)?;
        let extension = image_extension(path)?;
        let source_name = path.file_name().and_then(|name| name.to_str()).unwrap_or("image").to_owned();
        if slot.starts_with("menu/") {
            self.save_image(&mut manifest, &bytes, &extension, &source_name)?;
        }
        self.place_image(&mut manifest, slot, &bytes, &extension, source_name)
    }

    /// Uses a saved menu image for a menu image slot.
    pub fn use_saved_image(&self, slot: &str, id: &str) -> Outcome<()> {
        check_slot(slot)?;
        if !slot.starts_with("menu/") {
            return Err("Saved images are for the menu images.".into());
        }
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        let saved = manifest.saved_images.iter().find(|image| image.id == id).cloned().ok_or("That saved image is no longer in the kit.")?;
        let bytes = read_limited(&self.path(&format!("saved/{id}/{}", saved.source_file)), bootlogo::MAX_SOURCE_BYTES)?;
        let extension = saved.source_file.rsplit('.').next().unwrap_or("png").to_owned();
        self.place_image(&mut manifest, slot, &bytes, &extension, saved.source_name)
    }

    /// Removes a saved menu image. Menu images already using it keep their own copy.
    pub fn remove_saved_image(&self, id: &str) -> Outcome<()> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        let before = manifest.saved_images.len();
        manifest.saved_images.retain(|image| image.id != id);
        if manifest.saved_images.len() == before {
            return Err("That saved image is no longer in the kit.".into());
        }
        self.save_manifest(&manifest)?;
        let _ = fs::remove_dir_all(self.path(&format!("saved/{id}")));
        Ok(())
    }

    /// Keeps a copy of a chosen menu image in `saved/<id>/` unless the same file is already kept.
    fn save_image(&self, manifest: &mut Manifest, bytes: &[u8], extension: &str, source_name: &str) -> Outcome<()> {
        let digest: String = Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect();
        if manifest.saved_images.iter().any(|image| image.digest == digest) {
            return Ok(());
        }
        let id = uuid::Uuid::new_v4().to_string();
        let staging = Staging::new(&self.root)?;
        let part = staging.part("saved")?;
        let source_file = format!("source.{extension}");
        fs::write(part.join(&source_file), bytes).map_err(describe)?;
        fs::write(part.join("thumb.png"), bootlogo::thumbnail(&bootlogo::decode(bytes)?)?).map_err(describe)?;
        fs::create_dir_all(self.path("saved")).map_err(describe)?;
        staging.publish_as(&[("saved", &format!("saved/{id}"))])?;
        manifest.saved_images.push(SavedImage { id, source_name: source_name.to_owned(), source_file, digest, added_at: now_utc() });
        Ok(())
    }

    /// Renders an image into a slot and records it.
    fn place_image(&self, manifest: &mut Manifest, slot: &str, bytes: &[u8], extension: &str, source_name: String) -> Outcome<()> {
        let staging = Staging::new(&self.root)?;
        let part = staging.part("image")?;
        let source_file = format!("source.{extension}");
        let image = CustomImage { source_file: source_file.clone(), source_name, flipped: false, added_at: now_utc() };
        fs::write(part.join(&source_file), bytes).map_err(describe)?;
        render_image(&part, &image)?;
        fs::create_dir_all(self.path("images")).map_err(describe)?;
        staging.publish_as(&[("image", &slot_dir(slot))])?;
        manifest.images.insert(slot.to_owned(), image);
        self.save_manifest(manifest)
    }

    /// Turns a chosen image 180° (or back) and renders it again.
    pub fn flip_image(&self, slot: &str) -> Outcome<()> {
        check_slot(slot)?;
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        let image = manifest.images.get_mut(slot).ok_or("Choose an image for it first.")?;
        image.flipped = !image.flipped;
        render_image(&self.path(&slot_dir(slot)), image)?;
        self.save_manifest(&manifest)
    }

    /// Goes back to the imported or bundled image.
    pub fn reset_image(&self, slot: &str) -> Outcome<()> {
        check_slot(slot)?;
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        if manifest.images.remove(slot).is_none() {
            return Err("That image is already the default.".into());
        }
        self.save_manifest(&manifest)?;
        let _ = fs::remove_dir_all(self.path(&slot_dir(slot)));
        Ok(())
    }

    /// The owner's chosen image for a slot, rendered for a device.
    pub(crate) fn custom_image(&self, manifest: &Manifest, slot: &str, device: &super::Device) -> Option<PathBuf> {
        manifest.images.get(slot)?;
        let path = self.path(&format!("{}/{}.png", slot_dir(slot), device.id));
        path.is_file().then_some(path)
    }

    fn local_image(&self, part: &str, name: &str) -> Option<PathBuf> {
        let base = self.path("local-defaults");
        let dir = base.join(part);
        let file = dir.join(name);
        if !is_dir(&base).ok()? || !is_dir(&dir).ok()? || !is_file(&file).ok()? { return None; }
        let bytes = read_limited(&file, bootlogo::MAX_SOURCE_BYTES).ok()?;
        if image::guess_format(&bytes).ok()? != image::ImageFormat::Png { return None; }
        bootlogo::decode(&bytes).ok()?;
        Some(file)
    }

    /// The same resolver drives previews, Reset and card installation.
    pub(crate) fn system_default(&self, name: &str) -> Option<(&'static str, PathBuf)> {
        let file = format!("{name}.png");
        if let Some(local) = self.local_image("systems", &file) { return Some(("local", local)); }
        let bundled = self.path(&format!("defaults/systems/{file}"));
        bundled.is_file().then_some(("default", bundled))
    }

    /// Imported menu artwork takes precedence over migrated and generic defaults.
    pub(crate) fn imported_menu_file(&self, name: &str) -> Option<(&'static str, PathBuf)> {
        let folder = self.path(&format!("assets/menu/{name}"));
        if folder.is_file() {
            return Some(("folder", folder));
        }
        if let Some(local) = self.local_image("menu", name) { return Some(("local", local)); }
        let bundled = self.path(&format!("defaults/menu/{name}"));
        bundled.is_file().then_some(("default", bundled))
    }

    /// A bundled file in `defaults/<part>/` whose name has the display key `key`.
    pub(crate) fn default_file(&self, part: &str, key: &str, extension: &str) -> Option<PathBuf> {
        let dir = self.path(&format!("defaults/{part}"));
        files(&dir).ok()?.into_iter().find_map(|(name, path)| {
            let stem = name.strip_suffix(&format!(".{extension}"))?;
            (display_key(stem) == key).then_some(path)
        })
    }

    /// A layout folder's `map.txt`: the owner's upload, else the bundled one.
    pub(crate) fn map_file(&self, manifest: &Manifest, key: &str) -> Option<(PathBuf, &'static str)> {
        if manifest.maps.contains_key(key) {
            let custom = self.path(&format!("custom/maps/{key}.txt"));
            if custom.is_file() {
                return Some((custom, "custom"));
            }
        }
        self.default_file("maps", key, "txt").map(|path| (path, "default"))
    }

    /// Uses an uploaded `map.txt` for a layout folder.
    pub fn set_map(&self, key: &str, path: &Path) -> Outcome<()> {
        layout_folder(key)?;
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        let bytes = read_limited(path, MAX_TEXT_BYTES)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| "A map.txt file must be UTF-8 text.".to_owned())?;
        if text.contains('\0') || !text.lines().any(|line| line.contains('\t')) {
            return Err("This does not look like a map.txt file: each line is a ROM file name, a tab, then the name to show.".into());
        }
        fs::create_dir_all(self.path("custom/maps")).map_err(describe)?;
        write_replacing(&self.path(&format!("custom/maps/{key}.txt")), &bytes)?;
        let source_name = path.file_name().and_then(|name| name.to_str()).unwrap_or("map.txt").to_owned();
        manifest.maps.insert(key.to_owned(), CustomFile { source_name, added_at: now_utc() });
        self.save_manifest(&manifest)
    }

    /// Goes back to the bundled `map.txt` (or none).
    pub fn reset_map(&self, key: &str) -> Outcome<()> {
        layout_folder(key)?;
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        if manifest.maps.remove(key).is_none() {
            return Err("That map.txt is already the default.".into());
        }
        self.save_manifest(&manifest)?;
        let _ = fs::remove_file(self.path(&format!("custom/maps/{key}.txt")));
        Ok(())
    }

    /// Saves a copy of a layout folder's `map.txt` in `folder` as
    /// `<display name> map.txt`, never replacing a file.
    pub fn export_map(&self, key: &str, folder: &Path) -> Outcome<PathBuf> {
        let layout = layout_folder(key)?;
        let manifest = self.prepared()?;
        let (source, _) = self.map_file(&manifest, key).ok_or("This folder has no map.txt yet.")?;
        if !is_dir(folder)? {
            return Err("Choose a folder to save the map.txt in.".into());
        }
        let target = folder.join(format!("{} map.txt", layout.name));
        let bytes = read_limited(&source, MAX_TEXT_BYTES)?;
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&target).map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                format!("{} already exists. Choose another folder or remove it first.", target.display())
            } else {
                describe(error)
            }
        })?;
        std::io::Write::write_all(&mut file, &bytes).map_err(describe)?;
        Ok(target)
    }

    /// Tools to put on cards besides the release's: bundled ones, each replaced
    /// by the owner's loaded copy when there is one.
    pub(crate) fn extra_paks(&self, manifest: &Manifest, platform: &str) -> Vec<(String, PathBuf)> {
        let mut found: Vec<(String, PathBuf)> = Vec::new();
        for part in ["defaults/paks", "custom/paks"] {
            let dir = self.path(&format!("{part}/{platform}"));
            for entry in dirs(&dir).unwrap_or_default() {
                let Some(name) = entry.strip_suffix(".pak") else { continue };
                if part == "custom/paks" && !manifest.paks.contains_key(&format!("{platform}/{name}")) {
                    continue;
                }
                found.retain(|(existing, _)| existing != name);
                found.push((name.to_owned(), dir.join(&entry)));
            }
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found
    }

    /// Replaces a tool in the kit with a newer copy from a `.pak` folder.
    pub fn set_pak(&self, platform: &str, name: &str, folder: &Path) -> Outcome<()> {
        check_platform(platform)?;
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        if !self.extra_paks(&manifest, platform).iter().any(|(existing, _)| existing == name) {
            return Err("That tool is not in the kit.".into());
        }
        self.store_pak(&mut manifest, platform, name, folder)
    }

    /// Adds a tool the release does not include from its `<Name>.pak` folder.
    /// Returns the tool's name.
    pub fn add_pak(&self, platform: &str, folder: &Path) -> Outcome<String> {
        check_platform(platform)?;
        let folder_name = folder.file_name().and_then(|name| name.to_str()).unwrap_or("");
        let name = folder_name
            .strip_suffix(".pak")
            .ok_or("Choose the tool's .pak folder.")?
            .to_owned();
        let usable = !name.is_empty()
            && name.len() <= 64
            && !name.starts_with('.')
            && name.trim() == name
            && !name.chars().any(|c| c.is_control() || "<>:\"/\\|?*".contains(c));
        if !usable {
            return Err(format!("{folder_name} is not usable as a tool folder name."));
        }
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        if manifest.releases.iter().any(|release| release.stock_tools.get(platform).is_some_and(|tools| tools.contains(&name))) {
            return Err(format!("{name} comes with MinUI; Install MinUI already puts it on cards."));
        }
        if self.extra_paks(&manifest, platform).iter().any(|(existing, _)| existing == &name) {
            return Err(format!("{name} is already in the kit. Use Load new version… to replace it."));
        }
        self.store_pak(&mut manifest, platform, &name, folder)?;
        Ok(name)
    }

    /// Copies a `.pak` folder into `custom/paks/<platform>/<name>.pak` and records it.
    fn store_pak(&self, manifest: &mut Manifest, platform: &str, name: &str, folder: &Path) -> Outcome<()> {
        if !is_dir(folder)? || !is_file(&folder.join("launch.sh"))? {
            return Err(format!("Choose the {name}.pak folder: it must contain launch.sh."));
        }
        if tree_size(folder)? > MAX_PAK_BYTES {
            return Err(format!("That folder is larger than {} MB; choose the {name}.pak folder itself.", MAX_PAK_BYTES / (1024 * 1024)));
        }
        let staging = Staging::new(&self.root)?;
        let part = staging.part("pak")?;
        copy_tree(folder, &part, true)?;
        fs::create_dir_all(self.path(&format!("custom/paks/{platform}"))).map_err(describe)?;
        staging.publish_as(&[("pak", &format!("custom/paks/{platform}/{name}.pak"))])?;
        let source_name = folder.file_name().and_then(|name| name.to_str()).unwrap_or(name).to_owned();
        manifest.paks.insert(format!("{platform}/{name}"), CustomFile { source_name, added_at: now_utc() });
        self.save_manifest(manifest)
    }

    /// Goes back to the bundled copy of a tool, or removes a tool the owner added.
    pub fn reset_pak(&self, platform: &str, name: &str) -> Outcome<()> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.load()?;
        if manifest.paks.remove(&format!("{platform}/{name}")).is_none() {
            return Err("That tool is already the bundled copy.".into());
        }
        self.save_manifest(&manifest)?;
        let _ = fs::remove_dir_all(self.path(&format!("custom/paks/{platform}/{name}.pak")));
        Ok(())
    }
}

fn check_platform(platform: &str) -> Outcome<()> {
    if platforms().iter().any(|device| device.platform == platform) { Ok(()) } else { Err("Choose a supported MinUI platform.".into()) }
}

/// A release version used as a folder name, such as `MinUI-20251127-1`.
fn safe_version(version: &str) -> Outcome<()> {
    let usable = !version.is_empty()
        && version.len() <= 64
        && !version.starts_with('.')
        && version.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if usable { Ok(()) } else { Err(format!("The MinUI release version {version:?} is not usable as a folder name.")) }
}

/// Checks an image slot: `menu/<Collections.png|Recently Played.png>` or `system/<layout key>`.
pub(crate) fn check_slot(slot: &str) -> Outcome<()> {
    let valid = match slot.split_once('/') {
        Some(("menu", name)) => MENU_IMAGES.contains(&name),
        Some(("system", key)) => layout_folder(key).is_ok(),
        _ => false,
    };
    if valid { Ok(()) } else { Err("That image is not one ROMnomicon places on a card.".into()) }
}

/// `images/menu-collections`, `images/system-game-boy`.
fn slot_dir(slot: &str) -> String {
    let flat: String = slot
        .trim_end_matches(".png")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    format!("images/{flat}")
}

fn image_extension(path: &Path) -> Outcome<String> {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_lowercase)
        .filter(|ext| matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp"))
        .ok_or_else(|| "Use a PNG, JPEG or WebP image.".to_owned())
}

/// Renders a chosen image in `dir`: a preview and one PNG per device, fitted to
/// the device's screen.
fn render_image(dir: &Path, image: &CustomImage) -> Outcome<()> {
    let source = read_limited(&dir.join(&image.source_file), bootlogo::MAX_SOURCE_BYTES)?;
    let decoded = bootlogo::decode(&source)?;
    let upright = if image.flipped { bootlogo::rotate(decoded, 180) } else { decoded };
    fs::write(dir.join("thumb.png"), bootlogo::thumbnail(&upright)?).map_err(describe)?;
    for device in &config().devices {
        let bytes = bootlogo::menu_image(&upright, device.boot_logo.width, device.boot_logo.height)?;
        fs::write(dir.join(format!("{}.png", device.id)), bytes).map_err(describe)?;
    }
    Ok(())
}

/// A small preview of an imported image, or nothing if it cannot be read.
fn preview_of(path: &Path) -> Option<Vec<u8>> {
    let bytes = read_limited(path, bootlogo::MAX_SOURCE_BYTES).ok()?;
    bootlogo::thumbnail(&bootlogo::decode(&bytes).ok()?).ok()
}

/// Writes a file through a temporary file in the same folder.
fn write_replacing(path: &Path, bytes: &[u8]) -> Outcome<()> {
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("file");
    let temp = path.with_file_name(format!(".{name}.{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&temp, bytes).map_err(describe)?;
    fs::rename(&temp, path).map_err(|error| {
        let _ = fs::remove_file(&temp);
        describe(error)
    })
}

/// The total size of the files below a folder; links are refused.
fn tree_size(dir: &Path) -> Outcome<u64> {
    let mut total = 0;
    for (name, meta) in entries(dir)? {
        total += if meta.is_dir() { tree_size(&dir.join(name))? } else { meta.len() };
    }
    Ok(total)
}

/// The newest `MinUI-<version>-base` folder and its matching `-extras` folder.
fn release_folders(folder: &Path) -> Outcome<(PathBuf, PathBuf)> {
    if !is_dir(folder)? {
        return Err("Choose the folder that contains your MinUI release folders.".into());
    }
    let base = dirs(folder)?
        .into_iter()
        .filter(|name| name.starts_with("MinUI-") && name.ends_with("-base"))
        .max()
        .ok_or("No MinUI-<version>-base folder was found. Unzip the MinUI base release into this folder first.")?;
    let version = base.trim_end_matches("-base");
    let extras = format!("{version}-extras");
    let base = folder.join(&base);
    let extras = folder.join(&extras);
    if !is_dir(&extras)? {
        return Err(format!("{version}-extras was not found next to the base release. Unzip the extras release too."));
    }
    if !is_file(&base.join("MinUI.zip"))? {
        return Err("The base release has no MinUI.zip.".into());
    }
    for device in &config().devices {
        if !is_dir(&base.join(&device.bootstrap))? {
            return Err(format!("The base release has no {} folder for the {}.", device.bootstrap, device.label));
        }
    }
    Ok((base, extras))
}

/// The version in `.system/version.txt` and the cores of the stock emulator paks inside MinUI.zip.
#[allow(clippy::type_complexity)]
fn zip_cores(path: &Path) -> Outcome<(Option<String>, BTreeMap<String, BTreeMap<String, String>>)> {
    let file = open_regular_file(path)?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| format!("MinUI.zip is unreadable: {error}"))?;
    let mut version = None;
    let mut cores: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(describe)?;
        let name = entry.name().to_owned();
        if name == ".system/version.txt" {
            let mut text = String::new();
            (&mut entry).take(4096).read_to_string(&mut text).map_err(describe)?;
            version = text.lines().next().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned);
            continue;
        }
        let Some(rest) = name.strip_prefix(".system/") else { continue };
        let Some((platform, pak)) = rest.split_once("/paks/Emus/") else { continue };
        let Some(tag) = pak.strip_suffix(".pak/launch.sh") else { continue };
        let mut text = String::new();
        (&mut entry).take(MAX_TEXT_BYTES).read_to_string(&mut text).map_err(describe)?;
        if let Some(core) = emu_exe(&text) {
            cores.entry(platform.to_owned()).or_default().insert(tag.to_owned(), core);
        }
    }
    Ok((version, cores))
}

/// Cores of the extras emulator paks in `Emus/<platform>`.
fn pak_cores(emus: &Path) -> Outcome<BTreeMap<String, String>> {
    let mut cores = BTreeMap::new();
    if !is_dir(emus)? {
        return Ok(cores);
    }
    for entry in dirs(emus)? {
        let Some(tag) = entry.strip_suffix(".pak") else { continue };
        let launch = emus.join(&entry).join("launch.sh");
        if is_file(&launch)? {
            let text = String::from_utf8_lossy(&read_limited(&launch, MAX_TEXT_BYTES)?).into_owned();
            if let Some(core) = emu_exe(&text) {
                cores.insert(tag.to_owned(), core);
            }
        }
    }
    Ok(cores)
}

/// The `EMU_EXE=` value of a MinUI emulator pak's `launch.sh`.
fn emu_exe(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix("EMU_EXE="))
        .map(|value| value.trim().trim_matches(['"', '\'']).to_owned())
        .filter(|value| !value.is_empty() && value.chars().all(|c| c.is_ascii_alphanumeric() || "_-.".contains(c)))
}

fn tool_names(tools: &Path) -> Outcome<Vec<String>> {
    if !is_dir(tools)? {
        return Ok(Vec::new());
    }
    Ok(dirs(tools)?.iter().filter_map(|entry| tool_name(entry).map(|(name, _)| name.to_owned())).collect())
}

/// A staging folder whose parts replace the kit's parts of the same name.
struct Staging {
    root: PathBuf,
    dir: PathBuf,
}

impl Staging {
    fn new(root: &Path) -> Outcome<Self> {
        fs::create_dir_all(root).map_err(describe)?;
        let dir = root.join(format!(".staging-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).map_err(describe)?;
        Ok(Self { root: root.to_owned(), dir })
    }

    fn part(&self, name: &str) -> Outcome<PathBuf> {
        let path = self.dir.join(name);
        fs::create_dir(&path).map_err(describe)?;
        Ok(path)
    }

    fn publish(&self, parts: &[&str]) -> Outcome<()> {
        let pairs: Vec<(&str, &str)> = parts.iter().map(|part| (*part, *part)).collect();
        self.publish_as(&pairs)
    }

    /// Replaces each kit path `target` (relative, `/`-separated) with the staged `part`.
    fn publish_as(&self, parts: &[(&str, &str)]) -> Outcome<()> {
        for (part, target) in parts {
            let target = target.split('/').fold(self.root.clone(), |path, piece| path.join(piece));
            let old = self.root.join(format!(".old-{}", uuid::Uuid::new_v4()));
            let had_old = target.exists();
            if had_old {
                fs::rename(&target, &old).map_err(describe)?;
            }
            if let Err(error) = fs::rename(self.dir.join(part), &target) {
                if had_old {
                    let _ = fs::rename(&old, &target);
                }
                return Err(describe(error));
            }
            if had_old {
                let _ = fs::remove_dir_all(&old);
            }
        }
        Ok(())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn metadata(path: &Path) -> Outcome<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) if is_link(&meta) => Err(format!("{}: {}", path.display(), crate::native::LINK_SKIPPED)),
        Ok(meta) => Ok(Some(meta)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {}", path.display(), describe(error))),
    }
}

fn is_dir(path: &Path) -> Outcome<bool> {
    Ok(metadata(path)?.is_some_and(|meta| meta.is_dir()))
}

fn is_file(path: &Path) -> Outcome<bool> {
    Ok(metadata(path)?.is_some_and(|meta| meta.is_file()))
}

fn entries(dir: &Path) -> Outcome<Vec<(String, fs::Metadata)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).map_err(|error| format!("{}: {}", dir.display(), describe(error)))? {
        let entry = entry.map_err(describe)?;
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else { continue };
        let Some(meta) = metadata(&entry.path())? else { continue };
        found.push((name, meta));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(found)
}

fn dirs(dir: &Path) -> Outcome<Vec<String>> {
    Ok(entries(dir)?.into_iter().filter(|(_, meta)| meta.is_dir()).map(|(name, _)| name).collect())
}

fn files(dir: &Path) -> Outcome<Vec<(String, PathBuf)>> {
    Ok(entries(dir)?
        .into_iter()
        .filter(|(_, meta)| meta.is_file())
        .map(|(name, _)| {
            let path = dir.join(&name);
            (name, path)
        })
        .collect())
}

fn open_regular_file(path: &Path) -> Outcome<fs::File> {
    match metadata(path)? {
        Some(meta) if meta.is_file() => fs::File::open(path).map_err(|error| format!("{}: {}", path.display(), describe(error))),
        _ => Err(format!("{} is missing.", path.display())),
    }
}

fn read_limited(path: &Path, limit: u64) -> Outcome<Vec<u8>> {
    let file = open_regular_file(path)?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).map_err(describe)?;
    if bytes.len() as u64 > limit {
        return Err(format!("{} is larger than expected.", path.display()));
    }
    Ok(bytes)
}

fn copy_file(from: &Path, to: &Path, required: bool) -> Outcome<()> {
    if !is_file(from)? {
        return if required { Err(format!("{} is missing.", from.display())) } else { Ok(()) };
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(describe)?;
    }
    fs::copy(from, to).map(|_| ()).map_err(|error| format!("{}: {}", from.display(), describe(error)))
}

/// Copies a folder tree, merging into `to` and keeping files already there.
/// Links and reparse points are refused.
fn copy_tree(from: &Path, to: &Path, required: bool) -> Outcome<()> {
    if !is_dir(from)? {
        return if required { Err(format!("{} is missing.", from.display())) } else { Ok(()) };
    }
    fs::create_dir_all(to).map_err(describe)?;
    for (name, meta) in entries(from)? {
        if meta.is_dir() {
            copy_tree(&from.join(&name), &to.join(&name), true)?;
        } else if meta.is_file() && !to.join(&name).exists() {
            copy_file(&from.join(&name), &to.join(&name), true)?;
        }
    }
    Ok(())
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if index <= chunk.len() {
                out.push(TABLE[((n >> shift) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::tests::windows::{fixture, put};
    use std::io::Write;

    pub(crate) fn launch(core: &str) -> Vec<u8> {
        format!("#!/bin/sh\n\nEMU_EXE={core}\n\n###\n").into_bytes()
    }

    fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            writer.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            writer.write_all(bytes).unwrap();
        }
        writer.finish().unwrap().into_inner()
    }

    /// A synthetic owner folder shaped like `MinUI/`.
    pub(crate) fn owner_folder(root: &Path) {
        owner_folder_version(root, "MinUI-20990101-1");
    }

    pub(crate) fn owner_folder_version(root: &Path, version: &str) {
        let gb = launch("gambatte");
        let gba = launch("gpsp");
        let version_txt = format!("{version}\nabc");
        let archive = zip(&[
            (".system/version.txt", version_txt.as_bytes()),
            (".system/miyoomini/paks/Emus/GB.pak/launch.sh", &gb),
            (".system/miyoomini/paks/Emus/GBC.pak/launch.sh", &gb),
            (".system/miyoomini/paks/Emus/GBA.pak/launch.sh", &gba),
            (".system/my282/paks/Emus/GB.pak/launch.sh", &gb),
            (".system/my282/paks/Emus/GBA.pak/launch.sh", &gba),
        ]);
        let base = format!("{version}-base");
        let extras = format!("{version}-extras");
        put(root, &format!("{base}/MinUI.zip"), &archive);
        put(root, &format!("{base}/README.txt"), b"readme");
        put(root, &format!("{base}/miyoo354/app/.tmp_update/updater"), b"plus");
        put(root, &format!("{base}/miyoo285/app/.tmp_update/updater"), b"flip");
        put(root, &format!("{base}/trimui/app/x"), b"other device");
        put(root, &format!("{base}/Bios/GB/.keep"), b"");
        put(root, &format!("{base}/Roms/Game Boy (GB)/.keep"), b"");
        put(root, &format!("{extras}/Emus/miyoomini/GG.pak/launch.sh"), &launch("picodrive"));
        put(root, &format!("{extras}/Emus/my282/GG.pak/launch.sh"), &launch("picodrive"));
        put(root, &format!("{extras}/Emus/rg35xx/GG.pak/launch.sh"), &launch("picodrive"));
        for tool in ["Clock", "Input", "Files", "Bootlogo", "Toggle 560p"] {
            put(root, &format!("{extras}/Tools/miyoomini/{tool}.pak/launch.sh"), b"#!/bin/sh");
        }
        put(root, &format!("{extras}/Tools/miyoomini/Bootlogo.pak/logowrite.elf"), b"elf");
        put(root, &format!("{extras}/Tools/my282/Clock.pak/launch.sh"), b"#!/bin/sh");
        put(root, &format!("{extras}/Tools/my282/Bootlogo.pak/bootlogo.bmp"), b"stock");
        put(root, "Collections/Marios.txt", b"\xEF\xBB\xBF/Roms/01) Game Boy (MGBA)/Mario.gb\r\n/Roms/06) NES (FC)/SMB.nes\r\n");
        put(root, "Collections/Final Fantasies.txt", b"/Roms/07) SNES (SUPA)/FF.sfc\r\n");
        put(root, "Collections/Empty.txt", b"");
        put(root, "images/Collections/.res/marios.txt.png", b"mario image");
        put(root, "images/Collections/.res/FinalFantasies.txt.png", b"ff image");
        put(root, "images/Collections/.res/Orphan.txt.png", b"orphan");
        put(root, "images/Collections.png", b"collections");
        put(root, "images/miyoomini.png", b"tools image");
        put(root, "images/systems/396w@3x/gb@396.png", b"generic gb");
        put(root, "images/systems/396w@3x/sfc@396.png", b"generic sfc");
    }

    pub(crate) fn imported_kit(temp: &Path) -> Kit {
        let owner = temp.join("owner");
        owner_folder(&owner);
        let kit = Kit::new(&temp.join("appdata"));
        kit.import_folder(&owner).unwrap();
        kit
    }

    /// A bundled default, as built into the app.
    pub(crate) fn bundled(relative: &str) -> &'static [u8] {
        embedded::FILES.iter().find(|(path, _)| *path == relative).unwrap_or_else(|| panic!("{relative} is not bundled")).1
    }

    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(width, height, |x, y| image::Rgba([(x % 256) as u8, (y % 256) as u8, 40, 128])))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        png.into_inner()
    }

    #[test]
    fn imports_the_release_collections_and_images() {
        let (temp, owner, _) = fixture();
        owner_folder(&owner);
        let kit = Kit::new(&temp.path().join("appdata"));
        let summary = kit.import_folder(&owner).unwrap();
        assert_eq!(summary.imported[0], "MinUI release MinUI-20990101-1");
        assert!(summary.skipped.iter().any(|line| line.contains("Empty.txt")));
        assert!(summary.skipped.iter().any(|line| line.contains("Orphan.txt.png")));
        let manifest = kit.manifest().unwrap();
        assert_eq!(manifest.default_release.as_deref(), Some("MinUI-20990101-1"));
        let release = manifest.release().unwrap();
        assert_eq!(release.cores["miyoomini"]["GB"], "gambatte");
        assert_eq!(release.cores["miyoomini"]["GBA"], "gpsp");
        assert_eq!(release.cores["miyoomini"]["GG"], "picodrive");
        // The Mini Plus and Mini Flip share miyoomini; other platforms (my282 is the A30) are left out.
        assert_eq!(release.cores.keys().collect::<Vec<_>>(), ["miyoomini"]);
        assert_eq!(release.stock_tools["miyoomini"], ["Bootlogo", "Clock", "Files", "Input", "Toggle 560p"]);
        let root = "releases/MinUI-20990101-1";
        assert!(kit.path(&format!("{root}/miyoo354/app/.tmp_update/updater")).is_file());
        assert!(kit.path(&format!("{root}/miyoo285/app/.tmp_update/updater")).is_file());
        for absent in ["Emus/my282", "Tools/my282", "trimui", "Roms", "Emus/rg35xx"] {
            assert!(!kit.path(&format!("{root}/{absent}")).exists(), "{absent}");
        }
        assert_eq!(
            fs::read_to_string(kit.path("assets/Collections/Marios.txt")).unwrap(),
            "/Roms/01) Game Boy (MGBA)/Mario.gb\n/Roms/06) NES (FC)/SMB.nes\n"
        );
        assert_eq!(fs::read(kit.path("assets/Collections/.res/Marios.txt.png")).unwrap(), b"mario image");
        assert_eq!(fs::read(kit.path("assets/Collections/.res/Final Fantasies.txt.png")).unwrap(), b"ff image");
        assert_eq!(fs::read(kit.path("assets/tools/miyoomini.png")).unwrap(), b"tools image");
        assert_eq!(fs::read(kit.path("assets/generic/sfc.png")).unwrap(), b"generic sfc");
        // A repeated import replaces the previous kit parts.
        kit.import_folder(&owner).unwrap();
        assert_eq!(kit.manifest().unwrap().releases.len(), 1);
        assert!(!kit.path("local-defaults").exists(), "generic cache never becomes a personal default");
        assert!(!fs::read_dir(kit.path("")).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with('.')));
    }

    #[test]
    fn a_new_release_becomes_the_default_and_an_older_one_can_be_chosen() {
        let (temp, owner, newer) = fixture();
        owner_folder(&owner);
        owner_folder_version(&newer, "MinUI-20990202-1");
        let kit = Kit::new(&temp.path().join("appdata"));
        kit.import_folder(&owner).unwrap();
        kit.import_folder(&newer).unwrap();
        let status = kit.status().unwrap();
        assert_eq!(status.releases.iter().map(|release| release.version.as_str()).collect::<Vec<_>>(), ["MinUI-20990101-1", "MinUI-20990202-1"]);
        assert_eq!(status.release.unwrap().version, "MinUI-20990202-1");
        kit.set_default_release("MinUI-20990101-1").unwrap();
        assert_eq!(kit.manifest().unwrap().release().unwrap().version, "MinUI-20990101-1");
        assert!(kit.set_default_release("MinUI-1").is_err());
        assert!(kit.path("releases/MinUI-20990202-1/MinUI.zip").is_file());
    }

    #[test]
    fn an_older_kit_release_moves_into_releases() {
        let (temp, _, _) = fixture();
        let kit = imported_kit(temp.path());
        let mut manifest = kit.manifest().unwrap();
        manifest.release = manifest.releases.pop();
        manifest.default_release = None;
        kit.save_manifest(&manifest).unwrap();
        fs::rename(kit.path("releases/MinUI-20990101-1"), kit.path("release")).unwrap();

        let manifest = kit.prepared().unwrap();
        assert!(manifest.release.is_none());
        assert_eq!(manifest.default_release.as_deref(), Some("MinUI-20990101-1"));
        assert_eq!(manifest.releases.len(), 1);
        assert!(kit.path("releases/MinUI-20990101-1/MinUI.zip").is_file());
        assert!(!kit.path("release").exists());
    }

    #[test]
    fn artwork_survives_rebuilding_the_cache_and_reopening_the_kit() {
        let (temp, folder, _) = fixture();
        let app = temp.path().join("appdata");
        let kit = imported_kit(temp.path());
        let local = png(231, 157);
        put(&app, "minui-kit/local-defaults/systems/Game Boy.png", &local);
        put(&folder, "source.png", &png(95, 64));
        kit.set_image("system/game boy", &folder.join("source.png")).unwrap();
        kit.set_image("menu/Recently Played.png", &folder.join("source.png")).unwrap();
        kit.add_logos(&[folder.join("source.png"), folder.join("source.png")]).unwrap();
        let id = kit.status().unwrap().logos[1].id.clone();
        kit.select_logo(&id).unwrap();
        assert!(kit.select_logo("missing").is_err());
        let before = fs::read(kit.path(MANIFEST)).unwrap();
        fs::write(kit.path("defaults/.stamp"), "old build").unwrap();
        let kit = Kit::new(&app);
        let status = kit.status().unwrap();
        assert_eq!(fs::read(kit.path(MANIFEST)).unwrap(), before);
        assert_eq!(status.selected_logo_id.as_ref(), Some(&id));
        assert_eq!(status.saved_images.len(), 1);
        assert_eq!(status.menu[1].source, "custom");
        assert_eq!(status.systems[0].source, "custom");
        kit.reset_image("system/game boy").unwrap();
        assert_eq!(kit.status().unwrap().systems[0].source, "local");
        assert_eq!(fs::read(kit.system_default("Game Boy").unwrap().1).unwrap(), local);
        kit.remove_logo(&id).unwrap();
        assert!(kit.status().unwrap().selected_logo_id.is_none());
        let owner = temp.path().join("owner");
        fs::remove_file(owner.join("images/Collections.png")).unwrap();
        kit.import_folder(&owner).unwrap();
        let status = kit.status().unwrap();
        assert_eq!(status.menu[0].source, "folder");
        assert_eq!(status.menu[1].source, "custom");
        assert_eq!(status.systems[0].source, "local");
    }

    #[test]
    fn migration_copies_only_recognized_artwork_and_never_replaces_a_local_default() {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("appdata");
        let kit = Kit::new(&app);
        let (known, mine) = (png(61, 40), png(33, 20));
        let legacy: BTreeMap<String, String> = ["systems/Game Boy.png", "systems/NES.png", "systems/SNES.png", "menu/Recently Played.png"]
            .iter()
            .map(|name| ((*name).to_owned(), format!("{:x}", Sha256::digest(&known))))
            .collect();
        kit.migrate_art(&legacy).unwrap();
        assert!(!kit.path("local-defaults").exists(), "nothing to migrate on a fresh install");
        put(&app, "minui-kit/defaults/systems/Game Boy.png", &known);
        put(&app, "minui-kit/defaults/systems/NES.png", &known);
        put(&app, "minui-kit/defaults/systems/SNES.png", bundled("systems/SNES.png"));
        put(&app, "minui-kit/defaults/menu/Recently Played.png", &known);
        put(&app, "minui-kit/local-defaults/systems/NES.png", &mine);
        for _ in 0..2 {
            kit.migrate_art(&legacy).unwrap();
            assert_eq!(fs::read(kit.path("local-defaults/systems/Game Boy.png")).unwrap(), known);
            assert_eq!(fs::read(kit.path("local-defaults/systems/NES.png")).unwrap(), mine);
            assert_eq!(fs::read(kit.path("local-defaults/menu/Recently Played.png")).unwrap(), known);
            assert!(!kit.path("local-defaults/systems/SNES.png").exists());
            assert_eq!(fs::read_dir(kit.path("local-defaults/systems")).unwrap().count(), 2, "no temporary files remain");
        }
        // Opening the kit refreshes the cache and leaves the local defaults alone.
        let status = kit.status().unwrap();
        assert_eq!(fs::read(kit.path("defaults/systems/Game Boy.png")).unwrap(), bundled("systems/Game Boy.png"));
        assert_eq!(status.systems.iter().filter(|image| image.source == "local").count(), 2);
        assert_eq!(status.menu[1].source, "local");
    }

    #[test]
    fn bundled_defaults_are_written_and_kept_current() {
        let (temp, _, _) = fixture();
        let kit = Kit::new(&temp.path().join("appdata"));
        let status = kit.status().unwrap();
        assert!(status.release.is_none());
        assert!(status.selected_logo_id.is_none() && status.logos.is_empty() && status.saved_images.is_empty());
        assert!(!kit.path("local-defaults").exists());
        assert_eq!(fs::read(kit.path("defaults/maps/NES.txt")).unwrap(), bundled("maps/NES.txt"));
        assert!(!kit.path("defaults/README.md").exists());

        let map = |status: &KitStatus, key: &str| status.maps.iter().find(|map| map.key == key).map(|map| (map.source, map.entries)).unwrap();
        assert_eq!(map(&status, "nes").0, "default");
        assert!(map(&status, "nes").1 > 0);
        assert_eq!(map(&status, "game boy"), ("none", 0));
        assert_eq!(status.systems.len(), config().folders.len());
        assert!(status.systems.iter().all(|system| system.source == "default" && system.thumbnail.is_some()), "{:#?}", status.systems);
        assert!(status.menu.iter().all(|image| image.source == "default"));
        assert!(status.paks.is_empty(), "no extra tools are bundled at present");

        // A changed or damaged copy is written again.
        fs::write(kit.path("defaults/.stamp"), "older").unwrap();
        fs::remove_file(kit.path("defaults/maps/NES.txt")).unwrap();
        kit.status().unwrap();
        assert_eq!(fs::read(kit.path("defaults/maps/NES.txt")).unwrap(), bundled("maps/NES.txt"));
        assert!(!fs::read_dir(kit.path("")).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with('.')));
    }

    #[test]
    fn map_files_can_be_uploaded_saved_and_reset() {
        let (temp, folder, saved) = fixture();
        let kit = Kit::new(&temp.path().join("appdata"));
        put(&folder, "gb map.txt", b"Tetris (World).gb\tTetris\n");
        put(&folder, "notes.txt", b"no tabs here\n");
        assert!(kit.set_map("game boy", &folder.join("notes.txt")).unwrap_err().contains("map.txt"));
        assert!(kit.set_map("nintendo 64", &folder.join("gb map.txt")).is_err());
        assert!(kit.export_map("game boy", &saved).unwrap_err().contains("no map.txt"));

        kit.set_map("game boy", &folder.join("gb map.txt")).unwrap();
        let status = kit.status().unwrap();
        let gb = status.maps.iter().find(|map| map.key == "game boy").unwrap();
        assert_eq!((gb.source, gb.source_name.as_deref(), gb.entries), ("custom", Some("gb map.txt"), 1));
        let exported = kit.export_map("game boy", &saved).unwrap();
        assert_eq!(exported, saved.join("Game Boy map.txt"));
        assert_eq!(fs::read(&exported).unwrap(), b"Tetris (World).gb\tTetris\n");
        assert!(kit.export_map("game boy", &saved).unwrap_err().contains("already exists"));
        assert_eq!(fs::read(&exported).unwrap(), b"Tetris (World).gb\tTetris\n");

        // An upload replaces the bundled map; reset brings it back.
        kit.set_map("nes", &folder.join("gb map.txt")).unwrap();
        assert_eq!(kit.map_file(&kit.manifest().unwrap(), "nes").unwrap().1, "custom");
        kit.reset_map("nes").unwrap();
        let manifest = kit.manifest().unwrap();
        assert_eq!(fs::read(kit.map_file(&manifest, "nes").unwrap().0).unwrap(), bundled("maps/NES.txt"));
        assert!(kit.reset_map("nes").is_err());
        kit.reset_map("game boy").unwrap();
        assert!(kit.map_file(&kit.manifest().unwrap(), "game boy").is_none());
    }

    #[test]
    fn logos_render_and_remove() {
        let (temp, folder, _) = fixture();
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(64, 48, |x, y| image::Rgb([(x * 4) as u8, (y * 5) as u8, 60])))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        put(&folder, "logo_alec.png", &png.into_inner());
        put(&folder, "notes.txt", b"not an image");
        let kit = Kit::new(&temp.path().join("appdata"));
        let summary = kit.add_logos(&[folder.join("logo_alec.png"), folder.join("notes.txt")]).unwrap();
        assert_eq!(summary.imported, ["logo_alec"]);
        assert_eq!(summary.skipped.len(), 1);
        let status = kit.status().unwrap();
        let logo = &status.logos[0];
        assert!(logo.thumbnail.as_deref().unwrap().starts_with("data:image/png;base64,iVBOR"));
        assert!(logo.devices.iter().all(|device| device.issue.is_none()));
        let manifest = kit.manifest().unwrap();
        let plus = super::super::device("miyoo-mini-plus").unwrap();
        assert!(kit.logo_file(&manifest.logos[0], plus).unwrap().is_file());
        let before = kit.status().unwrap().logos[0].thumbnail.clone();
        kit.flip_logo(&logo.id).unwrap();
        let flipped = &kit.status().unwrap().logos[0];
        assert!(flipped.flipped);
        assert_ne!(flipped.thumbnail, before);
        kit.remove_logo(&logo.id).unwrap();
        assert!(kit.status().unwrap().logos.is_empty());
        assert!(kit.remove_logo(&logo.id).is_err());
    }

    #[test]
    fn menu_and_system_images_can_be_chosen_flipped_and_reset() {
        let (temp, folder, _) = fixture();
        let kit = imported_kit(temp.path());
        let source = |status: &KitStatus, slot: &str| {
            status.menu.iter().chain(&status.systems).find(|image| image.slot == slot).unwrap_or_else(|| panic!("{slot}")).source
        };
        let status = kit.status().unwrap();
        assert_eq!(source(&status, "menu/Collections.png"), "folder");
        assert_eq!(source(&status, "menu/Recently Played.png"), "default");
        assert_eq!(source(&status, "system/game boy"), "default");

        put(&folder, "mine.png", &png(1000, 500));
        put(&folder, "notes.txt", b"text");
        assert!(kit.set_image("menu/Favorites.png", &folder.join("mine.png")).is_err());
        assert!(kit.set_image("system/nintendo 64", &folder.join("mine.png")).is_err());
        assert!(kit.set_image("menu/Collections.png", &folder.join("notes.txt")).is_err());
        assert!(kit.flip_image("menu/Collections.png").is_err());
        kit.set_image("menu/Collections.png", &folder.join("mine.png")).unwrap();
        let status = kit.status().unwrap();
        let chosen = status.menu.iter().find(|image| image.slot == "menu/Collections.png").unwrap();
        assert_eq!((chosen.source, chosen.source_name.as_deref(), chosen.flipped), ("custom", Some("mine.png"), false));
        let manifest = kit.manifest().unwrap();
        let flip = super::super::device("miyoo-mini-flip").unwrap();
        let rendered = image::open(kit.custom_image(&manifest, "menu/Collections.png", flip).unwrap()).unwrap();
        assert_eq!((rendered.width(), rendered.height()), (752, 376));
        assert_eq!(rendered.to_rgba8().get_pixel(0, 0).0[3], 128);

        kit.flip_image("menu/Collections.png").unwrap();
        assert!(kit.status().unwrap().menu.iter().any(|image| image.slot == "menu/Collections.png" && image.flipped));
        kit.reset_image("menu/Collections.png").unwrap();
        assert_eq!(source(&kit.status().unwrap(), "menu/Collections.png"), "folder");
        assert!(kit.reset_image("menu/Collections.png").is_err());

        kit.set_image("system/game boy", &folder.join("mine.png")).unwrap();
        let status = kit.status().unwrap();
        assert_eq!(source(&status, "system/game boy"), "custom");
        assert_eq!(source(&status, "system/nes"), "default");
        kit.reset_image("system/game boy").unwrap();
        assert_eq!(source(&kit.status().unwrap(), "system/game boy"), "default");
        assert!(!fs::read_dir(kit.path("images")).unwrap().any(|_| true));
        assert!(!fs::read_dir(kit.path("")).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with('.')));
    }

    #[test]
    fn chosen_menu_images_are_saved_to_choose_again() {
        let (temp, folder, _) = fixture();
        let kit = imported_kit(temp.path());
        put(&folder, "first.png", &png(300, 200));
        put(&folder, "second.png", &png(200, 300));
        put(&folder, "copy of first.png", &png(300, 200));
        kit.set_image("menu/Collections.png", &folder.join("first.png")).unwrap();
        kit.set_image("menu/Recently Played.png", &folder.join("second.png")).unwrap();
        kit.set_image("menu/Collections.png", &folder.join("copy of first.png")).unwrap();
        // System images are not kept in the saved list.
        kit.set_image("system/nes", &folder.join("second.png")).unwrap();
        let status = kit.status().unwrap();
        assert_eq!(status.saved_images.iter().map(|image| image.name.as_str()).collect::<Vec<_>>(), ["second.png", "first.png"]);
        assert!(status.saved_images.iter().all(|image| image.thumbnail.is_some()));

        // Reusing a saved image after the slot was reset, even once the original file is gone.
        fs::remove_file(folder.join("first.png")).unwrap();
        kit.reset_image("menu/Collections.png").unwrap();
        let first = status.saved_images[1].id.clone();
        kit.use_saved_image("menu/Collections.png", &first).unwrap();
        let status = kit.status().unwrap();
        let slot = status.menu.iter().find(|image| image.slot == "menu/Collections.png").unwrap();
        assert_eq!((slot.source, slot.source_name.as_deref()), ("custom", Some("first.png")));
        assert!(kit.use_saved_image("system/nes", &first).is_err());
        assert!(kit.use_saved_image("menu/Collections.png", "missing").is_err());

        kit.remove_saved_image(&first).unwrap();
        assert_eq!(kit.status().unwrap().saved_images.len(), 1);
        assert_eq!(kit.status().unwrap().menu[0].source, "custom", "the slot keeps its own copy");
        assert!(kit.remove_saved_image(&first).is_err());
    }

    #[test]
    fn menu_images_chosen_before_the_saved_list_are_added_to_it() {
        let (temp, folder, _) = fixture();
        let kit = imported_kit(temp.path());
        put(&folder, "older.png", &png(300, 200));
        kit.set_image("menu/Collections.png", &folder.join("older.png")).unwrap();
        let mut manifest = kit.manifest().unwrap();
        manifest.saved_images.clear();
        manifest.saved_backfilled = false;
        kit.save_manifest(&manifest).unwrap();
        let status = kit.status().unwrap();
        assert_eq!(status.saved_images.iter().map(|image| image.name.as_str()).collect::<Vec<_>>(), ["older.png"]);
        assert!(kit.manifest().unwrap().saved_backfilled);
    }

    #[test]
    fn other_tools_can_be_added_and_removed() {
        let (temp, folder, _) = fixture();
        let kit = imported_kit(temp.path());
        put(&folder, "Retro Clock.pak/launch.sh", b"#!/bin/sh\n");
        put(&folder, "Retro Clock.pak/bin/clock", b"elf");
        put(&folder, "Clock.pak/launch.sh", b"#!/bin/sh\n");
        put(&folder, "v2/Retro Clock.pak/launch.sh", b"#!/bin/sh\n# v2\n");
        put(&folder, "Empty.pak/readme.txt", b"no launch.sh");
        put(&folder, "NotAPak/launch.sh", b"#!/bin/sh\n");
        assert!(kit.add_pak("miyoomini", &folder.join("NotAPak")).unwrap_err().contains(".pak folder"));
        assert!(kit.add_pak("miyoomini", &folder.join("Empty.pak")).unwrap_err().contains("launch.sh"));
        assert!(kit.add_pak("miyoomini", &folder.join("Clock.pak")).unwrap_err().contains("comes with MinUI"));
        assert!(kit.add_pak("trimui", &folder.join("Retro Clock.pak")).is_err());

        assert_eq!(kit.add_pak("miyoomini", &folder.join("Retro Clock.pak")).unwrap(), "Retro Clock");
        let status = kit.status().unwrap();
        let added = status.paks.iter().find(|pak| pak.name == "Retro Clock").unwrap();
        assert_eq!((added.source, added.bundled, added.source_name.as_deref()), ("custom", false, Some("Retro Clock.pak")));
        let manifest = kit.manifest().unwrap();
        let (_, dir) = kit.extra_paks(&manifest, "miyoomini").into_iter().find(|(name, _)| name == "Retro Clock").unwrap();
        assert_eq!(fs::read(dir.join("bin/clock")).unwrap(), b"elf");
        assert!(kit.add_pak("miyoomini", &folder.join("v2/Retro Clock.pak")).unwrap_err().contains("already in the kit"));
        // A new version replaces it; removing drops it from the kit.
        assert!(kit.set_pak("miyoomini", "Retro Clock", &folder.join("Empty.pak")).unwrap_err().contains("launch.sh"));
        assert!(kit.set_pak("miyoomini", "Clock", &folder.join("Retro Clock.pak")).unwrap_err().contains("not in the kit"));
        assert!(kit.set_pak("trimui", "Retro Clock", &folder.join("Retro Clock.pak")).is_err());
        kit.set_pak("miyoomini", "Retro Clock", &folder.join("v2/Retro Clock.pak")).unwrap();
        let manifest = kit.manifest().unwrap();
        let paks = kit.extra_paks(&manifest, "miyoomini");
        assert_eq!(paks.len(), 1);
        assert_eq!(fs::read(paks[0].1.join("launch.sh")).unwrap(), b"#!/bin/sh\n# v2\n");
        assert!(!paks[0].1.join("bin/clock").exists(), "a new version replaces the whole folder");
        kit.reset_pak("miyoomini", "Retro Clock").unwrap();
        assert!(!kit.status().unwrap().paks.iter().any(|pak| pak.name == "Retro Clock"));
    }

    #[test]
    fn encodes_base64() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(emu_exe("EMU_EXE=gambatte\n"), Some("gambatte".into()));
        assert_eq!(emu_exe("EMU_EXE=$(evil)\n"), None);
    }
}
