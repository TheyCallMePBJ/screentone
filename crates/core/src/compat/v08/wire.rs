//! Paperback 0.8 data shapes as they come out of `JSON.stringify`, and their
//! conversion to the neutral models. Deserialisation is lenient: extensions
//! routinely put numbers where strings belong, leave fields `null`, or produce
//! `NaN` (which becomes `null`).

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::{
    net::HttpRequest,
    source::{self, Badge, Capabilities, ContentRating, Cursor, Page},
};

// SourceIntents
const MANGA_TRACKING: u32 = 2;

fn lenient_string<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => s,
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    })
}

fn lenient_opt_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let s = lenient_string(d)?;
    Ok((!s.is_empty()).then_some(s))
}

fn lenient_f64<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    })
}

fn lenient_bool<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Bool(b) => b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => s == "true",
        _ => false,
    })
}

fn lenient_vec<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    Ok(match Value::deserialize(d)? {
        Value::Array(items) => items
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect(),
        _ => Vec::new(),
    })
}

// ---- load ------------------------------------------------------------------

#[derive(Deserialize)]
pub struct Loaded {
    id: String,
    info: SourceInfo,
    methods: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceInfo {
    #[serde(default, deserialize_with = "lenient_string")]
    version: String,
    #[serde(default, deserialize_with = "lenient_string")]
    name: String,
    #[serde(default, deserialize_with = "lenient_string")]
    icon: String,
    #[serde(default, deserialize_with = "lenient_string")]
    author: String,
    #[serde(default, deserialize_with = "lenient_string")]
    description: String,
    #[serde(default)]
    content_rating: Option<String>,
    #[serde(
        default,
        rename = "websiteBaseURL",
        deserialize_with = "lenient_string"
    )]
    website_base_url: String,
    #[serde(default, deserialize_with = "lenient_opt_string")]
    author_website: Option<String>,
    #[serde(default, deserialize_with = "lenient_opt_string")]
    language: Option<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    source_tags: Vec<Badge>,
    #[serde(default, deserialize_with = "lenient_f64")]
    intents: Option<f64>,
}

impl Loaded {
    pub fn into_meta(self) -> source::SourceMeta {
        let has = |m: &str| self.methods.iter().any(|x| x == m);
        let intents = self.info.intents.unwrap_or(0.0) as u32;
        let capabilities = Capabilities {
            chapters: has("getChapters") && has("getChapterDetails"),
            home_sections: has("getHomePageSections"),
            search_tags: has("getSearchTags") || has("getTags"),
            search_fields: has("getSearchFields"),
            tag_exclusion: has("supportsTagExclusion"),
            cloudflare_bypass: has("getCloudflareBypassRequestAsync")
                || has("getCloudflareBypassRequest"),
            source_menu: has("getSourceMenu"),
            tracking: intents & MANGA_TRACKING != 0 || has("processChapterReadActionQueue"),
            share_url: has("getMangaShareUrl"),
        };
        let content_rating = match self
            .info
            .content_rating
            .as_deref()
            .map(str::to_ascii_uppercase)
            .as_deref()
        {
            Some("ADULT") => ContentRating::Adult,
            Some("MATURE") => ContentRating::Mature,
            _ => ContentRating::Everyone,
        };
        source::SourceMeta {
            name: if self.info.name.is_empty() {
                self.id.clone()
            } else {
                self.info.name
            },
            id: self.id,
            version: self.info.version,
            author: self.info.author,
            description: self.info.description,
            icon: self.info.icon,
            website_base_url: self.info.website_base_url,
            author_website: self.info.author_website,
            language: self.info.language,
            content_rating,
            badges: self.info.source_tags,
            intents,
            capabilities,
        }
    }
}

// ---- content -----------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartialSourceManga {
    #[serde(default, deserialize_with = "lenient_string")]
    manga_id: String,
    #[serde(default, deserialize_with = "lenient_string")]
    title: String,
    #[serde(default, deserialize_with = "lenient_string")]
    image: String,
    #[serde(default, deserialize_with = "lenient_opt_string")]
    subtitle: Option<String>,
}

impl From<PartialSourceManga> for source::MangaTile {
    fn from(m: PartialSourceManga) -> Self {
        Self {
            id: m.manga_id,
            title: m.title,
            image: m.image,
            subtitle: m.subtitle,
        }
    }
}

#[derive(Deserialize)]
pub struct PagedResults {
    #[serde(default, deserialize_with = "lenient_vec")]
    results: Vec<PartialSourceManga>,
    #[serde(default)]
    metadata: Option<Value>,
}

