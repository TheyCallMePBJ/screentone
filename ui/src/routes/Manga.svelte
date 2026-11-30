<script lang="ts">
  import { untrack } from 'svelte';
  import { api, imageUrl, type Chapter, type Manga } from '../lib/api';
  import { chapterLabel, chaptersFor } from '../lib/chapters';
  import { href } from '../lib/router.svelte';
  import ErrorNotice from '../components/ErrorNotice.svelte';
  import Spinner from '../components/Spinner.svelte';

  let { source, manga }: { source: string; manga: string } = $props();

  let details = $state<Manga | null>(null);
  let detailsError = $state<unknown>(null);
  /** Reading order; shown newest first. */
  let chapters = $state<Chapter[] | null>(null);
  let chaptersError = $state<unknown>(null);
  let newestFirst = $state(true);
  let coverFailed = $state(false);

  async function loadDetails() {
    detailsError = null;
    try {
      details = await api.mangaDetails(source, manga);
    } catch (e) {
      detailsError = e;
    }
  }

  async function loadChapters(refresh = false) {
    chaptersError = null;
    try {
      chapters = await chaptersFor(source, manga, refresh);
    } catch (e) {
      chaptersError = e;
    }
  }

  $effect(() => {
    void source;
    void manga;
    details = null;
    chapters = null;
    coverFailed = false;
    untrack(() => {
      loadDetails();
      loadChapters();
    });
  });

  // Sources often put HTML in descriptions; show it as plain text.
  function plain(html: string): string {
    if (!/[<&]/.test(html)) return html;
    const doc = new DOMParser().parseFromString(html, 'text/html');
    return doc.body.textContent ?? '';
  }

  function formatDate(iso: string | null): string {
    if (!iso) return '';
    const d = new Date(iso);
    return Number.isNaN(d.getTime()) ? '' : d.toLocaleDateString(undefined, { dateStyle: 'medium' });
  }

  let shown = $derived(chapters ? (newestFirst ? [...chapters].reverse() : chapters) : []);
</script>

<div class="page">
  <div class="page-header">
    <a class="btn ghost" href={href(['browse', source])}>←</a>
  </div>

  {#if detailsError}
    <ErrorNotice error={detailsError} {source} onretry={() => { loadDetails(); loadChapters(true); }} />
  {:else if !details}
    <Spinner />
  {:else}
    <div class="hero">
      <div class="cover">
        {#if details.image && !coverFailed}
          <img src={imageUrl(source, details.image)} alt="" onerror={() => (coverFailed = true)} />
        {/if}
      </div>
      <div class="about">
        <h1>{details.titles[0] ?? manga}</h1>
        {#if details.titles.length > 1}
          <p class="alt muted" title={details.titles.slice(1).join(' / ')}>{details.titles.slice(1, 4).join(' · ')}</p>
        {/if}
        <p class="facts">
          {#if details.author}<span>{details.author}</span>{/if}
          {#if details.artist && details.artist !== details.author}<span>{details.artist}</span>{/if}
          {#if details.status}<span class="badge">{details.status}</span>{/if}
          {#if details.adult}<span class="badge warning">18+</span>{/if}
          {#if details.rating}<span class="muted">★ {details.rating.toFixed(1)}</span>{/if}
        </p>
        {#if chapters?.length}
          <div class="actions">
            <a class="btn primary" href={href(['read', source, manga, chapters[0].id])}>Start reading</a>
            {#if chapters.length > 1}
              <a class="btn" href={href(['read', source, manga, chapters[chapters.length - 1].id])}>Latest chapter</a>
            {/if}
          </div>
        {/if}
        {#if details.description}<p class="desc">{plain(details.description)}</p>{/if}
        {#each details.tags as section (section.id)}
          {#if section.tags.length}
            <div class="tags">
              {#each section.tags as tag (tag.id)}<span class="badge">{tag.label}</span>{/each}
            </div>
          {/if}
        {/each}
      </div>
    </div>
  {/if}

  <section class="chapters">
    <div class="chapters-head">
      <h2>Chapters{chapters ? ` (${chapters.length})` : ''}</h2>
      {#if chapters?.length}
        <button class="btn small ghost" onclick={() => (newestFirst = !newestFirst)}>
          {newestFirst ? 'Newest first' : 'Oldest first'}
        </button>
        <button class="btn small ghost" onclick={() => loadChapters(true)}>Refresh</button>
      {/if}
    </div>
    {#if chaptersError}
      <ErrorNotice error={chaptersError} {source} onretry={() => loadChapters(true)} />
    {:else if !chapters}
      <Spinner />
    {:else if chapters.length === 0}
      <p class="muted">No chapters.</p>
    {:else}
      <ul>
        {#each shown as c (c.id)}
          <li>
            <a href={href(['read', source, manga, c.id])}>
              <span class="name">{chapterLabel(c)}</span>
              <span class="muted small">
                {[c.group, formatDate(c.published), c.language].filter(Boolean).join(' · ')}
              </span>
            </a>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
</div>

<style>
  .hero {
    display: flex;
    gap: 28px;
    align-items: flex-start;
  }
  .cover {
    flex: none;
    width: 220px;
    aspect-ratio: 2 / 3;
    border-radius: var(--radius);
    overflow: hidden;
    background: var(--surface-2);
    box-shadow: var(--shadow);
  }
  .cover img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .about {
    min-width: 0;
    flex: 1;
    max-width: 820px;
  }
  .alt {
    margin: 6px 0 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 12px;
    align-items: center;
    margin: 12px 0;
  }
  .actions {
    display: flex;
    gap: 8px;
    margin: 14px 0;
  }
  .desc {
    white-space: pre-line;
    max-height: 14em;
    overflow-y: auto;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 8px;
  }
  .chapters {
    margin-top: 32px;
    max-width: 900px;
  }
  .chapters-head {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 10px;
  }
  .chapters-head h2 {
    flex: 1;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }
  li + li {
    border-top: 1px solid var(--border);
  }
  li a {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding: 10px 14px;
    text-decoration: none;
  }
  li a:hover {
    background: var(--surface-2);
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .small {
    font-size: 0.85rem;
    white-space: nowrap;
  }
  @media (max-width: 700px) {
    .hero {
      flex-direction: column;
    }
    .cover {
      width: 160px;
    }
  }
</style>
