<script lang="ts">
  import { imageUrl, type MangaTile } from '../lib/api';
  import { href } from '../lib/router.svelte';

  let { source, tile, large = false }: { source: string; tile: MangaTile; large?: boolean } = $props();

  let failed = $state(false);
  let src = $derived(imageUrl(source, tile.image));
</script>

<a class="cover" class:large href={href(['manga', source, tile.id])} title={tile.title}>
  <div class="art">
    {#if src && !failed}
      <img {src} alt="" loading="lazy" decoding="async" onerror={() => (failed = true)} />
    {:else}
      <span class="initial">{tile.title.trim().charAt(0) || '?'}</span>
    {/if}
  </div>
  <span class="title">{tile.title}</span>
  {#if tile.subtitle}<span class="subtitle">{tile.subtitle}</span>{/if}
</a>

<style>
  .cover {
    display: flex;
    flex-direction: column;
    gap: 4px;
    text-decoration: none;
    min-width: 0;
  }
  .art {
    aspect-ratio: 2 / 3;
    border-radius: 8px;
    overflow: hidden;
    background: var(--surface-2);
    display: grid;
    place-items: center;
    box-shadow: var(--shadow);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
    transition: transform 0.15s ease;
  }
  .cover:hover img {
    transform: scale(1.03);
  }
  .initial {
    font-size: 2.2rem;
    color: var(--muted);
  }
  .title {
    font-size: 0.9rem;
    font-weight: 550;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .subtitle {
    font-size: 0.8rem;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .large .title {
    font-size: 1rem;
  }
</style>
