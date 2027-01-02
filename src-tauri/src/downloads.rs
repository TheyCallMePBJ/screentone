//! Downloads: a queue in the library, worked through in the background (a
//! chapter at a time per source, sources side by side), pages fetched the
//! same way the reader fetches them. A downloaded chapter's pages are served
//! from disk, so it reads without a connection.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use screentone_core::{
    Error,
    downloads::{self as files, chapter_dir, saved_pages},
    images::sniff,
    library::{Download, Library, QueuedDownload},
    source::{Chapter, Source},
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State, http::StatusCode};
use tokio::sync::{Notify, RwLock, Semaphore};

use crate::{
    error::{AppError, AppResult},
    library::store_chapters,
    protocol::{Served, load_image},
    state::AppState,
};

type AppStateRef<'a> = State<'a, Arc<AppState>>;

/// Sent when the queue or a title's downloads change.
pub const CHANGED_EVENT: &str = "downloads-changed";
/// Sent as a chapter's pages are saved.
pub const PROGRESS_EVENT: &str = "download-progress";
const DIR_KEY: &str = "downloads_dir";
const PAUSED_KEY: &str = "downloads_paused";
/// New chapters of library titles are downloaded as update checks find them.
const AUTO_NEW_KEY: &str = "downloads_auto_new";
/// Downloads of chapters you've read are deleted.
const DELETE_READ_KEY: &str = "downloads_delete_read";
/// Pages of a chapter fetched at the same time (the per-host limit the
/// reader shares applies too).
const PAGES_AT_ONCE: usize = 3;
/// Tries per page, and the waits between them.
const RETRY_WAITS: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(6)];

/// The downloader's state (the queue itself is in the library).
pub struct Downloads {
    /// The downloads folder. Downloading holds it for reading; moving the
    /// folder holds it for writing, so the two don't overlap.
    root: RwLock<PathBuf>,
    default_root: PathBuf,
    paused: AtomicBool,
    kick: Notify,
    /// Sources a worker is downloading from.
    working: Mutex<HashSet<String>>,
    auto_new: AtomicBool,
    delete_read: AtomicBool,
    /// For telling the UI about changes made outside a command (set when
    /// the worker starts).
    app: OnceLock<AppHandle>,
}

impl Downloads {
    pub fn new(library: &Library, data_dir: &Path) -> Self {
        let default_root = data_dir.join("downloads");
        let root = library
            .meta(DIR_KEY)
            .ok()
            .flatten()
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| default_root.clone());
        let flag = |key| library.meta(key).ok().flatten().as_deref() == Some("true");
        Self {
            root: RwLock::new(root),
            default_root,
            paused: AtomicBool::new(flag(PAUSED_KEY)),
            kick: Notify::new(),
            working: Mutex::default(),
            auto_new: AtomicBool::new(flag(AUTO_NEW_KEY)),
            delete_read: AtomicBool::new(flag(DELETE_READ_KEY)),
            app: OnceLock::new(),
        }
    }

    /// Starts on newly queued chapters and tells the UI.
    fn queued(&self) {
        self.kick.notify_one();
        if let Some(app) = self.app.get() {
            changed(app);
        }
    }
}

/// Queues chapters a chapter-list refresh found to be new, when new
/// chapters are downloaded automatically and the title is in the library,
/// unless that's turned off for the title. Of a series read from several
/// sources, only the main title's new chapters are downloaded.
pub fn queue_new(state: &AppState, source: &str, manga: &str, added: &[Chapter]) {
    if added.is_empty() || !state.downloads.auto_new.load(Ordering::Relaxed) {
        return;
    }
    let ids: Vec<String> = added.iter().map(|c| c.id.clone()).collect();
    let lib = &state.library;
    let queued = lib.entry(source, manga).and_then(|e| match e {
        Some(e) if e.in_library => {
            let main = e.sources.first().is_none_or(|m| m.is_title(source, manga));
            if !main {
                tracing::debug!(
                    source,
                    manga,
                    "not downloading new chapters: not the series' main source"
                );
                Ok(0)
            } else if crate::library::downloads_new_chapters(state, source, manga) {
                lib.queue_downloads(source, manga, &ids)
            } else {
                tracing::debug!(
                    source,
                    manga,
                    "not downloading new chapters: turned off for this title"
                );
                Ok(0)
            }
        }
        _ => Ok(0),
    });
    match queued {
        Ok(0) => {}
        Ok(n) => {
            tracing::info!(source, manga, "queued {n} new chapters for download");
            state.downloads.queued();
        }
        Err(e) => tracing::warn!(source, manga, "couldn't queue new chapters: {e}"),
    }
}

