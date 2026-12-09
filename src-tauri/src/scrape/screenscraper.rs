mod credentials;
mod hashes;
mod quota;

pub(super) use credentials::{developer_configured, disconnect, save, status};
pub(crate) use credentials::{CredentialStatus, CredentialUpdate};

use std::{
    collections::{HashMap, HashSet},
    sync::{atomic::AtomicBool, LazyLock, Mutex},
    time::{Duration, Instant},
};

use serde_json::Value;
use url::Url;

use super::{
    Candidate, Http, HttpResponse, Lookup, Media, ProviderError, ProviderResult, Rom, ScreenScraperIssue,
    MAX_IMAGE_BYTES,
};
use credentials::Credentials;
use hashes::{hashes, lookup_format, Fingerprints};
use quota::Quota;

const ORIGIN: &str = "https://api.screenscraper.fr/api2/";
const PROVIDER: &str = "ScreenScraper";
const MAX_JSON_BYTES: usize = 8 * 1024 * 1024;
const CACHE_LIMIT: usize = 2048;
const CACHE_DURATION: Duration = Duration::from_secs(24 * 60 * 60);

static LIVE_QUOTA: LazyLock<Mutex<Quota>> = LazyLock::new(|| Mutex::new(Quota::default()));
static LIVE_CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(|| Mutex::new(Cache::default()));

#[derive(Default)]
struct Cache {
    systems: Option<(Instant, HashSet<u64>)>,
    games: HashMap<(u64, Fingerprints), (Instant, GameMatch)>,
}

#[derive(Clone)]
struct GameMatch {
    id: u64,
    titles: Vec<(String, String)>,
    regions: Vec<String>,
    medium_number: Option<u64>,
    images: Vec<GameImage>,
}

#[derive(Clone)]
struct GameImage {
    kind: String,
    region: Option<String>,
    medium_number: Option<u64>,
}

pub(super) struct ScreenScraper {
    credentials: Credentials,
    http: Http,
    region: String,
    region_fallback: bool,
    quota: &'static Mutex<Quota>,
    cache: &'static Mutex<Cache>,
}

impl ScreenScraper {
    pub(super) fn new(http: Http, region: String, region_fallback: bool) -> ProviderResult<Self> {
        Self::with_credentials(
            http,
            credentials::load().map_err(ProviderError::Paused)?,
            region,
            region_fallback,
            &LIVE_QUOTA,
            &LIVE_CACHE,
        )
    }

    fn with_credentials(
        http: Http,
        credentials: Credentials,
        region: String,
        region_fallback: bool,
        quota: &'static Mutex<Quota>,
        cache: &'static Mutex<Cache>,
    ) -> ProviderResult<Self> {
        if credentials.developer.is_none() {
            return Err(ProviderError::ScreenScraperAuth(ScreenScraperIssue::ApiSetupMissing));
        }
        let region = if region == "rom" {
            region
        } else {
            region_code(&region)
                .ok_or_else(|| fail("The preferred ScreenScraper region is invalid."))?
        };
        Ok(Self {
            credentials,
            http,
            region,
            region_fallback,
            quota,
            cache,
        })
    }

