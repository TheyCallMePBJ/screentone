<script lang="ts">
  import type { Snippet } from 'svelte';
  import { imageUrl } from '../../lib/api';
  import type { Direction, Fit, Spread } from '../../lib/settings.svelte';
  import PageImage from '../../components/PageImage.svelte';

  let {
    source,
    pages,
    start = 0,
    direction,
    spread,
    fit,
    onpage,
    ontap,
    onprevchapter,
    onnextchapter,
    end,
  }: {
    source: string;
    pages: string[];
    /** Page to open at (resuming). */
    start?: number;
    direction: Direction;
    spread: Spread;
    fit: Fit;
    onpage: (index: number) => void;
    ontap: () => void;
    /** Called when paging back from the first page. */
    onprevchapter?: () => void;
    /** Called when paging forward from the end screen. */
    onnextchapter?: () => void;
    /** The end screen, shown after the last page. */
    end: Snippet;
  } = $props();

  /** Natural sizes, from loaded or preloaded images. */
  let sizes = $state<Record<number, { w: number; h: number }>>({});
  /** First page of the spread being shown. */
  let anchor = $state(0);
  let atEnd = $state(false);
  let stage = $state<HTMLElement>();

  $effect(() => {
    void pages;
    sizes = {};
    anchor = Math.min(start, pages.length - 1);
    atEnd = false;
  });

  const isWide = (i: number) => {
    const s = sizes[i];
    return !!s && s.w > s.h * 1.1;
  };

  // In two-page mode the first page (usually the cover) and wide pages
  // (already a full spread) stand alone; other pages pair up.
  let spreads = $derived.by(() => {
    const out: number[][] = [];
    for (let i = 0; i < pages.length; ) {
      if (spread === 'single' || i === 0 || isWide(i) || i + 1 >= pages.length || isWide(i + 1)) {
        out.push([i]);
        i += 1;
      } else {
        out.push([i, i + 1]);
        i += 2;
      }
    }
    return out;
  });

  let position = $derived(Math.max(0, spreads.findIndex((s) => s.includes(anchor))));
  let shown = $derived(spreads[position] ?? []);

  $effect(() => {
    onpage(shown[shown.length - 1] ?? 0);
  });

  // Preload the next two spreads and the previous one; keep references so
  // the requests aren't dropped, and learn page sizes for spread layout.
  const preloaded = new Map<number, HTMLImageElement>();
  $effect(() => {
    const wanted = new Set(
      [spreads[position - 1], spreads[position + 1], spreads[position + 2]].flat().filter((i) => i !== undefined),
    );
    for (const i of wanted) {
      if (preloaded.has(i) || sizes[i]) continue;
      const img = new Image();
      img.decoding = 'async';
      img.onload = () => (sizes[i] = { w: img.naturalWidth, h: img.naturalHeight });
      img.src = imageUrl(source, pages[i]);
      preloaded.set(i, img);
    }
    for (const i of preloaded.keys()) if (!wanted.has(i)) preloaded.delete(i);
  });

  function next() {
    if (atEnd) onnextchapter?.();
    else if (position < spreads.length - 1) anchor = spreads[position + 1][0];
    else atEnd = true;
    stage?.scrollTo({ top: 0 });
  }

  function prev() {
    if (atEnd) atEnd = false;
    else if (position > 0) anchor = spreads[position - 1][0];
    else onprevchapter?.();
    stage?.scrollTo({ top: 0 });
  }

  /** Goes toward the left or right edge, following the reading direction. */
  function toward(side: 'left' | 'right') {
    if ((side === 'right') === (direction === 'ltr')) next();
    else prev();
  }

  function keydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey) return;
    switch (e.key) {
      case 'ArrowLeft':
        toward('left');
        break;
      case 'ArrowRight':
        toward('right');
        break;
      case ' ':
      case 'PageDown':
        if (e.shiftKey) prev();
        else next();
        break;
      case 'PageUp':
      case 'Backspace':
        prev();
        break;
      case 'Home':
        atEnd = false;
        anchor = 0;
        break;
      case 'End':
        anchor = spreads[spreads.length - 1]?.[0] ?? 0;
        break;
      default:
        return;
    }
    e.preventDefault();
  }

  function click(e: MouseEvent) {
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const x = (e.clientX - rect.left) / rect.width;
    if (x < 1 / 3) toward('left');
    else if (x > 2 / 3) toward('right');
    else ontap();
  }
</script>

<svelte:window onkeydown={keydown} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="stage fit-{fit}" class:rtl={direction === 'rtl'} bind:this={stage} onclick={click}>
  {#if atEnd}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="end" onclick={(e) => e.stopPropagation()}>{@render end()}</div>
  {:else}
    <div class="spread" class:double={shown.length === 2}>
      {#each shown as i (i)}
        <PageImage
          {source}
          url={pages[i]}
          index={i}
          class="page-img"
          onsize={(w, h) => {
            if (!sizes[i]) sizes[i] = { w, h };
          }}
        />
      {/each}
    </div>
  {/if}
</div>

<style>
  .stage {
    position: absolute;
    inset: 0;
    overflow: auto;
    user-select: none;
  }
  .spread {
    min-height: 100%;
    display: flex;
    justify-content: center;
    align-items: center;
  }
  .rtl .spread {
    flex-direction: row-reverse;
  }
  /* Fit height: the whole spread fits in the window. */
  .fit-height .spread {
    height: 100%;
  }
  .fit-height :global(img.page-img) {
    /* The box is the page itself (width follows the aspect ratio), so the
       two pages of a centred spread touch. object-fit only matters when a
       page is too wide for its half and gets squeezed. */
    height: 100%;
    width: auto;
    max-width: 100%;
    object-fit: contain;
  }
  .fit-height .double :global(img.page-img) {
    max-width: 50%;
  }
  /* The two pages of a spread meet at the spine: pin each page's content
     toward the middle of its half. DOM order is reading order, and RTL
     reverses the row. */
  .double :global(img.page-img:first-child) {
    object-position: right center;
  }
  .double :global(img.page-img:last-child) {
    object-position: left center;
  }
  .rtl .double :global(img.page-img:first-child) {
    object-position: left center;
  }
  .rtl .double :global(img.page-img:last-child) {
    object-position: right center;
  }
  /* Fit width: as wide as the window, scroll down for the rest. */
  .fit-width .spread {
    align-items: flex-start;
  }
  .fit-width :global(img.page-img) {
    width: 100%;
    height: auto;
  }
  .fit-width .double :global(img.page-img) {
    width: 50%;
  }
  .fit-original .spread {
    align-items: flex-start;
  }
  .end {
    min-height: 100%;
    display: grid;
    place-items: center;
    padding: 24px;
  }
</style>
