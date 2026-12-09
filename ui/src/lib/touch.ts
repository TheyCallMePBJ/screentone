/// <reference types="vite/client" />
// Touch input. Laptops can have a touchpad and a touchscreen at once, so
// "is this a touch device" has no single answer; instead `<html>` gets
// `data-input="touch"` or `"mouse"` for whichever was used last, and the
// styles follow it (bigger buttons, nothing hidden behind hover).

/** When the last touch ended (or started), for telling a tap's click from a mouse click. */
let lastTouch = -Infinity;

function setInput(kind: 'touch' | 'mouse') {
  const html = document.documentElement;
  if (html.dataset.input !== kind) html.dataset.input = kind;
  // Sizes follow this one, which stays (see app.css).
  if (kind === 'touch' && html.dataset.touchscreen === undefined) html.dataset.touchscreen = '';
}

/** Installs the input tracking and the app-wide touch rules. Called once at startup. */
export function initTouch() {
  if (matchMedia('(any-pointer: coarse)').matches) document.documentElement.dataset.touchscreen = '';
  const touched = () => {
    lastTouch = performance.now();
    setInput('touch');
  };
  window.addEventListener('touchstart', touched, { capture: true, passive: true });
  window.addEventListener('touchend', touched, { capture: true, passive: true });
  window.addEventListener(
    'pointerdown',
    (e) => {
      if (e.pointerType === 'touch' || e.pointerType === 'pen') setInput('touch');
      // Mouse events the browser makes up from a touch come just after it.
      else if (e.pointerType === 'mouse' && performance.now() - lastTouch > 800) setInput('mouse');
    },
    { capture: true, passive: true },
  );
  window.addEventListener(
    'mousemove',
    () => {
      if (performance.now() - lastTouch > 800) setInput('mouse');
    },
    { passive: true },
  );

  // Pinching zooms the reader's pages (which handle it themselves), never
  // the whole app.
  document.addEventListener(
    'touchmove',
    (e) => {
      if (e.touches.length > 1 && e.cancelable) e.preventDefault();
    },
    { passive: false },
  );

  // A long press would bring up the webview's menu (Reload, Copy Image, …).
  // Text fields keep theirs; development builds keep it for Inspect.
  if (import.meta.env.PROD) {
    document.addEventListener('contextmenu', (e) => {
      const t = e.target as HTMLElement | null;
      if (t?.closest('input, textarea, [contenteditable]')) return;
      if (window.getSelection()?.toString()) return;
      e.preventDefault();
    });
  }
}

/** Whether a click came from a tap (rather than a mouse). */
export function fromTouch(): boolean {
  return performance.now() - lastTouch < 600;
}

export type Point = { x: number; y: number };

export function distance(a: Touch, b: Touch): number {
  return Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY);
}

export function midpoint(a: Touch, b: Touch): Point {
  return { x: (a.clientX + b.clientX) / 2, y: (a.clientY + b.clientY) / 2 };
}

/** How long a tap waits to see whether a second one makes a double tap. */
const DOUBLE_TAP_MS = 260;

/** Tells single taps from double taps: a single tap's action runs once no
 *  second tap came. The readers find taps from touch events themselves (the
 *  clicks browsers make from taps come late or not at all) and ignore the
 *  clicks that follow, see `fromTouch`. */
export class Taps {
  private timer: ReturnType<typeof setTimeout> | null = null;
  private at: Point | null = null;

  tap(p: Point, single: () => void, double: (p: Point) => void) {
    if (this.timer && this.at && Math.hypot(p.x - this.at.x, p.y - this.at.y) < 40) {
      this.cancel();
      double(p);
      return;
    }
    this.cancel();
    this.at = p;
    this.timer = setTimeout(() => {
      this.timer = null;
      single();
    }, DOUBLE_TAP_MS);
  }

  cancel() {
    if (this.timer) clearTimeout(this.timer);
    this.timer = null;
    this.at = null;
  }
}

/** Whether a touch that ended is a tap: short, and barely moved. */
export function isTap(start: { x: number; y: number; t: number }, end: Touch | undefined): boolean {
  if (!end) return false;
  return performance.now() - start.t < 500 && Math.hypot(end.clientX - start.x, end.clientY - start.y) < 10;
}

/** Taps on these are theirs (buttons, links, the end-of-chapter screen). */
export const OWN_TAPS = 'a, button, input, select, label, .end';

export const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** Most a page can be zoomed. */
export const MAX_ZOOM = 4;