    pub(super) fn lookup(
        &mut self,
        rom: &Rom,
        media: Media,
        cancelled: &AtomicBool,
    ) -> ProviderResult<Lookup> {
        let Some(system) = provider_system(&rom.system) else {
            return Ok(Lookup::Unsupported(
                "ScreenScraper has no configured mapping for this system.".into(),
            ));
        };
        let Some(format) = lookup_format(rom) else {
            return Ok(Lookup::Unsupported(
                "ScreenScraper hash lookup requires a supported raw ROM or single ISO. Archive, CHD and disc descriptor hashes are unavailable.".into(),
            ));
        };
        if media == Media::Cartridge && format == "iso" {
            return Ok(Lookup::Unsupported(
                "Cartridge artwork applies to cartridge ROMs.".into(),
            ));
        }
        let fingerprints = hashes(&rom.path, cancelled)?;
        let key = (system, fingerprints.clone());
        let cached_game = self.cache.lock().ok().and_then(|cache| {
            cache
                .games
                .get(&key)
                .filter(|(cached_at, _)| cached_at.elapsed() < CACHE_DURATION)
                .map(|(_, game)| game.clone())
        });
        let game = match cached_game {
            Some(game) => game,
            None => {
                if !self.systems(cancelled)?.contains(&system) {
                    return Ok(Lookup::Unsupported(format!(
                        "ScreenScraper does not list system ID {system}."
                    )));
                }
                let filename = rom
                    .path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .ok_or_else(|| fail("The ROM filename is invalid."))?;
                let mut url = endpoint("jeuInfos.php");
                url.query_pairs_mut().extend_pairs([
                    ("output", "json"),
                    ("systemeid", &system.to_string()),
                    ("romtype", format),
                    ("romnom", filename),
                    ("romtaille", &fingerprints.size.to_string()),
                    ("crc", &fingerprints.crc),
                    ("md5", &fingerprints.md5),
                    ("sha1", &fingerprints.sha1),
                ]);
                let Some(response) = self.json(url, cancelled)? else {
                    return Ok(Lookup::Missing(
                        "ScreenScraper found no ROM with this file hash.".into(),
                    ));
                };
                let Some(game) = verified_game(&response, system, &fingerprints) else {
                    return Ok(Lookup::Missing(
                        "ScreenScraper did not verify this ROM's file hash.".into(),
                    ));
                };
                if let Ok(mut cache) = self.cache.lock() {
                    if cache.games.len() >= CACHE_LIMIT {
                        cache.games.clear();
                    }
                    cache.games.insert(key, (Instant::now(), game.clone()));
                }
                game
            }
        };
        let Some(image) = choose_image(&game, media, &self.region, self.region_fallback) else {
            return Ok(Lookup::Missing(
                "ScreenScraper found the ROM but has no selected artwork for the allowed regions."
                    .into(),
            ));
        };
        let title = game
            .titles
            .iter()
            .find(|(region, _)| Some(region) == image.region.as_ref())
            .or_else(|| game.titles.first())
            .map(|(_, title)| title.clone())
            .unwrap_or_else(|| rom.stem.clone());
        let media_param = image
            .region
            .as_ref()
            .map(|region| format!("{}({region})", image.kind))
            .unwrap_or_else(|| image.kind.clone());
        let mut url = endpoint("mediaJeu.php");
        url.query_pairs_mut()
            .append_pair("systemeid", &system.to_string())
            .append_pair("jeuid", &game.id.to_string())
            .append_pair("media", &media_param)
            .append_pair("outputformat", "png")
            .append_pair("maxwidth", "1200")
            .append_pair("maxheight", "1200");
        Ok(Lookup::Found(Candidate {
            title,
            region: image.region.clone(),
            provider: PROVIDER,
            url,
        }))
    }

    pub(super) fn download(
        &self,
        candidate: &Candidate,
        cancelled: &AtomicBool,
    ) -> ProviderResult<Vec<u8>> {
        if candidate.provider != PROVIDER || candidate.url.path() != "/api2/mediaJeu.php" {
            return Err(fail("The ScreenScraper artwork reference is invalid."));
        }
        let Some(response) = self.request(
            candidate.url.clone(),
            MAX_IMAGE_BYTES,
            cancelled,
            |response| Ok((response, None)),
        )?
        else {
            return Err(fail("ScreenScraper no longer has this artwork."));
        };
        if std::str::from_utf8(&response.body).is_ok_and(|body| body.trim() == "NOMEDIA") {
            return Err(fail("ScreenScraper no longer has this artwork."));
        }
        Ok(response.body)
    }

    fn systems(&self, cancelled: &AtomicBool) -> ProviderResult<HashSet<u64>> {
        if let Some(systems) = self.cache.lock().ok().and_then(|cache| {
            cache
                .systems
                .as_ref()
                .filter(|(cached_at, _)| cached_at.elapsed() < CACHE_DURATION)
                .map(|(_, systems)| systems.clone())
        }) {
            return Ok(systems);
        }
        let response = self.systems_response(cancelled)?;
        let systems = read_systems(&response)?;
        if let Ok(mut cache) = self.cache.lock() {
            cache.systems = Some((Instant::now(), systems.clone()));
        }
        Ok(systems)
    }

    fn systems_response(&self, cancelled: &AtomicBool) -> ProviderResult<Value> {
        let mut url = endpoint("systemesListe.php");
        url.query_pairs_mut().append_pair("output", "json");
        self.json(url, cancelled)?
            .ok_or_else(|| fail("ScreenScraper did not return its system catalogue."))
    }

