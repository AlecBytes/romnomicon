use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use rom_curator_core::ScrapedArtwork;
use serde::Deserialize;
use url::Url;

use super::{Candidate, Http, Lookup, Media, ProviderError, ProviderResult, Rom, MAX_IMAGE_BYTES};

const PROVIDER: &str = "Libretro";
const ORGANIZATION: &str = "libretro-thumbnails";
const CDN: &str = "https://thumbnails.libretro.com/";
const GITHUB: &str = "https://api.github.com/";
const RAW: &str = "https://raw.githubusercontent.com/";
const GROUPS: [&str; 3] = ["Named_Boxarts", "Named_Snaps", "Named_Titles"];
const MAX_INDEX_BYTES: usize = 8 * 1024 * 1024;
const MAX_TITLE_BYTES: usize = 512;
const INDEX_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const INDEX_FAILURE_TTL: Duration = Duration::from_secs(30);
const MAX_CANDIDATES: usize = 8;

type Index = [Vec<String>; GROUPS.len()];
type Pauses = Arc<Mutex<HashMap<String, Instant>>>;

struct CachedIndex {
    expires: Instant,
    names: Index,
}

#[derive(Deserialize)]
struct GitTree {
    truncated: bool,
    tree: Vec<GitFile>,
}

#[derive(Deserialize)]
struct GitFile {
    #[serde(rename = "type")]
    kind: String,
    path: String,
}

pub(super) struct Libretro {
    http: Http,
    cache_dir: Option<PathBuf>,
    indexes: HashMap<&'static str, CachedIndex>,
    index_failures: HashMap<&'static str, (Instant, String)>,
    pauses: Pauses,
    prefetched: Option<(Url, ScrapedArtwork)>,
}

impl Libretro {
    pub(super) fn new(http: Http, cache_dir: Option<PathBuf>) -> Self {
        #[cfg(not(test))]
        let pauses = {
            static HOST_PAUSES: std::sync::OnceLock<Pauses> = std::sync::OnceLock::new();
            HOST_PAUSES.get_or_init(Pauses::default).clone()
        };
        #[cfg(test)]
        let pauses = Pauses::default();
        Self {
            http,
            cache_dir,
            indexes: HashMap::new(),
            index_failures: HashMap::new(),
            pauses,
            prefetched: None,
        }
    }

    pub(super) fn lookup(
        &mut self,
        rom: &Rom,
        media: Media,
        cancelled: &AtomicBool,
    ) -> ProviderResult<Lookup> {
        self.prefetched = None;
        let Some((system, repository)) = provider_system(&rom.system) else {
            return Ok(Lookup::Unsupported(
                "Libretro artwork is unavailable for this ROM system.".into(),
            ));
        };
        let Some(group) = media_group(media) else {
            return Ok(Lookup::Unsupported(
                "Libretro does not offer the requested artwork type.".into(),
            ));
        };
        let filename = thumbnail_name(&rom.stem);
        if !safe_png_name(&filename) {
            return Ok(Lookup::Missing(
                "The ROM filename cannot be matched to a Libretro thumbnail.".into(),
            ));
        }

        let direct = candidate(
            &filename,
            make_url(CDN, &[system, GROUPS[group], &filename]),
        );
        let mut exact_failure = None;
        for candidate in [direct, mirror(repository, group, &filename)] {
            match self.fetch_exact(candidate, cancelled) {
                Ok(Some(found)) => return Ok(Lookup::Found(found)),
                Ok(None) => (),
                Err(ProviderError::Failed(message)) => exact_failure = Some(message),
                Err(error) => return Err(error),
            }
        }
        let missing = |message: &str| match exact_failure {
            Some(error) => Err(ProviderError::Failed(error)),
            None => Ok(Lookup::Missing(message.into())),
        };
        // Arcade short names identify specific sets, so only exact filenames are used.
        if matches!(rom.system.as_str(), "arcade" | "neogeo") {
            return missing("No exact Libretro artwork filename for this arcade set.");
        }
        let names = &self.index(repository, cancelled)?[group];
        match match_names(&filename, names) {
            NameMatch::Certain(name) => Ok(Lookup::Found(mirror(repository, group, name))),
            NameMatch::Review(names) => Ok(Lookup::Review(
                names
                    .into_iter()
                    .map(|name| mirror(repository, group, name))
                    .collect(),
            )),
            NameMatch::Missing => missing("Libretro has no matching image for this artwork type."),
        }
    }

