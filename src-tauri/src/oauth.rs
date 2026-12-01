//! Extension logins: the provider's pages in a webview window. The redirect
//! back (usually a `paperback://` URL) is caught before the webview loads
//! it, and any code is exchanged for tokens here.

use std::time::Duration;

use screentone_core::{
    form::OAuthRequest,
    net::HttpClient,
    oauth::{Login, Redirect},
};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tokio::sync::mpsc;

use crate::{
    error::{AppError, AppResult},
    state::AppState,
};

const GIVE_UP: Duration = Duration::from_secs(15 * 60);
const TOKEN_TIMEOUT: Duration = Duration::from_secs(30);

enum Event {
    Redirect(String),
    Closed,
}

/// Runs the login and returns the tokens for the extension (access, then
/// refresh if any).
pub async fn login(
    app: &AppHandle,
    state: &AppState,
    title: &str,
    request: OAuthRequest,
) -> AppResult<Vec<String>> {
    let login = Login::start(request)?;
    let url = url::Url::parse(login.authorize_url())
        .map_err(|e| AppError::other(format!("bad login URL: {e}")))?;
    const LABEL: &str = "oauth-login";
    if let Some(existing) = app.get_webview_window(LABEL) {
        let _ = existing.set_focus();
        return Err(AppError::other("a login window is already open"));
    }

    let (tx, mut rx) = mpsc::unbounded_channel();
    let window = {
        let (login, tx) = (login.clone(), tx.clone());
        WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(url))
            .title(format!("Log in: {title}"))
            .inner_size(560.0, 760.0)
            .on_navigation(move |url| {
                if login.is_redirect(url.as_str()) {
                    let _ = tx.send(Event::Redirect(url.to_string()));
                    false
                } else {
                    true
                }
            })
            .build()?
    };
    window.on_window_event(move |event| {
        if matches!(
            event,
            WindowEvent::Destroyed | WindowEvent::CloseRequested { .. }
        ) {
            let _ = tx.send(Event::Closed);
        }
    });

    let event = tokio::time::timeout(GIVE_UP, rx.recv()).await;
    let _ = window.close();
    let redirect = match event {
        Ok(Some(Event::Redirect(url))) => url,
        Ok(Some(Event::Closed)) | Ok(None) => {
            return Err(AppError {
                kind: "cancelled",
                message: "The login window was closed.".into(),
                url: None,
            });
        }
        Err(_) => return Err(AppError::other("the login didn't finish in time")),
    };

    match login.finish(&redirect)? {
        Redirect::Tokens(tokens) => Ok(tokens),
        Redirect::Exchange(request) => {
            let response = state
                .http
                .execute(request, TOKEN_TIMEOUT)
                .await
                .map_err(|e| AppError::other(format!("login failed: {e}")))?;
            Ok(Login::tokens(&response)?)
        }
    }
}
