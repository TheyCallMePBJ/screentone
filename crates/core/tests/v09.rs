//! Paperback 0.9 compatibility, end to end: a synthetic extension in the
//! 0.9 bundle shape, served from fixtures (no network).

use std::sync::Arc;

use screentone_core::{
    Error,
    compat::{
        self, AnySource, LoadOptions,
        v09::{ExtensionInfo, V09Source},
    },
    form::{Form, FormAction, FormRow},
    net::{Fixture, FixtureEntry, HttpClient, HttpRequest, ReplayClient},
    repo::ApiVersion,
    runtime::HostConfig,
    source::{
        ContentRating, Cursor, ReadAction, ReadActionOutcome, SearchQuery, Source, TrackedProgress,
        WebCookie,
    },
    state::{MemoryStore, Scope, StateStore},
};
use serde_json::{Value, json};

const BUNDLE: &str = include_str!("extensions/v09/index.js");
const UA: &str = "screentone-test/1.0";

fn entry(url: &str, status: u16, headers: &[(&str, &str)], body: &str) -> FixtureEntry {
    FixtureEntry {
        method: "GET".into(),
        url: url.into(),
        request_body: None,
        status,
        headers: headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        body: Some(body.into()),
        body_base64: None,
        final_url: None,
    }
}

fn site() -> Arc<ReplayClient> {
    let json = [("content-type", "application/json")];
    Arc::new(ReplayClient::new(Fixture {
        entries: vec![
            entry(
                "https://example.test/manga/m1",
                200,
                &[
                    ("content-type", "application/json"),
                    // Far in the future, so it's still valid when read back.
                    (
                        "set-cookie",
                        "session=abc; Path=/; Expires=Wed, 01 Jan 2100 00:00:00 GMT",
                    ),
                ],
                r#"{"title":"One","cover":"https://example.test/c1.jpg"}"#,
            ),
            entry(
                "https://example.test/manga/m2",
                200,
                &json,
                r#"{"title":"Two","cover":"https://example.test/c2.jpg"}"#,
            ),
            entry(
                "https://example.test/manga/blocked",
                403,
                &[],
                "Just a moment...",
            ),
        ],
    }))
}

fn info() -> ExtensionInfo {
    ExtensionInfo {
        name: "Test Source".into(),
        version: "1.2.3".into(),
        author: "Someone".into(),
        content_rating: Some("MATURE".into()),
        capabilities: 1 | 4 | 16 | 32 | 64,
        ..ExtensionInfo::default()
    }
}

async fn load(id: &str, http: Arc<ReplayClient>, state: Arc<MemoryStore>) -> V09Source {
    let http: Arc<dyn HttpClient> = http;
    let state: Arc<dyn StateStore> = state;
    V09Source::load(
        BUNDLE,
        Some(id),
        info(),
        LoadOptions {
            config: HostConfig {
                user_agent: UA.into(),
                ..HostConfig::default()
            },
            http,
            state,
        },
    )
    .await
    .unwrap()
}

fn header<'a>(request: &'a HttpRequest, name: &str) -> Option<&'a str> {
    request.header(name)
}

#[test]
fn detects_bundle_apis() {
    assert_eq!(compat::detect(BUNDLE), ApiVersion::V09);
    let v08 = include_str!("extensions/esbuild/source.js");
    assert_eq!(compat::detect(v08), ApiVersion::V08);
}

#[tokio::test]
async fn loads_with_the_repo_info() {
    let source = load("TestSource", site(), Arc::new(MemoryStore::new())).await;
    let meta = source.meta();
    assert_eq!(
        (meta.id.as_str(), meta.name.as_str(), meta.version.as_str()),
        ("TestSource", "Test Source", "1.2.3")
    );
    assert_eq!(meta.content_rating, ContentRating::Mature);
    let caps = meta.capabilities;
    assert!(caps.chapters && caps.home_sections && caps.cloudflare_bypass && caps.source_menu);
    assert!(!caps.tracking && !caps.search_tags);

    // Without an id, the first extension the bundle exports.
    let http: Arc<dyn HttpClient> = site();
    let any = AnySource::load(
        ApiVersion::V09,
        BUNDLE,
        None,
        None,
        LoadOptions {
            config: HostConfig::default(),
            http,
            state: Arc::new(MemoryStore::new()),
        },
    )
    .await
    .unwrap();
    assert_eq!(any.meta().id, "TestSource");
    assert_eq!(any.api(), ApiVersion::V09);
}

