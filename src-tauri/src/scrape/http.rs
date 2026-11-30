use super::{check_cancelled, ProviderError, ProviderResult};
use std::{
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};
use url::Url;

#[cfg(test)]
type Mock = dyn Fn(&Url, usize) -> ProviderResult<HttpResponse> + Send + Sync;

#[derive(Clone, Default)]
pub(super) struct Http {
    #[cfg(test)]
    mock: Option<std::sync::Arc<Mock>>,
}

pub(super) struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
    pub retry_after: Option<Duration>,
}

impl Http {
    #[cfg(test)]
    pub fn mock(
        mock: impl Fn(&Url, usize) -> ProviderResult<HttpResponse> + Send + Sync + 'static,
    ) -> Self {
        Self {
            mock: Some(std::sync::Arc::new(mock)),
        }
    }

    pub fn get(
        &self,
        url: &Url,
        max_bytes: usize,
        cancelled: &AtomicBool,
    ) -> ProviderResult<HttpResponse> {
        check_cancelled(cancelled)?;
        if url.scheme() != "https"
            || !matches!(
                url.host_str(),
                Some(
                    "thumbnails.libretro.com"
                        | "api.github.com"
                        | "raw.githubusercontent.com"
                        | "api.screenscraper.fr"
                )
            )
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(ProviderError::Failed(
                "Unrecognized artwork provider address.".into(),
            ));
        }

        for attempt in 0..=2 {
            let result = self.request(url, max_bytes, cancelled);
            check_cancelled(cancelled)?;
            if url.host_str() == Some("api.screenscraper.fr") {
                return result.map_err(TransportError::into_provider);
            }
            let delay = Duration::from_millis(400 * (1 << attempt));
            let retry = match &result {
                Ok(response) if matches!(response.status, 408 | 500 | 502 | 503 | 504) => response
                    .retry_after
                    .or(Some(delay))
                    .filter(|wait| *wait <= Duration::from_secs(3)),
                Err(TransportError::Network(_)) => Some(delay),
                _ => None,
            };
            if let Some(retry) = retry.filter(|_| attempt < 2) {
                let start = Instant::now();
                while start.elapsed() < retry {
                    check_cancelled(cancelled)?;
                    std::thread::sleep(
                        Duration::from_millis(50).min(retry.saturating_sub(start.elapsed())),
                    );
                }
            } else {
                return result.map_err(TransportError::into_provider);
            }
        }
        unreachable!()
    }

    fn request(
        &self,
        url: &Url,
        max_bytes: usize,
        cancelled: &AtomicBool,
    ) -> Result<HttpResponse, TransportError> {
        #[cfg(test)]
        if let Some(mock) = &self.mock {
            let response = mock(url, max_bytes).map_err(TransportError::Provider)?;
            if response.body.len() > max_bytes {
                return Err(TransportError::TooLarge);
            }
            return Ok(response);
        }
        native_request(url, max_bytes, cancelled)
    }
}

enum TransportError {
    Network(i32),
    TooLarge,
    Provider(ProviderError),
}

impl TransportError {
    fn into_provider(self) -> ProviderError {
        match self {
            Self::Network(code) => ProviderError::Failed(format!("Artwork provider connection failed (Windows error {code}). Check connectivity and retry.")),
            Self::TooLarge => ProviderError::Failed("The provider response exceeded the download limit.".into()),
            Self::Provider(error) => error,
        }
    }
}

#[cfg(windows)]
fn native_request(
    url: &Url,
    max_bytes: usize,
    cancelled: &AtomicBool,
) -> Result<HttpResponse, TransportError> {
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::Networking::WinHttp::*;

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }
    fn network_error() -> TransportError {
        TransportError::Network(std::io::Error::last_os_error().raw_os_error().unwrap_or(0))
    }
    fn handle(raw: *mut c_void) -> Result<Handle, TransportError> {
        if raw.is_null() {
            Err(network_error())
        } else {
            Ok(Handle(raw))
        }
    }
    fn check(success: i32) -> Result<(), TransportError> {
        if success == 0 {
            Err(network_error())
        } else {
            Ok(())
        }
    }
    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain([0]).collect()
    }
    fn header(request: &Handle, kind: u32) -> Option<String> {
        let mut text = [0u16; 128];
        let mut length = std::mem::size_of_val(&text) as u32;
        let found = unsafe {
            WinHttpQueryHeaders(
                request.0,
                kind,
                null(),
                text.as_mut_ptr().cast(),
                &mut length,
                null_mut(),
            )
        };
        (found != 0).then(|| String::from_utf16_lossy(&text[..length as usize / 2]))
    }

    let started = Instant::now();
    let agent = wide(concat!("ROMnomicon/", env!("CARGO_PKG_VERSION")));
    let session = handle(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        )
    })?;
    check(unsafe { WinHttpSetTimeouts(session.0, 5000, 6000, 6000, 10000) })?;
    let host = wide(url.host_str().unwrap_or_default());
    let connection = handle(unsafe { WinHttpConnect(session.0, host.as_ptr(), 443, 0) })?;
    let path = wide(&url[url::Position::BeforePath..url::Position::AfterQuery]);
    let request = handle(unsafe {
        WinHttpOpenRequest(
            connection.0,
            null(),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE,
        )
    })?;
    let disable =
        WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
    check(unsafe {
        WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&disable as *const u32).cast(),
            4,
        )
    })?;
    check(unsafe { WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) })?;
    check(unsafe { WinHttpReceiveResponse(request.0, null_mut()) })?;
    let status = header(&request, WINHTTP_QUERY_STATUS_CODE)
        .and_then(|number| number.trim().parse().ok())
        .ok_or_else(|| {
            TransportError::Provider(ProviderError::Failed(
                "The provider returned an invalid HTTP status.".into(),
            ))
        })?;
    let retry_after = header(&request, WINHTTP_QUERY_RETRY_AFTER)
        .and_then(|value| value.trim().parse().ok())
        .map(Duration::from_secs);
    let limit = if (200..300).contains(&status) {
        max_bytes
    } else {
        max_bytes.min(8192)
    };
    let mut body = Vec::new();
    let mut buffer = [0u8; 32 * 1024];
    loop {
        check_cancelled(cancelled).map_err(TransportError::Provider)?;
        if started.elapsed() > Duration::from_secs(30) {
            return Err(TransportError::Network(ERROR_WINHTTP_TIMEOUT as i32));
        }
        let mut read = 0;
        check(unsafe {
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            )
        })?;
        if read == 0 {
            break;
        }
        let read = read as usize;
        if body.len() + read > limit {
            if (200..300).contains(&status) {
                return Err(TransportError::TooLarge);
            }
            body.extend_from_slice(&buffer[..limit - body.len()]);
            break;
        }
        body.extend_from_slice(&buffer[..read]);
    }
    Ok(HttpResponse {
        status,
        body,
        retry_after,
    })
}

#[cfg(not(windows))]
fn native_request(_: &Url, _: usize, _: &AtomicBool) -> Result<HttpResponse, TransportError> {
    Err(TransportError::Provider(ProviderError::Failed(
        "Artwork downloading is available on Windows.".into(),
    )))
}