    fn fetch_exact(
        &mut self,
        candidate: Candidate,
        cancelled: &AtomicBool,
    ) -> ProviderResult<Option<Candidate>> {
        let Some(artwork) = self.fetch_image(&candidate.url, cancelled)? else {
            return Ok(None);
        };
        self.prefetched = Some((candidate.url.clone(), artwork));
        Ok(Some(candidate))
    }

    fn fetch_image(
        &self,
        url: &Url,
        cancelled: &AtomicBool,
    ) -> ProviderResult<Option<ScrapedArtwork>> {
        let Some(mut bytes) = self.fetch_image_bytes(url, cancelled)? else {
            return Ok(None);
        };
        // GitHub's raw mirror serves symlinks as their target filename.
        if url.host_str() == Some("raw.githubusercontent.com") {
            if let Some(name) = std::str::from_utf8(&bytes).ok().filter(|name| safe_png_name(name)) {
                let mut target = url.clone();
                target
                    .path_segments_mut()
                    .expect("Libretro mirror URL has a path")
                    .pop()
                    .push(name);
                if target != *url {
                    let Some(image) = self.fetch_image_bytes(&target, cancelled)? else {
                        return Ok(None);
                    };
                    bytes = image;
                }
            }
        }
        ScrapedArtwork::from_png(bytes).map(Some).map_err(ProviderError::Failed)
    }

    fn fetch_image_bytes(
        &self,
        url: &Url,
        cancelled: &AtomicBool,
    ) -> ProviderResult<Option<Vec<u8>>> {
        let rate_limited = || {
            ProviderError::Paused(
                "Libretro is limiting artwork requests. Try again after its rate limit resets."
                    .into(),
            )
        };
        let now = Instant::now();
        let host = url.host_str().unwrap_or_default();
        if self.host_paused(host, now) {
            return Err(rate_limited());
        }
        let response = self.http.get(url, MAX_IMAGE_BYTES, cancelled)?;
        match response.status {
            200 => Ok(Some(response.body)),
            404 => Ok(None),
            429 => {
                self.pause_host(
                    host,
                    now + response
                        .retry_after
                        .unwrap_or(Duration::from_secs(60))
                        .clamp(INDEX_FAILURE_TTL, INDEX_TTL),
                );
                Err(rate_limited())
            }
            status => Err(ProviderError::Failed(format!(
                "Libretro artwork request returned HTTP {status}."
            ))),
        }
    }

    pub(super) fn download(
        &mut self,
        candidate: &Candidate,
        cancelled: &AtomicBool,
    ) -> ProviderResult<ScrapedArtwork> {
        if cancelled.load(Ordering::Relaxed) {
            return Err(ProviderError::Cancelled);
        }
        if let Some((url, artwork)) = self.prefetched.take() {
            if url == candidate.url {
                return Ok(artwork);
            }
        }
        self.fetch_image(&candidate.url, cancelled)?.ok_or_else(|| {
            ProviderError::Failed("Libretro no longer has this selected image.".into())
        })
    }

    fn host_paused(&self, host: &str, now: Instant) -> bool {
        self.pauses
            .lock()
            .is_ok_and(|pauses| pauses.get(host).is_some_and(|until| now < *until))
    }

    fn pause_host(&self, host: &str, until: Instant) {
        if let Ok(mut pauses) = self.pauses.lock() {
            pauses.insert(host.to_owned(), until);
        }
    }

    fn index(
        &mut self,
        repository: &'static str,
        cancelled: &AtomicBool,
    ) -> ProviderResult<&Index> {
        let now = Instant::now();
        if !self
            .indexes
            .get(repository)
            .is_some_and(|index| now < index.expires)
        {
            let path = self
                .cache_dir
                .as_ref()
                .map(|dir| dir.join(format!("{repository}.json")));
            let (names, ttl) = match path.as_deref().and_then(load_index) {
                Some(cached) => cached,
                None => {
                    let names = self.fetch_index(repository, now, cancelled)?;
                    if let Some(path) = &path {
                        save_index(path, &names);
                    }
                    (names, INDEX_TTL)
                }
            };
            self.indexes.insert(
                repository,
                CachedIndex {
                    expires: now + ttl,
                    names,
                },
            );
        }
        Ok(&self.indexes[repository].names)
    }

