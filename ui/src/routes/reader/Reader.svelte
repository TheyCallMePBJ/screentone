<script lang="ts">
  import { reportError } from '../../lib/notices.svelte';
  import { untrack } from 'svelte';
  import { api, type Chapter } from '../../lib/api';
  import { chapterLabel, chaptersFor } from '../../lib/chapters';
  import { titleSettings } from '../../lib/settings.svelte';
  import { backTo, go, href } from '../../lib/router.svelte';
  import ErrorNotice from '../../components/ErrorNotice.svelte';
  import Spinner from '../../components/Spinner.svelte';
  import PagedReader from './PagedReader.svelte';
  import StripReader from './StripReader.svelte';

  let { source, manga, chapter }: { source: string; manga: string; chapter: string } = $props();

  /** The chapter's pages. Kept until the next chapter's arrive, so a reader
   *  being torn down never sees them disappear. */
  /** `rereading`: the chapter was already read when it was opened (until
   *  it's finished again, the title continues from it). */
  let loaded = $state<{ chapter: string; pages: string[]; start: number; rereading: boolean } | null>(null);
  let loading = $state(true);
  let pagesError = $state<unknown>(null);
  let pages = $derived(loaded?.pages ?? null);
  let chapters = $state<Chapter[]>([]);
  let page = $state(0);
  let showUi = $state(true);
  let showSettings = $state(false);
  // Reader settings are per title.
  let settings = $derived(titleSettings(source, manga));
  let prefs = $derived(settings.edit);

  let index = $derived(chapters.findIndex((c) => c.id === chapter));
  let current = $derived(index >= 0 ? chapters[index] : null);
  let prevChapter = $derived(index > 0 ? chapters[index - 1] : null);
  let nextChapter = $derived(index >= 0 && index < chapters.length - 1 ? chapters[index + 1] : null);

  /** The open chapter was read to its last page during this visit. */
  let reachedEnd = false;

  /** Leaving the open chapter: once it's off screen, a chapter read to the
   *  end may have its download deleted (Settings → Downloads). */
  function leaveChapter() {
    flushProgress();
    if (reachedEnd && loaded) {
      api.finishedChapter(source, manga, loaded.chapter).catch((e) => reportError("Couldn't delete the read chapter's download", e));
    }
    reachedEnd = false;
  }

  async function loadPages() {
    const ch = chapter;
    leaveChapter();
    loading = true;
    pagesError = null;
    page = 0;
    try {
      const [result, saved] = await Promise.all([
        api.pages(source, manga, ch),
        api.mangaState(source, manga).catch(() => null),
      ]);
      // Resume an unfinished chapter (or an unfinished re-read) where it
      // was left.
      const p = saved?.progress.find((x) => x.chapter_id === ch);
      const start = p && (!p.read || p.rereading) && p.page < result.length ? p.page : 0;
      if (ch === chapter) {
        loaded = { chapter: ch, pages: result, start, rereading: !!p?.read };
        // Opening a chapter counts as reading it (history, continue reading).
        onpage(start);
      }
    } catch (e) {
      if (ch === chapter) pagesError = e;
    } finally {
      if (ch === chapter) loading = false;
    }
  }

  $effect(() => {
    void chapter;
    untrack(loadPages);
  });

  // Progress is saved shortly after the page changes, right away at the last
  // page (that marks the chapter read), and when leaving.
  let pending: { chapter: string; page: number; pages: number; rereading: boolean } | null = null;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;

  function flushProgress() {
    clearTimeout(saveTimer);
    if (!pending) return;
    const p = pending;
    pending = null;
    api.saveProgress(source, manga, p.chapter, p.page, p.pages, p.rereading).catch((e) => reportError("Couldn't save your reading progress", e));
  }

  function onpage(i: number) {
    page = i;
    if (!loaded) return;
    // Reaching the end finishes a re-read; going back after that doesn't
    // start another.
    if (i >= loaded.pages.length - 1) {
      loaded.rereading = false;
      reachedEnd = true;
    }
    pending = { chapter: loaded.chapter, page: i, pages: loaded.pages.length, rereading: loaded.rereading };
    clearTimeout(saveTimer);
    if (i >= loaded.pages.length - 1) flushProgress();
    else saveTimer = setTimeout(flushProgress, 800);
  }

  $effect(() => () => leaveChapter());

  $effect(() => {
    chaptersFor(source, manga).then(
      (c) => (chapters = c),
      () => (chapters = []),
    );
  });

  $effect(() => {
    document.title = current ? `${chapterLabel(current)} · screentone` : 'screentone';
    return () => (document.title = 'screentone');
  });

  // Moving between chapters replaces the reader's history entry, so back
  // (or a mouse's back button) leaves the reader instead of stepping
  // through every chapter read.
  function open(c: Chapter | null) {
    if (c) go(['read', source, manga, c.id], undefined, true);
  }

  function exit(e?: MouseEvent) {
    e?.preventDefault();
    backTo(['manga', source, manga]);
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      if (showSettings) showSettings = false;
      else exit();
    } else if (e.key === 'm' && !e.ctrlKey && !e.metaKey) {
      showUi = !showUi;
      if (!showUi) showSettings = false;
    } else if (e.key === '[' ) {
      open(prevChapter);
    } else if (e.key === ']') {
      open(nextChapter);
    }
  }
