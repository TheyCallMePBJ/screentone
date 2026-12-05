<script lang="ts">
  // Searches every installed source at once (trackers aside), one row of
  // results per source.
  import { untrack } from 'svelte';
  import { api, INTENT_TRACKING, type InstalledSource, type MangaTile } from '../lib/api';
  import { recall, remember } from '../lib/pagecache';
  import { backTo, go, href } from '../lib/router.svelte';
  import Cover from '../components/Cover.svelte';
  import ErrorNotice from '../components/ErrorNotice.svelte';
  import Spinner from '../components/Spinner.svelte';

  let { q }: { q: string } = $props();

  interface Row {
    source: InstalledSource;
    items: MangaTile[] | null;
    more: boolean;
    error: unknown;
  }

  let text = $state(untrack(() => q));
  let rows = $state<Row[] | null>(null);
  let sourcesError = $state<unknown>(null);
  let generation = 0;
  const cacheKey = (query: string) => JSON.stringify(['search-all', query]);

  async function searchOne(row: Row, query: string, gen: number) {
    row.items = null;
    row.error = null;
    try {
      const page = await api.search(row.source.id, { title: query }, null);
      if (gen !== generation) return;
      row.items = page.items;
      row.more = page.next !== null;
    } catch (e) {
      if (gen === generation) row.error = e;
    }
    if (gen === generation && rows?.every((r) => r.items || r.error)) {
      // Kept without errors, which are worth trying again.
      if (rows.every((r) => r.items)) remember(cacheKey(query), $state.snapshot(rows));
    }
  }

  async function run(query: string) {
    const gen = ++generation;
    sourcesError = null;
    if (!query) {
      rows = null;
      return;
    }
    const saved = recall<Row[]>(cacheKey(query));
    if (saved) {
      rows = saved;
      return;
    }
    try {
      const installed = (await api.installedSources()).filter((s) => ((s.intents ?? 0) & INTENT_TRACKING) === 0);
      if (gen !== generation) return;
      rows = installed.map((source) => ({ source, items: null, more: false, error: null }));
      for (const row of rows) searchOne(row, query, gen);
    } catch (e) {
      if (gen === generation) sourcesError = e;
    }
  }

  $effect(() => {
    const query = q.trim();
    untrack(() => {
      text = q;
      run(query);
    });
  });

  function submit(e: SubmitEvent) {
    e.preventDefault();
    go(['search'], { q: text.trim() }, true);
  }

  // Sources with results first, in install order; then the rest.
  let ordered = $derived(
    rows ? [...rows.filter((r) => !(r.items && r.items.length === 0)), ...rows.filter((r) => r.items?.length === 0)] : [],
  );
</script>

<div class="page">
  <div class="page-header">
    <a class="btn ghost" href={href(['browse'])} aria-label="Back" onclick={(e) => {
        e.preventDefault();
        backTo(['browse']);
      }}>←</a>
    <form class="bar" onsubmit={submit}>
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input" type="search" placeholder="Search all sources" bind:value={text} aria-label="Search all sources" autofocus />
      <button class="btn primary">Search</button>
    </form>
  </div>

  {#if sourcesError}
    <ErrorNotice error={sourcesError} onretry={() => run(q.trim())} />
  {:else if !q.trim()}
    <p class="muted">Type a title to search every installed source.</p>
  {:else if rows && rows.length === 0}
    <p class="muted">No sources installed. <a href={href(['sources'])}>Add one</a> to search.</p>
  {:else if rows}
    {#each ordered as row (row.source.id)}
      <section data-source={row.source.id}>
        <div class="section-head">
          <h2>{row.source.name}</h2>
          {#if row.items?.length}
            <a class="btn small ghost" href={href(['search', row.source.id], { q: q.trim() })}>
              {row.more ? 'More →' : 'Open →'}
            </a>
          {/if}
        </div>
        {#if row.error}
          <ErrorNotice error={row.error} source={row.source.id} onretry={() => searchOne(row, q.trim(), generation)} />
        {:else if !row.items}
          <Spinner />
        {:else if row.items.length === 0}
          <p class="muted small">No results.</p>
        {:else}
          <div class="shelf">
            {#each row.items as tile (tile.id)}
              <div class="item"><Cover source={row.source.id} {tile} /></div>
            {/each}
          </div>
        {/if}
      </section>
    {/each}
  {/if}
</div>

<style>
  .bar {
    display: flex;
    gap: 8px;
    flex: 1;
    max-width: 720px;
  }
  .bar .input {
    flex: 1;
  }
  section {
    margin-bottom: 26px;
  }
  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 10px;
  }
  h2 {
    font-size: 1.1rem;
    margin: 0;
  }
  .small {
    font-size: 0.85rem;
  }
  .shelf {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: var(--cover);
    gap: 14px;
    overflow-x: auto;
    padding-bottom: 8px;
  }
  .item {
    min-width: 0;
  }
</style>
