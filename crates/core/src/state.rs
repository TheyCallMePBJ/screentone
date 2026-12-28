//! Persistent key/value state for extensions (Paperback's state manager).
//!
//! Values are JSON text. `keychain` values are secrets (OAuth tokens): the
//! app stores those in the OS keyring; the CLI keeps them in its state file.

use std::{
    collections::BTreeMap,
    fmt,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    State,
    Keychain,
}

pub trait StateStore: Send + Sync + fmt::Debug {
    fn get(&self, source_id: &str, scope: Scope, key: &str) -> Option<String>;
    fn set(&self, source_id: &str, scope: Scope, key: &str, value_json: String);
    fn delete(&self, source_id: &str, scope: Scope, key: &str);
    /// Deletes every value of `source_id` in `scope`.
    fn clear(&self, source_id: &str, scope: Scope);
}

type Map = BTreeMap<String, BTreeMap<Scope, BTreeMap<String, String>>>;

/// In-memory store, optionally backed by a JSON file that's rewritten on
/// every change.
#[derive(Debug, Default)]
pub struct MemoryStore {
    map: Mutex<Map>,
    file: Option<PathBuf>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads `path` if it exists and saves back to it on every write.
    pub fn with_file(path: impl Into<PathBuf>) -> std::io::Result<Self> {
        let path = path.into();
        let map = if path.exists() {
            serde_json::from_str(&std::fs::read_to_string(&path)?)
                .map_err(|e| std::io::Error::other(format!("{}: {e}", path.display())))?
        } else {
            Map::default()
        };
        Ok(Self {
            map: Mutex::new(map),
            file: Some(path),
        })
    }

    /// Every stored value: (source id, scope, key, JSON value).
    pub fn entries(&self) -> Vec<(String, Scope, String, String)> {
        let map = self.map.lock().unwrap();
        let mut out = Vec::new();
        for (source, scopes) in map.iter() {
            for (scope, values) in scopes {
                for (key, value) in values {
                    out.push((source.clone(), *scope, key.clone(), value.clone()));
                }
            }
        }
        out
    }

    fn persist(&self, map: &Map) {
        let Some(path) = &self.file else { return };
        if let Err(e) = write_atomic(path, &serde_json::to_string_pretty(map).unwrap_or_default()) {
            tracing::warn!(path = %path.display(), "failed to save extension state: {e}");
        }
    }
}

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

impl StateStore for MemoryStore {
    fn get(&self, source_id: &str, scope: Scope, key: &str) -> Option<String> {
        self.map
            .lock()
            .unwrap()
            .get(source_id)?
            .get(&scope)?
            .get(key)
            .cloned()
    }

    fn set(&self, source_id: &str, scope: Scope, key: &str, value_json: String) {
        let mut map = self.map.lock().unwrap();
        map.entry(source_id.to_owned())
            .or_default()
            .entry(scope)
            .or_default()
            .insert(key.to_owned(), value_json);
        self.persist(&map);
    }

    fn delete(&self, source_id: &str, scope: Scope, key: &str) {
        let mut map = self.map.lock().unwrap();
        if let Some(scoped) = map.get_mut(source_id).and_then(|s| s.get_mut(&scope)) {
            scoped.remove(key);
        }
        self.persist(&map);
    }

    fn clear(&self, source_id: &str, scope: Scope) {
        let mut map = self.map.lock().unwrap();
        if let Some(scopes) = map.get_mut(source_id) {
            scopes.remove(&scope);
        }
        self.persist(&map);
    }
}