/// Deletes the downloads of chapters that were just read, when that's
/// turned on. (The reader calls this once it has left a chapter, so pages
/// don't go while they're on screen.)
pub async fn delete_read(state: &AppState, source: &str, manga: &str, chapters: &[String]) {
    if chapters.is_empty() || !state.downloads.delete_read.load(Ordering::Relaxed) {
        return;
    }
    match remove(state, source, manga, Some(chapters)).await {
        Ok(0) => {}
        Ok(n) => {
            tracing::info!(source, manga, "deleted {n} read chapters' downloads");
            if let Some(app) = state.downloads.app.get() {
                changed(app);
            }
        }
        Err(e) => tracing::warn!(
            source,
            manga,
            "couldn't delete read downloads: {}",
            e.message
        ),
    }
}

/// Deletes downloads of a title (`chapters`, or all), cancelling the ones
/// still queued. Returns how many there were.
async fn remove(
    state: &AppState,
    source: &str,
    manga: &str,
    chapters: Option<&[String]>,
) -> AppResult<usize> {
    let dirs = state.library.remove_downloads(source, manga, chapters)?;
    let root = state.downloads.root.read().await.clone();
    for dir in &dirs {
        remove_files(&root, dir).await;
    }
    Ok(dirs.len())
}

#[derive(Serialize, Clone)]
struct Progress<'a> {
    source_id: &'a str,
    manga_id: &'a str,
    chapter_id: &'a str,
    saved: u32,
    pages: u32,
}

fn changed(app: &AppHandle) {
    let _ = app.emit(CHANGED_EVENT, ());
}

// ---- the worker ----------------------------------------------------------------------

/// Works through the queue for as long as the app runs.
pub async fn schedule(app: AppHandle, state: Arc<AppState>) {
    let _ = state.downloads.app.set(app.clone());
    // Let the app start up first.
    tokio::time::sleep(Duration::from_secs(3)).await;
    loop {
        start_workers(&app, &state);
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(60)) => {}
            _ = state.downloads.kick.notified() => {}
        }
    }
}

/// A worker for each source with chapters waiting (unless paused).
fn start_workers(app: &AppHandle, state: &Arc<AppState>) {
    let d = &state.downloads;
    if d.paused.load(Ordering::Relaxed) {
        return;
    }
    let sources = match state.library.download_sources() {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("couldn't read the download queue: {e}");
            return;
        }
    };
    for source in sources {
        if d.working.lock().unwrap().insert(source.clone()) {
            tauri::async_runtime::spawn(work(app.clone(), state.clone(), source));
        }
    }
}

/// Downloads a source's queued chapters one after another.
async fn work(app: AppHandle, state: Arc<AppState>, source: String) {
    loop {
        if state.downloads.paused.load(Ordering::Relaxed) {
            break;
        }
        let next = match state.library.next_download(&source) {
            Ok(Some(d)) => d,
            Ok(None) => break,
            Err(e) => {
                tracing::warn!(%source, "couldn't read the download queue: {e}");
                break;
            }
        };
        let outcome = download_chapter(&app, &state, &next).await;
        if let Err(e) = outcome {
            tracing::warn!(
                source = %next.source_id,
                manga = %next.manga_id,
                chapter = %next.chapter_id,
                "download failed: {}",
                e.message
            );
            if let Err(e) = state.library.fail_download(
                &next.source_id,
                &next.manga_id,
                &next.chapter_id,
                &e.message,
                e.kind == "cloudflare",
            ) {
                tracing::warn!("couldn't note a failed download: {e}");
                break;
            }
        }
        changed(&app);
    }
    state.downloads.working.lock().unwrap().remove(&source);
    // Anything queued while this worker was stopping gets a new one.
    state.downloads.kick.notify_one();
}

