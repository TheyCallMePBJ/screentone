use std::{fmt, path::PathBuf, sync::Arc, time::Duration};

use reqwest::{Method, header::HeaderName};
use reqwest_cookie_store::{CookieStore, CookieStoreMutex};

use super::{BoxFuture, HttpClient, HttpError, HttpRequest, HttpResponse};

#[derive(Debug, Clone, Default)]
pub struct LiveClientConfig {
    /// Load cookies from (and save them to) this file.
    pub cookie_file: Option<PathBuf>,
}

/// The real network client: rustls (ring), a cookie jar shared by every
/// source, redirects followed.
pub struct LiveClient {
    client: reqwest::Client,
    cookies: Arc<CookieStoreMutex>,
    cookie_file: Option<PathBuf>,
}

impl fmt::Debug for LiveClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveClient")
            .field("cookie_file", &self.cookie_file)
            .finish_non_exhaustive()
    }
}

impl LiveClient {
    pub fn new(config: LiveClientConfig) -> Result<Self, HttpError> {
        // reqwest is built with `rustls-no-provider`; pick ring so Windows
        // builds don't need cmake/NASM for aws-lc. Ignore "already installed".
        let _ = rustls::crypto::ring::default_provider().install_default();

        let store = match &config.cookie_file {
            Some(path) if path.exists() => {
                let file = std::fs::File::open(path)
                    .map_err(|e| HttpError::Invalid(format!("cookie file: {e}")))?;
                cookie_store::serde::json::load_all(std::io::BufReader::new(file)).map_err(|e| {
                    HttpError::Invalid(format!("cookie file {}: {e}", path.display()))
                })?
            }
            _ => CookieStore::default(),
        };
        let cookies = Arc::new(CookieStoreMutex::new(store));
        let client = reqwest::Client::builder()
            .cookie_provider(cookies.clone())
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .map_err(|e| HttpError::Invalid(e.to_string()))?;
        Ok(Self {
            client,
            cookies,
            cookie_file: config.cookie_file,
        })
    }

    /// The shared cookie jar (the Cloudflare flow adds `cf_clearance` here).
    pub fn cookies(&self) -> &Arc<CookieStoreMutex> {
        &self.cookies
    }

    /// Adds cookies taken from a webview (`Set-Cookie`-style strings such as
    /// `cf_clearance=…; Domain=example.com; Path=/; HttpOnly`) as if `url` had
    /// set them. Returns how many were accepted.
    pub fn import_cookies<I, S>(&self, url: &str, cookies: I) -> Result<usize, HttpError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let url = url::Url::parse(url).map_err(|e| HttpError::Invalid(format!("{url}: {e}")))?;
        let mut store = self.cookies.lock().expect("cookie store poisoned");
        let mut accepted = 0;
        for cookie in cookies {
            let cookie = cookie.as_ref();
            match cookie_store::RawCookie::parse(cookie.to_owned()) {
                Ok(raw) => match store.insert_raw(&raw, &url) {
                    Ok(_) => accepted += 1,
                    Err(e) => tracing::debug!("rejected cookie {:?}: {e}", raw.name()),
                },
                Err(e) => tracing::debug!("unparseable cookie: {e}"),
            }
        }
        Ok(accepted)
    }

    /// Writes the cookie jar to the configured file, including session cookies.
    pub fn save_cookies(&self) -> std::io::Result<()> {
        let Some(path) = &self.cookie_file else {
            return Ok(());
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        {
            let mut file = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
            let store = self.cookies.lock().expect("cookie store poisoned");
            cookie_store::serde::json::save_incl_expired_and_nonpersistent(&store, &mut file)
                .map_err(|e| std::io::Error::other(e.to_string()))?;
        }
        std::fs::rename(tmp, path)
    }
}

impl HttpClient for LiveClient {
    fn execute(
        &self,
        request: HttpRequest,
        timeout: Duration,
    ) -> BoxFuture<'_, Result<HttpResponse, HttpError>> {
        Box::pin(async move {
            let url = request.url.clone();
            let method = Method::from_bytes(request.method.as_bytes())
                .map_err(|_| HttpError::Invalid(format!("bad method {:?}", request.method)))?;
            let mut builder = self.client.request(method, &url).timeout(timeout);
            for (name, value) in &request.headers {
                let name = HeaderName::from_bytes(name.as_bytes())
                    .map_err(|_| HttpError::Invalid(format!("bad header name {name:?}")))?;
                builder = builder.header(name, value);
            }
            if let Some(body) = request.body {
                builder = builder.body(body);
            }
            let response = builder.send().await.map_err(|e| map_err(&url, e))?;
            let status = response.status().as_u16();
            let final_url = response.url().to_string();
            let headers = response
                .headers()
                .iter()
                .map(|(k, v)| {
                    (
                        k.as_str().to_owned(),
                        String::from_utf8_lossy(v.as_bytes()).into_owned(),
                    )
                })
                .collect();
            let body = response
                .bytes()
                .await
                .map_err(|e| map_err(&url, e))?
                .to_vec();
            Ok(HttpResponse {
                status,
                headers,
                body,
                url: final_url,
            })
        })
    }
}

fn map_err(url: &str, e: reqwest::Error) -> HttpError {
    if e.is_timeout() {
        HttpError::Timeout {
            url: url.to_owned(),
        }
    } else {
        // Include the source chain: reqwest's top-level message is vague.
        let mut message = e.to_string();
        let mut source = std::error::Error::source(&e);
        while let Some(s) = source {
            message.push_str(": ");
            message.push_str(&s.to_string());
            source = s.source();
        }
        HttpError::Network {
            url: url.to_owned(),
            message,
        }
    }
}
