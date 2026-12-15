<script lang="ts">
  import CategoryPicker from '../components/CategoryPicker.svelte';
  import { logError, reportError } from '../lib/notices.svelte';
  import { untrack } from 'svelte';
  import { api, errorMessage, imageUrl, type Chapter, type ChapterProgress, type Manga, type MangaState } from '../lib/api';
  import { chapterLabel, chaptersFor, resumeLabel } from '../lib/chapters';
  import { href, upFromTitle } from '../lib/router.svelte';
  import ErrorNotice from '../components/ErrorNotice.svelte';
  import Spinner from '../components/Spinner.svelte';
  import Tracking from '../components/Tracking.svelte';
  import SourcesPanel from '../components/SourcesPanel.svelte';
  import { titleSettings } from '../lib/settings.svelte';

  let { source, manga }: { source: string; manga: string } = $props();

  let details = $state<Manga | null>(null);
  let detailsError = $state<unknown>(null);
  /** Reading order; shown in the title's chosen order. */
  let chapters = $state<Chapter[] | null>(null);
  let chaptersError = $state<unknown>(null);
  /** A refresh that failed while a (stored) list is shown: the list stays. */
  let refreshError = $state<unknown>(null);
  let settings = $derived(titleSettings(source, manga));
  let newestFirst = $derived(settings.values.chapterOrder === 'newest');
  let coverFailed = $state(false);
  let saved = $state<MangaState | null>(null);
  let libraryBusy = $state(false);
  let libraryError = $state<string | null>(null);

  let progress = $derived(
    Object.fromEntries((saved?.progress ?? []).map((p) => [p.chapter_id, p])) as Record<string, ChapterProgress>,
  );
  let inLibrary = $derived(saved?.entry?.in_library ?? false);

  async function loadSaved() {
    try {
      saved = await api.mangaState(source, manga);
    } catch (e) {
      logError('loading library state', e);
    }
  }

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
    refreshError = null;
    try {
      chapters = await chaptersFor(source, manga, refresh);
    } catch (e) {
      if (refresh && chapters?.length) refreshError = e;
      else chaptersError = e;
    }
  }

  // Saved titles show their stored chapter list right away, then refresh it.
  async function loadAll() {
    await Promise.all([loadDetails(), loadSaved(), loadChapters()]);
    if (saved?.entry && !chaptersError) {
      try {
        chapters = await chaptersFor(source, manga, true);
        await loadSaved();
      } catch (e) {
        refreshError = e;
      }
    }
  }

  $effect(() => {
    void source;
    void manga;
    details = null;
    chapters = null;
    saved = null;
    coverFailed = false;
    untrack(loadAll);
  });

  async function toggleLibrary() {
    if (!details) return;
    libraryBusy = true;
    libraryError = null;
    try {
      await api.setInLibrary(source, manga, !inLibrary, details.titles[0] ?? manga, details.image);
      await loadSaved();
    } catch (e) {
      libraryError = errorMessage(e);
    } finally {
      libraryBusy = false;
    }
  }

  async function setRead(ids: string[], read: boolean) {
    try {
      await api.setRead(source, manga, ids, read);
    } catch (e) {
      reportError(read ? "Couldn't mark chapters read" : "Couldn't mark chapters unread", e);
    }
    await loadSaved();
  }

  /** Marks this chapter and every earlier one read. */
  function readUpTo(c: Chapter) {
    if (!chapters) return;
    const i = chapters.findIndex((x) => x.id === c.id);
    setRead(chapters.slice(0, i + 1).map((x) => x.id), true);
  }

  /** Up to where the title was opened from (library, search, …). */
  const back = () => upFromTitle(['browse', source]);

  // Where "continue" leads. Unsaved titles start at the first chapter.
  let resume = $derived.by(() => {
    if (!chapters?.length) return null;
    const r = saved?.entry?.resume;
    if (r && chapters.some((c) => c.id === r.chapter.id)) return r;
    if (saved?.entry && !r && saved.progress.length) return null; // all read
    return { chapter: chapters[0], page: 0, pages: 0, started: false };
  });
  let allRead = $derived(!!chapters?.length && chapters.every((c) => progress[c.id]?.read));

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
    <button class="btn ghost" onclick={back} aria-label="Back">←</button>
  </div>

  <!-- Wide windows: details on the left, chapters beside them. -->
  <div class="layout">
  <div class="info">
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
        <div class="actions">
          {#if resume}
            <a class="btn primary continue" href={href(['read', source, manga, resume.chapter.id])}>
              <span>{resume.started ? `Continue · ${resumeLabel(resume.chapter, resume.page, resume.pages)}` : 'Start reading'}</span>
            </a>
          {:else if chapters?.length}
            <a class="btn primary" href={href(['read', source, manga, chapters[0].id])}>Read again</a>
          {/if}
          {#if chapters && chapters.length > 1}
            <a class="btn" href={href(['read', source, manga, chapters[chapters.length - 1].id])}>Latest chapter</a>
          {/if}
          <button class="btn" class:in-library={inLibrary} onclick={toggleLibrary} disabled={libraryBusy} aria-pressed={inLibrary}>
            {libraryBusy ? 'Saving…' : inLibrary ? '✓ In library' : 'Add to library'}
          </button>
        </div>
        {#if libraryError}<p class="error">{libraryError}</p>{/if}
        {#if inLibrary && saved?.entry}
          <CategoryPicker
            {source}
            {manga}
            assigned={saved.entry.categories ?? []}
            onchange={(ids) => {
              if (saved?.entry) saved.entry.categories = ids;
            }}
          />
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
    <SourcesPanel {source} {manga} title={details.titles[0] ?? manga} {saved} onchange={(s) => (saved = s)} />
    <Tracking {source} {manga} title={details.titles[0] ?? manga} cover={details.image} />
  {/if}
  </div>

  <section class="chapters">
    <div class="chapters-head">
      <h2>Chapters{chapters ? ` (${chapters.length})` : ''}</h2>
      {#if chapters?.length}
        <button class="btn small ghost" onclick={() => settings.set('chapterOrder', newestFirst ? 'oldest' : 'newest')}>
          {newestFirst ? 'Newest first' : 'Oldest first'}
        </button>
        <button class="btn small ghost" onclick={() => setRead(chapters!.map((c) => c.id), !allRead)}>
          {allRead ? 'Mark all unread' : 'Mark all read'}
        </button>
        <button class="btn small ghost" onclick={() => loadChapters(true).then(loadSaved)}>Refresh</button>
      {/if}
    </div>
    {#if refreshError && !chaptersError}
      <p class="refresh-failed small">
        Couldn't refresh the chapter list ({errorMessage(refreshError)}); showing the saved one.
        <button class="btn small ghost" onclick={() => loadChapters(true).then(loadSaved)}>Try again</button>
      </p>
    {:else if saved?.entry?.check_error && !chaptersError}
      <p class="refresh-failed small">The last update check failed: {saved.entry.check_error}</p>
    {/if}
    {#if chaptersError}
      <ErrorNotice error={chaptersError} {source} onretry={() => loadChapters(true)} />
    {:else if !chapters || !settings.loaded}
      <Spinner />
    {:else if chapters.length === 0}
      <p class="muted">No chapters.</p>
    {:else}
      <ul>
        {#each shown as c (c.id)}
          {@const p = progress[c.id]}
          <li class:read={p?.read}>
            <a href={href(['read', source, manga, c.id])}>
              <span class="name">{chapterLabel(c)}</span>
              {#if p && (!p.read || p.rereading) && p.pages > 0 && p.page > 0}
                <span class="where small">p. {p.page + 1}/{p.pages}</span>
              {/if}
              <span class="muted small meta">
                {[c.group, formatDate(c.published), c.language].filter(Boolean).join(' · ')}
              </span>
            </a>
            <span class="row-actions">
              {#if !p?.read}
                <button class="btn small ghost" title="Mark this and earlier chapters read" onclick={() => readUpTo(c)}>↧ Read up to here</button>
              {/if}
              <button
                class="btn small ghost mark"
                title={p?.read ? 'Mark unread' : 'Mark read'}
                aria-label={p?.read ? `Mark ${chapterLabel(c)} unread` : `Mark ${chapterLabel(c)} read`}
                aria-pressed={!!p?.read}
                onclick={() => setRead([c.id], !p?.read)}>✓</button
              >
            </span>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
  </div>
</div>

<style>
  .hero {
    display: flex;
    gap: 28px;
    align-items: flex-start;
  }
  .cover {
    flex: none;
    width: calc(var(--cover) * 1.4);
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
    max-width: 1000px;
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
    flex-wrap: wrap;
    gap: 8px;
    margin: 14px 0;
  }
  /* A long chapter title shortens rather than pushing the row out. */
  .continue {
    max-width: 100%;
    min-width: 0;
  }
  .continue span {
    overflow: hidden;
    text-overflow: ellipsis;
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
    max-width: 1100px;
  }
  .refresh-failed {
    margin: 0 0 10px;
    color: var(--muted);
    border-left: 3px solid var(--danger);
    padding-left: 10px;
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
  li {
    display: flex;
    align-items: center;
  }
  li + li {
    border-top: 1px solid var(--border);
  }
  li:hover {
    background: var(--surface-2);
  }
  li a {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 12px;
    padding: 10px 14px;
    text-decoration: none;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    margin-left: auto;
  }
  .where {
    color: var(--accent);
    white-space: nowrap;
  }
  li.read .name {
    color: var(--muted);
  }
  .row-actions {
    display: flex;
    gap: 2px;
    padding-right: 8px;
  }
  .row-actions .btn:not(.mark) {
    visibility: hidden;
  }
  li:hover .row-actions .btn,
  .row-actions .btn:focus-visible,
  :global(html[data-input='touch']) .row-actions .btn {
    visibility: visible;
  }
  .mark {
    color: var(--muted);
    opacity: 0.35;
  }
  li.read .mark,
  li:hover .mark,
  :global(html[data-input='touch']) .mark {
    opacity: 1;
  }
  li.read .mark {
    color: var(--accent);
  }
  .in-library {
    border-color: var(--accent);
    color: var(--accent);
  }
  .error {
    color: var(--danger);
  }
  .small {
    font-size: 0.85rem;
    white-space: nowrap;
  }
  @media (min-width: 1600px) {
    .layout {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1.2fr);
      gap: 40px;
      align-items: start;
    }
    .chapters {
      margin-top: 0;
      max-width: none;
    }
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
