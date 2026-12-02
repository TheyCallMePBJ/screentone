<script lang="ts">
  import { api, imageUrl, onLibraryChanged, type UpdateEntry } from '../lib/api';
  import { chapterLabel } from '../lib/chapters';
  import { href } from '../lib/router.svelte';
  import ErrorNotice from '../components/ErrorNotice.svelte';
  import Spinner from '../components/Spinner.svelte';

  let updates = $state<UpdateEntry[] | null>(null);
  let error = $state<unknown>(null);
  let brokenCovers = $state<Record<string, boolean>>({});

  async function load() {
    error = null;
    try {
      updates = await api.updates(300);
    } catch (e) {
      error = e;
    }
  }

  $effect(() => {
    load();
    const unlisten = onLibraryChanged(load);
    return () => {
      unlisten.then((f) => f());
    };
  });

  function day(ms: number): string {
    const d = new Date(ms);
    const today = new Date();
    const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
    if (d.toDateString() === today.toDateString()) return 'Today';
    if (d.toDateString() === yesterday.toDateString()) return 'Yesterday';
    return d.toLocaleDateString(undefined, { dateStyle: 'full' });
  }

  let groups = $derived.by(() => {
    const out: { day: string; items: UpdateEntry[] }[] = [];
    for (const u of updates ?? []) {
      const label = day(u.found_at);
      if (out.at(-1)?.day !== label) out.push({ day: label, items: [] });
      out.at(-1)!.items.push(u);
    }
    return out;
  });

  const key = (u: UpdateEntry) => `${u.source_id}/${u.manga_id}/${u.chapter.id}`;
</script>

<div class="page">
  <div class="page-header"><h1>Updates</h1></div>

  {#if error}
    <ErrorNotice {error} onretry={load} />
  {:else if !updates}
    <Spinner />
  {:else if updates.length === 0}
    <p class="muted">No new chapters yet. New chapters of titles in your library show up here after an update check.</p>
  {:else}
    {#each groups as g (g.day)}
      <section>
        <h2>{g.day}</h2>
        <ul>
          {#each g.items as u (key(u))}
            <li class:read={u.read}>
              <a href={href(['read', u.source_id, u.manga_id, u.chapter.id])}>
                <span class="thumb">
                  {#if u.cover && !brokenCovers[key(u)]}
                    <img src={imageUrl(u.source_id, u.cover)} alt="" loading="lazy" onerror={() => (brokenCovers[key(u)] = true)} />
                  {/if}
                </span>
                <span class="text">
                  <span class="title">{u.title || u.manga_id}</span>
                  <span class="muted small">{chapterLabel(u.chapter)}</span>
                </span>
                {#if !u.read}<span class="dot" title="Unread"></span>{/if}
              </a>
            </li>
          {/each}
        </ul>
      </section>
    {/each}
  {/if}
</div>

<style>
  section {
    max-width: 1100px;
    margin-bottom: 24px;
  }
  h2 {
    font-size: 0.95rem;
    color: var(--muted);
    margin-bottom: 8px;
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
  a {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 12px;
    text-decoration: none;
  }
  a:hover {
    background: var(--surface-2);
  }
  .thumb {
    width: 40px;
    height: 56px;
    flex: none;
    border-radius: 6px;
    overflow: hidden;
    background: var(--surface-2);
  }
  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .title {
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .small {
    font-size: 0.85rem;
  }
  .read .title,
  .read .thumb {
    opacity: 0.55;
  }
  .dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    background: var(--accent);
    flex: none;
  }
</style>
