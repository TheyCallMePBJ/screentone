<script lang="ts">
  import { api, type Cursor } from '../lib/api';
  import { backTo, href } from '../lib/router.svelte';
  import InfiniteGrid from '../components/InfiniteGrid.svelte';

  let { source, section, title }: { source: string; section: string; title: string } = $props();

  let load = $derived.by(() => {
    const s = source;
    const id = section;
    return (cursor: Cursor | null) => api.viewMore(s, id, cursor);
  });
</script>

<div class="page">
  <div class="page-header">
    <a class="btn ghost" href={href(['browse', source])} onclick={(e) => {
        e.preventDefault();
        backTo(['browse', source]);
      }}>←</a>
    <h1>{title || section}</h1>
  </div>
  <InfiniteGrid {source} {load} cacheKey={JSON.stringify(['section', source, section])} />
</div>
