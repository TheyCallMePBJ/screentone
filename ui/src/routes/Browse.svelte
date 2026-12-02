<script lang="ts">
  import { untrack } from 'svelte';
  import { api, type HomeSection, type SourceMeta } from '../lib/api';
  import { go, href } from '../lib/router.svelte';
  import { forget, recall, remember } from '../lib/pagecache';
  import Cover from '../components/Cover.svelte';
  import ErrorNotice from '../components/ErrorNotice.svelte';
  import Spinner from '../components/Spinner.svelte';

  let { source }: { source: string } = $props();

  let meta = $state<SourceMeta | null>(null);
  let sections = $state<HomeSection[]>([]);
  let loading = $state(true);
  let error = $state<unknown>(null);
  let query = $state('');
  let generation = 0;

  const cacheKey = (s: string) => JSON.stringify(['home', s]);

  async function load(fresh = true) {
    const gen = ++generation;
    if (!fresh) {
      // Shown again as it was (coming back from a title or another tab).
      const saved = recall<{ meta: SourceMeta; sections: HomeSection[] }>(cacheKey(source));
      if (saved) {
        meta = saved.meta;
        sections = saved.sections;
        loading = false;
        error = null;
        return;
      }
    }
    forget(cacheKey(source));
    loading = true;
    error = null;
    sections = [];
    try {
      meta = await api.sourceInfo(source);
      if (gen !== generation) return;
      if (!meta.capabilities.home_sections) return;
      // Sections stream in, often first empty and then again with items;
      // keep each in the position where it first appeared.
      await api.homeSections(source, (s) => {
        if (gen !== generation) return;
        const i = sections.findIndex((x) => x.id === s.id);
        if (i === -1) sections.push(s);
        else sections[i] = s;
      });
      if (gen === generation && meta) remember(cacheKey(source), $state.snapshot({ meta, sections }));
    } catch (e) {
      if (gen === generation) error = e;
    } finally {
      if (gen === generation) loading = false;
    }
  }

  $effect(() => {
    void source;
    untrack(() => load(false));
  });

  function search(e: SubmitEvent) {
    e.preventDefault();
    go(['search', source], { q: query.trim() });
  }
</script>

<div class="page">
  <div class="page-header">
    <h1>{meta?.name ?? source}</h1>
    <form class="search" onsubmit={search}>
      <input class="input" type="search" placeholder="Search {meta?.name ?? ''}" bind:value={query} aria-label="Search" />
      <a class="btn" href={href(['search', source])}>Filters</a>
      <button type="button" class="btn ghost" title="Reload this page" aria-label="Reload" disabled={loading} onclick={() => load()}>↻</button>
    </form>
  </div>

  {#if meta && !meta.capabilities.home_sections && !loading && !error}
    <p class="muted">This source has no home page. Use search to find titles.</p>
  {/if}

  {#each sections as section (section.id)}
    {#if section.items.length}
      <section class:featured={section.layout === 'featured'}>
        <div class="section-head">
          <h2>{section.title}</h2>
          {#if section.has_more}
            <a class="btn small ghost" href={href(['browse', source, 'section', section.id], { title: section.title })}>More →</a>
          {/if}
        </div>
        <div class="shelf">
          {#each section.items as tile (tile.id)}
            <div class="item"><Cover {source} {tile} large={section.layout === 'featured'} /></div>
          {/each}
        </div>
      </section>
    {/if}
  {/each}

  {#if error}
    <ErrorNotice {error} {source} onretry={() => load()} />
  {:else if loading}
    <Spinner label={sections.length ? 'Loading more sections…' : 'Loading…'} />
  {/if}
</div>

<style>
  .search {
    display: flex;
    gap: 8px;
    margin-left: auto;
    flex: 1;
    max-width: 460px;
  }
  .search .input {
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
  .shelf {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: var(--cover);
    gap: 14px;
    overflow-x: auto;
    padding-bottom: 8px;
    scroll-snap-type: x proximity;
  }
  .featured .shelf {
    grid-auto-columns: calc(var(--cover) * 1.35);
  }
  .item {
    scroll-snap-align: start;
    min-width: 0;
  }
</style>
