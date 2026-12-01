//! Paperback 0.8 (`@paperback/types` 0.8.x) compatibility layer.

mod wire;

use std::sync::Arc;

use serde::de::DeserializeOwned;

use crate::{
    Error, Result,
    form::{Form, FormAction},
    net::{HttpClient, HttpRequest, HttpResponse},
    runtime::{HostConfig, JsHost},
    source::{
        Capabilities, Chapter, Cursor, HomeSection, Manga, MangaTile, Page, ReadAction,
        ReadActionOutcome, SearchField, SearchQuery, Source, SourceMeta, TagSection,
        TrackedProgress,
    },
    state::StateStore,
};

const SHIM_JS: &str = include_str!("shim.js");
const DISPATCH: &str = "__st_v08";

/// A loaded Paperback 0.8 content source.
pub struct V08Source {
    host: JsHost,
    meta: SourceMeta,
}

/// What to load and where its I/O goes.
pub struct LoadOptions {
    pub config: HostConfig,
    pub http: Arc<dyn HttpClient>,
    pub state: Arc<dyn StateStore>,
}

impl V08Source {
    /// Loads a bundle (`source.js`). `source_id` is the repo's id for it (the
    /// export name); pass `None` to use the first source class the bundle
    /// exports.
    pub async fn load(bundle: &str, source_id: Option<&str>, options: LoadOptions) -> Result<Self> {
        let id = match source_id {
            Some(id) => id.to_owned(),
            None => {
                // State is keyed by id, so discover it first with a throwaway
                // context that has no state, then load for real.
                let probe = Self::load_with_id(bundle, "(probe)", None, &options).await?;
                probe.meta.id.clone()
            }
        };
        Self::load_with_id(bundle, &id, Some(&id), &options).await
    }

    async fn load_with_id(
        bundle: &str,
        host_id: &str,
        expect: Option<&str>,
        options: &LoadOptions,
    ) -> Result<Self> {
        let state: Arc<dyn StateStore> = if expect.is_some() {
            options.state.clone()
        } else {
            Arc::new(crate::state::MemoryStore::new())
        };
        let host =
            JsHost::new(host_id, options.config.clone(), options.http.clone(), state).await?;
        host.eval("screentone:v08/shim.js", SHIM_JS).await?;
        host.eval(&format!("{host_id}/source.js"), bundle).await?;
        let loaded = host
            .call_sync(DISPATCH, "load", vec![expect.unwrap_or("").to_owned()])
            .await
            .map_err(|e| Error::Load(e.to_string()))?;
        let loaded: wire::Loaded = serde_json::from_str(&loaded)
            .map_err(|e| Error::Load(format!("bad source info: {e}")))?;
        let meta = loaded.into_meta();
        Ok(Self { host, meta })
    }

    pub fn host(&self) -> &JsHost {
        &self.host
    }

    /// Calls any method of the source instance with JSON arguments and returns
    /// its JSON result. An escape hatch for debugging and for API surface that
    /// doesn't have a typed wrapper yet.
    pub async fn call_json(
        &self,
        method: &str,
        args: &[serde_json::Value],
    ) -> Result<serde_json::Value> {
        self.call(method, serde_json::Value::Array(args.to_vec()))
            .await
    }

    async fn call<T: DeserializeOwned>(&self, method: &str, args: serde_json::Value) -> Result<T> {
        let json = self.call_raw(method, args, None).await?;
        serde_json::from_str(&json).map_err(|e| Error::Protocol {
            method: method.to_owned(),
            detail: e.to_string(),
        })
    }

    async fn call_raw(
        &self,
        method: &str,
        args: serde_json::Value,
        on_emit: Option<&mut (dyn FnMut(String) + Send)>,
    ) -> Result<String> {
        let out = self
            .host
            .call_async(DISPATCH, method, args.to_string(), on_emit)
            .await?;
        match out.result {
            Ok(json) => Ok(json),
            Err(e) => {
                if let Some(url) = out.cloudflare {
                    return Err(Error::Cloudflare {
                        url,
                        message: e.message,
                    });
                }
                let _ = e.name;
                Err(Error::Extension {
                    message: e.message,
                    stack: e.stack,
                })
            }
        }
    }

    fn require(&self, has: bool, capability: &'static str) -> Result<()> {
        if has {
            Ok(())
        } else {
            Err(Error::Unsupported {
                source_id: self.meta.id.clone(),
                capability,
            })
        }
    }

    fn caps(&self) -> Capabilities {
        self.meta.capabilities
    }
}

fn cursor_arg(cursor: Option<&Cursor>) -> serde_json::Value {
    cursor.map_or(serde_json::Value::Null, |c| c.0.clone())
}

impl Source for V08Source {
    fn meta(&self) -> &SourceMeta {
        &self.meta
    }

    async fn search(
        &self,
        query: &SearchQuery,
        cursor: Option<&Cursor>,
    ) -> Result<Page<MangaTile>> {
        let query = wire::SearchRequest::from(query);
        let paged: wire::PagedResults = self
            .call(
                "getSearchResults",
                serde_json::json!([query, cursor_arg(cursor)]),
            )
            .await?;
        Ok(paged.into())
    }

    async fn manga_details(&self, manga_id: &str) -> Result<Manga> {
        let manga: wire::SourceManga = self
            .call("getMangaDetails", serde_json::json!([manga_id]))
            .await?;
        Ok(manga.into_manga(manga_id))
    }

