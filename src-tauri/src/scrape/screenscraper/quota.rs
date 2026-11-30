use std::{
    collections::HashMap,
    sync::{atomic::AtomicBool, Mutex, MutexGuard, TryLockError},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::Value;

use super::{credentials::Credentials, fail, number, HttpResponse, ProviderError, ProviderResult};
use crate::scrape::{check_cancelled, ScreenScraperIssue};

const BACKOFF: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const CANCEL_CHECK: Duration = Duration::from_millis(25);
const MINUTE_LIMIT: &str = "ScreenScraper is temporarily rate-limited. Try again later.";
const DAY_LIMIT: &str = "ScreenScraper's daily request quota is exhausted.";
const NEGATIVE_LIMIT: &str = "ScreenScraper's daily unmatched-ROM quota is exhausted.";
const SERVICE_PAUSED: &str = "ScreenScraper is temporarily unavailable for this account.";

#[derive(Default)]
pub(super) struct Quota {
    cooldown: Option<(Instant, &'static str)>,
    accounts: HashMap<(String, Option<String>), Allowance>,
}

#[derive(Default)]
struct Allowance {
    day_until: Option<Instant>,
    daily: Option<u64>,
    unmatched: Option<u64>,
    interval: Option<Duration>,
    last_started: Option<Instant>,
    thread_count: Option<u64>,
}

impl Allowance {
    fn start(&mut self, cancelled: &AtomicBool) -> ProviderResult<()> {
        check_cancelled(cancelled)?;
        if self.day_until.is_some_and(|day| day <= Instant::now()) {
            self.day_until = None;
            self.daily = None;
            self.unmatched = None;
            self.thread_count = None;
            self.interval = None;
        }
        if self.daily == Some(0) {
            return Err(ProviderError::Paused(DAY_LIMIT.into()));
        }
        if self.unmatched == Some(0) {
            return Err(ProviderError::Paused(NEGATIVE_LIMIT.into()));
        }
        if self.thread_count == Some(0) {
            return Err(ProviderError::Paused(SERVICE_PAUSED.into()));
        }
        if let Some((last, interval)) = self.last_started.zip(self.interval) {
            wait(last, interval, cancelled)?;
        }
        self.last_started = Some(Instant::now());
        if let Some(daily) = self.daily.as_mut() {
            *daily = daily.saturating_sub(1);
        }
        Ok(())
    }

    fn update(&mut self, user: &Value) {
        self.thread_count = number(&user["maxthreads"]);
        if let Some(requests) =
            number(&user["maxrequestspermin"]).or_else(|| number(&user["maxrequestsperdmin"]))
        {
            if requests == 0 {
                self.thread_count = Some(0);
            } else {
                self.interval = Some(Duration::from_nanos(60_000_000_000u64.div_ceil(requests)));
            }
        }
        if let Some((limit, used)) =
            number(&user["maxrequestsperday"]).zip(number(&user["requeststoday"]))
        {
            self.daily = Some(limit.saturating_sub(used));
        }
        if let Some((limit, used)) =
            number(&user["maxrequestskoperday"]).zip(number(&user["requestskotoday"]))
        {
            self.unmatched = Some(limit.saturating_sub(used));
        }
        self.day_until = Some(Instant::now() + until_utc_midnight());
    }
}

fn wait(started: Instant, interval: Duration, cancelled: &AtomicBool) -> ProviderResult<()> {
    loop {
        check_cancelled(cancelled)?;
        let remaining = interval.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return Ok(());
        }
        thread::sleep(remaining.min(CANCEL_CHECK));
    }
}

fn until_utc_midnight() -> Duration {
    // The provider counts days in French time. UTC midnight is after that reset,
    // in both CET and CEST, and avoids restarting a depleted quota early.
    let unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Duration::from_secs(DAY.as_secs() - unix.as_secs() % DAY.as_secs())
}

fn lock<'a>(
    quota: &'a Mutex<Quota>,
    cancelled: &AtomicBool,
) -> ProviderResult<MutexGuard<'a, Quota>> {
    loop {
        check_cancelled(cancelled)?;
        match quota.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(TryLockError::WouldBlock) => thread::sleep(CANCEL_CHECK),
            Err(TryLockError::Poisoned(_)) => {
                return Err(fail("ScreenScraper request scheduling is unavailable."))
            }
        }
    }
}

fn account_key(credentials: &Credentials) -> (String, Option<String>) {
    let developer = credentials
        .developer
        .as_ref()
        .map(|login| login.username.to_ascii_lowercase())
        .unwrap_or_default();
    let account = credentials
        .account
        .as_ref()
        .map(|login| login.username.to_ascii_lowercase());
    (developer, account)
}

