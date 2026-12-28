//! Paperback API versions. Each module adapts one extension API to the
//! version-neutral types in [`crate::source`]; [`AnySource`] holds either.

pub mod v08;
pub mod v09;

use std::sync::Arc;

use crate::{
    Result,
    form::{Form, FormAction},
    net::{HttpClient, HttpRequest, HttpResponse},
    repo::{ApiVersion, InstalledSource},
    runtime::{HostConfig, JsHost},
    source::{
        Chapter, Cursor, HomeSection, Manga, MangaTile, Page, ReadAction, ReadActionOutcome,
        SearchField, SearchQuery, Source, SourceMeta, TagSection, TrackedProgress, WebCookie,
    },
    state::StateStore,
};

/// What to load and where its I/O goes.
pub struct LoadOptions {
    pub config: HostConfig,
    pub http: Arc<dyn HttpClient>,
    pub state: Arc<dyn StateStore>,
}

/// Guesses a bundle's API from its code: 0.9 bundles call `Application`,
/// 0.8 ones define `Sources` and use `App.create…`.
pub fn detect(bundle: &str) -> ApiVersion {
    if bundle.contains("Application.") && !bundle.contains("createRequestManager") {
        ApiVersion::V09
    } else {
        ApiVersion::V08
    }
}

impl From<&InstalledSource> for v09::ExtensionInfo {
    fn from(s: &InstalledSource) -> Self {
        Self {
            name: s.name.clone(),
            version: s.version.clone(),
            author: s.author.clone(),
            description: s.description.clone(),
            icon: String::new(),
            language: s.language.clone(),
            content_rating: s.content_rating.clone(),
            badges: s.tags.clone(),
            capabilities: s.intents.unwrap_or(0),
        }
    }
}

/// A loaded source of either API version.
pub enum AnySource {
    V08(v08::V08Source),
    V09(v09::V09Source),
}

impl AnySource {
    /// Loads a bundle of the given API. `info` is what the repo said about
    /// the source; 0.9 bundles don't carry their own name and version.
    pub async fn load(
        api: ApiVersion,
        bundle: &str,
        source_id: Option<&str>,
        info: Option<&InstalledSource>,
        options: LoadOptions,
    ) -> Result<Self> {
        Ok(match api {
            ApiVersion::V08 => Self::V08(v08::V08Source::load(bundle, source_id, options).await?),
            ApiVersion::V09 => Self::V09(
                v09::V09Source::load(
                    bundle,
                    source_id,
                    info.map(Into::into).unwrap_or_default(),
                    options,
                )
                .await?,
            ),
        })
    }

    pub fn api(&self) -> ApiVersion {
        match self {
            Self::V08(_) => ApiVersion::V08,
            Self::V09(_) => ApiVersion::V09,
        }
    }

    pub fn host(&self) -> &JsHost {
        match self {
            Self::V08(s) => s.host(),
            Self::V09(s) => s.host(),
        }
    }

    /// Calls any method of the extension with JSON arguments. For debugging.
    pub async fn call_json(
        &self,
        method: &str,
        args: &[serde_json::Value],
    ) -> Result<serde_json::Value> {
        match self {
            Self::V08(s) => s.call_json(method, args).await,
            Self::V09(s) => s.call_json(method, args).await,
        }
    }
}

macro_rules! delegate {
    ($self:ident, $s:ident => $call:expr) => {
        match $self {
            AnySource::V08($s) => $call.await,
            AnySource::V09($s) => $call.await,
        }
    };
}

impl Source for AnySource {
    fn meta(&self) -> &SourceMeta {
        match self {
            Self::V08(s) => s.meta(),
            Self::V09(s) => s.meta(),
        }
    }

    async fn search(
        &self,
        query: &SearchQuery,
        cursor: Option<&Cursor>,
    ) -> Result<Page<MangaTile>> {
        delegate!(self, s => s.search(query, cursor))
    }

    async fn manga_details(&self, manga_id: &str) -> Result<Manga> {
        delegate!(self, s => s.manga_details(manga_id))
    }

    async fn chapters(&self, manga_id: &str) -> Result<Vec<Chapter>> {
        delegate!(self, s => s.chapters(manga_id))
    }

    async fn pages(&self, manga_id: &str, chapter_id: &str) -> Result<Vec<String>> {
        delegate!(self, s => s.pages(manga_id, chapter_id))
    }

    async fn home_sections<F>(&self, on_section: F) -> Result<()>
    where
        F: FnMut(HomeSection) + Send,
    {
        delegate!(self, s => s.home_sections(on_section))
    }

    async fn view_more(
        &self,
        section_id: &str,
        cursor: Option<&Cursor>,
    ) -> Result<Page<MangaTile>> {
        delegate!(self, s => s.view_more(section_id, cursor))
    }

    async fn search_tags(&self) -> Result<Vec<TagSection>> {
        delegate!(self, s => s.search_tags())
    }

    async fn search_fields(&self) -> Result<Vec<SearchField>> {
        delegate!(self, s => s.search_fields())
    }

    async fn share_url(&self, manga_id: &str) -> Result<Option<String>> {
        delegate!(self, s => s.share_url(manga_id))
    }

    async fn fetch_image(&self, url: &str) -> Result<HttpResponse> {
        delegate!(self, s => s.fetch_image(url))
    }

    async fn cloudflare_bypass_request(&self) -> Result<Option<HttpRequest>> {
        delegate!(self, s => s.cloudflare_bypass_request())
    }

    async fn cloudflare_completed(
        &self,
        request: &HttpRequest,
        cookies: &[WebCookie],
    ) -> Result<()> {
        delegate!(self, s => s.cloudflare_completed(request, cookies))
    }

    async fn source_menu(&self) -> Result<Form> {
        delegate!(self, s => s.source_menu())
    }

    async fn form_action(&self, handle: u64, action: &FormAction) -> Result<Option<Form>> {
        delegate!(self, s => s.form_action(handle, action))
    }

    async fn tracked_progress(&self, manga_id: &str) -> Result<Option<TrackedProgress>> {
        delegate!(self, s => s.tracked_progress(manga_id))
    }

    async fn progress_form(&self, manga_id: &str) -> Result<Form> {
        delegate!(self, s => s.progress_form(manga_id))
    }

    async fn process_read_actions(&self, actions: &[ReadAction]) -> Result<ReadActionOutcome> {
        delegate!(self, s => s.process_read_actions(actions))
    }
}
