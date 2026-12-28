//! Version-neutral source API. Everything outside `compat/` talks to these
//! types, never to Paperback's shapes directly.

use std::{collections::BTreeMap, future::Future};

use serde::{Deserialize, Serialize};

use crate::{
    Result,
    form::{Form, FormAction},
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

/// A tracker's view of a title (MyAnimeList, Anilist, …).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrackedProgress {
    pub last_read_chapter: f64,
    pub last_read_volume: Option<f64>,
    /// The user's list ("Reading", "Completed", …).
    pub list: Option<String>,
    /// RFC 3339 timestamp.
    pub last_read_at: Option<String>,
    pub rating: Option<f64>,
}

/// "This chapter was read", queued for a tracker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadAction {
    /// The host's id for the action.
    pub id: i64,
    pub tracker_manga_id: String,
    pub source_id: String,
    pub source_manga_id: String,
    pub source_chapter_id: String,
    pub chapter_number: f64,
    pub volume_number: Option<f64>,
    /// Milliseconds since the Unix epoch.
    pub read_at: i64,
}

/// What a tracker did with queued [`ReadAction`]s, by id. Actions in
/// neither list were left alone and stay queued.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadActionOutcome {
    /// Done (synced, or not needed): drop them.
    pub discarded: Vec<i64>,
    /// Failed: try again later.
    pub retried: Vec<i64>,
}

/// A cookie the Cloudflare check left in the webview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: Option<String>,
    /// Milliseconds since the Unix epoch; `None` for a session cookie.
    pub expires: Option<i64>,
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

    /// Tells the source that the check for `request` passed, with the
    /// cookies the webview ended up with. 0.9 sources keep those cookies
    /// themselves; for others the host's cookie jar is enough.
    fn cloudflare_completed(
        &self,
        request: &HttpRequest,
        cookies: &[WebCookie],
    ) -> impl Future<Output = Result<()>> + Send {
        let _ = (request, cookies);
        async { Ok(()) }
    }

    /// The source's settings and account menu.
    fn source_menu(&self) -> impl Future<Output = Result<Form>> + Send;
    /// Acts on a form from [`Source::source_menu`] or
    /// [`Source::progress_form`]. Returns the form rendered again (or the
    /// opened form, for [`FormAction::Open`]); `None` after a submit or close.
    fn form_action(
        &self,
        handle: u64,
        action: &FormAction,
    ) -> impl Future<Output = Result<Option<Form>>> + Send;

    /// Trackers: the user's progress on one of the tracker's titles. `None`
    /// if it isn't on their lists.
    fn tracked_progress(
        &self,
        manga_id: &str,
    ) -> impl Future<Output = Result<Option<TrackedProgress>>> + Send;
    /// Trackers: a form for editing the user's progress on a title.
    fn progress_form(&self, manga_id: &str) -> impl Future<Output = Result<Form>> + Send;
    /// Trackers: syncs queued read actions.
    fn process_read_actions(
        &self,
        actions: &[ReadAction],
    ) -> impl Future<Output = Result<ReadActionOutcome>> + Send;
}

/// Sorts chapters into reading order (first to latest).
///
/// Paperback sorts by `sorting_index` when every chapter has one; otherwise
/// by volume (only when every chapter has one, since many sources omit them)
/// and number. Ties keep the source's order reversed, since sources list
/// newest first. The sort key is a plain tuple, so the order is total.
pub fn reading_order(chapters: Vec<Chapter>) -> Vec<Chapter> {
    let all = |f: fn(&Chapter) -> bool| !chapters.is_empty() && chapters.iter().all(f);
    let by_index = all(|c| c.sorting_index.is_some_and(f64::is_finite));
    let by_volume = !by_index && all(|c| c.volume.is_some_and(|v| v.is_finite() && v > 0.0));
    let finite = |x: f64| if x.is_finite() { x } else { -1.0 };
    let mut keyed: Vec<((f64, f64, usize), Chapter)> = chapters
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let key = if by_index {
                (0.0, c.sorting_index.unwrap_or(0.0), usize::MAX - i)
            } else {
                let volume = if by_volume {
                    c.volume.unwrap_or(0.0)
                } else {
                    0.0
                };
                (volume, finite(c.number), usize::MAX - i)
            };
            (key, c)
        })
        .collect();
    keyed.sort_by(|(a, _), (b, _)| {
        a.0.total_cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.cmp(&b.2))
    });
    keyed.into_iter().map(|(_, c)| c).collect()
}

/// Splits queued read actions into those a tracker still needs and the ids
/// of those it's already at or past (by the user's progress there). Those
/// aren't sent: syncing them would only post a new activity on the tracker,
/// or move progress back. When progress can't be read, actions are kept
/// (the sync then reports why).
pub async fn split_caught_up<S: Source>(
    tracker: &S,
    actions: Vec<ReadAction>,
) -> (Vec<ReadAction>, Vec<i64>) {
    let mut at: std::collections::HashMap<String, Option<f64>> = Default::default();
    let mut behind = Vec::new();
    let mut caught_up = Vec::new();
    for action in actions {
        let last = match at.get(&action.tracker_manga_id) {
            Some(last) => *last,
            None => {
                let last = tracker
                    .tracked_progress(&action.tracker_manga_id)
                    .await
                    .ok()
                    .flatten()
                    .map(|p| p.last_read_chapter);
                at.insert(action.tracker_manga_id.clone(), last);
                last
            }
        };
        if last.is_some_and(|c| c >= action.chapter_number) {
            caught_up.push(action.id);
        } else {
            behind.push(action);
        }
    }
    (behind, caught_up)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(id: &str, number: f64, volume: Option<f64>, sorting_index: Option<f64>) -> Chapter {
        Chapter {
            id: id.into(),
            name: String::new(),
            number,
            volume,
            group: None,
            language: None,
            published: None,
            sorting_index,
        }
    }

    fn ids(chapters: Vec<Chapter>) -> Vec<String> {
        reading_order(chapters).into_iter().map(|c| c.id).collect()
    }

    #[test]
    fn orders_by_number_then_reverses_ties() {
        // Newest first, as sources list them; two uploads of chapter 2.
        let list = vec![
            ch("3", 3.0, None, None),
            ch("2b", 2.0, None, None),
            ch("2a", 2.0, None, None),
            ch("1.5", 1.5, None, None),
            ch("1", 1.0, None, None),
        ];
        assert_eq!(ids(list), ["1", "1.5", "2a", "2b", "3"]);
    }

    #[test]
    fn volumes_only_when_every_chapter_has_one() {
        let mixed = vec![
            ch("v2c1", 1.0, Some(2.0), None),
            ch("v1c9", 9.0, Some(1.0), None),
            ch("x5", 5.0, None, None),
        ];
        assert_eq!(ids(mixed), ["v2c1", "x5", "v1c9"]);
        let all = vec![
            ch("v2c1", 1.0, Some(2.0), None),
            ch("v1c9", 9.0, Some(1.0), None),
        ];
        assert_eq!(ids(all), ["v1c9", "v2c1"]);
    }

    #[test]
    fn sorting_index_wins_when_everyone_has_one() {
        let list = vec![ch("a", 1.0, None, Some(3.0)), ch("b", 2.0, None, Some(1.0))];
        assert_eq!(ids(list), ["b", "a"]);
    }
}