    async fn chapters(&self, manga_id: &str) -> Result<Vec<Chapter>> {
        self.require(self.caps().chapters, "chapters")?;
        let chapters: Vec<wire::Chapter> = self
            .call("getChapters", serde_json::json!([manga_id]))
            .await?;
        Ok(chapters.into_iter().map(Into::into).collect())
    }

    async fn pages(&self, manga_id: &str, chapter_id: &str) -> Result<Vec<String>> {
        self.require(self.caps().chapters, "chapters")?;
        let details: wire::ChapterDetails = self
            .call(
                "getChapterDetails",
                serde_json::json!([manga_id, chapter_id]),
            )
            .await?;
        Ok(details
            .pages
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect())
    }

    async fn home_sections<F>(&self, mut on_section: F) -> Result<()>
    where
        F: FnMut(HomeSection) + Send,
    {
        self.require(self.caps().home_sections, "home sections")?;
        let source = self.meta.id.clone();
        let mut emit = move |json: String| match serde_json::from_str::<wire::HomeSection>(&json) {
            Ok(section) => on_section(section.into()),
            Err(e) => tracing::warn!(%source, "skipping malformed home section: {e}"),
        };
        self.call_raw(
            "getHomePageSections",
            serde_json::json!([]),
            Some(&mut emit),
        )
        .await?;
        Ok(())
    }

    async fn view_more(
        &self,
        section_id: &str,
        cursor: Option<&Cursor>,
    ) -> Result<Page<MangaTile>> {
        self.require(self.caps().home_sections, "home sections")?;
        let paged: wire::PagedResults = self
            .call(
                "getViewMoreItems",
                serde_json::json!([section_id, cursor_arg(cursor)]),
            )
            .await?;
        Ok(paged.into())
    }

    async fn search_tags(&self) -> Result<Vec<TagSection>> {
        if !self.caps().search_tags {
            return Ok(Vec::new());
        }
        let sections: Option<Vec<wire::TagSection>> =
            self.call("getSearchTags", serde_json::json!([])).await?;
        Ok(sections
            .unwrap_or_default()
            .into_iter()
            .map(Into::into)
            .collect())
    }

    async fn search_fields(&self) -> Result<Vec<SearchField>> {
        if !self.caps().search_fields {
            return Ok(Vec::new());
        }
        let fields: Option<Vec<wire::SearchField>> =
            self.call("getSearchFields", serde_json::json!([])).await?;
        Ok(fields
            .unwrap_or_default()
            .into_iter()
            .map(Into::into)
            .collect())
    }

    async fn share_url(&self, manga_id: &str) -> Result<Option<String>> {
        if !self.caps().share_url {
            return Ok(None);
        }
        self.call("getMangaShareUrl", serde_json::json!([manga_id]))
            .await
    }

    async fn fetch_image(&self, url: &str) -> Result<HttpResponse> {
        #[derive(serde::Deserialize)]
        struct Prepared {
            manager: Option<usize>,
            request: serde_json::Value,
        }
        let prepared: Prepared = self
            .call("__prepareImage", serde_json::json!([url]))
            .await?;
        self.host
            .fetch_image(prepared.manager, &prepared.request.to_string())
            .await
    }

    async fn cloudflare_bypass_request(&self) -> Result<Option<HttpRequest>> {
        if !self.caps().cloudflare_bypass {
            return Ok(None);
        }
        let request: Option<wire::Request> = self
            .call("getCloudflareBypassRequest", serde_json::json!([]))
            .await?;
        Ok(request.map(Into::into))
    }

    async fn source_menu(&self) -> Result<Form> {
        self.require(self.caps().source_menu, "source menu")?;
        self.call("__sourceMenu", serde_json::json!([])).await
    }

    async fn form_action(&self, handle: u64, action: &FormAction) -> Result<Option<Form>> {
        let (method, args) = match action {
            FormAction::Render { reload } => ("__duiRender", serde_json::json!([handle, reload])),
            FormAction::Set { row, value } => ("__duiSet", serde_json::json!([handle, row, value])),
            FormAction::Tap { row } => ("__duiTap", serde_json::json!([handle, row])),
            FormAction::Open { row } => ("__duiOpen", serde_json::json!([handle, row])),
            FormAction::OAuthSuccess { row, tokens } => {
                ("__duiOAuth", serde_json::json!([handle, row, tokens]))
            }
            FormAction::Submit => ("__duiSubmit", serde_json::json!([handle])),
            FormAction::Close => ("__duiClose", serde_json::json!([handle])),
        };
        self.call(method, args).await
    }

    async fn tracked_progress(&self, manga_id: &str) -> Result<Option<TrackedProgress>> {
        self.require(self.caps().tracking, "tracking")?;
        let progress: Option<wire::MangaProgress> = self
            .call("getMangaProgress", serde_json::json!([manga_id]))
            .await?;
        Ok(progress.map(Into::into))
    }

    async fn progress_form(&self, manga_id: &str) -> Result<Form> {
        self.require(self.caps().tracking, "tracking")?;
        self.call("__progressForm", serde_json::json!([manga_id]))
            .await
    }

    async fn process_read_actions(&self, actions: &[ReadAction]) -> Result<ReadActionOutcome> {
        self.require(self.caps().tracking, "tracking")?;
        self.call("__processQueue", serde_json::json!([actions]))
            .await
    }
}
