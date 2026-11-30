//! Recorded responses for tests. A [`Recorder`] wraps a real client and keeps
//! every exchange; a [`ReplayClient`] serves them back without touching the
//! network.

use std::{collections::HashMap, fmt, path::Path, sync::Mutex, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use serde::{Deserialize, Serialize};

use super::{BoxFuture, HttpClient, HttpError, HttpRequest, HttpResponse};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Fixture {
    pub entries: Vec<FixtureEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FixtureEntry {
    pub method: String,
    pub url: String,
    /// Request body (text), when the request had one. Used for matching so
    /// that several POSTs to one GraphQL endpoint can be told apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_body: Option<String>,
    pub status: u16,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    /// Text body. Exactly one of `body` / `body_base64` is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_base64: Option<String>,
    /// Final URL, if a redirect happened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_url: Option<String>,
}

impl Fixture {
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        serde_json::from_str(&text)
            .map_err(|e| std::io::Error::other(format!("{}: {e}", path.display())))
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(path, text)
    }
}

impl FixtureEntry {
    fn from_exchange(request: &HttpRequest, response: &HttpResponse) -> Self {
        let (body, body_base64) = match String::from_utf8(response.body.clone()) {
            Ok(text) => (Some(text), None),
            Err(_) => (None, Some(B64.encode(&response.body))),
        };
        Self {
            method: request.method.clone(),
            url: request.url.clone(),
            request_body: request
                .body
                .as_ref()
                .map(|b| String::from_utf8_lossy(b).into_owned()),
            status: response.status,
            headers: response.headers.clone(),
            body,
            body_base64,
            final_url: (response.url != request.url).then(|| response.url.clone()),
        }
    }

    fn to_response(&self) -> Result<HttpResponse, HttpError> {
        let body = match (&self.body, &self.body_base64) {
            (Some(text), _) => text.clone().into_bytes(),
            (None, Some(b64)) => B64.decode(b64).map_err(|e| {
                HttpError::Invalid(format!("fixture for {}: bad base64: {e}", self.url))
            })?,
            (None, None) => Vec::new(),
        };
        Ok(HttpResponse {
            status: self.status,
            headers: self
                .headers
                .iter()
                .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
                .collect(),
            body,
            url: self.final_url.clone().unwrap_or_else(|| self.url.clone()),
        })
    }

    fn matches(&self, request: &HttpRequest) -> bool {
        self.method.eq_ignore_ascii_case(&request.method)
            && self.url == request.url
            && match &self.request_body {
                None => true,
                Some(body) => request.body.as_deref() == Some(body.as_bytes()),
            }
    }
}

/// Serves responses from a [`Fixture`]. Repeated identical requests get the
/// recorded responses in order; once they run out the last one repeats.
/// An unknown request is an error, so tests notice drift.
pub struct ReplayClient {
    entries: Vec<FixtureEntry>,
    served: Mutex<HashMap<usize, usize>>,
    log: Mutex<Vec<HttpRequest>>,
}

impl fmt::Debug for ReplayClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReplayClient")
            .field("entries", &self.entries.len())
            .finish_non_exhaustive()
    }
}

impl ReplayClient {
    pub fn new(fixture: Fixture) -> Self {
        Self {
            entries: fixture.entries,
            served: Mutex::default(),
            log: Mutex::default(),
        }
    }

    pub fn from_file(path: &Path) -> std::io::Result<Self> {
        Ok(Self::new(Fixture::load(path)?))
    }

    /// Every request received so far, in order (after interceptors ran).
    pub fn requests(&self) -> Vec<HttpRequest> {
        self.log.lock().unwrap().clone()
    }
}

impl HttpClient for ReplayClient {
    fn execute(
        &self,
        request: HttpRequest,
        _timeout: Duration,
    ) -> BoxFuture<'_, Result<HttpResponse, HttpError>> {
        Box::pin(async move {
            self.log.lock().unwrap().push(request.clone());
            let matching: Vec<usize> = self
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.matches(&request))
                .map(|(i, _)| i)
                .collect();
            let Some(&first) = matching.first() else {
                return Err(HttpError::NotRecorded {
                    method: request.method,
                    url: request.url,
                });
            };
            let index = {
                let mut served = self.served.lock().unwrap();
                let n = served.entry(first).or_default();
                let i = matching[(*n).min(matching.len() - 1)];
                *n += 1;
                i
            };
            self.entries[index].to_response()
        })
    }
}

/// Wraps a client and records every exchange it performs.
pub struct Recorder<C> {
    inner: C,
    fixture: Mutex<Fixture>,
}

impl<C: fmt::Debug> fmt::Debug for Recorder<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Recorder")
            .field("inner", &self.inner)
            .finish_non_exhaustive()
    }
}

impl<C: HttpClient> Recorder<C> {
    pub fn new(inner: C) -> Self {
        Self {
            inner,
            fixture: Mutex::default(),
        }
    }

    pub fn fixture(&self) -> Fixture {
        self.fixture.lock().unwrap().clone()
    }

    pub fn inner(&self) -> &C {
        &self.inner
    }
}

impl<C: HttpClient> HttpClient for Recorder<C> {
    fn execute(
        &self,
        request: HttpRequest,
        timeout: Duration,
    ) -> BoxFuture<'_, Result<HttpResponse, HttpError>> {
        Box::pin(async move {
            let response = self.inner.execute(request.clone(), timeout).await?;
            self.fixture
                .lock()
                .unwrap()
                .entries
                .push(FixtureEntry::from_exchange(&request, &response));
            Ok(response)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(url: &str, body: &str) -> FixtureEntry {
        FixtureEntry {
            method: "GET".into(),
            url: url.into(),
            request_body: None,
            status: 200,
            headers: vec![],
            body: Some(body.into()),
            body_base64: None,
            final_url: None,
        }
    }

    #[tokio::test]
    async fn replays_in_order_then_repeats_last() {
        let client = ReplayClient::new(Fixture {
            entries: vec![entry("https://a/", "1"), entry("https://a/", "2")],
        });
        let mut bodies = Vec::new();
        for _ in 0..3 {
            let r = client
                .execute(HttpRequest::get("https://a/"), Duration::from_secs(1))
                .await
                .unwrap();
            bodies.push(String::from_utf8(r.body).unwrap());
        }
        assert_eq!(bodies, ["1", "2", "2"]);
    }

    #[tokio::test]
    async fn unknown_request_is_an_error() {
        let client = ReplayClient::new(Fixture::default());
        let err = client
            .execute(HttpRequest::get("https://nope/"), Duration::from_secs(1))
            .await
            .unwrap_err();
        assert!(matches!(err, HttpError::NotRecorded { .. }));
    }
}