/// Why a chapter's download stopped before it was done, other than an error.
enum Stop {
    Paused,
    Cancelled,
}

/// Downloads one chapter, picking up where an earlier try left off.
/// `Ok` also covers stopping because of a pause or a cancel.
async fn download_chapter(app: &AppHandle, state: &Arc<AppState>, d: &Download) -> AppResult<()> {
    let root = state.downloads.root.read().await;
    let dir = chapter_dir(&root, &d.dir);
    let source = state.source(&d.source_id).await?;
    let urls = source.pages(&d.manga_id, &d.chapter_id).await?;
    if urls.is_empty() {
        return Err(AppError::other(
            "The source listed no pages for this chapter",
        ));
    }
    let total = urls.len() as u32;
    let have = saved_pages(&dir).map_err(io_error)?;
    let saved = Arc::new(AtomicU32::new(
        have.keys().filter(|i| **i < total).count() as u32
    ));
    let report = {
        let (app, state, d, saved) = (app.clone(), state.clone(), d.clone(), saved.clone());
        move || -> bool {
            let n = saved.load(Ordering::Relaxed);
            let still_queued = state
                .library
                .download_progress(&d.source_id, &d.manga_id, &d.chapter_id, n, total)
                .unwrap_or(true);
            let _ = app.emit(
                PROGRESS_EVENT,
                Progress {
                    source_id: &d.source_id,
                    manga_id: &d.manga_id,
                    chapter_id: &d.chapter_id,
                    saved: n,
                    pages: total,
                },
            );
            still_queued
        }
    };
    if !report() {
        return Ok(());
    }

    let stop: Arc<Mutex<Option<Stop>>> = Arc::default();
    let permits = Arc::new(Semaphore::new(PAGES_AT_ONCE));
    let mut tasks = tokio::task::JoinSet::new();
    for (i, url) in urls.into_iter().enumerate() {
        let i = i as u32;
        if have.contains_key(&i) {
            continue;
        }
        let (state, stop, permits, saved, report, dir) = (
            state.clone(),
            stop.clone(),
            permits.clone(),
            saved.clone(),
            report.clone(),
            dir.clone(),
        );
        let source_id = d.source_id.clone();
        tasks.spawn(async move {
            let _permit = permits.acquire().await.expect("never closed");
            if stop.lock().unwrap().is_some() {
                return Ok(());
            }
            if state.downloads.paused.load(Ordering::Relaxed) {
                stop.lock().unwrap().get_or_insert(Stop::Paused);
                return Ok(());
            }
            let (bytes, mime) = fetch_page(&state, &source_id, &url)
                .await
                .map_err(|e| page_error(i, e))?;
            files::save_page(&dir, i, total, &bytes, mime).map_err(io_error)?;
            saved.fetch_add(1, Ordering::Relaxed);
            if !report() {
                stop.lock().unwrap().get_or_insert(Stop::Cancelled);
            }
            Ok::<_, AppError>(())
        });
    }
    let mut failure = None;
    while let Some(result) = tasks.join_next().await {
        match result {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                // Cloudflare stops the rest: every page would hit it too.
                if e.kind == "cloudflare" {
                    stop.lock().unwrap().get_or_insert(Stop::Paused);
                }
                failure.get_or_insert(e);
            }
            Err(e) => {
                failure.get_or_insert(AppError::other(format!("a page download crashed: {e}")));
            }
        }
    }
    let stopped = stop.lock().unwrap().take();
    // Cancelled: whatever else happened, the files go (deleting the download
    // removed the folder, but pages may have been saved since).
    let gone = || {
        let lib = &state.library;
        matches!(
            lib.download(&d.source_id, &d.manga_id, &d.chapter_id),
            Ok(None)
        )
    };
    if matches!(stopped, Some(Stop::Cancelled)) || gone() {
        remove_files(&root, &d.dir).await;
        return Ok(());
    }
    if let Some(e) = failure {
        return Err(e);
    }
    if matches!(stopped, Some(Stop::Paused)) {
        return Ok(());
    }
    let lib = &state.library;
    let pages = saved_pages(&dir).map_err(io_error)?;
    let complete = (0..total).all(|i| pages.contains_key(&i));
    if !complete {
        return Err(AppError::other("Some pages are missing from the folder"));
    }
    let bytes = files::size(&dir);
    if !lib.finish_download(&d.source_id, &d.manga_id, &d.chapter_id, total, bytes)? {
        // Cancelled as it finished.
        remove_files(&root, &d.dir).await;
    }
    Ok(())
}

