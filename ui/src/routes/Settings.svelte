<script lang="ts">
  // App settings: what titles start with in the reader and chapter list,
  // and storage.
  import CategoryManager from '../components/CategoryManager.svelte';
  import DownloadsPanel from '../components/DownloadsPanel.svelte';
  import { formatBytes } from '../lib/format';
  import { setSortByMainSource, setUnreadFirst, sortByMainSource, unreadFirst } from '../lib/libraryprefs';
  import { api, errorMessage, type AppInfo } from '../lib/api';
  import { appUpdate, autoCheck, checkForAppUpdate, installAppUpdate, setAutoCheck } from '../lib/appupdate.svelte';

  let checkAtStart = $state(autoCheck());
  let unreadOnTop = $state(unreadFirst());
  let otherSourcesCount = $state(!sortByMainSource());
  import { defaults, setDefault, type Settings } from '../lib/settings.svelte';
  import Spinner from '../components/Spinner.svelte';

  const d = defaults();
  let v = $derived(d.values);

  let info = $state<AppInfo | null>(null);
  api.appInfo().then((i) => (info = i), () => {});
  let openError = $state<string | null>(null);

  async function opening(f: () => Promise<void>) {
    openError = null;
    try {
      await f();
    } catch (e) {
      openError = errorMessage(e);
    }
  }

  let cacheSize = $state<number | null>(null);
  api.imageCacheSize().then((n) => (cacheSize = n), () => {});

  async function clearCache() {
    await api.clearImageCache();
    cacheSize = await api.imageCacheSize();
  }

  type Choice<K extends keyof Settings> = { key: K; legend: string; options: [Settings[K], string][] };
  const choices = [
    { key: 'mode', legend: 'Mode', options: [['strip', 'Long strip'], ['paged', 'Pages']] },
    { key: 'direction', legend: 'Page direction', options: [['rtl', 'Right to left'], ['ltr', 'Left to right']] },
    { key: 'spread', legend: 'Pages shown', options: [['single', 'One'], ['double', 'Two (spread)']] },
    { key: 'fit', legend: 'Page fit', options: [['height', 'Height'], ['width', 'Width'], ['original', 'Original size']] },
  ] as Choice<keyof Settings>[];
</script>

