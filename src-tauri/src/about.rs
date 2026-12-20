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
    let mut cmd = {
        let mut cmd = std::process::Command::new("xdg-open");
        leave_appimage(&mut cmd);
        cmd
    };
    cmd.arg(target)
        .spawn()
        .map(drop)
        .map_err(|e| AppError::other(format!("couldn't open {}: {e}", target.to_string_lossy())))
}

/// Variables an AppImage's launcher points into the AppImage (its own
/// libraries, from the older distribution it was built on, and their
/// plugins and data). Lists keep their other entries; the rest are dropped.
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const APPIMAGE_VARS: &[&str] = &[
    "PATH",
    "LD_LIBRARY_PATH",
    "XDG_DATA_DIRS",
    "GSETTINGS_SCHEMA_DIR",
    "GI_TYPELIB_PATH",
    "GIO_MODULE_DIR",
    "GTK_DATA_PREFIX",
    "GTK_EXE_PREFIX",
    "GTK_PATH",
    "GTK_IM_MODULE_FILE",
    "GDK_PIXBUF_MODULE_FILE",
    "GST_PLUGIN_SYSTEM_PATH",
    "GST_PLUGIN_SYSTEM_PATH_1_0",
    "PYTHONPATH",
    "PERLLIB",
    "QT_PLUGIN_PATH",
];

/// Run from an AppImage, a program the app starts (`xdg-open`, the file
/// manager or browser after it) would inherit those variables and load the
/// AppImage's old libraries instead of its own, and fail: the system's
/// `gio` stops with "undefined symbol". Gives it the environment it would
/// have had outside the AppImage.
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn leave_appimage(cmd: &mut std::process::Command) {
    let (Some(_), Some(appdir)) = (std::env::var_os("APPIMAGE"), std::env::var("APPDIR").ok())
    else {
        return;
    };
    for &name in APPIMAGE_VARS {
        if let Ok(value) = std::env::var(name) {
            match without_dir(&value, &appdir) {
                Some(kept) => cmd.env(name, kept),
                None => cmd.env_remove(name),
            };
        }
    }
    // Set by the launcher to its own choice, over the user's.
    for name in ["GTK_THEME", "APPDIR", "APPIMAGE", "ARGV0", "OWD"] {
        cmd.env_remove(name);
    }
}

/// `value` (a `:`-separated list) without the entries inside `dir`, or
/// `None` if nothing else is left.
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn without_dir(value: &str, dir: &str) -> Option<String> {
    let dir = dir.trim_end_matches('/');
    let kept: Vec<&str> = value
        .split(':')
        .filter(|entry| {
            !entry.is_empty()
                && entry != &dir
                && !entry
                    .strip_prefix(dir)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .collect();
    (!kept.is_empty()).then(|| kept.join(":"))
}

#[cfg(all(test, not(any(target_os = "windows", target_os = "macos"))))]
mod tests {
    use super::without_dir;

    #[test]
    fn appimage_entries_are_left_out() {
        let dir = "/tmp/.mount_screenXYZ";
        // As the launcher sets them: its own entries first, the old value
        // (maybe empty) after.
        assert_eq!(
            without_dir(
                "/tmp/.mount_screenXYZ/usr/lib/:/tmp/.mount_screenXYZ/lib64/:",
                dir
            ),
            None
        );
        assert_eq!(
            without_dir(
                "/tmp/.mount_screenXYZ/usr/bin/:/usr/local/bin:/usr/bin",
                dir
            )
            .as_deref(),
            Some("/usr/local/bin:/usr/bin")
        );
        assert_eq!(
            without_dir("/tmp/.mount_screenXYZ//usr/lib/gio/modules", dir),
            None
        );
        assert_eq!(
            without_dir(
                "/tmp/.mount_screenXYZ/usr/share:/usr/share:/usr/local/share/",
                "/tmp/.mount_screenXYZ/"
            )
            .as_deref(),
            Some("/usr/share:/usr/local/share/")
        );
        // A folder that only starts with the same characters stays.
        assert_eq!(
            without_dir("/tmp/.mount_screenXYZ2/lib", dir).as_deref(),
            Some("/tmp/.mount_screenXYZ2/lib")
        );
    }
}
