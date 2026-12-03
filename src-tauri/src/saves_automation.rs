//! Automatic save backups while the app is open, retention policy, cleanup and
//! storage checks (see `core::saves::retention`).
//!
//! A bounded background thread (started at app setup, stopped at exit) polls
//! the mounted drives every few seconds with the same enumeration and card
//! marker inspection the SD Cards page uses. A **connection** is a registered
//! card mounted exactly once with its accepted volume identity and a valid
//! marker. The cards connected at startup count as connections once; a drive
//! letter change while the card stays mounted is not a new connection, while a
//! removal and re-insertion is. Each connection is handled at most once: after
//! an attempt the card waits for its next connection. Confirming automatic
//! backups for a connected card counts as its connection.
//!
//! An attempt checks eligibility again (active library, ready catalog, the
//! card's confirmed `ready` opt-in, mounted with the same identity, one
//! unambiguous active save profile, saves found) and records a skip reason
//! otherwise. It runs through the manual backup engine (gamer source
//! `assigned`, session purpose `automatic`), one job at a time: while a manual
//! backup, restore, copy, eject or library job is active the attempt stays
//! queued, and gives up after a bounded wait. Ejecting the card or closing the
//! app interrupts a running attempt, which commits what it captured as an
//! interrupted session. Nothing is ever written to the card and nothing is
//! restored. The last attempt and last success are kept per card and library
//! in the local card registry.
//!
//! Retention policies are local, per library. Cleanup is reviewed first: the
//! preview keeps one backend-owned review bound to the library, the policy and
//! the exact versions and contents; turning on automatic cleanup needs that
//! review. Automatic cleanup runs only after a complete backup commit.
use super::*;
use crate::saves::{card_layout, registered_card, resolve_gamer, source_card};
use rom_curator_core::gamers::{self as store, StoreState};
use rom_curator_core::saves::backup::{self, BackupRequest, Session, SessionPurpose, SessionStatus};
use rom_curator_core::saves::retention::{
    self, CleanupRun, RetentionPolicy, SaveCleanupPreview, SaveCleanupProgress, SaveCleanupReport, SaveIntegrityProgress,
    SaveIntegrityReport, SaveStorageReport,
};
use rom_curator_core::saves::{ambiguous_profile, discover, Discovery, DiscoveryRequest, DiscoveryStatus};
use std::collections::{BTreeSet, VecDeque};
use std::sync::Condvar;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How often the monitor looks at the mounted drives.
const POLL: Duration = Duration::from_secs(5);
/// How long an attempt waits behind other jobs before it is skipped.
const QUEUE_LIMIT: Duration = Duration::from_secs(600);
/// How often the monitor rechecks whether the library and its Saves catalog are usable.
const PAUSE_REFRESH: Duration = Duration::from_secs(30);
/// How long app exit waits for a running attempt to stop.
const STOP_LIMIT: Duration = Duration::from_secs(15);
/// The backup slot ID automatic attempts hold, so manual backups wait for them.
const AUTO_JOB: u32 = u32::MAX;

pub(crate) const OFF: &str = "Automatic backups are off for this card.";
pub(crate) const SHARED: &str = "This card is shared, so it needs a manual backup.";
pub(crate) const NO_GAMER: &str = "This card has no gamer, so it needs a manual backup.";
pub(crate) const NEEDS_CONFIRMATION: &str =
    "The card's gamer or identity changed. Turn on automatic backups again on SD Cards to confirm.";
pub(crate) const MISSING_GAMER: &str = "The card's gamer is not in this library.";
pub(crate) const NOT_CONNECTED: &str = "The card is no longer connected.";
pub(crate) const DUPLICATE: &str = "This card ID is mounted more than once. Resolve the duplicate on SD Cards.";
pub(crate) const IDENTITY_CHANGED: &str =
    "This card's Windows volume identity changed. Confirm the card identity on SD Cards first.";
pub(crate) const INVALID_MARKER: &str = "This card's ROMnomicon details are missing or unreadable.";
pub(crate) const LIBRARY_DRIVE: &str = "The card is the managed library's drive.";
pub(crate) const NO_LIBRARY: &str = "No managed library is open.";
pub(crate) const NO_CATALOG: &str = "The library has no Saves catalog yet. Add a gamer in Settings > Gamers.";
pub(crate) const AMBIGUOUS: &str = "The card has more than one active save profile, so it needs a manual backup.";
pub(crate) const GUEST: &str = "The card is in guest mode, so it needs a manual backup.";
pub(crate) const NO_SAVES: &str = "No saves found on the card.";
pub(crate) const BUSY: &str = "Another job kept the card busy.";
pub(crate) const EJECTING: &str = "The card is being ejected.";
pub(crate) const CLOSING: &str = "ROMnomicon is closing.";
pub(crate) const PREVIEW_FIRST: &str = "Preview the cleanup for this policy first.";

// ----- Persisted status -----

/// `backedUp`/`unchanged`: a complete session; `partial`/`interrupted`: the
/// session's status; `skipped`: not eligible; `failed`: an error before any session.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum AutoBackupOutcome {
    BackedUp,
    Unchanged,
    Partial,
    Interrupted,
    Skipped,
    Failed,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AutoBackupAttempt {
    pub(crate) at: String,
    pub(crate) outcome: AutoBackupOutcome,
    pub(crate) reason: Option<String>,
    pub(crate) session_id: Option<String>,
    pub(crate) gamer_id: Option<String>,
}

impl AutoBackupAttempt {
    fn new(outcome: AutoBackupOutcome, reason: Option<String>) -> Self {
        Self { at: core::cards::now_utc(), outcome, reason, session_id: None, gamer_id: None }
    }
    fn skipped(reason: impl Into<String>) -> Self {
        Self::new(AutoBackupOutcome::Skipped, Some(reason.into()))
    }
    fn succeeded(&self) -> bool {
        matches!(self.outcome, AutoBackupOutcome::BackedUp | AutoBackupOutcome::Unchanged)
    }
}