/// A page, with a couple more tries if it fails (but not for Cloudflare,
/// which needs the user).
async fn fetch_page(state: &AppState, source: &str, url: &str) -> Served {
    let mut waits = RETRY_WAITS.iter();
    loop {
        match load_image(state, source, url, false).await {
            Ok(page) => return Ok(page),
            Err(e) if is_cloudflare(&e) => return Err(e),
            Err(e) => match waits.next() {
                Some(wait) => {
                    tracing::debug!(%url, "page failed, trying again: {}", e.1);
                    tokio::time::sleep(*wait).await;
                }
                None => return Err(e),
            },
        }
    }
}

fn is_cloudflare((status, body): &(StatusCode, String)) -> bool {
    *status == StatusCode::FORBIDDEN && body == "cloudflare"
}

fn page_error(index: u32, e: (StatusCode, String)) -> AppError {
    if is_cloudflare(&e) {
        AppError {
            kind: "cloudflare",
            message: "The source needs a Cloudflare check".into(),
            url: None,
        }
    } else {
        AppError::other(format!("Page {} didn't download: {}", index + 1, e.1))
    }
}

fn io_error(e: std::io::Error) -> AppError {
    AppError::from(Error::Io(e))
}

async fn remove_files(root: &Path, dir: &str) {
    let (root, dir) = (root.to_owned(), dir.to_owned());
    let result = tokio::task::spawn_blocking(move || files::remove_chapter(&root, &dir)).await;
    if let Ok(Err(e)) = result {
        tracing::warn!("couldn't delete a download's files: {e}");
    }
}

// ---- reading downloaded chapters ------------------------------------------------------

/// The pages of a downloaded chapter, as addresses the `img` protocol
/// serves from disk; `None` if it isn't downloaded (or its files are gone).
pub async fn local_pages(
    state: &AppState,
    source: &str,
    manga: &str,
    chapter: &str,
) -> Option<Vec<String>> {
    let d = state.library.download(source, manga, chapter).ok()??;
    if d.state != screentone_core::library::DownloadState::Done {
        return None;
    }
    let dir = chapter_dir(&state.downloads.root.read().await, &d.dir);
    let pages = saved_pages(&dir).ok()?;
    if !(0..d.pages).all(|i| pages.contains_key(&i)) {
        tracing::warn!(%source, %manga, %chapter, "a downloaded chapter's files are missing");
        return None;
    }
    Some(
        (0..d.pages)
            .map(|i| {
                let key = serde_json::json!([source, manga, chapter, i]).to_string();
                format!("download:{}", B64.encode(key))
            })
            .collect(),
    )
}

