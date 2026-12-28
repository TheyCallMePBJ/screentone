//! Cloudflare checks: open the source's bypass page in a webview window,
//! wait for it to pass, then hand the cookies and user agent to reqwest.
//!
//! Cookies are read with `cookies_for_url` from this async task, never from
//! an event handler or sync command: on Windows that deadlocks (WebView2).

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use screentone_core::{
    net::HttpRequest,
    source::{Source, WebCookie},
};
use serde::Serialize;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tokio::sync::watch;

use crate::{
    error::{AppError, AppResult},
    state::AppState,
};

const POLL: Duration = Duration::from_millis(750);
const GIVE_UP: Duration = Duration::from_secs(10 * 60);
/// How long the site's own page has to stay up, with no check and no
/// clearance cookie, before the window decides the site isn't asking.
const SETTLED: Duration = Duration::from_secs(4);

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The page loaded past the challenge with a clearance cookie.
    Passed,
    /// The user closed the window. Cookies seen so far were still imported,
    /// so retrying may work.
    Closed,
    /// The site's page loaded in the window without a check. If the app
    /// itself was challenged, Cloudflare is telling it apart from a browser
    /// some other way (the case for the hidden-webview fallback).
    NotNeeded,
}

fn is_challenge_title(title: &str) -> bool {
    let t = title.trim();
    t.is_empty()
        || t.contains("Just a moment")
        || t.contains("Attention Required")
        || t.contains("Checking your browser")
        || t.contains("One more step")
}

pub async fn solve(
    app: &AppHandle,
    state: Arc<AppState>,
    source_id: &str,
    user_agent: &str,
) -> AppResult<Outcome> {
    let source = state.source(source_id).await?;
    let request = match source.cloudflare_bypass_request().await? {
        Some(r) => r,
        // 0.9 sources name the page only when a request runs into a check.
        None if source.meta().website_base_url.is_empty() => {
            return Err(AppError::other(
                "This source hasn't asked for a Cloudflare check yet. Open it, and try again if it asks.",
            ));
        }
        None => HttpRequest::get(source.meta().website_base_url.clone()),
    };
    let url = url::Url::parse(&request.url)
        .map_err(|e| AppError::other(format!("bad bypass URL {:?}: {e}", request.url)))?;

    let label = format!(
        "cloudflare-{}",
        source_id.replace(|c: char| !c.is_ascii_alphanumeric(), "-")
    );
    if let Some(existing) = app.get_webview_window(&label) {
        let _ = existing.set_focus();
        return Err(AppError::other("the check for this source is already open"));
    }

    let (title_tx, title_rx) = watch::channel(String::new());
    let window = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url.clone()))
        .title(format!("{}: security check", source.meta().name))
        .inner_size(960.0, 760.0)
        .user_agent(user_agent)
        .on_document_title_changed(move |_, title| {
            let _ = title_tx.send(title);
        })
        .build()?;
    let closed = Arc::new(AtomicBool::new(false));
    {
        let closed = closed.clone();
        window.on_window_event(move |event| {
            if matches!(
                event,
                WindowEvent::Destroyed | WindowEvent::CloseRequested { .. }
            ) {
                closed.store(true, Ordering::Relaxed);
            }
        });
    }

    let started = Instant::now();
    let mut cookies = Vec::new();
    let mut seen_check = false;
    // When the site's own page (not a check) showed with this title.
    let mut page_since: Option<(Instant, String)> = None;
    let outcome = loop {
        tokio::time::sleep(POLL).await;
        if closed.load(Ordering::Relaxed) {
            break Outcome::Closed;
        }
        match window.cookies_for_url(url.clone()) {
            Ok(c) => cookies = c,
            Err(e) => tracing::debug!("reading webview cookies failed: {e}"),
        }
        let title = title_rx.borrow().clone();
        let cleared = cookies.iter().any(|c| c.name() == "cf_clearance");
        let on_check = is_challenge_title(&title);
        if on_check && !title.trim().is_empty() && !seen_check {
            seen_check = true;
            tracing::info!(source = source_id, "the window shows a check ({title:?})");
        }
        if cleared && !on_check {
            tracing::info!(source = source_id, "Cloudflare check passed ({title:?})");
            break Outcome::Passed;
        }
        if on_check {
            page_since = None;
        } else if page_since.as_ref().is_none_or(|(_, t)| *t != title) {
            page_since = Some((Instant::now(), title.clone()));
        } else if !seen_check
            && page_since
                .as_ref()
                .is_some_and(|(at, _)| at.elapsed() >= SETTLED)
        {
            tracing::info!(
                source = source_id,
                "the site's page loaded without a check ({title:?})"
            );
            break Outcome::NotNeeded;
        }
        if started.elapsed() > GIVE_UP {
            let _ = window.close();
            return Err(AppError::other("the security check didn't finish in time"));
        }
    };
    if !closed.load(Ordering::Relaxed) {
        let _ = window.close();
    }

    let accepted = state
        .http
        .import_cookies(url.as_str(), cookies.iter().map(|c| c.to_string()))
        .map_err(|e| AppError::other(e.to_string()))?;
    let names: Vec<_> = cookies.iter().map(|c| c.name().to_owned()).collect();
    tracing::info!(
        source = source_id,
        ?outcome,
        accepted,
        "imported webview cookies {names:?}"
    );
    // The clearance only works with the user agent that earned it.
    if names.iter().any(|n| n == "cf_clearance") {
        tracing::info!(
            source = source_id,
            "now using the window's user agent: {user_agent}"
        );
        state.set_user_agent(source_id, user_agent);
    }
    state.save_cookies();
    // 0.9 sources keep the cookies they need themselves.
    if !matches!(outcome, Outcome::Closed) {
        let host = url.host_str().unwrap_or_default().to_owned();
        let web_cookies: Vec<WebCookie> = cookies
            .iter()
            .map(|c| WebCookie {
                name: c.name().to_owned(),
                value: c.value().to_owned(),
                domain: c
                    .domain()
                    .map(|d| d.trim_start_matches('.').to_owned())
                    .unwrap_or_else(|| host.clone()),
                path: c.path().map(str::to_owned),
                expires: c.expires_datetime().map(|t| t.unix_timestamp() * 1000),
            })
            .collect();
        if let Err(e) = source.cloudflare_completed(&request, &web_cookies).await {
            tracing::warn!(
                source = source_id,
                "the source didn't take the cookies: {e}"
            );
        }
    }
    Ok(outcome)
}
