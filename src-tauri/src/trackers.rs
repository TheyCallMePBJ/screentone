//! Extension forms (source settings, logins, tracker progress) and tracker
//! syncing: read chapters are queued in the library and handed to each
//! tracker's `processChapterReadActionQueue` in the background.

use std::{sync::Arc, time::Duration};

use screentone_core::{
    form::{Form, FormAction, FormRow},
    library::{TrackerLink, now_ms},
    source::{ReadActionOutcome, Source, TrackedProgress, split_caught_up},
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::{
    error::{AppError, AppResult},
    library::store_chapters,
    oauth,
    state::AppState,
};

type AppStateRef<'a> = State<'a, Arc<AppState>>;

/// Sent after a sync, so pages showing pending counts refresh.
pub const SYNCED_EVENT: &str = "trackers-synced";
/// Wait this long after a chapter is read before syncing, so reading a few
/// chapters in a row is one sync.
const SETTLE: Duration = Duration::from_secs(10);
/// Check for due retries at least this often.
const IDLE: Duration = Duration::from_secs(15 * 60);

// ---- forms ---------------------------------------------------------------------------

#[tauri::command]
pub async fn source_menu(state: AppStateRef<'_>, source: String) -> AppResult<Form> {
    Ok(state.source(&source).await?.source_menu().await?)
}

#[tauri::command]
pub async fn progress_form(
    state: AppStateRef<'_>,
    tracker: String,
    tracker_manga: String,
) -> AppResult<Form> {
    Ok(state
        .source(&tracker)
        .await?
        .progress_form(&tracker_manga)
        .await?)
}

#[tauri::command]
pub async fn form_action(
    state: AppStateRef<'_>,
    source: String,
    handle: u64,
    action: FormAction,
) -> AppResult<Option<Form>> {
    Ok(state
        .source(&source)
        .await?
        .form_action(handle, &action)
        .await?)
}

/// Runs a login button's flow, hands the tokens to the extension and
/// returns the form rendered again.
#[tauri::command]
pub async fn oauth_login(
    app: AppHandle,
    state: AppStateRef<'_>,
    source: String,
    handle: u64,
    row: String,
) -> AppResult<Option<Form>> {
    let ext = state.source(&source).await?;
    // Take the login details from the extension, not from the page.
    let form = ext
        .form_action(handle, &FormAction::Render { reload: false })
        .await?
        .ok_or_else(|| AppError::other("the form is gone; open it again"))?;
    let request = form
        .sections
        .iter()
        .flat_map(|s| &s.rows)
        .find_map(|r| match r {
            FormRow::OAuth { id, oauth, .. } if *id == row => Some(oauth.clone()),
            _ => None,
        })
        .ok_or_else(|| AppError::other("that login button is gone"))?;
    let tokens = oauth::login(&app, &state, &ext.meta().name, request).await?;
    tracing::info!(%source, "login finished");
    Ok(ext
        .form_action(handle, &FormAction::OAuthSuccess { row, tokens })
        .await?)
}

// ---- links ---------------------------------------------------------------------------

#[tauri::command]
pub async fn tracker_links(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
) -> AppResult<Vec<TrackerLink>> {
    Ok(state.library.tracker_links(&source, &manga)?)
}

/// Links a title to a tracker's title. Chapters read from now on are synced.
#[tauri::command]
#[allow(clippy::too_many_arguments)] // command arguments arrive by name
pub async fn link_tracker(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    title: String,
    cover: String,
    tracker: String,
    tracker_manga: String,
    tracker_title: String,
) -> AppResult<Vec<TrackerLink>> {
    let lib = &state.library;
    lib.remember(&source, &manga, &title, &cover)?;
    // Queued chapters need their numbers from the stored list.
    if lib.chapters(&source, &manga)?.is_empty()
        && let Err(e) = store_chapters(&state, &source, &manga).await
    {
        tracing::warn!(%source, %manga, "couldn't fetch chapters: {}", e.message);
    }
    lib.link_tracker(&source, &manga, &tracker, &tracker_manga, &tracker_title)?;
    Ok(lib.tracker_links(&source, &manga)?)
}

#[tauri::command]
pub async fn unlink_tracker(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    tracker: String,
) -> AppResult<Vec<TrackerLink>> {
    state.library.unlink_tracker(&source, &manga, &tracker)?;
    Ok(state.library.tracker_links(&source, &manga)?)
}

#[tauri::command]
pub async fn tracked_progress(
    state: AppStateRef<'_>,
    tracker: String,
    tracker_manga: String,
) -> AppResult<Option<TrackedProgress>> {
    Ok(state
        .source(&tracker)
        .await?
        .tracked_progress(&tracker_manga)
        .await?)
}

// ---- syncing -------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize)]
pub struct SyncSummary {
    /// Actions the trackers finished with.
    pub synced: usize,
    /// Actions that will be tried again.
    pub waiting: usize,
    pub errors: Vec<String>,
    /// Another sync was running.
    pub skipped: bool,
}

#[tauri::command]
pub async fn sync_trackers(app: AppHandle, state: AppStateRef<'_>) -> AppResult<SyncSummary> {
    sync(&app, state.inner()).await
}

/// Hands every due read action to its tracker.
pub async fn sync(app: &AppHandle, state: &Arc<AppState>) -> AppResult<SyncSummary> {
    let Ok(_guard) = state.tracker_lock.try_lock() else {
        return Ok(SyncSummary {
            skipped: true,
            ..SyncSummary::default()
        });
    };
    let mut summary = SyncSummary::default();
    for (tracker, actions) in state.library.due_read_actions(now_ms())? {
        let source = match state.source(&tracker).await {
            Ok(source) => source,
            Err(e) => {
                let ids: Vec<i64> = actions.iter().map(|a| a.id).collect();
                summary.errors.push(format!("{tracker}: {}", e.message));
                summary.waiting += ids.len();
                state.library.finish_read_actions(
                    &ids,
                    &ReadActionOutcome::default(),
                    Some(&e.message),
                )?;
                continue;
            }
        };
        let (behind, caught_up) = split_caught_up(source.as_ref(), actions).await;
        if !caught_up.is_empty() {
            summary.synced += caught_up.len();
            let outcome = ReadActionOutcome {
                discarded: caught_up.clone(),
                retried: Vec::new(),
            };
            state
                .library
                .finish_read_actions(&caught_up, &outcome, None)?;
        }
        if behind.is_empty() {
            continue;
        }
        let ids: Vec<i64> = behind.iter().map(|a| a.id).collect();
        let result = source
            .process_read_actions(&behind)
            .await
            .map_err(|e| AppError::from(e).message);
        let (outcome, error) = match result {
            Ok(outcome) => (outcome, None),
            Err(e) => {
                tracing::info!(%tracker, "tracker sync failed: {e}");
                summary.errors.push(format!("{tracker}: {e}"));
                (ReadActionOutcome::default(), Some(e))
            }
        };
        summary.synced += outcome.discarded.len();
        summary.waiting += ids.len() - outcome.discarded.len();
        state
            .library
            .finish_read_actions(&ids, &outcome, error.as_deref())?;
    }
    if summary.synced + summary.waiting > 0 {
        tracing::info!(
            "tracker sync: {} synced, {} waiting",
            summary.synced,
            summary.waiting
        );
    }
    let _ = app.emit(SYNCED_EVENT, ());
    Ok(summary)
}

/// Syncs shortly after chapters are queued ([`AppState::tracker_kick`]), and
/// when retries come due.
pub async fn schedule(app: AppHandle, state: Arc<AppState>) {
    tokio::time::sleep(Duration::from_secs(20)).await;
    loop {
        let due = state.library.next_read_action_at().ok().flatten();
        if due.is_some_and(|t| t <= now_ms())
            && let Err(e) = sync(&app, &state).await
        {
            tracing::warn!("tracker sync failed: {}", e.message);
        }
        let wait = match state.library.next_read_action_at().ok().flatten() {
            Some(t) => {
                Duration::from_millis((t - now_ms()).clamp(5_000, IDLE.as_millis() as i64) as u64)
            }
            None => IDLE,
        };
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = state.tracker_kick.notified() => tokio::time::sleep(SETTLE).await,
        }
    }
}

/// Queues `chapters` as read for the title's trackers and wakes the syncer.
pub fn queue_read(state: &AppState, source: &str, manga: &str, chapters: &[String]) {
    match state.library.queue_read(source, manga, chapters) {
        Ok(0) => {}
        Ok(_) => state.tracker_kick.notify_one(),
        Err(e) => tracing::warn!(source, manga, "couldn't queue for trackers: {e}"),
    }
}
