<script lang="ts">
  import {
    api,
    onLibraryChanged,
    onUpdateProgress,
    type Category,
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
  import { sortByMainSource, unreadFirst as prefersUnreadFirst } from '../lib/libraryprefs';

  type Sort = 'read' | 'updated' | 'title' | 'added';
  const SORTS: Record<Sort, string> = {
    read: 'Recently read',
    updated: 'Latest update',
    title: 'Title',
    added: 'Date added',
  };

  let entries = $state<LibraryEntry[] | null>(null);
  let categories = $state<Category[]>([]);

  // Sections: a category tab ('all', a category's id, or 'none' for titles
  // in no category), and how far along the titles are.
  type Tab = 'all' | 'none' | number;
  type Show = 'all' | 'progress' | 'unstarted' | 'done';
  const SHOWS: Record<Show, string> = {
    all: 'All',
    progress: 'In progress',
    unstarted: 'Not started',
    done: 'Caught up',
  };
  let tab = $state<Tab>(stored('screentone.libraryTab', 'all', (v) => (v === 'all' || v === 'none' ? v : Number(v) || 'all')));
  let show = $state<Show>(stored('screentone.libraryShow', 'all', (v) => (v in SHOWS ? (v as Show) : 'all')));

  function stored<T>(key: string, fallback: T, parse: (v: string) => T): T {
    try {
      const v = localStorage.getItem(key);
      return v === null ? fallback : parse(v);
    } catch {
      return fallback;
    }
  }

  $effect(() => {
    try {
      localStorage.setItem('screentone.libraryTab', String(tab));
      localStorage.setItem('screentone.libraryShow', show);
    } catch {}
  });

  /** How far along a title is. */
  function progressOf(e: LibraryEntry): Exclude<Show, 'all'> {
    if (e.chapters > 0 && e.unread === 0) return 'done';
    if (e.unread >= e.chapters && !e.resume?.started) return 'unstarted';
    return 'progress';
  }

  const inTab = (e: LibraryEntry, t: Tab) =>
    t === 'all' ? true : t === 'none' ? !e.categories?.length : !!e.categories?.includes(t);

  let tabs = $derived.by(() => {
    if (!entries || categories.length === 0) return [];
    const list = entries;
    const count = (t: Tab) => list.filter((e) => inTab(e, t)).length;
    const out: { key: Tab; label: string; count: number }[] = [{ key: 'all', label: 'All', count: list.length }];
    for (const c of categories) out.push({ key: c.id, label: c.name, count: count(c.id) });
    const none = count('none');
    if (none) out.push({ key: 'none', label: 'No category', count: none });
    return out;
  });

  // A tab that's gone (its category deleted) falls back to All.
  $effect(() => {
    if (entries && tab !== 'all' && !tabs.some((t) => t.key === tab)) tab = 'all';
  });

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
  );
  let filter = $state('');
  let sort = $state<Sort>(loadSort());
  /** Titles with unread chapters before caught-up ones, each in sort order
   *  (Settings → Library). */
  const unreadFirst = prefersUnreadFirst();
  const mainSourceOnly = sortByMainSource();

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
      [entries, history, status, categories] = await Promise.all([
        api.library(),
        api.history(12),
        api.updateStatus(),
        api.categories(),
      ]);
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
    const list = entries.filter(
      (e) =>
        (!q || name(e).toLowerCase().includes(q)) &&
        (tabs.length === 0 || inTab(e, tab)) &&
        (show === 'all' || progressOf(e) === show),
    );
    const by = (f: (e: LibraryEntry) => number) => list.sort((a, b) => f(b) - f(a));
    if (sort === 'title') list.sort((a, b) => name(a).localeCompare(name(b)));
    else if (sort === 'read') by((e) => e.last_read_at ?? 0);
    else if (sort === 'updated') by((e) => (mainSourceOnly ? e.main_update_at : e.last_update_at) ?? 0);
    else by((e) => e.added_at ?? 0);
    if (unreadFirst) return [...list.filter((e) => e.unread > 0), ...list.filter((e) => e.unread === 0)];
    return list;
  });

  function readLink(e: LibraryEntry): string | undefined {
    return e.resume ? href(['read', e.reading.source_id, e.reading.manga_id, e.resume.chapter.id]) : undefined;
  }

  /** A series read from several sources opens on its main source (its
   *  Continue button still leads to the source read last). */
  const pageLink = (e: LibraryEntry) => href(['manga', e.source_id, e.manga_id]);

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
      {#if tabs.length}
        <div class="tabs" role="tablist" aria-label="Categories">
          {#each tabs as t (t.key)}
            <button class="chip" role="tab" aria-selected={tab === t.key} class:active={tab === t.key} onclick={() => (tab = t.key)}>
              {t.label} <span class="count">{t.count}</span>
            </button>
          {/each}
          <a class="btn small ghost edit" href={href(['settings'])}>Edit</a>
        </div>
      {/if}
      {#if entries.length}
        <div class="shows" role="group" aria-label="Show">
          {#each Object.entries(SHOWS) as [key, label] (key)}
            <button class="chip small" class:active={show === key} aria-pressed={show === key} onclick={() => (show = key as Show)}>{label}</button>
          {/each}
        </div>
      {/if}
      {#if entries.length === 0}
        <div class="empty">
          <p class="muted">Nothing saved yet. Open a title and press <strong>Add to library</strong> to keep it here and get its new chapters.</p>
          <a class="btn primary" href={href(['browse'])}>Browse sources</a>
        </div>
      {:else if shown.length === 0}
        <p class="muted">
          {#if filter.trim()}Nothing matches “{filter}”.{:else if show !== 'all'}No titles here are {SHOWS[show].toLowerCase()}.{:else}No titles in this category yet. Add them from a title's page.{/if}
        </p>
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
  .tabs,
  .shows {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin-bottom: 10px;
  }
  .shows {
    margin-bottom: 14px;
  }
  .chip {
    border: 1px solid var(--border);
    background: var(--surface);
    border-radius: 999px;
    padding: 5px 12px;
    cursor: pointer;
  }
  .chip.small {
    padding: 3px 10px;
    font-size: 0.85rem;
  }
  .chip:hover {
    background: var(--surface-2);
  }
  .chip.active {
    border-color: var(--accent);
    color: var(--accent);
  }
  .chip .count {
    color: var(--muted);
    font-size: 0.85em;
    margin-left: 2px;
  }
  .tabs .edit {
    margin-left: 4px;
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
