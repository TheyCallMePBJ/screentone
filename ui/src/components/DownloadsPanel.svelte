<script lang="ts">
  // Settings → Downloads: where they go, how much room they take, and the
  // queue (pause, retry, cancel).
  import { onDestroy } from 'svelte';
  import {
    api,
    errorMessage,
    onDownloadProgress,
    onDownloadsChanged,
    type DownloadsInfo,
    type QueuedDownload,
  } from '../lib/api';
  import { chapterLabel } from '../lib/chapters';
  import { href } from '../lib/router.svelte';
  import { formatBytes } from '../lib/format';

  let info = $state<DownloadsInfo | null>(null);
  let queue = $state<QueuedDownload[] | null>(null);
  let error = $state<string | null>(null);
  /** Moving the downloads to another folder. */
  let moving = $state(false);
  let solving = $state<string | null>(null);

  async function load() {
    try {
      [info, queue] = await Promise.all([api.downloadsInfo(), api.downloadQueue()]);
    } catch (e) {
      error = errorMessage(e);
    }
  }
  load();

  // The size is worked out on disk; don't redo it on every queue change.
  let reloadTimer: ReturnType<typeof setTimeout> | undefined;
  const offs = [
    onDownloadsChanged(() => {
      clearTimeout(reloadTimer);
      reloadTimer = setTimeout(load, 150);
    }),
    onDownloadProgress((p) => {
      const d = queue?.find((q) => q.source_id === p.source_id && q.manga_id === p.manga_id && q.chapter_id === p.chapter_id);
      if (d) {
        d.saved = p.saved;
        d.pages = p.pages;
      }
    }),
  ];
  onDestroy(() => {
    clearTimeout(reloadTimer);
    offs.forEach((u) => u.then((f) => f()));
  });

  async function run(f: () => Promise<unknown>) {
    error = null;
    try {
      await f();
    } catch (e) {
      error = errorMessage(e);
    }
    await load();
  }

  async function move(f: () => Promise<DownloadsInfo | null>) {
    moving = true;
    await run(f);
    moving = false;
  }

  /** Passes a source's Cloudflare check, then tries its downloads again. */
  async function solve(source: string) {
    solving = source;
    await run(async () => {
      if ((await api.solveCloudflare(source)) !== 'closed') await api.retryDownloads();
    });
    solving = null;
  }

  let failed = $derived(queue?.filter((q) => q.state === 'failed').length ?? 0);
  let waiting = $derived(queue?.filter((q) => q.state === 'queued').length ?? 0);
</script>

<div class="card">
  {#if info}
    <div class="line">
      <span class="path">
        <span>Downloads folder{info.default ? '' : ' (your choice)'}</span>
        <code>{info.dir}</code>
        <span class="muted small">{moving ? 'Moving the downloads…' : `Downloads take up ${formatBytes(info.size)}.`}</span>
      </span>
      <span class="buttons">
        <button class="btn small" disabled={moving} onclick={() => move(api.chooseDownloadsDir)}>Change…</button>
        {#if !info.default}
          <button class="btn small ghost" disabled={moving} onclick={() => move(api.resetDownloadsDir)}>Use the default</button>
        {/if}
        <button class="btn small ghost" onclick={() => run(api.openDownloadsFolder)}>Open folder</button>
      </span>
    </div>
    <label class="line option" data-setting="autoNew">
      <span class="path">
        <span>Download new chapters</span>
        <span class="muted small">New chapters of titles in your library are downloaded as they're found.</span>
      </span>
      <input
        type="checkbox"
        checked={info.auto_new}
        onchange={(e) => run(() => api.setDownloadOptions({ autoNew: e.currentTarget.checked }))}
      />
    </label>
    <label class="line option" data-setting="deleteRead">
      <span class="path">
        <span>Delete chapters after reading</span>
        <span class="muted small">A downloaded chapter is deleted once you've read it and moved on, or when you mark it read.</span>
      </span>
      <input
        type="checkbox"
        checked={info.delete_read}
        onchange={(e) => run(() => api.setDownloadOptions({ deleteRead: e.currentTarget.checked }))}
      />
    </label>
    <div class="line" data-setting="queue">
      <span>
        {#if !queue?.length}
          Nothing waiting to download.
        {:else}
          {waiting ? `${waiting} chapter${waiting === 1 ? '' : 's'} waiting` : 'Nothing waiting'}{failed ? ` · ${failed} failed` : ''}{info.paused && waiting ? ' · paused' : ''}
        {/if}
      </span>
      <span class="buttons">
        {#if failed}
          <button class="btn small ghost" onclick={() => run(api.retryDownloads)}>Retry failed</button>
        {/if}
        {#if info.paused || waiting}
          <button class="btn small" onclick={() => run(() => api.pauseDownloads(!info!.paused))}>{info.paused ? 'Resume' : 'Pause'}</button>
        {/if}
      </span>
    </div>
    {#if queue?.length}
      <ul class="queue">
        {#each queue as q (q.source_id + '/' + q.manga_id + '/' + q.chapter_id)}
          <li class:failed={q.state === 'failed'}>
            <span class="what">
              <a href={href(['manga', q.source_id, q.manga_id])}>{q.title}</a>
              <span class="muted small">{q.chapter.number >= 0 || q.chapter.name ? chapterLabel(q.chapter) : q.chapter_id}</span>
              {#if q.state === 'failed'}
                <span class="error small">{q.cloudflare ? 'The source needs a Cloudflare check.' : q.error}</span>
              {:else if q.pages}
                <progress max={q.pages} value={q.saved} aria-label="Pages downloaded">{q.saved}/{q.pages}</progress>
              {/if}
            </span>
            <span class="muted small status">
              {q.state === 'failed' ? 'Failed' : q.pages ? `${q.saved}/${q.pages}` : info.paused ? 'Paused' : 'Waiting'}
            </span>
            <span class="buttons">
              {#if q.cloudflare}
                <button class="btn small" disabled={solving !== null} onclick={() => solve(q.source_id)}>
                  {solving === q.source_id ? 'Waiting for the check…' : 'Open the check'}
                </button>
              {/if}
              <button
                class="btn small ghost"
                aria-label="Cancel {q.title} {chapterLabel(q.chapter)}"
                onclick={() => run(() => api.removeDownloads(q.source_id, q.manga_id, [q.chapter_id]))}>Cancel</button
              >
            </span>
          </li>
        {/each}
      </ul>
    {/if}
  {:else if !error}
    <div class="line muted">…</div>
  {/if}
</div>
{#if error}<p class="error small">{error}</p>{/if}

<style>
  .card {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }
  .line,
  .queue li {
    padding: 12px 14px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .option {
    flex-wrap: nowrap;
    cursor: pointer;
  }
  .line + .line,
  .queue {
    border-top: 1px solid var(--border);
  }
  .queue {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 420px;
    overflow-y: auto;
  }
  .queue li + li {
    border-top: 1px solid var(--border);
  }
  .queue li {
    padding: 8px 14px;
    flex-wrap: nowrap;
  }
  .what {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    flex: 1;
  }
  .what a {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  progress {
    width: 100%;
    max-width: 320px;
    height: 6px;
    accent-color: var(--accent);
  }
  .status {
    white-space: nowrap;
  }
  .path {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }
  .path code {
    font-size: 0.8rem;
    color: var(--muted);
    overflow-wrap: anywhere;
    -webkit-user-select: text;
    user-select: text;
  }
  .buttons {
    display: flex;
    gap: 8px;
    flex: none;
  }
  .small {
    font-size: 0.85rem;
  }
  .error {
    color: var(--danger);
  }
</style>
