//! Paperback 0.9 (`@paperback/types` 1.0.0) compatibility layer.
//!
//! The shim turns 0.9 results into the neutral shapes, so this side only
//! routes calls. Not supported yet: search filters and sort options
//! (`getAdvancedSearchForm`, `getSortingOptions`; plain title search works),
//! managed collections, novel and file chapters, `executeInWebView`, and
//! response interceptors on page images.

use std::sync::{Arc, Mutex};

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::LoadOptions;
use crate::{
    Error, Result,
    form::{Form, FormAction},
    net::{HttpRequest, HttpResponse},
    runtime::JsHost,
    source::{
        Badge, Capabilities, Chapter, ContentRating, Cursor, HomeSection, Manga, MangaTile, Page,
        ReadAction, ReadActionOutcome, SearchField, SearchQuery, Source, SourceMeta, TagSection,
        TrackedProgress, WebCookie,
    },
    state::{Scope, StateStore},
};

const SHIM_JS: &str = include_str!("shim.js");
const DISPATCH: &str = "__st_v09";
/// Where the last Cloudflare request is kept, so the check can be opened
/// again after a restart. 0.9 sources name it only in the error they throw.
const CLOUDFLARE_KEY: &str = "__screentone_cloudflare_request";

// Capability bits (`SourceIntents`).
const CLOUDFLARE_BYPASS: u32 = 16;

/// What the repo index says about the extension. 0.9 bundles don't carry
/// their own info.
#[derive(Debug, Clone, Default)]
pub struct ExtensionInfo {
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub icon: String,
    pub language: Option<String>,
    pub content_rating: Option<String>,
    pub badges: Vec<Badge>,
    pub capabilities: u32,
}

/// A loaded Paperback 0.9 extension.
pub struct V09Source {
    host: JsHost,
    meta: SourceMeta,
    state: Arc<dyn StateStore>,
    cloudflare: Mutex<Option<HttpRequest>>,
}

#[derive(serde::Deserialize)]
struct Loaded {
    id: String,
    methods: Vec<String>,
}

impl V09Source {
    /// Loads a bundle (`index.js`) and runs the extension's `initialise()`.
    /// `source_id` is the repo's id for it (the export name); pass `None` to
    /// use the first extension the bundle exports.
    pub async fn load(
        bundle: &str,
        source_id: Option<&str>,
        info: ExtensionInfo,
        options: LoadOptions,
    ) -> Result<Self> {
        let id = match source_id {
            Some(id) => id.to_owned(),
            None => {
                // State is keyed by id, so find it first in a context without state.
                let host = Self::new_host(bundle, "(probe)", &options, false).await?;
                Self::find(&host, None).await?.id
            }
        };
        let host = Self::new_host(bundle, &id, &options, true).await?;
        let loaded = Self::find(&host, Some(&id)).await?;
        let meta = meta(&loaded, info);
        let source = Self {
            host,
            meta,
            state: options.state.clone(),
            cloudflare: Mutex::new(None),
        };
        source
            .call::<Value>("__initialise", json!([]))
            .await
            .map_err(|e| Error::Load(format!("{id}: initialise() failed: {e}")))?;
        Ok(source)
    }

    async fn new_host(bundle: &str, id: &str, options: &LoadOptions, real: bool) -> Result<JsHost> {
        let state: Arc<dyn StateStore> = if real {
            options.state.clone()
        } else {
            Arc::new(crate::state::MemoryStore::new())
        };
        let host = JsHost::new(id, options.config.clone(), options.http.clone(), state).await?;
        host.eval("screentone:v09/shim.js", SHIM_JS).await?;
        host.eval(&format!("{id}/index.js"), bundle).await?;
        Ok(host)
    }

    async fn find(host: &JsHost, expect: Option<&str>) -> Result<Loaded> {
        let json = host
            .call_sync(DISPATCH, "load", vec![expect.unwrap_or("").to_owned()])
            .await
            .map_err(|e| Error::Load(e.to_string()))?;
        serde_json::from_str(&json).map_err(|e| Error::Load(format!("bad load result: {e}")))
    }

    pub fn host(&self) -> &JsHost {
        &self.host
    }

    /// Calls any method of the extension (or the shim) with JSON arguments
    /// and returns its JSON result. For debugging.
    pub async fn call_json(&self, method: &str, args: &[Value]) -> Result<Value> {
        self.call(method, Value::Array(args.to_vec())).await
    }