</script>

<svelte:window onkeydown={keydown} />

<div class="reader">
  <div class="view">
    {#if pagesError}
      <div class="center"><ErrorNotice error={pagesError} {source} onretry={loadPages} /></div>
    {:else if loading || !loaded || !settings.loaded}
      <div class="center"><Spinner label="Loading chapter…" /></div>
    {:else if loaded.pages.length === 0}
      <div class="center"><p class="muted">This chapter has no pages.</p></div>
    {:else if prefs.mode === 'strip'}
      {#key loaded}
        <StripReader
          {source}
          pages={loaded.pages}
          start={loaded.start}
          maxWidth={prefs.stripWidth}
          gap={prefs.stripGap}
          {onpage}
          ontap={() => (showUi = !showUi)}
          end={endScreen}
        />
      {/key}
    {:else}
      {#key loaded}
        <PagedReader
          {source}
          pages={loaded.pages}
          start={loaded.start}
          direction={prefs.direction}
          spread={prefs.spread}
          fit={prefs.fit}
          {onpage}
          ontap={() => (showUi = !showUi)}
          onprevchapter={prevChapter ? () => open(prevChapter) : undefined}
          onnextchapter={nextChapter ? () => open(nextChapter) : undefined}
          end={endScreen}
        />
      {/key}
    {/if}
  </div>

  {#if showSettings}
    <!-- Over the page while the menu is open: a tap or click here only closes
         the menu (no page turn). preventDefault on touchend stops the click a
         tap would make landing on the page once this is gone. -->
    <div
      class="dismiss"
      aria-hidden="true"
      onclick={() => (showSettings = false)}
      ontouchend={(e) => {
        e.preventDefault();
        showSettings = false;
      }}
    ></div>
  {/if}

  {#if showUi}
    <header class="bar">
      <a class="btn ghost" href={href(['manga', source, manga])} onclick={exit} title="Back (Esc)">←</a>
      <div class="title">
        <span class="chapter">{current ? chapterLabel(current) : ''}</span>
        {#if pages?.length}<span class="muted small">Page {page + 1} / {pages.length}</span>{/if}
      </div>
      <button class="btn ghost" disabled={!prevChapter} onclick={() => open(prevChapter)} title="Previous chapter ([)">‹ Prev</button>
      <button class="btn ghost" disabled={!nextChapter} onclick={() => open(nextChapter)} title="Next chapter (])">Next ›</button>
      <button class="btn ghost" aria-expanded={showSettings} onclick={() => (showSettings = !showSettings)}>Settings</button>
    </header>
  {/if}

  {#if showSettings}
    <div class="settings" role="dialog" aria-label="Reader settings">
      <fieldset>
        <legend>Mode</legend>
        <label><input type="radio" bind:group={prefs.mode} value="strip" /> Long strip</label>
        <label><input type="radio" bind:group={prefs.mode} value="paged" /> Pages</label>
      </fieldset>
      {#if prefs.mode === 'paged'}
        <fieldset>
          <legend>Direction</legend>
          <label><input type="radio" bind:group={prefs.direction} value="rtl" /> Right to left</label>
          <label><input type="radio" bind:group={prefs.direction} value="ltr" /> Left to right</label>
        </fieldset>
        <fieldset>
          <legend>Pages shown</legend>
          <label><input type="radio" bind:group={prefs.spread} value="single" /> One</label>
          <label><input type="radio" bind:group={prefs.spread} value="double" /> Two (spread)</label>
        </fieldset>
        <fieldset>
          <legend>Fit</legend>
          <label><input type="radio" bind:group={prefs.fit} value="height" /> Height</label>
          <label><input type="radio" bind:group={prefs.fit} value="width" /> Width</label>
          <label><input type="radio" bind:group={prefs.fit} value="original" /> Original size</label>
        </fieldset>
      {:else}
        <fieldset>
          <legend>Width</legend>
          <label class="range">
            <input type="range" min="400" max="2000" step="50" bind:value={prefs.stripWidth} disabled={prefs.stripWidth === 0} />
            <span>{prefs.stripWidth ? `${prefs.stripWidth}px` : 'Full'}</span>
          </label>
          <label><input type="checkbox" checked={prefs.stripWidth === 0} onchange={(e) => (prefs.stripWidth = e.currentTarget.checked ? 0 : 900)} /> Full width</label>
        </fieldset>
        <fieldset>
          <legend>Gap between pages</legend>
          <label class="range">
            <input type="range" min="0" max="40" step="2" bind:value={prefs.stripGap} />
            <span>{prefs.stripGap}px</span>
          </label>
        </fieldset>
      {/if}
      <div class="scope">
        <span class="muted small">{settings.readerChanged ? 'Set for this title.' : 'Using the defaults.'}</span>
        {#if settings.readerChanged}
          <button class="btn small ghost" onclick={() => settings.resetReader()}>Reset to defaults</button>
          <button class="btn small" onclick={() => settings.useForAll()}>Use for all titles</button>
        {/if}
      </div>
      <p class="muted small keys">Keys: ← → / Space to turn pages, [ ] for chapters, M to hide the bar, Esc to leave.</p>
    </div>
  {/if}
</div>

{#snippet endScreen()}
  <div class="end-card">
    <p class="muted">End of {current ? chapterLabel(current) : 'chapter'}</p>
    {#if nextChapter}
      <button class="btn primary" onclick={() => open(nextChapter)}>Next: {chapterLabel(nextChapter)}</button>
    {:else}
      <p>You're caught up.</p>
    {/if}
    <a class="btn" href={href(['manga', source, manga])} onclick={exit}>Back to chapters</a>
  </div>
{/snippet}

<style>
  .scope {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }
  .scope span {
    flex: 1;
  }
  .reader {
    position: fixed;
    inset: 0;
    background: #0c0b0e;
    color: #ece8f1;
    color-scheme: dark;
    --surface: #1d1b22;
    --surface-2: #26232d;
    --border: #34303c;
    --text: #ece8f1;
    --muted: #9a94a6;
  }
  .view {
    position: absolute;
    inset: 0;
  }
  .center {
    height: 100%;
    display: grid;
    place-items: center;
    padding: 24px;
  }
  .dismiss {
    position: absolute;
    inset: 0;
  }
  .bar {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 8px 12px;
    background: rgb(12 11 14 / 0.88);
    backdrop-filter: blur(8px);
    border-bottom: 1px solid var(--border);
  }
  .bar .btn {
    color: inherit;
  }
  .title {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    padding: 0 6px;
  }
  .chapter {
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .small {
    font-size: 0.82rem;
  }
  .settings {
    position: absolute;
    top: 60px;
    right: 12px;
    width: min(340px, calc(100vw - 24px));
    max-height: calc(100vh - 80px);
    overflow-y: auto;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 14px 16px;
    box-shadow: 0 8px 30px rgb(0 0 0 / 0.5);
  }
  fieldset {
    border: none;
    padding: 0;
    margin: 0 0 14px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  legend {
    font-size: 0.82rem;
    font-weight: 600;
    color: var(--muted);
    margin-bottom: 4px;
  }
  label {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .range input {
    flex: 1;
  }
  .keys {
    margin: 0;
  }
  .end-card {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    text-align: center;
  }
</style>