/// One card's automatic-backup history for one library. Stored locally only.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AutoBackupRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last_attempt: Option<AutoBackupAttempt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last_success: Option<AutoBackupAttempt>,
}

/// Deserializes a library-keyed map, dropping entries that no longer parse
/// instead of failing the whole settings file.
fn lenient_map<'de, D, T>(deserializer: D) -> Result<BTreeMap<String, T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let values = Option::<BTreeMap<String, serde_json::Value>>::deserialize(deserializer)?.unwrap_or_default();
    Ok(values
        .into_iter()
        .filter_map(|(key, value)| serde_json::from_value(value).ok().map(|item| (key, item)))
        .collect())
}

pub(crate) fn lenient_records<'de, D>(deserializer: D) -> Result<BTreeMap<String, AutoBackupRecord>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    lenient_map(deserializer)
}

/// Stored policies; invalid ones are dropped, so the default applies.
pub(crate) fn lenient_policies<'de, D>(deserializer: D) -> Result<BTreeMap<String, RetentionPolicy>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let mut policies: BTreeMap<String, RetentionPolicy> = lenient_map(deserializer)?;
    policies.retain(|_, policy| policy.validate().is_ok());
    Ok(policies)
}

// ----- Wire types -----

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CardState {
    Idle,
    Queued,
    Running,
    WaitingForConnection,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AutoBackupCardStatus {
    card_id: String,
    card_name: String,
    enabled: bool,
    state: CardState,
    last_attempt: Option<AutoBackupAttempt>,
    last_success: Option<AutoBackupAttempt>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum MonitorState {
    Running,
    Paused,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SaveAutomationStatus {
    monitor: MonitorState,
    pause_reason: Option<String>,
    library_id: Option<String>,
    cards: Vec<AutoBackupCardStatus>,
    last_cleanup: Option<SaveCleanupReport>,
}

// ----- Connections (pure) -----

/// One mounted volume and its card marker.
#[derive(Clone, Debug)]
pub(crate) struct Mounted {
    pub(crate) root: PathBuf,
    pub(crate) identity: String,
    pub(crate) file: core::CardFile,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Connection {
    pub(crate) identity: String,
    pub(crate) root: PathBuf,
}

/// The mounted volumes and their markers, as `list_drives` reads them.
fn mounted() -> Vec<Mounted> {
    native::mounted_drives()
        .into_iter()
        .map(|drive| Mounted { file: core::cards::inspect(&drive.root), root: drive.root, identity: drive.identity })
        .collect()
}

/// A registered card's status in a drive snapshot, with its volume when it is
/// mounted exactly once.
pub(crate) fn card_status<'m>(
    card_id: &str,
    binding: &CardBinding,
    mounted: &'m [Mounted],
) -> (cards::CardStatus, Option<&'m Mounted>) {
    let found = mounted
        .iter()
        .filter(|volume| volume.file.record.as_ref().is_some_and(|record| record.card_id == card_id))
        .collect::<Vec<_>>();
    match found.as_slice() {
        [] => (cards::CardStatus::Disconnected, None),
        [volume] if volume.file.status != core::CardStatus::Valid => (cards::CardStatus::InvalidMarker, None),
        [volume] if volume.identity != binding.volume_identity => (cards::CardStatus::IdentityChanged, None),
        [volume] => (cards::CardStatus::Connected, Some(volume)),
        _ => (cards::CardStatus::Duplicate, None),
    }
}

/// The registered cards connected in a drive snapshot: mounted exactly once,
/// with a valid marker and the accepted volume identity.
pub(crate) fn connections(mounted: &[Mounted], registry: &BTreeMap<String, CardBinding>) -> BTreeMap<String, Connection> {
    registry
        .iter()
        .filter_map(|(id, binding)| match card_status(id, binding, mounted) {
            (cards::CardStatus::Connected, Some(volume)) => {
                Some((id.clone(), Connection { identity: volume.identity.clone(), root: volume.root.clone() }))
            }
            _ => None,
        })
        .collect()
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Changes {
    pub(crate) connected: Vec<String>,
    pub(crate) disconnected: Vec<String>,
}

/// New and ended connections between two snapshots. A changed mount root of
/// the same volume is not a new connection.
pub(crate) fn diff(previous: &BTreeMap<String, Connection>, current: &BTreeMap<String, Connection>) -> Changes {
    let mut changes = Changes::default();
    for (id, before) in previous {
        if current.get(id).is_none_or(|now| now.identity != before.identity) {
            changes.disconnected.push(id.clone());
        }
    }
    for (id, now) in current {
        if previous.get(id).is_none_or(|before| before.identity != now.identity) {
            changes.connected.push(id.clone());
        }
    }
    changes
}

// ----- Monitor state -----

#[derive(Debug)]
struct Pending {
    card_id: String,
    since: Instant,
}

/// What the monitor does next.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Next {
    Nothing,
    /// Another job is active; queued attempts wait.
    Wait,
    /// The front attempt waited too long and is skipped.
    GaveUp(String),
    Run(String),
}

#[derive(Debug)]
pub(crate) struct Monitor {
    /// The startup inventory was taken.
    started: bool,
    library_id: Option<String>,
    connections: BTreeMap<String, Connection>,
    states: BTreeMap<String, CardState>,
    queue: VecDeque<Pending>,
    last_cleanup: Option<SaveCleanupReport>,
    /// Why the monitor is paused, refreshed by the monitor thread; `None` until the first check.
    pause: Option<Option<String>>,
    /// When `pause` was last refreshed.
    checked: Option<Instant>,
}

impl Monitor {
    pub(crate) const fn new() -> Self {
        Self {
            started: false,
            library_id: None,
            connections: BTreeMap::new(),
            states: BTreeMap::new(),
            queue: VecDeque::new(),
            last_cleanup: None,
            pause: None,
            checked: None,
        }
    }

    fn state(&self, card_id: &str) -> CardState {
        self.states.get(card_id).copied().unwrap_or(CardState::Idle)
    }

    fn pending(&self, card_id: &str) -> bool {
        matches!(self.state(card_id), CardState::Queued | CardState::Running)
    }

    fn enqueue(&mut self, card_id: &str, now: Instant, front: bool) -> bool {
        if self.pending(card_id) {
            return false;
        }
        let pending = Pending { card_id: card_id.to_owned(), since: now };
        if front {
            self.queue.push_front(pending);
        } else {
            self.queue.push_back(pending);
        }
        self.states.insert(card_id.to_owned(), CardState::Queued);
        true
    }

    /// Forgets per-card state when the active library changes.
    fn set_library(&mut self, library_id: Option<&str>) {
        if self.library_id.as_deref() != library_id {
            self.library_id = library_id.map(str::to_owned);
            self.queue.clear();
            self.states.retain(|_, state| *state == CardState::Running);
            self.last_cleanup = None;
            self.pause = None;
            self.checked = None;
        }
    }

    /// Applies a drive snapshot. New connections of opted-in cards are queued
    /// once; ended connections drop queued attempts and the waiting state.
    /// Returns the cards queued.
    pub(crate) fn observe(
        &mut self,
        current: BTreeMap<String, Connection>,
        enabled: &dyn Fn(&str) -> bool,
        now: Instant,
    ) -> Vec<String> {
        let changes = diff(&self.connections, &current);
        for id in &changes.disconnected {
            self.queue.retain(|pending| &pending.card_id != id);
            if self.state(id) != CardState::Running {
                self.states.remove(id);
            }
        }
        let mut queued = Vec::new();
        for id in &changes.connected {
            if enabled(id) && self.enqueue(id, now, false) {
                queued.push(id.clone());
            }
        }
        self.connections = current;
        self.started = true;
        queued
    }

    /// The owner confirmed automatic backups: a card connected right now gets one attempt.
    pub(crate) fn confirmed(&mut self, card_id: &str, now: Instant) -> bool {
        self.connections.contains_key(card_id) && self.enqueue(card_id, now, false)
    }

    /// An explicit retry runs before automatic attempts.
    pub(crate) fn retry(&mut self, card_id: &str, now: Instant) -> bool {
        self.enqueue(card_id, now, true)
    }

    /// Picks the next attempt. `busy` reports whether another job holds the card or library.
    pub(crate) fn next(&mut self, busy: bool, now: Instant) -> Next {
        let Some(front) = self.queue.front() else {
            return Next::Nothing;
        };
        if now.duration_since(front.since) >= QUEUE_LIMIT {
            let card_id = self.queue.pop_front().map(|pending| pending.card_id).unwrap_or_default();
            self.finish(&card_id);
            return Next::GaveUp(card_id);
        }
        if busy {
            return Next::Wait;
        }
        let card_id = self.queue.pop_front().map(|pending| pending.card_id).unwrap_or_default();
        self.states.insert(card_id.clone(), CardState::Running);
        Next::Run(card_id)
    }

    /// Puts an attempt that found the card busy back at the front, keeping its wait time.
    fn requeue(&mut self, card_id: &str, since: Instant) {
        self.queue.push_front(Pending { card_id: card_id.to_owned(), since });
        self.states.insert(card_id.to_owned(), CardState::Queued);
    }

    /// The attempt for this connection is done: wait for the next connection.
    pub(crate) fn finish(&mut self, card_id: &str) {
        if self.connections.contains_key(card_id) {
            self.states.insert(card_id.to_owned(), CardState::WaitingForConnection);
        } else {
            self.states.remove(card_id);
        }
    }
}

// ----- Eligibility (pure) -----

/// The gamer an automatic backup belongs to, or why the card is skipped. Never
/// chooses a gamer: only the card's confirmed, non-shared assignment counts.
pub(crate) fn eligible_gamer(
    binding: &CardBinding,
    status: cards::CardStatus,
    library: &gamers::LibraryGamers,
) -> Result<store::Gamer, String> {
    let view = gamers::card_gamer(binding, status, Some(library)).ok_or(OFF)?;
    let catalog_error = || library.gamers.as_ref().err().cloned().unwrap_or_else(|| "The Saves catalog is unavailable.".into());
    match view.auto_backup {
        gamers::AutoBackupState::Off => return Err(OFF.into()),
        gamers::AutoBackupState::NeedsConfirmation => return Err(NEEDS_CONFIRMATION.into()),
        gamers::AutoBackupState::Blocked => {
            return Err(if view.shared {
                SHARED.into()
            } else {
                match view.state {
                    gamers::GamerState::Archived => {
                        format!("{} is archived, so automatic backups are off.", view.name.unwrap_or_default())
                    }
                    gamers::GamerState::Missing => MISSING_GAMER.into(),
                    gamers::GamerState::Unavailable => catalog_error(),
                    gamers::GamerState::None => NO_GAMER.into(),
                    gamers::GamerState::Ok => status_reason(status).into(),
                }
            })
        }
        gamers::AutoBackupState::Ready => {}
    }
    if status != cards::CardStatus::Connected {
        return Err(status_reason(status).into());
    }
    let gamers = library.gamers.as_ref().map_err(|_| catalog_error())?;
    let id = binding.gamers.get(&library.id).and_then(|a| a.gamer_id.as_deref()).ok_or(NO_GAMER)?;
    gamers.get(id).cloned().ok_or_else(|| MISSING_GAMER.into())
}

fn status_reason(status: cards::CardStatus) -> &'static str {
    match status {
        cards::CardStatus::Duplicate => DUPLICATE,
        cards::CardStatus::IdentityChanged => IDENTITY_CHANGED,
        cards::CardStatus::InvalidMarker => INVALID_MARKER,
        cards::CardStatus::Connected => "",
        cards::CardStatus::Disconnected | cards::CardStatus::Unregistered => NOT_CONNECTED,
    }
}

/// The files of an automatic backup: every discovered file of the active
/// profiles. Inactive profiles are left out; an unclear profile, guest mode or
/// nothing found means a manual backup is needed.
pub(crate) fn auto_selection(discovery: &Discovery) -> Result<BTreeSet<String>, String> {
    match discovery.status {
        DiscoveryStatus::Scanned => {}
        DiscoveryStatus::NoSaveFolders => return Err("The card has no save folders yet.".into()),
        DiscoveryStatus::Inaccessible => return Err("The card's save folders could not be read.".into()),
        DiscoveryStatus::Unsupported | DiscoveryStatus::UnknownFirmware => {
            return Err("ROMnomicon has no save layout for this card's firmware. Check the firmware in Card details.".into())
        }
        DiscoveryStatus::NeedsConfiguration => {
            return Err("This card's save layout needs more settings, so it needs a manual backup.".into())
        }
    }
    if discovery.rule.is_none() {
        return Err("This card has no save rule, so it needs a manual backup.".into());
    }
    if ambiguous_profile(discovery) {
        return Err(AMBIGUOUS.into());
    }
    let active = discovery.files.iter().filter(|file| file.subprofile.as_deref() != Some("inactive")).collect::<Vec<_>>();
    if active.iter().any(|file| file.subprofile.as_deref() == Some("guest")) {
        return Err(GUEST.into());
    }
    let selected = active.into_iter().map(|file| file.path.clone()).collect::<BTreeSet<_>>();
    if selected.is_empty() {
        return Err(NO_SAVES.into());
    }
    Ok(selected)
}

/// The attempt's outcome from the backup result. `stopped` is why the attempt
/// was stopped (eject, exit, removed card), if it was.
pub(crate) fn outcome_of(result: Outcome<Session>, stopped: Option<String>) -> AutoBackupAttempt {
    match result {
        Ok(session) => {
            let outcome = match session.status {
                SessionStatus::Complete if session.counts.new + session.counts.changed > 0 => AutoBackupOutcome::BackedUp,
                SessionStatus::Complete => AutoBackupOutcome::Unchanged,
                SessionStatus::Partial => AutoBackupOutcome::Partial,
                SessionStatus::Interrupted => AutoBackupOutcome::Interrupted,
            };
            let reason = match session.status {
                SessionStatus::Complete => None,
                SessionStatus::Partial => Some("Some saves could not be read. Check the session on the Saves page.".to_owned()),
                SessionStatus::Interrupted => session.interruption.clone(),
            };
            AutoBackupAttempt {
                session_id: Some(session.id.clone()),
                gamer_id: Some(session.gamer_id.clone()),
                ..AutoBackupAttempt::new(outcome, reason)
            }
        }
        Err(error) if stopped.is_some() => AutoBackupAttempt::new(AutoBackupOutcome::Interrupted, Some(error)),
        Err(error) => AutoBackupAttempt::new(AutoBackupOutcome::Failed, Some(error)),
    }
}

// ----- Policy approval (pure) -----

/// The latest cleanup review, bound to its library, policy and exact plan.
#[derive(Clone, Debug)]
pub(crate) struct CleanupReview {
    token: Option<String>,
    library_id: String,
    policy: RetentionPolicy,
    fingerprint: String,
    /// The review's clock, so the run sees the same age cut-off.
    now_ms: u64,
    used: bool,
}

/// Checks that a policy may be saved. Turning on automatic cleanup, or
/// tightening an automatic policy, needs a review of exactly these limits in
/// this library (its token, or no token when it found nothing to remove).
pub(crate) fn approve(
    policy: &RetentionPolicy,
    current: &RetentionPolicy,
    library_id: &str,
    review: Option<&CleanupReview>,
    token: Option<&str>,
) -> Outcome<()> {
    policy.validate()?;
    if !policy.auto_cleanup || (current.auto_cleanup && policy.keeps_at_least(current)) {
        return Ok(());
    }
    let reviewed = review.is_some_and(|review| {
        review.library_id == library_id
            && review.policy.same_limits(policy)
            && match token {
                Some(token) => review.token.as_deref() == Some(token),
                None => review.token.is_none(),
            }
    });
    if reviewed {
        Ok(())
    } else {
        Err(PREVIEW_FIRST.into())
    }
}

// ----- Shared runtime state -----

struct Automation {
    monitor: Mutex<Monitor>,
    shutdown: AtomicBool,
    wake: Mutex<bool>,
    signal: Condvar,
    /// Lower-case mount roots being ejected.
    ejecting: Mutex<BTreeSet<String>>,
    /// The running attempt's cancellation flag.
    running: Mutex<Option<Arc<AtomicBool>>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

static AUTOMATION: Automation = Automation {
    monitor: Mutex::new(Monitor::new()),
    shutdown: AtomicBool::new(false),
    wake: Mutex::new(false),
    signal: Condvar::new(),
    ejecting: Mutex::new(BTreeSet::new()),
    running: Mutex::new(None),
    thread: Mutex::new(None),
};

/// The latest cleanup review. Running it marks it used; it still approves its policy.
static REVIEW: Mutex<Option<CleanupReview>> = Mutex::new(None);
/// The cleanup or storage check in progress, if any.
static MAINTENANCE: Mutex<Option<ActiveCopy>> = Mutex::new(None);

fn root_key(root: &Path) -> String {
    root.to_string_lossy().to_lowercase()
}

/// Marks a card as being ejected while the guard lives; a running automatic
/// backup of that card stops at its next check.
pub(crate) struct Ejecting(String);

impl Drop for Ejecting {
    fn drop(&mut self) {
        if let Ok(mut roots) = AUTOMATION.ejecting.lock() {
            roots.remove(&self.0);
        }
    }
}

pub(crate) fn ejecting(root: &Path) -> Ejecting {
    let key = root_key(root);
    if let Ok(mut roots) = AUTOMATION.ejecting.lock() {
        roots.insert(key.clone());
    }
    Ejecting(key)
}

fn is_ejecting(root: &Path) -> bool {
    AUTOMATION.ejecting.lock().is_ok_and(|roots| roots.contains(&root_key(root)))
}

fn wake() {
    if let Ok(mut woken) = AUTOMATION.wake.lock() {
        *woken = true;
        AUTOMATION.signal.notify_all();
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_millis() as u64).unwrap_or_default()
}

/// Starts the monitor thread. Called once from app setup.
pub(crate) fn start(app: AppHandle) {
    let spawned = std::thread::Builder::new().name("save-automation".into()).spawn(move || {
        while !AUTOMATION.shutdown.load(Ordering::Relaxed) {
            tick(&app);
            let Ok(mut woken) = AUTOMATION.wake.lock() else { break };
            if !*woken {
                woken = match AUTOMATION.signal.wait_timeout(woken, POLL) {
                    Ok((guard, _)) => guard,
                    Err(_) => break,
                };
            }
            *woken = false;
        }
    });
    if let (Ok(handle), Ok(mut thread)) = (spawned, AUTOMATION.thread.lock()) {
        *thread = Some(handle);
    }
}

/// Stops the monitor at app exit: a running attempt is cancelled and commits
/// what it captured. Waits a bounded time for the thread.
pub(crate) fn stop() {
    AUTOMATION.shutdown.store(true, Ordering::Relaxed);
    if let Ok(running) = AUTOMATION.running.lock() {
        if let Some(cancel) = running.as_ref() {
            cancel.store(true, Ordering::Relaxed);
        }
    }
    wake();
    let Some(handle) = AUTOMATION.thread.lock().ok().and_then(|mut thread| thread.take()) else {
        return;
    };
    let deadline = Instant::now() + STOP_LIMIT;
    while !handle.is_finished() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    if handle.is_finished() {
        let _ = handle.join();
    }
}

/// The confirm-automatic-backups hook: a card connected right now gets one attempt.
pub(crate) fn confirmed(card_id: &str) {
    let queued = AUTOMATION.monitor.lock().is_ok_and(|mut monitor| monitor.confirmed(card_id, Instant::now()));
    if queued {
        wake();
    }
}

/// Whether another backup, restore, copy, eject or card job is active.
fn busy(state: &State) -> bool {
    saves::backup_active()
        || saves_restore::restore_active()
        || state.copying.lock().map_or(true, |copy| copy.is_some())
        || state.card_write.try_lock().is_err()
        || state.card_access.try_read().is_err()
}

fn opted_in(settings: &Settings, library_id: Option<&str>, card_id: &str) -> bool {
    library_id.is_some_and(|library| {
        settings
            .cards
            .get(card_id)
            .and_then(|binding| binding.gamers.get(library))
            .is_some_and(|assignment| assignment.auto_backup)
    })
}

/// One monitor pass: read the drives, queue new connections, run at most one attempt.
fn tick(app: &AppHandle) {
    let state = app.state::<State>();
    let Ok(settings) = state.snapshot() else { return };
    let library_id = settings.managed.as_ref().map(|binding| binding.id.clone());
    // Skip the drive read while a card is being ejected.
    let snapshot = match state.card_access.try_read() {
        Ok(_access) => Some(mounted()),
        Err(_) => None,
    };
    let now = Instant::now();
    let refresh = AUTOMATION
        .monitor
        .lock()
        .is_ok_and(|monitor| monitor.library_id != library_id || monitor.checked.is_none_or(|at| now.duration_since(at) >= PAUSE_REFRESH));
    // Opening the library is kept off the status path; the thread refreshes it now and then.
    let pause = refresh.then(|| pause_reason(&settings));
    let next = {
        let Ok(mut monitor) = AUTOMATION.monitor.lock() else { return };
        monitor.set_library(library_id.as_deref());
        if let Some(pause) = pause {
            monitor.pause = Some(pause);
            monitor.checked = Some(now);
        }
        if let Some(snapshot) = snapshot {
            let current = connections(&snapshot, &settings.cards);
            monitor.observe(current, &|id| opted_in(&settings, library_id.as_deref(), id), now);
        }
        let since = monitor.queue.front().map(|pending| pending.since);
        (monitor.next(busy(&state), now), since)
    };
    match next {
        (Next::GaveUp(card_id), _) => record(&state, &card_id, &AutoBackupAttempt::skipped(BUSY)),
        (Next::Run(card_id), since) => {
            let cancel = Arc::new(AtomicBool::new(false));
            if let Ok(mut running) = AUTOMATION.running.lock() {
                *running = Some(cancel.clone());
            }
            let result = attempt(&state, &card_id, &cancel);
            if let Ok(mut running) = AUTOMATION.running.lock() {
                *running = None;
            }
            let Ok(mut monitor) = AUTOMATION.monitor.lock() else { return };
            match result {
                Some(done) => {
                    monitor.finish(&card_id);
                    drop(monitor);
                    record(&state, &card_id, &done);
                }
                None => monitor.requeue(&card_id, since.unwrap_or(now)),
            }
        }
        _ => {}
    }
}

/// Keeps the attempt in the card's local record for the active library.
fn record(state: &State, card_id: &str, attempt: &AutoBackupAttempt) {
    let _ = state.update(|settings| {
        let Some(library) = settings.managed.as_ref().map(|binding| binding.id.clone()) else {
            return Ok(());
        };
        if let Some(binding) = settings.cards.get_mut(card_id) {
            let entry = binding.auto_backups.entry(library).or_default();
            entry.last_attempt = Some(attempt.clone());
            if attempt.succeeded() {
                entry.last_success = Some(attempt.clone());
            }
        }
        Ok(())
    });
}

/// What an attempt checked before backing up.
struct Ready {
    library: core::managed::Library,
    gamer: store::Gamer,
    root: PathBuf,
    identity: String,
    record: core::CardRecord,
}

/// Checks everything an automatic backup needs, without touching the card beyond its marker.
fn prepare(settings: &Settings, card_id: &str, mounted: &[Mounted]) -> Result<Ready, String> {
    if settings.managed.is_none() {
        return Err(NO_LIBRARY.into());
    }
    let library = managed::active(settings).map_err(|error| format!("The managed library is unavailable: {error}"))?;
    let status = store::status(&library.binding.root, &library.binding.id)?;
    if status.state == StoreState::Missing {
        return Err(NO_CATALOG.into());
    }
    let catalog = gamers::LibraryGamers { id: library.binding.id.clone(), gamers: gamers::ready_gamers(status) };
    let binding = settings.cards.get(card_id).ok_or(NOT_CONNECTED)?;
    let (status, _) = card_status(card_id, binding, mounted);
    let gamer = eligible_gamer(binding, status, &catalog)?;
    let drives = mounted
        .iter()
        .map(|volume| native::MountedDrive {
            root: volume.root.clone(),
            label: String::new(),
            identity: volume.identity.clone(),
            filesystem: String::new(),
        })
        .collect::<Vec<_>>();
    let (root, identity, record) = registered_card(&settings.cards, card_id, &drives, |root| {
        mounted.iter().find(|volume| volume.root == root).map(|volume| volume.file.clone()).unwrap_or_else(|| core::cards::inspect(root))
    })?;
    if identity == library.binding.volume {
        return Err(LIBRARY_DRIVE.into());
    }
    Ok(Ready { library, gamer, root, identity, record })
}

/// Runs one attempt. `None` means another job became active; the attempt is requeued.
fn attempt(state: &State, card_id: &str, cancel: &Arc<AtomicBool>) -> Option<AutoBackupAttempt> {
    let settings = match state.snapshot() {
        Ok(settings) => settings,
        Err(error) => return Some(AutoBackupAttempt::new(AutoBackupOutcome::Failed, Some(error))),
    };
    let ready = match prepare(&settings, card_id, &mounted()) {
        Ok(ready) => ready,
        Err(reason) => return Some(AutoBackupAttempt::skipped(reason)),
    };
    // One job at a time: the backup slot, then the card-access gate (eject waits), then the library writer lock.
    saves::start_backup(AUTO_JOB).ok()?;
    let result = (|| {
        if saves_restore::restore_active() || state.card_write.try_lock().is_err() {
            return None;
        }
        let _access = state.card_access().ok()?;
        let _writer = ready.library.writer().ok()?;
        Some(back_up_card(&settings, &ready, card_id, cancel))
    })();
    let _ = saves::finish_backup();
    result
}

fn back_up_card(settings: &Settings, ready: &Ready, card_id: &str, cancel: &AtomicBool) -> AutoBackupAttempt {
    let (root, identity) = (&ready.root, &ready.identity);
    let stopped = || -> Option<String> {
        if AUTOMATION.shutdown.load(Ordering::Relaxed) || cancel.load(Ordering::Relaxed) {
            Some(CLOSING.into())
        } else if is_ejecting(root) {
            Some(EJECTING.into())
        } else {
            check_card(root, identity).err()
        }
    };
    let check = || stopped().map_or(Ok(()), Err);
    let request = DiscoveryRequest { custom: Vec::new(), retroarch: None, verify_roms: false };
    let discovery = match discover(root, &card_layout(&ready.record), &request, None, &check) {
        Ok(discovery) => discovery,
        Err(error) => {
            let outcome = if stopped().is_some() { AutoBackupOutcome::Interrupted } else { AutoBackupOutcome::Failed };
            return AutoBackupAttempt { gamer_id: Some(ready.gamer.id.clone()), ..AutoBackupAttempt::new(outcome, Some(error)) };
        }
    };
    let selected = match auto_selection(&discovery) {
        Ok(selected) => selected,
        Err(reason) => return AutoBackupAttempt { gamer_id: Some(ready.gamer.id.clone()), ..AutoBackupAttempt::skipped(reason) },
    };
    let library = &ready.library.binding;
    let gamer_source = match settings
        .cards
        .get(card_id)
        .ok_or_else(|| NOT_CONNECTED.to_owned())
        .and_then(|binding| resolve_gamer(binding, &library.id, None, &BTreeMap::from([(ready.gamer.id.clone(), ready.gamer.clone())])))
    {
        Ok((gamer, source)) if gamer.id == ready.gamer.id => source,
        Ok(_) => return AutoBackupAttempt::skipped(NEEDS_CONFIRMATION),
        Err(reason) => return AutoBackupAttempt::skipped(reason),
    };
    let request = BackupRequest {
        library_root: &library.root,
        library_id: &library.id,
        gamer_id: &ready.gamer.id,
        gamer_source,
        card_root: root,
        card: source_card(&ready.record),
        discovery: &discovery,
        selected: &selected,
    };
    let result = backup::back_up_as(&request, SessionPurpose::Automatic, &check, &mut |_| {});
    let complete = result.as_ref().is_ok_and(|session| session.status == SessionStatus::Complete);
    let mut done = outcome_of(result, stopped());
    done.gamer_id.get_or_insert_with(|| ready.gamer.id.clone());
    if complete {
        after_complete_backup(settings, library, &ready.gamer.id);
    }
    done
}

/// Runs automatic cleanup for the gamer after a complete backup commit, when
/// the library's policy says so. The caller holds the library writer lock.
pub(crate) fn after_complete_backup(settings: &Settings, library: &core::managed::Binding, gamer_id: &str) {
    let policy = settings.retention.get(&library.id).copied().unwrap_or_default();
    if !policy.auto_cleanup {
        return;
    }
    let run = CleanupRun {
        library_root: &library.root,
        library_id: &library.id,
        policy: &policy,
        only_gamer: Some(gamer_id),
        expected: None,
        now_ms: now_ms(),
    };
    let report = retention::run_cleanup(&run, &|| Ok(()), &mut |_| {}).unwrap_or_else(|error| SaveCleanupReport {
        at: core::cards::now_utc(),
        issues: vec![format!("Automatic cleanup failed: {error}")],
        ..SaveCleanupReport::default()
    });
    if let Ok(mut monitor) = AUTOMATION.monitor.lock() {
        monitor.last_cleanup = Some(report);
    }
}

// ----- Status -----

fn pause_reason(settings: &Settings) -> Option<String> {
    if settings.managed.is_none() {
        return Some(NO_LIBRARY.into());
    }
    let status = match managed::active(settings).and_then(|lib| store::status(&lib.binding.root, &lib.binding.id)) {
        Ok(status) => status,
        Err(error) => return Some(format!("The managed library is unavailable: {error}")),
    };
    match status.state {
        StoreState::Ready => None,
        StoreState::Missing => Some(NO_CATALOG.into()),
        _ => Some(gamers::ready_gamers(status).err().unwrap_or_else(|| "The Saves catalog is unavailable.".into())),
    }
}

/// Registered cards with an opt-in or a recorded attempt for the library, by name.
fn card_statuses(settings: &Settings, library_id: &str, monitor: &Monitor) -> Vec<AutoBackupCardStatus> {
    let mut cards = settings
        .cards
        .iter()
        .filter_map(|(id, binding)| {
            let enabled = binding.gamers.get(library_id).is_some_and(|assignment| assignment.auto_backup);
            let record = binding.auto_backups.get(library_id).cloned().unwrap_or_default();
            (enabled || record.last_attempt.is_some()).then(|| AutoBackupCardStatus {
                card_id: id.clone(),
                card_name: binding
                    .snapshot
                    .as_ref()
                    .map(|record| record.name.clone())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| binding.last_label.clone()),
                enabled,
                state: monitor.state(id),
                last_attempt: record.last_attempt,
                last_success: record.last_success,
            })
        })
        .collect::<Vec<_>>();
    cards.sort_by(|a, b| a.card_name.to_lowercase().cmp(&b.card_name.to_lowercase()).then_with(|| a.card_id.cmp(&b.card_id)));
    cards
}

/// The monitor's status from in-memory state and settings only: no drive,
/// library or Saves reads, because the SD Cards page polls it.
fn status(settings: &Settings) -> Outcome<SaveAutomationStatus> {
    let library_id = settings.managed.as_ref().map(|binding| binding.id.clone());
    let monitor = AUTOMATION.monitor.lock().map_err(|_| "Automatic backups are unavailable.")?;
    let same_library = monitor.library_id == library_id;
    let pause = if library_id.is_none() {
        Some(NO_LIBRARY.to_owned())
    } else if same_library {
        monitor.pause.clone().flatten()
    } else {
        None
    };
    Ok(SaveAutomationStatus {
        monitor: if pause.is_some() { MonitorState::Paused } else { MonitorState::Running },
        pause_reason: pause,
        cards: library_id.as_deref().map(|id| card_statuses(settings, id, &monitor)).unwrap_or_default(),
        last_cleanup: monitor.last_cleanup.clone().filter(|_| same_library),
        library_id,
    })
}

async fn blocking<T: Send + 'static>(app: AppHandle, job: impl FnOnce(&State) -> Outcome<T> + Send + 'static) -> Outcome<T> {
    tauri::async_runtime::spawn_blocking(move || job(&app.state::<State>())).await.map_err(describe)?
}

fn library_access(state: &State) -> Outcome<std::sync::RwLockReadGuard<'_, ()>> {
    state.card_access.try_read().map_err(|_| "Finish the active library or card job, then try again.".into())
}

