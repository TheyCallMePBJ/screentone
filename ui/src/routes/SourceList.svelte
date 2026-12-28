<script lang="ts">
  import { api, iconUrl, type InstalledSource } from '../lib/api';
  import { go, href } from '../lib/router.svelte';
  import ErrorNotice from '../components/ErrorNotice.svelte';
  import Spinner from '../components/Spinner.svelte';

  let request = $state(api.installedSources());
  let brokenIcons = $state<Record<string, boolean>>({});
  let query = $state('');

  function searchAll(e: SubmitEvent) {
    e.preventDefault();
    if (query.trim()) go(['search'], { q: query.trim() });
  }
</script>

<div class="page">
  <div class="page-header">
    <h1>Browse</h1>
    <form class="search" onsubmit={searchAll}>
      <input class="input" type="search" placeholder="Search all sources" bind:value={query} aria-label="Search all sources" />
      <button class="btn primary" disabled={!query.trim()}>Search</button>
    </form>
  </div>

  {#await request}
    <Spinner />
  {:then sources}
    {#if sources.length === 0}
      <div class="empty">
        <h2>No sources yet</h2>
        <p class="muted">Add a Paperback 0.8 or 0.9 repository and install a source to start browsing.</p>
        <a class="btn primary" href={href(['sources'])}>Add a repository</a>
      </div>
    {:else}
      <div class="sources">
        {#each sources as s (s.id)}
          {@render card(s)}
        {/each}
      </div>
    {/if}
  {:catch error}
    <ErrorNotice {error} onretry={() => (request = api.installedSources())} />
  {/await}
</div>

{#snippet card(s: InstalledSource)}
  <a class="source" href={href(['browse', s.id])}>
    {#if s.has_icon && !brokenIcons[s.id]}
      <img src={iconUrl(s.id)} alt="" onerror={() => (brokenIcons[s.id] = true)} />
    {:else}
      <span class="icon-fallback">{s.name.charAt(0)}</span>
    {/if}
    <span class="meta">
      <span class="name">{s.name}</span>
      <span class="muted small">v{s.version}{s.author ? ` · ${s.author}` : ''}</span>
    </span>
    {#if s.content_rating === 'ADULT'}<span class="badge warning">18+</span>{/if}
  </a>
{/snippet}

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
  .sources {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
    gap: 12px;
  }
  .source {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 14px;
    border-radius: var(--radius);
    background: var(--surface);
    border: 1px solid var(--border);
    text-decoration: none;
  }
  .source:hover {
    border-color: var(--accent);
  }
  img,
  .icon-fallback {
    width: 44px;
    height: 44px;
    border-radius: 10px;
    flex: none;
    object-fit: cover;
  }
  .icon-fallback {
    display: grid;
    place-items: center;
    background: var(--surface-2);
    font-weight: 600;
    font-size: 1.2rem;
  }
  .meta {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }
  .name {
    font-weight: 600;
  }
  .small {
    font-size: 0.85rem;
  }
  .empty {
    max-width: 460px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    align-items: flex-start;
    margin-top: 40px;
  }
  .empty p {
    margin: 0 0 6px;
  }
</style>
