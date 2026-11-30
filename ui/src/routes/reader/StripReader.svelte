<script lang="ts">
  import { tick, untrack, type Snippet } from 'svelte';
  import PageImage from '../../components/PageImage.svelte';

  let {
    source,
    pages,
    start = 0,
    maxWidth,
    gap,
    onpage,
    ontap,
    end,
  }: {
    source: string;
    pages: string[];
    /** Page to open at (resuming). */
    start?: number;
    /** Strip width cap in px; 0 = full width. */
    maxWidth: number;
    gap: number;
    onpage: (index: number) => void;
    ontap: () => void;
    /** Shown after the last page (next chapter, …). */
    end: Snippet;
  } = $props();

  // Only pages near the viewport get an <img>; the rest keep their measured
  // size so the scroll position doesn't jump when they're dropped.
  const BEHIND = 4;
  const AHEAD = 8;

  // Keyed per chapter by the reader, so the first value of `start` is the one.
  let current = $state(untrack(() => start));
  /** Height / width per page, once known. */
  let ratios = $state<(number | null)[]>([]);
  let scroller = $state<HTMLElement>();

  $effect(() => {
    ratios = pages.map(() => null);
    current = start;
  });

  // Open at the start page. Pages above it have no size yet; they keep a
  // placeholder height until they load (see `measured`).
  let positioned = false;
  $effect(() => {
    if (!scroller || positioned) return;
    positioned = true;
    if (start > 0) scroller.querySelector(`.slot[data-index="${start}"]`)?.scrollIntoView({ block: 'start' });
  });

  /** The page at the top of the view, and how far its top is above it. */
  let anchor: { index: number; offset: number } | null = null;

  /** Records a page's size. Pages loading above the view would push it down
   *  (WebKitGTK has no scroll anchoring), so before a batch of size changes
   *  remember the page at the top of the view, and after the DOM updates
   *  scroll so it's back where it was. */
  function measured(i: number, w: number, h: number) {
    if (ratios[i]) return;
    if (scroller && !anchor) {
      const top = scroller.getBoundingClientRect().top;
      for (const el of scroller.querySelectorAll<HTMLElement>('.slot')) {
        const r = el.getBoundingClientRect();
        if (r.bottom > top) {
          anchor = { index: Number(el.dataset.index), offset: r.top - top };
          break;
        }
      }
      tick().then(restoreAnchor);
    }
    ratios[i] = h / w;
  }

  function restoreAnchor() {
    const a = anchor;
    anchor = null;
    if (!a || !scroller) return;
    const el = scroller.querySelector<HTMLElement>(`.slot[data-index="${a.index}"]`);
    if (!el) return;
    const drift = el.getBoundingClientRect().top - scroller.getBoundingClientRect().top - a.offset;
    if (Math.abs(drift) >= 0.5) scroller.scrollTop += drift;
  }

  // Track the page under the middle of the viewport.
  $effect(() => {
    if (!scroller || pages.length === 0) return;
    const observer = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (!e.isIntersecting) continue;
          const i = Number((e.target as HTMLElement).dataset.index);
          if (i !== current) {
            current = i;
            onpage(i);
          }
        }
      },
      { root: scroller, rootMargin: '-50% 0px -50% 0px' },
    );
    for (const el of scroller.querySelectorAll('.slot, .slot-end')) observer.observe(el);
    return () => observer.disconnect();
  });

  function keydown(e: KeyboardEvent) {
    if (!scroller || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey) return;
    const step = scroller.clientHeight * 0.85;
    if (e.key === ' ' || e.key === 'PageDown') {
      scroller.scrollBy({ top: e.shiftKey ? -step : step, behavior: 'smooth' });
      e.preventDefault();
    } else if (e.key === 'PageUp') {
      scroller.scrollBy({ top: -step, behavior: 'smooth' });
      e.preventDefault();
    } else if (e.key === 'Home') {
      scroller.scrollTo({ top: 0 });
    } else if (e.key === 'End') {
      scroller.scrollTo({ top: scroller.scrollHeight });
    }
  }
</script>

<svelte:window onkeydown={keydown} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="scroller" bind:this={scroller} onclick={ontap} tabindex="-1">
  <div class="strip" style:max-width={maxWidth ? `${maxWidth}px` : 'none'} style:gap="{gap}px">
    {#each pages as url, i (i)}
      <div
        class="slot"
        data-index={i}
        style:aspect-ratio={ratios[i] ? `1 / ${ratios[i]}` : null}
        class:unknown={!ratios[i]}
      >
        {#if i >= current - BEHIND && i <= current + AHEAD}
          <PageImage {source} {url} index={i} class="page-img" onsize={(w, h) => measured(i, w, h)} />
        {/if}
      </div>
    {/each}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <!-- Counts as the last page, so the indicator reaches the end. -->
    <div class="end slot-end" data-index={pages.length - 1} onclick={(e) => e.stopPropagation()}>{@render end()}</div>
  </div>
</div>

<style>
  .scroller {
    position: absolute;
    inset: 0;
    overflow-y: auto;
    outline: none;
    /* `measured` keeps the position itself; don't let Chromium do it twice. */
    overflow-anchor: none;
  }
  .strip {
    margin: 0 auto;
    display: flex;
    flex-direction: column;
  }
  .slot {
    width: 100%;
    position: relative;
  }
  /* A fixed placeholder height: a loading image mustn't resize its slot
     before `measured` runs, or the scroll position can't be kept. */
  .slot.unknown {
    height: 90vh;
    overflow: hidden;
  }
  .slot :global(img.page-img) {
    width: 100%;
    height: auto;
  }
  .end {
    padding: 48px 16px 30vh;
  }
</style>
