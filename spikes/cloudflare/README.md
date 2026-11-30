# Cloudflare spike

It checks that a Cloudflare challenge can be passed in the native webview
(WebKitGTK on Linux, WebView2 on Windows), that `cf_clearance` (HttpOnly) can
be read back, and that a source keeps working once the webview's cookies and
user agent are copied into reqwest. It uses wry 0.55 and tao 0.35, the
versions Tauri 2.11 uses.

It isn't part of the main workspace, so CI doesn't need webview libraries.

```sh
cd spikes/cloudflare
cargo run -- --manga solo-leveling-ce13e3a9
```

A window opens and closes by itself once the page loads past the
challenge. If Cloudflare shows a checkbox, click it. The program prints
`PASS` or `FAIL`. Look for these lines:

- `slow cookie read: …` / `cookie read failed: …`: the webview cookie API
  is misbehaving (there's a report of it hanging on Windows).
- `[after] details: …`: the real extension call succeeded.

Useful flags: `--url <page>` (open a specific page instead of the source's
bypass request), `--all-cookies` (use `cookies()` instead of
`cookies_for_url()`), `--data-dir <dir>` (default: a temp folder; delete it
to start with an empty webview profile).

On Windows you need the WebView2 runtime (preinstalled on Windows 10/11) and
the MSVC toolchain.
