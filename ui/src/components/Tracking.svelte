<script lang="ts">
  // The manga page's tracker panel: link the title to a tracker's title (MAL,
  // Anilist, …), see and edit progress there. Read chapters sync by
  // themselves once linked.
  import { onDestroy, untrack } from 'svelte';
  import {
    api,
    errorMessage,
    imageUrl,
    INTENT_TRACKING,
    onTrackersSynced,
    type InstalledSource,
    type MangaTile,
    type TrackedProgress,
    type TrackerLink,
  } from '../lib/api';
  import { href } from '../lib/router.svelte';
  import DuiForm from './DuiForm.svelte';
  import Modal from './Modal.svelte';
  import Spinner from './Spinner.svelte';

  let { source, manga, title, cover }: { source: string; manga: string; title: string; cover: string } = $props();

  let trackers = $state<InstalledSource[]>([]);
  let links = $state<TrackerLink[]>([]);
  /** Tracker id → progress there (null: not on the user's lists), or an error. */
  let remote = $state<Record<string, TrackedProgress | null | { error: string }>>({});
  let error = $state<string | null>(null);

  let linking = $state<InstalledSource | null>(null);
  let query = $state('');
  let results = $state<MangaTile[] | null>(null);
  let searching = $state(false);
  let searchError = $state<string | null>(null);
  let editing = $state<{ tracker: InstalledSource; link: TrackerLink } | null>(null);

  let linkFor = $derived(Object.fromEntries(links.map((l) => [l.tracker_id, l])) as Record<string, TrackerLink>);

  async function load() {
    try {
      const installed = await api.installedSources();
      // A tracker's own titles aren't tracked.
      trackers = installed.filter((s) => ((s.intents ?? 0) & INTENT_TRACKING) !== 0);
      if (trackers.some((t) => t.id === source)) trackers = [];
      if (!trackers.length) return;
      links = await api.trackerLinks(source, manga);
      for (const l of links) loadRemote(l);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function loadRemote(l: TrackerLink) {
    try {
      remote[l.tracker_id] = await api.trackedProgress(l.tracker_id, l.tracker_manga_id);
    } catch (e) {
      remote[l.tracker_id] = { error: errorMessage(e) };
    }
  }

  function startLink(t: InstalledSource) {
    linking = t;
    query = title;
    results = null;
    search();
  }

  async function search(e?: SubmitEvent) {
    e?.preventDefault();
    if (!linking || !query.trim()) return;
    searching = true;
    searchError = null;
    try {
      results = (await api.search(linking.id, { title: query.trim() }, null)).items;
    } catch (err) {
      searchError = errorMessage(err);
    } finally {
      searching = false;
    }
  }

  async function link(item: MangaTile) {
    if (!linking) return;
    const tracker = linking;
    try {
      links = await api.linkTracker(source, manga, title, cover, tracker.id, item.id, item.title);
      linking = null;
      const l = links.find((x) => x.tracker_id === tracker.id);
      if (l) loadRemote(l);
    } catch (err) {
      searchError = errorMessage(err);
    }
  }

  async function unlink(t: InstalledSource) {
    try {
      links = await api.unlinkTracker(source, manga, t.id);
      delete remote[t.id];
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function summary(p: TrackedProgress | null | { error: string } | undefined): string {
    if (p === undefined) return '…';
    if (p === null) return 'Not on your lists yet';
    if ('error' in p) return p.error;
    const parts = [p.list, p.last_read_chapter ? `Chapter ${p.last_read_chapter}` : 'No chapters read'];
    if (p.rating) parts.push(`★ ${p.rating}`);
    return parts.filter(Boolean).join(' · ');
  }

  $effect(() => {
    void source;
    void manga;
    links = [];
    remote = {};
    untrack(load);
  });

  const unlisten = onTrackersSynced(async () => {
    if (!trackers.length) return;
    links = await api.trackerLinks(source, manga);
    for (const l of links) loadRemote(l);
  });
  onDestroy(() => unlisten.then((f) => f()));
</script>

{#if trackers.length}
  <section class="tracking">
    <h2>Tracking</h2>
    {#if error}<p class="error">{error}</p>{/if}
    <ul>
      {#each trackers as t (t.id)}
        {@const l = linkFor[t.id]}
        <li data-tracker={t.id}>
          <div class="info">
            <span class="name">{t.name}</span>
            {#if l}
              <span class="linked">{l.title || l.tracker_manga_id}</span>
              <span class="muted small remote">{summary(remote[t.id])}</span>
              {#if l.pending}
                <span class="small pending" title={l.last_error ?? ''}>
                  {l.pending === 1 ? '1 chapter' : `${l.pending} chapters`} waiting to sync{l.last_error ? ` · ${l.last_error}` : ''}
                </span>
              {/if}
            {:else}
              <span class="muted small">Not linked. Chapters you read sync once it is.</span>
            {/if}
          </div>
          {#if l}
            <button class="btn small" onclick={() => (editing = { tracker: t, link: l })}>Edit progress</button>
            <button class="btn small ghost" onclick={() => unlink(t)}>Unlink</button>
          {:else}
            <button class="btn small" onclick={() => startLink(t)}>Link</button>
          {/if}
        </li>
      {/each}
    </ul>
    <p class="muted small">
      Log in to a tracker in its <a href={href(['sources', trackers[0].id, 'settings'])}>settings</a>{trackers.length > 1
        ? ' (Sources → Settings)'
        : ''}.
    </p>
  </section>
{/if}

{#if linking}
  <Modal title="Link to {linking.name}" onclose={() => (linking = null)}>
    <form class="search" onsubmit={search}>
      <input class="input" bind:value={query} aria-label="Search {linking.name}" />
      <button class="btn primary" disabled={searching || !query.trim()}>Search</button>
    </form>
    {#if searching}
      <Spinner />
    {:else if searchError}
      <p class="error">{searchError}</p>
    {:else if results}
      {#if results.length}
        <ul class="results">
          {#each results as item (item.id)}
            <li>
              <button class="result" onclick={() => link(item)}>
                {#if item.image}<img src={imageUrl(linking.id, item.image)} alt="" loading="lazy" />{:else}<span class="thumb"></span>{/if}
                <span class="r-text">
                  <span class="r-title">{item.title}</span>
                  {#if item.subtitle}<span class="muted small">{item.subtitle}</span>{/if}
                </span>
              </button>
            </li>
          {/each}
        </ul>
      {:else}
        <p class="muted">Nothing found. Try another title.</p>
      {/if}
    {/if}
  </Modal>
{/if}

{#if editing}
  {@const e = editing}
  <Modal title="{e.tracker.name}: {e.link.title || e.link.tracker_manga_id}" onclose={() => (editing = null)}>
    <DuiForm
      source={e.tracker.id}
      open={() => api.progressForm(e.tracker.id, e.link.tracker_manga_id)}
      submitLabel="Save to {e.tracker.name}"
      onsubmitted={() => {
        const link = e.link;
        editing = null;
        loadRemote(link);
      }}
    />
  </Modal>
{/if}

<style>
  .tracking {
    margin: 26px 0 6px;
  }
  h2 {
    font-size: 1.1rem;
    margin: 0 0 10px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .tracking ul {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
    max-width: 1100px;
  }
  .tracking li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
  }
  .tracking li + li {
    border-top: 1px solid var(--border);
  }
  .info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .name {
    font-weight: 600;
  }
  .small {
    font-size: 0.85rem;
  }
  .pending {
    color: var(--warning-text);
  }
  .search {
    display: flex;
    gap: 8px;
    margin-bottom: 14px;
  }
  .search .input {
    flex: 1;
  }
  .results {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 60vh;
    overflow-y: auto;
  }
  .result {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 6px;
    border: none;
    border-radius: 8px;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .result:hover,
  .result:focus-visible {
    background: var(--surface-2);
  }
  .result img,
  .thumb {
    width: 44px;
    height: 64px;
    flex: none;
    object-fit: cover;
    border-radius: 4px;
    background: var(--surface-2);
  }
  .r-text {
    display: flex;
    flex-direction: column;
  }
  .error {
    color: var(--danger);
  }
</style>
