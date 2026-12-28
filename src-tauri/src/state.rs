//! Everything the app keeps for its lifetime: the network client, installed
//! sources, loaded extension hosts, the library and the image cache.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use screentone_core::{
    compat::{AnySource, LoadOptions},
    images::ImageCache,
    library::{KeySource, Library},
    net::{HttpClient, LiveClient, LiveClientConfig},
    repo::SourceStore,
    runtime::HostConfig,
    state::StateStore,
};
use tokio::sync::{OnceCell, Semaphore};

use crate::{
    downloads::Downloads,
    error::{AppError, AppResult},
};

/// Page and cover cache size.
const IMAGE_CACHE_BYTES: u64 = 1024 * 1024 * 1024;
/// Concurrent image downloads per host.
const IMAGES_PER_HOST: usize = 4;

pub struct AppState {
    pub http: Arc<LiveClient>,
    pub store: SourceStore,
    pub images: ImageCache,
    /// Library, progress and extension state.
    pub library: Arc<Library>,
    pub downloads: Downloads,
    /// Held while an update check runs.
    pub update_lock: tokio::sync::Mutex<()>,
    /// Held while trackers sync.
    pub tracker_lock: tokio::sync::Mutex<()>,
    /// Wakes the tracker syncer after chapters are queued.
    pub tracker_kick: tokio::sync::Notify,
    /// Loaded sources. A cell per id, so a source loads once even if several
    /// commands ask for it at the same time.
    loaded: Mutex<HashMap<String, Arc<OnceCell<Arc<AnySource>>>>>,
    /// Per-source user agent, set after a Cloudflare check (the clearance
    /// cookie only works with the UA of the webview that earned it).
    user_agents: Mutex<HashMap<String, String>>,
    user_agents_file: PathBuf,
    image_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    host_limits: Mutex<HashMap<String, Arc<Semaphore>>>,
}

impl AppState {
    pub fn new(data_dir: &Path, cache_dir: &Path) -> anyhow::Result<Self> {
        std::fs::create_dir_all(data_dir)?;
        let http = Arc::new(LiveClient::new(LiveClientConfig {
            cookie_file: Some(data_dir.join("cookies.json")),
        })?);
        let library = Library::open(
            &data_dir.join("library.db"),
            &KeySource::Keyring {
                fallback_file: data_dir.join("keychain.key"),
            },
        )?;
        // Extension state used to live in a JSON file.
        match library.import_state_file(&data_dir.join("state.json")) {
            Ok(0) => {}
            Ok(n) => tracing::info!("imported {n} extension state values"),
            Err(e) => tracing::warn!("couldn't import the old extension state: {e}"),
        }
        let user_agents_file = data_dir.join("user_agents.json");
        let user_agents = std::fs::read_to_string(&user_agents_file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Ok(Self {
            downloads: Downloads::new(&library, data_dir),
            http,
            store: SourceStore::open(data_dir.join("sources"))?,
            images: ImageCache::open(cache_dir.join("images"), IMAGE_CACHE_BYTES)?,
            library: Arc::new(library),
            update_lock: tokio::sync::Mutex::new(()),
            tracker_lock: tokio::sync::Mutex::new(()),
            tracker_kick: tokio::sync::Notify::new(),
            loaded: Mutex::default(),
            user_agents: Mutex::new(user_agents),
            user_agents_file,
            image_locks: Mutex::default(),
            host_limits: Mutex::default(),
        })
    }

    /// The loaded source, loading it from its installed bundle if needed.
    pub async fn source(&self, id: &str) -> AppResult<Arc<AnySource>> {
        let cell = self
            .loaded
            .lock()
            .unwrap()
            .entry(id.to_owned())
            .or_default()
            .clone();
        let source = cell
            .get_or_try_init(|| async {
                let bundle = self.store.bundle(id)?;
                let installed = self.store.get(id);
                let api = installed.as_ref().map(|s| s.api).unwrap_or_default();
                let mut config = HostConfig::default();
                if let Some(ua) = self.user_agents.lock().unwrap().get(id) {
                    config.user_agent = ua.clone();
                }
                let http: Arc<dyn HttpClient> = self.http.clone();
                let state: Arc<dyn StateStore> = self.library.clone();
                let started = std::time::Instant::now();
                let source = AnySource::load(
                    api,
                    &bundle,
                    Some(id),
                    installed.as_ref(),
                    LoadOptions {
                        config,
                        http,
                        state,
                    },
                )
                .await?;
                tracing::info!(
                    source = id,
                    api = api.label(),
                    "loaded in {:?}",
                    started.elapsed()
                );
                Ok::<_, AppError>(Arc::new(source))
            })
            .await?;
        Ok(source.clone())
    }

    /// Drops a loaded source (after it was updated or removed). Calls in
    /// flight keep their own reference and finish normally.
    pub fn unload(&self, id: &str) {
        self.loaded.lock().unwrap().remove(id);
    }

    pub fn set_user_agent(&self, id: &str, user_agent: &str) {
        let mut uas = self.user_agents.lock().unwrap();
        uas.insert(id.to_owned(), user_agent.to_owned());
        if let Err(e) = serde_json::to_string_pretty(&*uas)
            .map_err(std::io::Error::other)
            .and_then(|json| std::fs::write(&self.user_agents_file, json))
        {
            tracing::warn!("failed to save user agents: {e}");
        }
        drop(uas);
        let cell = self.loaded.lock().unwrap().get(id).cloned();
        if let Some(source) = cell.as_ref().and_then(|c| c.get()) {
            source.host().set_user_agent(user_agent);
        }
    }

    /// Serialises concurrent downloads of the same image.
    pub fn image_lock(&self, key: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut locks = self.image_locks.lock().unwrap();
        // Forget locks nobody holds, so the map doesn't grow forever.
        if locks.len() > 256 {
            locks.retain(|_, l| Arc::strong_count(l) > 1);
        }
        locks.entry(key.to_owned()).or_default().clone()
    }

    pub fn host_limit(&self, host: &str) -> Arc<Semaphore> {
        self.host_limits
            .lock()
            .unwrap()
            .entry(host.to_owned())
            .or_insert_with(|| Arc::new(Semaphore::new(IMAGES_PER_HOST)))
            .clone()
    }

    pub fn save_cookies(&self) {
        if let Err(e) = self.http.save_cookies() {
            tracing::warn!("failed to save cookies: {e}");
        }
    }
}
