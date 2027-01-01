//! Update check: fetches `version.txt` from GitHub in a background thread and
//! reports the outcome to the UI as `AppEvent::Update`.
//!
//! Notes:
//! * ureq 3 defaults to the Rustls provider even when only the `native-tls`
//!   feature is enabled; the provider must be set explicitly. Without it every
//!   https request failed immediately with "provider Rustls requires feature:
//!   rustls", which the UI showed as "Нет соединения".
//! * `raw.githubusercontent.com` is unreachable on some networks, so a couple of
//!   CDN mirrors of the same repository file are tried before giving up.
//! * The whole check is bounded by `CHECK_TIMEOUT` (5 s), mirrors included.

use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::core::version::{UpdateDecision, Version, evaluate};
use crate::events::{AppEvent, Emitter, UpdateEvent};

/// Primary source (same URL as the Python version).
pub const UPDATE_URL: &str = "https://raw.githubusercontent.com/Rezoc56/AutoSend/main/version.txt";
/// Mirrors of the same `version.txt`, tried in order if the primary fails.
const MIRROR_URLS: [&str; 2] = [
    "https://cdn.jsdelivr.net/gh/Rezoc56/AutoSend@main/version.txt",
    "https://fastly.jsdelivr.net/gh/Rezoc56/AutoSend@main/version.txt",
];
pub const UPDATE_PAGE_URL: &str = "https://rezocstudio.com/autosend.php";
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FetchError {
    /// A server answered, but with a non-2xx status or an unusable body.
    HttpStatus,
    /// No usable answer from any source (DNS/TLS/timeout/...).
    Network,
}

/// Fetches the version text, trying the primary URL and then the mirrors within
/// the total `CHECK_TIMEOUT` budget.
fn fetch_version_text() -> Result<String, FetchError> {
    let deadline = Instant::now() + CHECK_TIMEOUT;
    let mut any_response = false;

    for url in std::iter::once(UPDATE_URL).chain(MIRROR_URLS) {
        let Some(remaining) = deadline
            .checked_duration_since(Instant::now())
            .filter(|left| !left.is_zero())
        else {
            break;
        };
        match fetch_one(url, remaining) {
            Ok(body) if Version::parse(body.trim()).is_some() => return Ok(body),
            Ok(_) => any_response = true,
            Err(FetchError::HttpStatus) => any_response = true,
            Err(FetchError::Network) => {}
        }
    }

    if any_response {
        Err(FetchError::HttpStatus)
    } else {
        Err(FetchError::Network)
    }
}

fn fetch_one(url: &str, timeout: Duration) -> Result<String, FetchError> {
    // ureq 3's default TLS provider is Rustls regardless of enabled features,
    // so the native (SChannel) provider has to be selected explicitly.
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .build();
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(timeout))
        .user_agent(concat!("AutoSend/", env!("CARGO_PKG_VERSION")))
        .build();
    let agent: ureq::Agent = config.into();

    let mut response = agent.get(url).call().map_err(|e| match e {
        ureq::Error::StatusCode(_) => FetchError::HttpStatus,
        _ => FetchError::Network,
    })?;
    response
        .body_mut()
        .read_to_string()
        .map_err(|_| FetchError::HttpStatus)
}

/// Blocking check; separated from the thread so it can be tested with a fake fetcher.
fn check_with<F>(fetch: F) -> UpdateEvent
where
    F: FnOnce() -> Result<String, FetchError>,
{
    match fetch() {
        Ok(body) => match evaluate(crate::APP_VERSION, &body) {
            UpdateDecision::UpToDate => UpdateEvent::UpToDate,
            UpdateDecision::Available(version) => UpdateEvent::Available(version),
            UpdateDecision::Invalid => UpdateEvent::HttpError,
        },
        Err(FetchError::HttpStatus) => UpdateEvent::HttpError,
        Err(FetchError::Network) => UpdateEvent::Offline,
    }
}

pub fn spawn_check(emitter: Emitter) -> std::io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("autosend-update".to_owned())
        .spawn(move || {
            let event = check_with(fetch_version_text);
            emitter.emit(AppEvent::Update(event));
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_with_maps_fetch_results() {
        assert_eq!(
            check_with(|| Err(FetchError::Network)),
            UpdateEvent::Offline
        );
        assert_eq!(
            check_with(|| Err(FetchError::HttpStatus)),
            UpdateEvent::HttpError
        );
        assert_eq!(check_with(|| Ok("garbage".into())), UpdateEvent::HttpError);
        let current = crate::APP_VERSION;
        assert_eq!(
            check_with(|| Ok(format!("{current}\n"))),
            UpdateEvent::UpToDate
        );
        assert_eq!(
            check_with(|| Ok("999.0".into())),
            UpdateEvent::Available("999.0".into())
        );
    }

    #[test]
    fn update_url_is_the_original_repository_file() {
        assert_eq!(
            UPDATE_URL,
            "https://raw.githubusercontent.com/Rezoc56/AutoSend/main/version.txt"
        );
    }
}
