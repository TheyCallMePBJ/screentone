<script lang="ts">
  import type { Snippet } from 'svelte';
  import { imageUrl } from '../../lib/api';
  import type { Direction, Fit, Spread } from '../../lib/settings.svelte';
  import PageImage from '../../components/PageImage.svelte';
  import { MAX_ZOOM, OWN_TAPS, Taps, clamp, distance, fromTouch, isTap, midpoint, type Point } from '../../lib/touch';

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

  // ---- zoom (pinch, double tap) and swipes --------------------------------

  let spreadEl = $state<HTMLElement>();
  let zoom = $state(1);
  /** Where the zoomed spread's top-left corner is, relative to its place. */
  let ox = $state(0);
  let oy = $state(0);
  /** How far a swipe has dragged the page, for it to follow the finger. */
  let drag = $state(0);
  /** Animate zoom changes (double tap), not the ones following fingers. */
  let smooth = $state(false);
  const taps = new Taps();

  function resetZoom() {
    zoom = 1;
    ox = oy = 0;
  }

  /** A point on screen, in the unzoomed spread's coordinates. */
  function local(p: Point): Point {
    const r = stage!.getBoundingClientRect();
    return {
      x: p.x - r.left + stage!.scrollLeft - (spreadEl?.offsetLeft ?? 0),
      y: p.y - r.top + stage!.scrollTop - (spreadEl?.offsetTop ?? 0),
    };
  }

  /** Keeps the zoomed spread covering its own box (no panning off into the void). */
  function clampPan() {
    const w = spreadEl?.offsetWidth ?? 0;
    const h = spreadEl?.offsetHeight ?? 0;
    ox = clamp(ox, w - w * zoom, 0);
    oy = clamp(oy, h - h * zoom, 0);
  }

  /** Zooms to `z`, keeping the content point `c` (unzoomed coordinates) under `at`. */
  function zoomAround(z: number, c: Point, at: Point) {
    zoom = clamp(z, 1, MAX_ZOOM);
    ox = at.x - c.x * zoom;
    oy = at.y - c.y * zoom;
    clampPan();
    if (zoom === 1) ox = oy = 0;
  }

  function toggleZoom(screen: Point) {
    const p = local(screen);
    smooth = true;
    if (zoom > 1) resetZoom();
    else zoomAround(2.5, p, p);
    setTimeout(() => (smooth = false), 220);
  }

  type Gesture =
    | { kind: 'pending' | 'swipe' | 'scroll'; x0: number; y0: number; t0: number }
    | { kind: 'pan'; x0: number; y0: number; t0: number; ox0: number; oy0: number }
    | { kind: 'pinch'; d0: number; z0: number; c: Point };
  let gesture: Gesture | null = null;
  /** Set when a touch moved or pinched, so the click that may follow isn't a tap. */
  let gestured = 0;

  function touchstart(e: TouchEvent) {
    if (atEnd) return;
    smooth = false;
    if (e.touches.length >= 2) {
      const [a, b] = [e.touches[0], e.touches[1]];
      const m = local(midpoint(a, b));
      gesture = { kind: 'pinch', d0: distance(a, b) || 1, z0: zoom, c: { x: (m.x - ox) / zoom, y: (m.y - oy) / zoom } };
      drag = 0;
      gestured = performance.now();
      taps.cancel();
      e.preventDefault();
    } else if (e.touches.length === 1) {
      const t = e.touches[0];
      const start = { x0: t.clientX, y0: t.clientY, t0: performance.now() };
      gesture = zoom > 1 ? { kind: 'pan', ...start, ox0: ox, oy0: oy } : { kind: 'pending', ...start };
    }
  }

  function touchmove(e: TouchEvent) {
    if (!gesture) return;
    if (gesture.kind === 'pinch') {
      if (e.touches.length < 2) return;
      e.preventDefault();
      const [a, b] = [e.touches[0], e.touches[1]];
      zoomAround((gesture.z0 * distance(a, b)) / gesture.d0, gesture.c, local(midpoint(a, b)));
      return;
    }
    const t = e.touches[0];
    const dx = t.clientX - gesture.x0;
    const dy = t.clientY - gesture.y0;
    if (Math.hypot(dx, dy) > 10) gestured = performance.now();
    if (gesture.kind === 'pan') {
      e.preventDefault();
      ox = gesture.ox0 + dx;
      oy = gesture.oy0 + dy;
      clampPan();
    } else {
      if (gesture.kind === 'pending' && Math.hypot(dx, dy) > 10) {
        // Sideways turns the page; up and down scrolls (fit to width).
        gesture = { ...gesture, kind: Math.abs(dx) > Math.abs(dy) ? 'swipe' : 'scroll' };
      }
      if (gesture.kind === 'swipe') {
        e.preventDefault();
        drag = dx;
      }
    }
  }

  function touchend(e: TouchEvent) {
    if (!gesture) return;
    if (gesture.kind === 'pinch') {
      if (e.touches.length > 0) return;
      if (zoom < 1.05) {
        smooth = true;
        resetZoom();
      }
    } else if (
      (gesture.kind === 'pending' || gesture.kind === 'pan') &&
      e.touches.length === 0 &&
      !(e.target as Element).closest(OWN_TAPS) &&
      isTap({ x: gesture.x0, y: gesture.y0, t: gesture.t0 }, e.changedTouches[0])
    ) {
      tapAt(gesture.x0, gesture.y0);
    } else if (gesture.kind === 'swipe') {
      const dx = (e.changedTouches[0]?.clientX ?? gesture.x0) - gesture.x0;
      drag = 0;
      // A finger moving left pulls in what's to the right.
      if (Math.abs(dx) > 50) toward(dx < 0 ? 'right' : 'left');
    }
    gesture = null;
  }

  $effect(() => {
    const el = stage;
    if (!el) return;
    // Not passive: pinches, pans and swipes stop the webview scrolling.
    const opts = { passive: false };
    el.addEventListener('touchstart', touchstart, opts);
    el.addEventListener('touchmove', touchmove, opts);
    el.addEventListener('touchend', touchend);
    el.addEventListener('touchcancel', touchend);
    return () => {
      el.removeEventListener('touchstart', touchstart);
      el.removeEventListener('touchmove', touchmove);
      el.removeEventListener('touchend', touchend);
      el.removeEventListener('touchcancel', touchend);
    };
  });

  function next() {
    taps.cancel();
    resetZoom();
    if (atEnd) onnextchapter?.();
    else if (position < spreads.length - 1) anchor = spreads[position + 1][0];
    else atEnd = true;
    stage?.scrollTo({ top: 0 });
  }

  function prev() {
    taps.cancel();
    resetZoom();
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

  /** A tap: the sides turn the page; the middle shows or hides the toolbar,
   *  and a double tap there zooms. */
  function tapAt(x: number, y: number) {
    const rect = stage!.getBoundingClientRect();
    const at = (x - rect.left) / rect.width;
    if (at < 1 / 3) toward('left');
    else if (at > 2 / 3) toward('right');
    else taps.tap({ x, y }, ontap, toggleZoom);
  }

  function click(e: MouseEvent) {
    // Taps were handled in touchend; the click after a gesture isn't one.
    if (fromTouch() || performance.now() - gestured < 500) return;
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
    <div
      class="spread"
      class:double={shown.length === 2}
      class:smooth
      class:zoomed={zoom > 1}
      bind:this={spreadEl}
      style:transform={zoom > 1 ? `translate(${ox}px, ${oy}px) scale(${zoom})` : drag ? `translateX(${drag}px)` : null}
    >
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
    transform-origin: 0 0;
  }
  .spread.smooth {
    transition: transform 0.2s ease;
  }
  /* Zoomed, a finger pans the page (see touchmove), so the webview mustn't. */
  .stage:has(.zoomed) {
    overflow: hidden;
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
