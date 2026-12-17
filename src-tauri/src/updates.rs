//! Update checks: re-fetch the chapter list of every library title and
//! store what's new. Paperback 0.8 has no "what changed" API, so this is the
//! only way.

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use screentone_core::{
    library::{LibraryEntry, now_ms},
    source::{Source, reading_order},
};
use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::sync::Semaphore;

use crate::{error::AppResult, library::notify_changed, state::AppState};

pub const PROGRESS_EVENT: &str = "update-progress";
const LAST_CHECK_KEY: &str = "last_update_check";
/// Sources checked at the same time. Titles of one source go one at a time,
/// which the sources' own rate limits would force anyway.
const SOURCES_AT_ONCE: usize = 4;
/// How often the background check runs.
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
    pub new_chapters: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Failure {
    pub source_id: String,
    pub manga_id: String,
    pub title: String,
    pub error: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CheckSummary {
    pub checked: usize,
    pub new_chapters: usize,
    pub failures: Vec<Failure>,
    /// Another check was already running.
    pub skipped: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub running: bool,
    pub last_check: Option<i64>,
}

pub fn status(state: &AppState) -> AppResult<Status> {
    Ok(Status {
        running: state.update_lock.try_lock().is_err(),
        last_check: last_check(state),
    })
}

fn last_check(state: &AppState) -> Option<i64> {
    state
        .library
        .meta(LAST_CHECK_KEY)
        .ok()
        .flatten()
        .and_then(|v| v.parse().ok())
}

pub async fn run(app: &AppHandle, state: &Arc<AppState>) -> AppResult<CheckSummary> {
    let Ok(_guard) = state.update_lock.try_lock() else {
        return Ok(CheckSummary {
            skipped: true,
            ..CheckSummary::default()
        });
    };
    let entries = state.library.check_targets()?;
    let total = entries.len();
    let mut by_source: BTreeMap<String, Vec<LibraryEntry>> = BTreeMap::new();
    for e in entries {
        by_source.entry(e.source_id.clone()).or_default().push(e);
    }

    let done = Arc::new(AtomicUsize::new(0));
    let new_chapters = Arc::new(AtomicUsize::new(0));
    let failures = Arc::new(Mutex::new(Vec::new()));
    let permits = Arc::new(Semaphore::new(SOURCES_AT_ONCE));
    let report = {
        let (app, done, new_chapters) = (app.clone(), done.clone(), new_chapters.clone());
        move || {
            let _ = app.emit(
                PROGRESS_EVENT,
                Progress {
                    done: done.load(Ordering::Relaxed),
                    total,
                    new_chapters: new_chapters.load(Ordering::Relaxed),
                },
            );
        }
    };
    report();

    let mut tasks = Vec::new();
    for (source_id, titles) in by_source {
        let (state, permits, done, new_chapters, failures, report) = (
            state.clone(),
            permits.clone(),
            done.clone(),
            new_chapters.clone(),
            failures.clone(),
            report.clone(),
        );
        tasks.push(tauri::async_runtime::spawn(async move {
            let _permit = permits.acquire().await;
            let source = state.source(&source_id).await.map_err(|e| e.message);
            for entry in titles {
                let result = match &source {
                    Ok(source) => check_one(&state, source.as_ref(), &entry).await,
                    Err(e) => Err(e.clone()),
                };
                match result {
                    Ok(added) => {
                        new_chapters.fetch_add(added, Ordering::Relaxed);
                        let _ = state
                            .library
                            .record_check(&entry.source_id, &entry.manga_id, None);
                    }
                    Err(error) => {
                        tracing::info!(
                            source = %entry.source_id,
                            manga = %entry.manga_id,
                            "update check failed: {error}"
                        );
                        let _ = state.library.record_check(
                            &entry.source_id,
                            &entry.manga_id,
                            Some(&error),
                        );
                        failures.lock().unwrap().push(Failure {
                            source_id: entry.source_id.clone(),
                            manga_id: entry.manga_id.clone(),
                            title: entry.title.clone(),
                            error,
                        });
                    }
                }
                done.fetch_add(1, Ordering::Relaxed);
                report();
            }
        }));
    }
    for task in tasks {
        if let Err(e) = task.await {
            tracing::warn!("update check task failed: {e}");
        }
    }

    state
        .library
        .set_meta(LAST_CHECK_KEY, &now_ms().to_string())?;
    notify_changed(app);
    let failures = std::mem::take(&mut *failures.lock().unwrap());
    Ok(CheckSummary {
        checked: total - failures.len(),
        new_chapters: new_chapters.load(Ordering::Relaxed),
        failures,
        skipped: false,
    })
}

async fn check_one(
    state: &AppState,
    source: &impl Source,
    entry: &LibraryEntry,
) -> Result<usize, String> {
    let chapters = source
        .chapters(&entry.manga_id)
        .await
        .map_err(|e| crate::error::AppError::from(e).message)?;
    if chapters.is_empty() {
        // Usually a page the source couldn't parse; keep the old list.
        return Err("the source returned no chapters".into());
    }
    let added = state
        .library
        .sync_chapters(&entry.source_id, &entry.manga_id, &reading_order(chapters))
        .map_err(|e| e.to_string())?;
    crate::downloads::queue_new(state, &entry.source_id, &entry.manga_id, &added);
    // Titles saved before details were kept get them once, for showing
    // their page offline.
    if matches!(
        state
            .library
            .saved_details(&entry.source_id, &entry.manga_id),
        Ok(None)
    ) {
        match source.manga_details(&entry.manga_id).await {
            Ok(details) => {
                let _ = state
                    .library
                    .save_details(&entry.source_id, &entry.manga_id, &details);
            }
            Err(e) => tracing::info!(manga = %entry.manga_id, "couldn't fetch the details: {e}"),
        }
    }
    Ok(added.len())
}

/// Checks in the background: shortly after start if the last check is older
/// than [`INTERVAL`], then every [`INTERVAL`].
pub async fn schedule(app: AppHandle, state: Arc<AppState>) {
    tokio::time::sleep(Duration::from_secs(30)).await;
    loop {
        let due = last_check(&state).is_none_or(|t| now_ms() - t >= INTERVAL.as_millis() as i64);
        let has_titles = state.library.library().is_ok_and(|l| !l.is_empty());
        if due && has_titles {
            match run(&app, &state).await {
                Ok(s) if !s.skipped => tracing::info!(
                    "update check: {} new chapters, {} failed",
                    s.new_chapters,
                    s.failures.len()
                ),
                Ok(_) => {}
                Err(e) => tracing::warn!("update check failed: {}", e.message),
            }
        }
        tokio::time::sleep(Duration::from_secs(15 * 60)).await;
    }
}