    fn fetch_index(
        &mut self,
        repository: &'static str,
        now: Instant,
        cancelled: &AtomicBool,
    ) -> ProviderResult<Index> {
        let rate_limited = || {
            ProviderError::Paused(
                "GitHub is limiting Libretro catalog requests. Try again after its rate limit resets."
                    .into(),
            )
        };
        const INDEX_HOST: &str = "api.github.com";
        if self.host_paused(INDEX_HOST, now) {
            return Err(rate_limited());
        }
        if let Some((until, message)) = self.index_failures.get(repository) {
            if now < *until {
                return Err(ProviderError::Failed(message.clone()));
            }
        }
        let mut url = make_url(
            GITHUB,
            &["repos", ORGANIZATION, repository, "git", "trees", "master"],
        );
        url.query_pairs_mut().append_pair("recursive", "1");
        let response = self.http.get(&url, MAX_INDEX_BYTES, cancelled);
        let index = match response {
            Ok(response) if matches!(response.status, 403 | 429) => {
                self.pause_host(
                    INDEX_HOST,
                    now + response
                        .retry_after
                        .unwrap_or(Duration::from_secs(60 * 60))
                        .clamp(INDEX_FAILURE_TTL, INDEX_TTL),
                );
                Err(rate_limited())
            }
            Ok(response) if response.status == 200 => parse_index(&response.body),
            Ok(response) => Err(ProviderError::Failed(format!(
                "Libretro catalog request returned HTTP {}.",
                response.status
            ))),
            Err(error) => Err(error),
        };
        if let Err(ProviderError::Failed(message)) = &index {
            self.index_failures
                .insert(repository, (now + INDEX_FAILURE_TTL, message.clone()));
        }
        index
    }
}

fn make_url(base: &str, paths: &[&str]) -> Url {
    let mut url = Url::parse(base).expect("valid Libretro endpoint");
    url.path_segments_mut()
        .expect("Libretro endpoint has a path")
        .pop_if_empty()
        .extend(paths.iter().copied());
    url
}

fn thumbnail_name(stem: &str) -> String {
    let mut result: String = stem
        .chars()
        .map(|character| {
            if "&*/:`<>?\\|\"".contains(character) {
                '_'
            } else {
                character
            }
        })
        .collect();
    result.push_str(".png");
    result
}

fn safe_png_name(name: &str) -> bool {
    name.strip_suffix(".png").is_some_and(|stem| {
        !stem.is_empty()
            && name.len() <= MAX_TITLE_BYTES
            && !name.contains(['/', '\\'])
            && !name.chars().any(char::is_control)
    })
}

