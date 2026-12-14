<script lang="ts">
  import { untrack } from 'svelte';
  import { route, href, nextEntry, onLeave, setEntryTab } from './lib/router.svelte';
  import SearchAll from './routes/SearchAll.svelte';
  import Browse from './routes/Browse.svelte';
  import Library from './routes/Library.svelte';
  import Manga from './routes/Manga.svelte';
  import Search from './routes/Search.svelte';
  import Section from './routes/Section.svelte';
  import SourceList from './routes/SourceList.svelte';
  import SourceSettings from './routes/SourceSettings.svelte';
  import Sources from './routes/Sources.svelte';
  import Updates from './routes/Updates.svelte';
  import Reader from './routes/reader/Reader.svelte';
  import Settings from './routes/Settings.svelte';
  import Toasts from './components/Toasts.svelte';
  import UpdateBanner from './components/UpdateBanner.svelte';

  let p = $derived(route.path);
  let reading = $derived(p[0] === 'read' && p.length === 4);
  type Tab = 'library' | 'updates' | 'browse' | 'sources' | 'settings';
  const roots: Record<Tab, string> = {
    library: '#/',
    updates: '#/updates',
    browse: '#/browse',
    sources: '#/sources',
    settings: '#/settings',
  };
  /** Each tab's last page, so switching tabs and back returns to it. */
  let last = $state({ ...roots });
  /** For a title's page in `last`: the page the title was opened from. */
  const lastParent: Partial<Record<Tab, string | null>> = {};
  // A title belongs to the tab it was opened from; back/forward bring back
  // the tab its history entry was shown under.
  let tab = $state<Tab>('library');
  $effect(() => {
    const t: Tab | null =
      p.length === 0
        ? 'library'
        : p[0] === 'updates' || p[0] === 'sources' || p[0] === 'settings'
          ? p[0]
          : p[0] === 'manga' || p[0] === 'read'
            ? null
            : 'browse';
    const saved = route.entry.tab as Tab | undefined;
    untrack(() => {
      tab = t ?? (saved && saved in roots ? saved : tab);
      setEntryTab(tab);
      if (p[0] !== 'read') {
        last[tab] = location.hash || '#/';
        lastParent[tab] = route.entry.parent ?? null;
      }
    });
  });
  /** The tab's last page; its first page when the tab is already open. */
  const tabHref = (t: Tab) => (t === tab ? roots[t] : last[t]);
  /** A tab click opens a page under that tab (a title it reopens isn't
   *  under the tab that was open, and still goes up to where it came from). */
  function tabClick(t: Tab) {
    const to = tabHref(t);
    if (to !== (location.hash || '#/')) nextEntry({ tab: t, parent: to === last[t] ? (lastParent[t] ?? null) : null });
  }

  // Pages open at the top, or where they were left when coming back.
  let main = $state<HTMLElement>();
  const scrolls = new Map<string, number>();
  // A page's position is taken as it's left, before the next page replaces
  // it (not from scroll events, whose timing varies with the machine).
  onLeave((hash) => {
    if (main) scrolls.set(hash, main.scrollTop);
  });
  $effect(() => {
    void p;
    untrack(() => restoreScroll(scrolls.get(location.hash || '#/') ?? 0));
  });
  let restoring = 0;
  function restoreScroll(target: number) {
    const id = ++restoring;
    const started = performance.now();
    const step = () => {
      if (id !== restoring) return;
      // Wait (briefly) for the page to be tall enough.
      if (!main || main.scrollHeight - main.clientHeight >= target || performance.now() - started > 3000) {
        main?.scrollTo({ top: target });
      } else requestAnimationFrame(step);
    };
    step();
  }
</script>

