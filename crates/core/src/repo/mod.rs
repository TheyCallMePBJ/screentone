//! Paperback extension repositories, 0.8 and 0.9.
//!
//! 0.8 layout: `<repo>/versioning.json`, `<repo>/<id>/source.js`,
//! `<repo>/<id>/includes/<icon>`.
//! 0.9 layout: `<repo>/versioning.json`, `<repo>/<id>/index.js`,
//! `<repo>/<id>/static/<icon>`.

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

/// The Paperback extension API a repo or source is built for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ApiVersion {
    #[default]
    #[serde(rename = "0.8")]
    V08,
    #[serde(rename = "0.9")]
    V09,
}

impl ApiVersion {
    pub fn label(self) -> &'static str {
        match self {
            Self::V08 => "0.8",
            Self::V09 => "0.9",
        }
    }
}

/// A repo's `versioning.json`. Both versions are read into the same shape:
/// 0.9's `description`, `developers`, `badges` and `capabilities` become
/// `desc`, `author`, `tags` and `intents` (the capability values are the
/// same bits as 0.8's intents).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", from = "RawIndex")]
pub struct RepoIndex {
    pub api: ApiVersion,
    pub build_time: Option<String>,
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
    #[serde(default)]
    pub language: Option<String>,
    /// Copied from the index, so a source knows its API on its own.
    #[serde(default)]
    pub api: ApiVersion,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawIndex {
    #[serde(default)]
    api: Option<ApiVersion>,
    #[serde(default)]
    build_time: Option<String>,
    #[serde(default)]
    built_with: Option<BuiltWith>,
    sources: Vec<RawSource>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSource {
    id: String,
    name: String,
    #[serde(default)]
    author: Option<String>,
    #[serde(default)]
    desc: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    website: Option<String>,
    #[serde(default)]
    content_rating: Option<String>,
    version: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    tags: Vec<Badge>,
    #[serde(default)]
    badges: Vec<RawBadge>,
    #[serde(default, rename = "websiteBaseURL")]
    website_base_url: Option<String>,
    #[serde(default)]
    intents: Option<u32>,
    /// 0.9: a list of capability values, or (in early builds) their sum.
    #[serde(default)]
    capabilities: Option<serde_json::Value>,
    #[serde(default)]
    developers: Vec<RawDeveloper>,
    #[serde(default)]
    language: Option<String>,
}

#[derive(Deserialize)]
struct RawBadge {
    #[serde(default)]
    label: String,
}

#[derive(Deserialize)]
struct RawDeveloper {
    #[serde(default)]
    name: String,
}

/// The sum of 0.9 capability values; a bare number is already one.
fn capability_bits(value: &serde_json::Value) -> u32 {
    match value {
        serde_json::Value::Number(n) => n.as_u64().unwrap_or(0) as u32,
        serde_json::Value::Array(items) => items
            .iter()
            .filter_map(serde_json::Value::as_u64)
            .fold(0, |bits, v| bits | v as u32),
        _ => 0,
    }
}

impl From<RawIndex> for RepoIndex {
    fn from(raw: RawIndex) -> Self {
        // 0.9 indexes are built with `@paperback/types` 1.x and list
        // capabilities; 0.8 ones with 0.8.x and list intents.
        let types_major = raw
            .built_with
            .as_ref()
            .and_then(|b| b.types.as_deref())
            .and_then(|t| t.split('.').next())
            .and_then(|m| m.parse::<u32>().ok());
        let api = raw.api.unwrap_or(
            if types_major.is_some_and(|m| m >= 1)
                || raw.sources.iter().any(|s| s.capabilities.is_some())
            {
                ApiVersion::V09
            } else {
                ApiVersion::V08
            },
        );
        let sources = raw
            .sources
            .into_iter()
            .map(|s| {
                let developers = s
                    .developers
                    .iter()
                    .map(|d| d.name.trim())
                    .filter(|n| !n.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                let mut tags = s.tags;
                tags.extend(
                    s.badges
                        .into_iter()
                        .filter(|b| !b.label.is_empty())
                        .map(|b| Badge {
                            text: b.label,
                            kind: "default".into(),
                        }),
                );
                RepoSource {
                    id: s.id,
                    name: s.name,
                    author: s.author.filter(|a| !a.is_empty()).unwrap_or(developers),
                    desc: s.desc.or(s.description).unwrap_or_default(),
                    website: s.website,
                    content_rating: s.content_rating,
                    version: s.version,
                    icon: s.icon,
                    tags,
                    website_base_url: s.website_base_url,
                    intents: s.intents.or(s.capabilities.as_ref().map(capability_bits)),
                    language: s.language,
                    api,
                }
            })
            .collect();
        RepoIndex {
            api,
            build_time: raw.build_time,
            built_with: raw.built_with,
            sources,
        }
    }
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

    pub fn bundle_url(&self, source_id: &str, api: ApiVersion) -> String {
        let file = match api {
            ApiVersion::V08 => "source.js",
            ApiVersion::V09 => "index.js",
        };
        format!("{}/{}/{file}", self.0, encode_segment(source_id))
    }

    pub fn icon_url(&self, source_id: &str, icon: &str, api: ApiVersion) -> String {
        let dir = match api {
            ApiVersion::V08 => "includes",
            ApiVersion::V09 => "static",
        };
        format!(
            "{}/{}/{dir}/{}",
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
            "{}: not a Paperback repository index: {e}",
            repo.index_url()
        ))
    })
}

pub async fn fetch_bundle(
    client: &dyn HttpClient,
    repo: &RepoUrl,
    source_id: &str,
    api: ApiVersion,
) -> Result<String> {
    fetch_text(client, &repo.bundle_url(source_id, api)).await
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
            a.bundle_url("Foo Bar", ApiVersion::V08),
            "https://example.github.io/repo/0.8/Foo%20Bar/source.js"
        );
        assert_eq!(
            a.icon_url("Foo", "icon.png", ApiVersion::V09),
            "https://example.github.io/repo/0.8/Foo/static/icon.png"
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
        assert_eq!(index.api, ApiVersion::V08);
    }

    #[test]
    fn reads_09_indexes_into_the_same_shape() {
        let json = r##"{"buildTime":"2026-12-28T04:19:04.502Z",
            "builtWith":{"toolchain":"1.0.0-alpha.95","types":"1.0.0-alpha.95"},
            "repository":{"name":"r","description":"d"},
            "sources":[{"id":"A","name":"A","description":"Pulls from a.test","version":"1.0.0",
            "icon":"icon.png","language":"en","contentRating":"MATURE","badges":[{"label":"New",
            "textColor":"#fff","backgroundColor":"#000"}],"capabilities":[1,16,4,64],
            "developers":[{"name":"One","github":"x"},{"name":"Two"}]},
            {"id":"B","name":"B","version":"1.0.1","capabilities":117,"developers":[]}]}"##;
        let index: RepoIndex = serde_json::from_str(json).unwrap();
        assert_eq!(index.api, ApiVersion::V09);
        let a = &index.sources[0];
        assert_eq!(
            (a.desc.as_str(), a.author.as_str(), a.intents),
            ("Pulls from a.test", "One, Two", Some(85))
        );
        assert_eq!(a.tags[0].text, "New");
        assert_eq!(a.api, ApiVersion::V09);
        assert_eq!(index.sources[1].intents, Some(117));
    }
}
