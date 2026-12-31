//! Library commands: saved titles, read progress, history and updates.

use std::sync::Arc;

use screentone_core::{
    library::{Category, ChapterProgress, LibraryEntry, UpdateEntry},
    source::{Manga, Source, reading_order},
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::{error::AppResult, state::AppState, trackers, updates};

type AppStateRef<'a> = State<'a, Arc<AppState>>;

/// Sent when library contents change outside the page that changed them
/// (an update check finished, a title's details were filled in).
pub const CHANGED_EVENT: &str = "library-changed";

pub fn notify_changed(app: &AppHandle) {
    let _ = app.emit(CHANGED_EVENT, ());
}

#[derive(Serialize)]
pub struct MangaState {
    /// `None` if the title was never saved or read.
    entry: Option<LibraryEntry>,
    progress: Vec<ChapterProgress>,
    /// The details kept from the source, shown until fresh ones arrive.
    details: Option<Manga>,
}

#[tauri::command]
pub async fn library(state: AppStateRef<'_>) -> AppResult<Vec<LibraryEntry>> {
    Ok(state.library.library()?)
}

#[tauri::command]
pub async fn history(state: AppStateRef<'_>, limit: u32) -> AppResult<Vec<LibraryEntry>> {
    Ok(state.library.history(limit)?)
}

#[tauri::command]
pub async fn manga_state(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
) -> AppResult<MangaState> {
    Ok(MangaState {
        entry: state.library.entry(&source, &manga)?,
        progress: state.library.progress(&source, &manga)?,
        details: state.library.saved_details(&source, &manga)?,
    })
}

/// Adds a title to the library (storing its chapter list, so later update
/// checks know what's new) or takes it out.
#[tauri::command]
pub async fn set_in_library(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    in_library: bool,
    title: String,
    cover: String,
) -> AppResult<Option<LibraryEntry>> {
    let lib = &state.library;
    if lib.remember(&source, &manga, &title, &cover)? {
        // Opening its page fetched the details before the title was known.
        let state = state.inner().clone();
        let (source, manga) = (source.clone(), manga.clone());
        tauri::async_runtime::spawn(async move { keep_details(&state, &source, &manga).await });
    }
    lib.set_in_library(&source, &manga, in_library)?;
    if in_library
        && lib.chapters(&source, &manga)?.is_empty()
        && let Err(e) = store_chapters(&state, &source, &manga).await
    {
        // Still in the library; the next update check fills the list in.
        tracing::warn!(%source, %manga, "couldn't fetch chapters: {}", e.message);
    }
    Ok(lib.entry(&source, &manga)?)
}

/// Fetches a known title's details and keeps them (with its title and cover).
pub async fn keep_details(state: &AppState, source: &str, manga: &str) {
    let details = match state.source(source).await {
        Ok(s) => s.manga_details(manga).await.map_err(|e| e.to_string()),
        Err(e) => Err(e.message),
    };
    match details {
        Ok(details) => {
            let lib = &state.library;
            let title = details.titles.first().cloned().unwrap_or_default();
            let _ = lib.remember(source, manga, &title, &details.image);
            if let Err(e) = lib.save_details(source, manga, &details) {
                tracing::warn!(%source, %manga, "couldn't keep the details: {e}");
            }
        }
        Err(e) => tracing::warn!(%source, %manga, "couldn't fetch the details: {e}"),
    }
}

/// Saves the reading position. A title read for the first time is
/// remembered (for history), and its details and chapters are filled in in
/// the background.
#[tauri::command]
#[allow(clippy::too_many_arguments)] // command arguments arrive by name
pub async fn save_progress(
    app: AppHandle,
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    chapter: String,
    page: u32,
    pages: u32,
    rereading: Option<bool>,
) -> AppResult<()> {
    let lib = &state.library;
    let new = lib.remember(&source, &manga, "", "")?;
    if new || lib.chapters(&source, &manga)?.is_empty() {
        let state = state.inner().clone();
        let (source, manga) = (source.clone(), manga.clone());
        tauri::async_runtime::spawn(async move {
            if new {
                keep_details(&state, &source, &manga).await;
            }
            if let Err(e) = store_chapters(&state, &source, &manga).await {
                tracing::warn!(%source, %manga, "couldn't fetch chapters: {}", e.message);
            }
            notify_changed(&app);
        });
    }
    if lib.save_progress(
        &source,
        &manga,
        &chapter,
        page,
        pages,
        rereading.unwrap_or(false),
    )? {
        trackers::queue_read(&state, &source, &manga, &[chapter]);
    }
    Ok(())
}

#[tauri::command]
pub async fn set_read(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    chapters: Vec<String>,
    read: bool,
) -> AppResult<()> {
    let lib = &state.library;
    lib.remember(&source, &manga, "", "")?;
    lib.set_read(&source, &manga, &chapters, read)?;
    if read {
        trackers::queue_read(&state, &source, &manga, &chapters);
        // Marked read by hand: nothing of it is on screen, so its download
        // can go right away.
        crate::downloads::delete_read(&state, &source, &manga, &chapters).await;
    }
    Ok(())
}

#[tauri::command]
pub async fn updates(state: AppStateRef<'_>, limit: u32) -> AppResult<Vec<UpdateEntry>> {
    Ok(state.library.updates(limit)?)
}

/// Checks every library title for new chapters now. Progress arrives as
/// `update-progress` events. If a check is already running, waits for
/// nothing and reports `skipped`.
#[tauri::command]
pub async fn check_updates(
    app: AppHandle,
    state: AppStateRef<'_>,
) -> AppResult<updates::CheckSummary> {
    updates::run(&app, state.inner()).await
}

#[tauri::command]
pub async fn update_status(state: AppStateRef<'_>) -> AppResult<updates::Status> {
    updates::status(state.inner())
}

/// Fetches a title's chapters and stores them.
pub async fn store_chapters(
    state: &AppState,
    source: &str,
    manga: &str,
) -> AppResult<Vec<screentone_core::source::Chapter>> {
    let chapters = reading_order(state.source(source).await?.chapters(manga).await?);
    let added = state.library.sync_chapters(source, manga, &chapters)?;
    crate::downloads::queue_new(state, source, manga, &added);
    Ok(chapters)
}

/// The `app_meta` key holding the settings titles start with.
const DEFAULT_SETTINGS: &str = "default_manga_settings";

#[derive(Serialize)]
pub struct MangaSettings {
    /// What was changed for this title (a partial settings object).
    settings: Option<serde_json::Value>,
    /// What titles start with, if the user picked defaults.
    defaults: Option<serde_json::Value>,
}

#[tauri::command]
pub async fn manga_settings(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
) -> AppResult<MangaSettings> {
    let defaults = state
        .library
        .meta(DEFAULT_SETTINGS)?
        .and_then(|s| serde_json::from_str(&s).ok());
    Ok(MangaSettings {
        settings: state.library.manga_settings(&source, &manga)?,
        defaults,
    })
}

/// Stores what was changed for a title; null or `{}` resets it to the defaults.
#[tauri::command]
pub async fn set_manga_settings(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    settings: Option<serde_json::Value>,
) -> AppResult<()> {
    Ok(state
        .library
        .set_manga_settings(&source, &manga, settings.as_ref())?)
}

#[tauri::command]
pub async fn set_default_manga_settings(
    state: AppStateRef<'_>,
    settings: serde_json::Value,
) -> AppResult<()> {
    Ok(state
        .library
        .set_meta(DEFAULT_SETTINGS, &settings.to_string())?)
}

/// Adds another source's copy of a series to the series' library entry
/// (`source`/`manga` being any of its titles). Its chapters are fetched, and
/// chapters read on either side count on both. Returns the title's state.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn attach_source(
    app: AppHandle,
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    other_source: String,
    other_manga: String,
    title: String,
    cover: String,
) -> AppResult<MangaState> {
    let lib = &state.library;
    lib.remember(&other_source, &other_manga, &title, &cover)?;
    lib.add_source(&source, &manga, &other_source, &other_manga)?;
    if let Err(e) = store_chapters(&state, &other_source, &other_manga).await {
        // Attached anyway; the next update check fills the list in.
        tracing::warn!(%other_source, %other_manga, "couldn't fetch chapters: {}", e.message);
    }
    notify_changed(&app);
    manga_state(state, source, manga).await
}

