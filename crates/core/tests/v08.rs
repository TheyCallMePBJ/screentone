//! Paperback 0.8 compatibility, end to end: synthetic extensions in both
//! bundle shapes, served from recorded fixtures (no network).

use std::{path::Path, sync::Arc, time::Duration};

use screentone_core::{
    Error,
    compat::v08::{LoadOptions, V08Source},
    net::{HttpClient, ReplayClient},
    runtime::HostConfig,
    source::{Capabilities, ContentRating, Cursor, SearchQuery, Source, Tag},
    state::{MemoryStore, Scope, StateStore},
};
use serde_json::{Value, json};

const ESBUILD: &str = include_str!("extensions/esbuild/source.js");
const BROWSERIFY: &str = include_str!("extensions/browserify/source.js");
const UA: &str = "screentone-test/1.0";

fn fixture(name: &str) -> Arc<ReplayClient> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    Arc::new(ReplayClient::from_file(&path).unwrap())
}

fn config() -> HostConfig {
    HostConfig {
        user_agent: UA.into(),
        ..HostConfig::default()
    }
}

async fn load(
    bundle: &str,
    id: Option<&str>,
    http: Arc<ReplayClient>,
    state: Arc<MemoryStore>,
    config: HostConfig,
) -> V08Source {
    let http: Arc<dyn HttpClient> = http;
    let state: Arc<dyn StateStore> = state;
    V08Source::load(
        bundle,
        id,
        LoadOptions {
            config,
            http,
            state,
        },
    )
    .await
    .unwrap()
}

async fn site() -> (V08Source, Arc<ReplayClient>) {
    let http = fixture("example.test.json");
    let source = load(
        ESBUILD,
        Some("TestSource"),
        http.clone(),
        Arc::new(MemoryStore::new()),
        config(),
    )
    .await;
    (source, http)
}

async fn tracker() -> (V08Source, Arc<ReplayClient>, Arc<MemoryStore>) {
    let http = fixture("tracker.test.json");
    let state = Arc::new(MemoryStore::new());
    let source = load(
        BROWSERIFY,
        Some("TestTracker"),
        http.clone(),
        state.clone(),
        config(),
    )
    .await;
    (source, http, state)
}

// ---- loading ------------------------------------------------------------------

#[tokio::test]
async fn loads_esbuild_bundle() {
    let (source, _) = site().await;
    let m = source.meta();
    assert_eq!(m.id, "TestSource");
    assert_eq!(m.name, "Test Source");
    assert_eq!(m.version, "1.2.3");
    assert_eq!(m.content_rating, ContentRating::Mature);
    assert_eq!(m.intents, 21);
    assert_eq!(m.badges[0].text, "Test");
    assert_eq!(
        m.author_website.as_deref(),
        Some("https://example.test/author")
    );
    assert_eq!(
        m.capabilities,
        Capabilities {
            chapters: true,
            home_sections: true,
            search_tags: true,
            search_fields: true,
            tag_exclusion: true,
            cloudflare_bypass: true,
            source_menu: false,
            tracking: false,
            share_url: true,
        }
    );
}

#[tokio::test]
async fn loads_browserify_bundle() {
    let (source, _, _) = tracker().await;
    let m = source.meta();
    assert_eq!(m.id, "TestTracker");
    assert_eq!(m.intents, 34);
    assert!(m.capabilities.tracking);
    assert!(m.capabilities.source_menu);
    assert!(!m.capabilities.chapters);
}

#[tokio::test]
async fn discovers_source_id_when_not_given() {
    let source = load(
        ESBUILD,
        None,
        fixture("example.test.json"),
        Arc::new(MemoryStore::new()),
        config(),
    )
    .await;
    assert_eq!(source.meta().id, "TestSource");
}

#[tokio::test]
async fn rejects_wrong_source_id_and_non_bundles() {
    let opts = || LoadOptions {
        config: config(),
        http: fixture("example.test.json") as Arc<dyn HttpClient>,
        state: Arc::new(MemoryStore::new()) as Arc<dyn StateStore>,
    };
    let err = V08Source::load(ESBUILD, Some("Other"), opts())
        .await
        .err()
        .unwrap();
    assert!(
        matches!(err, Error::Load(ref m) if m.contains("TestSource")),
        "{err}"
    );
    let err = V08Source::load("var x = 1;", None, opts())
        .await
        .err()
        .unwrap();
    assert!(
        matches!(err, Error::Load(ref m) if m.contains("Sources")),
        "{err}"
    );
    let err = V08Source::load("this.Sources = {", None, opts())
        .await
        .err()
        .unwrap();
    assert!(matches!(err, Error::Load(_)), "{err}");
}

