<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { recall, remember } from '../lib/pagecache';
  import { api, type Cursor, type SearchOptions, type SearchQuery, type Tag } from '../lib/api';
  import { backTo, go, href } from '../lib/router.svelte';
  import InfiniteGrid from '../components/InfiniteGrid.svelte';
  import ErrorNotice from '../components/ErrorNotice.svelte';

  let { source, q }: { source: string; q: string } = $props();

  let options = $state<SearchOptions | null>(null);
  let optionsError = $state<unknown>(null);
  let showFilters = $state(false);
  let text = $state('');
  /** Tag id → included (true) or excluded (false). */
  let tagState = $state<Record<string, boolean>>({});
  let fields = $state<Record<string, string>>({});
  /** The query the results show; replaced on submit. */
  let submitted = $state<SearchQuery | null>(null);
  /** The `q` this page last wrote to the URL itself (not a new search). */
  let ownQ: string | null = null;

  // Coming back to this search (a tab, or back from a title) restores the
  // filters along with the results.
  interface Saved {
    q: string;
    text: string;
    tagState: Record<string, boolean>;
    fields: Record<string, string>;
    submitted: SearchQuery | null;
    showFilters: boolean;
  }
  const formKey = (s: string) => JSON.stringify(['search-form', s]);
  const saved = recall<Saved>(formKey(untrack(() => source)));
  if (saved && saved.q === untrack(() => q)) {
    text = saved.text;
    tagState = saved.tagState;
    fields = saved.fields;
    submitted = saved.submitted;
    showFilters = saved.showFilters;
    ownQ = saved.q;
  }
  onDestroy(() => {
    remember(formKey(source), {
      q: ownQ ?? q,
      ...$state.snapshot({ text, tagState, fields, submitted, showFilters }),
    } satisfies Saved);
  });

  async function loadOptions() {
    optionsError = null;
    try {
      options = await api.searchOptions(source);
    } catch (e) {
      optionsError = e;
    }
  }

  let optionsFor: string | null = null;
  $effect(() => {
    // Filters belong to a source; keep them only when it's the same one.
    if (optionsFor !== null && optionsFor !== source) {
      tagState = {};
      fields = {};
    }
    optionsFor = source;
    options = null;
    untrack(loadOptions);
  });

  // The title comes from the URL (the browse page's search box links here).
  $effect(() => {
    if (q === ownQ) return;
    text = q;
    submitted = q ? { title: q } : null;
  });

  function allTags(): Tag[] {
    return options?.tags.flatMap((s) => s.tags) ?? [];
  }

  function cycle(tag: Tag) {
    const current = tagState[tag.id];
    if (current === undefined) tagState[tag.id] = true;
    else if (current && options?.tag_exclusion) tagState[tag.id] = false;
    else delete tagState[tag.id];
  }

  function submit(e?: SubmitEvent) {
    e?.preventDefault();
    const tags = allTags();
    const query: SearchQuery = {
      title: text.trim() || null,
      included_tags: tags.filter((t) => tagState[t.id] === true),
      excluded_tags: tags.filter((t) => tagState[t.id] === false),
      parameters: Object.fromEntries(Object.entries(fields).filter(([, v]) => v.trim() !== '')),
    };
    const empty = !query.title && !query.included_tags!.length && !query.excluded_tags!.length && !Object.keys(query.parameters!).length;
    submitted = empty ? null : query;
    // Keep the title in the URL so going back returns to these results.
    ownQ = text.trim();
    go(['search', source], { q: ownQ }, true);
  }

  let activeFilters = $derived(Object.keys(tagState).length + Object.values(fields).filter((v) => v.trim()).length);

  let load = $derived.by(() => {
    const s = source;
    const query = submitted;
    if (!query) return null;
    return (cursor: Cursor | null) => api.search(s, query, cursor);
  });
</script>

<div class="page">
  <div class="page-header">
    <a class="btn ghost" href={href(['browse', source])} onclick={(e) => {
        e.preventDefault();
        backTo(['browse', source]);
      }}>←</a>
    <form class="bar" onsubmit={submit}>
      <input class="input" type="search" placeholder="Search" bind:value={text} aria-label="Search" />
      <button class="btn primary">Search</button>
      {#if options && (options.tags.length || options.fields.length)}
        <button type="button" class="btn" aria-expanded={showFilters} onclick={() => (showFilters = !showFilters)}>
          Filters{activeFilters ? ` (${activeFilters})` : ''}
        </button>
      {/if}
    </form>
  </div>

  {#if optionsError}
    <ErrorNotice error={optionsError} {source} onretry={loadOptions} />
  {/if}

  {#if showFilters && options}
    <div class="filters">
      {#each options.fields as field (field.id)}
        <label class="field">
          <span>{field.name}</span>
          <input class="input" placeholder={field.placeholder} bind:value={fields[field.id]} />
        </label>
      {/each}
      {#each options.tags as section (section.id)}
        <div class="tag-section">
          <h3>{section.label}</h3>
          <div class="tags">
            {#each section.tags as tag (tag.id)}
              <button
                type="button"
                class="tag"
                class:included={tagState[tag.id] === true}
                class:excluded={tagState[tag.id] === false}
                onclick={() => cycle(tag)}
                title={options.tag_exclusion ? 'Click to include, again to exclude, again to clear' : 'Click to include'}
              >
                {tagState[tag.id] === false ? '−' : tagState[tag.id] ? '+' : ''}{tag.label}
              </button>
            {/each}
          </div>
        </div>
      {/each}
      <div class="filter-actions">
        <button class="btn primary" onclick={() => submit()}>Apply</button>
        <button class="btn" onclick={() => { tagState = {}; fields = {}; }}>Clear</button>
      </div>
    </div>
  {/if}

  {#if load}
    <InfiniteGrid {source} {load} cacheKey={JSON.stringify(['search', source, submitted])} empty="No results." />
  {:else}
    <p class="muted">Type a title or pick filters to search.</p>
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
  .filters {
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 16px;
    margin-bottom: 22px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-width: 360px;
  }
  .field span,
  h3 {
    font-size: 0.85rem;
    font-weight: 600;
    color: var(--muted);
  }
  h3 {
    margin-bottom: 8px;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .tag {
    border: 1px solid var(--border);
    background: var(--surface-2);
    border-radius: 999px;
    padding: 3px 11px;
    font-size: 0.85rem;
  }
  .tag.included {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-text);
  }
  .tag.excluded {
    background: transparent;
    border-color: var(--danger);
    color: var(--danger);
    text-decoration: line-through;
  }
  .filter-actions {
    display: flex;
    gap: 8px;
  }
</style>