fn writer(library: &core::managed::Library) -> Outcome<std::fs::File> {
    library.writer().map_err(|_| "Another library job is running. Try again when it finishes.".into())
}

// ----- Commands -----

#[tauri::command]
pub(crate) async fn save_automation_status(app: AppHandle) -> Outcome<SaveAutomationStatus> {
    blocking(app, |state| status(&state.snapshot()?)).await
}

/// Runs one automatic backup attempt for a connected, ready card now.
#[tauri::command]
pub(crate) async fn retry_auto_backup(app: AppHandle, card_id: String) -> Outcome<SaveAutomationStatus> {
    blocking(app, move |state| {
        let settings = state.snapshot()?;
        {
            let _access = state.card_access()?;
            prepare(&settings, &card_id, &mounted())?;
        }
        AUTOMATION
            .monitor
            .lock()
            .map_err(|_| "Automatic backups are unavailable.")?
            .retry(&card_id, Instant::now());
        wake();
        status(&settings)
    })
    .await
}

fn active_library_id(settings: &Settings) -> Outcome<String> {
    settings.managed.as_ref().map(|binding| binding.id.clone()).ok_or_else(|| "Create or open a managed library first.".into())
}

#[tauri::command]
pub(crate) fn retention_policy(state: tauri::State<'_, State>) -> Outcome<RetentionPolicy> {
    let settings = state.snapshot()?;
    let library = active_library_id(&settings)?;
    Ok(settings.retention.get(&library).copied().unwrap_or_default())
}