// ---- content -------------------------------------------------------------------

#[tokio::test]
async fn manga_details() {
    let (source, _) = site().await;
    let m = source.manga_details("m1").await.unwrap();
    assert_eq!(m.id, "m1");
    assert_eq!(m.titles, ["One", "Uno", "Ichi"]);
    // `new URL(path, base)` resolved by the host's URL implementation.
    assert_eq!(m.image, "https://example.test/covers/m1.jpg");
    // Intl compact formatting and BigInt.
    assert_eq!(
        m.description,
        "A test manga (765.1K views, big id 9007199254740994)"
    );
    assert_eq!(m.rating, Some(4.5));
    assert_eq!(
        m.tags[0]
            .tags
            .iter()
            .map(|t| t.label.as_str())
            .collect::<Vec<_>>(),
        ["ACTION", "DRAMA"]
    );
    assert_eq!(
        source.share_url("m1").await.unwrap().as_deref(),
        Some("https://example.test/manga/m1")
    );
}

#[tokio::test]
async fn chapters_and_pages() {
    let (source, _) = site().await;
    let chapters = source.chapters("m1").await.unwrap();
    assert_eq!(chapters.len(), 2);
    assert_eq!(chapters[0].id, "2");
    assert_eq!(chapters[0].number, 2.5);
    assert_eq!(
        chapters[0].published.as_deref(),
        Some("2026-11-01T00:00:00.000Z")
    );
    assert_eq!(chapters[0].language.as_deref(), Some("🇬🇧"));
    // `new Date("not a date")` serialises to null.
    assert_eq!(chapters[1].published, None);
    assert_eq!(chapters[1].sorting_index, Some(-1.0));

    let pages = source.pages("m1", "2").await.unwrap();
    // The trailing comma's empty entry is dropped.
    assert_eq!(
        pages,
        [
            "https://cdn.example.test/m1/2/1.jpg",
            "https://cdn.example.test/m1/2/2.jpg"
        ]
    );
}

#[tokio::test]
async fn home_sections_stream_in_order() {
    let (source, _) = site().await;
    let mut seen = Vec::new();
    source
        .home_sections(|s| seen.push((s.id, s.layout, s.items.len(), s.has_more)))
        .await
        .unwrap();
    assert_eq!(
        seen,
        [
            ("featured".to_owned(), "featured".to_owned(), 0, false),
            ("featured".to_owned(), "featured".to_owned(), 1, false),
            ("latest".to_owned(), "singleRowNormal".to_owned(), 1, true),
        ]
    );
}

#[tokio::test]
async fn view_more_pages_until_done() {
    let (source, _) = site().await;
    let first = source.view_more("latest", None).await.unwrap();
    assert_eq!(first.items[0].id, "m2");
    assert_eq!(first.next, Some(Cursor(json!({ "page": 2 }))));
    let second = source
        .view_more("latest", first.next.as_ref())
        .await
        .unwrap();
    assert_eq!(second.items[0].id, "m3");
    assert_eq!(second.next, None);

    let err = source.view_more("nope", None).await.unwrap_err();
    assert!(
        matches!(err, Error::Extension { ref message, .. } if message == "Invalid homeSectionId | nope"),
        "{err}"
    );
}

#[tokio::test]
async fn search_round_trips_object_cursor() {
    let (source, _) = site().await;
    let q = SearchQuery::title("one");
    let first = source.search(&q, None).await.unwrap();
    assert_eq!(first.items[0].subtitle.as_deref(), Some("Ch. 2.5"));
    let cursor = first.next.clone().unwrap();
    assert_eq!(cursor.0, json!({ "page": 2, "seen": 1 }));
    let second = source.search(&q, Some(&cursor)).await.unwrap();
    assert_eq!(second.items[0].title, "One More");
    assert!(second.next.is_none());
}

#[tokio::test]
async fn search_passes_tags_and_fields() {
    let (source, http) = site().await;
    let mut q = SearchQuery::title("one piece");
    q.included_tags = vec![
        Tag {
            id: "action".into(),
            label: "Action".into(),
        },
        Tag {
            id: "drama".into(),
            label: "Drama".into(),
        },
    ];
    q.parameters.insert("min_chapters".into(), json!("5"));
    let page = source.search(&q, None).await.unwrap();
    assert_eq!(page.items[0].id, "op");
    assert_eq!(
        http.requests().last().unwrap().url,
        "https://example.test/api/search?q=one+piece&tag=action&tag=drama&min=5&page=1"
    );
}