fn provider_system(system: &str) -> Option<(&'static str, &'static str)> {
    // Canonical server path and repository are listed in the provider's .gitmodules.
    Some(match system {
        "megadrive" => ("Sega - Mega Drive - Genesis", "Sega_-_Mega_Drive_-_Genesis"),
        "psx" => ("Sony - PlayStation", "Sony_-_PlayStation"),
        "gb" => ("Nintendo - Game Boy", "Nintendo_-_Game_Boy"),
        "gbc" => ("Nintendo - Game Boy Color", "Nintendo_-_Game_Boy_Color"),
        "gba" => ("Nintendo - Game Boy Advance", "Nintendo_-_Game_Boy_Advance"),
        "gg" => ("Sega - Game Gear", "Sega_-_Game_Gear"),
        "nes" => (
            "Nintendo - Nintendo Entertainment System",
            "Nintendo_-_Nintendo_Entertainment_System",
        ),
        "fds" => (
            "Nintendo - Family Computer Disk System",
            "Nintendo_-_Family_Computer_Disk_System",
        ),
        "snes" => (
            "Nintendo - Super Nintendo Entertainment System",
            "Nintendo_-_Super_Nintendo_Entertainment_System",
        ),
        "n64" => ("Nintendo - Nintendo 64", "Nintendo_-_Nintendo_64"),
        "nds" => ("Nintendo - Nintendo DS", "Nintendo_-_Nintendo_DS"),
        "arcade" => ("MAME", "MAME"),
        "atari2600" => ("Atari - 2600", "Atari_-_2600"),
        "atari5200" => ("Atari - 5200", "Atari_-_5200"),
        "atari7800" => ("Atari - 7800", "Atari_-_7800"),
        "atari800" => ("Atari - 8-bit Family", "Atari_-_8-bit"),
        "lynx" => ("Atari - Lynx", "Atari_-_Lynx"),
        "saturn" => ("Sega - Saturn", "Sega_-_Saturn"),
        "sega32x" => ("Sega - 32X", "Sega_-_32X"),
        "segacd" => ("Sega - Mega-CD - Sega CD", "Sega_-_Mega-CD_-_Sega_CD"),
        "sms" => (
            "Sega - Master System - Mark III",
            "Sega_-_Master_System_-_Mark_III",
        ),
        "sg1000" => ("Sega - SG-1000", "Sega_-_SG-1000"),
        "pce" => (
            "NEC - PC Engine - TurboGrafx 16",
            "NEC_-_PC_Engine_-_TurboGrafx_16",
        ),
        "pcecd" => (
            "NEC - PC Engine CD - TurboGrafx-CD",
            "NEC_-_PC_Engine_CD_-_TurboGrafx-CD",
        ),
        "neogeo" => ("SNK - Neo Geo", "SNK_-_Neo_Geo"),
        "neogeocd" => ("SNK - Neo Geo CD", "SNK_-_Neo_Geo_CD"),
        "ngp" => ("SNK - Neo Geo Pocket", "SNK_-_Neo_Geo_Pocket"),
        "ngpc" => ("SNK - Neo Geo Pocket Color", "SNK_-_Neo_Geo_Pocket_Color"),
        "wonderswan" => ("Bandai - WonderSwan", "Bandai_-_WonderSwan"),
        "wonderswancolor" => ("Bandai - WonderSwan Color", "Bandai_-_WonderSwan_Color"),
        "virtualboy" => ("Nintendo - Virtual Boy", "Nintendo_-_Virtual_Boy"),
        "pokemini" => ("Nintendo - Pokemon Mini", "Nintendo_-_Pokemon_Mini"),
        "gameandwatch" => ("Handheld Electronic Game", "Handheld_Electronic_Game"),
        "amiga" => ("Commodore - Amiga", "Commodore_-_Amiga"),
        "amstradcpc" => ("Amstrad - CPC", "Amstrad_-_CPC"),
        "c64" => ("Commodore - 64", "Commodore_-_64"),
        "coleco" => ("Coleco - ColecoVision", "Coleco_-_ColecoVision"),
        "intellivision" => ("Mattel - Intellivision", "Mattel_-_Intellivision"),
        "zxspectrum" => ("Sinclair - ZX Spectrum", "Sinclair_-_ZX_Spectrum"),
        "supervision" => ("Watara - Supervision", "Watara_-_Supervision"),
        "dos" => ("DOS", "DOS"),
        "scummvm" => ("ScummVM", "ScummVM"),
        "doom" => ("DOOM", "DOOM"),
        "quake" => ("Quake", "Quake1"),
        "tic80" => ("TIC-80", "TIC-80"),
        "dreamcast" => ("Sega - Dreamcast", "Sega_-_Dreamcast"),
        "psp" => ("Sony - PlayStation Portable", "Sony_-_PlayStation_Portable"),
        _ => return None,
    })
}

fn media_group(media: Media) -> Option<usize> {
    match media {
        Media::BoxArt => Some(0),
        Media::Screenshot => Some(1),
        Media::TitleScreen => Some(2),
        Media::Box3d | Media::Cartridge | Media::Logo => None,
    }
}

fn mirror(repo: &str, group: usize, filename: &str) -> Candidate {
    candidate(
        filename,
        make_url(
            RAW,
            &[ORGANIZATION, repo, "master", GROUPS[group], filename],
        ),
    )
}

fn candidate(filename: &str, url: Url) -> Candidate {
    let title = filename.strip_suffix(".png").unwrap_or(filename);
    Candidate {
        title: title.to_owned(),
        provider: PROVIDER,
        region: region(title),
        url,
    }
}

fn region(title: &str) -> Option<String> {
    const REGIONS: &[&str] = &[
        "USA",
        "Europe",
        "Japan",
        "World",
        "Asia",
        "Australia",
        "Brazil",
        "Canada",
        "China",
        "France",
        "Germany",
        "Italy",
        "Korea",
        "Netherlands",
        "Russia",
        "Spain",
        "Sweden",
        "Taiwan",
        "UK",
        "United Kingdom",
    ];
    title.split('(').skip(1).find_map(|section| {
        let (group, _) = section.split_once(')')?;
        let found: Vec<_> = group
            .split(',')
            .filter_map(|token| {
                REGIONS
                    .iter()
                    .find(|known| known.eq_ignore_ascii_case(token.trim()))
                    .copied()
            })
            .collect();
        (!found.is_empty()).then(|| found.join(", "))
    })
}

