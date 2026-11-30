//! Cloudflare bypass spike.
//!
//! 1. Load a Paperback 0.8 source and ask it for its bypass request.
//! 2. Probe that URL from reqwest (expect a challenge).
//! 3. Open it in a native webview (WebKitGTK / WebView2) and wait until the
//!    webview holds a `cf_clearance` cookie.
//! 4. Copy the webview's cookies and user agent into the shared reqwest jar
//!    and the source, then probe again and (optionally) run a real call.
//!
//! Run: `cargo run -- --manga <id>` (defaults to AsuraScans).

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, bail};
use clap::Parser;
use screentone_core::{
    compat::v08::{LoadOptions, V08Source},
    net::{HttpClient, HttpRequest, LiveClient, LiveClientConfig},
    repo::{RepoUrl, fetch_bundle},
    runtime::HostConfig,
    source::Source,
    state::{MemoryStore, StateStore},
};
use tao::{
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    platform::run_return::EventLoopExtRunReturn,
    window::WindowBuilder,
};
use wry::{WebContext, WebViewBuilder};

#[derive(Parser)]
struct Args {
    #[arg(
        long,
        default_value = "https://ivanmatthew.github.io/ivans-paperback-extensions/paperback-0.8"
    )]
    repo: String,
    #[arg(long, default_value = "AsuraScans")]
    source: String,
    /// Open this URL instead of the source's bypass request.
    #[arg(long)]
    url: Option<String>,
    /// A manga id to fetch details for after the bypass (e.g. `solo-leveling`).
    #[arg(long)]
    manga: Option<String>,
    /// Where to keep cookies, state and the webview profile.
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Give up after this many seconds.
    #[arg(long, default_value_t = 180)]
    timeout: u64,
    /// Read cookies with `cookies()` instead of `cookies_for_url()`.
    #[arg(long)]
    all_cookies: bool,
}

struct Solved {
    user_agent: String,
    cookies: Vec<wry::cookie::Cookie<'static>>,
    elapsed: Duration,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let data_dir = args
        .data_dir
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("screentone-cf-spike"));
    std::fs::create_dir_all(&data_dir)?;
    println!("data dir: {}", data_dir.display());

    let rt = tokio::runtime::Runtime::new()?;
    let live = Arc::new(LiveClient::new(LiveClientConfig {
        cookie_file: Some(data_dir.join("cookies.json")),
    })?);
    let http: Arc<dyn HttpClient> = live.clone();
    let state: Arc<dyn StateStore> = Arc::new(MemoryStore::with_file(data_dir.join("state.json"))?);

    let source = rt.block_on(async {
        let repo = RepoUrl::parse(&args.repo)?;
        let bundle = fetch_bundle(http.as_ref(), &repo, &args.source).await?;
        V08Source::load(
            &bundle,
            Some(&args.source),
            LoadOptions {
                config: HostConfig::default(),
                http: http.clone(),
                state,
            },
        )
        .await
        .context("loading source")
    })?;
    println!("loaded {} {}", source.meta().name, source.meta().version);

    let target = match &args.url {
        Some(u) => u.clone(),
        None => match rt.block_on(source.cloudflare_bypass_request())? {
            Some(req) => req.url,
            None => source.meta().website_base_url.clone(),
        },
    };
    println!("bypass url: {target}");

    let before = rt.block_on(probe(http.as_ref(), &target, None))?;
    println!("[before] reqwest: HTTP {} challenge={}", before.0, before.1);
    if let Some(id) = &args.manga
        && report_details(&rt, &source, id, "before")
    {
        println!("(not blocked before the bypass; the webview step is still exercised)");
    }

    let solved = solve_in_webview(
        &target,
        &data_dir.join("webview"),
        Duration::from_secs(args.timeout),
        args.all_cookies,
    )?;
    println!("webview solved in {:.1}s", solved.elapsed.as_secs_f64());
    println!("webview UA: {}", solved.user_agent);
    for c in &solved.cookies {
        println!(
            "  cookie {} (domain {:?}, http_only {:?})",
            c.name(),
            c.domain(),
            c.http_only()
        );
    }

    // Hand the cookies and UA to the Rust side.
    let url = url::Url::parse(&target)?;
    {
        let mut jar = live.cookies().lock().unwrap();
        for c in &solved.cookies {
            let raw = cookie_store::RawCookie::parse(c.to_string())
                .context("re-parsing webview cookie")?;
            if let Err(e) = jar.insert_raw(&raw, &url) {
                println!("  could not import {}: {e}", c.name());
            }
        }
    }
    source.host().set_user_agent(solved.user_agent.clone());

    let after = rt.block_on(probe(http.as_ref(), &target, Some(&solved.user_agent)))?;
    println!("[after]  reqwest: HTTP {} challenge={}", after.0, after.1);
    let mismatched = rt.block_on(probe(http.as_ref(), &target, None))?;
    println!(
        "[after, default UA] reqwest: HTTP {} challenge={}",
        mismatched.0, mismatched.1
    );
    let details_ok = args
        .manga
        .as_ref()
        .is_none_or(|id| report_details(&rt, &source, id, "after"));
    live.save_cookies()?;

    if !details_ok {
        bail!("FAIL: the source is still blocked after importing the webview's cookies and UA");
    }
    if after.1 {
        bail!("FAIL: still challenged after importing the webview's cookies");
    }
    println!("PASS");
    Ok(())
}