#[tokio::test]
async fn wrong_id_is_a_load_error() {
    let http: Arc<dyn HttpClient> = site();
    let err = V09Source::load(
        BUNDLE,
        Some("Other"),
        info(),
        LoadOptions {
            config: HostConfig::default(),
            http,
            state: Arc::new(MemoryStore::new()),
        },
    )
    .await
    .err()
    .unwrap();
    assert!(matches!(err, Error::Load(m) if m.contains("not Other")));
}

#[tokio::test]
async fn reads_details_chapters_and_pages() {
    let http = site();
    let source = load("TestSource", http.clone(), Arc::new(MemoryStore::new())).await;

    let manga = source.manga_details("m1").await.unwrap();
    assert_eq!(manga.titles, ["One", "Alt"]);
    assert_eq!(manga.image, "https://example.test/c1.jpg");
    assert_eq!(manga.description, "About it");
    assert!(manga.adult);
    assert_eq!(manga.rating, Some(4.5));
    assert_eq!(manga.tags[0].tags[0].label, "Action");
    assert_eq!(
        source.share_url("m1").await.unwrap().as_deref(),
        Some("https://example.test/manga/m1")
    );

    // The extension's interceptors ran: headers, then the cookie it was sent.
    let first = &http.requests()[0];
    assert_eq!(header(first, "referer"), Some("https://example.test/"));
    assert_eq!(header(first, "user-agent"), Some(UA));

    let chapters = source.chapters("m1").await.unwrap();
    assert_eq!(chapters.len(), 2);
    assert_eq!(
        (chapters[0].id.as_str(), chapters[0].name.as_str()),
        ("c2", "Two")
    );
    assert_eq!(
        chapters[0].published.as_deref(),
        Some("2026-12-01T00:00:00.000Z")
    );
    assert_eq!(chapters[0].sorting_index, Some(2.0));
    assert_eq!(chapters[1].published, None);
    assert_eq!(chapters[1].volume, Some(1.0));
    assert_eq!(chapters[1].group.as_deref(), Some("Group"));
    // getChapters got the details loaded before, not a stand-in.
    assert_eq!(
        source.call_json("lastTitle", &[]).await.unwrap(),
        json!("One")
    );

    let pages = source.pages("m1", "c2").await.unwrap();
    assert_eq!(pages, ["https://cdn.example.test/m1/c2/1.jpg"]);
    // Titles it hasn't seen this session get a stand-in with just the id.
    let pages = source.pages("elsewhere", "c9").await.unwrap();
    assert_eq!(pages, ["https://cdn.example.test/elsewhere/c9/1.jpg"]);
}

#[tokio::test]
async fn searches_with_the_extensions_cursor() {
    let source = load("TestSource", site(), Arc::new(MemoryStore::new())).await;
    let first = source
        .search(&SearchQuery::title("abc"), None)
        .await
        .unwrap();
    assert_eq!(first.items[0].title, "abc 1");
    assert_eq!(first.items[0].subtitle.as_deref(), Some("sub"));
    let next = first.next.clone().unwrap();
    assert_eq!(next, Cursor(json!({ "page": 2 })));
    let second = source
        .search(&SearchQuery::title("abc"), Some(&next))
        .await
        .unwrap();
    assert_eq!(second.items[0].id, "s2");
    assert!(second.next.is_none());
}

#[tokio::test]
async fn streams_discover_sections() {
    let source = load("TestSource", site(), Arc::new(MemoryStore::new())).await;
    let mut sections = Vec::new();
    source.home_sections(|s| sections.push(s)).await.unwrap();
    // Every section empty first, then filled; genre sections aren't titles.
    let ids: Vec<_> = sections
        .iter()
        .map(|s| (s.id.as_str(), s.items.len()))
        .collect();
    assert_eq!(ids, [("hot", 0), ("broken", 0), ("hot", 1)]);
    let hot = &sections[2];
    assert_eq!(hot.layout, "singleRowLarge");
    assert!(hot.has_more);
    assert_eq!(hot.items[0].subtitle.as_deref(), Some("Hot"));

    let more = source
        .view_more("hot", Some(&Cursor(json!({ "page": 2 }))))
        .await
        .unwrap();
    assert_eq!(more.items[0].id, "m2");
    assert!(more.next.is_none());
}

#[tokio::test]
async fn cookies_keep_their_dates_across_restarts() {
    let state = Arc::new(MemoryStore::new());
    let http = site();
    let source = load("TestSource", http.clone(), state.clone()).await;
    source.manga_details("m1").await.unwrap();
    drop(source);

    // A new context reads the cookie (and its Date) back from state.
    let source = load("TestSource", http.clone(), state.clone()).await;
    source.manga_details("m2").await.unwrap();
    let last = http.requests().pop().unwrap();
    assert_eq!(header(&last, "cookie"), Some("session=abc"));
    let stored = state
        .get("TestSource", Scope::State, "cookie_store_cookies")
        .unwrap();
    assert!(stored.contains("__st_date"), "{stored}");
}