    fn json(&self, url: Url, cancelled: &AtomicBool) -> ProviderResult<Option<Value>> {
        self.request(url, MAX_JSON_BYTES, cancelled, |response| {
            let mut value = serde_json::from_slice::<Value>(&response.body)
                .map_err(|_| fail("ScreenScraper returned invalid JSON."))?;
            let response = value
                .get_mut("response")
                .map(Value::take)
                .unwrap_or_default();
            if !response.is_object() {
                return Err(fail("ScreenScraper returned an incomplete response."));
            }
            let user = response
                .get("ssuser")
                .filter(|user| user.is_object())
                .cloned();
            Ok((response, user))
        })
    }

    fn request<T>(
        &self,
        mut url: Url,
        limit: usize,
        cancelled: &AtomicBool,
        parse: impl FnOnce(HttpResponse) -> ProviderResult<(T, Option<Value>)>,
    ) -> ProviderResult<Option<T>> {
        authenticate(&mut url, &self.credentials)?;
        quota::request(
            self.quota,
            &self.credentials,
            cancelled,
            url.path() == "/api2/jeuInfos.php",
            || self.http.get(&url, limit, cancelled),
            parse,
        )
    }

    fn test_connection(&self, cancelled: &AtomicBool) -> ProviderResult<CredentialStatus> {
        if let Some(account) = self.credentials.account.as_ref() {
            let mut url = endpoint("ssuserInfos.php");
            url.query_pairs_mut().append_pair("output", "json");
            let response = self
                .json(url, cancelled)?
                .ok_or(ProviderError::ScreenScraperAuth(ScreenScraperIssue::PersonalAccount))?;
            let username = response.pointer("/ssuser/id").and_then(Value::as_str);
            if !username.is_some_and(|id| id.eq_ignore_ascii_case(&account.username)) {
                return Err(ProviderError::ScreenScraperAuth(ScreenScraperIssue::PersonalAccount));
            }
        } else {
            read_systems(&self.systems_response(cancelled)?)?;
        }
        Ok(self.credentials.status())
    }
}

#[cfg(test)]
impl ScreenScraper {
    pub(super) fn mock_with_credentials(http: Http) -> Self {
        let credentials = Credentials {
            developer: Some(credentials::Login {
                username: "test-app".into(),
                password: "app-password&".into(),
            }),
            account: Some(credentials::Login {
                username: "tester".into(),
                password: "player-password+".into(),
            }),
        };
        Self::with_credentials(
            http,
            credentials,
            "rom".into(),
            true,
            Box::leak(Box::new(Mutex::new(Quota::default()))),
            Box::leak(Box::new(Mutex::new(Cache::default()))),
        )
        .unwrap()
    }
}

pub(super) fn test(http: Http, cancelled: &AtomicBool) -> ProviderResult<CredentialStatus> {
    ScreenScraper::new(http, "rom".into(), true)?.test_connection(cancelled)
}

fn fail(message: &str) -> ProviderError {
    ProviderError::Failed(message.into())
}

fn endpoint(endpoint: &str) -> Url {
    Url::parse(ORIGIN).unwrap().join(endpoint).unwrap()
}

fn authenticate(url: &mut Url, credentials: &Credentials) -> ProviderResult<()> {
    if url.scheme() != "https"
        || url.host_str() != Some("api.screenscraper.fr")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !matches!(
            url.path(),
            "/api2/jeuInfos.php"
                | "/api2/mediaJeu.php"
                | "/api2/systemesListe.php"
                | "/api2/ssuserInfos.php"
        )
        || url.query_pairs().any(|(key, _)| {
            matches!(
                key.to_ascii_lowercase().as_str(),
                "devid" | "devpassword" | "softname" | "ssid" | "sspassword"
            )
        })
    {
        return Err(fail("The ScreenScraper request destination is invalid."));
    }
    let developer = credentials
        .developer
        .as_ref()
        .ok_or(ProviderError::ScreenScraperAuth(ScreenScraperIssue::ApiSetupMissing))?;
    let mut query = url.query_pairs_mut();
    query
        .append_pair("devid", &developer.username)
        .append_pair("devpassword", &developer.password)
        .append_pair("softname", "ROMnomicon");
    if let Some(account) = credentials.account.as_ref() {
        query
            .append_pair("ssid", &account.username)
            .append_pair("sspassword", &account.password);
    }
    Ok(())
}