<div class="page narrow">
  <div class="page-header"><h1>Settings</h1></div>

  {#if !d.loaded}
    <Spinner />
  {:else}
    <section>
      <h2>Reader</h2>
      <p class="muted small">
        What titles open with. A title whose settings you changed in the reader keeps its own (the reader's
        <em>Reset to defaults</em> brings it back to these).
      </p>
      <div class="card">
        {#each choices as c (c.key)}
          <div class="setting" data-setting={c.key} role="radiogroup" aria-labelledby="label-{c.key}">
            <span class="label" id="label-{c.key}">{c.legend}</span>
            <div class="options">
              {#each c.options as [value, label] (value)}
                <label>
                  <input
                    type="radio"
                    name="default-{c.key}"
                    {value}
                    checked={v[c.key] === value}
                    onchange={() => setDefault(c.key, value)}
                  />
                  {label}
                </label>
              {/each}
            </div>
          </div>
        {/each}
        <div class="setting" data-setting="stripWidth">
          <span class="label">Long strip width</span>
          <div class="options">
            <input
              type="range"
              min="400"
              max="2000"
              step="50"
              value={v.stripWidth || 900}
              disabled={v.stripWidth === 0}
              aria-label="Long strip width"
              onchange={(e) => setDefault('stripWidth', e.currentTarget.valueAsNumber)}
            />
            <span class="value">{v.stripWidth ? `${v.stripWidth}px` : 'Full'}</span>
            <label>
              <input
                type="checkbox"
                checked={v.stripWidth === 0}
                onchange={(e) => setDefault('stripWidth', e.currentTarget.checked ? 0 : 900)}
              />
              Full width
            </label>
          </div>
        </div>
        <div class="setting" data-setting="stripGap">
          <span class="label">Gap between strip pages</span>
          <div class="options">
            <input
              type="range"
              min="0"
              max="40"
              step="2"
              value={v.stripGap}
              aria-label="Gap between strip pages"
              onchange={(e) => setDefault('stripGap', e.currentTarget.valueAsNumber)}
            />
            <span class="value">{v.stripGap}px</span>
          </div>
        </div>
      </div>
    </section>

    <section>
      <h2>Chapter list</h2>
      <div class="card">
        <div class="setting" data-setting="chapterOrder" role="radiogroup" aria-labelledby="label-order">
          <span class="label" id="label-order">Order</span>
          <div class="options">
            {#each [['newest', 'Newest first'], ['oldest', 'Oldest first']] as const as [value, label] (value)}
              <label>
                <input
                  type="radio"
                  name="default-chapterOrder"
                  {value}
                  checked={v.chapterOrder === value}
                  onchange={() => setDefault('chapterOrder', value)}
                />
                {label}
              </label>
            {/each}
          </div>
        </div>
      </div>
    </section>
  {/if}

  <section data-section="library">
    <h2>Library</h2>
    <div class="card">
      <label class="setting" data-setting="unreadFirst">
        <span class="path">
          <span>Unread titles first</span>
          <span class="muted small">Titles with unread chapters are listed above caught-up ones, each in the library's sort order.</span>
        </span>
        <input type="checkbox" bind:checked={unreadOnTop} onchange={() => setUnreadFirst(unreadOnTop)} />
      </label>
      <label class="setting" data-setting="otherSourcesSort">
        <span class="path">
          <span>Other sources count for Latest update</span>
          <span class="muted small">A series read from several sources sorts by the newest chapter of any of them. Off: only its main source's.</span>
        </span>
        <input type="checkbox" bind:checked={otherSourcesCount} onchange={() => setSortByMainSource(!otherSourcesCount)} />
      </label>
    </div>
  </section>

  <section data-section="categories">
    <h2>Library categories</h2>
    <p class="muted small">Sections for the library, shown as tabs there. Put a title in them from its page.</p>
    <CategoryManager />
  </section>

  <section data-section="downloads">
    <h2>Downloads</h2>
    <p class="muted small">Downloaded chapters read without a connection. Download them from a title's page.</p>
    <DownloadsPanel />
  </section>

  <section data-section="storage">
    <h2>Storage</h2>
    <div class="card">
      <div class="line">
        <span>Image cache: {cacheSize === null ? '…' : formatBytes(cacheSize)}</span>
        <button class="btn small" onclick={clearCache} disabled={!cacheSize}>Clear</button>
      </div>
      {#if info}
        <div class="line">
          <span class="path">
            <span>Library and settings</span>
            <code>{info.data_dir}</code>
          </span>
          <button class="btn small" onclick={() => opening(() => api.openFolder('data'))}>Open folder</button>
        </div>
      {/if}
    </div>
  </section>

  {#if info}
    <section class="about">
      <h2>About</h2>
      <div class="card">
        <div class="line">
          <span><strong>screentone</strong> {info.version}</span>
          <button class="btn small" onclick={() => opening(() => api.openLink(info!.repository))}>Project page</button>
        </div>
        <div class="line" data-setting="appUpdates">
          <span class="path">
            <span>
              {#if appUpdate.checking}
                Checking for updates…
              {:else if appUpdate.installing}
                Downloading {appUpdate.available?.version}{appUpdate.progress !== null
                  ? ` · ${Math.round(appUpdate.progress * 100)}%`
                  : '…'}
              {:else if appUpdate.available?.managed_by}
                Version {appUpdate.available.version} is out. Update it with your package manager (this copy came from {appUpdate.available.managed_by}).
              {:else if appUpdate.available}
                Version {appUpdate.available.version} is out.
              {:else if appUpdate.checked}
                This is the latest version.
              {:else}
                Updates
              {/if}
            </span>
            {#if appUpdate.error}<span class="error small">{appUpdate.error}</span>{/if}
            <label class="small muted">
              <input type="checkbox" bind:checked={checkAtStart} onchange={() => setAutoCheck(checkAtStart)} />
              Check when the app starts
            </label>
          </span>
          <span class="buttons">
            {#if appUpdate.available}
              <button class="btn small ghost" onclick={() => opening(() => api.openLink(appUpdate.available!.page))}>What's new</button>
              {#if appUpdate.available.can_install}
                <button class="btn small primary" disabled={appUpdate.installing} onclick={installAppUpdate}>Install and restart</button>
              {:else if !appUpdate.available.managed_by}
                <button class="btn small primary" onclick={() => opening(() => api.openLink(appUpdate.available!.page))}>Download</button>
              {/if}
            {:else}
              <button class="btn small" disabled={appUpdate.checking} onclick={checkForAppUpdate}>Check for updates</button>
            {/if}
          </span>
        </div>
        <div class="line">
          <span class="path">
            <span>Log (attach it to bug reports; the one before it is kept next to it)</span>
            <code>{info.log_file}</code>
          </span>
          <span class="buttons">
            <button class="btn small" onclick={() => opening(() => api.openLink(`${info!.repository}/issues`))}>Report a bug</button>
            <button class="btn small" onclick={() => opening(() => api.openFolder('logs'))}>Open folder</button>
          </span>
        </div>
        <div class="line muted small">
          <span>Free software under the {info.license.replace(' OR ', ' or ')} licences. Not affiliated with Paperback.</span>
        </div>
      </div>
      {#if openError}<p class="error small">{openError}</p>{/if}
    </section>
  {/if}
</div>

<style>
  .narrow {
    max-width: 760px;
  }
  section {
    margin-bottom: 28px;
  }
  h2 {
    font-size: 1.1rem;
    margin: 0 0 6px;
  }
  .small {
    font-size: 0.85rem;
  }
  section > p {
    margin: 0 0 10px;
  }
  .card {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }
  .setting,
  .line {
    padding: 12px 14px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .line + .line {
    border-top: 1px solid var(--border);
  }
  .path {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  .path code {
    font-size: 0.8rem;
    color: var(--muted);
    overflow-wrap: anywhere;
    -webkit-user-select: text;
    user-select: text;
  }
  .buttons {
    display: flex;
    gap: 8px;
  }
  .setting + .setting {
    border-top: 1px solid var(--border);
  }
  .options {
    display: flex;
    align-items: center;
    gap: 14px;
    flex-wrap: wrap;
  }
  .options label {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .value {
    min-width: 4em;
    color: var(--muted);
  }
</style>
