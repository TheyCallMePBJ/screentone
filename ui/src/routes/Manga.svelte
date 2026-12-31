<script lang="ts">
  import CategoryPicker from '../components/CategoryPicker.svelte';
  import { logError, reportError } from '../lib/notices.svelte';
  import { untrack } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import {
    api,
    errorMessage,
    imageUrl,
    onDownloadProgress,
    onDownloadsChanged,
    type Chapter,
    type ChapterProgress,
    type Download,
    type Manga,
    type MangaState,
  } from '../lib/api';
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
  let shown = $derived(chapters ? (newestFirst ? [...chapters].reverse() : chapters) : []);

  async function loadSaved() {
    const [s, m] = [source, manga];
    try {
      const state = await api.mangaState(s, m);
      if (s !== source || m !== manga) return;
      saved = state;
      // Until the source answers (or if it can't), show what it said last time.
      if (!details && state.details) details = state.details;
    } catch (e) {
      logError('loading library state', e);
    }
  }

  async function loadDetails() {
    const [s, m] = [source, manga];
    detailsError = null;
    try {
      const fresh = await api.mangaDetails(s, m);
      if (s === source && m === manga) details = fresh;
    } catch (e) {
      if (s === source && m === manga) detailsError = e;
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
    downloads = {};
    coverFailed = false;
    selecting = false;
    untrack(() => {
      selected.clear();
      loadAll();
      loadDownloads();
    });
  });

  // ---- downloads ----
  /** By chapter id: downloaded, queued or failed. */
  let downloads = $state<Record<string, Download>>({});
  let downloadedIds = $derived(Object.values(downloads).filter((d) => d.state === 'done').map((d) => d.chapter_id));

  async function loadDownloads() {
    const [s, m] = [source, manga];
    try {
      const list = await api.titleDownloads(s, m);
      if (s === source && m === manga) downloads = Object.fromEntries(list.map((d) => [d.chapter_id, d]));
    } catch (e) {
      logError('loading downloads', e);
    }
  }

  $effect(() => {
    const off = [
      onDownloadsChanged(() => loadDownloads()),
      onDownloadProgress((p) => {
        const d = p.source_id === source && p.manga_id === manga ? downloads[p.chapter_id] : undefined;
        if (d) {
          d.saved = p.saved;
          d.pages = p.pages;
        }
      }),
    ];
    return () => off.forEach((u) => u.then((f) => f()));
  });

  /** Of `ids`, the ones not downloaded or waiting (failed ones are tried again). */
  const toDownload = (ids: string[]) => ids.filter((id) => !downloads[id] || downloads[id].state === 'failed');

  async function download(ids: string[]) {
    if (!ids.length) return;
    const title = details?.titles[0] ?? saved?.entry?.title ?? '';
    try {
      await api.downloadChapters(source, manga, ids, title, details?.image ?? saved?.entry?.cover ?? '');
    } catch (e) {
      reportError("Couldn't queue the download", e);
    }
    await loadDownloads();
  }

  /** Deletes downloads (or cancels them): these chapters, or all of the title's. */
  async function removeDownloads(ids: string[] | null) {
    try {
      await api.removeDownloads(source, manga, ids);
    } catch (e) {
      reportError("Couldn't delete the downloads", e);
    }
    await loadDownloads();
  }

  // The Download menu.
  let menu = $state<HTMLDetailsElement>();
  let confirmDelete = $state(false);
  let unreadIds = $derived((chapters ?? []).filter((c) => !progress[c.id]?.read).map((c) => c.id));
  /** Whether new chapters are downloaded at all (Settings → Downloads);
   *  read when the menu opens. */
  let autoNew = $state<boolean | null>(null);
  function menuToggled() {
    if (!menu?.open) return;
    api.downloadsInfo().then(
      (i) => (autoNew = i.auto_new),
      (e) => logError('loading download settings', e),
    );
  }
  function fromMenu(f: () => unknown) {
    if (menu) menu.open = false;
    confirmDelete = false;
    f();
  }
  function closeMenu(e: MouseEvent) {
    if (menu?.open && !menu.contains(e.target as Node)) {
      menu.open = false;
      confirmDelete = false;
    }
  }

  // ---- choosing chapters ----
  let selecting = $state(false);
  const selected = new SvelteSet<string>();
  /** Where a shift-click's range starts. */
  let anchor: string | null = null;
  let selectedIds = $derived(shown.filter((c) => selected.has(c.id)).map((c) => c.id));

  function startSelecting() {
    selected.clear();
    anchor = null;
    selecting = true;
  }

  function pick(c: Chapter, e: MouseEvent) {
    const from = anchor ? shown.findIndex((x) => x.id === anchor) : -1;
    if (e.shiftKey && from >= 0) {
      const to = shown.findIndex((x) => x.id === c.id);
      for (const x of shown.slice(Math.min(from, to), Math.max(from, to) + 1)) selected.add(x.id);
    } else if (selected.has(c.id)) {
      selected.delete(c.id);
    } else {
      selected.add(c.id);
    }
    anchor = c.id;
  }

  function selectAll() {
    if (selected.size === shown.length) selected.clear();
    else for (const c of shown) selected.add(c.id);
  }

  /** Runs an action on the chosen chapters and stops choosing. */
  async function onSelected(f: (ids: string[]) => Promise<unknown>) {
    const ids = selectedIds;
    selecting = false;
    selected.clear();
    await f(ids);
  }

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

  /** Installed sources' names, for "Continue on …". */
  let sourceNames = $state<Record<string, string>>({});
  api.installedSources().then(
    (list) => (sourceNames = Object.fromEntries(list.map((s) => [s.id, s.name]))),
    () => {},
  );

  /** The other source of the series it was read from last, if not this one:
   *  Continue leads there. */
  let readElsewhere = $derived.by(() => {
    const e = saved?.entry;
    if (!e?.resume || (e.reading.source_id === source && e.reading.manga_id === manga)) return null;
    return e.reading;
  });

  // Where "continue" leads. Unsaved titles start at the first chapter.
  let resume = $derived.by(() => {
    if (!chapters?.length) return null;
    const r = saved?.entry?.resume;
    if (r && (readElsewhere || chapters.some((c) => c.id === r.chapter.id))) return r;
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
</script>

<svelte:window onclick={closeMenu} />

{#snippet row(c: Chapter, p: ChapterProgress | undefined, d: Download | undefined)}
  <span class="name">{chapterLabel(c)}</span>
  {#if p && (!p.read || p.rereading) && p.pages > 0 && p.page > 0}
    <span class="where small">p. {p.page + 1}/{p.pages}</span>
  {/if}
  {#if d?.state === 'done'}
    <span class="dl done small">Downloaded</span>
  {:else if d?.state === 'failed'}
    <span class="dl failed small" title={d.error ?? ''}>{d.cloudflare ? 'Download needs a Cloudflare check' : "Download failed"}</span>
  {:else if d}
    <span class="dl small">{d.pages ? `Downloading ${d.saved}/${d.pages}` : 'Queued'}</span>
  {/if}
  <span class="muted small meta">
    {[c.group, formatDate(c.published), c.language].filter(Boolean).join(' · ')}
  </span>
{/snippet}

<div class="page">
  <div class="page-header">
    <button class="btn ghost" onclick={back} aria-label="Back">←</button>
  </div>

  <!-- Wide windows: details on the left, chapters beside them. -->
  <div class="layout">
  <div class="info">
  {#if detailsError}
    <ErrorNotice error={detailsError} {source} onretry={() => { loadDetails(); loadChapters(true); }} />
  {/if}
  {#if !details}
    {#if !detailsError}<Spinner />{/if}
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
            {@const at = readElsewhere ?? { source_id: source, manga_id: manga }}
            {@const on = readElsewhere ? ` on ${sourceNames[readElsewhere.source_id] ?? readElsewhere.source_id}` : ''}
            <a class="btn primary continue" href={href(['read', at.source_id, at.manga_id, resume.chapter.id])}>
              <span>{resume.started ? `Continue${on} · ${resumeLabel(resume.chapter, resume.page, resume.pages)}` : `Start reading${on}`}</span>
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
      {#if chapters?.length && selecting}
        <span class="muted small" aria-live="polite">{selected.size} selected</span>
        <button class="btn small ghost" onclick={selectAll}>{selected.size === shown.length ? 'Select none' : 'Select all'}</button>
        <button class="btn small" disabled={!toDownload(selectedIds).length} onclick={() => onSelected((ids) => download(toDownload(ids)))}>Download</button>
        <button
          class="btn small ghost"
          disabled={!selectedIds.some((id) => downloads[id])}
          onclick={() => onSelected((ids) => removeDownloads(ids.filter((id) => downloads[id])))}>Delete downloads</button
        >
        <button class="btn small ghost" disabled={!selected.size} onclick={() => onSelected((ids) => setRead(ids, true))}>Mark read</button>
        <button class="btn small ghost" disabled={!selected.size} onclick={() => onSelected((ids) => setRead(ids, false))}>Mark unread</button>
        <button class="btn small ghost" onclick={() => (selecting = false)}>Done</button>
      {:else if chapters?.length}
        <button class="btn small ghost" onclick={() => settings.set('chapterOrder', newestFirst ? 'oldest' : 'newest')}>
          {newestFirst ? 'Newest first' : 'Oldest first'}
        </button>
        <button class="btn small ghost" onclick={() => setRead(chapters!.map((c) => c.id), !allRead)}>
          {allRead ? 'Mark all unread' : 'Mark all read'}
        </button>
        <button class="btn small ghost" onclick={startSelecting}>Select</button>
        <details class="menu" bind:this={menu} ontoggle={menuToggled}>
          <summary class="btn small ghost">Download</summary>
          <div class="menu-items">
            <button class="btn small ghost" disabled={!toDownload(unreadIds).length} onclick={() => fromMenu(() => download(toDownload(unreadIds)))}>
              Unread chapters ({toDownload(unreadIds).length})
            </button>
            <button
              class="btn small ghost"
              disabled={!toDownload(chapters.map((c) => c.id)).length}
              onclick={() => fromMenu(() => download(toDownload(chapters!.map((c) => c.id))))}
            >
              All chapters ({toDownload(chapters.map((c) => c.id)).length})
            </button>
            <button class="btn small ghost" onclick={() => fromMenu(startSelecting)}>Choose chapters…</button>
            {#if Object.keys(downloads).length}
              <button
                class="btn small ghost"
                class:danger={confirmDelete}
                onclick={() => (confirmDelete ? fromMenu(() => removeDownloads(null)) : (confirmDelete = true))}
              >
                {confirmDelete
                  ? `Delete ${Object.keys(downloads).length} download${Object.keys(downloads).length === 1 ? '' : 's'}?`
                  : `Delete downloads (${downloadedIds.length} downloaded)`}
              </button>
            {/if}
            {#if inLibrary}
              <label class="menu-option" data-setting="downloadNew" class:off={autoNew === false}>
                <input
                  type="checkbox"
                  checked={settings.values.downloadNew}
                  disabled={autoNew === false}
                  onchange={(e) => settings.set('downloadNew', e.currentTarget.checked)}
                />
                <span class="option-text">
                  <span>Download new chapters</span>
                  <span class="muted small">
                    {autoNew === false ? 'Turned off for all titles (Settings → Downloads)' : 'As update checks find them'}
                  </span>
                </span>
              </label>
            {/if}
          </div>
        </details>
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
          {@const d = downloads[c.id]}
          <li class:read={p?.read} class:picked={selecting && selected.has(c.id)}>
            {#if selecting}
              <button class="row-main pick" role="checkbox" aria-checked={selected.has(c.id)} onclick={(e) => pick(c, e)}>
                <span class="box" aria-hidden="true">{selected.has(c.id) ? '✓' : ''}</span>
                {@render row(c, p, d)}
              </button>
            {:else}
              <a class="row-main" href={href(['read', source, manga, c.id])}>
                {@render row(c, p, d)}
              </a>
            {/if}
            <span class="row-actions" class:hidden={selecting}>
              <!-- Shown over the end of the row on hover (or focus), so they
                   take no room; always shown, in line, on touch screens. -->
              <span class="extra">
              {#if d?.state === 'done'}
                <button class="btn small ghost icon" title="Delete download" aria-label="Delete the download of {chapterLabel(c)}" onclick={() => removeDownloads([c.id])}>✕</button>
              {:else if d?.state === 'queued'}
                <button class="btn small ghost icon" title="Cancel download" aria-label="Cancel the download of {chapterLabel(c)}" onclick={() => removeDownloads([c.id])}>✕</button>
              {:else}
                <button
                  class="btn small ghost icon"
                  title={d ? 'Try the download again' : 'Download'}
                  aria-label="{d ? 'Retry the download of' : 'Download'} {chapterLabel(c)}"
                  onclick={() => download([c.id])}>{d ? '↻' : '↓'}</button
                >
              {/if}
              <!-- On read chapters it's only a placeholder, so touch screens'
                   rows line up. -->
              <button
                class="btn small ghost up-to"
                class:gone={p?.read}
                disabled={p?.read}
                aria-hidden={p?.read}
                tabindex={p?.read ? -1 : undefined}
                title="Mark this and earlier chapters read"
                aria-label="Mark {chapterLabel(c)} and earlier chapters read"
                onclick={() => readUpTo(c)}>↧<span class="label"> Read up to here</span></button
              >
              </span>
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
  .chapters-head {
    flex-wrap: wrap;
  }
  .chapters-head h2 {
    flex: 1;
  }
  ul {
    /* The ✓ (and icon buttons') width. */
    --mark: 2.2rem;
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
    position: relative;
  }
  li + li {
    border-top: 1px solid var(--border);
  }
  li:hover,
  li:focus-within {
    background: var(--surface-2);
  }
  .row-main {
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
  .pick {
    font: inherit;
    color: inherit;
    background: none;
    border: 0;
    text-align: left;
    cursor: pointer;
    align-items: center;
  }
  .box {
    flex: none;
    width: 18px;
    height: 18px;
    border: 1px solid var(--border);
    border-radius: 4px;
    display: grid;
    place-items: center;
    font-size: 0.75rem;
    color: var(--accent);
  }
  li.picked {
    background: var(--surface-2);
  }
  li.picked .box {
    border-color: var(--accent);
  }
  .dl {
    white-space: nowrap;
    color: var(--muted);
  }
  .dl.done {
    color: var(--accent);
  }
  .dl.failed {
    color: var(--danger);
  }
  .hidden {
    display: none;
  }
  .menu {
    position: relative;
  }
  .menu summary {
    list-style: none;
  }
  .menu summary::-webkit-details-marker {
    display: none;
  }
  .menu-items {
    position: absolute;
    right: 0;
    top: calc(100% + 4px);
    z-index: 5;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    min-width: 220px;
    padding: 4px;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
  }
  .menu-items .btn {
    justify-content: flex-start;
    text-align: left;
  }
  .menu-option {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin-top: 4px;
    padding: 8px 8px 4px;
    border-top: 1px solid var(--border);
    font-size: 0.85rem;
    cursor: pointer;
  }
  .menu-option input {
    margin: 2px 0 0;
  }
  .menu-option.off {
    cursor: default;
    opacity: 0.7;
  }
  .option-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .danger {
    color: var(--danger);
  }
  li.read .name {
    color: var(--muted);
  }
  .row-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    padding-right: 8px;
  }
  /* Over the end of the row (the date), left of the ✓, while the row is
     hovered or has focus. */
  .extra {
    position: absolute;
    top: 0;
    bottom: 0;
    right: calc(var(--mark) + 8px);
    display: flex;
    align-items: center;
    gap: 2px;
    padding-left: 28px;
    background: linear-gradient(to right, transparent, var(--surface-2) 24px);
    opacity: 0;
    pointer-events: none;
  }
  li:hover .extra,
  li:focus-within .extra {
    opacity: 1;
    pointer-events: auto;
  }
  .gone {
    display: none;
  }
  /* Touch: no hover, so the buttons stay in the row, as icons. */
  :global(html[data-input='touch']) .extra {
    position: static;
    opacity: 1;
    pointer-events: auto;
    background: none;
    padding-left: 0;
  }
  :global(html[data-input='touch']) .up-to .label {
    display: none;
  }
  :global(html[data-input='touch']) .gone {
    display: inline-flex;
    visibility: hidden;
  }
  .icon,
  :global(html[data-input='touch']) .up-to,
  .mark {
    width: var(--mark);
    padding-inline: 0;
    justify-content: center;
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