fn parse_index(bytes: &[u8]) -> ProviderResult<Index> {
    let tree: GitTree = serde_json::from_slice(bytes)
        .map_err(|_| ProviderError::Failed("Libretro returned an invalid catalog.".into()))?;
    if tree.truncated {
        return Err(ProviderError::Failed(
            "Libretro returned an incomplete catalog. Only exact thumbnail lookups are available."
                .into(),
        ));
    }
    let mut names: Index = Default::default();
    for entry in tree.tree.into_iter().filter(|entry| entry.kind == "blob") {
        if let Some((directory, name)) = entry.path.split_once('/') {
            if let Some(group) = GROUPS.iter().position(|known| *known == directory) {
                if safe_png_name(name) {
                    names[group].push(name.to_owned());
                }
            }
        }
    }
    for group in &mut names {
        group.sort_unstable();
        group.dedup();
    }
    Ok(names)
}

fn load_index(path: &Path) -> Option<(Index, Duration)> {
    let file = fs::File::open(path).ok()?;
    let metadata = file.metadata().ok()?;
    if metadata.len() > MAX_INDEX_BYTES as u64 {
        return None;
    }
    let age = SystemTime::now()
        .duration_since(metadata.modified().ok()?)
        .ok()?;
    let ttl = INDEX_TTL.checked_sub(age)?;
    let mut bytes = Vec::new();
    file.take(MAX_INDEX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_INDEX_BYTES {
        return None;
    }
    let mut names: Index = serde_json::from_slice(&bytes).ok()?;
    for group in &mut names {
        group.retain(|name| safe_png_name(name));
        group.sort_unstable();
        group.dedup();
    }
    Some((names, ttl))
}

fn save_index(path: &Path, names: &Index) {
    let Some(directory) = path.parent() else {
        return;
    };
    if fs::create_dir_all(directory).is_err() {
        return;
    }
    let temporary = directory.join(format!("{}.partial", uuid::Uuid::new_v4()));
    let Ok(mut file) = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
    else {
        return;
    };
    let result = serde_json::to_writer(&mut file, names).is_ok() && file.flush().is_ok();
    drop(file);
    if !result || fs::rename(&temporary, path).is_err() {
        let _ = fs::remove_file(&temporary);
    }
}

enum NameMatch<'a> {
    Certain(&'a str),
    Review(Vec<&'a str>),
    Missing,
}

fn match_names<'a>(filename: &str, names: &'a [String]) -> NameMatch<'a> {
    // The exact raw URL was already checked even if the current tree still lists it.
    let alternatives = || names.iter().filter(|name| name.as_str() != filename);
    let key = normalized(filename);
    let equivalent: Vec<_> = alternatives()
        .filter(|name| normalized(name) == key)
        .map(String::as_str)
        .take(MAX_CANDIDATES)
        .collect();
    match equivalent.as_slice() {
        [one] => return NameMatch::Certain(one),
        [] => (),
        _ => return NameMatch::Review(equivalent),
    }

    // Relaxed title matching is for suggestions only. Region, revision, disc,
    // edition, language and hack markers cannot be discarded for automatic matching.
    let title = loose_title(&key);
    let preferred_region = region(filename);
    let mut suggestions: Vec<_> = alternatives()
        .filter_map(|name| {
            let candidate_key = normalized(name);
            let other = loose_title(&candidate_key);
            let score = if title == other {
                1.0
            } else if title.len() >= 8 && title.chars().take(3).eq(other.chars().take(3)) {
                strsim::jaro_winkler(title, other)
            } else {
                return None;
            };
            (score >= 0.90).then(|| {
                let same_region = preferred_region.is_some() && preferred_region == region(name);
                (score, same_region, name.as_str())
            })
        })
        .collect();
    suggestions.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(b.2))
    });
    if suggestions.is_empty() {
        NameMatch::Missing
    } else {
        NameMatch::Review(
            suggestions
                .into_iter()
                .take(MAX_CANDIDATES)
                .map(|(_, _, name)| name)
                .collect(),
        )
    }
}