pub(super) fn request<T>(
    quota: &Mutex<Quota>,
    credentials: &Credentials,
    cancelled: &AtomicBool,
    game_lookup: bool,
    mut send: impl FnMut() -> ProviderResult<HttpResponse>,
    parse: impl FnOnce(HttpResponse) -> ProviderResult<(T, Option<Value>)>,
) -> ProviderResult<Option<T>> {
    // A single request gate covers lookup, media and account testing for the process.
    let mut quota = lock(quota, cancelled)?;
    if let Some((until, message)) = quota.cooldown {
        if Instant::now() < until {
            return Err(ProviderError::Paused(message.into()));
        }
        quota.cooldown = None;
    }
    let account = quota.accounts.entry(account_key(credentials)).or_default();
    account.start(cancelled)?;
    let mut response = send()?;
    if matches!(response.status, 408 | 500 | 502 | 503 | 504) {
        let backoff = response.retry_after.unwrap_or(Duration::from_millis(500));
        if backoff <= Duration::from_secs(3) {
            wait(Instant::now(), backoff, cancelled)?;
            account.start(cancelled)?;
            response = send()?;
        }
    }
    check_cancelled(cancelled)?;
    match response.status {
        200 => {
            if let Some(issue) = login_error(&response.body) {
                return Err(ProviderError::ScreenScraperAuth(issue));
            }
            let (result, reported_quota) = parse(response)?;
            if let Some(report) = reported_quota {
                account.update(&report);
            }
            Ok(Some(result))
        }
        404 => {
            if let Some(unmatched) = account.unmatched.as_mut().filter(|_| game_lookup) {
                *unmatched = unmatched.saturating_sub(1);
            }
            Ok(None)
        }
        401 | 423 | 429 | 430 | 431 => {
            let (message, minimum) = match response.status {
                429 => (MINUTE_LIMIT, BACKOFF),
                430 => (DAY_LIMIT, until_utc_midnight()),
                431 => (NEGATIVE_LIMIT, until_utc_midnight()),
                _ => (SERVICE_PAUSED, BACKOFF),
            };
            let wait = response.retry_after.unwrap_or_default().max(minimum);
            let now = Instant::now();
            quota.cooldown = Some((now.checked_add(wait).unwrap_or(now + DAY), message));
            Err(ProviderError::Paused(message.into()))
        }
        403 => Err(ProviderError::ScreenScraperAuth(ScreenScraperIssue::ApiCredentialsRejected)),
        426 => Err(ProviderError::Paused(
            "ScreenScraper refused this application version. Update ROMnomicon or use Libretro."
                .into(),
        )),
        status => Err(ProviderError::Failed(format!(
            "ScreenScraper returned HTTP {status}."
        ))),
    }
}

fn login_error(body: &[u8]) -> Option<ScreenScraperIssue> {
    let prefix = &body[..body.len().min(256)];
    let prefix = String::from_utf8_lossy(prefix)
        .trim_start_matches('\u{feff}')
        .trim_start()
        .to_lowercase();
    let detail = prefix.strip_prefix("erreur de login")?.trim_start();
    let detail = detail.trim_start_matches(':').trim_start();
    Some(if detail.starts_with("vérifier vos identifiants développeur") {
        ScreenScraperIssue::ApiCredentialsRejected
    } else if detail.starts_with("vérifier vos identifiants utilisateur") {
        ScreenScraperIssue::PersonalAccount
    } else {
        ScreenScraperIssue::SignInFailed
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;

    use super::*;

    fn response(status: u16) -> ProviderResult<HttpResponse> {
        Ok(HttpResponse {
            status,
            body: Vec::new(),
            retry_after: None,
        })
    }

    #[test]
    fn remote_limits_pause_further_requests() {
        for status in [429, 430, 431] {
            let quota = Mutex::new(Quota::default());
            let credentials = Credentials::default();
            let cancelled = AtomicBool::new(false);
            let first = request(
                &quota,
                &credentials,
                &cancelled,
                true,
                || response(status),
                |_| Ok(((), None)),
            );
            let second = request(
                &quota,
                &credentials,
                &cancelled,
                false,
                || panic!("Must honor provider pause"),
                |_| Ok(((), None)),
            );
            assert!(
                matches!((first, second), (Err(ProviderError::Paused(first)), Err(ProviderError::Paused(second))) if first == second)
            );
        }
    }

    #[test]
    fn respects_reported_daily_allowance_at_request_start() {
        let quota = Mutex::new(Quota::default());
        let credentials = Credentials::default();
        let cancelled = AtomicBool::new(false);
        request(
            &quota,
            &credentials,
            &cancelled,
            false,
            || response(200),
            |_| {
                Ok((
                    (),
                    Some(json!({"maxrequestsperday": "10000", "requeststoday": 10000})),
                ))
            },
        )
        .unwrap();
        let result = request(
            &quota,
            &credentials,
            &cancelled,
            true,
            || panic!("Must respect reported daily allowance"),
            |_| Ok(((), None)),
        );
        assert!(matches!(result, Err(ProviderError::Paused(message)) if message == DAY_LIMIT));
    }

    #[test]
    fn quota_wait_is_cancellable() {
        let quota = Mutex::new(Quota::default());
        let credentials = Credentials::default();
        let cancelled = AtomicBool::new(false);
        request(
            &quota,
            &credentials,
            &cancelled,
            false,
            || response(200),
            |_| Ok(((), Some(json!({"maxrequestspermin": "1"})))),
        )
        .unwrap();
        thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(30));
                cancelled.store(true, Ordering::Relaxed);
            });
            let result = request(
                &quota,
                &credentials,
                &cancelled,
                true,
                || panic!("Must not begin during minute-limit cooldown"),
                |_| Ok(((), None)),
            );
            assert!(matches!(result, Err(ProviderError::Cancelled)));
        });
    }

    #[test]
    fn account_test_and_download_share_a_single_request_gate() {
        let quota = Mutex::new(Quota::default());
        let credentials = Credentials::default();
        let cancelled = AtomicBool::new(false);
        let active = AtomicUsize::new(0);
        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    request(
                        &quota,
                        &credentials,
                        &cancelled,
                        false,
                        || {
                            assert_eq!(active.fetch_add(1, Ordering::SeqCst), 0);
                            thread::sleep(Duration::from_millis(10));
                            active.fetch_sub(1, Ordering::SeqCst);
                            response(200)
                        },
                        |_| Ok(((), None)),
                    )
                    .unwrap();
                });
            }
        });
    }
}
