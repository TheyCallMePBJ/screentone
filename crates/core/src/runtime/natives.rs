//! Native functions exposed to JS. They never throw: failures come back as
//! `{ "error": "..." }` JSON and the JS side raises the right error type.

use std::{collections::BTreeMap, sync::Arc, time::Duration};

use base64::{Engine, engine::general_purpose::STANDARD as B64};
use rquickjs::{Ctx, Function, function::Async};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{ManagerSlot, Shared};
use crate::{
    Result,
    net::{HttpError, HttpRequest, HttpResponse, RateLimiter},
    state::Scope,
};

pub(super) fn install_env(ctx: &Ctx<'_>, shared: &Arc<Shared>) -> Result<()> {
    let g = ctx.globals();

    let s = shared.clone();
    g.set(
        "__st_log",
        Function::new(ctx.clone(), move |level: String, message: String| {
            let source = s.source_id.as_str();
            match level.as_str() {
                "error" => tracing::error!(target: "extension", source, "{message}"),
                "warn" => tracing::warn!(target: "extension", source, "{message}"),
                "debug" => tracing::debug!(target: "extension", source, "{message}"),
                "trace" => tracing::trace!(target: "extension", source, "{message}"),
                _ => tracing::info!(target: "extension", source, "{message}"),
            }
        })?,
    )?;

    let s = shared.clone();
    g.set(
        "__st_sleep",
        Function::new(
            ctx.clone(),
            Async(move |ms: f64| {
                let s = s.clone();
                async move {
                    let ms = if ms.is_finite() && ms > 0.0 { ms } else { 0.0 };
                    tokio::time::sleep(Duration::from_secs_f64(ms / 1000.0)).await;
                    s.progress();
                }
            }),
        )?,
    )?;

    g.set(
        "__st_url_parse",
        Function::new(ctx.clone(), |input: String, base: Option<String>| {
            url_parse(&input, base.as_deref())
        })?,
    )?;
    g.set(
        "__st_url_set",
        Function::new(ctx.clone(), |href: String, part: String, value: String| {
            url_set(&href, &part, &value)
        })?,
    )?;
    Ok(())
}

pub(super) fn install_extension_hooks(ctx: &Ctx<'_>, shared: &Arc<Shared>) -> Result<()> {
    let g = ctx.globals();

    let s = shared.clone();
    g.set(
        "__st_register_rm",
        Function::new(ctx.clone(), move |rps: f64, timeout_ms: f64| {
            let timeout = if timeout_ms.is_finite() && timeout_ms > 0.0 {
                Duration::from_secs_f64(timeout_ms / 1000.0)
            } else {
                Duration::from_secs(20)
            };
            let mut managers = s.managers.lock().unwrap();
            managers.push(ManagerSlot {
                limiter: Arc::new(RateLimiter::new(rps)),
                timeout,
            });
            (managers.len() - 1) as f64
        })?,
    )?;

    let s = shared.clone();
    g.set(
        "__st_user_agent",
        Function::new(ctx.clone(), move || s.user_agent.lock().unwrap().clone())?,
    )?;

    let s = shared.clone();
    g.set(
        "__st_state",
        Function::new(
            ctx.clone(),
            move |op: String,
                  scope: String,
                  key: String,
                  value: Option<String>|
                  -> Option<String> {
                let scope = if scope == "keychain" {
                    Scope::Keychain
                } else {
                    Scope::State
                };
                match op.as_str() {
                    "get" => s.state.get(&s.source_id, scope, &key),
                    "set" => {
                        if let Some(v) = value {
                            s.state.set(&s.source_id, scope, &key, v);
                        }
                        None
                    }
                    "delete" => {
                        s.state.delete(&s.source_id, scope, &key);
                        None
                    }
                    "clear" => {
                        s.state.clear(&s.source_id, scope);
                        None
                    }
                    _ => None,
                }
            },
        )?,
    )?;

    let s = shared.clone();
    g.set(
        "__st_fetch",
        Function::new(
            ctx.clone(),
            Async(move |manager: f64, request_json: String, retries: f64| {
                let s = s.clone();
                async move {
                    let out =
                        fetch(&s, manager as usize, &request_json, retries.max(0.0) as u32).await;
                    s.progress();
                    out.unwrap_or_else(|e| json!({ "error": e }).to_string())
                }
            }),
        )?,
    )?;
    Ok(())
}

// ---- fetch -----------------------------------------------------------------