/// Serves `d/<encoded>` for the `img` protocol.
pub async fn serve_page(state: &AppState, encoded: &str) -> Served {
    let not_found = |m: &str| (StatusCode::NOT_FOUND, m.to_owned());
    let (source, manga, chapter, index): (String, String, String, u32) = B64
        .decode(encoded)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or((StatusCode::BAD_REQUEST, "bad page address".to_owned()))?;
    let d = state
        .library
        .download(&source, &manga, &chapter)
        .ok()
        .flatten()
        .ok_or_else(|| not_found("This chapter isn't downloaded any more"))?;
    let dir = chapter_dir(&state.downloads.root.read().await, &d.dir);
    let path = saved_pages(&dir)
        .ok()
        .and_then(|mut p| p.remove(&index))
        .ok_or_else(|| not_found("The page's file is missing"))?;
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|e| not_found(&e.to_string()))?;
    let mime = sniff(&bytes).ok_or_else(|| not_found("The page's file isn't an image"))?;
    Ok((bytes, mime))
}

// ---- commands -------------------------------------------------------------------------

/// Queues chapters of a title for download. A title not seen before is
/// remembered, and its chapter list stored, first.
#[tauri::command]
pub async fn download_chapters(
    app: AppHandle,
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    chapters: Vec<String>,
    title: String,
    cover: String,
) -> AppResult<usize> {
    let lib = &state.library;
    if lib.remember(&source, &manga, &title, &cover)? {
        let state = state.inner().clone();
        let (source, manga) = (source.clone(), manga.clone());
        tauri::async_runtime::spawn(async move {
            crate::library::keep_details(&state, &source, &manga).await;
        });
    }
    if lib.chapters(&source, &manga)?.is_empty() {
        store_chapters(&state, &source, &manga).await?;
    }
    let queued = lib.queue_downloads(&source, &manga, &chapters)?;
    if queued > 0 {
        state.downloads.kick.notify_one();
        changed(&app);
    }
    Ok(queued)
}

/// A title's downloads (done, queued and failed).
#[tauri::command]
pub async fn title_downloads(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
) -> AppResult<Vec<Download>> {
    Ok(state.library.downloads_of(&source, &manga)?)
}

/// Queued and failed downloads of every title.
#[tauri::command]
pub async fn download_queue(state: AppStateRef<'_>) -> AppResult<Vec<QueuedDownload>> {
    Ok(state.library.download_queue()?)
}

/// Deletes downloads of a title (`chapters`, or all), cancelling the ones
/// still queued.
#[tauri::command]
pub async fn remove_downloads(
    app: AppHandle,
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    chapters: Option<Vec<String>>,
) -> AppResult<()> {
    remove(&state, &source, &manga, chapters.as_deref()).await?;
    changed(&app);
    Ok(())
}

/// The reader left a chapter after reading it to the end. With "delete
/// after reading" on, the chapter's download is deleted.
#[tauri::command]
pub async fn finished_chapter(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    chapter: String,
) -> AppResult<()> {
    delete_read(&state, &source, &manga, &[chapter]).await;
    Ok(())
}

/// Turns automatic downloading of new chapters, and deleting chapters
/// after reading, on or off (each left alone when not given).
#[tauri::command]
pub async fn set_download_options(
    app: AppHandle,
    state: AppStateRef<'_>,
    auto_new: Option<bool>,
    delete_read: Option<bool>,
) -> AppResult<()> {
    let d = &state.downloads;
    for (value, flag, key) in [
        (auto_new, &d.auto_new, AUTO_NEW_KEY),
        (delete_read, &d.delete_read, DELETE_READ_KEY),
    ] {
        if let Some(on) = value {
            state
                .library
                .set_meta(key, if on { "true" } else { "false" })?;
            flag.store(on, Ordering::Relaxed);
        }
    }
    changed(&app);
    Ok(())
}

#[tauri::command]
pub async fn retry_downloads(app: AppHandle, state: AppStateRef<'_>) -> AppResult<()> {
    if state.library.retry_failed_downloads()? > 0 {
        state.downloads.kick.notify_one();
        changed(&app);
    }
    Ok(())
}

#[tauri::command]
pub async fn pause_downloads(
    app: AppHandle,
    state: AppStateRef<'_>,
    paused: bool,
) -> AppResult<()> {
    state.downloads.paused.store(paused, Ordering::Relaxed);
    state
        .library
        .set_meta(PAUSED_KEY, if paused { "true" } else { "false" })?;
    if !paused {
        state.downloads.kick.notify_one();
    }
    changed(&app);
    Ok(())
}

