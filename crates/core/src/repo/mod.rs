//! Paperback 0.8 extension repositories.
//!
//! Layout: `<repo>/versioning.json`, `<repo>/<id>/source.js`,
//! `<repo>/<id>/includes/<icon>`.

mod store;

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{
    Error, Result,
    net::{HttpClient, HttpRequest},
    source::Badge,
};

pub use store::{InstalledSource, SourceStore};

const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoIndex {
    #[serde(default)]
    pub build_time: Option<String>,
    #[serde(default)]
    pub built_with: Option<BuiltWith>,
    pub sources: Vec<RepoSource>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuiltWith {
    pub toolchain: Option<String>,
    pub types: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoSource {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub desc: String,
    #[serde(default)]
    pub website: Option<String>,
    #[serde(default)]
    pub content_rating: Option<String>,
    pub version: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub tags: Vec<Badge>,
    #[serde(default, rename = "websiteBaseURL")]
    pub website_base_url: Option<String>,
    #[serde(default)]
    pub intents: Option<u32>,
}

/// A repo base URL, normalised (no trailing slash, no `versioning.json`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoUrl(String);

impl RepoUrl {
    pub fn parse(input: &str) -> Result<Self> {
        let trimmed = input.trim().trim_end_matches('/');
        let trimmed = trimmed.strip_suffix("/versioning.json").unwrap_or(trimmed);
        let url = url::Url::parse(trimmed)
            .map_err(|e| Error::Load(format!("invalid repo URL {input:?}: {e}")))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(Error::Load(format!("repo URL must be http(s): {input:?}")));
        }
        Ok(Self(trimmed.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn index_url(&self) -> String {
        format!("{}/versioning.json", self.0)
    }

    pub fn bundle_url(&self, source_id: &str) -> String {
        format!("{}/{}/source.js", self.0, encode_segment(source_id))
    }

    pub fn icon_url(&self, source_id: &str, icon: &str) -> String {
        format!(
            "{}/{}/includes/{}",
            self.0,
            encode_segment(source_id),
            encode_segment(icon)
        )
    }
}

fn encode_segment(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

pub async fn fetch_index(client: &dyn HttpClient, repo: &RepoUrl) -> Result<RepoIndex> {
    let text = fetch_text(client, &repo.index_url()).await?;
    serde_json::from_str(&text).map_err(|e| {
        Error::Load(format!(
            "{}: not a Paperback 0.8 index: {e}",
            repo.index_url()
        ))
    })
}

pub async fn fetch_bundle(
    client: &dyn HttpClient,
    repo: &RepoUrl,
    source_id: &str,
) -> Result<String> {
    fetch_text(client, &repo.bundle_url(source_id)).await
}

async fn fetch_text(client: &dyn HttpClient, url: &str) -> Result<String> {
    let response = client.execute(HttpRequest::get(url), TIMEOUT).await?;
    if response.status != 200 {
        return Err(Error::Load(format!("{url}: HTTP {}", response.status)));
    }
    String::from_utf8(response.body).map_err(|_| Error::Load(format!("{url}: not UTF-8")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_repo_urls() {
        let a = RepoUrl::parse("https://example.github.io/repo/0.8/").unwrap();
        let b = RepoUrl::parse("https://example.github.io/repo/0.8/versioning.json").unwrap();
        assert_eq!(a, b);
        assert_eq!(
            a.bundle_url("Foo Bar"),
            "https://example.github.io/repo/0.8/Foo%20Bar/source.js"
        );
        assert!(RepoUrl::parse("file:///etc").is_err());
    }

    #[test]
    fn parses_index_with_optional_fields() {
        let json = r#"{"buildTime":"2026-11-19T15:11:24.788Z","builtWith":{"toolchain":"0.8.7","types":"0.8.7"},
            "sources":[{"id":"A","name":"A","author":"x","desc":"d","version":"1.0.0","icon":"icon.png",
            "websiteBaseURL":"https://a","contentRating":"MATURE","intents":21},
            {"id":"B","name":"B","version":"2.0.0","tags":[{"text":"18+","type":"warning"}]}]}"#;
        let index: RepoIndex = serde_json::from_str(json).unwrap();
        assert_eq!(index.sources.len(), 2);
        assert_eq!(index.sources[0].intents, Some(21));
        assert_eq!(index.sources[1].tags[0].kind, "warning");
    }
}
