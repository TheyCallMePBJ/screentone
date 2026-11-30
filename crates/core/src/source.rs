//! Version-neutral source API. Everything outside `compat/` talks to these
//! types, never to Paperback's shapes directly.

use std::{collections::BTreeMap, future::Future};

use serde::{Deserialize, Serialize};

use crate::{
    Result,
    net::{HttpRequest, HttpResponse},
};

/// Content rating declared by the extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ContentRating {
    Everyone,
    Mature,
    Adult,
}

/// A small coloured label shown next to a source ("18+", "Buggy", …).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Badge {
    pub text: String,
    /// One of `default`, `success`, `info`, `warning`, `danger`.
    #[serde(rename = "type")]
    pub kind: String,
}

/// What an extension can do. Derived from the methods it actually defines;
/// Paperback's `intents` bitmask isn't reliable on its own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub chapters: bool,
    pub home_sections: bool,
    pub search_tags: bool,
    pub search_fields: bool,
    pub tag_exclusion: bool,
    pub cloudflare_bypass: bool,
    pub source_menu: bool,
    pub tracking: bool,
    pub share_url: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceMeta {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub icon: String,
    pub website_base_url: String,
    pub author_website: Option<String>,
    pub language: Option<String>,
    pub content_rating: ContentRating,
    pub badges: Vec<Badge>,
    /// Raw Paperback intents bitmask, kept for display/debugging.
    pub intents: u32,
    pub capabilities: Capabilities,
}

/// Opaque pagination state owned by the extension. Must be passed back
/// exactly as received.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Cursor(pub serde_json::Value);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    /// `None` means the extension reported no further pages. Some extensions
    /// never report the end, so callers should also stop on an empty page.
    pub next: Option<Cursor>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MangaTile {
    pub id: String,
    pub title: String,
    pub image: String,
    pub subtitle: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagSection {
    pub id: String,
    pub label: String,
    pub tags: Vec<Tag>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Manga {
    pub id: String,
    pub titles: Vec<String>,
    pub image: String,
    pub author: Option<String>,
    pub artist: Option<String>,
    pub description: String,
    pub status: String,
    pub adult: bool,
    pub rating: Option<f64>,
    pub banner: Option<String>,
    pub covers: Vec<String>,
    pub tags: Vec<TagSection>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chapter {
    pub id: String,
    pub name: String,
    /// Fractional numbers are common (`200.5`).
    pub number: f64,
    pub volume: Option<f64>,
    pub group: Option<String>,
    /// Paperback sources use flag emoji here, not ISO codes.
    pub language: Option<String>,
    /// RFC 3339 timestamp, if the source provided a valid one.
    pub published: Option<String>,
    /// Source-provided ordering hint; higher sorts first in Paperback.
    pub sorting_index: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HomeSection {
    pub id: String,
    pub title: String,
    /// `singleRowNormal`, `singleRowLarge`, `doubleRow` or `featured`.
    pub layout: String,
    pub items: Vec<MangaTile>,
    pub has_more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchField {
    pub id: String,
    pub name: String,
    pub placeholder: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchQuery {
    pub title: Option<String>,
    pub included_tags: Vec<Tag>,
    pub excluded_tags: Vec<Tag>,
    /// `AND` / `OR`, when the source supports search operators.
    pub include_operator: Option<String>,
    pub exclude_operator: Option<String>,
    /// Values for the source's search fields, keyed by `SearchField::id`.
    pub parameters: BTreeMap<String, serde_json::Value>,
}

impl SearchQuery {
    pub fn title(title: impl Into<String>) -> Self {
        Self {
            title: Some(title.into()),
            ..Self::default()
        }
    }
}

/// A content source (anything that provides manga and chapters).
///
/// Methods that a source doesn't implement return [`crate::Error::Unsupported`];
/// check [`SourceMeta::capabilities`] first.
pub trait Source: Send + Sync {
    fn meta(&self) -> &SourceMeta;

    fn search(
        &self,
        query: &SearchQuery,
        cursor: Option<&Cursor>,
    ) -> impl Future<Output = Result<Page<MangaTile>>> + Send;
    fn manga_details(&self, manga_id: &str) -> impl Future<Output = Result<Manga>> + Send;
    fn chapters(&self, manga_id: &str) -> impl Future<Output = Result<Vec<Chapter>>> + Send;
    /// Page image URLs, in reading order.
    fn pages(
        &self,
        manga_id: &str,
        chapter_id: &str,
    ) -> impl Future<Output = Result<Vec<String>>> + Send;

    /// Streams home sections to `on_section` as the extension produces them.
    fn home_sections<F>(&self, on_section: F) -> impl Future<Output = Result<()>> + Send
    where
        F: FnMut(HomeSection) + Send;
    fn view_more(
        &self,
        section_id: &str,
        cursor: Option<&Cursor>,
    ) -> impl Future<Output = Result<Page<MangaTile>>> + Send;

    fn search_tags(&self) -> impl Future<Output = Result<Vec<TagSection>>> + Send;
    fn search_fields(&self) -> impl Future<Output = Result<Vec<SearchField>>> + Send;
    fn share_url(&self, manga_id: &str) -> impl Future<Output = Result<Option<String>>> + Send;

    /// Fetches an image (a page or a cover) the way the source would, with
    /// the headers its request interceptor adds. Any HTTP status is returned;
    /// a Cloudflare challenge is [`crate::Error::Cloudflare`].
    fn fetch_image(&self, url: &str) -> impl Future<Output = Result<HttpResponse>> + Send;

    /// The request to open in a webview so the user can pass a Cloudflare
    /// challenge. `None` if the source doesn't provide one.
    fn cloudflare_bypass_request(&self)
    -> impl Future<Output = Result<Option<HttpRequest>>> + Send;
}
