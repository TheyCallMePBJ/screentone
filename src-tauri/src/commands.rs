//! Commands the frontend invokes. Errors reach it as [`AppError`].

use std::sync::Arc;

use screentone_core::{
    repo::{self, InstalledSource, RepoIndex, RepoUrl},
    source::{
        Chapter, Cursor, HomeSection, Manga, MangaTile, Page, SearchField, SearchQuery, Source,
        SourceMeta, TagSection,
    },
};
use serde::Serialize;
use tauri::{State, ipc::Channel};

use crate::{
    cloudflare,
    error::{AppError, AppResult},
    state::AppState,
};

type AppStateRef<'a> = State<'a, Arc<AppState>>;

// ---- repos and installed sources --------------------------------------------------

#[tauri::command]
pub async fn repos(state: AppStateRef<'_>) -> AppResult<Vec<String>> {
    Ok(state.store.repos())
}

/// Fetches a repo's index. With `remember`, also adds it to the repo list.
#[tauri::command]
pub async fn repo_index(
    state: AppStateRef<'_>,
    url: String,
    remember: bool,
) -> AppResult<RepoIndex> {
    let repo = RepoUrl::parse(&url)?;
    let index = repo::fetch_index(state.http.as_ref(), &repo).await?;
    if remember {
        state.store.add_repo(&repo)?;
    }
    Ok(index)
}

#[tauri::command]
pub async fn remove_repo(state: AppStateRef<'_>, url: String) -> AppResult<()> {
    Ok(state.store.remove_repo(&RepoUrl::parse(&url)?)?)
}

#[tauri::command]
pub async fn installed_sources(state: AppStateRef<'_>) -> AppResult<Vec<InstalledSource>> {
    Ok(state.store.list())
}

/// Installs (or updates) source `id` from `repo`.
#[tauri::command]
pub async fn install_source(
    state: AppStateRef<'_>,
    repo: String,
    id: String,
) -> AppResult<InstalledSource> {
    let repo = RepoUrl::parse(&repo)?;
    let index = repo::fetch_index(state.http.as_ref(), &repo).await?;
    let entry = index
        .sources
        .iter()
        .find(|s| s.id == id)
        .ok_or_else(|| AppError::other(format!("{id} is not in {}", repo.as_str())))?;
    let installed = state
        .store
        .install(state.http.as_ref(), &repo, entry)
        .await?;
    state.unload(&id);
    Ok(installed)
}

#[tauri::command]
pub async fn remove_source(state: AppStateRef<'_>, id: String) -> AppResult<()> {
    state.unload(&id);
    Ok(state.store.remove(&id)?)
}

// ---- browsing ----------------------------------------------------------------------

#[tauri::command]
pub async fn source_info(state: AppStateRef<'_>, source: String) -> AppResult<SourceMeta> {
    Ok(state.source(&source).await?.meta().clone())
}

/// Streams home sections over `on_section` as the source produces them. A
/// section can arrive more than once (first empty, then filled); the last
/// one with a given id wins.
#[tauri::command]
pub async fn home_sections(
    state: AppStateRef<'_>,
    source: String,
    on_section: Channel<HomeSection>,
) -> AppResult<()> {
    let source = state.source(&source).await?;
    source
        .home_sections(move |section| {
            let _ = on_section.send(section);
        })
        .await?;
    Ok(())
}

#[tauri::command]
pub async fn view_more(
    state: AppStateRef<'_>,
    source: String,
    section: String,
    cursor: Option<Cursor>,
) -> AppResult<Page<MangaTile>> {
    let source = state.source(&source).await?;
    Ok(source.view_more(&section, cursor.as_ref()).await?)
}

#[derive(Serialize)]
pub struct SearchOptions {
    tags: Vec<TagSection>,
    fields: Vec<SearchField>,
    tag_exclusion: bool,
}

