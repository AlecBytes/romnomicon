//! The MinUI kit: the owner's MinUI release and customizations, copied into the
//! app data folder by explicit imports so card setup never depends on where the
//! originals live.
//!
//! ```text
//! minui-kit/
//!   manifest.json
//!   release/                 card tree: MinUI.zip, miyoo354/, miyoo285/, Bios/, Saves/,
//!                            Emus/<platform>/, Tools/<platform>/ (README.txt for reference)
//!   assets/Collections/      normalized collection .txt files and .res/<file>.txt.png
//!   assets/menu/             Collections.png, Recently Played.png (card .res/)
//!   assets/tools/            <platform>.png (card Tools/.res/)
//!   assets/generic/          <tag>.png generic system images
//!   card/maps/               <display name>.txt map.txt files from a reference card
//!   card/systems/            <display name>.png system images from a reference card
//!   card/menu/, card/tools/  menu and Tools images from a reference card
//!   card/paks/<platform>/    tools the release does not include, such as MinPoke.pak
//!   logos/<id>/              source image, upright thumb.png and <device>.<jpg|bmp>
//! ```
//!
//! Sources are only read. Every import builds its part in a staging folder and
//! swaps it in whole, so a failed import leaves the previous kit unchanged.
use super::{bootlogo, collections, config, display_key, tool_name, Config, LogoFormat};
use crate::cards::now_utc;
use crate::native::{describe, is_link, Outcome};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Serializes kit changes within the app.
static KIT_LOCK: Mutex<()> = Mutex::new(());
const MANIFEST: &str = "manifest.json";
const MAX_TEXT_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Manifest {
    pub release: Option<Release>,
    pub assets: Option<Assets>,
    pub card: Option<CardImport>,
    #[serde(default)]
    pub logos: Vec<Logo>,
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
pub(crate) struct CardImport {
    pub source: String,
    pub imported_at: String,
    /// Display names with a `map.txt`.
    pub maps: Vec<String>,
    /// Display names with a system image.
    pub system_images: Vec<String>,
    /// platform → extra tools.
    pub paks: BTreeMap<String, Vec<String>>,
    pub menu_images: Vec<String>,
    pub tool_images: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Logo {
    pub id: String,
    pub name: String,
    /// Clockwise degrees that make the source upright.
    pub rotation: u16,
    pub source_file: String,
    pub added_at: String,
    /// device ID → why the logo cannot be used on it (absent when ready).
    #[serde(default)]
    pub issues: BTreeMap<String, String>,
}

/// What the MinUI page shows about the kit.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KitStatus {
    pub config: Config,
    pub release: Option<ReleaseView>,
    pub assets: Option<AssetsView>,
    pub card: Option<CardImportView>,
    pub logos: Vec<BootLogoView>,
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
pub struct CardImportView {
    pub source: String,
    pub imported_at: String,
    pub maps: Vec<String>,
    pub system_images: Vec<String>,
    pub paks: Vec<String>,
    pub menu_images: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootLogoView {
    pub id: String,
    pub name: String,
    pub rotation: u16,
    /// An upright PNG preview as a data URL.
    pub thumbnail: Option<String>,
    pub devices: Vec<LogoDevice>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogoDevice {
    pub device: String,
    pub issue: Option<String>,
}

/// What an import did, for the page's notice.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub imported: Vec<String>,
    pub skipped: Vec<String>,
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
        path.extend(relative.split('/'));
        path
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
        let temp = self.path(&format!(".{MANIFEST}.{}.tmp", uuid::Uuid::new_v4()));
        fs::write(&temp, bytes).map_err(describe)?;
        fs::rename(&temp, self.path(MANIFEST)).map_err(|error| {
            let _ = fs::remove_file(&temp);
            describe(error)
        })
    }

    pub fn status(&self) -> Outcome<KitStatus> {
        let manifest = self.manifest()?;
        let logos = manifest
            .logos
            .iter()
            .map(|logo| BootLogoView {
                id: logo.id.clone(),
                name: logo.name.clone(),
                rotation: logo.rotation,
                thumbnail: fs::read(self.path(&format!("logos/{}/thumb.png", logo.id)))
                    .ok()
                    .map(|bytes| format!("data:image/png;base64,{}", base64(&bytes))),
                devices: config()
                    .devices
                    .iter()
                    .map(|device| LogoDevice { device: device.id.clone(), issue: logo.issues.get(&device.id).cloned() })
                    .collect(),
            })
            .collect();
        Ok(KitStatus {
            config: config().clone(),
            release: manifest.release.map(|release| ReleaseView {
                version: release.version,
                source: release.source,
                imported_at: release.imported_at,
            }),
            assets: manifest.assets.map(|assets| AssetsView {
                source: assets.source,
                imported_at: assets.imported_at,
                collections: assets.collections,
                collection_images: assets.collection_images,
                generic_images: assets.generic_images,
                menu_images: assets.menu_images,
            }),
            card: manifest.card.map(|card| CardImportView {
                source: card.source,
                imported_at: card.imported_at,
                maps: card.maps,
                system_images: card.system_images,
                paks: card.paks.into_iter().flat_map(|(platform, paks)| paks.into_iter().map(move |pak| format!("{pak} ({platform})"))).collect(),
                menu_images: card.menu_images,
            }),
            logos,
        })
    }

    /// Imports the MinUI release (`MinUI-<version>-base` and `-extras`) and the
    /// owner's collections and images from a folder laid out like
    /// `D:\RetroGames\OS\MinUI`.
    pub fn import_folder(&self, folder: &Path) -> Outcome<ImportSummary> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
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
        for device in devices {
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
        for name in ["Collections.png", "Recently Played.png"] {
            if is_file(&images.join(name))? {
                fs::create_dir_all(assets.join("menu")).map_err(describe)?;
                copy_file(&images.join(name), &assets.join("menu").join(name), false)?;
                menu_images.push(name.to_owned());
            }
        }
        let mut tool_images = Vec::new();
        for device in devices {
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

        let mut manifest = self.manifest()?;
        staging.publish(&["release", "assets"])?;
        manifest.release = Some(Release {
            version,
            source: base.display().to_string(),
            imported_at: now_utc(),
            cores,
            stock_tools,
        });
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

    /// Imports `map.txt` files, system and menu images, and tools the release
    /// does not include from a reference MinUI card. The card is only read.
    pub fn import_card(&self, card: &Path, label: &str, check: impl Fn() -> Outcome<()>) -> Outcome<ImportSummary> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.manifest()?;
        let release = manifest.release.clone().ok_or("Import the MinUI release first, so tools it does not include can be found.")?;
        check()?;
        let mut summary = ImportSummary::default();
        let staging = Staging::new(&self.root)?;
        let out = staging.part("card")?;
        let roms = card.join("Roms");
        let mut maps = Vec::new();
        let mut system_images = Vec::new();
        if is_dir(&roms)? {
            let folders = dirs(&roms)?;
            let res = roms.join(".res");
            for folder in folders.iter().filter(|folder| !folder.starts_with('.')) {
                let key = display_key(folder);
                if crate::relative(&key).is_err() {
                    summary.skipped.push(format!("{folder}: unusable folder name."));
                    continue;
                }
                let map = roms.join(folder).join("map.txt");
                if is_file(&map)? {
                    if maps.contains(&key) {
                        summary.skipped.push(format!("{folder}/map.txt: another folder named {key} was already imported."));
                    } else {
                        fs::create_dir_all(out.join("maps")).map_err(describe)?;
                        let bytes = read_limited(&map, MAX_TEXT_BYTES)?;
                        fs::write(out.join("maps").join(format!("{key}.txt")), bytes).map_err(describe)?;
                        maps.push(key.clone());
                    }
                }
                let image = res.join(format!("{folder}.png"));
                if is_file(&image)? && !system_images.contains(&key) {
                    fs::create_dir_all(out.join("systems")).map_err(describe)?;
                    copy_file(&image, &out.join("systems").join(format!("{key}.png")), false)?;
                    system_images.push(key);
                }
            }
        }
        check()?;
        let mut menu_images = Vec::new();
        for name in ["Collections.png", "Recently Played.png"] {
            let image = card.join(".res").join(name);
            if is_file(&image)? {
                fs::create_dir_all(out.join("menu")).map_err(describe)?;
                copy_file(&image, &out.join("menu").join(name), false)?;
                menu_images.push(name.to_owned());
            }
        }
        let mut tool_images = Vec::new();
        let mut paks = BTreeMap::new();
        for device in &config().devices {
            let platform = &device.platform;
            let name = format!("{platform}.png");
            let image = card.join("Tools").join(".res").join(&name);
            if is_file(&image)? {
                fs::create_dir_all(out.join("tools")).map_err(describe)?;
                copy_file(&image, &out.join("tools").join(&name), false)?;
                tool_images.push(name);
            }
            let tools = card.join("Tools").join(platform);
            if !is_dir(&tools)? {
                continue;
            }
            let stock = release.stock_tools.get(platform).cloned().unwrap_or_default();
            let mut extra = Vec::new();
            for entry in dirs(&tools)? {
                let Some((tool, _)) = tool_name(&entry) else { continue };
                if stock.iter().any(|name| name == tool) || extra.iter().any(|name: &String| name == tool) {
                    continue;
                }
                copy_tree(&tools.join(&entry), &out.join("paks").join(platform).join(format!("{tool}.pak")), true)?;
                extra.push(tool.to_owned());
            }
            if !extra.is_empty() {
                paks.insert(platform.clone(), extra);
            }
        }
        check()?;
        summary.imported.push(format!(
            "{} map.txt files, {} system images, {} menu images, {} extra tools",
            maps.len(),
            system_images.len(),
            menu_images.len() + tool_images.len(),
            paks.values().map(Vec::len).sum::<usize>()
        ));
        staging.publish(&["card"])?;
        manifest.card = Some(CardImport {
            source: label.to_owned(),
            imported_at: now_utc(),
            maps,
            system_images,
            paks,
            menu_images,
            tool_images,
        });
        self.save_manifest(&manifest)?;
        Ok(summary)
    }

    /// Adds images as boot logos. Each is kept as given and rendered for every
    /// device; one that cannot be used on a device records why.
    pub fn add_logos(&self, paths: &[PathBuf]) -> Outcome<ImportSummary> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.manifest()?;
        let mut summary = ImportSummary::default();
        for path in paths {
            let name = path.file_stem().and_then(|name| name.to_str()).unwrap_or("Boot logo").to_owned();
            let result = (|| {
                let bytes = read_limited(path, bootlogo::MAX_SOURCE_BYTES)?;
                bootlogo::decode(&bytes)?;
                let extension = path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(str::to_lowercase)
                    .filter(|ext| matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp"))
                    .ok_or("Use a PNG, JPEG or WebP image.")?;
                let id = uuid::Uuid::new_v4().to_string();
                let dir = self.path(&format!("logos/{id}"));
                fs::create_dir_all(&dir).map_err(describe)?;
                let source_file = format!("source.{extension}");
                fs::write(dir.join(&source_file), &bytes).map_err(describe)?;
                let mut logo = Logo { id, name: name.clone(), rotation: 0, source_file, added_at: now_utc(), issues: BTreeMap::new() };
                if let Err(error) = self.render(&mut logo) {
                    let _ = fs::remove_dir_all(&dir);
                    return Err(error);
                }
                Ok(logo)
            })();
            match result {
                Ok(logo) => {
                    summary.imported.push(name);
                    manifest.logos.push(logo);
                }
                Err(error) => summary.skipped.push(format!("{name}: {error}")),
            }
        }
        self.save_manifest(&manifest)?;
        Ok(summary)
    }

    /// Turns a logo 90° clockwise and renders it again.
    pub fn rotate_logo(&self, id: &str) -> Outcome<()> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.manifest()?;
        let logo = manifest.logos.iter_mut().find(|logo| logo.id == id).ok_or("That boot logo is no longer in the kit.")?;
        logo.rotation = (logo.rotation + 90) % 360;
        self.render(logo)?;
        self.save_manifest(&manifest)
    }

    pub fn remove_logo(&self, id: &str) -> Outcome<()> {
        let _lock = KIT_LOCK.lock().map_err(|_| "The MinUI kit is unavailable.")?;
        let mut manifest = self.manifest()?;
        let before = manifest.logos.len();
        manifest.logos.retain(|logo| logo.id != id);
        if manifest.logos.len() == before {
            return Err("That boot logo is no longer in the kit.".into());
        }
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
        Ok(self.path(&format!("logos/{}/{}.{}", logo.id, device.id, logo_extension(device.boot_logo.format))))
    }

    fn render(&self, logo: &mut Logo) -> Outcome<()> {
        let dir = self.path(&format!("logos/{}", logo.id));
        let source = read_limited(&dir.join(&logo.source_file), bootlogo::MAX_SOURCE_BYTES)?;
        let upright = bootlogo::rotate(bootlogo::decode(&source)?, logo.rotation);
        fs::write(dir.join("thumb.png"), bootlogo::thumbnail(&upright)?).map_err(describe)?;
        logo.issues.clear();
        for device in &config().devices {
            let file = dir.join(format!("{}.{}", device.id, logo_extension(device.boot_logo.format)));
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
}

fn logo_extension(format: LogoFormat) -> &'static str {
    match format {
        LogoFormat::Jpeg => "jpg",
        LogoFormat::Bmp => "bmp",
    }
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
        for part in parts {
            let target = self.root.join(part);
            let old = self.root.join(format!(".old-{part}-{}", uuid::Uuid::new_v4()));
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

    /// A synthetic owner folder shaped like `D:\RetroGames\OS\MinUI`.
    pub(crate) fn owner_folder(root: &Path) {
        let gb = launch("gambatte");
        let gba = launch("gpsp");
        let archive = zip(&[
            (".system/version.txt", b"MinUI-20990101-1\nabc"),
            (".system/miyoomini/paks/Emus/GB.pak/launch.sh", &gb),
            (".system/miyoomini/paks/Emus/GBC.pak/launch.sh", &gb),
            (".system/miyoomini/paks/Emus/GBA.pak/launch.sh", &gba),
            (".system/my282/paks/Emus/GB.pak/launch.sh", &gb),
            (".system/my282/paks/Emus/GBA.pak/launch.sh", &gba),
        ]);
        let base = "MinUI-20990101-1-base";
        let extras = "MinUI-20990101-1-extras";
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

    /// A synthetic reference card shaped like H:\.
    pub(crate) fn reference_card(root: &Path) {
        put(root, "Roms/01) Game Boy (MGBA)/Tetris.gb", b"rom");
        put(root, "Roms/06) NES (FC)/map.txt", b"SMB.nes\tSuper Mario Bros\r\n");
        put(root, "Roms/.res/01) Game Boy (MGBA).png", b"custom gb");
        put(root, "Roms/.res/01) Game Boy (MGBA)_old.png", b"old");
        put(root, ".res/Recently Played.png", b"recent");
        put(root, "Tools/miyoomini/Clock.pak/launch.sh", b"#!/bin/sh");
        put(root, "Tools/miyoomini/MinPoke.pak.disabled/launch.sh", b"minpoke");
        put(root, "Tools/miyoomini/MinPoke.pak.disabled/bin/minpoke", b"elf");
    }

    pub(crate) fn imported_kit(temp: &Path) -> Kit {
        let owner = temp.join("owner");
        owner_folder(&owner);
        let reference = temp.join("reference");
        reference_card(&reference);
        let kit = Kit::new(&temp.join("appdata"));
        kit.import_folder(&owner).unwrap();
        kit.import_card(&reference, "Reference", || Ok(())).unwrap();
        kit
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
        let release = manifest.release.unwrap();
        assert_eq!(release.cores["miyoomini"]["GB"], "gambatte");
        assert_eq!(release.cores["miyoomini"]["GBA"], "gpsp");
        assert_eq!(release.cores["my282"]["GG"], "picodrive");
        assert_eq!(release.stock_tools["miyoomini"], ["Bootlogo", "Clock", "Files", "Input", "Toggle 560p"]);
        assert!(kit.path("release/miyoo354/app/.tmp_update/updater").is_file());
        assert!(kit.path("release/Emus/my282/GG.pak/launch.sh").is_file());
        assert!(!kit.path("release/trimui").exists());
        assert!(!kit.path("release/Roms").exists());
        assert!(!kit.path("release/Emus/rg35xx").exists());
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
        assert!(!fs::read_dir(kit.path("")).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with('.')));
    }

    #[test]
    fn imports_card_customizations_without_changing_the_card() {
        let (temp, owner, reference) = fixture();
        owner_folder(&owner);
        reference_card(&reference);
        let kit = Kit::new(&temp.path().join("appdata"));
        assert!(kit.import_card(&reference, "Reference", || Ok(())).unwrap_err().contains("release first"));
        kit.import_folder(&owner).unwrap();
        kit.import_card(&reference, "Reference", || Ok(())).unwrap();
        let card = kit.manifest().unwrap().card.unwrap();
        assert_eq!(card.maps, ["nes"]);
        assert_eq!(card.system_images, ["game boy"]);
        assert_eq!(card.paks["miyoomini"], ["MinPoke"]);
        assert_eq!(fs::read(kit.path("card/maps/nes.txt")).unwrap(), b"SMB.nes\tSuper Mario Bros\r\n");
        assert_eq!(fs::read(kit.path("card/paks/miyoomini/MinPoke.pak/bin/minpoke")).unwrap(), b"elf");
        assert!(reference.join("Tools/miyoomini/MinPoke.pak.disabled").is_dir());
        assert!(kit.import_card(&reference, "Reference", || Err("Card changed.".into())).is_err());
    }

    #[test]
    fn logos_render_rotate_and_remove() {
        let (temp, folder, _) = fixture();
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(64, 48, image::Rgb([20, 40, 60])))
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
        kit.rotate_logo(&logo.id).unwrap();
        assert_eq!(kit.status().unwrap().logos[0].rotation, 90);
        kit.remove_logo(&logo.id).unwrap();
        assert!(kit.status().unwrap().logos.is_empty());
        assert!(kit.remove_logo(&logo.id).is_err());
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
