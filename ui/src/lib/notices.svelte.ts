// Failures that happen out of sight (a save in the background, a script
// error) show as a short message in the corner and go in the log, rather
// than only in the developer console.

import { api, errorMessage } from './api';

export interface Notice {
  id: number;
  /** What didn't work, in a few words ("Couldn't save your reading progress"). */
  title: string;
  detail: string;
  /** How many times it happened while shown. */
  count: number;
}

export const notices = $state<Notice[]>([]);
let nextId = 1;
const timers = new Map<number, ReturnType<typeof setTimeout>>();

/** How long a message stays up. */
const SHOW_MS = 8000;

export function dismiss(id: number) {
  clearTimeout(timers.get(id));
  timers.delete(id);
  const i = notices.findIndex((n) => n.id === id);
  if (i !== -1) notices.splice(i, 1);
}

function schedule(id: number) {
  clearTimeout(timers.get(id));
  timers.set(
    id,
    setTimeout(() => dismiss(id), SHOW_MS),
  );
}

/** Keeps a message up while the pointer is on it. */
export function hold(id: number, held: boolean) {
  if (held) {
    clearTimeout(timers.get(id));
    timers.delete(id);
  } else schedule(id);
}

/** Writes a failure in the log (no message on screen). */
export function logError(what: string, e: unknown) {
  const detail = errorMessage(e);
  console.warn(what, e);
  api.logUiError(`${what}: ${detail}`).catch(() => {});
}

/** Shows that `title` failed (with the error's message) and logs it. The
 *  same failure again while it's shown counts up instead of stacking. */
export function reportError(title: string, e: unknown) {
  const detail = errorMessage(e);
  logError(title, e);
  const same = notices.find((n) => n.title === title);
  if (same) {
    same.count += 1;
    same.detail = detail;
    schedule(same.id);
    return;
  }
  const id = nextId++;
  notices.push({ id, title, detail, count: 1 });
  if (notices.length > 4) dismiss(notices[0].id);
  schedule(id);
}

/** Errors nothing caught go in the log; promise failures nothing handled are
 *  shown too (something the app did didn't go through). */
export function initErrorReporting() {
  window.addEventListener('unhandledrejection', (e) => {
    // Handled here (shown and logged), not left to the console.
    e.preventDefault();
    reportError("Something didn't go through", e.reason);
  });
  window.addEventListener('error', (e) => {
    // ResizeObserver's loop notice is harmless and Chromium/WebKit-specific.
    if (String(e.message).includes('ResizeObserver')) return;
    logError('Script error', e.error ?? e.message);
  });
}