fn provider_system(system: &str) -> Option<u64> {
    Some(match system {
        "megadrive" => 1,
        "sms" => 2,
        "nes" => 3,
        "snes" => 4,
        "gb" => 9,
        "gbc" => 10,
        "virtualboy" => 11,
        "gba" => 12,
        "gg" => 21,
        "n64" => 14,
        "nds" => 15,
        "segacd" => 20,
        "sega32x" => 19,
        "saturn" => 22,
        "atari2600" => 26,
        "lynx" => 28,
        "atari7800" => 41,
        "psx" => 57,
        "psp" => 61,
        "pce" => 31,
        "atari5200" => 40,
        "neogeo" => 142,
        "neogeocd" => 70,
        "arcade" => 75,
        _ => return None,
    })
}

fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn rows(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(rows) => rows.iter().collect(),
        Value::Object(rows) => rows.values().collect(),
        _ => Vec::new(),
    }
}

fn read_systems(response: &Value) -> ProviderResult<HashSet<u64>> {
    let systems: HashSet<_> = rows(&response["systemes"])
        .into_iter()
        .filter_map(|system| number(&system["id"]))
        .collect();
    if systems.is_empty() {
        return Err(fail("ScreenScraper returned no system IDs."));
    }
    Ok(systems)
}

fn verified_game(response: &Value, system: u64, hashes: &Fingerprints) -> Option<GameMatch> {
    let game = response.get("jeu")?;
    let id = number(&game["id"]).filter(|id| *id > 0)?;
    if number(&game["systeme"]["id"]) != Some(system)
        || game["notgame"].as_bool() == Some(true)
        || game["notgame"].as_str() == Some("true")
    {
        return None;
    }
    let dump = [&game["rom"], &response["rom"]]
        .into_iter()
        .chain(rows(&game["roms"]))
        .find(|dump| hashes.matches(dump))?;
    let mut regions: Vec<_> = rows(&dump["regions"]["regions_shortname"])
        .into_iter()
        .filter_map(|value| region_code(value.as_str()?))
        .collect();
    regions.sort();
    regions.dedup();
    let titles = rows(&game["noms"])
        .into_iter()
        .filter_map(|title| {
            Some((
                region_code(title["region"].as_str()?)?,
                title["text"].as_str()?.to_owned(),
            ))
        })
        .collect();
    let images = rows(&game["medias"])
        .into_iter()
        .filter_map(|image| {
            Some(GameImage {
                kind: image["type"].as_str()?.to_owned(),
                region: image["region"].as_str().and_then(region_code),
                medium_number: number(&image["support"]).filter(|number| *number > 0),
            })
        })
        .collect();
    Some(GameMatch {
        id,
        titles,
        regions,
        images,
        medium_number: number(&dump["romnumsupport"]).filter(|number| *number > 0),
    })
}

fn region_code(raw: &str) -> Option<String> {
    (matches!(raw.len(), 2..=5) && raw.bytes().all(|byte| byte.is_ascii_alphabetic()))
        .then(|| raw.to_ascii_lowercase())
}

fn choose_image<'a>(
    game: &'a GameMatch,
    media: Media,
    preference: &str,
    fallback: bool,
) -> Option<&'a GameImage> {
    let formats: &[&str] = match media {
        Media::BoxArt => &["box-2D"],
        Media::Screenshot => &["ss"],
        Media::TitleScreen => &["sstitle"],
        Media::Box3d => &["box-3D"],
        Media::Cartridge => &["support-2D"],
        Media::Logo => &["wheel-hd", "wheel"],
    };
    let mut regions: Vec<&str> = if preference == "rom" {
        game.regions.iter().map(String::as_str).collect()
    } else {
        vec![preference]
    };
    if fallback {
        regions.extend(game.regions.iter().map(String::as_str));
        regions.extend(["wor", "us", "eu", "jp"]);
    }
    game.images
        .iter()
        .filter_map(|image| {
            // Disc-specific images must show the ROM's own disc.
            if image
                .medium_number
                .is_some_and(|number| number != game.medium_number.unwrap_or(1))
            {
                return None;
            }
            let quality = formats.iter().position(|format| image.kind == *format)?;
            let region = image.region.as_deref().unwrap_or("wor");
            let rank = regions
                .iter()
                .position(|preferred| *preferred == region)
                .or_else(|| fallback.then_some(regions.len()))?;
            Some((rank, quality, region, image))
        })
        .min_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)))
        .map(|(_, _, _, image)| image)
}

#[cfg(test)]
mod tests {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    use serde_json::json;

