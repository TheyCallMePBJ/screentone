<script lang="ts">
  import { api, errorMessage, INTENT_SETTINGS, INTENT_TRACKING, type InstalledSource, type RepoIndex } from '../lib/api';
  import { href } from '../lib/router.svelte';
  import Spinner from '../components/Spinner.svelte';

  let repoInput = $state('');
  let adding = $state(false);
  let addError = $state<string | null>(null);

  let repos = $state<string[]>([]);
  let indexes = $state<Record<string, RepoIndex | { error: string } | undefined>>({});
  let installed = $state<InstalledSource[]>([]);
  /** Source id → action in progress. */
  let busy = $state<Record<string, string>>({});
  let actionError = $state<string | null>(null);
  let cacheSize = $state<number | null>(null);

  async function refresh() {
    [repos, installed] = await Promise.all([api.repos(), api.installedSources()]);
    for (const r of repos) if (!indexes[r]) loadIndex(r);
    cacheSize = await api.imageCacheSize();
  }

  async function loadIndex(repo: string) {
    indexes[repo] = undefined;
    try {
      indexes[repo] = await api.repoIndex(repo, false);
    } catch (e) {
      indexes[repo] = { error: errorMessage(e) };
    }
  }

  async function addRepo(e: SubmitEvent) {
    e.preventDefault();
    const url = repoInput.trim();
    if (!url) return;
    adding = true;
    addError = null;
    try {
      await api.repoIndex(url, true);
      repoInput = '';
      await refresh();
    } catch (err) {
      addError = errorMessage(err);
    } finally {
      adding = false;
    }
  }

  async function act(id: string, label: string, f: () => Promise<unknown>) {
    busy[id] = label;
    actionError = null;
    try {
      await f();
      installed = await api.installedSources();
    } catch (e) {
      actionError = `${id}: ${errorMessage(e)}`;
    } finally {
      delete busy[id];
    }
  }

  async function removeRepo(url: string) {
    await api.removeRepo(url);
    delete indexes[url];
    await refresh();
  }

  async function clearCache() {
    await api.clearImageCache();
    cacheSize = await api.imageCacheSize();
  }

  function formatBytes(n: number): string {
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
    if (n < 1024 * 1024 * 1024) return `${(n / 1024 / 1024).toFixed(1)} MB`;
    return `${(n / 1024 / 1024 / 1024).toFixed(2)} GB`;
  }

  /** Simple semver-ish comparison: is `a` newer than `b`? */
  function newer(a: string, b: string): boolean {
    const pa = a.split(/[.-]/).map((x) => parseInt(x, 10) || 0);
    const pb = b.split(/[.-]/).map((x) => parseInt(x, 10) || 0);
    for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
      const d = (pa[i] ?? 0) - (pb[i] ?? 0);
      if (d) return d > 0;
    }
    return false;
  }

  refresh();
</script>

<div class="page">
  <div class="page-header"><h1>Sources</h1></div>

  <form class="add" onsubmit={addRepo}>
    <input
      class="input"
      placeholder="Repository URL, e.g. https://example.github.io/extensions/0.8"
      bind:value={repoInput}
      disabled={adding}
      aria-label="Repository URL"
    />
    <button class="btn primary" disabled={adding || !repoInput.trim()}>
      {adding ? 'Adding…' : 'Add repository'}
    </button>
  </form>
  {#if addError}<p class="error">{addError}</p>{/if}
  {#if actionError}<p class="error">{actionError}</p>{/if}

  {#if installed.length}
    <section>
      <h2>Installed</h2>
      <ul class="list">
        {#each installed as s (s.id)}
          <li>
            <div class="info">
              <span class="name">{s.name}</span>
              <span class="muted small">
                v{s.version} · {s.repo}{(s.intents ?? 0) & INTENT_TRACKING ? ' · Tracker' : ''}
              </span>
            </div>
            {#if (s.intents ?? 0) & (INTENT_SETTINGS | INTENT_TRACKING)}
              <a class="btn small" href={href(['sources', s.id, 'settings'])}>Settings</a>
            {/if}
            <button class="btn small" disabled={!!busy[s.id]} onclick={() => act(s.id, 'Removing…', () => api.removeSource(s.id))}>
              {busy[s.id] ?? 'Remove'}
            </button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  {#each repos as repo (repo)}
    {@const index = indexes[repo]}
    <section>
      <div class="repo-head">
        <h2 class="repo-url">{repo}</h2>
        <button class="btn small ghost" onclick={() => loadIndex(repo)}>Refresh</button>
        <button class="btn small ghost" onclick={() => removeRepo(repo)}>Remove</button>
      </div>
      {#if index === undefined}
        <Spinner />
      {:else if 'error' in index}
        <p class="error">{index.error}</p>
      {:else}
        <ul class="list">
          {#each index.sources as s (s.id)}
            {@const mine = installed.find((i) => i.id === s.id)}
            <li>
              <div class="info">
                <span class="name">
                  {s.name}
                  {#each s.tags ?? [] as t (t.text)}<span class="badge {t.type}">{t.text}</span>{/each}
                </span>
                <span class="muted small">v{s.version}{s.author ? ` · ${s.author}` : ''}{s.desc ? ` · ${s.desc}` : ''}</span>
              </div>
              {#if busy[s.id]}
                <button class="btn small" disabled>{busy[s.id]}</button>
              {:else if !mine}
                <button class="btn small primary" onclick={() => act(s.id, 'Installing…', () => api.installSource(repo, s.id))}>Install</button>
              {:else if newer(s.version, mine.version)}
                <button class="btn small primary" onclick={() => act(s.id, 'Updating…', () => api.installSource(repo, s.id))}>Update to v{s.version}</button>
              {:else}
                <span class="muted small">Installed</span>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
    </section>
  {/each}

  <section>
    <h2>Storage</h2>
    <p class="muted">
      Image cache: {cacheSize === null ? '…' : formatBytes(cacheSize)}
      <button class="btn small" onclick={clearCache} disabled={!cacheSize}>Clear</button>
    </p>
  </section>
</div>

<style>
  .add {
    display: flex;
    gap: 8px;
    max-width: 760px;
  }
  .add .input {
    flex: 1;
  }
  section {
    margin-top: 28px;
    max-width: 900px;
  }
  .repo-head {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .repo-url {
    font-size: 1rem;
    word-break: break-all;
    flex: 1;
  }
  .list {
    list-style: none;
    padding: 0;
    margin: 10px 0 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 14px;
  }
  .list li + li {
    border-top: 1px solid var(--border);
  }
  .info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .name {
    font-weight: 600;
    display: flex;
    gap: 6px;
    align-items: center;
    flex-wrap: wrap;
  }
  .small {
    font-size: 0.85rem;
  }
  .info .small {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .error {
    color: var(--danger);
    white-space: pre-wrap;
  }
</style>
