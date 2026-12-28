//! screentone-cli: run Paperback 0.8 extensions from the terminal.

use std::{path::PathBuf, sync::Arc, time::Instant};

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use screentone_core::{
    compat::{AnySource, LoadOptions},
    library::{KeySource, Library},
    net::{Fixture, HttpClient, LiveClient, LiveClientConfig, Recorder, ReplayClient},
    repo::{self, InstalledSource, RepoUrl, SourceStore},
    runtime::HostConfig,
    source::{Cursor, SearchQuery, Source, Tag},
    state::StateStore,
};

#[derive(Parser)]
#[command(
    name = "screentone-cli",
    version,
    about = "Run Paperback 0.8 and 0.9 extensions from the terminal"
)]
struct Cli {
    #[command(flatten)]
    load: LoadArgs,

    /// Print results as JSON instead of a summary.
    #[arg(long, global = true)]
    json: bool,

    /// Record every HTTP exchange to this fixture file.
    #[arg(long, global = true, value_name = "FILE", conflicts_with = "replay")]
    record: Option<PathBuf>,

    /// Serve HTTP from this fixture file instead of the network.
    #[arg(long, global = true, value_name = "FILE")]
    replay: Option<PathBuf>,

    /// Keep extension state and cookies in this directory (default: the
    /// platform data directory).
    #[arg(long, global = true, value_name = "DIR")]
    data_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct LoadArgs {
    /// Extension repo URL (the folder that contains versioning.json).
    #[arg(long, global = true, value_name = "URL")]
    repo: Option<String>,

    /// Source id inside the repo (or inside the bundle, with --bundle).
    #[arg(long, short, global = true, value_name = "ID")]
    source: Option<String>,

    /// Load a local source.js instead of downloading it from a repo.
    #[arg(long, global = true, value_name = "FILE", conflicts_with = "repo")]
    bundle: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// List the sources in a repo.
    Repo,
    /// Install (or update) --source from --repo into the data directory
    /// (the same layout the app uses).
    Install,
    /// List installed sources.
    Installed,
    /// Show a source's info and capabilities.
    Info,
    /// Search by title.
    Search {
        query: Option<String>,
        /// Include a tag (repeatable). Use the ids printed by `tags`.
        #[arg(long = "tag", value_name = "ID")]
        tags: Vec<String>,
        /// A search field value, as id=value (repeatable).
        #[arg(long = "field", value_name = "ID=VALUE")]
        fields: Vec<String>,
        /// Resume from a cursor printed by a previous page (JSON).
        #[arg(long)]
        cursor: Option<String>,
        /// Fetch this many pages.
        #[arg(long, default_value_t = 1)]
        pages: usize,
    },
    /// Home page sections.
    Home,
    /// More items for a home section.
    ViewMore {
        section: String,
        #[arg(long)]
        cursor: Option<String>,
        #[arg(long, default_value_t = 1)]
        pages: usize,
    },
    /// Search tags and search fields.
    Tags,
    /// Manga details.
    Details { manga: String },
    /// Chapter list.
    Chapters { manga: String },
    /// Page image URLs of a chapter.
    Pages { manga: String, chapter: String },
    /// The request to open in a browser to pass a Cloudflare challenge.
    Cloudflare,
    /// The source's settings menu, as JSON.
    Menu {
        /// Open this navigation button of the menu instead.
        #[arg(long)]
        open: Option<String>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("SCREENTONE_LOG")
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,extension=info")),
        )
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let data_dir = match &cli.data_dir {
        Some(d) => d.clone(),
        None => directories::ProjectDirs::from("", "", "screentone")
            .context("no home directory to keep data in; pass --data-dir")?
            .data_dir()
            .join("cli"),
    };

    let mut live = None;
    let mut recorder = None;
    let http: Arc<dyn HttpClient> = if let Some(path) = &cli.replay {
        Arc::new(
            ReplayClient::from_file(path).with_context(|| format!("loading {}", path.display()))?,
        )
    } else {
        let client = Arc::new(LiveClient::new(LiveClientConfig {
            cookie_file: Some(data_dir.join("cookies.json")),
        })?);
        live = Some(client.clone());
        if cli.record.is_some() {
            let r = Arc::new(Recorder::new(client));
            recorder = Some(r.clone());
            r
        } else {
            client
        }
    };

    let result = run(&cli, http, &data_dir).await;

    if let (Some(r), Some(path)) = (&recorder, &cli.record) {
        let fixture: Fixture = r.fixture();
        fixture
            .save(path)
            .with_context(|| format!("saving {}", path.display()))?;
        eprintln!(
            "recorded {} exchanges to {}",
            fixture.entries.len(),
            path.display()
        );
    }
    if let Some(live) = live
        && let Err(e) = live.save_cookies()
    {
        eprintln!("warning: could not save cookies: {e}");
    }
    result
}

async fn run(cli: &Cli, http: Arc<dyn HttpClient>, data_dir: &std::path::Path) -> Result<()> {
    if let Command::Repo = cli.command {
        let url = RepoUrl::parse(cli.load.repo.as_deref().context("--repo is required")?)?;
        let index = repo::fetch_index(http.as_ref(), &url).await?;
        if cli.json {
            return print_json(&index);
        }
        for s in &index.sources {
            let badges: Vec<_> = s.tags.iter().map(|t| t.text.as_str()).collect();
            println!(
                "{:<20} {:<10} {:<8} {}{}",
                s.id,
                s.version,
                s.content_rating.as_deref().unwrap_or("-"),
                s.name,
                if badges.is_empty() {
                    String::new()
                } else {
                    format!("  [{}]", badges.join(", "))
                }
            );
        }
        return Ok(());
    }

    if let Command::Install = cli.command {
        let url = RepoUrl::parse(cli.load.repo.as_deref().context("--repo is required")?)?;
        let id = cli.load.source.as_deref().context("--source is required")?;
        let index = repo::fetch_index(http.as_ref(), &url).await?;
        let entry = index
            .sources
            .iter()
            .find(|s| s.id == id)
            .with_context(|| format!("{id} is not in {}", url.as_str()))?;
        let store = SourceStore::open(data_dir.join("sources"))?;
        store.add_repo(&url)?;
        let installed = store.install(http.as_ref(), &url, entry).await?;
        println!("installed {} {}", installed.name, installed.version);
        return Ok(());
    }
    if let Command::Installed = cli.command {
        let store = SourceStore::open(data_dir.join("sources"))?;
        if cli.json {
            return print_json(&store.list());
        }
        for s in store.list() {
            println!("{:<20} {:<10} {}  ({})", s.id, s.version, s.name, s.repo);
        }
        return Ok(());
    }

    let source = load(cli, http, data_dir).await?;
    let json = cli.json;
    match &cli.command {
        Command::Repo | Command::Install | Command::Installed => unreachable!(),
        Command::Info => {
            if json {
                return print_json(source.meta());
            }
            let m = source.meta();
            println!(
                "{} {} by {} ({:?})",
                m.name, m.version, m.author, m.content_rating
            );
            println!("{}", m.description);
            println!("site: {}", m.website_base_url);
            println!("intents: {}  capabilities: {:?}", m.intents, m.capabilities);
            println!(
                "memory: {:.1} MiB",
                source.host().memory_usage().await as f64 / 1048576.0
            );
        }
        Command::Search {
            query,
            tags,
            fields,
            cursor,
            pages,
        } => {
            let mut q = SearchQuery {
                title: query.clone(),
                ..SearchQuery::default()
            };
            q.included_tags = tags
                .iter()
                .map(|id| Tag {
                    id: id.clone(),
                    label: id.clone(),
                })
                .collect();
            for f in fields {
                let (k, v) = f
                    .split_once('=')
                    .with_context(|| format!("--field {f:?}: expected id=value"))?;
                q.parameters
                    .insert(k.to_owned(), serde_json::Value::String(v.to_owned()));
            }
            let mut cursor = parse_cursor(cursor.as_deref())?;
            for page in 0..*pages {
                let t = Instant::now();
                let result = source.search(&q, cursor.as_ref()).await?;
                if json {
                    print_json(&result)?;
                } else {
                    eprintln!(
                        "page {} ({} results, {} ms)",
                        page + 1,
                        result.items.len(),
                        t.elapsed().as_millis()
                    );
                    print_tiles(&result.items);
                    print_cursor(result.next.as_ref());
                }
                if result.items.is_empty() || result.next.is_none() {
                    break;
                }
                cursor = result.next;
            }
        }
        Command::Home => {
            let t = Instant::now();
            let mut sections = Vec::new();
            source
                .home_sections(|s| {
                    if !json {
                        println!(
                            "== {} [{}] ({} items{}) {}",
                            s.title,
                            s.id,
                            s.items.len(),
                            if s.has_more { ", more" } else { "" },
                            s.layout
                        );
                        print_tiles(&s.items[..s.items.len().min(5)]);
                    }
                    sections.push(s);
                })
                .await?;
            if json {
                print_json(&sections)?;
            } else {
                eprintln!(
                    "{} sections in {} ms",
                    sections.len(),
                    t.elapsed().as_millis()
                );
            }
        }
        Command::ViewMore {
            section,
            cursor,
            pages,
        } => {
            let mut cursor = parse_cursor(cursor.as_deref())?;
            for _ in 0..*pages {
                let result = source.view_more(section, cursor.as_ref()).await?;
                if json {
                    print_json(&result)?
                } else {
                    print_tiles(&result.items);
                    print_cursor(result.next.as_ref())
                }
                if result.items.is_empty() || result.next.is_none() {
                    break;
                }
                cursor = result.next;
            }
        }
        Command::Tags => {
            let tags = source.search_tags().await?;
            let fields = source.search_fields().await?;
            if json {
                return print_json(&serde_json::json!({ "tags": tags, "fields": fields }));
            }
            for s in &tags {
                let sample: Vec<_> = s
                    .tags
                    .iter()
                    .take(8)
                    .map(|t| format!("{}={}", t.id, t.label))
                    .collect();
                println!(
                    "{} [{}] ({}): {}{}",
                    s.label,
                    s.id,
                    s.tags.len(),
                    sample.join(", "),
                    if s.tags.len() > 8 { ", …" } else { "" }
                );
            }
            for f in &fields {
                println!("field {} \"{}\" ({})", f.id, f.name, f.placeholder);
            }
        }
        Command::Details { manga } => {
            let m = source.manga_details(manga).await?;
            if json {
                return print_json(&m);
            }
            println!("{}", m.titles.first().map_or("(untitled)", String::as_str));
            if m.titles.len() > 1 {
                println!("also: {}", m.titles[1..].join(" / "));
            }
            println!(
                "status: {}  author: {}  artist: {}",
                m.status,
                m.author.as_deref().unwrap_or("-"),
                m.artist.as_deref().unwrap_or("-")
            );
            println!("cover: {}", m.image);
            for s in &m.tags {
                println!(
                    "{}: {}",
                    s.label,
                    s.tags
                        .iter()
                        .map(|t| t.label.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
            println!("\n{}", m.description);
            if let Some(url) = source.share_url(manga).await? {
                println!("\n{url}");
            }
        }
        Command::Chapters { manga } => {
            let chapters = source.chapters(manga).await?;
            if json {
                return print_json(&chapters);
            }
            for c in &chapters {
                println!(
                    "{:<24} {:>7} {:<40} {}",
                    c.id,
                    c.number,
                    truncate(&c.name, 40),
                    c.published.as_deref().unwrap_or("-")
                );
            }
            eprintln!("{} chapters", chapters.len());
        }
        Command::Pages { manga, chapter } => {
            let pages = source.pages(manga, chapter).await?;
            if json {
                return print_json(&pages);
            }
            for p in &pages {
                println!("{p}");
            }
            eprintln!("{} pages", pages.len());
        }
        Command::Cloudflare => match source.cloudflare_bypass_request().await? {
            Some(r) => print_json(&r)?,
            None => bail!(
                "{} doesn't provide a Cloudflare bypass request",
                source.meta().id
            ),
        },
        Command::Menu { open } => {
            let menu = source.source_menu().await?;
            match open {
                None => print_json(&menu)?,
                Some(row) => {
                    let form = source
                        .form_action(
                            menu.handle,
                            &screentone_core::form::FormAction::Open { row: row.clone() },
                        )
                        .await?;
                    print_json(&form)?
                }
            }
        }
    }
    Ok(())
}

async fn load(
    cli: &Cli,
    http: Arc<dyn HttpClient>,
    data_dir: &std::path::Path,
) -> Result<AnySource> {
    let (bundle, id, info) = match (&cli.load.bundle, &cli.load.repo) {
        (Some(path), _) => (
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?,
            cli.load.source.clone(),
            None,
        ),
        (None, Some(repo)) => {
            let url = RepoUrl::parse(repo)?;
            let id = cli
                .load
                .source
                .clone()
                .context("--source is required with --repo")?;
            let index = repo::fetch_index(http.as_ref(), &url).await?;
            let entry = index
                .sources
                .iter()
                .find(|s| s.id == id)
                .with_context(|| format!("{id} is not in {repo}"))?;
            let info = InstalledSource {
                id: entry.id.clone(),
                name: entry.name.clone(),
                version: entry.version.clone(),
                author: entry.author.clone(),
                description: entry.desc.clone(),
                repo: url.as_str().to_owned(),
                content_rating: entry.content_rating.clone(),
                website_base_url: entry.website_base_url.clone(),
                tags: entry.tags.clone(),
                intents: entry.intents,
                has_icon: false,
                language: entry.language.clone(),
                api: entry.api,
            };
            (
                repo::fetch_bundle(http.as_ref(), &url, &id, entry.api).await?,
                Some(id),
                Some(info),
            )
        }
        (None, None) => {
            // An installed source.
            let id = cli.load.source.clone().context(
                "pass --source ID (installed), --repo URL --source ID, or --bundle FILE",
            )?;
            let store = SourceStore::open(data_dir.join("sources"))?;
            (store.bundle(&id)?, Some(id.clone()), store.get(&id))
        }
    };
    let api = info
        .as_ref()
        .map_or_else(|| screentone_core::compat::detect(&bundle), |i| i.api);
    // The app's library database, so logins made in the app work here too.
    let state: Arc<dyn StateStore> = if cli.replay.is_some() {
        Arc::new(Library::in_memory()?)
    } else {
        let library = Library::open(
            &data_dir.join("library.db"),
            &KeySource::Keyring {
                fallback_file: data_dir.join("keychain.key"),
            },
        )?;
        library.import_state_file(&data_dir.join("state.json"))?;
        Arc::new(library)
    };
    let t = Instant::now();
    let source = AnySource::load(
        api,
        &bundle,
        id.as_deref(),
        info.as_ref(),
        LoadOptions {
            config: HostConfig::default(),
            http,
            state,
        },
    )
    .await?;
    tracing::debug!(
        "loaded {} (Paperback {}) in {} ms",
        source.meta().id,
        api.label(),
        t.elapsed().as_millis()
    );
    Ok(source)
}

fn parse_cursor(s: Option<&str>) -> Result<Option<Cursor>> {
    s.map(|s| {
        serde_json::from_str(s)
            .map(Cursor)
            .context("--cursor must be JSON")
    })
    .transpose()
}

fn print_tiles(items: &[screentone_core::source::MangaTile]) {
    for m in items {
        println!(
            "  {:<36} {}{}",
            truncate(&m.id, 36),
            m.title,
            m.subtitle
                .as_deref()
                .map(|s| format!("  — {s}"))
                .unwrap_or_default()
        );
    }
}

fn print_cursor(next: Option<&Cursor>) {
    if let Some(c) = next {
        eprintln!("next cursor: {}", c.0);
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_owned()
    } else {
        s.chars().take(n - 1).collect::<String>() + "…"
    }
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}
