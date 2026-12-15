//! The `img` protocol: page images, covers and source icons.
//!
//! The frontend builds URLs with `convertFileSrc(path, "img")`, which
//! percent-encodes `path` as a single segment:
//!
//! - `i/<source id>/<base64url image URL>`: an image fetched through the
//!   source's request interceptor and cached on disk
//! - `icon/<source id>`: an installed source's icon
//! - `d/<base64url JSON>`: a page of a downloaded chapter (see
//!   `downloads::local_pages`)

use std::{borrow::Cow, sync::Arc};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use screentone_core::{Error, images::sniff, source::Source};
use tauri::{
    Manager, Runtime, UriSchemeContext, UriSchemeResponder,
    http::{Request, Response, StatusCode, header},
};

use crate::state::AppState;

pub fn handle<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let state = ctx.app_handle().state::<Arc<AppState>>().inner().clone();
    let path = request.uri().path().trim_start_matches('/').to_owned();
    tauri::async_runtime::spawn(async move {
        let response = match serve(&state, &path).await {
            Ok((bytes, mime)) => Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime)
                .header(header::CACHE_CONTROL, "max-age=604800, immutable")
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(Cow::Owned(bytes)),
            Err((status, message)) => Response::builder()
                .status(status)
                .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(Cow::Owned(message.into_bytes())),
        };
        responder.respond(response.expect("static response parts are valid"));
    });
}

pub type Served = Result<(Vec<u8>, &'static str), (StatusCode, String)>;

async fn serve(state: &AppState, path: &str) -> Served {
    let decoded = percent_encoding::percent_decode_str(path)
        .decode_utf8()
        .map_err(|_| bad("path is not UTF-8"))?;
    let mut parts = decoded.splitn(3, '/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some("i"), Some(source), Some(encoded)) => {
            let url = B64
                .decode(encoded)
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
                .ok_or_else(|| bad("bad image URL encoding"))?;
            load_image(state, source, &url, true).await
        }
        (Some("d"), Some(encoded), None) => crate::downloads::serve_page(state, encoded).await,
        (Some("icon"), Some(source), None) => {
            let path = state
                .store
                .icon_path(source)
                .ok_or((StatusCode::NOT_FOUND, "no icon".into()))?;
            let bytes = std::fs::read(path).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))?;
            let mime = sniff(&bytes).unwrap_or("application/octet-stream");
            Ok((bytes, mime))
        }
        _ => Err(bad("unknown path")),
    }
}

fn bad(message: &str) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, message.to_owned())
}

/// An image fetched through the source's request interceptor, or from the
/// cache. `keep`: put a fetched image in the cache (downloads don't, so
/// they don't push out what's being read).
pub async fn load_image(state: &AppState, source_id: &str, url: &str, keep: bool) -> Served {
    if let Some(hit) = cached(state, url) {
        return Ok(hit);
    }
    let lock = state.image_lock(url);
    let _guard = lock.lock().await;
    // Another request may have fetched it while this one waited.
    if let Some(hit) = cached(state, url) {
        return Ok(hit);
    }

    let host = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .ok_or_else(|| bad("not an http(s) URL"))?;
    let limit = state.host_limit(&host);
    let _permit = limit.acquire().await.expect("semaphore is never closed");

    let source = state
        .source(source_id)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.message))?;
    let response = source.fetch_image(url).await.map_err(|e| match e {
        // The reader checks for this body to offer the Cloudflare check.
        Error::Cloudflare { .. } => (StatusCode::FORBIDDEN, "cloudflare".to_owned()),
        e => (StatusCode::BAD_GATEWAY, e.to_string()),
    })?;
    if !(200..300).contains(&response.status) {
        tracing::debug!(%url, status = response.status, "image request failed");
        return Err((
            StatusCode::BAD_GATEWAY,
            format!("{host} answered HTTP {}", response.status),
        ));
    }
    let Some(mime) = sniff(&response.body) else {
        tracing::debug!(%url, content_type = ?response.header("content-type"), "not an image");
        return Err((
            StatusCode::BAD_GATEWAY,
            format!("{host} didn't send an image"),
        ));
    };
    if keep && let Err(e) = state.images.put(url, &response.body) {
        tracing::warn!("image cache write failed: {e}");
    }
    Ok((response.body, mime))
}

fn cached(state: &AppState, url: &str) -> Option<(Vec<u8>, &'static str)> {
    let bytes = state.images.get(url)?;
    let mime = sniff(&bytes)?;
    Some((bytes, mime))
}
