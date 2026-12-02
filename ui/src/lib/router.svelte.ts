// A small hash router: `#/a/b?x=1` → path ['a', 'b'], query x=1.
// Segments are URI-encoded, so ids containing '/' survive.
//
// Each history entry also carries a little state of ours (in
// `history.state`): its position in this session's history, the page before
// it, and the tab it belongs to. Back/forward (including a mouse's back
// button) restore it, so the right tab lights up and "back" links know
// whether going back really leads where they point.

interface EntryState {
  /** 0 for the first page of the session. */
  idx: number;
  /** The hash of the page this one was opened from. */
  prev: string | null;
  /** The sidebar tab this page belongs to. */
  tab?: string;
}

export const route = $state({
  path: [] as string[],
  query: new URLSearchParams(),
  /** This page's history entry. */
  entry: { idx: 0, prev: null } as EntryState,
});

let lastHash: string | null = null;
let lastIdx = -1;

function ours(state: unknown): EntryState | null {
  const s = (state as { screentone?: EntryState } | null)?.screentone;
  return s && typeof s.idx === 'number' ? s : null;
}

function saveEntry(entry: EntryState) {
  history.replaceState({ ...(history.state ?? {}), screentone: $state.snapshot(entry) }, '', location.href);
}

const leaving: ((hash: string) => void)[] = [];

/** Calls `f` with a page's hash as it's left, while it's still on screen
 *  (the next page renders after). */
export function onLeave(f: (hash: string) => void) {
  leaving.push(f);
}

function parse() {
  if (lastHash !== null && lastHash !== (location.hash || '#/')) for (const f of leaving) f(lastHash);
  const hash = location.hash.replace(/^#/, '') || '/';
  const [path, query = ''] = hash.split('?', 2);
  route.path = path
    .split('/')
    .filter(Boolean)
    .map((s) => {
      try {
        return decodeURIComponent(s);
      } catch {
        return s;
      }
    });
  route.query = new URLSearchParams(query);

  // A new entry (a link, or the first page) gets its state here; one met
  // again by back/forward already has it.
  let entry = ours(history.state);
  if (!entry) {
    entry = { idx: lastIdx + 1, prev: lastHash };
    saveEntry(entry);
  }
  lastIdx = entry.idx;
  lastHash = location.hash || '#/';
  route.entry = entry;
}

window.addEventListener('hashchange', parse);
parse();

/** Records the tab this page belongs to, for when back/forward return to it. */
export function setEntryTab(tab: string) {
  if (route.entry.tab === tab) return;
  route.entry = { ...route.entry, tab };
  saveEntry(route.entry);
}

/** Builds a hash link from path segments and optional query parameters. */
export function href(segments: string[], query?: Record<string, string | undefined>): string {
  let h = '#/' + segments.map(encodeURIComponent).join('/');
  if (query) {
    const q = new URLSearchParams();
    for (const [k, v] of Object.entries(query)) if (v !== undefined && v !== '') q.set(k, v);
    const s = q.toString();
    if (s) h += '?' + s;
  }
  return h;
}

/** Opens a page. `replace` swaps it in for the current history entry
 *  (moving between chapters, a search's new terms) instead of adding one. */
export function go(segments: string[], query?: Record<string, string | undefined>, replace = false) {
  const h = href(segments, query);
  if (!replace) {
    location.hash = h;
    return;
  }
  // Same place in history, same page before it; the tab is worked out again.
  history.replaceState({ screentone: { idx: route.entry.idx, prev: $state.snapshot(route.entry.prev) } }, '', h);
  parse();
}

/** Goes back to `segments` (a page this one was opened from): through
 *  history when that's where back leads, so back/forward stay in step;
 *  otherwise by replacing this page with it. */
export function backTo(segments: string[], query?: Record<string, string | undefined>) {
  if (route.entry.prev === href(segments, query)) history.back();
  else go(segments, query, true);
}

/** Back to the previous page, or to `fallback` on the session's first page. */
export function back(fallback: string[]) {
  if (route.entry.idx > 0) history.back();
  else go(fallback, undefined, true);
}