#[tokio::test]
async fn cloudflare_errors_name_the_page_to_open() {
    let state = Arc::new(MemoryStore::new());
    let http = site();
    let source = load("TestSource", http.clone(), state.clone()).await;
    assert!(source.cloudflare_bypass_request().await.unwrap().is_none());

    let err = source.manga_details("blocked").await.unwrap_err();
    assert!(
        matches!(&err, Error::Cloudflare { url, .. } if url == "https://example.test/"),
        "{err:?}"
    );
    let request = source.cloudflare_bypass_request().await.unwrap().unwrap();
    assert_eq!(request.url, "https://example.test/");
    assert_eq!(request.header("x-check"), Some("1"));

    // Remembered after a restart, for the "Cloudflare check" button.
    drop(source);
    let source = load("TestSource", http.clone(), state.clone()).await;
    let again = source.cloudflare_bypass_request().await.unwrap().unwrap();
    assert_eq!(again.url, request.url);

    // The webview's cookies go to the extension, which sends them from then on.
    let cookies = [
        WebCookie {
            name: "cf_clearance".into(),
            value: "ok".into(),
            domain: "example.test".into(),
            path: Some("/".into()),
            expires: Some(4_102_444_800_000),
        },
        WebCookie {
            name: "other".into(),
            value: "ignored".into(),
            domain: "example.test".into(),
            path: None,
            expires: None,
        },
    ];
    source
        .cloudflare_completed(&request, &cookies)
        .await
        .unwrap();
    source.manga_details("m2").await.unwrap();
    let last = http.requests().pop().unwrap();
    assert_eq!(header(&last, "cookie"), Some("cf_clearance=ok"));
}

#[tokio::test]
async fn host_helpers() {
    let source = load("TestSource", site(), Arc::new(MemoryStore::new())).await;
    let v = source.call_json("helpers", &[]).await.unwrap();
    assert_eq!(v["md5"], "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(v["md5Empty"], "d41d8cd98f00b204e9800998ecf8427e");
    assert_eq!(v["base64"], "aMOpbGxv");
    assert_eq!(v["decoded"], "héllo");
    assert_eq!(v["binary"], true);
    assert_eq!(v["html"], "& '☺… &bogus;");
    assert_eq!(v["date"], json!([5000, true]));
    assert_eq!(v["reset"], Value::Null);
}

fn row<'a>(form: &'a Form, id: &str) -> &'a FormRow {
    form.sections
        .iter()
        .flat_map(|s| &s.rows)
        .find(|r| row_id(r) == id)
        .unwrap_or_else(|| panic!("no row {id} in {form:#?}"))
}

fn row_id(row: &FormRow) -> &str {
    match row {
        FormRow::Label { id, .. }
        | FormRow::MultilineLabel { id, .. }
        | FormRow::Link { id, .. }
        | FormRow::Header { id, .. }
        | FormRow::Button { id, .. }
        | FormRow::NavigationButton { id, .. }
        | FormRow::Select { id, .. }
        | FormRow::Stepper { id, .. }
        | FormRow::Switch { id, .. }
        | FormRow::Input { id, .. }
        | FormRow::OAuth { id, .. }
        | FormRow::Unknown { id, .. } => id,
    }
}

async fn act(source: &V09Source, form: &Form, action: FormAction) -> Option<Form> {
    source.form_action(form.handle, &action).await.unwrap()
}

