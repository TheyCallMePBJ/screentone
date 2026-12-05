// A small hash router: `#/a/b?x=1` → path ['a', 'b'], query x=1.
// Segments are URI-encoded, so ids containing '/' survive.
//
// Each history entry also carries a little state of ours (in
// `history.state`): its position in this session's history, the page before
// it, the tab it belongs to, and (for a title's pages) the page the title
// was opened from. Back/forward (including a mouse's back button) restore
// it, so the right tab lights up, and the pages' ← buttons can go up a level
// (see `up`) rather than back through history.

interface EntryState {
  /** 0 for the first page of the session. */
  idx: number;
  /** The hash of the page this one was opened from. */
  prev: string | null;
  /** The sidebar tab this page belongs to. */
  tab?: string;
  /** A title's pages (manga page, reader): the page outside the title it
   *  was opened from (a library, search, updates… page). */
  parent?: string | null;
}

/** A title's pages: its manga page and the reader. */
const isTitlePage = (hash: string | null) => !!hash && /^#\/(manga|read)\//.test(hash);

export const route = $state({
  path: [] as string[],
  query: new URLSearchParams(),
  /** This page's history entry. */
  entry: { idx: 0, prev: null } as EntryState,
});

let lastHash: string | null = null;
let lastIdx = -1;
let lastParent: string | null = null;
/** Set for the next new entry (see `nextEntry`). */
let pending: Partial<EntryState> | null = null;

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
  const here = location.hash || '#/';
  if (!entry) {
    entry = { idx: lastIdx + 1, prev: lastHash };
    // Within a title (manga page ↔ reader), keep the page it was opened from.
    if (isTitlePage(here)) entry.parent = isTitlePage(lastHash) ? lastParent : lastHash;
    if (pending) entry = { ...entry, ...pending };
    saveEntry(entry);
  }
  pending = null;
  lastIdx = entry.idx;
  lastHash = here;
  lastParent = entry.parent ?? null;
  route.entry = entry;
}

/** Fields for the entry the next navigation creates (a sidebar tab click
 *  says which tab, and which page the title it reopens came from). */
export function nextEntry(fields: Partial<EntryState>) {
  pending = fields;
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
  replaceWith(h);
}

/** Swaps `hash` in for the current page: same place in history, same page
 *  before it; within a title, the same page it was opened from. */
function replaceWith(hash: string) {
  const e = $state.snapshot(route.entry);
  const entry: EntryState = { idx: e.idx, prev: e.prev };
  if (isTitlePage(hash)) {
    entry.parent = e.parent ?? null;
    if (e.tab) entry.tab = e.tab;
  }
  history.replaceState({ screentone: entry }, '', hash);
  parse();
}

/** Goes to `hash`, a page above this one: through history when that's where
 *  back leads (so the mouse's back button doesn't return here), otherwise by
 *  replacing this page with it. */
function upToHash(hash: string) {
  if (route.entry.prev === hash) history.back();
  else replaceWith(hash);
}

/** Goes up to `segments` (the page above this one). */
export function backTo(segments: string[], query?: Record<string, string | undefined>) {
  upToHash(href(segments, query));
}

/** A title's ← button: up to the page the title was opened from, or to
 *  `fallback` if it wasn't opened from one (the first page of a session). */
export function upFromTitle(fallback: string[]) {
  upToHash(route.entry.parent ?? href(fallback));
}