#[tokio::test]
async fn non_2xx_resolves_with_status() {
    let (source, _) = site().await;
    // The source handles 404 itself and returns no results.
    let page = source
        .search(&SearchQuery::title("missing"), None)
        .await
        .unwrap();
    assert!(page.items.is_empty());
}

#[tokio::test]
async fn tags_and_fields_with_concurrent_requests() {
    let (source, http) = site().await;
    let tags = source.search_tags().await.unwrap();
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[0].tags[1].label, "Drama");
    assert_eq!(tags[1].tags[0].id, "ongoing");
    assert_eq!(http.requests().len(), 2);
    let fields = source.search_fields().await.unwrap();
    assert_eq!(fields[0].id, "min_chapters");
}

#[tokio::test]
async fn interceptor_sets_headers() {
    let (source, http) = site().await;
    source.manga_details("m1").await.unwrap();
    let req = &http.requests()[0];
    assert_eq!(req.header("referer"), Some("https://example.test/"));
    // getDefaultUserAgent() returns the host's configured UA.
    assert_eq!(req.header("user-agent"), Some(UA));
    // Browser-like defaults (some Cloudflare rules challenge `*/*`).
    assert!(req.header("accept").unwrap().starts_with("text/html"));
    assert_eq!(req.header("accept-language"), Some("en-US,en;q=0.9"));
}

#[tokio::test]
async fn images_go_through_the_interceptor() {
    let (source, http) = site().await;
    let res = source
        .fetch_image("https://cdn.example.test/m1/2/1.jpg")
        .await
        .unwrap();
    assert_eq!(res.status, 200);
    assert_eq!(
        screentone_core::images::sniff(&res.body),
        Some("image/jpeg")
    );
    let req = &http.requests()[0];
    assert_eq!(req.header("referer"), Some("https://example.test/"));
    assert_eq!(req.header("user-agent"), Some(UA));
    assert!(req.header("accept").unwrap().starts_with("image/"));
}

#[tokio::test]
async fn throwing_interceptor_rejects_the_call() {
    let (source, _) = site().await;
    let err = source.manga_details("throws").await.unwrap_err();
    assert!(
        matches!(err, Error::Extension { ref message, .. } if message == "interceptor rejected https://example.test/api/manga/throws"),
        "{err}"
    );
}

#[tokio::test]
async fn cloudflare_challenge_is_reported() {
    let (source, _) = site().await;
    let err = source.manga_details("blocked").await.unwrap_err();
    match err {
        Error::Cloudflare { url, message } => {
            assert_eq!(url, "https://example.test/api/manga/blocked");
            assert!(message.starts_with("CLOUDFLARE BYPASS ERROR"), "{message}");
        }
        other => panic!("expected Cloudflare, got {other:?}"),
    }
    let bypass = source.cloudflare_bypass_request().await.unwrap().unwrap();
    assert_eq!(bypass.url, "https://example.test");
    assert_eq!(bypass.header("user-agent"), Some(UA));
}

#[tokio::test]
async fn unrecorded_request_fails_cleanly() {
    let (source, _) = site().await;
    let err = source.chapters("unknown").await.unwrap_err();
    assert!(
        matches!(err, Error::Extension { ref message, .. } if message.contains("no recorded response")),
        "{err}"
    );
}

#[tokio::test]
async fn unsupported_capability() {
    let (source, _, _) = tracker().await;
    let err = source.chapters("1").await.unwrap_err();
    assert!(
        matches!(
            err,
            Error::Unsupported {
                capability: "chapters",
                ..
            }
        ),
        "{err}"
    );
    // Optional lists are just empty.
    assert!(source.search_tags().await.unwrap().is_empty());
}

// ---- trackers / request manager / state ------------------------------------------------

#[tokio::test]
async fn string_cursor_round_trips() {
    let (source, _, _) = tracker().await;
    let first = source
        .search(&SearchQuery::title("berserk"), None)
        .await
        .unwrap();
    assert_eq!(first.items[0].id, "1");
    let cursor = first.next.clone().unwrap();
    assert_eq!(
        cursor.0,
        json!("https://tracker.test/api/search?q=berserk&offset=1")
    );
    let second = source
        .search(&SearchQuery::title("berserk"), Some(&cursor))
        .await
        .unwrap();
    assert_eq!(second.items[0].title, "Berserk Max");
    assert!(second.next.is_none());
}

#[tokio::test]
async fn object_body_is_sent_as_json() {
    let (source, http, _) = tracker().await;
    let m = source.manga_details("30002").await.unwrap();
    assert_eq!(m.titles, ["Berserk"]);
    let req = &http.requests()[0];
    assert_eq!(req.method, "POST");
    assert_eq!(req.header("content-type"), Some("application/json"));
    // No HTML `accept` forced onto API POSTs.
    assert_eq!(req.header("accept"), None);
    let body: Value = serde_json::from_slice(req.body.as_ref().unwrap()).unwrap();
    assert_eq!(body["variables"]["id"], 30002);
}