#[tokio::test]
async fn settings_forms() {
    let state = Arc::new(MemoryStore::new());
    let source = load("TestSource", site(), state.clone()).await;
    let menu = source.source_menu().await.unwrap();
    assert!(!menu.submittable);
    // Hidden rows and sections are left out.
    let sections: Vec<_> = menu.sections.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(sections, ["main", "other"]);
    assert_eq!(
        menu.sections[0].footer.as_deref(),
        Some("Saved as you change them")
    );
    assert!(menu.sections[0].rows.iter().all(|r| row_id(r) != "secret"));
    assert!(matches!(row(&menu, "web"), FormRow::Unknown { .. }));
    assert!(matches!(
        row(&menu, "hq"),
        FormRow::Switch { value: false, subtitle: Some(s), .. } if s == "Bigger pages"
    ));
    // The same row id in two sections stays tellable apart.
    assert!(
        matches!(row(&menu, "other/pick"), FormRow::Label { value: Some(v), selectable: false, .. } if v == "plain")
    );

    let menu = act(
        &source,
        &menu,
        FormAction::Set {
            row: "hq".into(),
            value: json!(true),
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        row(&menu, "hq"),
        FormRow::Switch { value: true, .. }
    ));
    assert_eq!(
        state.get("TestSource", Scope::State, "hq").as_deref(),
        Some("true")
    );
    let menu = act(
        &source,
        &menu,
        FormAction::Set {
            row: "name".into(),
            value: json!("Ann"),
        },
    )
    .await
    .unwrap();
    assert!(matches!(row(&menu, "name"), FormRow::Input { value, .. } if value == "Ann"));

    // A tappable label, as select sections are built.
    assert!(matches!(
        row(&menu, "pick"),
        FormRow::Label {
            value: None,
            selectable: true,
            ..
        }
    ));
    let menu = act(&source, &menu, FormAction::Tap { row: "pick".into() })
        .await
        .unwrap();
    assert!(matches!(row(&menu, "pick"), FormRow::Label { value: Some(v), .. } if v == "✓"));

    // A nested form with a submit.
    assert!(matches!(
        row(&menu, "more"),
        FormRow::NavigationButton { value: Some(v), .. } if v == "2 items"
    ));
    let picker = act(&source, &menu, FormAction::Open { row: "more".into() })
        .await
        .unwrap();
    assert!(picker.submittable);
    assert!(matches!(
        row(&picker, "choice"),
        FormRow::Select { multi: false, value, options, .. } if value == &["x"] && options[1].label == "Why"
    ));
    let picker = act(
        &source,
        &picker,
        FormAction::Set {
            row: "choice".into(),
            value: json!(["y"]),
        },
    )
    .await
    .unwrap();
    assert!(matches!(row(&picker, "choice"), FormRow::Select { value, .. } if value == &["y"]));
    assert!(act(&source, &picker, FormAction::Submit).await.is_none());
    act(&source, &picker, FormAction::Close).await;
    assert_eq!(
        state.get("TestSource", Scope::State, "choice").as_deref(),
        Some("\"y\"")
    );
    // Submitted, so not cancelled; and closed forms are gone.
    assert!(state.get("TestSource", Scope::State, "cancelled").is_none());
    let err = source
        .form_action(picker.handle, &FormAction::Render { reload: false })
        .await
        .unwrap_err();
    assert!(err.to_string().contains("closed"), "{err}");

    // Closing without submitting cancels.
    let picker = act(&source, &menu, FormAction::Open { row: "more".into() })
        .await
        .unwrap();
    act(&source, &picker, FormAction::Close).await;
    assert_eq!(
        state
            .get("TestSource", Scope::State, "cancelled")
            .as_deref(),
        Some("true")
    );
}

#[tokio::test]
async fn trackers() {
    let source = load("TestTracker", site(), Arc::new(MemoryStore::new())).await;
    assert!(source.meta().capabilities.tracking);
    assert!(!source.meta().capabilities.chapters);

    let progress = source.tracked_progress("t1").await.unwrap().unwrap();
    assert_eq!(
        progress,
        TrackedProgress {
            last_read_chapter: 12.5,
            last_read_volume: Some(2.0),
            list: None,
            last_read_at: Some("2026-12-02T00:00:00.000Z".into()),
            rating: Some(8.0),
        }
    );
    assert!(source.tracked_progress("none").await.unwrap().is_none());

    let form = source.progress_form("t1").await.unwrap();
    assert!(form.submittable);
    assert!(matches!(row(&form, "id"), FormRow::Label { value: Some(v), .. } if v == "t1"));

    let action = |id: i64, chapter: f64| ReadAction {
        id,
        tracker_manga_id: "t1".into(),
        source_id: "S".into(),
        source_manga_id: "m".into(),
        source_chapter_id: format!("c{chapter}"),
        chapter_number: chapter,
        volume_number: None,
        read_at: 1_700_000_000_000,
    };
    let outcome = source
        .process_read_actions(&[action(7, 1.0), action(8, 2.0)])
        .await
        .unwrap();
    assert_eq!(
        outcome,
        ReadActionOutcome {
            discarded: vec![7],
            retried: vec![8],
        }
    );
    let seen = source.call_json("seenActions", &[]).await.unwrap();
    assert_eq!(
        seen,
        json!([
            { "id": "7", "manga": "t1", "chapter": 1, "date": true },
            { "id": "8", "manga": "t1", "chapter": 2, "date": true },
        ])
    );
}
