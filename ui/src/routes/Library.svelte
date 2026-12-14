<script lang="ts">
  import {
    api,
    onLibraryChanged,
    onUpdateProgress,
    type CheckSummary,
    type LibraryEntry,
    type UpdateProgress,
    type UpdateStatus,
  } from '../lib/api';
  import { relativeTime, resumeLabel } from '../lib/chapters';
  import { href } from '../lib/router.svelte';
  import Cover from '../components/Cover.svelte';
  import ErrorNotice from '../components/ErrorNotice.svelte';
  import Spinner from '../components/Spinner.svelte';

  type Sort = 'read' | 'updated' | 'title' | 'added';
  const SORTS: Record<Sort, string> = {
    read: 'Recently read',
    updated: 'Latest update',
    title: 'Title',
    added: 'Date added',
  };

  let entries = $state<LibraryEntry[] | null>(null);

  let history = $state<LibraryEntry[]>([]);
  let error = $state<unknown>(null);
  let status = $state<UpdateStatus | null>(null);
  let progress = $state<UpdateProgress | null>(null);
  let summary = $state<CheckSummary | null>(null);
  /** Titles whose last update check failed: from the check just run here,
   *  or (background checks) from the library itself. */
  let failures = $derived(
    summary?.failures ??
      (entries ?? [])
        .filter((e) => e.check_error)
        .map((e) => ({ source_id: e.source_id, manga_id: e.manga_id, title: e.title ?? '', error: e.check_error! })),
  );  let filter = $state('');
  let sort = $state<Sort>(loadSort());

  function loadSort(): Sort {
    try {
      const s = localStorage.getItem('screentone.librarySort');
      if (s && s in SORTS) return s as Sort;
    } catch {}
    return 'read';
  }

  $effect(() => {
    try {
      localStorage.setItem('screentone.librarySort', sort);
    } catch {}
  });

  async function load() {
    error = null;
    try {
      [entries, history, status] = await Promise.all([api.library(), api.history(12), api.updateStatus()]);
      if (!status.running) progress = null;
    } catch (e) {
      error = e;
    }
  }

  $effect(() => {
    load();
    const unlisten = [
      onLibraryChanged(load),
      onUpdateProgress((p) => {
        progress = p;
        if (status) status.running = p.done < p.total;
      }),
    ];
    return () => unlisten.forEach((u) => u.then((f) => f()));
  });

  async function checkNow() {
    summary = null;
    if (status) status.running = true;
    try {
      const s = await api.checkUpdates();
      if (!s.skipped) summary = s;
    } catch (e) {
      error = e;
    } finally {
      await load();
    }
  }

  const name = (e: LibraryEntry) => e.title || e.manga_id;

  let shown = $derived.by(() => {
    if (!entries) return [];
    const q = filter.trim().toLowerCase();
    const list = q ? entries.filter((e) => name(e).toLowerCase().includes(q)) : [...entries];
    const by = (f: (e: LibraryEntry) => number) => list.sort((a, b) => f(b) - f(a));
    if (sort === 'title') list.sort((a, b) => name(a).localeCompare(name(b)));
    else if (sort === 'read') by((e) => e.last_read_at ?? 0);
    else if (sort === 'updated') by((e) => e.last_update_at ?? 0);
    else by((e) => e.added_at ?? 0);
    return list;
  });

  function readLink(e: LibraryEntry): string | undefined {
    return e.resume ? href(['read', e.reading.source_id, e.reading.manga_id, e.resume.chapter.id]) : undefined;
  }

  /** A series read from several sources opens on the one read last. */
  const pageLink = (e: LibraryEntry) => href(['manga', e.reading.source_id, e.reading.manga_id]);

  function subtitle(e: LibraryEntry): string {
    if (!e.resume) return e.chapters ? 'Caught up' : '';
    if (!e.resume.started) return 'Not started';
    return resumeLabel(e.resume.chapter, e.resume.page, e.resume.pages);
  }
</script>

