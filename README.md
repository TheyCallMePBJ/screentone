# screentone

A desktop manga/manhwa reader for **Linux and Windows** that runs
**Paperback 0.8 extensions**, so you can use existing extension repos instead
of maintaining a separate ecosystem of sources.

screentone ships with **no sources and no repos**. Users add the extension
repo URLs they want, the same way they would in Paperback.

## Goals

- Run unmodified Paperback **0.8** extensions (`@paperback/types` 0.8.x), both
  content sources and trackers (AniList, MyAnimeList, …)
- A fast, smooth reader for both paged manga and long-strip manhwa
- A local library with read progress, update checks and downloads
- First-class support for both Linux and Windows

## Non-goals (for now)

- Paperback 0.9+ extensions. That API (`@paperback/types` 1.0.0-alpha) is still
  in alpha. The design keeps room for it (see [Compatibility layers](#compatibility-layers)).
- Paperback 0.6/0.7 extensions (`paperback-extensions-common` 5.x). That's an
  older, different API.
- macOS. Tauri supports it, so it may come later, but it isn't tested.
- Bundling, recommending or hosting any sources or repos

## Architecture

```
┌──────────────── Frontend (Svelte 5 in a Tauri webview) ────────────────┐
│   Library · Browse/Search · Manga page · Reader · Repos · Settings     │
└──────────────▲────────────────────────────────────┬────────────────────┘
      commands │ (Tauri IPC)                        │ images via custom protocol
┌──────────────┴────────────────────────────────────▼────────────────────┐
│                         Rust backend (Tauri 2)                         │
│                                                                        │
│  Repo manager ──► Extension host ──► compat/v08 shim                   │
│  (index, install,   (one rquickjs      (globals, factories,            │
│   updates)           context/source)    request + state managers)      │
│                                │                                       │
│                                ▼                                       │
│                         Network layer ◄──── Cloudflare flow            │
│                     (reqwest, shared cookie   (webview window,         │
│                      jar, rate limits, cache)  cookie hand-off)        │
│                                                                        │
│  Library DB (SQLite) · Image cache · Downloads · Tracker queue         │
└────────────────────────────────────────────────────────────────────────┘
```

### Repo manager
- A user adds a repo URL. screentone fetches its index, lists the sources in
  it, and installs the ones the user picks.
- Checks installed sources for updates by comparing `version` (semver), and
  keeps the bundles on disk.
- 0.8 repo layout:
  ```
  <repo>/versioning.json            index: buildTime, builtWith, sources[]
  <repo>/<id>/source.js             the bundle
  <repo>/<id>/includes/icon.png     icon (the `icon` field is relative to includes/)
  ```
  Each `sources[]` entry has `id, name, author, desc, version, icon,
  websiteBaseURL, contentRating, intents` plus optional `website` and `tags`
  (badges). Some builds also ship `<id>/index.js`, an identical copy of
  `source.js`.

### Extension host
- Each installed source runs in its **own QuickJS context** (`rquickjs`):
  - It's isolated from other sources and from the system.
  - It has **no** file system or direct network access. Everything goes through
    the shim.
- The host evaluates the bundle as a script. esbuild and browserify builds
  both assign `this.Sources`, which holds the class `<id>` and its
  `<id>Info` (`SourceInfo`). The host then creates an instance with
  `new Sources[id]()`.
- Bundles are about 700 KB each because they ship their own cheerio. Cache the
  compiled bytecode and keep an eye on per-context memory.
- The host provides the globals QuickJS lacks and the bundles need: `atob`/`btoa`
  (needed at load time), `URL`, a minimal `Intl.NumberFormat`, `console`, and
  `setTimeout`.
- Calls into the source are async: JS promises are bridged to Rust futures.
- Give each call a timeout, and a memory limit per context, so one broken
  source can't hang the app or eat memory.

### Compatibility layers
All Paperback-specific behavior lives in `compat/v08`. The rest of the app
only talks to version-neutral traits. There are two kinds of extension:
content sources and trackers.

```rust
// Abridged; see crates/core/src/source.rs
trait Source {
    fn meta(&self) -> &SourceMeta; // capabilities come from methods present, not just `intents`
    async fn search(&self, query: &SearchQuery, cursor: Option<&Cursor>) -> Result<Page<MangaTile>>;
    async fn manga_details(&self, id: &str) -> Result<Manga>;
    async fn chapters(&self, manga_id: &str) -> Result<Vec<Chapter>>;
    async fn pages(&self, manga_id: &str, chapter_id: &str) -> Result<Vec<String>>;
    async fn home_sections(&self, on_section: impl FnMut(HomeSection)) -> Result<()>; // streams
    async fn view_more(&self, section_id: &str, cursor: Option<&Cursor>) -> Result<Page<MangaTile>>;
    async fn cloudflare_bypass_request(&self) -> Result<Option<HttpRequest>>;
    // Forms (settings, logins, tracker progress)
    async fn source_menu(&self) -> Result<Form>;
    async fn form_action(&self, handle: u64, action: &FormAction) -> Result<Option<Form>>;
    // Trackers
    async fn tracked_progress(&self, manga_id: &str) -> Result<Option<TrackedProgress>>;
    async fn progress_form(&self, manga_id: &str) -> Result<Form>;
    async fn process_read_actions(&self, actions: &[ReadAction]) -> Result<ReadActionOutcome>;
}
```

`Cursor` is the source's opaque `metadata` value (any JSON) and must
round-trip exactly. A `Form` is one rendering of a form whose callbacks stay
in the extension (see Dynamic UI below); `form_action` acts on it by handle
and returns it rendered again.

Supporting Paperback 0.9 later means adding `compat/v09` alongside it, with no
changes to the library, reader or UI.

**The 0.8 surface** (confirmed in Step 0 against AsuraScans, MangaDemon,
MangaKatana, Anilist and MyAnimeList):
- **Factories live on a global `App` namespace:** `App.createRequest`,
  `createRequestManager`, `createSourceStateManager`, `createSourceManga`,
  `createMangaInfo`, `createPartialSourceManga`, `createChapter`,
  `createChapterDetails`, `createPagedResults`, `createHomeSection`,
  `createTag`, `createTagSection`, `createSearchField`, `createMangaProgress`,
  the `createDUI*` form builders, plus less-used ones (`createCookie`,
  `createRawData`, `createPBImage`, `createPBCanvas`, …) and the `compat`
  aliases (`App.createSection`, `App.createButton`, …). They return plain,
  mutable objects with defaults filled in.
- **Request manager:** `{requestsPerSecond, requestTimeout (ms), interceptor}`.
  The interceptor has async `interceptRequest`/`interceptResponse`.
  `getDefaultUserAgent()` and `schedule(request, retries)` complete the API.
  `schedule` resolves for **any** HTTP status (sources check `status`
  themselves) and rejects only on network errors, timeouts, or a throwing
  interceptor. `data` in the response is always a string. Request `data` can be
  a string or an object (send objects as JSON). Interceptors are re-entrant
  (MAL refreshes its token from inside one), and sources call `schedule`
  concurrently.
- **State manager:** `store(key, value)` / `retrieve(key)` with JSON values
  (`undefined` deletes), plus `keychain` with the same API for secrets (OS
  keyring).
- **Content source methods:** `getMangaDetails`, `getChapters`,
  `getChapterDetails`, `getSearchResults(query, metadata)`, `getSearchTags`,
  `getSearchFields`, `supportsTagExclusion`, `getHomePageSections(callback)`,
  `getViewMoreItems`, `getMangaShareUrl`, `getCloudflareBypassRequestAsync`,
  `getSourceMenu`. There is **no** `filterUpdatedManga` in 0.8, so update checks
  re-fetch chapter lists and diff them.
- **Tracker methods:** `getSearchResults`, `getMangaDetails`,
  `getMangaProgress`, `getMangaProgressManagementForm`,
  `processChapterReadActionQueue(queue)`, `getSourceMenu`.
- **Dynamic UI:** forms and sections whose rows (label, header, button,
  navigation button, select, stepper, switch, input field, OAuth button) carry
  JS callbacks (`rows()`, binding `get`/`set`, `onSubmit`, `onTap`,
  `labelResolver`). The shim keeps open forms in a handle registry and sends
  the UI snapshots (sections fetched once, rows on every render, hidden
  sections left out). Row `value` may be a binding *or* a plain value (Anilist
  and MAL progress forms use plain values); edits to plain values are kept
  in the shim and passed to `onSubmit`. Select values are always arrays.
- **OAuth button:** PKCE (`responseType.type = 'pkce'`, MAL), plain code
  (`'code'`) and implicit (`'token'`, Anilist) flows. Client IDs are
  registered with `paperback://…` redirect URIs, so the host opens the
  authorize URL in a webview, stops the navigation to `paperback://` (or to a
  URL carrying the answer, when no redirect URI is given), exchanges the code,
  and calls `successHandler(access, refresh)`.
- **Read-action queue:** reading a chapter to its last page, or marking
  chapters read, queues one action per linked tracker (only the furthest
  chapter of a batch). The queue is stored in SQLite and handed to
  `processChapterReadActionQueue` about 10 s later. Discarded actions are
  done. Retried ones, and ones the tracker leaves alone, wait with a backoff
  (1 min doubling to 6 h) and are dropped after 16 tries. Before a sync the
  host reads the user's progress on the tracker (`getMangaProgress`) and
  drops actions for chapters it's already at or past, so catching up locally
  never posts activity on the tracker or moves its progress back.
- **HTML parsing:** confirmed that content sources bundle their own cheerio.
  The host provides no parsing API.

### Network layer
- One `reqwest` client with **rustls**, which avoids OpenSSL on Windows.
- A cookie jar shared by all sources (`reqwest_cookie_store`), saved to disk.
- Per-request-manager rate limiting that honors each `requestsPerSecond`
  (one source can have several managers). Requests over the limit are queued,
  not rejected.
- Header names are lowercase in sources, so merge them case-insensitively.
- An HTTP cache for covers and metadata, plus a separate image cache for pages.

### Cloudflare flow
AsuraScans' detail and chapter pages return `403` with `cf-mitigated:
challenge` to plain HTTP clients. The Milestone 0 spike found that this rule
keys on request headers: a GET with `Accept: */*` is challenged even with a
valid `cf_clearance`, and a browser-style `Accept` gets `200` with no
cookie at all. The network layer therefore adds browser-like `Accept` (GET
only) and `Accept-Language` headers when an extension doesn't set them. The
webview flow below is still needed for real interactive challenges.

1. A request comes back with a Cloudflare challenge (403/503, a
   `cf-mitigated: challenge` header, or challenge markers in the body). Sources
   usually turn this into a thrown "CLOUDFLARE BYPASS ERROR".
2. Open a Tauri webview window on the request returned by the source's
   `getCloudflareBypassRequestAsync()`. Check for that method; the
   `CLOUDFLARE_BYPASS_REQUIRED` intent bit isn't reliable.
3. The user or the page passes the challenge, and the window closes.
4. Copy the cookies (`cf_clearance` and others) into the shared jar.
5. Send later requests with the **same user agent as the webview**, or the
   cookies are rejected.

**Known risks:**
- Getting cookies out of the webview works differently on WebKitGTK and
  WebView2. Tauri 2 has `Webview::cookies()` / `cookies_for_url()` (they include
  HttpOnly cookies), but there's a report of `cookies()` hanging on Windows when
  called synchronously. Call it async. On WebKitGTK, the spike
  (`spikes/cloudflare`, wry 0.55 / tao 0.35, the versions Tauri 2.11 uses)
  reads the HttpOnly `cf_clearance` with `cookies_for_url()` from the event
  loop without hanging. Windows is still to be verified.
- Cloudflare may still block non-browser requests because the TLS connection
  doesn't look like a browser's, even with valid cookies. If that happens, the
  fallback is sending that source's requests through a hidden webview.
- Test both of these early, on both platforms.

### Image pipeline
Images are where performance is won or lost:
- Serve pages to the frontend through a **custom protocol**
  (`screentone://page/<source>/<chapter>/<n>`), never as base64 over IPC.
- Rust fetches the image **through the source's `interceptRequest`**, so it
  gets the source's user agent, referer, etc. (the AsuraScans CDN returns 403
  without a browser UA). It then caches it and streams it back.
- Detect the image type from its magic bytes. Some hosts send
  `application/octet-stream` (MangaKatana).
- Images often come from hosts other than the source's site, so key cookies
  and limits on the request host.
- In long-strip mode, only render the pages near the viewport. Preload ahead,
  drop pages far behind, and use `decoding="async"` on images.

### Storage
- **SQLite** (`rusqlite`, bundled) in `library.db`: the library, stored
  chapter lists, read progress, extension state (the 0.8 state manager),
  tracker links, the pending tracker read-action queue, and per-title
  settings (chapter order, reader mode/direction/fit/…; a title stores only
  what was changed for it and otherwise follows the defaults, which the
  Settings page edits).
- **Categories:** sections of the library the user makes
  (`categories`, `manga_categories`); a series can be in several, and like
  tracker links they belong to its main title. The library shows them as
  tabs, with filters for how far along each title is (in progress, not
  started, caught up).
- **One series, several sources:** a library entry is a main title;
  other sources' copies of the series can be attached (`manga_groups`).
  Read state is shared by chapter number (only numbers unique in a title's
  list, since some sources number everything 0), a chapter is "new" once
  across the sources, update checks cover all of them, and tracker links
  and title settings belong to the main title. The library shows counts and
  "continue" for the source read from last.
  Installed repos and sources stay in `sources/sources.json` next to the
  bundles.
- Secrets from the state manager's `keychain` (OAuth tokens) are stored
  encrypted (XChaCha20-Poly1305) in SQLite. The key is in the OS keyring
  (`keyring` crate: Secret Service / Windows Credential Manager). One
  keyring entry holds the key, so values aren't limited by the keyring's
  size limits (Credential Manager allows ~2.5 KB, about one OAuth token
  pair). Without a keyring the key falls back to `keychain.key` in the data
  folder, with a warning in the log.
- Use Tauri's path API or the `directories` crate for every location. Never
  hardcode paths.

## Stack

| Layer | Choice |
|---|---|
| App shell | Tauri 2 |
| Frontend | Svelte 5 + TypeScript (Vite) |
| JS engine | `rquickjs` |
| Async | `tokio` |
| HTTP | `reqwest` (rustls) + `reqwest_cookie_store` |
| Database | `sqlx` (SQLite) or `rusqlite` |
| Secrets | `keyring` |
| Serialization | `serde`, `serde_json` |
| Errors | `thiserror` (libraries), `anyhow` (CLI/app) |
| Logging | `tracing` |
| CLI | `clap` |

## Repository layout

```
screentone/
├── Cargo.toml              # workspace
├── crates/
│   ├── core/               # extension host, compat/v08, net, library, cache
│   │   └── src/
│   │       ├── runtime/    # rquickjs host, promise bridging, limits
│   │       ├── compat/
│   │       │   └── v08/    # Paperback 0.8 shim
│   │       ├── source.rs   # version-neutral Source trait + models
│   │       ├── repo/       # repo index, install, updates
│   │       ├── net/        # client, cookies, rate limits
│   │       └── library/    # SQLite models + queries
│   └── cli/                # screentone-cli: test harness
├── src-tauri/              # Tauri app (commands, custom protocol, windows)
└── ui/                     # Svelte frontend
```

## Cross-platform notes

- **Webviews differ:** WebKitGTK on Linux, WebView2 on Windows. Rendering
  performance and Cloudflare behavior will differ, so test the reader and the
  Cloudflare flow on both.
- **CI from the first commit:** a GitHub Actions matrix (`ubuntu-latest` +
  `windows-latest`) running `npm run check`, the frontend build, `cargo build`,
  `cargo test` and `cargo clippy`.
  Add `tauri-action` later for AppImage, deb and MSI/NSIS builds.
- **Windows testing:** cross-compiling Tauri for Windows from Linux isn't
  reliable. Use CI builds and a Windows VM.
- **Download file names:** strip `< > : " / \ | ? *`, avoid reserved names
  (`CON`, `NUL`, `COM1`…), drop trailing dots and spaces, and keep paths
  under 260 characters.
- **Build dependency:** `rquickjs` compiles QuickJS (C). That works with the
  MSVC toolchain on Windows and gcc/clang on Linux. Document it in the build
  instructions.

## Development

Needs Rust 1.92+ and Node 22+. On Linux, the webview build dependencies are
`libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev` (Debian and
Ubuntu names). Windows needs the MSVC toolchain; WebView2 ships with Windows.

```sh
npm install                   # once
npm run tauri dev             # the app, with the Svelte dev server
npm run check                 # svelte-check + TypeScript
npm run test:ui               # the UI in headless Chrome, with a fake backend
npm run build:ui              # build ui/dist (cargo builds of the app embed it)
cargo test --workspace        # synthetic extensions + recorded fixtures, no network
cargo run -p screentone-cli -- --repo <repo-url> -s <SourceId> search "query"
cargo run -p screentone-cli -- --repo <repo-url> -s <SourceId> install
cargo run -p screentone-cli -- installed
cargo run -p screentone-cli -- -s <SourceId> menu   # a source's settings form, as JSON
```

- `npm run tauri dev` builds a development copy with its own app id
  (`src-tauri/tauri.dev.conf.json`, through `scripts/tauri.mjs`), so its
  library, sources, logins and webview cookies are kept apart from an
  installed release: `~/.local/share/io.github.theycallmepbj.screentone.dev`
  on Linux, `%APPDATA%\io.github.theycallmepbj.screentone.dev` on Windows.
  Its window is titled "screentone (dev)".
- The CLI's `install` writes to the same data directory the app reads, so
  sources installed from the terminal show up in the app. Once installed,
  `-s <SourceId>` works without `--repo`. The CLI also uses the app's
  `library.db` for extension state, so logins made in the app work there.
- `npm run test:ui` serves the real frontend with Vite and drives it in
  headless Chrome; `ui/tests/fake-backend.js` stands in for the Rust
  commands. It finds Chrome/Chromium in the usual places, or set `CHROME`.
  `SHOTS=<dir>` saves screenshots.
- `SCREENTONE_DATA_DIR=<dir>` makes the app use another data directory
  (images are cached in `<dir>/cache`), so you can test without touching your
  real library. In debug builds, `SCREENTONE_ROUTE=read/<source>/<manga>/<chapter>`
  (any route from the address bar after `#/`) opens the app on that page,
  and `SCREENTONE_EVAL=<js>` runs a line of JavaScript there (to click
  through a flow when no input tool is available).

- `crates/core/tests/extensions/` contains hand-written test extensions in
  both bundle shapes (esbuild and browserify). `crates/core/tests/fixtures/`
  contains their recorded responses. CI runs only these.
- To debug a real source, record a session with
  `screentone-cli --record fixtures.local/<name>.json …` and replay it with
  `--replay`. `fixtures.local/` is gitignored because recordings can contain
  cookies and tokens.
- `SCREENTONE_LOG=debug` turns on tracing. Extension `console.*` output
  goes to the `extension` target. The app also writes its log to
  `logs/screentone.log` in its data folder (the previous run's is kept as
  `screentone.previous.log`); Settings → About opens the folder.

### Releasing

1. Set the new version in `Cargo.toml` (workspace) and
   `src-tauri/tauri.conf.json`, commit, and push.
2. Tag it: `git tag v0.1.1 && git push origin v0.1.1`. `release.yml` builds
   Linux (AppImage, deb, rpm) and Windows (NSIS, MSI) and makes a **draft**
   pre-release with the packages, their update signatures and `latest.json`.
   It stops early if the tag and the two versions don't match.
3. Look the draft over, edit its notes, and publish it. `update-feed.yml`
   then copies its `latest.json` to the `updates` branch, which installed
   copies check (at startup, and from Settings → About). Until it's
   published, nobody is offered it.

Update files are signed with the key in the repository secrets
`TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; the
app checks them against the public key in `tauri.conf.json`. A local
`npm run tauri build` needs those two set in the environment too (or
`--config '{"bundle":{"createUpdaterArtifacts":false}}'`). If the private
key is ever lost, installed copies can't update to builds signed with a new
one; they'd have to be reinstalled by hand.

## Roadmap

### Step 0: investigate (no app code) ✅
- [x] Pick 2–3 sources you use from a 0.8 repo you already have
  (AsuraScans, MangaDemon, MangaKatana + the Anilist and MyAnimeList trackers)
- [x] Fetch the repo's `versioning.json` and write down its structure
- [x] Download each `source.js` and read through it
- [x] List every global, factory, request-manager feature and source method
      they use. This list is the shim's to-do list.
- [x] Confirm the sources bundle their own cheerio
- [x] Note which sources sit behind Cloudflare (AsuraScans actively challenges)
- [x] Skim the `@paperback/types` 0.8.x type definitions for the full API
- [x] Look at prior art: other Paperback-compatible runtimes, Suwayomi's
      extension handling, and Paperback's own toolchain

### Milestone 0: CLI harness (pure Rust, no Tauri)
- [x] Workspace + CI matrix (Linux + Windows)
- [x] Cloudflare spike on both OSes: pass the AsuraScans challenge in a
      webview, pull `cf_clearance` out, and replay it from reqwest with the
      webview's UA. The result decides whether the hidden-webview fallback is
      needed. Capture recorded fixtures for AsuraScans while doing this.
- [x] Load `source.js` into rquickjs (both esbuild and browserify bundle
      shapes) with the v08 shim
- [x] JS environment: `atob`/`btoa`, `URL`, minimal `Intl.NumberFormat`,
      `console` → `tracing`, `setTimeout`
- [x] All `App.*` factories, including the unused ones and `compat` aliases
- [x] `screentone-cli search <source> "<query>"`
- [x] `screentone-cli home|details|chapters|pages` working end to end
- [x] Rate limiting (queued), re-entrant async interceptors, concurrent `schedule`
- [x] State manager (in-memory for the CLI)
- [x] Integration tests against saved (recorded) responses, so CI doesn't
      depend on live sites

### Milestone 1: reader MVP
- [x] Tauri 2 + Svelte shell
- [x] Custom protocol image serving + cache (image requests through the JS
      interceptor; content type sniffed from bytes)
- [x] Long-strip reader (windowed rendering, preloading)
- [x] Paged reader (left-to-right / right-to-left, single page / two-page spread)
- [x] Browse (streamed home sections, view more) and search UI (tags, search
      fields, opaque cursors)
- [x] Cloudflare flow wired into the UI (from the Milestone 0 spike). No
      source has challenged the app yet on Linux or Windows, so the live
      test is tracked in Milestone 3
- [x] Pulled forward from Milestone 2: add repos by URL and install, update
      and remove sources, so there is something to browse

### Milestone 2: library + trackers
- [x] Add repo by URL, install/update/remove sources (done in Milestone 1)
- [x] Library with read progress and "continue reading"
- [x] Update checks for new chapters (re-fetch `getChapters` and diff; 0.8 has
      no `filterUpdatedManga`), in the background every 6 hours and on demand
- [x] State manager saved in SQLite; `keychain` encrypted with a key kept in
      the OS keyring
- [x] Dynamic UI: handle registry and a Svelte renderer for DUI forms
      (source menus, settings, tracker progress forms)
- [x] OAuth button: webview login with `paperback://` redirect interception;
      PKCE, code and implicit flows (tested on Linux against a local fake
      provider; a real MAL/Anilist login is in the Windows checklist)
- [x] Tracker support: link titles to tracker titles from the manga page,
      persisted read-action queue, `processChapterReadActionQueue` shortly
      after reading and on a retry schedule
- [x] Settings page (reader and chapter-list defaults, storage)
- [x] One library entry read from several sources, progress shared by
      chapter number
- [x] Touch: swipe and tap to turn pages, pinch and double-tap zoom in both
      reader modes, finger-sized controls on touchscreens
- [x] Library categories (tabs) and in-progress / not started / caught-up
      filters

### Milestone 3: hardening
- [ ] Cloudflare flow tested on both platforms, plus the hidden-webview
      fallback if the spike showed it's needed
- [ ] Downloads (safe file names, resume)
- [x] Per-call timeouts and context memory limits; error reporting in the UI
      (failures by kind, background failures shown in a corner message, all
      of them in the log file)
- [ ] Bytecode caching for the ~700 KB bundles

### Milestone 4: first release (0.1.0, marked pre-release)
- [x] Tested on Linux and Windows
- [x] About section (version, data and log folders, bug report link) and a
      log file (`logs/screentone.log` in the data folder, plus the previous
      run's)
- [x] Per-call timeouts and error reporting in the UI (from Milestone 3)
- [ ] Release builds via `tauri-action` on `v*` tags, into a draft GitHub
      release: AppImage, deb, rpm, NSIS and MSI
- [ ] In-app updates (Tauri updater, signed with the project's key)
- [ ] Windows builds are unsigned for now (SmartScreen will warn); code
      signing through SignPath later

### Later
- [ ] AUR and Flathub packages; winget once Windows builds are signed
- [ ] `compat/v09` once Paperback 0.9 is officially released
- [ ] macOS

## Legal

screentone is a reader and extension runtime only. It contains, bundles and
recommends no sources or content. Users are responsible for the extensions
and repos they add.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
