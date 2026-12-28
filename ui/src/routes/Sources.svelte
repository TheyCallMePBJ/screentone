<script lang="ts">
  import {
    api,
    errorMessage,
    INTENT_CLOUDFLARE,
    INTENT_SETTINGS,
    INTENT_TRACKING,
    type CloudflareOutcome,
    type InstalledSource,
    type RepoIndex,
  } from '../lib/api';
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
  /** Source whose Cloudflare check window is open. */
  let checking = $state<string | null>(null);
  /** How the last check went, per source. */
  let checked = $state<Record<string, string>>({});

  const OUTCOMES: Record<CloudflareOutcome, string> = {
    passed: 'Check passed.',
    not_needed: "The site didn't ask for a check right now.",
    closed: 'The window was closed before the check finished.',
  };

  async function cloudflareCheck(id: string) {
    checking = id;
    delete checked[id];
    try {
      checked[id] = OUTCOMES[await api.solveCloudflare(id)];
    } catch (e) {
      checked[id] = errorMessage(e);
    } finally {
      checking = null;
    }
  }

  async function refresh() {
    [repos, installed] = await Promise.all([api.repos(), api.installedSources()]);
    for (const r of repos) if (!indexes[r]) loadIndex(r);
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
      placeholder="Repository URL (Paperback 0.8 or 0.9)"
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
                v{s.version} · Paperback {s.api ?? '0.8'} · {s.repo}{(s.intents ?? 0) & INTENT_TRACKING ? ' · Tracker' : ''}
              </span>
              {#if checked[s.id]}<span class="small checked">{checked[s.id]}</span>{/if}
            </div>
            {#if (s.intents ?? 0) & INTENT_CLOUDFLARE}
              <button
                class="btn small"
                data-action="cloudflare"
                title="Open the site in a window to pass its Cloudflare check"
                disabled={checking !== null}
                onclick={() => cloudflareCheck(s.id)}
              >
                {checking === s.id ? 'Waiting for the check…' : 'Cloudflare check'}
              </button>
            {/if}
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
        {#if index && !('error' in index)}<span class="muted small" data-api={index.api}>Paperback {index.api}</span>{/if}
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
              {:else if mine.repo !== repo}
                <!-- Versions of different repos (often 0.8 and 0.9) don't compare. -->
                <button
                  class="btn small"
                  data-action="switch"
                  title="Replaces the copy installed from {mine.repo}"
                  onclick={() => act(s.id, 'Switching…', () => api.installSource(repo, s.id))}>Use this one</button
                >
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
</div>

<style>
  .checked {
    color: var(--text);
  }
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