#[tokio::test]
async fn state_and_keychain() {
    let (source, _, state) = tracker().await;
    let prefs = source
        .call_json(
            "testLogin",
            &[json!({ "access": "a1", "refresh": "r1", "expires": 9e15 })],
        )
        .await
        .unwrap();
    assert_eq!(
        prefs,
        json!({ "lists": ["reading", "completed"], "nsfw": true })
    );
    // Stored per source and scope, as JSON.
    let token: Value =
        serde_json::from_str(&state.get("TestTracker", Scope::Keychain, "token").unwrap()).unwrap();
    assert_eq!(token["access"], "a1");
    assert!(state.get("TestTracker", Scope::State, "token").is_none());

    let s = source.call_json("testState", &[]).await.unwrap();
    assert_eq!(s["token"]["refresh"], "r1");
    assert_eq!(s["missing"], true);

    // Storing `undefined` deletes.
    source.call_json("getSourceMenu", &[]).await.unwrap();
    assert!(state.get("TestTracker", Scope::Keychain, "token").is_some());
}

#[tokio::test]
async fn reentrant_interceptor_refreshes_token() {
    let (source, http, state) = tracker().await;
    // An expired token: the interceptor refreshes it through a second request
    // manager before letting the original request through.
    state.set(
        "TestTracker",
        Scope::Keychain,
        "token",
        json!({ "access": "a1", "refresh": "r1", "expires": 0 }).to_string(),
    );
    let progress = source
        .call_json("getMangaProgress", &[json!("6")])
        .await
        .unwrap();
    assert_eq!(progress["lastReadChapterNumber"], 12);
    assert_eq!(progress["trackedListName"], "reading");

    let requests = http.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].url, "https://tracker.test/api/token");
    assert_eq!(
        requests[0].body.as_deref(),
        Some(&b"grant_type=refresh_token&refresh_token=r1"[..])
    );
    assert_eq!(requests[1].header("authorization"), Some("Bearer a2"));
    let token: Value =
        serde_json::from_str(&state.get("TestTracker", Scope::Keychain, "token").unwrap()).unwrap();
    assert_eq!(token["refresh"], "r2");
}

#[tokio::test]
async fn put_form_body_and_error_statuses() {
    let (source, http, state) = tracker().await;
    assert_eq!(
        source
            .call_json("saveProgress", &[json!("6"), json!(13)])
            .await
            .unwrap(),
        json!(200)
    );
    let req = http.requests().pop().unwrap();
    assert_eq!(req.method, "PUT");
    assert_eq!(req.body.as_deref(), Some(&b"chapter=13&status=reading"[..]));

    // 404 → the source returns undefined (null over the boundary).
    assert_eq!(
        source
            .call_json("getMangaProgress", &[json!("5")])
            .await
            .unwrap(),
        Value::Null
    );
    // 401 → interceptResponse records it in state (the call itself resolves).
    source
        .call_json("getMangaProgress", &[json!("7")])
        .await
        .unwrap();
    assert_eq!(
        state
            .get("TestTracker", Scope::State, "lastError")
            .as_deref(),
        Some("\"unauthorized\"")
    );
}

#[tokio::test]
async fn dui_objects_cross_the_boundary_without_functions() {
    let (source, _, _) = tracker().await;
    let menu = source.call_json("getSourceMenu", &[]).await.unwrap();
    assert_eq!(menu["id"], "sourceMenu");
    assert_eq!(menu["header"], "Source Menu");
    assert_eq!(menu["__dui"], "section");
}

// ---- host behaviour ------------------------------------------------------------------

#[tokio::test]
async fn environment_polyfills() {
    let (source, _) = site().await;
    let env = source.call_json("testEnv", &[]).await.unwrap();
    assert_eq!(env["decodeTable"], "screentone");
    assert_eq!(
        env["href"],
        "https://user:pw@example.test:8080/a/b?x=1&y=two&z=3+4#frag"
    );
    assert_eq!(env["host"], "example.test:8080");
    assert_eq!(env["port"], "8080");
    assert_eq!(env["search"], "?x=1&y=two&z=3+4");
    assert_eq!(env["rel"], "https://example.test/a/c?q");
    assert_eq!(env["invalid"], "TypeError");
    assert_eq!(env["params"], json!(["1", "2", "k=v+w"]));
    assert_eq!(
        env["compact"],
        json!(["999", "1.2K", "12.3K", "765.1K", "1.5M", "2B"])
    );
    assert_eq!(env["grouped"], "1,234,567.891");
    assert_eq!(env["order"], json!(["fast", "slow"]));
    assert_eq!(env["utf8"], json!([195, 169, 226, 156, 147]));
    assert_eq!(env["roundTrip"], "héllo ✓");
    // No network or module access outside the shim.
    assert_eq!(env["hasFetch"], "undefined");
    assert_eq!(env["hasRequire"], "undefined");
}

