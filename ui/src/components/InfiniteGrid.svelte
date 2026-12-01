<script lang="ts">
  import { untrack } from 'svelte';
  import type { Cursor, MangaTile, Paged } from '../lib/api';
  import { recall, remember } from '../lib/pagecache';
  import Cover from './Cover.svelte';
  import ErrorNotice from './ErrorNotice.svelte';
  import Spinner from './Spinner.svelte';

  let {
    source,
    load,
    empty = 'Nothing here.',
    cacheKey,
  }: {
    source: string;
    /** Loads one page. Re-created by the parent to start over (new query). */
    load: (cursor: Cursor | null) => Promise<Paged<MangaTile>>;
    empty?: string;
    /** Keeps what was loaded under this key (see lib/pagecache), so coming
     *  back shows it again. Changes together with `load`. */
    cacheKey?: string;
  } = $props();

  interface Saved {
    items: MangaTile[];
    cursor: Cursor | null;
    done: boolean;
  }

  let items = $state<MangaTile[]>([]);
  let cursor: Cursor | null = null;
  let done = $state(false);
  let loading = $state(false);
  let error = $state<unknown>(null);
  let generation = 0;
  let key: string | undefined;
  let sentinel = $state<HTMLElement>();

  async function more() {
    if (loading || done) return;
    loading = true;
    error = null;
    const gen = generation;
    try {
      const page = await load(cursor);
      if (gen !== generation) return;
      // Some sources repeat items across pages; keep the first occurrence.
      const seen = new Set(items.map((i) => i.id));
      const fresh = page.items.filter((i) => !seen.has(i.id));
      items.push(...fresh);
      cursor = page.next;
      // Sources don't always report the end; also stop on a page with nothing new.
      done = page.next === null || fresh.length === 0;
      if (key) remember(key, { items: $state.snapshot(items), cursor, done } satisfies Saved);
    } catch (e) {
      if (gen === generation) error = e;
    } finally {
      if (gen === generation) loading = false;
    }
    // A short page may leave the end of the grid on screen, which the
    // observer won't report again; keep going until the screen is full.
    if (gen === generation && !done && !error) {
      requestAnimationFrame(() => {
        if (sentinel && sentinel.getBoundingClientRect().top < window.innerHeight + 600) more();
      });
    }
  }

  // Start over whenever `load` changes.
  $effect(() => {
    void load;
    generation++;
    key = untrack(() => cacheKey);
    loading = false;
    error = null;
    const saved = key ? recall<Saved>(key) : undefined;
    if (saved) {
      items = saved.items;
      cursor = saved.cursor;
      done = saved.done;
      return;
    }
    items = [];
    cursor = null;
    done = false;
    untrack(more);
  });

  // Load the next page when the end of the grid comes into view.
  $effect(() => {
    if (!sentinel) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting) && !error) more();
      },
      { rootMargin: '600px 0px' },
    );
    observer.observe(sentinel);
    return () => observer.disconnect();
  });
</script>

{#if items.length}
  <div class="grid">
    {#each items as tile (tile.id)}
      <Cover {source} {tile} />
    {/each}
  </div>
{/if}

{#if error}
  <ErrorNotice {error} {source} onretry={more} />
{:else if loading}
  <Spinner />
{:else if done && items.length === 0}
  <p class="muted">{empty}</p>
{/if}

<div bind:this={sentinel} class="sentinel"></div>

<style>
  .sentinel {
    height: 1px;
  }
</style>