/// Detaches a title from its series' entry (it stays a title of its own).
#[tauri::command]
pub async fn detach_source(
    app: AppHandle,
    state: AppStateRef<'_>,
    source: String,
    manga: String,
) -> AppResult<MangaState> {
    state.library.remove_source(&source, &manga)?;
    notify_changed(&app);
    manga_state(state, source, manga).await
}

/// Makes a title the main one of its series' entry (its title and cover
/// show in the library).
#[tauri::command]
pub async fn set_main_source(
    app: AppHandle,
    state: AppStateRef<'_>,
    source: String,
    manga: String,
) -> AppResult<MangaState> {
    state.library.set_main_source(&source, &manga)?;
    notify_changed(&app);
    manga_state(state, source, manga).await
}

/// Whether new chapters of a title (or of its series) may be downloaded
/// automatically: its `downloadNew` setting, set on the title page, else
/// the defaults', else yes (as in ui/src/lib/settings.svelte.ts).
pub fn downloads_new_chapters(state: &AppState, source: &str, manga: &str) -> bool {
    let title = match state.library.manga_settings(source, manga) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!(source, manga, "couldn't read the title's settings: {e}");
            None
        }
    };
    let defaults = state
        .library
        .meta(DEFAULT_SETTINGS)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok());
    bool_setting(title.as_ref(), defaults.as_ref(), "downloadNew").unwrap_or(true)
}