impl From<PagedResults> for Page<source::MangaTile> {
    fn from(p: PagedResults) -> Self {
        Page {
            items: p
                .results
                .into_iter()
                .filter(|m| !m.manga_id.is_empty())
                .map(Into::into)
                .collect(),
            next: p.metadata.filter(|m| !m.is_null()).map(Cursor),
        }
    }
}

#[derive(Deserialize)]
pub struct Tag {
    #[serde(default, deserialize_with = "lenient_string")]
    id: String,
    #[serde(default, deserialize_with = "lenient_string")]
    label: String,
}

#[derive(Deserialize)]
pub struct TagSection {
    #[serde(default, deserialize_with = "lenient_string")]
    id: String,
    #[serde(default, deserialize_with = "lenient_string")]
    label: String,
    #[serde(default, deserialize_with = "lenient_vec")]
    tags: Vec<Tag>,
}

impl From<TagSection> for source::TagSection {
    fn from(s: TagSection) -> Self {
        Self {
            id: s.id,
            label: s.label,
            tags: s
                .tags
                .into_iter()
                .map(|t| source::Tag {
                    id: t.id,
                    label: t.label,
                })
                .collect(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MangaInfo {
    #[serde(default, deserialize_with = "lenient_string")]
    image: String,
    #[serde(default, deserialize_with = "lenient_opt_string")]
    artist: Option<String>,
    #[serde(default, deserialize_with = "lenient_opt_string")]
    author: Option<String>,
    #[serde(default, deserialize_with = "lenient_string")]
    desc: String,
    #[serde(default, deserialize_with = "lenient_string")]
    status: String,
    #[serde(default, deserialize_with = "lenient_bool")]
    hentai: bool,
    #[serde(default, deserialize_with = "lenient_vec")]
    titles: Vec<String>,
    #[serde(default, deserialize_with = "lenient_opt_string")]
    banner: Option<String>,
    #[serde(default, deserialize_with = "lenient_f64")]
    rating: Option<f64>,
    #[serde(default, deserialize_with = "lenient_vec")]
    tags: Vec<TagSection>,
    #[serde(default, deserialize_with = "lenient_vec")]
    covers: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceManga {
    #[serde(default, deserialize_with = "lenient_string")]
    id: String,
    manga_info: MangaInfo,
}

impl SourceManga {
    pub fn into_manga(self, requested_id: &str) -> source::Manga {
        let info = self.manga_info;
        source::Manga {
            id: if self.id.is_empty() {
                requested_id.to_owned()
            } else {
                self.id
            },
            titles: info
                .titles
                .into_iter()
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
                .collect(),
            image: info.image,
            author: info.author,
            artist: info.artist,
            description: info.desc,
            status: info.status,
            adult: info.hentai,
            rating: info.rating,
            banner: info.banner,
            covers: info.covers,
            tags: info.tags.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    #[serde(default, deserialize_with = "lenient_string")]
    id: String,
    #[serde(default, deserialize_with = "lenient_string")]
    name: String,
    #[serde(default, deserialize_with = "lenient_f64")]
    chap_num: Option<f64>,
    #[serde(default, deserialize_with = "lenient_f64")]
    volume: Option<f64>,
    #[serde(default, deserialize_with = "lenient_opt_string")]
    group: Option<String>,
    #[serde(default, deserialize_with = "lenient_opt_string")]
    lang_code: Option<String>,
    /// `Date.prototype.toJSON()`: ISO string, or `null` for an invalid date.
    #[serde(default, deserialize_with = "lenient_opt_string")]
    time: Option<String>,
    #[serde(default, deserialize_with = "lenient_f64")]
    sorting_index: Option<f64>,
}

impl From<Chapter> for source::Chapter {
    fn from(c: Chapter) -> Self {
        Self {
            id: c.id,
            name: c.name,
            number: c.chap_num.unwrap_or(0.0),
            volume: c.volume.filter(|v| *v != 0.0),
            group: c.group,
            language: c.lang_code,
            published: c.time,
            sorting_index: c.sorting_index,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MangaProgress {
    #[serde(default, deserialize_with = "lenient_f64")]
    last_read_chapter_number: Option<f64>,
    #[serde(default, deserialize_with = "lenient_f64")]
    last_read_volume_number: Option<f64>,
    #[serde(default, deserialize_with = "lenient_opt_string")]
    tracked_list_name: Option<String>,
    #[serde(default, deserialize_with = "lenient_opt_string")]
    last_read_time: Option<String>,
    #[serde(default, deserialize_with = "lenient_f64")]
    user_rating: Option<f64>,
}

impl From<MangaProgress> for source::TrackedProgress {
    fn from(p: MangaProgress) -> Self {
        Self {
            last_read_chapter: p.last_read_chapter_number.unwrap_or(0.0),
            last_read_volume: p.last_read_volume_number.filter(|v| *v != 0.0),
            list: p.tracked_list_name.filter(|s| !s.is_empty()),
            last_read_at: p.last_read_time,
            rating: p.user_rating,
        }
    }
}

#[derive(Deserialize)]
pub struct ChapterDetails {
    #[serde(default, deserialize_with = "lenient_vec")]
    pub pages: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeSection {
    #[serde(default, deserialize_with = "lenient_string")]
    id: String,
    #[serde(default, deserialize_with = "lenient_string")]
    title: String,
    #[serde(default, rename = "type", deserialize_with = "lenient_opt_string")]
    kind: Option<String>,
    #[serde(default, deserialize_with = "lenient_vec")]
    items: Vec<PartialSourceManga>,
    #[serde(default, deserialize_with = "lenient_bool")]
    contains_more_items: bool,
}

impl From<HomeSection> for source::HomeSection {
    fn from(s: HomeSection) -> Self {
        Self {
            id: s.id,
            title: s.title,
            layout: s.kind.unwrap_or_else(|| "singleRowNormal".into()),
            items: s
                .items
                .into_iter()
                .filter(|m| !m.manga_id.is_empty())
                .map(Into::into)
                .collect(),
            has_more: s.contains_more_items,
        }
    }
}

#[derive(Deserialize)]
pub struct SearchField {
    #[serde(default, deserialize_with = "lenient_string")]
    id: String,
    #[serde(default, deserialize_with = "lenient_string")]
    name: String,
    #[serde(default, deserialize_with = "lenient_string")]
    placeholder: String,
}

impl From<SearchField> for source::SearchField {
    fn from(f: SearchField) -> Self {
        Self {
            id: f.id,
            name: f.name,
            placeholder: f.placeholder,
        }
    }
}

#[derive(Deserialize)]
pub struct Request {
    #[serde(default, deserialize_with = "lenient_string")]
    url: String,
    #[serde(default, deserialize_with = "lenient_opt_string")]
    method: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, Value>,
    #[serde(default)]
    data: Option<Value>,
    #[serde(default, deserialize_with = "lenient_opt_string")]
    param: Option<String>,
}

impl From<Request> for HttpRequest {
    fn from(r: Request) -> Self {
        let body = match r.data {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.into_bytes()),
            Some(other) => Some(other.to_string().into_bytes()),
        };
        HttpRequest {
            method: r
                .method
                .unwrap_or_else(|| "GET".into())
                .to_ascii_uppercase(),
            url: r.url + r.param.as_deref().unwrap_or(""),
            headers: r
                .headers
                .into_iter()
                .filter_map(|(k, v)| match v {
                    Value::String(s) => Some((k.to_ascii_lowercase(), s)),
                    Value::Null => None,
                    other => Some((k.to_ascii_lowercase(), other.to_string())),
                })
                .collect(),
            body,
        }
    }
}

// ---- outgoing ------------------------------------------------------------------

#[derive(Serialize)]
pub struct WireTag<'a> {
    id: &'a str,
    label: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<&'a str>,
    included_tags: Vec<WireTag<'a>>,
    excluded_tags: Vec<WireTag<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    include_operator: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    exclude_operator: Option<&'a str>,
    parameters: &'a BTreeMap<String, Value>,
}

impl<'a> From<&'a source::SearchQuery> for SearchRequest<'a> {
    fn from(q: &'a source::SearchQuery) -> Self {
        let tags = |t: &'a [source::Tag]| {
            t.iter()
                .map(|t| WireTag {
                    id: &t.id,
                    label: &t.label,
                })
                .collect()
        };
        Self {
            title: q.title.as_deref(),
            included_tags: tags(&q.included_tags),
            excluded_tags: tags(&q.excluded_tags),
            include_operator: q.include_operator.as_deref(),
            exclude_operator: q.exclude_operator.as_deref(),
            parameters: &q.parameters,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_is_lenient() {
        let c: Chapter =
            serde_json::from_str(r#"{"id":12,"chapNum":"3.5","time":null,"volume":0,"name":null}"#)
                .unwrap();
        let c: source::Chapter = c.into();
        assert_eq!(c.id, "12");
        assert_eq!(c.number, 3.5);
        assert_eq!(c.published, None);
        assert_eq!(c.volume, None);
    }

    #[test]
    fn paged_results_end_and_skip_bad_items() {
        let p: PagedResults = serde_json::from_str(
            r#"{"results":[{"mangaId":"a","title":"A","image":""},{"title":"no id"},5]}"#,
        )
        .unwrap();
        let page: Page<source::MangaTile> = p.into();
        assert_eq!(page.items.len(), 1);
        assert!(page.next.is_none());
    }
}
