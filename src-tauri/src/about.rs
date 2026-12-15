//! What the Settings page's About section shows: the version, where the app
//! keeps things, and a log file for bug reports (a release build has no
//! terminal to log to).

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use tauri::State;
use tracing_subscriber::Layer;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt};

use crate::error::{AppError, AppResult};

/// The project's page; the only address `open_link` opens.
pub const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// Where the app keeps things.
#[derive(Debug, Clone, Serialize)]
pub struct Paths {
    pub data: PathBuf,
    pub cache: PathBuf,
    pub logs: PathBuf,
}

impl Paths {
    pub fn new(data: &Path, cache: &Path) -> Self {
        Self {
            data: data.to_owned(),
            cache: cache.to_owned(),
            logs: data.join("logs"),
        }
    }

    pub fn log_file(&self) -> PathBuf {
        self.logs.join("screentone.log")
    }
}

/// Logs to the terminal and to `logs/screentone.log`; the previous run's log
/// is kept as `screentone.previous.log` (the one to attach after a crash).
/// Panics are logged too.
pub fn init_logging(paths: &Paths) {
    let filter = || {
        EnvFilter::try_from_env("SCREENTONE_LOG")
            .unwrap_or_else(|_| "warn,screentone=info,screentone_app=info,extension=info".into())
    };
    let file = fs::create_dir_all(&paths.logs).ok().and_then(|()| {
        let log = paths.log_file();
        let _ = fs::rename(&log, paths.logs.join("screentone.previous.log"));
        File::create(&log).ok()
    });
    let to_file = file.map(|f| {
        fmt::layer()
            .with_ansi(false)
            .with_writer(Mutex::new(f))
            .with_filter(filter())
    });
    let _ = tracing_subscriber::registry()
        .with(fmt::layer().with_filter(filter()))
        .with(to_file)
        .try_init();

    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!("panic: {info}");
        default_hook(info);
    }));
}

#[derive(Serialize)]
pub struct AppInfo {
    version: String,
    repository: &'static str,
    license: &'static str,
    data_dir: PathBuf,
    cache_dir: PathBuf,
    log_file: PathBuf,
}

#[tauri::command]
pub fn app_info(app: tauri::AppHandle, paths: State<'_, Paths>) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        repository: REPOSITORY,
        license: env!("CARGO_PKG_LICENSE"),
        data_dir: paths.data.clone(),
        cache_dir: paths.cache.clone(),
        log_file: paths.log_file(),
    }
}

/// Writes a failure the UI noticed (a save that didn't go through, an
/// unexpected script error) into the log.
#[tauri::command]
pub fn log_ui_error(message: String) {
    tracing::warn!(target: "ui", "{}", message.chars().take(2000).collect::<String>());
}

/// Opens one of the app's folders (`data` or `logs`) in the file manager.
#[tauri::command]
pub fn open_folder(which: String, paths: State<'_, Paths>) -> AppResult<()> {
    let dir = match which.as_str() {
        "data" => &paths.data,
        "logs" => &paths.logs,
        _ => return Err(AppError::other(format!("unknown folder: {which}"))),
    };
    open(dir.as_os_str())
}

/// Opens a page of the project's site in the browser. Only those: a page
/// asking to open anything else gets an error.
#[tauri::command]
pub fn open_link(url: String) -> AppResult<()> {
    if url != REPOSITORY && !url.starts_with(&format!("{REPOSITORY}/")) {
        return Err(AppError::other("not a link the app opens"));
    }
    open(url.as_ref())
}

/// Hands a path or URL to the desktop's default handler.
pub(crate) fn open(target: &std::ffi::OsStr) -> AppResult<()> {
    #[cfg(target_os = "windows")]
    let mut cmd = std::process::Command::new("explorer");
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(target)
        .spawn()
        .map(drop)
        .map_err(|e| AppError::other(format!("couldn't open {}: {e}", target.to_string_lossy())))
}