<div class="page">
  <div class="page-header">
    <h1>Library</h1>
    <div class="check">
      <span class="muted small" aria-live="polite">
        {#if status?.running}
          Checking for updates{progress ? ` · ${progress.done} of ${progress.total}` : '…'}{progress?.new_chapters
            ? ` · ${progress.new_chapters} new`
            : ''}
        {:else if summary}
          {summary.new_chapters ? `${summary.new_chapters} new chapter${summary.new_chapters === 1 ? '' : 's'}` : 'No new chapters'}
        {:else if status?.last_check}
          Checked {relativeTime(status.last_check)}
        {/if}
      </span>
      <button class="btn" onclick={checkNow} disabled={!entries?.length || status?.running}>Check for updates</button>
    </div>
  </div>

  {#if failures.length}
    <details class="failures">
      <summary>{failures.length} title{failures.length === 1 ? '' : 's'} couldn't be checked</summary>
      <ul>
        {#each failures as f (f.source_id + '/' + f.manga_id)}
          <li><a href={href(['manga', f.source_id, f.manga_id])}>{f.title || f.manga_id}</a> <span class="muted">({f.source_id}): {f.error}</span></li>
        {/each}
      </ul>
    </details>
  {/if}

  {#if error}
    <ErrorNotice {error} onretry={load} />
  {:else if !entries}
    <Spinner />
  {:else}
    {#if history.length}
      <section>
        <h2>Continue reading</h2>
        <div class="row">
          {#each history as e (e.source_id + '/' + e.manga_id)}
            <div class="row-item">
              <Cover
                source={e.source_id}
                tile={{ id: e.manga_id, title: name(e), image: e.cover, subtitle: subtitle(e) }}
                link={readLink(e)}
              />
            </div>
          {/each}
        </div>
      </section>
    {/if}

    <section>
      <div class="toolbar">
        <h2>Saved <span class="muted">{entries.length}</span></h2>
        {#if entries.length}
          <input class="input" type="search" placeholder="Filter" bind:value={filter} aria-label="Filter the library" />
          <select class="input" bind:value={sort} aria-label="Sort by">
            {#each Object.entries(SORTS) as [value, label] (value)}<option {value}>{label}</option>{/each}
          </select>
        {/if}
      </div>
      {#if entries.length === 0}
        <div class="empty">
          <p class="muted">Nothing saved yet. Open a title and press <strong>Add to library</strong> to keep it here and get its new chapters.</p>
          <a class="btn primary" href={href(['browse'])}>Browse sources</a>
        </div>
      {:else if shown.length === 0}
        <p class="muted">Nothing matches “{filter}”.</p>
      {:else}
        <div class="grid">
          {#each shown as e (e.source_id + '/' + e.manga_id)}
            <Cover
              source={e.source_id}
              tile={{ id: e.manga_id, title: name(e), image: e.cover, subtitle: subtitle(e) }}
              badge={e.unread}
              accent={e.new > 0}
              link={pageLink(e)}
            />
          {/each}
        </div>
      {/if}
    </section>
  {/if}
</div>

<style>
  .page-header {
    flex-wrap: wrap;
  }
  .check {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .small {
    font-size: 0.85rem;
  }
  section {
    margin-bottom: 28px;
  }
  section h2 {
    margin-bottom: 12px;
  }
  .row {
    display: grid;
    grid-auto-flow: column;
    grid-auto-columns: var(--cover);
    gap: 14px;
    overflow-x: auto;
    padding-bottom: 6px;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 12px;
  }
  .toolbar h2 {
    margin: 0 auto 0 0;
  }
  .toolbar .input {
    width: auto;
  }
  .toolbar input {
    width: 200px;
  }
  .empty {
    max-width: 480px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    align-items: flex-start;
  }
  .empty p {
    margin: 0;
  }
  .failures {
    margin-bottom: 20px;
    padding: 10px 14px;
    border-radius: var(--radius);
    background: var(--warning-bg);
    color: var(--warning-text);
  }
  .failures summary {
    cursor: pointer;
    font-weight: 600;
  }
  .failures ul {
    margin: 8px 0 0;
    padding-left: 18px;
  }
  .failures .muted {
    color: inherit;
    opacity: 0.85;
  }
</style>