#[tauri::command]
pub async fn search_options(state: AppStateRef<'_>, source: String) -> AppResult<SearchOptions> {
    let source = state.source(&source).await?;
    let (tags, fields) = tokio::join!(source.search_tags(), source.search_fields());
    // Filters are optional: a source whose tag list fails can still search.
    let tags = tags.unwrap_or_else(|e| {
        tracing::warn!("search tags failed: {e}");
        Vec::new()
    });
    let fields = fields.unwrap_or_else(|e| {
        tracing::warn!("search fields failed: {e}");
        Vec::new()
    });
    Ok(SearchOptions {
        tags,
        fields,
        tag_exclusion: source.meta().capabilities.tag_exclusion,
    })
}

#[tauri::command]
pub async fn search(
    state: AppStateRef<'_>,
    source: String,
    query: SearchQuery,
    cursor: Option<Cursor>,
) -> AppResult<Page<MangaTile>> {
    let source = state.source(&source).await?;
    Ok(source.search(&query, cursor.as_ref()).await?)
}

/// A title's details from the source. Known titles keep the last ones, and
/// show those when the source can't be reached (offline, site down).
#[tauri::command]
pub async fn manga_details(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
) -> AppResult<Manga> {
    let fetched =
        async { Ok::<_, AppError>(state.source(&source).await?.manga_details(&manga).await?) }
            .await;
    match fetched {
        Ok(details) => {
            if let Err(e) = state.library.save_details(&source, &manga, &details) {
                tracing::warn!(%source, %manga, "couldn't keep the details: {e}");
            }
            Ok(details)
        }
        // A Cloudflare check is for the user to pass, not to hide.
        Err(e) if e.kind != "cloudflare" => match state.library.saved_details(&source, &manga)? {
            Some(saved) => {
                tracing::info!(%source, %manga, "showing saved details");
                Ok(saved)
            }
            None => Err(e),
        },
        Err(e) => Err(e),
    }
}

/// The chapter list in reading order. Titles in the library or history
/// answer from the stored list unless `refresh`; fetched lists of those
/// titles are stored (new chapters show up in updates).
#[tauri::command]
pub async fn chapters(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    refresh: bool,
) -> AppResult<Vec<Chapter>> {
    if !refresh {
        let stored = state.library.chapters(&source, &manga)?;
        if !stored.is_empty() {
            return Ok(stored);
        }
    }
    if state.library.knows(&source, &manga)? {
        return crate::library::store_chapters(&state, &source, &manga).await;
    }
    let chapters = state.source(&source).await?.chapters(&manga).await?;
    Ok(screentone_core::source::reading_order(chapters))
}

/// A chapter's page addresses. A downloaded chapter's come from disk (no
/// source or connection needed).
#[tauri::command]
pub async fn pages(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
    chapter: String,
) -> AppResult<Vec<String>> {
    if let Some(local) = crate::downloads::local_pages(&state, &source, &manga, &chapter).await {
        return Ok(local);
    }
    Ok(state.source(&source).await?.pages(&manga, &chapter).await?)
}

#[tauri::command]
pub async fn share_url(
    state: AppStateRef<'_>,
    source: String,
    manga: String,
) -> AppResult<Option<String>> {
    Ok(state.source(&source).await?.share_url(&manga).await?)
}

// ---- Cloudflare and cache ------------------------------------------------------------------

/// Opens a window on the source's Cloudflare check and waits until it passes
/// (or the user closes it). `user_agent` is the app webview's UA; the source
/// uses it from then on, since the clearance cookie is tied to it.
#[tauri::command]
pub async fn solve_cloudflare(
    app: tauri::AppHandle,
    state: AppStateRef<'_>,
    source: String,
    user_agent: String,
) -> AppResult<cloudflare::Outcome> {
    cloudflare::solve(&app, state.inner().clone(), &source, &user_agent).await
}

#[tauri::command]
pub async fn image_cache_size(state: AppStateRef<'_>) -> AppResult<u64> {
    Ok(state.images.size())
}

#[tauri::command]
pub async fn clear_image_cache(state: AppStateRef<'_>) -> AppResult<()> {
    Ok(state.images.clear()?)
}