#[derive(Serialize)]
pub struct DownloadsInfo {
    dir: PathBuf,
    /// The folder is the default one (in the app's data folder).
    default: bool,
    paused: bool,
    /// Bytes the downloads take up.
    size: u64,
    /// New chapters of library titles are downloaded automatically.
    auto_new: bool,
    /// Chapters are deleted once read.
    delete_read: bool,
}

#[tauri::command]
pub async fn downloads_info(state: AppStateRef<'_>) -> AppResult<DownloadsInfo> {
    info(&state).await
}

async fn info(state: &AppState) -> AppResult<DownloadsInfo> {
    let dir = state.downloads.root.read().await.clone();
    let tops = top_folders(&state.library)?;
    let measure = dir.clone();
    let size = tokio::task::spawn_blocking(move || {
        tops.iter().map(|t| files::size(&measure.join(t))).sum()
    })
    .await
    .unwrap_or(0);
    Ok(DownloadsInfo {
        default: dir == state.downloads.default_root,
        paused: state.downloads.paused.load(Ordering::Relaxed),
        auto_new: state.downloads.auto_new.load(Ordering::Relaxed),
        delete_read: state.downloads.delete_read.load(Ordering::Relaxed),
        dir,
        size,
    })
}

/// The downloads' source folders (the first part of each download's folder).
fn top_folders(library: &Library) -> AppResult<Vec<String>> {
    let mut tops: Vec<String> = library
        .download_dirs()?
        .into_iter()
        .filter_map(|d| d.split('/').next().map(str::to_owned))
        .collect();
    tops.sort_unstable();
    tops.dedup();
    Ok(tops)
}

/// Asks for a new downloads folder and moves the downloads there. `None` if
/// the user didn't pick one.
#[tauri::command]
pub async fn choose_downloads_dir(
    app: AppHandle,
    state: AppStateRef<'_>,
) -> AppResult<Option<DownloadsInfo>> {
    use tauri_plugin_dialog::DialogExt;
    let current = state.downloads.root.read().await.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut dialog = app.dialog().file().set_title("Downloads folder");
    if current.exists() {
        dialog = dialog.set_directory(&current);
    }
    dialog.pick_folder(move |folder| {
        let _ = tx.send(folder);
    });
    let Some(folder) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let folder = folder
        .into_path()
        .map_err(|e| AppError::other(format!("Can't use that folder: {e}")))?;
    move_root(&app, &state, folder).await?;
    Ok(Some(info(&state).await?))
}

/// Moves the downloads back to the default folder.
#[tauri::command]
pub async fn reset_downloads_dir(
    app: AppHandle,
    state: AppStateRef<'_>,
) -> AppResult<DownloadsInfo> {
    let default = state.downloads.default_root.clone();
    move_root(&app, &state, default).await?;
    info(&state).await
}

async fn move_root(app: &AppHandle, state: &AppState, to: PathBuf) -> AppResult<()> {
    // Waits for chapters being downloaded to finish (new ones wait for this).
    let mut root = state.downloads.root.write().await;
    let from = root.clone();
    let tops = top_folders(&state.library)?;
    let target = to.clone();
    tokio::task::spawn_blocking(move || files::move_folders(&from, &target, &tops))
        .await
        .map_err(|e| AppError::other(e.to_string()))?
        .map_err(|e| AppError::other(format!("Couldn't move the downloads: {e}")))?;
    let value = if to == state.downloads.default_root {
        String::new()
    } else {
        to.to_string_lossy().into_owned()
    };
    state.library.set_meta(DIR_KEY, &value)?;
    *root = to;
    drop(root);
    changed(app);
    Ok(())
}

#[tauri::command]
pub async fn open_downloads_folder(state: AppStateRef<'_>) -> AppResult<()> {
    let dir = state.downloads.root.read().await.clone();
    std::fs::create_dir_all(&dir).map_err(io_error)?;
    crate::about::open(dir.as_os_str())
}
