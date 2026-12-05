<script lang="ts">
  // The sources a series is read from: switch between them, add another
  // source's copy, make one the main title, or detach one. Read chapters
  // are shared between them by chapter number.
  import {
    api,
    errorMessage,
    imageUrl,
    INTENT_TRACKING,
    type InstalledSource,
    type MangaState,
    type MangaTile,
  } from '../lib/api';
  import { go, href } from '../lib/router.svelte';
  import Modal from './Modal.svelte';
  import Spinner from './Spinner.svelte';

  let {
    source,
    manga,
    title,
    saved,
    onchange,
  }: {
    source: string;
    manga: string;
    title: string;
    saved: MangaState | null;
    onchange: (state: MangaState) => void;
  } = $props();

  let installed = $state<InstalledSource[]>([]);
  api.installedSources().then(
    (list) => (installed = list.filter((s) => ((s.intents ?? 0) & INTENT_TRACKING) === 0)),
    () => {},
  );
  const nameOf = (id: string) => installed.find((s) => s.id === id)?.name ?? id;

  let sources = $derived(saved?.entry?.sources ?? [{ source_id: source, manga_id: manga }]);
  let inLibrary = $derived(saved?.entry?.in_library ?? false);
  let isMain = $derived(sources[0]?.source_id === source && sources[0]?.manga_id === manga);
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function change(f: () => Promise<MangaState>) {
    busy = true;
    error = null;
    try {
      onchange(await f());
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  // ---- adding a source ----
  interface Found {
    source: InstalledSource;
    items: MangaTile[] | null;
    error: string | null;
  }
  let adding = $state(false);
  let query = $state('');
  let found = $state<Found[]>([]);
  let generation = 0;

  function startAdding() {
    adding = true;
    query = title;
    search();
  }

  function search(e?: SubmitEvent) {
    e?.preventDefault();
    const q = query.trim();
    if (!q) return;
    const gen = ++generation;
    const have = new Set(sources.map((s) => s.source_id));
    found = installed.filter((s) => !have.has(s.id)).map((s) => ({ source: s, items: null, error: null }));
    for (const f of found) {
      api.search(f.source.id, { title: q }, null).then(
        (page) => {
          if (gen === generation) f.items = page.items;
        },
        (err) => {
          if (gen === generation) f.error = errorMessage(err);
        },
      );
    }
  }

  function attach(from: InstalledSource, item: MangaTile) {
    adding = false;
    change(() => api.attachSource(source, manga, from.id, item.id, item.title, item.image));
  }
</script>

{#if inLibrary || sources.length > 1}
  <section class="sources">
    <h2>Sources</h2>
    <ul>
      {#each sources as s, i (s.source_id + '/' + s.manga_id)}
        {@const here = s.source_id === source && s.manga_id === manga}
        <li class:here data-source={s.source_id}>
          {#if here}
            <span class="name">{nameOf(s.source_id)}</span>
          {:else}
            <a
              class="name"
              href={href(['manga', s.source_id, s.manga_id])}
              onclick={(e) => {
                e.preventDefault();
                go(['manga', s.source_id, s.manga_id], undefined, true);
              }}>{nameOf(s.source_id)}</a
            >
          {/if}
          {#if i === 0 && sources.length > 1}<span class="badge">Main</span>{/if}
          {#if here && sources.length > 1}
            <span class="muted small">Showing</span>
            <span class="spacer"></span>
            {#if !isMain}
              <button class="btn small ghost" disabled={busy} onclick={() => change(() => api.setMainSource(source, manga))}>
                Make main
              </button>
            {/if}
            <button class="btn small ghost" disabled={busy} onclick={() => change(() => api.detachSource(source, manga))}>
              Remove
            </button>
          {/if}
        </li>
      {/each}
    </ul>
    <p class="muted small hint">
      {#if sources.length > 1}
        Chapters read on one source count on all of them. The main source's title and cover show in the library.
      {:else}
        Reading this from more than one source? Add the others here to keep them in one library entry.
      {/if}
    </p>
    <button class="btn small" disabled={busy || !installed.length} onclick={startAdding}>+ Add another source</button>
    {#if error}<p class="error">{error}</p>{/if}
  </section>
{/if}

{#if adding}
  <Modal title="Add another source" onclose={() => (adding = false)}>
    <form class="search" onsubmit={search}>
      <input class="input" bind:value={query} aria-label="Search other sources" />
      <button class="btn primary" disabled={!query.trim()}>Search</button>
    </form>
    {#if !found.length}
      <p class="muted">Every installed source is already added.</p>
    {/if}
    {#each found as f (f.source.id)}
      <div class="group" data-source={f.source.id}>
        <h3>{f.source.name}</h3>
        {#if f.error}
          <p class="error small">{f.error}</p>
        {:else if !f.items}
          <Spinner />
        {:else if !f.items.length}
          <p class="muted small">No results.</p>
        {:else}
          <ul class="results">
            {#each f.items as item (item.id)}
              <li>
                <button class="result" onclick={() => attach(f.source, item)}>
                  {#if item.image}<img src={imageUrl(f.source.id, item.image)} alt="" loading="lazy" />{:else}<span class="thumb"></span>{/if}
                  <span class="r-text">
                    <span>{item.title}</span>
                    {#if item.subtitle}<span class="muted small">{item.subtitle}</span>{/if}
                  </span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    {/each}
  </Modal>
{/if}

<style>
  .sources {
    margin: 26px 0 6px;
    max-width: 1100px;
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
  .sources ul {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }
  .sources li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 14px;
    min-height: 40px;
  }
  .sources li + li {
    border-top: 1px solid var(--border);
  }
  li.here .name {
    font-weight: 600;
  }
  .spacer {
    flex: 1;
  }
  .hint {
    margin: 8px 2px 10px;
  }
  .small {
    font-size: 0.85rem;
  }
  .error {
    color: var(--danger);
  }
  .search {
    display: flex;
    gap: 8px;
    margin-bottom: 14px;
  }
  .search .input {
    flex: 1;
  }
  .group h3 {
    font-size: 0.95rem;
    margin: 12px 0 6px;
  }
  .results {
    display: flex;
    flex-direction: column;
    gap: 2px;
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
    width: 40px;
    height: 58px;
    flex: none;
    object-fit: cover;
    border-radius: 4px;
    background: var(--surface-2);
  }
  .r-text {
    display: flex;
    flex-direction: column;
  }
</style>