/// Saves the library's policy. Never deletes anything.
#[tauri::command]
pub(crate) fn set_retention_policy(
    state: tauri::State<'_, State>,
    policy: RetentionPolicy,
    cleanup_token: Option<String>,
) -> Outcome<RetentionPolicy> {
    let library = active_library_id(&state.snapshot()?)?;
    let review = REVIEW.lock().map_err(|_| "Save cleanup is unavailable.")?.clone();
    state.update(|settings| {
        if settings.managed.as_ref().map(|binding| binding.id.as_str()) != Some(library.as_str()) {
            return Err("The active library changed. Try again.".into());
        }
        let current = settings.retention.get(&library).copied().unwrap_or_default();
        approve(&policy, &current, &library, review.as_ref(), cleanup_token.as_deref())?;
        settings.retention.insert(library.clone(), policy);
        Ok(())
    })?;
    Ok(policy)
}

/// Reviews the cleanup a policy makes now. Read-only.
#[tauri::command]
pub(crate) async fn preview_save_cleanup(app: AppHandle, policy: RetentionPolicy) -> Outcome<SaveCleanupPreview> {
    blocking(app, move |state| {
        let _access = library_access(state)?;
        let lib = managed::active(&state.snapshot()?)?;
        let at = now_ms();
        let plan = retention::plan_cleanup(&lib.binding.root, &lib.binding.id, &policy, None, at)?;
        let token = (!plan.is_empty()).then(|| Uuid::new_v4().to_string());
        *REVIEW.lock().map_err(|_| "Save cleanup is unavailable.")? = Some(CleanupReview {
            token: token.clone(),
            library_id: lib.binding.id.clone(),
            policy,
            fingerprint: plan.fingerprint.clone(),
            now_ms: at,
            used: false,
        });
        Ok(plan.preview(token))
    })
    .await
}