#[derive(Deserialize)]
struct WireRequest {
    url: String,
    method: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    body: Option<WireBody>,
    #[serde(default)]
    cookies: Vec<WireCookie>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireBody {
    Text(String),
    Binary { base64: String },
}

#[derive(Deserialize)]
struct WireCookie {
    name: String,
    value: String,
}

#[derive(Serialize)]
struct WireResponse {
    status: u16,
    headers: BTreeMap<String, String>,
    data: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    base64: Option<String>,
    url: String,
}

/// Headers a browser would send that extensions rarely set themselves.
/// Some Cloudflare rules challenge any GET whose `Accept` isn't browser-like
/// (AsuraScans: `*/*` gets 403 even with a valid `cf_clearance`), which
/// Paperback on iOS doesn't hit because its web stack sends these.
pub(crate) fn apply_browser_defaults(request: &mut HttpRequest) {
    if request.method.eq_ignore_ascii_case("GET") && request.header("accept").is_none() {
        request.set_header(
            "accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
        );
    }
    if request.header("accept-language").is_none() {
        request.set_header("accept-language", "en-US,en;q=0.9");
    }
}

async fn fetch(
    shared: &Shared,
    manager: usize,
    request_json: &str,
    retries: u32,
) -> std::result::Result<String, String> {
    let wire: WireRequest =
        serde_json::from_str(request_json).map_err(|e| format!("invalid request: {e}"))?;
    let slot = shared
        .managers
        .lock()
        .unwrap()
        .get(manager)
        .cloned()
        .ok_or("unknown request manager")?;
    let request = to_http_request(wire, &shared.user_agent.lock().unwrap())?;

    let mut attempt = 0;
    let response = loop {
        slot.limiter.acquire().await;
        tracing::debug!(source = %shared.source_id, method = %request.method, url = %request.url, attempt, "request");
        match shared.http.execute(request.clone(), slot.timeout).await {
            Ok(r) => break r,
            Err(e) if e.is_retryable() && attempt < retries => {
                tracing::debug!(source = %shared.source_id, "retrying after error: {e}");
                attempt += 1;
                tokio::time::sleep(Duration::from_millis(250 * u64::from(attempt))).await;
            }
            Err(e) => return Err(describe_http_error(&e)),
        }
    };
    if response.is_cloudflare_challenge() {
        tracing::info!(source = %shared.source_id, url = %request.url, "Cloudflare challenge");
        shared.note_cloudflare(&request.url);
    }
    serde_json::to_string(&to_wire_response(response)).map_err(|e| e.to_string())
}

/// Builds the request for an image (page or cover) that the shim prepared
/// through the source's interceptor.
pub(crate) fn image_request(
    request_json: &str,
    default_ua: &str,
) -> std::result::Result<HttpRequest, String> {
    let mut wire: WireRequest =
        serde_json::from_str(request_json).map_err(|e| format!("invalid request: {e}"))?;
    if !wire
        .headers
        .keys()
        .any(|k| k.eq_ignore_ascii_case("accept"))
    {
        wire.headers.insert(
            "accept".into(),
            "image/avif,image/webp,image/apng,image/*,*/*;q=0.8".into(),
        );
    }
    to_http_request(wire, default_ua)
}

fn to_http_request(
    wire: WireRequest,
    default_ua: &str,
) -> std::result::Result<HttpRequest, String> {
    let url = url::Url::parse(&wire.url).map_err(|e| format!("invalid URL {:?}: {e}", wire.url))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!("only http(s) URLs are allowed, got {:?}", wire.url));
    }
    let mut request = HttpRequest {
        method: wire.method,
        url: url.to_string(),
        headers: Vec::new(),
        body: None,
    };
    for (k, v) in wire.headers {
        request.headers.push((k.to_ascii_lowercase(), v));
    }
    if request.header("user-agent").is_none() {
        request.set_header("user-agent", default_ua);
    }
    apply_browser_defaults(&mut request);
    if !wire.cookies.is_empty() {
        let extra = wire
            .cookies
            .iter()
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ");
        let cookie = match request.header("cookie") {
            Some(existing) if !existing.is_empty() => format!("{existing}; {extra}"),
            _ => extra,
        };
        request.set_header("cookie", cookie);
    }
    request.body = match wire.body {
        None => None,
        Some(WireBody::Text(t)) => Some(t.into_bytes()),
        Some(WireBody::Binary { base64 }) => Some(
            B64.decode(base64)
                .map_err(|e| format!("invalid body: {e}"))?,
        ),
    };
    Ok(request)
}

