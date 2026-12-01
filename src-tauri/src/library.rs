//! Library commands: saved titles, read progress, history and updates.

use std::sync::Arc;

use screentone_core::{
    library::{ChapterProgress, LibraryEntry, UpdateEntry},
    source::{Source, reading_order},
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
    lib.remember(&source, &manga, &title, &cover)?;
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

/// Saves the reading position. A title read for the first time is
/// remembered (for history), and its details and chapters are filled in in
/// the background.
#[tauri::command]
pub async fn save_progress(
    app: AppHandle,
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    chapter: String,
    page: u32,
    pages: u32,
) -> AppResult<()> {
    let lib = &state.library;
    let new = lib.remember(&source, &manga, "", "")?;
    if new || lib.chapters(&source, &manga)?.is_empty() {
        let state = state.inner().clone();
        let (source, manga) = (source.clone(), manga.clone());
        tauri::async_runtime::spawn(async move {
            if new
                && let Ok(s) = state.source(&source).await
                && let Ok(details) = s.manga_details(&manga).await
            {
                let title = details.titles.first().cloned().unwrap_or_default();
                let _ = state
                    .library
                    .remember(&source, &manga, &title, &details.image);
            }
            if let Err(e) = store_chapters(&state, &source, &manga).await {
                tracing::warn!(%source, %manga, "couldn't fetch chapters: {}", e.message);
            }
            notify_changed(&app);
        });
    }
    if lib.save_progress(&source, &manga, &chapter, page, pages)? {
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
    state.library.sync_chapters(source, manga, &chapters)?;
    Ok(chapters)
}