fn normalized(filename: &str) -> String {
    filename
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn loose_title(filename: &str) -> &str {
    let mut title = filename.strip_suffix(".png").unwrap_or(filename).trim_end();
    while let Some(open) = match title.as_bytes().last() {
        Some(b')') => title.rfind(" ("),
        Some(b']') => title.rfind(" ["),
        _ => None,
    } {
        title = title[..open].trim_end();
    }
    title
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    use super::super::http::HttpResponse;
    use super::*;

    const PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8,
        0xcf, 0xc0, 0xf0, 0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];

    fn rom(system: &str, stem: &str) -> Rom {
        Rom {
            system: system.to_owned(),
            stem: stem.to_owned(),
            path: PathBuf::new(),
        }
    }

    fn http_response(status: u16, body: &[u8]) -> ProviderResult<HttpResponse> {
        Ok(HttpResponse {
            status,
            body: body.to_vec(),
            retry_after: None,
        })
    }

    #[test]
    fn exact_lookup_maps_representative_systems_and_reuses_the_download() {
        for (id, system, stem) in [
            ("gb", "Nintendo - Game Boy", "Super Mario Land (World)"),
            ("gbc", "Nintendo - Game Boy Color", "Shantae (USA)"),
            (
                "gba",
                "Nintendo - Game Boy Advance",
                "Pokemon - FireRed Version (USA)",
            ),
            (
                "snes",
                "Nintendo - Super Nintendo Entertainment System",
                "Super Mario World (USA)",
            ),
            (
                "megadrive",
                "Sega - Mega Drive - Genesis",
                "Golden Axe (World)",
            ),
            ("psx", "Sony - PlayStation", "Crash Bandicoot (USA)"),
            ("arcade", "MAME", "600"),
        ] {
            let expected = format!("/{system}/Named_Boxarts/{stem}.png").replace(' ', "%20");
            let requests = Arc::new(AtomicUsize::new(0));
            let calls = Arc::clone(&requests);
            let http = Http::mock(move |url, limit| {
                assert_eq!(url.host_str(), Some("thumbnails.libretro.com"));
                assert_eq!(url.path(), expected);
                assert_eq!(limit, MAX_IMAGE_BYTES);
                calls.fetch_add(1, Ordering::Relaxed);
                http_response(200, PNG)
            });
            let mut provider = Libretro::new(http, None);
            let cancelled = AtomicBool::new(false);
            let Lookup::Found(artwork) = provider
                .lookup(&rom(id, stem), Media::BoxArt, &cancelled)
                .unwrap()
            else {
                panic!("expected an exact match for {id}");
            };
            assert_eq!(artwork.title, stem);
            assert!(provider.download(&artwork, &cancelled).is_ok());
            assert_eq!(requests.load(Ordering::Relaxed), 1);
        }
    }

    #[test]
    fn mirror_exact_artwork_recovers_missing_or_invalid_cdn_art_without_loading_index() {
        for cdn_status in [404, 200] {
            let http = Http::mock(move |url, _| match url.host_str().unwrap() {
                "thumbnails.libretro.com" => http_response(cdn_status, b"<html>unavailable</html>"),
                "raw.githubusercontent.com" => http_response(200, PNG),
                _ => panic!("exact asset lookup should never request an index"),
            });
            let mut provider = Libretro::new(http, None);
            let cancelled = AtomicBool::new(false);
            let Lookup::Found(artwork) = provider
                .lookup(&rom("gba", "FireRed (USA)"), Media::BoxArt, &cancelled)
                .unwrap()
            else {
                panic!("expected the valid raw asset");
            };
            assert_eq!(artwork.url.host_str(), Some("raw.githubusercontent.com"));
            assert!(provider.download(&artwork, &cancelled).is_ok());
        }
    }

    #[test]
    fn mirror_resolves_same_folder_artwork_aliases() {
        const STEM: &str = "Super Mario Land 2 - 6 Golden Coins (USA, Europe) (Rev 2)";
        const TARGET: &str = "Super Mario Land 2 - 6 Golden Coins (USA, Europe).png";
        let alias = mirror("Nintendo_-_Game_Boy", 0, &thumbnail_name(STEM));
        let artwork = mirror("Nintendo_-_Game_Boy", 0, TARGET);
        let http = Http::mock(move |url, _| match url.host_str() {
            Some("thumbnails.libretro.com") => http_response(404, b""),
            Some("raw.githubusercontent.com") if *url == alias.url => {
                http_response(200, TARGET.as_bytes())
            }
            Some("raw.githubusercontent.com") if *url == artwork.url => http_response(200, PNG),
            _ => panic!("unexpected artwork request: {url}"),
        });
        let mut provider = Libretro::new(http, None);
        let cancelled = AtomicBool::new(false);
        let Lookup::Found(artwork) = provider
            .lookup(&rom("gb", STEM), Media::BoxArt, &cancelled)
            .unwrap()
        else {
            panic!("expected an exact match through the alias");
        };
        assert_eq!(artwork.title, STEM);
        provider.download(&artwork, &cancelled).unwrap();
        provider.download(&artwork, &cancelled).unwrap();
    }

    #[test]
    fn mirror_rejects_aliases_outside_the_artwork_folder_and_chained_aliases() {
        let alias = mirror("Nintendo_-_Game_Boy", 0, "Variant.png");
        let target = mirror("Nintendo_-_Game_Boy", 0, "Shared.png");
        for body in [b"../Other.png".as_slice(), b"Shared.png".as_slice()] {
            let alias_url = alias.url.clone();
            let target_url = target.url.clone();
            let http = Http::mock(move |url, _| {
                if *url == alias_url {
                    return http_response(200, body);
                }
                assert_eq!(body, b"Shared.png");
                assert_eq!(*url, target_url);
                http_response(200, b"Second.png")
            });
            let mut provider = Libretro::new(http, None);
            assert!(matches!(
                provider.download(&alias, &AtomicBool::new(false)),
                Err(ProviderError::Failed(_))
            ));
        }
    }

    #[test]
    fn url_encodes_each_path_segment_after_provider_substitutions() {
        let leaf = thumbnail_name("Pokémon & Co. C# 100%?:`/\\\"");
        assert_eq!(leaf, "Pokémon _ Co. C# 100%______.png");
        let url = make_url(CDN, &["Test System", "Named_Titles", &leaf]);
        assert_eq!(
            url.path(),
            "/Test%20System/Named_Titles/Pok%C3%A9mon%20_%20Co.%20C%23%20100%25______.png"
        );
        assert!(url.fragment().is_none());
        assert!(url.query().is_none());
        assert!(!safe_png_name("../Game.png"));
        assert!(!safe_png_name("dir\\Game.png"));
    }

    #[test]
    fn mirror_index_is_persistent_across_instances_and_media_types() {
        const INDEX: &[u8] = br#"{
            "truncated": false,
            "tree": [
                {"type":"blob","path":"Named_Boxarts/FireRed (USA).png"},
                {"type":"blob","path":"Named_Titles/FireRed (USA).png"},
                {"type":"blob","path":"Named_Boxarts/../evil.png"}
            ]
        }"#;
        let cache = tempfile::tempdir().unwrap();
        let index_requests = Arc::new(AtomicUsize::new(0));
        let calls = Arc::clone(&index_requests);
        let http = Http::mock(move |url, limit| match url.host_str().unwrap() {
            "thumbnails.libretro.com" => http_response(404, b""),
            "api.github.com" => {
                assert_eq!(limit, MAX_INDEX_BYTES);
                assert_eq!(
                    url.path(),
                    "/repos/libretro-thumbnails/Nintendo_-_Game_Boy_Advance/git/trees/master"
                );
                assert_eq!(url.query(), Some("recursive=1"));
                calls.fetch_add(1, Ordering::Relaxed);
                http_response(200, INDEX)
            }
            "raw.githubusercontent.com" if url.path().ends_with("/FireRed%20(USA).png") => {
                http_response(200, PNG)
            }
            "raw.githubusercontent.com" => http_response(404, b""),
            _ => panic!("unexpected host"),
        });
        let game = rom("gba", "FIRERED (USA)");
        let cancelled = AtomicBool::new(false);
        for (media, media_dir) in [
            (Media::BoxArt, "Named_Boxarts"),
            (Media::TitleScreen, "Named_Titles"),
        ] {
            let mut provider = Libretro::new(http.clone(), Some(cache.path().to_path_buf()));
            let Lookup::Found(artwork) = provider.lookup(&game, media, &cancelled).unwrap() else {
                panic!("expected a normalized match from the repository index");
            };
            assert_eq!(artwork.url.host_str(), Some("raw.githubusercontent.com"));
            assert!(artwork.url.path().contains(media_dir));
            assert_eq!(artwork.region.as_deref(), Some("USA"));
            assert!(provider.download(&artwork, &cancelled).is_ok());
        }
        assert_eq!(index_requests.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn variants_and_fuzzy_titles_need_manual_review() {
        let names = [
            "Adventure Quest (Europe).png",
            "Adventure Quest (USA) (Disc 2).png",
            "Adventure Quest (USA) (Rev 1).png",
            "Adventure Quest 2 (USA).png",
        ]
        .map(String::from);
        assert!(matches!(
            match_names("adventure  quest (USA) (disc 2).png", &names),
            NameMatch::Certain("Adventure Quest (USA) (Disc 2).png")
        ));
        for name in [
            "Adventure Quest (Japan).png",
            "Adventure Quest (USA) (Disc 1).png",
            "Adventure Quest (USA) (Rev 2).png",
            "Adventure Quest (USA) [T-Es].png",
            "Adventure Quest (USA) [Hack].png",
            "Adventurr Quest (USA).png",
        ] {
            assert!(
                matches!(match_names(name, &names), NameMatch::Review(_)),
                "{name}"
            );
        }
    }

    #[test]
    fn arcade_misses_skip_the_fuzzy_index() {
        let http = Http::mock(|url, _| {
            assert_ne!(url.host_str(), Some("api.github.com"));
            http_response(404, b"")
        });
        let mut provider = Libretro::new(http, None);
        assert!(matches!(
            provider.lookup(
                &rom("arcade", "sf2ce"),
                Media::BoxArt,
                &AtomicBool::new(false)
            ),
            Ok(Lookup::Missing(_))
        ));
    }

    #[test]
    fn catalog_cooldown_can_be_shared_without_stopping_exact_downloads() {
        let index_requests = Arc::new(AtomicUsize::new(0));
        let calls = Arc::clone(&index_requests);
        let http = Http::mock(move |url, _| match url.host_str().unwrap() {
            "api.github.com" => {
                calls.fetch_add(1, Ordering::Relaxed);
                http_response(403, b"")
            }
            "raw.githubusercontent.com" if url.path().ends_with("/Exact.png") => {
                http_response(200, PNG)
            }
            _ => http_response(404, b""),
        });
        let cancelled = AtomicBool::new(false);
        let mut first_job = Libretro::new(http.clone(), None);
        let mut next_job = Libretro::new(http, None);
        next_job.pauses = first_job.pauses.clone();
        for job in [&mut first_job, &mut next_job] {
            assert!(matches!(
                job.lookup(&rom("gb", "Absent"), Media::BoxArt, &cancelled),
                Err(ProviderError::Paused(_))
            ));
            assert!(matches!(
                job.lookup(&rom("gb", "Exact"), Media::BoxArt, &cancelled),
                Ok(Lookup::Found(_))
            ));
        }
        assert_eq!(index_requests.load(Ordering::Relaxed), 1);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "contacts public Libretro artwork hosts over HTTPS"]
    fn live_libretro_representative_box_art() {
        let mut provider = Libretro::new(Http::default(), None);
        let cancelled = AtomicBool::new(false);
        let mut failed = Vec::new();
        for (system, stem) in [
            ("gb", "Super Mario Land (World)"),
            ("gbc", "Shantae (USA)"),
            ("gba", "Pokemon - FireRed Version (USA)"),
            ("snes", "Super Mario World (USA)"),
            ("megadrive", "Golden Axe (World)"),
            ("psx", "Crash Bandicoot (USA)"),
            ("arcade", "1942 (Revision B)"),
        ] {
            match provider.lookup(&rom(system, stem), Media::BoxArt, &cancelled) {
                Ok(Lookup::Found(candidate)) if candidate.title == stem => {
                    let host = candidate.url.host_str().unwrap_or_default();
                    match provider.download(&candidate, &cancelled) {
                        Ok(_) => eprintln!("{system} {stem}: valid PNG from {host}"),
                        Err(error) => failed.push(format!("{system} {stem}: {error:?}")),
                    }
                }
                Err(error) => failed.push(format!("{system} {stem}: {error:?}")),
                _ => failed.push(format!("{system} {stem}: exact artwork was unavailable")),
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    #[test]
    fn provider_limits_and_unsupported_media_do_not_schedule_more_requests() {
        let requests = Arc::new(AtomicUsize::new(0));
        let calls = Arc::clone(&requests);
        let http = Http::mock(move |_, _| {
            calls.fetch_add(1, Ordering::Relaxed);
            http_response(429, b"")
        });
        let mut provider = Libretro::new(http, None);
        let cancelled = AtomicBool::new(false);
        for (id, media) in [("pico8", Media::BoxArt), ("psx", Media::Cartridge)] {
            assert!(matches!(
                provider.lookup(&rom(id, "Example"), media, &cancelled),
                Ok(Lookup::Unsupported(_))
            ));
        }
        for stem in ["Example", "Example 2"] {
            assert!(matches!(
                provider.lookup(&rom("gb", stem), Media::BoxArt, &cancelled),
                Err(ProviderError::Paused(_))
            ));
        }
        assert_eq!(requests.load(Ordering::Relaxed), 1);
    }
}
