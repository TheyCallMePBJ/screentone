//! Updates to the app itself (not to be confused with `updates`, which looks
//! for new chapters). Releases publish a signed `latest.json` to the
//! repository's `updates` branch (see .github/workflows/update-feed.yml);
//! the updater plugin reads it, picks the file for the way this copy was
//! installed (NSIS, MSI, AppImage, deb, rpm) and checks its signature.

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;

use crate::about::REPOSITORY;
use crate::error::{AppError, AppResult};

#[derive(Serialize)]
pub struct AppUpdate {
    version: String,
    /// The release notes.
    notes: Option<String>,
    /// Whether the update can be installed from the app: only for a copy
    /// installed from one of the release's packages. Others (a development
    /// build, one built by hand) are pointed at `page`.
    can_install: bool,
    /// The release's page.
    page: String,
}

fn installable() -> bool {
    tauri::utils::platform::bundle_type().is_some()
}

fn failed(e: tauri_plugin_updater::Error) -> AppError {
    tracing::warn!("app update: {e}");
    AppError::other(format!("Couldn't check for app updates: {e}"))
}

#[tauri::command]
pub async fn check_app_update(app: AppHandle) -> AppResult<Option<AppUpdate>> {
    let update = app
        .updater()
        .map_err(failed)?
        .check()
        .await
        .map_err(failed)?;
    Ok(update.map(|u| {
        tracing::info!(version = %u.version, "app update available");
        AppUpdate {
            page: format!("{REPOSITORY}/releases/tag/v{}", u.version),
            version: u.version,
            notes: u.body,
            can_install: installable(),
        }
    }))
}

/// Downloads and installs the update, then restarts into it. Progress goes
/// out as `app-update-progress` events: `[bytes so far, total or null]`.
#[tauri::command]
pub async fn install_app_update(app: AppHandle) -> AppResult<()> {
    if !installable() {
        return Err(AppError::other(
            "This copy wasn't installed from a release package; download the update from the release page.",
        ));
    }
    let update = app
        .updater()
        .map_err(failed)?
        .check()
        .await
        .map_err(failed)?
        .ok_or_else(|| AppError::other("There's no update to install."))?;
    tracing::info!(version = %update.version, "installing app update");
    let mut done = 0usize;
    update
        .download_and_install(
            |chunk, total| {
                done += chunk;
                let _ = app.emit("app-update-progress", (done, total));
            },
            || {},
        )
        .await
        .map_err(|e| {
            tracing::warn!("installing app update: {e}");
            AppError::other(format!("Couldn't install the update: {e}"))
        })?;
    tracing::info!("app update installed; restarting");
    app.restart()
}
