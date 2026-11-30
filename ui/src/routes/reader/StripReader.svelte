<script lang="ts">
  import type { Snippet } from 'svelte';
  import PageImage from '../../components/PageImage.svelte';

  let {
    source,
    pages,
    maxWidth,
    gap,
    onpage,
    ontap,
    end,
  }: {
    source: string;
    pages: string[];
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

  let current = $state(0);
  /** Height / width per page, once known. */
  let ratios = $state<(number | null)[]>([]);
  let scroller = $state<HTMLElement>();

  $effect(() => {
    ratios = pages.map(() => null);
    current = 0;
  });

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
          <PageImage {source} {url} index={i} class="page-img" onsize={(w, h) => (ratios[i] = h / w)} />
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
  .slot.unknown {
    min-height: 90vh;
  }
  .slot :global(img.page-img) {
    width: 100%;
    height: auto;
  }
  .end {
    padding: 48px 16px 30vh;
  }
</style>