fn to_wire_response(response: HttpResponse) -> WireResponse {
    let mut headers: BTreeMap<String, String> = BTreeMap::new();
    for (k, v) in &response.headers {
        headers
            .entry(k.to_ascii_lowercase())
            .and_modify(|e| {
                e.push_str(if k.eq_ignore_ascii_case("set-cookie") {
                    "\n"
                } else {
                    ", "
                });
                e.push_str(v);
            })
            .or_insert_with(|| v.clone());
    }
    let content_type = response
        .header("content-type")
        .unwrap_or("")
        .to_ascii_lowercase();
    let data = decode_text(&response.body, &content_type);
    let texty = content_type.starts_with("text/")
        || content_type.contains("json")
        || content_type.contains("xml")
        || content_type.contains("javascript")
        || content_type.contains("x-www-form-urlencoded");
    let base64 = (!texty && std::str::from_utf8(&response.body).is_err())
        .then(|| B64.encode(&response.body));
    WireResponse {
        status: response.status,
        headers,
        data,
        base64,
        url: response.url,
    }
}

fn decode_text(body: &[u8], content_type: &str) -> String {
    let charset = content_type
        .split(';')
        .filter_map(|p| p.trim().strip_prefix("charset="))
        .next()
        .map(|c| c.trim_matches('"'));
    if let Some(enc) = charset.and_then(|c| encoding_rs::Encoding::for_label(c.as_bytes()))
        && enc != encoding_rs::UTF_8
    {
        return enc.decode(body).0.into_owned();
    }
    String::from_utf8_lossy(body).into_owned()
}

fn describe_http_error(e: &HttpError) -> String {
    match e {
        HttpError::Timeout { url } => format!("The request to {url} timed out"),
        other => other.to_string(),
    }
}

// ---- URL -------------------------------------------------------------------

fn url_parts(url: &url::Url) -> String {
    let search = match url.query() {
        Some(q) if !q.is_empty() => format!("?{q}"),
        _ => String::new(),
    };
    let hash = match url.fragment() {
        Some(f) if !f.is_empty() => format!("#{f}"),
        _ => String::new(),
    };
    json!({
        "href": url.as_str(),
        "protocol": format!("{}:", url.scheme()),
        "username": url.username(),
        "password": url.password().unwrap_or(""),
        "host": match (url.host_str(), url.port()) {
            (Some(h), Some(p)) => format!("{h}:{p}"),
            (Some(h), None) => h.to_owned(),
            _ => String::new(),
        },
        "hostname": url.host_str().unwrap_or(""),
        "port": url.port().map(|p| p.to_string()).unwrap_or_default(),
        "pathname": url.path(),
        "search": search,
        "hash": hash,
        "origin": url.origin().ascii_serialization(),
    })
    .to_string()
}

fn url_error(msg: impl std::fmt::Display) -> String {
    json!({ "error": msg.to_string() }).to_string()
}

pub(crate) fn url_parse(input: &str, base: Option<&str>) -> String {
    let parsed = match base {
        Some(b) => url::Url::parse(b).and_then(|b| b.join(input)),
        None => url::Url::parse(input),
    };
    match parsed {
        Ok(u) => url_parts(&u),
        Err(e) => url_error(format_args!("Invalid URL: {input:?} ({e})")),
    }
}

pub(crate) fn url_set(href: &str, part: &str, value: &str) -> String {
    let Ok(mut url) = url::Url::parse(href) else {
        return url_error(format_args!("Invalid URL: {href:?}"));
    };
    let result: std::result::Result<(), String> = match part {
        "href" => match url::Url::parse(value) {
            Ok(u) => {
                url = u;
                Ok(())
            }
            Err(e) => Err(format!("Invalid URL: {value:?} ({e})")),
        },
        "protocol" => url
            .set_scheme(value.trim_end_matches(':'))
            .map_err(|_| "invalid protocol".into()),
        "username" => url
            .set_username(value)
            .map_err(|_| "cannot set username".into()),
        "password" => url
            .set_password(Some(value))
            .map_err(|_| "cannot set password".into()),
        "host" => {
            let (host, port) = match value.rsplit_once(':') {
                Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) => (h, p.parse().ok()),
                _ => (value, None),
            };
            url.set_host(Some(host))
                .map_err(|e| e.to_string())
                .and_then(|_| url.set_port(port).map_err(|_| "invalid port".into()))
        }
        "hostname" => url.set_host(Some(value)).map_err(|e| e.to_string()),
        "port" => url
            .set_port(if value.is_empty() {
                None
            } else {
                value.parse().ok()
            })
            .map_err(|_| "invalid port".into()),
        "pathname" => {
            url.set_path(value);
            Ok(())
        }
        "search" => {
            let q = value.strip_prefix('?').unwrap_or(value);
            url.set_query(if q.is_empty() { None } else { Some(q) });
            Ok(())
        }
        "hash" => {
            let f = value.strip_prefix('#').unwrap_or(value);
            url.set_fragment(if f.is_empty() { None } else { Some(f) });
            Ok(())
        }
        other => Err(format!("URL.{other} is read-only")),
    };
    match result {
        Ok(()) => url_parts(&url),
        Err(e) => url_error(e),
    }
}