/// A yes/no setting: the title's own, else the default.
fn bool_setting(
    title: Option<&serde_json::Value>,
    defaults: Option<&serde_json::Value>,
    key: &str,
) -> Option<bool> {
    [title, defaults]
        .into_iter()
        .flatten()
        .find_map(|v| v.get(key)?.as_bool())
}

/// What titles start with (see [`manga_settings`]).
#[tauri::command]
pub async fn default_manga_settings(
    state: AppStateRef<'_>,
) -> AppResult<Option<serde_json::Value>> {
    Ok(state
        .library
        .meta(DEFAULT_SETTINGS)?
        .and_then(|s| serde_json::from_str(&s).ok()))
}

// ---- categories --------------------------------------------------------------

#[tauri::command]
pub async fn categories(state: AppStateRef<'_>) -> AppResult<Vec<Category>> {
    Ok(state.library.categories()?)
}

#[tauri::command]
pub async fn add_category(
    app: AppHandle,
    state: AppStateRef<'_>,
    name: String,
) -> AppResult<Category> {
    let c = state.library.add_category(&name)?;
    notify_changed(&app);
    Ok(c)
}

#[tauri::command]
pub async fn rename_category(
    app: AppHandle,
    state: AppStateRef<'_>,
    id: i64,
    name: String,
) -> AppResult<()> {
    state.library.rename_category(id, &name)?;
    notify_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn remove_category(app: AppHandle, state: AppStateRef<'_>, id: i64) -> AppResult<()> {
    state.library.remove_category(id)?;
    notify_changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn order_categories(
    app: AppHandle,
    state: AppStateRef<'_>,
    ids: Vec<i64>,
) -> AppResult<()> {
    state.library.order_categories(&ids)?;
    notify_changed(&app);
    Ok(())
}

/// Puts a series in exactly these categories; returns the ones it's in.
#[tauri::command]
pub async fn set_manga_categories(
    app: AppHandle,
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    ids: Vec<i64>,
) -> AppResult<Vec<i64>> {
    let set = state.library.set_manga_categories(&source, &manga, &ids)?;
    notify_changed(&app);
    Ok(set)
}

#[cfg(test)]
mod tests {
    use super::bool_setting;
    use serde_json::json;

    #[test]
    fn a_titles_own_setting_wins_over_the_default() {
        let off = json!({ "downloadNew": false, "mode": "paged" });
        let on = json!({ "downloadNew": true });
        let other = json!({ "mode": "strip" });
        assert_eq!(
            bool_setting(Some(&off), Some(&on), "downloadNew"),
            Some(false)
        );
        assert_eq!(
            bool_setting(Some(&on), Some(&off), "downloadNew"),
            Some(true)
        );
        assert_eq!(
            bool_setting(Some(&other), Some(&off), "downloadNew"),
            Some(false)
        );
        assert_eq!(bool_setting(None, Some(&other), "downloadNew"), None);
        assert_eq!(bool_setting(None, None, "downloadNew"), None);
        // Not a yes/no value: ignored.
        let odd = json!({ "downloadNew": "no" });
        assert_eq!(bool_setting(Some(&odd), None, "downloadNew"), None);
    }
}
