//! screentone desktop app.

mod about;
mod app_update;
mod cloudflare;
mod commands;
mod downloads;
mod error;
mod library;
mod oauth;
mod protocol;
mod state;
mod trackers;
mod updates;

use std::sync::Arc;

use tauri::{Manager, RunEvent};

use crate::state::AppState;

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let paths = app.path();
            // SCREENTONE_DATA_DIR keeps data and cache in one folder instead
            // (development, or running the CLI against the app's data).
            let (data, cache) = match std::env::var_os("SCREENTONE_DATA_DIR") {
                Some(dir) => {
                    let dir = std::path::PathBuf::from(dir);
                    (dir.clone(), dir.join("cache"))
                }
                None => (paths.app_data_dir()?, paths.app_cache_dir()?),
            };
            let paths = about::Paths::new(&data, &cache);
            about::init_logging(&paths);
            app.manage(paths);
            tracing::info!(
                version = %app.package_info().version,
                data = %data.display(),
                cache = %cache.display(),
                "starting"
            );
            let state = Arc::new(AppState::new(&data, &cache)?);
            app.manage(state.clone());
            tauri::async_runtime::spawn(updates::schedule(app.handle().clone(), state.clone()));
            tauri::async_runtime::spawn(trackers::schedule(app.handle().clone(), state.clone()));
            tauri::async_runtime::spawn(downloads::schedule(app.handle().clone(), state));
            Ok(())
        })
        .on_page_load(|webview, payload| {
            // Debug builds: SCREENTONE_ROUTE opens a page at startup, e.g.
            // `browse/MangaKatana`, and SCREENTONE_EVAL then runs a line of
            // JavaScript in it (for screenshots and quick checks).
            #[cfg(debug_assertions)]
            {
                use std::sync::atomic::{AtomicBool, Ordering};
                static DONE: AtomicBool = AtomicBool::new(false);
                if webview.label() == "main"
                    && matches!(payload.event(), tauri::webview::PageLoadEvent::Finished)
                    && !DONE.swap(true, Ordering::Relaxed)
                {
                    if let Ok(route) = std::env::var("SCREENTONE_ROUTE") {
                        let hash = serde_json::to_string(&format!("#/{route}")).unwrap_or_default();
                        let _ = webview.eval(format!("location.hash = {hash}"));
                    }
                    if let Ok(script) = std::env::var("SCREENTONE_EVAL") {
                        let _ = webview.eval(script);
                    }
                }
            }
            #[cfg(not(debug_assertions))]
            let _ = (webview, payload);
        })
        .register_asynchronous_uri_scheme_protocol("img", protocol::handle)
        .invoke_handler(tauri::generate_handler![
            commands::repos,
            commands::repo_index,
            commands::remove_repo,
            commands::installed_sources,
            commands::install_source,
            commands::remove_source,
            commands::source_info,
            commands::home_sections,
            commands::view_more,
            commands::search_options,
            commands::search,
            commands::manga_details,
            commands::chapters,
            commands::pages,
            commands::share_url,
            commands::solve_cloudflare,
            commands::image_cache_size,
            commands::clear_image_cache,
            downloads::download_chapters,
            downloads::title_downloads,
            downloads::download_queue,
            downloads::remove_downloads,
            downloads::retry_downloads,
            downloads::pause_downloads,
            downloads::downloads_info,
            downloads::choose_downloads_dir,
            downloads::reset_downloads_dir,
            downloads::open_downloads_folder,
            downloads::finished_chapter,
            downloads::set_download_options,
            about::app_info,
            about::open_folder,
            about::open_link,
            about::log_ui_error,
            app_update::check_app_update,
            app_update::install_app_update,
            library::library,
            library::history,
            library::manga_state,
            library::set_in_library,
            library::save_progress,
            library::set_read,
            library::updates,
            library::check_updates,
            library::update_status,
            library::manga_settings,
            library::set_manga_settings,
            library::set_default_manga_settings,
            library::default_manga_settings,
            library::attach_source,
            library::detach_source,
            library::set_main_source,
            library::categories,
            library::add_category,
            library::rename_category,
            library::remove_category,
            library::order_categories,
            library::set_manga_categories,
            trackers::source_menu,
            trackers::progress_form,
            trackers::form_action,
            trackers::oauth_login,
            trackers::tracker_links,
            trackers::link_tracker,
            trackers::unlink_tracker,
            trackers::tracked_progress,
            trackers::sync_trackers,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build the app");

    app.run(|app, event| {
        if let RunEvent::Exit = event
            && let Some(state) = app.try_state::<Arc<AppState>>()
        {
            state.save_cookies();
        }
    });
}