async fn probe(http: &dyn HttpClient, url: &str, ua: Option<&str>) -> anyhow::Result<(u16, bool)> {
    let mut req = HttpRequest::get(url);
    req.set_header(
        "user-agent",
        ua.unwrap_or(screentone_core::net::DEFAULT_USER_AGENT),
    );
    req.set_header(
        "accept",
        "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
    );
    let res = http.execute(req, Duration::from_secs(30)).await?;
    Ok((res.status, res.is_cloudflare_challenge()))
}

fn report_details(rt: &tokio::runtime::Runtime, source: &V08Source, id: &str, when: &str) -> bool {
    match rt.block_on(source.manga_details(id)) {
        Ok(m) => {
            println!("[{when}] details: {:?}", m.titles.first());
            true
        }
        Err(e) => {
            println!("[{when}] details failed: {e}");
            false
        }
    }
}

fn solve_in_webview(
    url: &str,
    profile: &std::path::Path,
    timeout: Duration,
    all_cookies: bool,
) -> anyhow::Result<Solved> {
    let mut event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title("screentone — Cloudflare check")
        .with_inner_size(tao::dpi::LogicalSize::new(900.0, 700.0))
        .build(&event_loop)?;

    let mut context = WebContext::new(Some(profile.to_path_buf()));
    let builder = WebViewBuilder::new_with_web_context(&mut context).with_url(url);
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window)?;
    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().context("no GTK vbox")?)?
    };

    // [userAgent, title, href] as last reported by the page.
    let page: Arc<Mutex<Option<(String, String, String)>>> = Arc::default();
    let started = Instant::now();
    let mut result: Option<anyhow::Result<Solved>> = None;
    let mut last_title = String::new();

    event_loop.run_return(|event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(750));
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                result = Some(Err(anyhow::anyhow!("window closed before the check passed")));
                *control_flow = ControlFlow::Exit;
            }
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) => {
                let slot = page.clone();
                let _ = webview.evaluate_script_with_callback(
                    "JSON.stringify([navigator.userAgent, document.readyState === 'complete' ? document.title : '', location.href])",
                    move |v| {
                        // The callback gets the JSON of the result, i.e. a JSON string of our JSON.
                        let inner: Option<String> = serde_json::from_str(&v).ok();
                        *slot.lock().unwrap() = inner.and_then(|i| serde_json::from_str(&i).ok());
                    },
                );
                let snapshot = page.lock().unwrap().clone();
                if let Some((_, title, href)) = &snapshot
                    && *title != last_title
                {
                    println!("  page: {title:?} at {href}");
                    last_title = title.clone();
                }
                // Loaded, and not Cloudflare's interstitial.
                let past_challenge = snapshot.as_ref().is_some_and(|(_, title, _)| {
                    !title.is_empty() && !title.contains("Just a moment") && !title.contains("Attention Required")
                });
                let t = Instant::now();
                let cookies = if all_cookies { webview.cookies() } else { webview.cookies_for_url(url) };
                let took = t.elapsed();
                if took > Duration::from_millis(500) {
                    println!("  slow cookie read: {took:?}");
                }
                match cookies {
                    Ok(cookies) if past_challenge && cookies.iter().any(|c| c.name() == "cf_clearance") => {
                        let ua = snapshot.unwrap().0;
                        result = Some(Ok(Solved { user_agent: ua, cookies, elapsed: started.elapsed() }));
                        *control_flow = ControlFlow::Exit;
                    }
                    Ok(_) => {}
                    Err(e) => println!("  cookie read failed: {e}"),
                }
                if result.is_none() && started.elapsed() > timeout {
                    result = Some(Err(anyhow::anyhow!("no cf_clearance after {timeout:?}")));
                    *control_flow = ControlFlow::Exit;
                }
            }
            _ => {}
        }
    });
    drop(webview);
    drop(window);
    result.unwrap_or_else(|| Err(anyhow::anyhow!("event loop ended unexpectedly")))
}