    async fn call<T: DeserializeOwned>(&self, method: &str, args: Value) -> Result<T> {
        let json = self.call_raw(method, args, None).await?;
        serde_json::from_str(&json).map_err(|e| Error::Protocol {
            method: method.to_owned(),
            detail: e.to_string(),
        })
    }

    async fn call_raw(
        &self,
        method: &str,
        args: Value,
        on_emit: Option<&mut (dyn FnMut(String) + Send)>,
    ) -> Result<String> {
        let out = self
            .host
            .call_async(DISPATCH, method, args.to_string(), on_emit)
            .await?;
        let e = match out.result {
            Ok(json) => return Ok(json),
            Err(e) => e,
        };
        // A CloudflareError names the page to open; otherwise use the page
        // the host saw a challenge on.
        let request = e
            .cloudflare
            .as_ref()
            .and_then(request_from_json)
            .or_else(|| out.cloudflare.as_deref().map(HttpRequest::get));
        match request {
            Some(request) => {
                let url = request.url.clone();
                self.remember_cloudflare(request);
                Err(Error::Cloudflare {
                    url,
                    message: e.message,
                })
            }
            None => Err(Error::Extension {
                message: e.message,
                stack: e.stack,
            }),
        }
    }

    fn remember_cloudflare(&self, request: HttpRequest) {
        let json = request_to_json(&request).to_string();
        self.state
            .set(&self.meta.id, Scope::State, CLOUDFLARE_KEY, json);
        *self.cloudflare.lock().unwrap() = Some(request);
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

fn meta(loaded: &Loaded, info: ExtensionInfo) -> SourceMeta {
    let has = |m: &str| loaded.methods.iter().any(|x| x == m);
    let chapters = has("getChapters") && has("getChapterDetails");
    let capabilities = Capabilities {
        chapters,
        home_sections: has("getDiscoverSections"),
        search_tags: false,
        search_fields: false,
        tag_exclusion: false,
        cloudflare_bypass: info.capabilities & CLOUDFLARE_BYPASS != 0
            || has("cloudflareBypassCompleted")
            || has("saveCloudflareBypassCookies"),
        source_menu: has("getSettingsForm"),
        tracking: has("getMangaProgress") && has("processChapterReadActionQueue"),
        share_url: chapters,
    };
    let content_rating = match info
        .content_rating
        .as_deref()
        .map(str::to_ascii_uppercase)
        .as_deref()
    {
        Some("ADULT") => ContentRating::Adult,
        Some("MATURE") => ContentRating::Mature,
        _ => ContentRating::Everyone,
    };
    SourceMeta {
        name: if info.name.is_empty() {
            loaded.id.clone()
        } else {
            info.name
        },
        id: loaded.id.clone(),
        version: info.version,
        author: info.author,
        description: info.description,
        icon: info.icon,
        website_base_url: String::new(),
        author_website: None,
        language: info.language,
        content_rating,
        badges: info.badges,
        intents: info.capabilities,
        capabilities,
    }
}

fn request_from_json(value: &Value) -> Option<HttpRequest> {
    let url = value.get("url")?.as_str()?.to_owned();
    let method = value
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("GET")
        .to_ascii_uppercase();
    let headers = value
        .get("headers")
        .and_then(Value::as_object)
        .map(|h| {
            h.iter()
                .filter_map(|(k, v)| Some((k.to_ascii_lowercase(), v.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default();
    Some(HttpRequest {
        method,
        url,
        headers,
        body: None,
    })
}

fn request_to_json(request: &HttpRequest) -> Value {
    let headers: serde_json::Map<String, Value> = request
        .headers
        .iter()
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    json!({ "url": request.url, "method": request.method, "headers": headers })
}

fn cursor_arg(cursor: Option<&Cursor>) -> Value {
    cursor.map_or(Value::Null, |c| c.0.clone())
}

impl Source for V09Source {
    fn meta(&self) -> &SourceMeta {
        &self.meta
    }

    async fn search(
        &self,
        query: &SearchQuery,
        cursor: Option<&Cursor>,
    ) -> Result<Page<MangaTile>> {
        self.call(
            "getSearchResults",
            json!([{ "title": query.title.clone().unwrap_or_default() }, cursor_arg(cursor)]),
        )
        .await
    }

    async fn manga_details(&self, manga_id: &str) -> Result<Manga> {
        self.call("getMangaDetails", json!([manga_id])).await
    }

    async fn chapters(&self, manga_id: &str) -> Result<Vec<Chapter>> {
        self.require(self.caps().chapters, "chapters")?;
        self.call("getChapters", json!([manga_id])).await
    }

    async fn pages(&self, manga_id: &str, chapter_id: &str) -> Result<Vec<String>> {
        self.require(self.caps().chapters, "chapters")?;
        self.call("getChapterDetails", json!([manga_id, chapter_id]))
            .await
    }

    async fn home_sections<F>(&self, mut on_section: F) -> Result<()>
    where
        F: FnMut(HomeSection) + Send,
    {
        self.require(self.caps().home_sections, "home sections")?;
        let source = self.meta.id.clone();
        let mut emit = move |json: String| match serde_json::from_str::<HomeSection>(&json) {
            Ok(section) => on_section(section),
            Err(e) => tracing::warn!(%source, "skipping malformed discover section: {e}"),
        };
        self.call_raw("getHomePageSections", json!([]), Some(&mut emit))
            .await?;
        Ok(())
    }

    async fn view_more(
        &self,
        section_id: &str,
        cursor: Option<&Cursor>,
    ) -> Result<Page<MangaTile>> {
        self.require(self.caps().home_sections, "home sections")?;
        self.call("getViewMoreItems", json!([section_id, cursor_arg(cursor)]))
            .await
    }

    async fn search_tags(&self) -> Result<Vec<TagSection>> {
        Ok(Vec::new())
    }

    async fn search_fields(&self) -> Result<Vec<SearchField>> {
        Ok(Vec::new())
    }

    async fn share_url(&self, manga_id: &str) -> Result<Option<String>> {
        if !self.caps().share_url {
            return Ok(None);
        }
        self.call("__shareUrl", json!([manga_id])).await
    }

    async fn fetch_image(&self, url: &str) -> Result<HttpResponse> {
        #[derive(serde::Deserialize)]
        struct Prepared {
            manager: Option<usize>,
            request: Value,
        }
        let prepared: Prepared = self.call("__prepareImage", json!([url])).await?;
        self.host
            .fetch_image(prepared.manager, &prepared.request.to_string())
            .await
    }

    async fn cloudflare_bypass_request(&self) -> Result<Option<HttpRequest>> {
        if !self.caps().cloudflare_bypass {
            return Ok(None);
        }
        if let Some(request) = self.cloudflare.lock().unwrap().clone() {
            return Ok(Some(request));
        }
        Ok(self
            .state
            .get(&self.meta.id, Scope::State, CLOUDFLARE_KEY)
            .and_then(|json| serde_json::from_str::<Value>(&json).ok())
            .and_then(|v| request_from_json(&v)))
    }

    async fn cloudflare_completed(
        &self,
        request: &HttpRequest,
        cookies: &[WebCookie],
    ) -> Result<()> {
        if !self.caps().cloudflare_bypass {
            return Ok(());
        }
        self.call::<Value>(
            "cloudflareBypassCompleted",
            json!([request_to_json(request), cookies]),
        )
        .await?;
        Ok(())
    }

    async fn source_menu(&self) -> Result<Form> {
        self.require(self.caps().source_menu, "source menu")?;
        self.call("__sourceMenu", json!([])).await
    }

    async fn form_action(&self, handle: u64, action: &FormAction) -> Result<Option<Form>> {
        let (method, args) = match action {
            FormAction::Render { .. } => ("__duiRender", json!([handle])),
            FormAction::Set { row, value } => ("__duiSet", json!([handle, row, value])),
            FormAction::Tap { row } => ("__duiTap", json!([handle, row])),
            FormAction::Open { row } => ("__duiOpen", json!([handle, row])),
            FormAction::OAuthSuccess { row, tokens } => {
                ("__duiOAuth", json!([handle, row, tokens]))
            }
            FormAction::Submit => ("__duiSubmit", json!([handle])),
            FormAction::Close => ("__duiClose", json!([handle])),
        };
        self.call(method, args).await
    }

    async fn tracked_progress(&self, manga_id: &str) -> Result<Option<TrackedProgress>> {
        self.require(self.caps().tracking, "tracking")?;
        self.call("getMangaProgress", json!([manga_id])).await
    }

    async fn progress_form(&self, manga_id: &str) -> Result<Form> {
        self.require(self.caps().tracking, "tracking")?;
        self.call("__progressForm", json!([manga_id])).await
    }

    async fn process_read_actions(&self, actions: &[ReadAction]) -> Result<ReadActionOutcome> {
        self.require(self.caps().tracking, "tracking")?;
        self.call("__processQueue", json!([actions])).await
    }
}
