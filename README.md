# screentone

A desktop manga/manhwa reader for **Linux and Windows** that runs
**Paperback 0.8 and 0.9 extensions**, so you can use existing extension repos
instead of maintaining a separate ecosystem of sources.

screentone ships with **no sources and no repos**. Users add the extension
repo URLs they want, the same way they would in Paperback.

![screentone library view](assets/screenshot-library.png)

![screentone reader](assets/screenshot-reader.png)

## Install

Download the latest build from the
[Releases page](https://github.com/TheyCallMePBJ/screentone/releases).
The newest release is the one marked **Latest**. screentone is still 0.x, so
please report what you find (Settings → About → Report a bug).

| Platform | File | Notes |
|---|---|---|
| Linux (any distribution) | `screentone_<version>_amd64.AppImage` | Make it executable (`chmod +x`) and run it |
| Debian, Ubuntu and derivatives | `screentone_<version>_amd64.deb` | `sudo apt install ./screentone_<version>_amd64.deb` |
| Fedora, openSUSE and other RPM distributions | `screentone-<version>-1.x86_64.rpm` | `sudo dnf install ./screentone-<version>-1.x86_64.rpm` |
| Arch Linux and derivatives | `packaging/aur/screentone-bin` in this repository | Clone the repository, then `makepkg -si` in that folder (the AUR package isn't published yet). pacman updates it, not the app |
| Windows 10 and 11 | `screentone_<version>_x64-setup.exe` | Installer (recommended) |
| Windows 10 and 11 | `screentone_<version>_x64_en-US.msi` | The same app as an MSI package |

- Builds are 64-bit x86 only. The Linux packages are built on Ubuntu 22.04,
  so they need a distribution at least that recent.
- **Windows builds are unsigned**, so SmartScreen warns the first time you
  run the installer ("Windows protected your PC"). Choose **More info → Run
  anyway**.
- **Updates:** once installed, screentone checks for new versions when it
  starts (you can turn this off in Settings → About) and installs them from
  inside the app. Update packages are signed with the project's key, and the
  app refuses any that don't match it. This works even though the Windows
  builds aren't code-signed. A copy installed by a package manager (the Arch
  package above) is updated by that package manager instead; the app only
  tells you a new version is out.
- Your library, sources and logins are kept in
  `~/.local/share/io.github.theycallmepbj.screentone` on Linux and
  `%APPDATA%\io.github.theycallmepbj.screentone` on Windows. Settings →
  Storage opens the folder.
- **Uninstalling:** on Windows, Settings → Apps → Installed apps →
  screentone → Uninstall (both installers add an uninstaller there). On
  Linux, delete the AppImage, or `sudo apt remove screentone`,
  `sudo dnf remove screentone` or `sudo pacman -R screentone-bin`. The
  folder above stays unless you delete it, so delete it too to remove your
  library and logins.
- What the app connects to is in the [privacy policy](#privacy-policy), and
  how its releases are signed in the [code signing policy](#code-signing-policy).

## Getting started

screentone has no sources of its own. You bring a Paperback 0.8 or 0.9
extension repo, the same kind you'd add in Paperback.

1. **Add a repo.** Open **Sources**, paste the repo's URL (the folder that
   contains `versioning.json`) into the box at the top, and press **Add
   repository**. It has to be a Paperback **0.8** or **0.9** repo (0.9
   support is new; see [Paperback 0.9](#paperback-09) for what works).
   0.6/0.7 extensions use a different API and won't load.
2. **Install a source.** The repo's sources are listed under it. Press
   **Install** on the ones you want. Trackers (AniList, MyAnimeList, …)
   install the same way; log in from their **Settings** button under
   **Installed**.
3. **Browse or search.** **Browse** lists your installed sources: open one
   for its home page, or use **Search all sources** at the top. Open a title,
   press **Add to library** to follow it, and start reading.

Titles in your library are checked for new chapters in the background, and
new ones show up in **Updates**. Sort the library into your own
**categories** from a title's page or Settings.

To read without a connection, **download** chapters from a title's page:
the **Download** menu above the chapter list takes the unread ones, all of
them or the ones you choose, and each chapter has its own download button.
Settings → Downloads shows the queue (pause, retry, cancel) and where the
downloads go: a `downloads` folder next to your library unless you pick
another. Each chapter is a plain folder of images
(`<source>/<title>/<chapter>/001.jpg`, …). Two switches there (both off at
first) download new chapters of library titles as they're found (by an
update check or by opening the title), and delete a downloaded chapter once
you've read it and moved on (or marked it read). To leave out a title you've
stopped reading, untick **Download new chapters** in its **Download** menu.
Of a series read from several sources, only the main source's new chapters
are downloaded.

## Goals

- Run unmodified Paperback **0.8** extensions (`@paperback/types` 0.8.x) and
  **0.9** extensions (`@paperback/types` 1.0.0), both content sources and
  trackers (AniList, MyAnimeList, …)
- A fast, smooth reader for both paged manga and long-strip manhwa
- A local library with read progress, update checks and downloads
- First-class support for both Linux and Windows

## Non-goals (for now)

- Paperback 0.6/0.7 extensions (`paperback-extensions-common` 5.x). That's an
  older, different API.
- Bundling, recommending or hosting any sources or repos

## How it works

### Architecture

```
┌──────────────── Frontend (Svelte 5 in a Tauri webview) ────────────────┐
│   Library · Browse/Search · Manga page · Reader · Sources · Settings   │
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
│                      jar, rate limits)         cookie hand-off)        │
│                                                                        │
│  Library DB (SQLite) · Image cache · Tracker queue · App updater       │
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
- 0.9 repo layout:
  ```
  <repo>/versioning.json            index: buildTime, builtWith (types 1.x), sources[]
  <repo>/<id>/index.js              the bundle
  <repo>/<id>/static/icon.png       icon
  ```
  Entries have `description`, `developers[]`, `language`, `badges` (label
  and colours) and `capabilities` (a list of the same bit values as 0.8's
  `intents`; early builds used their sum), and no website address. An index
  counts as 0.9 when `builtWith.types` is 1.x or its entries list
  capabilities. screentone reads both into the same shape.
- A repo can list a source with the same id as one installed from another
  repo (often a 0.9 version of a 0.8 source). Sources shows **Use this one**
  for it instead of comparing version numbers across repos. Installing it
  replaces the other copy under the same id, so the library, downloads and
  extension state stay attached; titles keep working only if the new version
  uses the same title and chapter ids.

### Extension host
- Each installed source runs in its **own QuickJS context** (`rquickjs`):
  - It's isolated from other sources and from the system.
  - It has **no** file system or direct network access. Everything goes through
    the shim.
- The host evaluates the bundle as a script. esbuild and browserify builds
  both assign `this.Sources`, which holds the class `<id>` and its
  `<id>Info` (`SourceInfo`). The host then creates an instance with
  `new Sources[id]()`.
- Bundles are about 700 KB each because they ship their own cheerio. They're
  compiled from source on every load for now; caching the compiled bytecode
  is on the roadmap.
- The host provides the globals QuickJS lacks and the bundles need: `atob`/`btoa`
  (needed at load time), `URL`, a minimal `Intl.NumberFormat`, `console`, and
  `setTimeout`.
- Calls into the source are async: JS promises are bridged to Rust futures.
- Each call has a timeout (90 s) and a CPU-time limit (30 s), and each context
  a memory limit (512 MB), so one broken source can't hang the app or eat
  memory.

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
    async fn fetch_image(&self, url: &str) -> Result<HttpResponse>; // through the interceptor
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

Paperback 0.9 is `compat/v09` alongside it (see [Paperback 0.9](#paperback-09)),
with no changes to the library or reader. `compat::AnySource` holds a source
of either version.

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

#### Paperback 0.9

Checked against `@paperback/types` 1.0.0-alpha.95 and real 0.9 extensions
(Inkdex's repo, and 0.9 versions of AsuraScans, MangaDemon, MangaKatana,
AniList and MyAnimeList).

- **Bundle:** `var source = (function (e) { …; return e; })({})`, exporting a
  ready-made instance (`source.MangaDemon`). The host calls `initialise()`
  after loading it. Name, version and so on come only from the repo index.
- **One global `Application` object** instead of factories: plain objects
  everywhere, `scheduleRequest(request)` returning `[response, ArrayBuffer]`,
  synchronous `getState`/`setState(value, key)` and secure state,
  `getDefaultUserAgent`, `sleep(seconds)`, base64/MD5/text helpers and
  `decodeHTMLEntities`. State values keep their `Date`s (the cookie store
  bundled into extensions reads expiry dates back with `.getTime()`).
- **Interceptors and rate limits are the extension's:** `BasicRateLimiter`,
  `CookieStorageInterceptor` and the rest are bundled from `@paperback/types`
  and register through `Application.registerInterceptor`. Every request runs
  through them in registration order, and so do page and cover images.
- **Callbacks are "selectors"**, passed by name in Paperback. Here a selector
  is a function that calls the method when it runs.
- **Calls take objects:** `getChapters(sourceManga)`,
  `getChapterDetails(chapter)`, `getMangaProgress(sourceManga)`. The host has
  ids, so the shim passes the objects the extension last returned for them,
  or stand-ins holding the ids.
- **Discover sections** (`getDiscoverSections`, then items per section)
  become home sections, streamed the same way. Genre sections aren't titles
  and are left out.
- **Forms** are classes whose `getSections()` builds rows (`labelRow`,
  `inputRow`, `toggleRow`, `stepperRow`, `menuRow`, `buttonRow`,
  `navigationRow`, `oauthButtonRow`). Rows call back straight away, and the
  form renders again. Pick lists are tappable label rows with a check mark,
  and forms with `requiresExplicitSubmission` get a submit button.
- **Cloudflare:** the extension throws a `CloudflareError` naming the page to
  open. The host keeps that request (also across restarts) for the
  Cloudflare check, and afterwards passes the webview's cookies to
  `cloudflareBypassCompleted`, since 0.9 extensions keep their own cookies.
- **Trackers:** `getMangaProgress`, `getMangaProgressManagementForm` and
  `processChapterReadActionQueue` (successful and failed items by id) map
  onto the same tracker features as 0.8.
- **Not supported yet:** search filters and sort options
  (`getAdvancedSearchForm`, `getSortingOptions`; title search works),
  managed collections (syncing tracker lists with the library),
  `processTitlesForUpdates`, novel and file chapters, `executeInWebView`,
  web view rows in forms, WebCrypto, and response interceptors on page
  images.

### Network layer
- One `reqwest` client with **rustls**, which avoids OpenSSL on Windows.
- A cookie jar shared by all sources (`reqwest_cookie_store`), saved to disk
  (`cookies.json` in the data folder).
- Per-request-manager rate limiting that honors each `requestsPerSecond`
  (one source can have several managers). Requests over the limit are queued,
  not rejected.
- Header names are lowercase in sources, so merge them case-insensitively.
- Page images and covers go to a size-capped disk cache (1 GB, cleared from
  Settings). Chapter lists are kept in the library database.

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
3. The user or the page passes the challenge, and the window closes once
   `cf_clearance` appears. If the site's own page shows for a few seconds
   with no check and no `cf_clearance`, the window closes too and reports
   that no check was needed; when the app was challenged anyway, that's the
   sign it's told apart from a browser some other way (see below).
4. Copy the cookies (`cf_clearance` and others) into the shared jar.
5. Send later requests with the **same user agent as the webview** (only when
   a `cf_clearance` came back), or the cookies are rejected.

**Known risks:**
- Getting cookies out of the webview works differently on WebKitGTK and
  WebView2. Tauri 2 has `Webview::cookies()` / `cookies_for_url()` (they include
  HttpOnly cookies), but there's a report of `cookies()` hanging on Windows when
  called synchronously, so the app calls it async. The spike
  (`spikes/cloudflare`, wry 0.55 / tao 0.35, the versions Tauri 2.11 uses)
  reads the HttpOnly `cf_clearance` with `cookies_for_url()` without hanging
  on both WebKitGTK and WebView2.
- Cloudflare may still block non-browser requests because the TLS connection
  doesn't look like a browser's, even with valid cookies. If that happens, the
  fallback is sending that source's requests through a hidden webview.
- No source has challenged the app itself yet. Sources marked as behind
  Cloudflare get a **Cloudflare check** button on the Sources page, which
  opens the window by hand. Tried that way in the app (December 2026) on
  WebKitGTK and WebView2 with AsuraScans and MangaDemon: both sites set
  `cf_clearance` in the window within a couple of seconds without showing a
  check, the cookies and user agent were handed over, and reading and update
  checks kept working, also after a restart. The hidden-webview fallback
  hasn't been needed. Still untested: a challenge hitting the app mid-use
  and being passed from the error notice.

### Image pipeline
Images are where performance is won or lost:
- Serve pages and covers to the frontend through a **custom protocol**
  (`img`, with paths like `i/<source id>/<base64url image URL>`), never as
  base64 over IPC.
- Rust fetches the image **through the source's `interceptRequest`**, so it
  gets the source's user agent, referer, etc. (the AsuraScans CDN returns 403
  without a browser UA). It then caches it and streams it back.
- Detect the image type from its magic bytes. Some hosts send
  `application/octet-stream` (MangaKatana).
- Images often come from hosts other than the source's site. The shared
  cookie jar matches cookies on each request's own host.
- In long-strip mode, only the pages near the viewport get an image (4
  behind, 8 ahead); images use `decoding="async"`.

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
  "continue" for the source read from last; the title's card opens its main
  source, whose Continue button leads to that source. Sorting by latest
  update uses the newest chapter of any source, or of the main source only
  (Settings → Library; `main_update_at`). Only the main source's new
  chapters are downloaded automatically.
- Installed repos and sources are listed in `sources/sources.json`, next to
  the bundles.
- Secrets from the state manager's `keychain` (OAuth tokens) are stored
  encrypted (XChaCha20-Poly1305) in SQLite. The key is in the OS keyring
  (`keyring` crate: Secret Service / Windows Credential Manager). One
  keyring entry holds the key, so values aren't limited by the keyring's
  size limits (Credential Manager allows ~2.5 KB, about one OAuth token
  pair). Without a keyring the key falls back to `keychain.key` in the data
  folder, with a warning in the log.
- Use Tauri's path API or the `directories` crate for every location. Never
  hardcode paths.

### Cross-platform notes

- **Webviews differ:** WebKitGTK on Linux, WebView2 on Windows. Rendering
  performance and Cloudflare behavior will differ, so test the reader and the
  Cloudflare flow on both.
- **CI:** a GitHub Actions matrix (`ubuntu-latest` + `windows-latest`,
  `ci.yml`) runs `cargo fmt`, `npm run check`, the UI tests, the frontend
  build, `cargo build`, `cargo clippy` and `cargo test` on every push to
  `main` and every pull request, with the Rust pinned in
  `rust-toolchain.toml` (see [Moving to a newer Rust](#moving-to-a-newer-rust)).
  Release builds use `tauri-action` (`release.yml`; see
  [Releasing](#releasing)).
- **Windows testing:** cross-compiling Tauri for Windows from Linux isn't
  reliable. Use CI builds and a Windows VM.
- **Download file names:** downloads are folders named after the source,
  title and chapter, so they can be found outside the app. Names drop
  `< > : " / \ | ? *` and control characters, reserved names (`CON`, `NUL`,
  `COM1`…) get a `_` in front, trailing dots and spaces go, and each name is
  at most 60 characters, keeping paths under Windows' 260. Two chapters that
  would get the same folder (ignoring case, as Windows does) get `(2)`,
  `(3)`…. The library stores each chapter's folder relative to the
  downloads folder, so changing that folder moves the downloads with it.
  Pages are written under a temporary name and renamed when complete, so an
  interrupted download picks up from the pages already saved.
- **Build dependency:** `rquickjs` compiles QuickJS (C). That works with the
  MSVC toolchain on Windows and gcc/clang on Linux (see
  [Development](#development)).

## Development

Needs Rust 1.94+ and Node 22+. With rustup, builds use the version pinned in
`rust-toolchain.toml` (the one CI uses), so a clean `cargo clippy` locally
means a clean CI run. On Linux, the webview build dependencies are
`libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev` (Debian and
Ubuntu names), plus a C compiler for QuickJS. Windows needs the MSVC
toolchain; WebView2 ships with Windows.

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
- The CLI keeps its own data (installed sources, extension state, cookies)
  in `screentone/cli` under the platform data folder
  (`~/.local/share/screentone/cli` on Linux). It uses the same layout as the
  app, so `--data-dir <app data folder>` (before the command) points it at
  the app's sources and logins instead, for example the development copy's
  folder above. Once a source is installed, `-s <SourceId>` works without
  `--repo`. `screentone-cli --help` lists every command.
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

### Stack

| Layer | Choice |
|---|---|
| App shell | Tauri 2 (+ `tauri-plugin-updater`) |
| Frontend | Svelte 5 + TypeScript (Vite) |
| JS engine | `rquickjs` |
| Async | `tokio` |
| HTTP | `reqwest` (rustls) + `reqwest_cookie_store` |
| Database | `rusqlite` (bundled SQLite) |
| Secrets | `keyring` + `chacha20poly1305` |
| Serialization | `serde`, `serde_json` |
| Errors | `thiserror` (libraries), `anyhow` (CLI/app) |
| Logging | `tracing` |
| CLI | `clap` |
| UI tests | `puppeteer-core` against headless Chrome |

### Repository layout

```
screentone/
├── Cargo.toml              # workspace
├── rust-toolchain.toml     # the Rust version for local builds and CI
├── crates/
│   ├── core/               # extension host, compat/v08, net, library, images
│   │   ├── src/
│   │   │   ├── runtime/    # rquickjs host, JS environment, promise bridging, limits
│   │   │   ├── compat/
│   │   │   │   ├── v08/    # Paperback 0.8 shim
│   │   │   │   └── v09/    # Paperback 0.9 shim
│   │   │   ├── source.rs   # version-neutral Source trait + models
│   │   │   ├── repo/       # repo index, install, updates
│   │   │   ├── net/        # client, cookies, rate limits, record/replay
│   │   │   ├── library/    # SQLite schema, library, categories, trackers, secrets
│   │   │   ├── images.rs   # image cache, content-type sniffing
│   │   │   └── oauth.rs    # OAuth flows for login buttons
│   │   └── tests/          # test extensions + recorded fixtures
│   └── cli/                # screentone-cli: test harness
├── src-tauri/              # Tauri app (commands, custom protocol, windows, updater)
├── ui/                     # Svelte frontend (src/) and its tests (tests/)
├── scripts/                # npm helpers (tauri.mjs)
├── packaging/aur/          # the AUR package (screentone-bin) and its update script
├── spikes/cloudflare/      # the Milestone 0 Cloudflare spike
└── .github/workflows/      # CI, release builds, update feed
```

### Releasing

1. Set the new version in `Cargo.toml` (workspace) and
   `src-tauri/tauri.conf.json`, commit, and push.
2. Tag it: `git tag vX.Y.Z && git push origin vX.Y.Z`. `release.yml` builds
   Linux (AppImage, deb, rpm) and Windows (NSIS, MSI) and makes a **draft**
   release with the packages, their update signatures and `latest.json`.
   It stops early if the tag and the two versions don't match.
3. Look the draft over, edit its notes, and publish it. `update-feed.yml`
   then copies its `latest.json` to the `updates` branch, which installed
   copies check (at startup, and from Settings → About). Until it's
   published, nobody is offered it.

Update files are signed with the key in the repository secrets
`TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; the
app checks them against the public key in `tauri.conf.json`. A local
`npm run tauri build` needs those two set in the environment too, or stops
with "A public key has been found, but no private key". To build without
them, turn the update files off:

```sh
npm run tauri build -- --config '{"bundle":{"createUpdaterArtifacts":false}}'
```

If the private key is ever lost, installed copies can't update to builds
signed with a new one; they'd have to be reinstalled by hand.

### Moving to a newer Rust

CI and releases build with the Rust pinned in `rust-toolchain.toml`, so a
new stable release can't fail them out of the blue (new clippy lints are
errors here). Every Monday, `toolchain-check.yml` ("Newer Rust" in the
Actions tab) runs fmt, clippy and the tests on the latest stable; a failed
run there blocks nothing. To move up, change the version in
`rust-toolchain.toml` and in the `dtolnay/rust-toolchain@` lines of
`ci.yml` and `release.yml`, fix what `cargo clippy --workspace
--all-targets` reports, and push that as its own commit.

### The AUR package

`packaging/aur/screentone-bin` repackages the release's `.deb` and adds a
`/usr/lib/screentone/updated-by` file. An app that finds that file (next to
its own `bin/`) doesn't offer to update itself and says to use the package
manager instead; the `.deb`'s binary would otherwise try `dpkg -i`. After a
release is published:

```sh
packaging/aur/update.sh X.Y.Z    # version, checksums (downloads the release) and .SRCINFO
cd packaging/aur/screentone-bin && makepkg -si   # try it
```

Then copy `PKGBUILD` and `.SRCINFO` into the AUR repository
(`ssh://aur@aur.archlinux.org/screentone-bin.git`), commit and push. The
first version to publish is 0.2.4: older binaries don't read `updated-by`.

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

### Milestone 0: CLI harness (pure Rust, no Tauri) ✅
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
- [x] State manager (in memory at first; SQLite since Milestone 2)
- [x] Integration tests against saved (recorded) responses, so CI doesn't
      depend on live sites

### Milestone 1: reader MVP ✅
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

### Milestone 2: library + trackers ✅
- [x] Add repo by URL, install/update/remove sources (done in Milestone 1)
- [x] Library with read progress and "continue reading"
- [x] Update checks for new chapters (re-fetch `getChapters` and diff; 0.8 has
      no `filterUpdatedManga`), in the background every 6 hours and on demand
- [x] State manager saved in SQLite; `keychain` encrypted with a key kept in
      the OS keyring
- [x] Dynamic UI: handle registry and a Svelte renderer for DUI forms
      (source menus, settings, tracker progress forms)
- [x] OAuth button: webview login with `paperback://` redirect interception;
      PKCE, code and implicit flows (real MyAnimeList and AniList logins
      and tracking work on Linux and Windows)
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

### Milestone 3: hardening ✅
- [x] Cloudflare flow tested live in the app on both platforms (through the
      Sources page's check button); the hidden-webview fallback hasn't been
      needed
- [x] Downloads (safe file names, resume): a queue worked through in the
      background (a chapter at a time per source), read offline from disk,
      in a folder you can change; optionally new chapters downloaded
      automatically and read ones deleted
- [x] Per-call timeouts and context memory limits; error reporting in the UI
      (failures by kind, background failures shown in a corner message, all
      of them in the log file)
- [x] ~~Bytecode caching for the ~700 KB bundles~~: not needed. Loading
      one and answering a call takes about 30 ms in all (measured with the
      CLI on AsuraScans, MangaDemon and MangaKatana), and the app loads each
      source once per run.

### Milestone 4: first release (0.1.0, marked pre-release) ✅
- [x] Tested on Linux and Windows
- [x] About section (version, data and log folders, bug report link) and a
      log file (`logs/screentone.log` in the data folder, plus the previous
      run's)
- [x] Per-call timeouts and error reporting in the UI (from Milestone 3)
- [x] Release builds via `tauri-action` on `v*` tags, into a draft GitHub
      release: AppImage, deb, rpm, NSIS and MSI
- [x] In-app updates (Tauri updater, signed with the project's key; the
      feed is `latest.json` on the `updates` branch)

### Later
- [ ] Windows code signing (through SignPath), so SmartScreen stops warning
- [ ] AUR package (ready in `packaging/aur`; waiting for AUR account
      registration to reopen), Flathub; winget once Windows builds are signed
- [x] `compat/v09`: Paperback 0.9 sources and trackers
- [ ] 0.9 search filters and sort options, managed collections (tracker
      lists), `processTitlesForUpdates`

## Privacy policy

screentone has no accounts, servers, analytics or crash reporting of its
own. Everything it keeps (your library, reading progress, settings, logins,
downloads, logs) stays on your computer. It connects only to:

- **Extension repositories you add**, to list their sources (when you open
  the Sources page) and download the ones you install or update.
- **The sites of the sources you install** (and the servers their covers
  and pages come from), when you browse, search or read, and in the
  background: titles in your library are checked for new
  chapters about every 6 hours, and queued downloads are fetched. Sources
  are third-party extensions that decide which of their site's pages to ask
  for; they can only reach the network through the app, and can't read your
  files.
- **Trackers you log in to** (such as Anilist or MyAnimeList, also
  extensions), to read and update your progress there. Nothing goes to a
  tracker until you log in and link a title.
- **GitHub**, to check for a new version of screentone
  (`raw.githubusercontent.com`) when the app starts, and to download it
  when you choose to install it. Turn the check off in Settings → About.

Links such as Project page or Report a bug open in your browser only when
you click them. The log file is never sent anywhere; attach it to a bug
report yourself if you want to.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io),
certificate by [SignPath Foundation](https://signpath.org).

Signing is being set up: until it is, the Windows builds are unsigned (see
[Install](#install)).

- Committers and reviewers: [TheyCallMePBJ](https://github.com/TheyCallMePBJ)
- Approvers: [TheyCallMePBJ](https://github.com/TheyCallMePBJ)

Only builds made by this repository's release workflow
(`.github/workflows/release.yml`), from the tagged source, are signed, and
each signing is approved by hand. What the app sends over the network is
described in the [privacy policy](#privacy-policy).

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