fn start_maintenance(job_id: u32) -> Outcome<Arc<AtomicBool>> {
    let cancelled = Arc::new(AtomicBool::new(false));
    let mut active = MAINTENANCE.lock().map_err(|_| "Save maintenance is unavailable.")?;
    if active.is_some() {
        return Err("A save cleanup or storage check is already running.".into());
    }
    *active = Some(ActiveCopy { id: job_id, cancelled: cancelled.clone() });
    Ok(cancelled)
}

fn finish_maintenance() -> Outcome<()> {
    *MAINTENANCE.lock().map_err(|_| "Save maintenance is unavailable.")? = None;
    Ok(())
}

/// Takes the reviewed cleanup for one run when the token and library match.
fn take_review(token: &str, library_id: &str) -> Outcome<CleanupReview> {
    let mut stored = REVIEW.lock().map_err(|_| "Save cleanup is unavailable.")?;
    let review = stored
        .as_mut()
        .filter(|review| review.token.as_deref() == Some(token) && review.library_id == library_id && !review.used)
        .ok_or(retention::REVIEW_AGAIN)?;
    review.used = true;
    Ok(review.clone())
}

#[tauri::command]
pub(crate) async fn run_save_cleanup(
    app: AppHandle,
    token: String,
    job_id: u32,
    progress: Channel<SaveCleanupProgress>,
) -> Outcome<SaveCleanupReport> {
    let cancelled = start_maintenance(job_id)?;
    let outcome = blocking(app, move |state| {
        let _access = library_access(state)?;
        let lib = managed::active(&state.snapshot()?)?;
        let review = take_review(&token, &lib.binding.id)?;
        let _writer = writer(&lib)?;
        let run = CleanupRun {
            library_root: &lib.binding.root,
            library_id: &lib.binding.id,
            policy: &review.policy,
            only_gamer: None,
            expected: Some(&review.fingerprint),
            now_ms: review.now_ms,
        };
        let check = || if cancelled.load(Ordering::Relaxed) { Err("Cleanup cancelled.".to_owned()) } else { Ok(()) };
        retention::run_cleanup(&run, &check, &mut |update| {
            let _ = progress.send(update.clone());
        })
    })
    .await;
    finish_maintenance()?;
    outcome
}

