//! Installed sources on disk.
//!
//! ```text
//! <dir>/sources.json        { repos: [...], sources: [InstalledSource...] }
//! <dir>/<id>/source.js      the bundle (0.8's source.js or 0.9's index.js)
//! <dir>/<id>/icon           the icon, if the repo had one
//! ```

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};

use super::{ApiVersion, RepoSource, RepoUrl, fetch_bundle};
use crate::{
    Error, Result,
    net::{HttpClient, HttpRequest},
    source::Badge,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstalledSource {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    /// The repo it was installed from (normalised base URL).
    pub repo: String,
    #[serde(default)]
    pub content_rating: Option<String>,
    #[serde(default)]
    pub website_base_url: Option<String>,
    #[serde(default)]
    pub tags: Vec<Badge>,
    #[serde(default)]
    pub intents: Option<u32>,
    #[serde(default)]
    pub has_icon: bool,
    #[serde(default)]
    pub language: Option<String>,
    /// Sources installed before 0.9 support are all 0.8.
    #[serde(default)]
    pub api: ApiVersion,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    #[serde(default)]
    repos: Vec<String>,
    #[serde(default)]
    sources: Vec<InstalledSource>,
}

#[derive(Debug)]
pub struct SourceStore {
    dir: PathBuf,
    index: Mutex<Index>,
}

/// Source ids become directory names, and they come from remote repos.
fn check_id(id: &str) -> Result<()> {
    let ok = !id.is_empty()
        && id.len() <= 100
        && !id.starts_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if ok {
        Ok(())
    } else {
        Err(Error::Load(format!("unsupported source id {id:?}")))
    }
}

impl SourceStore {
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        let path = dir.join("sources.json");
        let index = if path.exists() {
            serde_json::from_str(&fs::read_to_string(&path)?)
                .map_err(|e| Error::Load(format!("{}: {e}", path.display())))?
        } else {
            Index::default()
        };
        Ok(Self {
            dir,
            index: Mutex::new(index),
        })
    }

    fn save(&self, index: &Index) -> Result<()> {
        let path = self.dir.join("sources.json");
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(index)?)?;
        fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn repos(&self) -> Vec<String> {
        self.index.lock().unwrap().repos.clone()
    }

    pub fn add_repo(&self, repo: &RepoUrl) -> Result<()> {
        let mut index = self.index.lock().unwrap();
        if !index.repos.iter().any(|r| r == repo.as_str()) {
            index.repos.push(repo.as_str().to_owned());
            self.save(&index)?;
        }
        Ok(())
    }

    /// Forgets a repo. Sources installed from it stay installed.
    pub fn remove_repo(&self, repo: &RepoUrl) -> Result<()> {
        let mut index = self.index.lock().unwrap();
        index.repos.retain(|r| r != repo.as_str());
        self.save(&index)
    }

    pub fn list(&self) -> Vec<InstalledSource> {
        self.index.lock().unwrap().sources.clone()
    }

    pub fn get(&self, id: &str) -> Option<InstalledSource> {
        self.index
            .lock()
            .unwrap()
            .sources
            .iter()
            .find(|s| s.id == id)
            .cloned()
    }

    fn source_dir(&self, id: &str) -> Result<PathBuf> {
        check_id(id)?;
        Ok(self.dir.join(id))
    }

    pub fn bundle(&self, id: &str) -> Result<String> {
        if self.get(id).is_none() {
            return Err(Error::Load(format!("{id} is not installed")));
        }
        Ok(fs::read_to_string(self.source_dir(id)?.join("source.js"))?)
    }

    pub fn icon_path(&self, id: &str) -> Option<PathBuf> {
        let installed = self.get(id)?;
        let path = self.source_dir(id).ok()?.join("icon");
        (installed.has_icon && path.is_file()).then_some(path)
    }

    /// Downloads and installs (or reinstalls) `source` from `repo`.
    pub async fn install(
        &self,
        client: &dyn HttpClient,
        repo: &RepoUrl,
        source: &RepoSource,
    ) -> Result<InstalledSource> {
        let dir = self.source_dir(&source.id)?;
        let bundle = fetch_bundle(client, repo, &source.id, source.api).await?;
        let looks_right = match source.api {
            ApiVersion::V08 => bundle.contains("Sources"),
            ApiVersion::V09 => bundle.contains("Application"),
        };
        if !looks_right {
            return Err(Error::Load(format!(
                "{} doesn't look like a Paperback {} bundle",
                repo.bundle_url(&source.id, source.api),
                source.api.label()
            )));
        }
        let icon = match &source.icon {
            Some(icon) if !icon.is_empty() => {
                fetch_icon(client, &repo.icon_url(&source.id, icon, source.api)).await
            }
            _ => None,
        };

        fs::create_dir_all(&dir)?;
        write_atomic(&dir.join("source.js"), bundle.as_bytes())?;
        if let Some(bytes) = &icon {
            write_atomic(&dir.join("icon"), bytes)?;
        }

        let installed = InstalledSource {
            id: source.id.clone(),
            name: source.name.clone(),
            version: source.version.clone(),
            author: source.author.clone(),
            description: source.desc.clone(),
            repo: repo.as_str().to_owned(),
            content_rating: source.content_rating.clone(),
            website_base_url: source.website_base_url.clone(),
            tags: source.tags.clone(),
            intents: source.intents,
            has_icon: icon.is_some(),
            language: source.language.clone(),
            api: source.api,
        };
        let mut index = self.index.lock().unwrap();
        index.sources.retain(|s| s.id != installed.id);
        index.sources.push(installed.clone());
        index.sources.sort_by_key(|s| s.name.to_lowercase());
        self.save(&index)?;
        Ok(installed)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let dir = self.source_dir(id)?;
        let mut index = self.index.lock().unwrap();
        index.sources.retain(|s| s.id != id);
        self.save(&index)?;
        drop(index);
        if dir.exists() {
            fs::remove_dir_all(dir)?;
        }
        Ok(())
    }
}