    use super::*;

    #[test]
    fn disc_images_match_the_rom_disc() {
        let image = |medium_number| GameImage {
            kind: "support-2D".into(),
            region: Some("us".into()),
            medium_number,
        };
        let game = |medium_number| GameMatch {
            id: 1,
            titles: Vec::new(),
            regions: vec!["us".into()],
            medium_number,
            images: vec![image(Some(1)), image(Some(2))],
        };
        for (disc, expected) in [(Some(1), 1), (Some(2), 2), (None, 1)] {
            let game = game(disc);
            let chosen = choose_image(&game, Media::Cartridge, "rom", false).unwrap();
            assert_eq!(chosen.medium_number, Some(expected));
        }
    }

    fn http_response(status: u16, body: impl Into<Vec<u8>>) -> HttpResponse {
        HttpResponse {
            status,
            body: body.into(),
            retry_after: None,
        }
    }

    fn jeu_infos() -> Value {
        json!({"response": {"jeu": {
            "id": "198", "romid": "3", "systeme": {"id": "9"},
            "noms": [{"text": "Example", "region": "us"}],
            "roms": [
                {"id": "3", "romsize": "5", "rommd5": "unmatched", "regions": {"regions_shortname": ["jp"]}},
                {"id": "4", "romsize": "3", "rommd5": "900150983cd24fb0d6963f7d28e17f72", "romcrc": "352441C2", "regions": {"regions_shortname": ["us"]}}
            ],
            "medias": [
                {"type": "box-2D", "region": "jp", "url": "https://outside.example/media?sspassword=secret"},
                {"type": "box-2D", "region": "us", "url": "https://outside.example/media?sspassword=secret"},
                {"type": "ss", "region": "wor"},
                {"type": "support-2D", "region": "jp", "support": "2"}
            ]
        }}})
    }

    #[test]
    fn approved_credentials_gate_live_requests() {
        let http =
            Http::mock(|_, _| panic!("Missing developer credentials must prevent all requests"));
        let result = ScreenScraper::with_credentials(
            http,
            Credentials::default(),
            "rom".into(),
            true,
            &LIVE_QUOTA,
            &LIVE_CACHE,
        );
        assert!(
            matches!(result, Err(ProviderError::ScreenScraperAuth(ScreenScraperIssue::ApiSetupMissing)))
        );
    }