{#if reading}
  <Reader source={p[1]} manga={p[2]} chapter={p[3]} />
{:else}
  <div class="shell">
    <nav aria-label="Main">
      <a class="logo" href={href([])} aria-label="screentone">
        <svg viewBox="0 0 32 32" aria-hidden="true">
          <rect width="32" height="32" rx="8" fill="currentColor" />
          {#each [0, 1, 2, 3] as y (y)}
            {#each [0, 1, 2, 3] as x (x)}
              <circle cx={5 + x * 7.3} cy={5 + y * 7.3} r={0.9 + (x + y) * 0.42} fill="var(--bg)" />
            {/each}
          {/each}
        </svg>
      </a>
      <a class="tab" class:active={tab === 'library'} href={tabHref('library')} onclick={() => tabClick('library')}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 4h4v16H5zM10 4h4v16h-4zM15.5 5.2l3.8-1 3.7 14.6-3.8 1z" /></svg>
        <span>Library</span>
      </a>
      <a class="tab" class:active={tab === 'updates'} href={tabHref('updates')} onclick={() => tabClick('updates')}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 6a6 6 0 0 0-6 6v4l-2 2h16l-2-2v-4a6 6 0 0 0-6-6zM10 20a2 2 0 0 0 4 0" /></svg>
        <span>Updates</span>
      </a>
      <a class="tab" class:active={tab === 'browse'} href={tabHref('browse')} onclick={() => tabClick('browse')}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 5h7v14H4zM13 5h7v6h-7zM13 13h7v6h-7z" /></svg>
        <span>Browse</span>
      </a>
      <a class="tab" class:active={tab === 'sources'} href={tabHref('sources')} onclick={() => tabClick('sources')}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v12m0 0-4-4m4 4 4-4M5 17v3h14v-3" /></svg>
        <span>Sources</span>
      </a>
      <a class="tab settings-tab" class:active={tab === 'settings'} href={tabHref('settings')} onclick={() => tabClick('settings')}>
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <circle cx="12" cy="12" r="3" />
          <path
            d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"
          />
        </svg>
        <span>Settings</span>
      </a>
    </nav>
    <main bind:this={main}>
      <UpdateBanner />
      {#if p.length === 0}
        <Library />
      {:else if p[0] === 'updates' && p.length === 1}
        <Updates />
      {:else if p[0] === 'browse' && p.length === 1}
        <SourceList />
      {:else if p[0] === 'settings' && p.length === 1}
        <Settings />
      {:else if p[0] === 'sources' && p[2] === 'settings' && p.length === 3}
        <SourceSettings source={p[1]} />
      {:else if p[0] === 'sources'}
        <Sources />
      {:else if p[0] === 'browse' && p.length === 2}
        <Browse source={p[1]} />
      {:else if p[0] === 'browse' && p[2] === 'section' && p.length === 4}
        <Section source={p[1]} section={p[3]} title={route.query.get('title') ?? ''} />
      {:else if p[0] === 'search' && p.length === 1}
        <SearchAll q={route.query.get('q') ?? ''} />
      {:else if p[0] === 'search' && p.length === 2}
        <Search source={p[1]} q={route.query.get('q') ?? ''} />
      {:else if p[0] === 'manga' && p.length === 3}
        <Manga source={p[1]} manga={p[2]} />
      {:else}
        <div class="page">
          <h1>Not found</h1>
          <p><a href={href([])}>Back to the library</a></p>
        </div>
      {/if}
    </main>
  </div>
{/if}

<Toasts />

<style>
  .shell {
    display: flex;
    height: 100%;
  }
  nav {
    width: var(--sidebar);
    flex: none;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 14px 0;
    border-right: 1px solid var(--border);
    background: var(--surface);
  }
  .logo {
    color: var(--text);
    margin-bottom: 14px;
  }
  .logo svg {
    width: 34px;
    height: 34px;
    display: block;
  }
  .tab {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    width: 62px;
    padding: 8px 0;
    border-radius: 10px;
    font-size: 0.72rem;
    text-decoration: none;
    color: var(--muted);
  }
  .tab svg {
    width: 22px;
    height: 22px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  /* Settings sits at the bottom of the sidebar. */
  .settings-tab {
    margin-top: auto;
  }
  .tab:hover {
    background: var(--surface-2);
  }
  .tab.active {
    color: var(--accent);
    background: var(--surface-2);
  }
  main {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
  }
  @media (max-width: 640px) {
    .shell {
      flex-direction: column-reverse;
    }
    nav {
      width: 100%;
      flex-direction: row;
      justify-content: center;
      padding: 4px 0;
      border-right: none;
      border-top: 1px solid var(--border);
    }
    .logo {
      display: none;
    }
  }
</style>