#[tokio::test]
async fn calls_interleave() {
    let (source, _) = site().await;
    let source = Arc::new(source);
    let start = std::time::Instant::now();
    let args = [json!(300)];
    let (a, b) = tokio::join!(
        source.call_json("testSlow", &args),
        source.call_json("testSlow", &args)
    );
    assert_eq!(a.unwrap(), json!(300));
    assert_eq!(b.unwrap(), json!(300));
    // Both waits overlapped instead of running one after the other.
    assert!(
        start.elapsed() < Duration::from_millis(550),
        "{:?}",
        start.elapsed()
    );
}

#[tokio::test]
async fn call_timeout() {
    let config = HostConfig {
        call_timeout: Duration::from_millis(200),
        ..config()
    };
    let source = load(
        ESBUILD,
        Some("TestSource"),
        fixture("example.test.json"),
        Arc::new(MemoryStore::new()),
        config,
    )
    .await;
    let err = source.call_json("testHang", &[]).await.unwrap_err();
    assert!(matches!(err, Error::Timeout { .. }), "{err}");
    // The source still works afterwards.
    assert!(source.manga_details("m1").await.is_ok());
}

#[tokio::test]
async fn infinite_loop_is_interrupted() {
    let config = HostConfig {
        cpu_limit: Duration::from_millis(300),
        call_timeout: Duration::from_secs(10),
        ..config()
    };
    let source = load(
        ESBUILD,
        Some("TestSource"),
        fixture("example.test.json"),
        Arc::new(MemoryStore::new()),
        config,
    )
    .await;
    let start = std::time::Instant::now();
    let err = source.call_json("testSpin", &[]).await.unwrap_err();
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    assert!(
        matches!(err, Error::Extension { ref message, .. } if message.contains("ran too long")),
        "{err}"
    );
    // The runtime is free again and the source keeps working.
    assert!(source.manga_details("m1").await.is_ok());
}

async fn small_heap(limit_mib: usize) -> V08Source {
    let config = HostConfig {
        memory_limit: limit_mib << 20,
        ..config()
    };
    load(
        ESBUILD,
        Some("TestSource"),
        fixture("example.test.json"),
        Arc::new(MemoryStore::new()),
        config,
    )
    .await
}

fn is_oom(err: &Error) -> bool {
    matches!(err, Error::Engine(m) if m.contains("ran out of memory"))
}

/// QuickJS often throws a bare `null` when it can't even allocate its own
/// "out of memory" error; which allocation patterns do that varies by
/// platform. The host must report out-of-memory either way.
#[tokio::test]
async fn memory_limit_in_scripts() {
    for limit in [8, 16, 32] {
        let source = small_heap(limit).await;
        for size in [1, 7, 64, 100, 1000, 1024, 4096, 65536] {
            let code = format!(
                "(() => {{ const a = []; for (;;) a.push('x'.repeat({size}) + a.length); }})()"
            );
            let err = source.host().eval("hog.js", &code).await.unwrap_err();
            assert!(is_oom(&err), "limit {limit} MiB, size {size}: {err}");
        }
        // Memory is released again afterwards.
        assert!(source.manga_details("m1").await.is_ok());
    }
}

#[tokio::test]
async fn memory_limit_in_calls() {
    let source = small_heap(16).await;
    let err = source
        .call_json("testHog", &[json!(false)])
        .await
        .unwrap_err();
    assert!(is_oom(&err), "{err}");
    assert!(source.manga_details("m1").await.is_ok());

    // The memory stays reachable. Later calls may or may not find room, but
    // must either work or fail promptly with out-of-memory, never hang until
    // the call timeout.
    let start = std::time::Instant::now();
    let err = source
        .call_json("testHog", &[json!(true)])
        .await
        .unwrap_err();
    assert!(is_oom(&err), "{err}");
    for _ in 0..3 {
        if let Err(err) = source.manga_details("m1").await {
            assert!(is_oom(&err), "{err}");
        }
    }
    assert!(
        start.elapsed() < Duration::from_secs(10),
        "{:?}",
        start.elapsed()
    );
}
