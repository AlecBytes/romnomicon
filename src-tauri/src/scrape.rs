mod http;
mod libretro;
mod screenscraper;

use super::*;
use http::{Http, HttpResponse};
use libretro::Libretro;
use rom_curator_core::{ArtworkKind as Media, ArtworkPublication, ScrapedArtwork};
use screenscraper::ScreenScraper;
use std::collections::{BTreeSet, HashMap, VecDeque};
use url::Url;

const MAX_IMAGE_BYTES: usize = core::MAX_ARTWORK_BYTES as usize;

struct Rom {
    system: String,
    stem: String,
    path: PathBuf,
}

#[derive(Clone)]
struct Candidate {
    title: String,
    provider: &'static str,
    region: Option<String>,
    url: Url,
}

enum Lookup {
    Found(Candidate),
    Review(Vec<Candidate>),
    Missing(String),
    Unsupported(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum ScreenScraperIssue {
    ApiSetupMissing,
    ApiCredentialsRejected,
    PersonalAccount,
    SignInFailed,
}

impl ScreenScraperIssue {
    fn message(self) -> &'static str {
        match self {
            Self::ApiSetupMissing => "ROMnomicon's ScreenScraper API credentials are missing or incomplete. Check the local .env file.",
            Self::ApiCredentialsRejected => "ScreenScraper rejected ROMnomicon's API credentials. Check the local .env file.",
            Self::PersonalAccount => "ScreenScraper could not verify your personal account. Update or disconnect it in Settings.",
            Self::SignInFailed => "ScreenScraper did not identify which credentials failed. Check the API setup and any saved personal login.",
        }
    }
}

#[derive(Clone, Debug)]
enum ProviderError {
    Failed(String),
    Paused(String),
    ScreenScraperAuth(ScreenScraperIssue),
    Cancelled,
}

type ProviderResult<T> = Result<T, ProviderError>;

fn check_cancelled(cancelled: &AtomicBool) -> ProviderResult<()> {
    if cancelled.load(Ordering::Relaxed) {
        Err(ProviderError::Cancelled)
    } else {
        Ok(())
    }
}

impl ProviderError {
    fn message(self) -> String {
        match self {
            Self::Failed(message) | Self::Paused(message) => message,
            Self::ScreenScraperAuth(issue) => issue.message().into(),
            Self::Cancelled => "Artwork scrape cancelled.".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum PreferredProvider {
    #[default]
    Automatic,
    Libretro,
    Screenscraper,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Preferences {
    provider: PreferredProvider,
    media: Media,
    fallback: bool,
    region: String,
    region_fallback: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            provider: PreferredProvider::Automatic,
            media: Media::BoxArt,
            fallback: true,
            region: "rom".into(),
            region_fallback: true,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Service {
    Libretro,
    ScreenScraper,
}

impl Service {
    fn name(self) -> &'static str {
        match self {
            Self::Libretro => "Libretro",
            Self::ScreenScraper => "ScreenScraper",
        }
    }
}

impl Preferences {
    fn providers(&self, media: Media, api_configured: bool) -> (Service, Option<Service>) {
        use Service::*;
        let standard = matches!(
            media,
            Media::BoxArt | Media::Screenshot | Media::TitleScreen
        );
        let first = match self.provider {
            PreferredProvider::Libretro => Libretro,
            PreferredProvider::Screenscraper => ScreenScraper,
            PreferredProvider::Automatic if standard => Libretro,
            PreferredProvider::Automatic => ScreenScraper,
        };
        let second = match first {
            Libretro => Some(ScreenScraper),
            ScreenScraper if standard => Some(Libretro),
            ScreenScraper => None,
        };
        (first, second.filter(|_| self.fallback && api_configured))
    }
}

enum Attempt {
    Download(Candidate, ScrapedArtwork),
    Review(Vec<Candidate>, String),
    Missing(String),
    Unsupported(String),
    Failed(String),
}

impl Attempt {
    fn message(&self) -> &str {
        match self {
            Self::Download(..) => "",
            Self::Review(_, message)
            | Self::Missing(message)
            | Self::Unsupported(message)
            | Self::Failed(message) => message,
        }
    }

    fn append(&mut self, provider: Service, message: &str) {
        let original = match self {
            Self::Download(..) => return,
            Self::Review(_, message)
            | Self::Missing(message)
            | Self::Unsupported(message)
            | Self::Failed(message) => message,
        };
        *original = format!("{original} {}: {message}", provider.name());
    }
}

struct Router {
    http: Http,
    prefs: Preferences,
    api_configured: bool,
    libretro: Libretro,
    screen: Option<ScreenScraper>,
    paused_screen: Option<ProviderError>,
    screen_scraper_issue: Option<ScreenScraperIssue>,
}

impl Router {
    fn new(http: Http, prefs: Preferences, cache: Option<PathBuf>, api_configured: bool) -> Self {
        Self {
            libretro: Libretro::new(http.clone(), cache),
            http,
            prefs,
            api_configured,
            screen: None,
            paused_screen: None,
            screen_scraper_issue: None,
        }
    }

    fn screen(&mut self) -> ProviderResult<&mut ScreenScraper> {
        if let Some(reason) = &self.paused_screen {
            return Err(reason.clone());
        }
        if self.screen.is_none() {
            self.screen = Some(ScreenScraper::new(
                self.http.clone(),
                self.prefs.region.clone(),
                self.prefs.region_fallback,
            )?);
        }
        self.screen
            .as_mut()
            .ok_or_else(|| ProviderError::Failed("ScreenScraper is unavailable.".into()))
    }

    fn attempt(
        &mut self,
        provider: Service,
        rom: &Rom,
        media: Media,
        cancelled: &AtomicBool,
    ) -> ProviderResult<Attempt> {
        let result = match provider {
            Service::Libretro => self.libretro.lookup(rom, media, cancelled),
            Service::ScreenScraper => self
                .screen()
                .and_then(|screen| screen.lookup(rom, media, cancelled)),
        };
        let result = result.and_then(|lookup| {
            Ok(match lookup {
                Lookup::Found(candidate) => {
                    let artwork = self.download(provider, &candidate, cancelled)?;
                    Attempt::Download(candidate, artwork)
                }
                Lookup::Review(candidates) => Attempt::Review(
                    candidates,
                    "Review the suggested titles before downloading.".into(),
                ),
                Lookup::Missing(message) => Attempt::Missing(message),
                Lookup::Unsupported(message) => Attempt::Unsupported(message),
            })
        });
        match result {
            Err(error @ (ProviderError::Paused(_) | ProviderError::ScreenScraperAuth(_))) => {
                if provider == Service::ScreenScraper {
                    self.paused_screen = Some(error.clone());
                }
                Ok(Attempt::Failed(error.message()))
            }
            Err(ProviderError::Failed(message)) => Ok(Attempt::Failed(message)),
            other => other,
        }
    }

    fn download(
        &mut self,
        provider: Service,
        candidate: &Candidate,
        cancelled: &AtomicBool,
    ) -> ProviderResult<ScrapedArtwork> {
        match provider {
            Service::Libretro => self.libretro.download(candidate, cancelled),
            Service::ScreenScraper => {
                let bytes = self.screen()?.download(candidate, cancelled)?;
                ScrapedArtwork::from_png(bytes).map_err(ProviderError::Failed)
            }
        }
    }

    fn acquire(
        &mut self,
        rom: &Rom,
        media: Media,
        cancelled: &AtomicBool,
    ) -> ProviderResult<Attempt> {
        let attempt = self.acquire_with_fallback(rom, media, cancelled)?;
        if !matches!(&attempt, Attempt::Download(..)) {
            if let Some(ProviderError::ScreenScraperAuth(issue)) = self.paused_screen {
                self.screen_scraper_issue.get_or_insert(issue);
            }
        }
        Ok(attempt)
    }

    fn acquire_with_fallback(
        &mut self,
        rom: &Rom,
        media: Media,
        cancelled: &AtomicBool,
    ) -> ProviderResult<Attempt> {
        let (first, second) = self.prefs.providers(media, self.api_configured);
        let mut primary = self.attempt(first, rom, media, cancelled)?;
        if matches!(primary, Attempt::Download(..)) {
            return Ok(primary);
        }
        if let Some(provider) = second {
            let mut alternative = self.attempt(provider, rom, media, cancelled)?;
            match (&primary, &alternative) {
                (_, Attempt::Download(..)) => return Ok(alternative),
                (Attempt::Review(..), _) => {}
                (_, Attempt::Review(..))
                | (Attempt::Unsupported(_), Attempt::Missing(_) | Attempt::Failed(_))
                | (Attempt::Missing(_), Attempt::Failed(_)) => {
                    alternative.append(first, primary.message());
                    return Ok(alternative);
                }
                _ => {}
            }
            primary.append(provider, alternative.message());
        }
        Ok(primary)
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Scope {
    Items,
    System,
    Library,
    Manual,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ScrapeRequest {
    job_id: Uuid,
    library: PathBuf,
    scope: Scope,
    #[serde(default)]
    items: Vec<ListItem>,
    system: Option<String>,
    media: Media,
    #[serde(default)]
    replace: bool,
    choice_id: Option<Uuid>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Downloaded,
    Skipped,
    Unmatched,
    Failed,
    Review,
    Unsupported,
}

#[derive(Serialize)]
struct ScrapeResult {
    item: ListItem,
    status: Status,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    region: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    candidates: Vec<ChoiceView>,
}

impl ScrapeResult {
    fn new(item: &ListItem, status: Status, message: impl Into<String>) -> Self {
        Self {
            item: item.clone(),
            status,
            message: message.into(),
            provider: None,
            region: None,
            candidates: Vec::new(),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Progress {
    job_id: Uuid,
    queued: usize,
    processed: usize,
    downloaded: usize,
    skipped: usize,
    unmatched: usize,
    failed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    current: Option<String>,
}

impl Progress {
    fn record(&mut self, status: Status) {
        self.processed += 1;
        match status {
            Status::Downloaded => self.downloaded += 1,
            Status::Skipped => self.skipped += 1,
            Status::Unmatched | Status::Review | Status::Unsupported => self.unmatched += 1,
            Status::Failed => self.failed += 1,
        }
    }
}

#[derive(Serialize)]
pub(crate) struct ScrapeReport {
    #[serde(flatten)]
    progress: Progress,
    cancelled: bool,
    results: Vec<ScrapeResult>,
    #[serde(rename = "screenScraperIssue", skip_serializing_if = "Option::is_none")]
    screen_scraper_issue: Option<ScreenScraperIssue>,
}

#[derive(Clone)]
struct Choice {
    library: PathBuf,
    item: ListItem,
    media: Media,
    replace: bool,
    prefs: Preferences,
    rom_revision: (u64, std::time::SystemTime),
    candidate: Candidate,
}

fn rom_revision(file: &fs::File) -> ProviderResult<(u64, std::time::SystemTime)> {
    let metadata = file
        .metadata()
        .map_err(|error| ProviderError::Failed(describe(error)))?;
    let modified = metadata
        .modified()
        .map_err(|error| ProviderError::Failed(describe(error)))?;
    Ok((metadata.len(), modified))
}

#[derive(Serialize)]
struct ChoiceView {
    id: Uuid,
    title: String,
    provider: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    region: Option<String>,
}

struct ActiveJob {
    id: Uuid,
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
pub(crate) struct ScrapeState {
    active: Arc<Mutex<Option<ActiveJob>>>,
    choices: Mutex<VecDeque<(Uuid, Choice)>>,
}

struct JobGuard(Arc<Mutex<Option<ActiveJob>>>);

impl Drop for JobGuard {
    fn drop(&mut self) {
        if let Ok(mut active) = self.0.lock() {
            *active = None;
        }
    }
}

impl ScrapeState {
    fn start(&self, id: Uuid) -> Outcome<(JobGuard, Arc<AtomicBool>)> {
        let mut active = self
            .active
            .lock()
            .map_err(|_| "Artwork scraper is unavailable.")?;
        if active.is_some() {
            return Err("An artwork scrape is already running.".into());
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        *active = Some(ActiveJob {
            id,
            cancelled: cancelled.clone(),
        });
        Ok((JobGuard(self.active.clone()), cancelled))
    }

    fn cancel(&self, id: Uuid) -> Outcome<bool> {
        let active = self
            .active
            .lock()
            .map_err(|_| "Artwork scraper is unavailable.")?;
        let Some(job) = active.as_ref().filter(|job| job.id == id) else {
            return Ok(false);
        };
        job.cancelled.store(true, Ordering::Relaxed);
        Ok(true)
    }

    fn choice(&self, id: Uuid) -> Outcome<Choice> {
        self.choices
            .lock()
            .map_err(|_| "Artwork choices are unavailable.")?
            .iter()
            .find_map(|(key, value)| (*key == id).then(|| value.clone()))
            .ok_or_else(|| "This artwork choice expired. Scrape this ROM again.".into())
    }

    fn choices_for(
        &self,
        request: &ScrapeRequest,
        prefs: &Preferences,
        item: &ListItem,
        rom_revision: (u64, std::time::SystemTime),
        candidates: Vec<Candidate>,
    ) -> Outcome<Vec<ChoiceView>> {
        let mut choices = self
            .choices
            .lock()
            .map_err(|_| "Artwork choices are unavailable.")?;
        Ok(candidates
            .into_iter()
            .map(|candidate| {
                let id = Uuid::new_v4();
                let view = ChoiceView {
                    id,
                    title: candidate.title.clone(),
                    provider: candidate.provider,
                    region: candidate.region.clone(),
                };
                choices.push_back((
                    id,
                    Choice {
                        library: request.library.clone(),
                        item: item.clone(),
                        media: request.media,
                        replace: request.replace,
                        prefs: prefs.clone(),
                        rom_revision,
                        candidate,
                    },
                ));
                if choices.len() > 20_000 {
                    choices.pop_front();
                }
                view
            })
            .collect())
    }
}

struct Target {
    item: ListItem,
    rom: Rom,
    relative: String,
}

fn targets(library: &Path) -> Outcome<Vec<Target>> {
    let single = core::catalogue_single_system(library).is_some();
    super::catalogue_entries(library)?
        .into_iter()
        .map(|(item, _)| {
            let relative = if single {
                &item.path
            } else {
                item.pc_hint
                    .as_ref()
                    .ok_or("Choose an exact library entry.")?
            };
            let path = library.join(core::relative(relative)?);
            let stem = path
                .file_stem()
                .and_then(|value| value.to_str())
                .ok_or("Unsupported ROM filename.")?
                .to_owned();
            let rom = Rom {
                system: item.system.clone(),
                stem,
                path,
            };
            Ok(Target {
                relative: relative.to_owned(),
                item,
                rom,
            })
        })
        .collect()
}

enum Work {
    Rom(usize),
    Unavailable(ListItem),
}

fn select_work(
    targets: &[Target],
    request: &ScrapeRequest,
    manual: Option<&Choice>,
) -> Outcome<Vec<Work>> {
    match request.scope {
        Scope::Library => Ok((0..targets.len()).map(Work::Rom).collect()),
        Scope::System => {
            let system = request.system.as_deref().ok_or("Choose a system.")?;
            Ok(targets
                .iter()
                .enumerate()
                .filter_map(|(index, target)| {
                    (target.item.system == system).then_some(Work::Rom(index))
                })
                .collect())
        }
        Scope::Items | Scope::Manual => {
            let items = manual
                .map(|choice| std::slice::from_ref(&choice.item))
                .unwrap_or(&request.items);
            let mut by_identity = HashMap::<(&str, &str), Vec<usize>>::new();
            for (index, target) in targets.iter().enumerate() {
                by_identity
                    .entry((&target.item.system, &target.item.path))
                    .or_default()
                    .push(index);
            }
            let mut seen = BTreeSet::new();
            let mut work = Vec::new();
            for item in items {
                item.validate()?;
                let matches = by_identity.get(&(item.system.as_str(), item.path.as_str()));
                let index = matches.and_then(|matches| {
                    if let Some(hint) = &item.pc_hint {
                        matches
                            .iter()
                            .copied()
                            .find(|&index| targets[index].item.pc_hint.as_ref() == Some(hint))
                    } else {
                        (matches.len() == 1).then(|| matches[0])
                    }
                });
                if let Some(index) = index {
                    if seen.insert(index) {
                        work.push(Work::Rom(index));
                    }
                } else {
                    work.push(Work::Unavailable(item.clone()));
                }
            }
            Ok(work)
        }
    }
}

fn run(
    state: &State,
    scraper: &ScrapeState,
    request: ScrapeRequest,
    channel: Channel<Progress>,
    cancelled: Arc<AtomicBool>,
    http: Http,
) -> Outcome<ScrapeReport> {
    let _access = state.card_access()?;
    let settings = state.snapshot()?;
    if settings.left.as_deref() != Some(&request.library) {
        return Err("Choose and reopen the current Local ROM Library.".into());
    }
    let _library = native::lock_path(&request.library)?;
    let drive = request
        .library
        .ancestors()
        .last()
        .ok_or("The library drive is unavailable.")?;
    if native::sd_identity(drive).is_ok() {
        return Err("Choose a master library outside the handheld SD card before scraping.".into());
    }
    let manual = if request.scope == Scope::Manual {
        let choice = scraper.choice(request.choice_id.ok_or("Choose an artwork candidate.")?)?;
        if choice.library != request.library
            || choice.media != request.media
            || choice.replace != request.replace
            || choice.prefs != settings.scraper
        {
            return Err("Artwork settings changed. Scrape this ROM again.".into());
        }
        Some(choice)
    } else {
        None
    };
    let targets = targets(&request.library)?;
    let store = super::artwork::managed_store(state, &request.library)?;
    let work = select_work(&targets, &request, manual.as_ref())?;
    let mut progress = Progress {
        job_id: request.job_id,
        queued: work.len(),
        processed: 0,
        downloaded: 0,
        skipped: 0,
        unmatched: 0,
        failed: 0,
        current: None,
    };
    let mut results = Vec::new();
    let cache = state.path.parent().map(|path| path.join("artwork-cache"));
    let mut router = Router::new(http, settings.scraper, cache, scraper_api_configured());
    let _ = channel.send(progress.clone());
    for work in work {
        if cancelled.load(Ordering::Relaxed) {
            break;
        }
        let outcome = match work {
            Work::Unavailable(item) => ScrapeResult::new(
                &item,
                Status::Failed,
                "This entry is missing or ambiguous in the current library. Refresh the ROM list.",
            ),
            Work::Rom(index) => {
                let target = &targets[index];
                progress.current = Some(target.item.path.clone());
                let _ = channel.send(progress.clone());
                match scrape_rom(ScrapeWork {
                    state,
                    scraper,
                    request: &request,
                    target,
                    store: &store,
                    manual: manual.as_ref(),
                    router: &mut router,
                    cancelled: &cancelled,
                }) {
                    Ok(outcome) => outcome,
                    Err(ProviderError::Cancelled) => break,
                    Err(ProviderError::ScreenScraperAuth(issue)) => {
                        router.screen_scraper_issue.get_or_insert(issue);
                        ScrapeResult::new(&target.item, Status::Failed, issue.message())
                    }
                    Err(error) => ScrapeResult::new(&target.item, Status::Failed, error.message()),
                }
            }
        };
        progress.record(outcome.status);
        results.push(outcome);
        progress.current = None;
        let _ = channel.send(progress.clone());
    }
    progress.current = None;
    Ok(ScrapeReport {
        progress,
        cancelled: cancelled.load(Ordering::Relaxed),
        results,
        screen_scraper_issue: router.screen_scraper_issue,
    })
}

struct ScrapeWork<'a> {
    state: &'a State,
    scraper: &'a ScrapeState,
    request: &'a ScrapeRequest,
    target: &'a Target,
    store: &'a core::art_library::ArtLibrary,
    manual: Option<&'a Choice>,
    router: &'a mut Router,
    cancelled: &'a AtomicBool,
}

fn scrape_rom(work: ScrapeWork<'_>) -> ProviderResult<ScrapeResult> {
    let ScrapeWork {
        state,
        scraper,
        request,
        target,
        store,
        manual,
        router,
        cancelled,
    } = work;
    let item = &target.item;
    if !request.replace && store.has(&target.relative, request.media) {
        return Ok(ScrapeResult::new(
            item,
            Status::Skipped,
            "Artwork already exists.",
        ));
    }
    let _parents = native::lock_path(
        target
            .rom
            .path
            .parent()
            .ok_or_else(|| ProviderError::Failed("ROM folder is unavailable.".into()))?,
    )
    .map_err(ProviderError::Failed)?;
    let rom_guard = native::open_regular(&target.rom.path).map_err(ProviderError::Failed)?;
    check_cancelled(cancelled)?;
    let acquired = if let Some(choice) = manual {
        if choice.rom_revision != rom_revision(&rom_guard)? {
            return Err(ProviderError::Failed(
                "This ROM changed after the artwork suggestions were found. Scrape it again."
                    .into(),
            ));
        }
        let provider = if choice.candidate.provider == Service::ScreenScraper.name() {
            Service::ScreenScraper
        } else {
            Service::Libretro
        };
        let artwork = router.download(provider, &choice.candidate, cancelled)?;
        Attempt::Download(choice.candidate.clone(), artwork)
    } else {
        router.acquire(&target.rom, request.media, cancelled)?
    };
    check_cancelled(cancelled)?;
    Ok(match acquired {
        Attempt::Download(candidate, artwork) => {
            let settings = state
                .data
                .lock()
                .map_err(|_| ProviderError::Failed("Settings unavailable.".into()))?;
            if settings.left.as_deref() != Some(&request.library) {
                return Err(ProviderError::Failed(
                    "The Local ROM Library changed. Reopen it before scraping again.".into(),
                ));
            }
            let result = store.save(
                &target.relative,
                request.media,
                &artwork,
                request.replace,
                || cancelled.load(Ordering::Relaxed),
            );
            drop(settings);
            let mut result = match result {
                Ok(ArtworkPublication::Downloaded) => {
                    ScrapeResult::new(item, Status::Downloaded, candidate.title)
                }
                Ok(ArtworkPublication::Skipped) => {
                    ScrapeResult::new(item, Status::Skipped, "Artwork appeared during the scrape.")
                }
                Ok(ArtworkPublication::Cancelled) => return Err(ProviderError::Cancelled),
                Err(message) => ScrapeResult::new(item, Status::Failed, message),
            };
            result.provider = Some(candidate.provider);
            result.region = candidate.region;
            result
        }
        Attempt::Review(candidates, message) => {
            let mut result = ScrapeResult::new(item, Status::Review, message);
            result.candidates = scraper
                .choices_for(
                    request,
                    &router.prefs,
                    item,
                    rom_revision(&rom_guard)?,
                    candidates,
                )
                .map_err(ProviderError::Failed)?;
            result
        }
        Attempt::Missing(message) => ScrapeResult::new(item, Status::Unmatched, message),
        Attempt::Unsupported(message) => ScrapeResult::new(item, Status::Unsupported, message),
        Attempt::Failed(message) => ScrapeResult::new(item, Status::Failed, message),
    })
}

#[tauri::command]
pub(crate) async fn scrape_artwork(
    app: AppHandle,
    request: ScrapeRequest,
    progress: Channel<Progress>,
) -> Outcome<ScrapeReport> {
    let (job, cancelled) = app.state::<ScrapeState>().start(request.job_id)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _job = job;
        run(
            &app.state::<State>(),
            &app.state::<ScrapeState>(),
            request,
            progress,
            cancelled,
            Http::default(),
        )
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub(crate) fn cancel_scrape_artwork(
    scraper: tauri::State<'_, ScrapeState>,
    job_id: Uuid,
) -> Outcome<bool> {
    scraper.cancel(job_id)
}

#[tauri::command]
pub(crate) fn update_scraper_settings(
    state: tauri::State<'_, State>,
    mut scraper: Preferences,
) -> Outcome<Settings> {
    if !matches!(
        scraper.region.as_str(),
        "rom" | "us" | "eu" | "jp" | "wor" | "kr" | "au" | "br" | "cn"
    ) {
        return Err("Choose a supported artwork region.".into());
    }
    scraper.fallback &= scraper_api_configured();
    state.update(|settings| {
        settings.scraper = scraper;
        Ok(())
    })?;
    state.snapshot()
}

#[tauri::command]
pub(crate) fn open_screenscraper_registration() -> Outcome<()> {
    #[cfg(windows)]
    {
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

        let url: Vec<u16> = "https://www.screenscraper.fr/membreinscription.php\0"
            .encode_utf16()
            .collect();
        // All strings are null-terminated and valid for the duration of the call.
        let result = unsafe {
            ShellExecuteW(null_mut(), null(), url.as_ptr(), null(), null(), SW_SHOWNORMAL)
        };
        if result as isize > 32 {
            return Ok(());
        }
    }
    Err("Could not open the ScreenScraper sign-up page in your browser.".into())
}

#[tauri::command]
pub(crate) fn scraper_api_configured() -> bool {
    screenscraper::developer_configured()
}

#[tauri::command]
pub(crate) fn scraper_account_status() -> Outcome<screenscraper::CredentialStatus> {
    screenscraper::status()
}

#[tauri::command]
pub(crate) fn save_scraper_account(
    credentials: screenscraper::CredentialUpdate,
) -> Outcome<screenscraper::CredentialStatus> {
    screenscraper::save(credentials)
}

#[tauri::command]
pub(crate) async fn test_scraper_account() -> Outcome<screenscraper::CredentialStatus> {
    tauri::async_runtime::spawn_blocking(|| {
        screenscraper::test(Http::default(), &AtomicBool::new(false))
            .map_err(ProviderError::message)
    })
    .await
    .map_err(describe)?
}

#[tauri::command]
pub(crate) fn disconnect_scraper_account() -> Outcome<screenscraper::CredentialStatus> {
    screenscraper::disconnect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn response(status: u16, body: impl Into<Vec<u8>>) -> ProviderResult<HttpResponse> {
        Ok(HttpResponse {
            status,
            body: body.into(),
            retry_after: None,
        })
    }

    // One grayscale pixel. This fixture is generated data and contains no provider artwork.
    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 0,
        0, 0, 0, 58, 126, 155, 85, 0, 0, 0, 10, 73, 68, 65, 84, 120, 156, 99, 72, 1, 0, 0, 102, 0,
        101, 122, 160, 198, 146, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    fn fixture() -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("target/test-fixtures");
        fs::create_dir_all(&root).unwrap();
        tempfile::tempdir_in(root).unwrap()
    }

    fn put(library: &Path, path: &str, bytes: &[u8]) -> PathBuf {
        let path = library.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn make_state(library: &Path, path: &Path) -> State {
        State {
            data: Mutex::new(Settings {
                left: Some(library.to_path_buf()),
                ..Settings::default()
            }),
            path: path.join("settings.json"),
            mappings: Mutex::new(core::FolderMappings::default()),
            mappings_path: path.join("folder-mappings.json"),
            _instance: fs::File::create(path.join("instance.lock")).unwrap(),
            copying: Mutex::new(None),
            compare: Default::default(),
            card_write: Mutex::new(()),
            card_access: RwLock::new(()),
            artwork: Mutex::new(ArtworkRegistry::default()),
        }
    }

    #[test]
    fn library_job_reports_every_outcome_and_only_publishes_verified_missing_artwork() {
        let temp = fixture();
        let library = temp.path().join("Library");
        let existing = put(&library, "GB/Imgs/Existing.jpg", b"existing image");
        let rom = put(&library, "GB/Exact (USA).gb", b"ROM bytes");
        put(&library, "GB/Existing.gb", b"another ROM");
        put(&library, "GB/Unmatched.gb", b"unmatched ROM");
        put(&library, "GB/Invalid.gb", b"invalid image test");
        put(&library, "GB/one/Same name.gb", b"first variant");
        put(&library, "GB/two/Same name.gb", b"second variant");
        put(&library, "PICO8/Homebrew.p8", b"unsupported ROM");
        let save = put(&library, "GB/Exact (USA).sav", b"save");
        let playlist = put(&library, "RetroArch.lpl", b"playlist");
        let state = make_state(&library, temp.path());
        let store = super::super::artwork::managed_store(&state, &library).unwrap();
        store
            .save(
                "GB/Existing.gb",
                Media::BoxArt,
                &ScrapedArtwork::from_png(PNG.to_vec()).unwrap(),
                false,
                || false,
            )
            .unwrap();
        let scraper = ScrapeState::default();
        let request = ScrapeRequest {
            job_id: Uuid::new_v4(),
            library: library.clone(),
            scope: Scope::Library,
            items: Vec::new(),
            system: None,
            media: Media::BoxArt,
            replace: false,
            choice_id: None,
        };
        // Keep live account configuration out of deterministic tests.
        state.data.lock().unwrap().scraper.provider = PreferredProvider::Libretro;
        state.data.lock().unwrap().scraper.fallback = false;
        let http = Http::mock(|url, _| {
            let path = url.path();
            match url.host_str() {
                Some("api.github.com") => {
                    response(200, json!({"truncated": false, "tree": []}).to_string())
                }
                Some("thumbnails.libretro.com" | "raw.githubusercontent.com")
                    if path.contains("Exact") || path.contains("Same") =>
                {
                    response(200, PNG)
                }
                Some("thumbnails.libretro.com" | "raw.githubusercontent.com")
                    if path.contains("Invalid") =>
                {
                    response(200, b"invalid PNG")
                }
                Some("thumbnails.libretro.com" | "raw.githubusercontent.com")
                    if path.contains("Unmatched") =>
                {
                    response(404, Vec::new())
                }
                _ => panic!("Unexpected request: {url}"),
            }
        });
        let updates = Arc::new(Mutex::new(Vec::new()));
        let updates_for_channel = updates.clone();
        let channel = Channel::new(move |body| {
            updates_for_channel
                .lock()
                .unwrap()
                .push(body.deserialize::<Value>().unwrap());
            Ok(())
        });
        let (guard, cancelled) = scraper.start(request.job_id).unwrap();
        let report = run(&state, &scraper, request, channel, cancelled, http).unwrap();
        drop(guard);
        assert_eq!(report.progress.queued, 7);
        assert_eq!(report.progress.processed, 7);
        assert_eq!(report.progress.downloaded, 3);
        assert_eq!(report.progress.skipped, 1);
        assert_eq!(report.progress.unmatched, 2);
        assert_eq!(report.progress.failed, 1);
        let updates = updates.lock().unwrap();
        assert_eq!(updates.last().unwrap()["downloaded"], 3);
        assert_eq!(updates[0]["jobId"], report.progress.job_id.to_string());
        assert_eq!(
            store.png("GB/Exact (USA).gb", Media::BoxArt).as_deref(),
            Some(PNG)
        );
        assert!(store.has("GB/one/Same name.gb", Media::BoxArt));
        assert!(store.has("GB/two/Same name.gb", Media::BoxArt));
        assert_eq!(fs::read_dir(library.join("GB/Imgs")).unwrap().count(), 1);
        assert_eq!(fs::read(existing).unwrap(), b"existing image");
        assert_eq!(fs::read(rom).unwrap(), b"ROM bytes");
        assert_eq!(fs::read(save).unwrap(), b"save");
        assert_eq!(fs::read(playlist).unwrap(), b"playlist");
    }

    #[test]
    fn job_cancellation_is_scoped_and_releases_the_active_slot() {
        let scraper = ScrapeState::default();
        let id = Uuid::new_v4();
        let (guard, flag) = scraper.start(id).unwrap();
        assert!(scraper.start(Uuid::new_v4()).is_err());
        assert!(!scraper.cancel(Uuid::new_v4()).unwrap());
        assert!(!flag.load(Ordering::Relaxed));
        assert!(scraper.cancel(id).unwrap());
        assert!(flag.load(Ordering::Relaxed));
        drop(guard);
        assert!(!scraper.cancel(id).unwrap());
        assert!(scraper.start(Uuid::new_v4()).is_ok());
    }

    struct ArtCase {
        _temp: tempfile::TempDir,
        library: PathBuf,
        card: PathBuf,
        state: State,
        items: Vec<ListItem>,
    }

    /// Library: New, Bare (no stored art), Other (already on the card).
    fn art_case() -> ArtCase {
        let temp = fixture();
        let library = temp.path().join("Library");
        let card = temp.path().join("Card");
        put(&library, "GB/New.gb", b"new ROM");
        put(&library, "GB/Bare.gb", b"bare ROM");
        put(&library, "GB/Other.gb", b"other ROM");
        // Library-folder art is ignored by transfers; only the store is used.
        put(&library, "GB/Imgs/Bare.png", PNG);
        put(&card, "GB/Other.gb", b"other ROM");
        let state = make_state(&library, temp.path());
        let store = super::super::artwork::managed_store(&state, &library).unwrap();
        let image = ScrapedArtwork::from_png(PNG.to_vec()).unwrap();
        for rom in ["GB/New.gb", "GB/Other.gb"] {
            store
                .save(rom, Media::Screenshot, &image, false, || false)
                .unwrap();
        }
        let items = ["GB/New.gb", "GB/Bare.gb", "GB/Other.gb"]
            .map(|path| ListItem::from_library(path).unwrap())
            .to_vec();
        ArtCase {
            _temp: temp,
            library,
            card,
            state,
            items,
        }
    }

    fn to_card(indexes: &[usize]) -> Vec<core::CopySelection> {
        indexes
            .iter()
            .map(|&index| core::CopySelection {
                index,
                direction: core::CopyDirection::ToCard,
            })
            .collect()
    }

    #[test]
    fn stored_list_art_uploads_offline_with_new_and_existing_roms() {
        use super::super::artwork::{art_targets, proposed_art, publish_art};
        let case = art_case();
        let (library, card) = (&case.library, &case.card);
        let store = super::super::artwork::managed_store(&case.state, library).unwrap();
        let destinations = BTreeMap::new();
        let control = core::CopyControl {
            cancelled: &|| false,
            progress: &|_| {},
            destinations: &destinations,
        };

        // Combined MinUI upload: New has stored art, Bare does not.
        let selections = to_card(&[0, 1]);
        let (comparison, targets) =
            art_targets(library, card, &case.items, &selections, &control).unwrap();
        assert_eq!(targets[&0].1, card.join("GB/New.gb"));
        assert_eq!(targets[&1].1, card.join("GB/Bare.gb"));
        let rows = proposed_art(
            &store,
            Some(Media::Screenshot),
            library,
            &comparison,
            &targets,
            false,
            true,
        );
        let approvals: Vec<_> = rows.iter().filter_map(|row| row.approval.clone()).collect();
        assert_eq!(approvals.len(), 1);
        let mut report =
            core::copy_missing_with(library, card, &case.items, &selections, || Ok(()), &control)
                .unwrap();
        assert_eq!(report.copied, 2, "{:?}", report.issues);
        publish_art(
            rows,
            &approvals,
            &store,
            Some(Media::Screenshot),
            card,
            true,
            || Ok(()),
            &control,
            &mut report,
        );
        assert_eq!(report.artwork_copied, 1, "{:?}", report.artwork_issues);
        assert_eq!(report.artwork_issues.len(), 1);
        assert!(report.artwork_issues[0].contains("Bare.gb"));
        assert!(report.artwork_issues[0].contains("missing locally"));
        assert_eq!(fs::read(card.join("GB/.res/New.gb.png")).unwrap(), PNG);
        assert!(!card.join("GB/.res/Bare.gb.png").exists());
        assert!(!card.join("GB/Imgs").exists());
        assert_eq!(fs::read(card.join("GB/Bare.gb")).unwrap(), b"bare ROM");

        // Artwork-only upload in the Imgs layout: a different card image is preserved.
        put(card, "GB/Imgs/New.png", b"different card image");
        let (comparison, targets) =
            art_targets(library, card, &case.items, &[], &control).unwrap();
        assert!(targets.is_empty());
        let rows = proposed_art(
            &store,
            Some(Media::Screenshot),
            library,
            &comparison,
            &targets,
            true,
            false,
        );
        let approvals: Vec<_> = rows.iter().filter_map(|row| row.approval.clone()).collect();
        assert_eq!(approvals.len(), 1);
        assert_eq!(
            serde_json::to_value(&approvals[0]).unwrap()["destination"],
            json!(card.join("GB").join("Imgs").join("Other.png"))
        );
        let mut report = core::CopyReport::default();
        publish_art(
            rows,
            &approvals,
            &store,
            Some(Media::Screenshot),
            card,
            false,
            || Ok(()),
            &control,
            &mut report,
        );
        assert_eq!(report.artwork_copied, 1, "{:?}", report.artwork_issues);
        assert!(report
            .artwork_issues
            .iter()
            .any(|issue| issue.contains("New.gb") && issue.contains("differs")));
        assert_eq!(fs::read(card.join("GB/Imgs/Other.png")).unwrap(), PNG);
        assert_eq!(
            fs::read(card.join("GB/Imgs/New.png")).unwrap(),
            b"different card image"
        );
        assert_eq!(fs::read(library.join("GB/New.gb")).unwrap(), b"new ROM");
    }

    #[test]
    fn cancelled_artwork_upload_writes_nothing() {
        use super::super::artwork::{art_targets, proposed_art, publish_art};
        let case = art_case();
        let (library, card) = (&case.library, &case.card);
        let store = super::super::artwork::managed_store(&case.state, library).unwrap();
        let destinations = BTreeMap::new();
        let open = core::CopyControl {
            cancelled: &|| false,
            progress: &|_| {},
            destinations: &destinations,
        };
        let (comparison, targets) =
            art_targets(library, card, &case.items, &[], &open).unwrap();
        let rows = proposed_art(
            &store,
            Some(Media::Screenshot),
            library,
            &comparison,
            &targets,
            true,
            true,
        );
        let approvals: Vec<_> = rows.iter().filter_map(|row| row.approval.clone()).collect();
        assert_eq!(approvals.len(), 1);
        let cancelled = core::CopyControl {
            cancelled: &|| true,
            progress: &|_| {},
            destinations: &destinations,
        };
        let mut report = core::CopyReport::default();
        publish_art(
            rows,
            &approvals,
            &store,
            Some(Media::Screenshot),
            card,
            true,
            || Ok(()),
            &cancelled,
            &mut report,
        );
        assert!(report.cancelled);
        assert_eq!(report.artwork_copied, 0);
        assert!(!card.join("GB/.res").exists());
    }

    #[test]
    fn import_preview_flags_an_image_shared_by_several_roms() {
        let temp = fixture();
        let library = temp.path().join("Library");
        put(&library, "GB/Game.gb", b"cartridge");
        put(&library, "GB/Game.zip", b"archive");
        put(&library, "GB/Solo.gb", b"solo");
        let shared = put(&library, "GB/Imgs/Game.png", PNG);
        let solo = put(&library, "GB/Imgs/Solo.png", PNG);
        let state = make_state(&library, temp.path());
        let rows = super::super::artwork::imports(&state, &library).unwrap();
        let rows = serde_json::to_value(rows).unwrap();
        let rows = rows.as_array().unwrap();
        let game: Vec<_> = rows
            .iter()
            .filter(|row| row["item"]["path"].as_str().unwrap().starts_with("Game."))
            .collect();
        assert_eq!(game.len(), 2);
        for row in game {
            assert!(row["candidates"].as_array().unwrap().is_empty());
            assert!(row["issue"].as_str().unwrap().contains("more than one ROM"));
        }
        let solo_row = rows
            .iter()
            .find(|row| row["item"]["path"] == "Solo.gb")
            .unwrap();
        let candidates = solo_row["candidates"].as_array().unwrap();
        assert_eq!(candidates.len(), 1);
        assert!(candidates[0].as_str().unwrap().ends_with("Solo.png"));
        assert_eq!(fs::read(solo).unwrap(), PNG);
        assert!(solo_row["issue"].is_null());
        assert_eq!(fs::read(shared).unwrap(), PNG);
    }
    #[test]
    fn approved_candidate_is_bound_to_the_reviewed_rom_and_media() {
        let temp = fixture();
        let library = temp.path().join("Library");
        let rom = put(&library, "GB/Example.gb", b"rom for review");
        let state = make_state(&library, temp.path());
        state.data.lock().unwrap().scraper.fallback = false;
        let scraper = ScrapeState::default();
        let transport = Http::mock(|url, _| match url.host_str() {
            Some("api.github.com") => response(
                200,
                json!({"truncated": false, "tree": [
                    {"type": "blob", "path": "Named_Boxarts/Example (USA).png"}
                ]})
                .to_string(),
            ),
            Some("raw.githubusercontent.com") if url.path().contains("USA") => response(200, PNG),
            _ => response(404, Vec::new()),
        });
        let invoke = |scope, choice_id, media| {
            let request = ScrapeRequest {
                job_id: Uuid::new_v4(),
                library: library.clone(),
                scope,
                items: Vec::new(),
                system: None,
                media,
                replace: false,
                choice_id,
            };
            let (_guard, cancelled) = scraper.start(request.job_id).unwrap();
            run(
                &state,
                &scraper,
                request,
                Channel::new(|_| Ok(())),
                cancelled,
                transport.clone(),
            )
        };
        let initial = invoke(Scope::Library, None, Media::BoxArt).unwrap();
        assert_eq!(initial.progress.unmatched, 1);
        assert_eq!(initial.progress.downloaded, 0);
        let choice = initial.results[0].candidates[0].id;
        assert!(invoke(Scope::Manual, Some(choice), Media::Screenshot).is_err());
        assert!(!library.join("GB/.previews").exists());
        fs::write(&rom, b"same name, different release").unwrap();
        let stale = invoke(Scope::Manual, Some(choice), Media::BoxArt).unwrap();
        assert_eq!(stale.progress.failed, 1);
        assert!(!library.join("GB/.previews").exists());
        let new = invoke(Scope::Library, None, Media::BoxArt).unwrap();
        let choice = new.results[0].candidates[0].id;
        let accepted = invoke(Scope::Manual, Some(choice), Media::BoxArt).unwrap();
        assert_eq!(accepted.progress.downloaded, 1);
        let store = super::super::artwork::managed_store(&state, &library).unwrap();
        assert_eq!(
            store.png("GB/Example.gb", Media::BoxArt).as_deref(),
            Some(PNG)
        );
        assert!(!library.join("GB/.previews").exists());
        assert_eq!(fs::read(&rom).unwrap(), b"same name, different release");
    }

    #[test]
    fn automatic_uses_libretro_first_and_routes_screen_only_media_directly() {
        let rom = Rom {
            system: "gb".into(),
            stem: "Example (USA)".into(),
            path: PathBuf::new(),
        };
        let http = Http::mock(|url, _| {
            assert_eq!(url.host_str(), Some("thumbnails.libretro.com"));
            response(200, PNG)
        });
        let prefs = Preferences::default();
        let mut router = Router::new(http, prefs.clone(), None, false);
        assert!(matches!(
            router.acquire(&rom, Media::BoxArt, &AtomicBool::new(false)).unwrap(),
            Attempt::Download(candidate, _) if candidate.provider == "Libretro"
        ));
        assert!(prefs.providers(Media::Box3d, false) == (Service::ScreenScraper, None));
        assert!(prefs.providers(Media::Cartridge, false) == (Service::ScreenScraper, None));
        assert!(prefs.providers(Media::Logo, false) == (Service::ScreenScraper, None));
    }

    #[test]
    fn keeps_libretro_review_without_api_setup_even_with_saved_fallback_enabled() {
        let rom = Rom {
            system: "gb".into(),
            stem: "Adventure Quest (USA)".into(),
            path: PathBuf::new(),
        };
        let http = Http::mock(|url, _| match url.host_str() {
            Some("thumbnails.libretro.com" | "raw.githubusercontent.com") => response(404, Vec::new()),
            Some("api.github.com") => response(200, json!({"truncated": false, "tree": [
                {"type": "blob", "path": "Named_Boxarts/Adventure Quest (Europe).png"}
            ]}).to_string()),
            _ => panic!("Unexpected provider request"),
        });
        let prefs = Preferences { fallback: true, ..Preferences::default() };
        let mut router = Router::new(http, prefs, None, false);
        let attempt = router.acquire(&rom, Media::BoxArt, &AtomicBool::new(false)).unwrap();
        assert!(matches!(
            attempt,
            Attempt::Review(candidates, message)
                if candidates.len() == 1 && candidates[0].provider == "Libretro"
                    && message == "Review the suggested titles before downloading."
        ));
        assert_eq!(router.screen_scraper_issue, None);
    }

    #[test]
    fn reports_api_auth_failure_only_for_work_left_unresolved_by_fallback() {
        let temp = fixture();
        let rom = Rom {
            system: "gb".into(),
            stem: "Example".into(),
            path: put(temp.path(), "Example.gb", b"abc"),
        };
        let http = Http::mock(|url, _| match url.host_str() {
            Some("api.screenscraper.fr") => response(403, "provider details"),
            Some("thumbnails.libretro.com") => response(200, PNG),
            _ => panic!("Unexpected provider request"),
        });
        let prefs = Preferences { provider: PreferredProvider::Screenscraper, ..Preferences::default() };
        let mut router = Router::new(http.clone(), prefs, None, true);
        router.screen = Some(ScreenScraper::mock_with_credentials(http));
        let cancel = AtomicBool::new(false);
        assert!(matches!(router.acquire(&rom, Media::BoxArt, &cancel).unwrap(), Attempt::Download(..)));
        assert_eq!(router.screen_scraper_issue, None);
        assert!(matches!(router.acquire(&rom, Media::Box3d, &cancel).unwrap(), Attempt::Failed(_)));
        assert_eq!(router.screen_scraper_issue, Some(ScreenScraperIssue::ApiCredentialsRejected));
    }

    #[test]
    fn falls_back_to_a_verified_hash_and_preserves_media_on_provider_failure() {
        let temp = fixture();
        let rom = Rom {
            system: "gb".into(),
            stem: "Renamed".into(),
            path: put(temp.path(), "Renamed.gb", b"abc"),
        };
        let http = Http::mock(|url, _| {
            match url.host_str() {
                Some("thumbnails.libretro.com" | "raw.githubusercontent.com") => response(404, Vec::new()),
                Some("api.github.com") => response(200, json!({"truncated": false, "tree": []}).to_string()),
                Some("api.screenscraper.fr") => match url.path() {
                    "/api2/systemesListe.php" => response(200, json!({"response": {"systemes": [{"id": "9"}]}}).to_string()),
                    "/api2/jeuInfos.php" => response(200, json!({"response": {"jeu": {
                        "id": "198", "romid": "2", "systeme": {"id": "9"},
                        "noms": [{"text": "Example", "region": "us"}],
                        "roms": [{"id": "2", "romsize": "3", "rommd5": "900150983cd24fb0d6963f7d28e17f72",
                            "regions": {"regions_shortname": ["us"]}}],
                        "medias": [{"type": "box-2D", "region": "us"}]
                    }}}).to_string()),
                    "/api2/mediaJeu.php" => {
                        assert!(url.query_pairs().any(|(key, value)| key == "media" && value == "box-2D(us)"));
                        response(200, PNG)
                    }
                    _ => panic!("Unexpected ScreenScraper request"),
                },
                _ => panic!("Unexpected provider request"),
            }
        });
        let mut router = Router::new(http.clone(), Preferences::default(), None, true);
        router.screen = Some(ScreenScraper::mock_with_credentials(http));
        let cancel = AtomicBool::new(false);
        assert!(matches!(
            router.acquire(&rom, Media::BoxArt, &cancel).unwrap(),
            Attempt::Download(candidate, _) if candidate.provider == "ScreenScraper"
                && candidate.region.as_deref() == Some("us")
        ));
        assert!(matches!(
            router.acquire(&rom, Media::Screenshot, &cancel).unwrap(),
            Attempt::Missing(_)
        ));
        router.prefs.fallback = false;
        assert!(matches!(
            router.acquire(&rom, Media::BoxArt, &cancel).unwrap(),
            Attempt::Missing(_)
        ));
    }
}