async fn fetch_icon(client: &dyn HttpClient, url: &str) -> Option<Vec<u8>> {
    let response = client
        .execute(HttpRequest::get(url), std::time::Duration::from_secs(20))
        .await
        .ok()?;
    (response.status == 200 && crate::images::sniff(&response.body).is_some())
        .then_some(response.body)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{Fixture, FixtureEntry, ReplayClient};

    fn entry(url: &str, body: Option<&str>, b64: Option<&str>) -> FixtureEntry {
        FixtureEntry {
            method: "GET".into(),
            url: url.into(),
            request_body: None,
            status: 200,
            headers: vec![],
            body: body.map(Into::into),
            body_base64: b64.map(Into::into),
            final_url: None,
        }
    }

    fn repo_source(id: &str) -> RepoSource {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": "Test", "version": "1.0.0", "icon": "icon.png",
            "contentRating": "EVERYONE", "intents": 5
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn installs_and_removes() {
        let dir = tempfile::tempdir().unwrap();
        let client = ReplayClient::new(Fixture {
            entries: vec![
                entry(
                    "https://r.test/0.8/Test/source.js",
                    Some("this.Sources = {}"),
                    None,
                ),
                // A 1x1 PNG's signature is enough for the sniffer.
                entry(
                    "https://r.test/0.8/Test/includes/icon.png",
                    None,
                    Some("iVBORw0KGgoAAAANSUhEUg=="),
                ),
            ],
        });
        let repo = RepoUrl::parse("https://r.test/0.8").unwrap();
        let store = SourceStore::open(dir.path()).unwrap();
        store.add_repo(&repo).unwrap();
        store.add_repo(&repo).unwrap();
        let installed = store
            .install(&client, &repo, &repo_source("Test"))
            .await
            .unwrap();
        assert!(installed.has_icon);
        assert_eq!(store.bundle("Test").unwrap(), "this.Sources = {}");
        assert!(store.icon_path("Test").is_some());

        // Persisted.
        let store = SourceStore::open(dir.path()).unwrap();
        assert_eq!(store.repos(), ["https://r.test/0.8"]);
        assert_eq!(store.list(), [installed]);

        store.remove("Test").unwrap();
        assert!(store.list().is_empty());
        assert!(store.bundle("Test").is_err());
        assert!(!dir.path().join("Test").exists());
    }

    #[tokio::test]
    async fn rejects_path_like_ids() {
        let dir = tempfile::tempdir().unwrap();
        let store = SourceStore::open(dir.path()).unwrap();
        let client = ReplayClient::new(Fixture::default());
        let repo = RepoUrl::parse("https://r.test/0.8").unwrap();
        for id in ["../evil", "a/b", "..", "", "a\\b"] {
            assert!(
                store
                    .install(&client, &repo, &repo_source(id))
                    .await
                    .is_err(),
                "{id:?}"
            );
        }
    }
}
