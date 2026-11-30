//! HTTP for extensions. Everything goes through [`HttpClient`] so tests can
//! swap the live client for recorded responses.

mod limit;
mod live;
mod replay;

use std::{fmt, future::Future, pin::Pin, sync::Arc, time::Duration};

use serde::{Deserialize, Serialize};

pub use limit::RateLimiter;
pub use live::{LiveClient, LiveClientConfig};
pub use replay::{Fixture, FixtureEntry, Recorder, ReplayClient};

/// A browser-like default; Cloudflare-protected sources need the UA of the
/// webview that solved the challenge, which replaces this at runtime.
pub const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    /// Lowercase names. Order is kept; duplicates are allowed.
    pub headers: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Vec<u8>>,
}

impl HttpRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: "GET".into(),
            url: url.into(),
            headers: Vec::new(),
            body: None,
        }
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Sets a header, replacing any existing value (case-insensitive).
    pub fn set_header(&mut self, name: &str, value: impl Into<String>) {
        self.headers.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
        self.headers.push((name.to_ascii_lowercase(), value.into()));
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HttpResponse {
    pub status: u16,
    /// Lowercase names.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Final URL after redirects.
    pub url: String,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// True when Cloudflare answered with an interactive/managed challenge
    /// instead of the page.
    pub fn is_cloudflare_challenge(&self) -> bool {
        if self
            .header("cf-mitigated")
            .is_some_and(|v| v.eq_ignore_ascii_case("challenge"))
        {
            return true;
        }
        if !matches!(self.status, 403 | 429 | 503) {
            return false;
        }
        let is_cf = self
            .header("server")
            .is_some_and(|s| s.eq_ignore_ascii_case("cloudflare"));
        let head = &self.body[..self.body.len().min(16 * 1024)];
        let text = String::from_utf8_lossy(head);
        is_cf
            && (text.contains("cf_chl_opt")
                || text.contains("Just a moment")
                || text.contains("cf-challenge"))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    #[error("request to {url} timed out")]
    Timeout { url: String },
    #[error("request to {url} failed: {message}")]
    Network { url: String, message: String },
    #[error("invalid request: {0}")]
    Invalid(String),
    #[error("no recorded response for {method} {url}")]
    NotRecorded { method: String, url: String },
}

impl HttpError {
    /// Errors worth retrying (`schedule(request, retries)`).
    pub fn is_retryable(&self) -> bool {
        matches!(self, HttpError::Timeout { .. } | HttpError::Network { .. })
    }
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Executes a single request. Implementations must not follow the source's
/// rate limits themselves; that's done by the caller.
pub trait HttpClient: Send + Sync + fmt::Debug {
    fn execute(
        &self,
        request: HttpRequest,
        timeout: Duration,
    ) -> BoxFuture<'_, Result<HttpResponse, HttpError>>;
}

impl<T: HttpClient + ?Sized> HttpClient for Arc<T> {
    fn execute(
        &self,
        request: HttpRequest,
        timeout: Duration,
    ) -> BoxFuture<'_, Result<HttpResponse, HttpError>> {
        (**self).execute(request, timeout)
    }
}
