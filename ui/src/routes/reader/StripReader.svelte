<script lang="ts">
  import { flushSync, tick, untrack, type Snippet } from 'svelte';
  import PageImage from '../../components/PageImage.svelte';
  import { MAX_ZOOM, OWN_TAPS, Taps, clamp, distance, fromTouch, isTap, midpoint, type Point } from '../../lib/touch';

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

  // ---- zoom (pinch, double tap) ---------------------------------------------
  // Zooming widens the strip; one finger then scrolls both ways as usual.

  let zoom = $state(1);
  let viewWidth = $state(0);
  let stripEl = $state<HTMLElement>();
  /** The strip's width unzoomed. */
  let base = $derived(maxWidth ? Math.min(maxWidth, viewWidth) : viewWidth);
  const taps = new Taps();

  /** A point on screen, relative to the scroller's box. */
  function inView(p: Point): Point {
    const r = scroller!.getBoundingClientRect();
    return { x: p.x - r.left, y: p.y - r.top };
  }

  /** Where `at` (in the view) falls on the strip, at the current zoom. */
  function onStrip(at: Point): Point {
    return {
      x: scroller!.scrollLeft + at.x - (stripEl?.offsetLeft ?? 0),
      y: scroller!.scrollTop + at.y - (stripEl?.offsetTop ?? 0),
    };
  }

  /** Zooms to `z`, keeping the strip point `c` (taken at zoom `from`) under `at`. */
  function zoomTo(z: number, c: Point, from: number, at: Point) {
    zoom = clamp(z, 1, MAX_ZOOM);
    flushSync();
    const k = zoom / from;
    scroller!.scrollLeft = (stripEl?.offsetLeft ?? 0) + c.x * k - at.x;
    scroller!.scrollTop = (stripEl?.offsetTop ?? 0) + c.y * k - at.y;
  }

  let pinch: { d0: number; z0: number; c: Point } | null = null;
  /** A one-finger touch, which may turn out to be a tap. */
  let press: { x: number; y: number; t: number } | null = null;
  /** When a pinch last moved, so the click that may follow isn't a tap. */
  let pinched = 0;

  function touchstart(e: TouchEvent) {
    if (e.touches.length === 1) {
      const t = e.touches[0];
      press = (e.target as Element).closest(OWN_TAPS) ? null : { x: t.clientX, y: t.clientY, t: performance.now() };
    }
    if (e.touches.length < 2 || !scroller) return;
    press = null;
    const [a, b] = [e.touches[0], e.touches[1]];
    pinch = { d0: distance(a, b) || 1, z0: zoom, c: onStrip(inView(midpoint(a, b))) };
    pinched = performance.now();
    taps.cancel();
    e.preventDefault();
  }

  function touchmove(e: TouchEvent) {
    if (!pinch || e.touches.length < 2) return;
    e.preventDefault();
    const [a, b] = [e.touches[0], e.touches[1]];
    zoomTo((pinch.z0 * distance(a, b)) / pinch.d0, pinch.c, pinch.z0, inView(midpoint(a, b)));
    pinched = performance.now();
  }

  function touchend(e: TouchEvent) {
    if (press && e.touches.length === 0 && isTap(press, e.changedTouches[0])) {
      const p = { x: press.x, y: press.y };
      taps.tap(p, ontap, () => {
        const at = inView(p);
        zoomTo(zoom > 1 ? 1 : 2, onStrip(at), zoom, at);
      });
    }
    press = null;
    if (!pinch || e.touches.length > 0) return;
    pinch = null;
    if (zoom < 1.05 && zoom !== 1) zoomTo(1, onStrip({ x: 0, y: 0 }), zoom, { x: 0, y: 0 });
  }

  $effect(() => {
    const el = scroller;
    if (!el) return;
    el.addEventListener('touchstart', touchstart, { passive: false });
    el.addEventListener('touchmove', touchmove, { passive: false });
    el.addEventListener('touchend', touchend);
    el.addEventListener('touchcancel', touchend);
    return () => {
      el.removeEventListener('touchstart', touchstart);
      el.removeEventListener('touchmove', touchmove);
      el.removeEventListener('touchend', touchend);
      el.removeEventListener('touchcancel', touchend);
    };
  });

  function click() {
    // Taps were handled in touchend.
    if (fromTouch() || performance.now() - pinched < 500) return;
    ontap();
  }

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
<div class="scroller" bind:this={scroller} bind:clientWidth={viewWidth} onclick={click} tabindex="-1">
  <div
    class="strip"
    bind:this={stripEl}
    style:max-width={zoom > 1 || !maxWidth ? 'none' : `${maxWidth}px`}
    style:width={zoom > 1 ? `${base * zoom}px` : null}
    style:gap="{gap * zoom}px"
  >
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
    overflow: auto;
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
