<script lang="ts">
  import { route, href } from './lib/router.svelte';
  import Browse from './routes/Browse.svelte';
  import Home from './routes/Home.svelte';
  import Manga from './routes/Manga.svelte';
  import Search from './routes/Search.svelte';
  import Section from './routes/Section.svelte';
  import Sources from './routes/Sources.svelte';
  import Reader from './routes/reader/Reader.svelte';

  let p = $derived(route.path);
  let reading = $derived(p[0] === 'read' && p.length === 4);
  let tab = $derived(p[0] === 'sources' ? 'sources' : 'browse');

  // Scroll back to the top when moving between pages (not within the reader).
  let main = $state<HTMLElement>();
  $effect(() => {
    void p;
    main?.scrollTo({ top: 0 });
  });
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
      <a class="tab" class:active={tab === 'browse'} href={href([])}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 5h7v14H4zM13 5h7v6h-7zM13 13h7v6h-7z" /></svg>
        <span>Browse</span>
      </a>
      <a class="tab" class:active={tab === 'sources'} href={href(['sources'])}>
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3v12m0 0-4-4m4 4 4-4M5 17v3h14v-3" /></svg>
        <span>Sources</span>
      </a>
    </nav>
    <main bind:this={main}>
      {#if p.length === 0}
        <Home />
      {:else if p[0] === 'sources'}
        <Sources />
      {:else if p[0] === 'browse' && p.length === 2}
        <Browse source={p[1]} />
      {:else if p[0] === 'browse' && p[2] === 'section' && p.length === 4}
        <Section source={p[1]} section={p[3]} title={route.query.get('title') ?? ''} />
      {:else if p[0] === 'search' && p.length === 2}
        <Search source={p[1]} q={route.query.get('q') ?? ''} />
      {:else if p[0] === 'manga' && p.length === 3}
        <Manga source={p[1]} manga={p[2]} />
      {:else}
        <div class="page">
          <h1>Not found</h1>
          <p><a href={href([])}>Back to browsing</a></p>
        </div>
      {/if}
    </main>
  </div>
{/if}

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
