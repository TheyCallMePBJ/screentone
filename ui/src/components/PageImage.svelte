<script lang="ts">
  import { onDestroy } from 'svelte';
  import { imageFailure, imageUrl } from '../lib/api';
  import ErrorNotice from './ErrorNotice.svelte';

  let {
    source,
    url,
    index,
    onsize,
    class: className = '',
  }: {
    source: string;
    url: string;
    index: number;
    /** Natural size, once the image has loaded. */
    onsize?: (width: number, height: number) => void;
    class?: string;
  } = $props();

  let attempt = $state(0);
  let failure = $state<{ cloudflare: boolean; message: string } | null>(null);
  let src = $derived(imageUrl(source, url, attempt));

  // Leaving the reader aborts loading images, which reports them failed.
  let gone = false;
  onDestroy(() => (gone = true));

  async function failed() {
    if (gone) return;
    const url = src;
    failure = { cloudflare: false, message: 'Loading…' };
    const why = await imageFailure(url);
    if (!gone) failure = why;
  }

  function retry() {
    failure = null;
    attempt++;
  }
</script>

{#if failure}
  <div class="failed {className}">
    <span class="muted">Page {index + 1} didn't load.</span>
    {#if failure.cloudflare}
      <ErrorNotice error={null} cloudflare {source} onretry={retry} />
    {:else}
      <span class="muted small">{failure.message}</span>
      <button class="btn small" onclick={(e) => { e.stopPropagation(); retry(); }}>Retry</button>
    {/if}
  </div>
{:else}
  <img
    class={className}
    {src}
    alt="Page {index + 1}"
    decoding="async"
    draggable="false"
    onload={(e) => {
      const img = e.currentTarget as HTMLImageElement;
      onsize?.(img.naturalWidth, img.naturalHeight);
    }}
    onerror={failed}
  />
{/if}

<style>
  img {
    display: block;
    user-select: none;
  }
  .failed {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    padding: 40px 16px;
    min-height: 50vh;
    width: 100%;
    text-align: center;
  }
  .small {
    font-size: 0.85rem;
    max-width: 480px;
    word-break: break-word;
  }
</style>