#[tauri::command]
pub(crate) async fn save_storage_report(app: AppHandle) -> Outcome<SaveStorageReport> {
    blocking(app, |state| {
        let _access = library_access(state)?;
        let lib = managed::active(&state.snapshot()?)?;
        retention::storage_report(&lib.binding.root, &lib.binding.id)
    })
    .await
}

#[tauri::command]
pub(crate) async fn verify_save_storage(
    app: AppHandle,
    job_id: u32,
    progress: Channel<SaveIntegrityProgress>,
) -> Outcome<SaveIntegrityReport> {
    let cancelled = start_maintenance(job_id)?;
    let outcome = blocking(app, move |state| {
        let _access = library_access(state)?;
        let lib = managed::active(&state.snapshot()?)?;
        // Holding the writer lock keeps backups and cleanups from changing contents mid-check.
        let _writer = writer(&lib)?;
        let check = || if cancelled.load(Ordering::Relaxed) { Err("The check was cancelled.".to_owned()) } else { Ok(()) };
        retention::verify_storage(&lib.binding.root, &lib.binding.id, &check, &mut |update| {
            let _ = progress.send(update.clone());
        })
    })
    .await;
    finish_maintenance()?;
    outcome
}

#[tauri::command]
pub(crate) fn cancel_save_maintenance(job_id: u32) -> Outcome<bool> {
    let active = MAINTENANCE.lock().map_err(|_| "Save maintenance is unavailable.")?;
    let Some(job) = active.as_ref().filter(|job| job.id == job_id) else {
        return Ok(false);
    };
    job.cancelled.store(true, Ordering::Relaxed);
    Ok(true)
}

#[cfg(test)]
mod tests;