    #[test]
    fn resolves_renamed_rom_from_verified_hash_and_downloads_selected_region() {
        let file_directory = tempfile::tempdir().unwrap();
        let path = file_directory.path().join("My Renamed & ROM.gb");
        std::fs::write(&path, b"abc").unwrap();
        let rom = Rom {
            system: "gb".into(),
            stem: "My Renamed & ROM".into(),
            path,
        };
        let requests = Arc::new(AtomicUsize::new(0));
        let counted = requests.clone();
        let http = Http::mock(move |url, limit| {
            counted.fetch_add(1, Ordering::Relaxed);
            assert_eq!(url.host_str(), Some("api.screenscraper.fr"));
            let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
            assert_eq!(query["softname"], "ROMnomicon");
            assert_eq!(query["devpassword"], "app-password&");
            assert_eq!(query["sspassword"], "player-password+");
            match url.path() {
                "/api2/systemesListe.php" => Ok(http_response(
                    200,
                    json!({"response": {"systemes": [{"id": "9"}]}}).to_string(),
                )),
                "/api2/jeuInfos.php" => {
                    assert_eq!(query["systemeid"], "9");
                    assert_eq!(query["romtype"], "rom");
                    assert_eq!(query["romnom"], "My Renamed & ROM.gb");
                    assert_eq!(query["romtaille"], "3");
                    assert_eq!(query["md5"], "900150983cd24fb0d6963f7d28e17f72");
                    assert_eq!(query["sha1"], "a9993e364706816aba3e25717850c26c9cd0d89d");
                    assert_eq!(query["crc"], "352441c2");
                    Ok(http_response(200, jeu_infos().to_string()))
                }
                "/api2/mediaJeu.php" => {
                    assert_eq!(query["media"], "box-2D(us)");
                    assert_eq!(query["outputformat"], "png");
                    assert_eq!(query["jeuid"], "198");
                    assert_eq!(limit, MAX_IMAGE_BYTES);
                    Ok(http_response(200, b"mock image".to_vec()))
                }
                _ => panic!("Unexpected mock endpoint"),
            }
        });
        let cancelled = AtomicBool::new(false);
        let mut scraper = ScreenScraper::mock_with_credentials(http);
        let Lookup::Found(candidate) = scraper.lookup(&rom, Media::BoxArt, &cancelled).unwrap()
        else {
            panic!("Expected one verified regional artwork match");
        };
        assert_eq!(candidate.title, "Example");
        assert_eq!(candidate.region.as_deref(), Some("us"));
        assert!(!candidate.url.as_str().contains("password"));
        assert_eq!(
            scraper.download(&candidate, &cancelled).unwrap(),
            b"mock image"
        );
        assert!(
            matches!(scraper.lookup(&rom, Media::Screenshot, &cancelled), Ok(Lookup::Found(candidate)) if candidate.region.as_deref() == Some("wor"))
        );
        scraper.region = "jp".into();
        scraper.region_fallback = false;
        assert!(matches!(
            scraper.lookup(&rom, Media::Screenshot, &cancelled),
            Ok(Lookup::Missing(_))
        ));
        assert!(matches!(
            scraper.lookup(&rom, Media::Cartridge, &cancelled),
            Ok(Lookup::Missing(_))
        ));
        assert_eq!(requests.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn rejects_unverified_or_conflicting_variants() {
        let fingerprints = Fingerprints {
            size: 3,
            crc: "352441c2".into(),
            md5: "900150983cd24fb0d6963f7d28e17f72".into(),
            sha1: "a9993e364706816aba3e25717850c26c9cd0d89d".into(),
        };
        let mut body = jeu_infos();
        assert!(verified_game(&body["response"], 10, &fingerprints).is_none());
        assert!(verified_game(&body["response"], 9, &fingerprints).is_some());
        body["response"]["jeu"]["roms"][1]["romsha1"] = json!("nonmatching-hash");
        assert!(verified_game(&body["response"], 9, &fingerprints).is_none());
    }

    #[test]
    fn rejects_untrusted_media_urls_before_adding_credentials() {
        let http = Http::mock(|_, _| panic!("Credentials must not be sent to this destination"));
        let scraper = ScreenScraper::mock_with_credentials(http);
        for url in [
            "https://elsewhere.example/api2/mediaJeu.php",
            "https://api.screenscraper.fr/api2/mediaJeu.php?SSID=unexpected",
        ] {
            let candidate = Candidate {
                title: "Example".into(),
                provider: PROVIDER,
                region: None,
                url: Url::parse(url).unwrap(),
            };
            assert!(matches!(
                scraper.download(&candidate, &AtomicBool::new(false)),
                Err(ProviderError::Failed(_))
            ));
        }
    }

    #[test]
    fn connection_response_keeps_password_out_of_errors() {
        let scraper = ScreenScraper::mock_with_credentials(Http::mock(|url, _| {
            assert_eq!(url.path(), "/api2/ssuserInfos.php");
            Ok(http_response(200, "Erreur de login: player-password+ app-password&"))
        }));
        let outcome = scraper.test_connection(&AtomicBool::new(false));
        assert!(
            matches!(&outcome, Err(ProviderError::ScreenScraperAuth(ScreenScraperIssue::SignInFailed)))
        );
        let message = outcome.err().unwrap().message();
        assert!(!message.contains("player-password+") && !message.contains("app-password&"));
    }

    #[test]
    fn connection_test_distinguishes_api_rejection_from_personal_account_failure() {
        for personal_account in [true, false] {
            let mut scraper = ScreenScraper::mock_with_credentials(Http::mock(|_, _| {
                Ok(http_response(403, "app-password&"))
            }));
            if !personal_account {
                scraper.credentials.account = None;
            }
            assert!(matches!(
                scraper.test_connection(&AtomicBool::new(false)),
                Err(ProviderError::ScreenScraperAuth(ScreenScraperIssue::ApiCredentialsRejected))
            ));
        }
        for body in [
            "Erreur de login : Vérifier vos identifiants utilisateur !",
            r#"{"response":{"ssuser":{"id":"different-account"}}}"#,
        ] {
            let scraper = ScreenScraper::mock_with_credentials(Http::mock(move |_, _| {
                Ok(http_response(200, body))
            }));
            assert!(matches!(
                scraper.test_connection(&AtomicBool::new(false)),
                Err(ProviderError::ScreenScraperAuth(ScreenScraperIssue::PersonalAccount))
            ));
        }
    }
}
