// A small hash router: `#/a/b?x=1` → path ['a', 'b'], query x=1.
// Segments are URI-encoded, so ids containing '/' survive.

export const route = $state({
  path: [] as string[],
  query: new URLSearchParams(),
});

function parse() {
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
}

window.addEventListener('hashchange', parse);
parse();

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

export function go(segments: string[], query?: Record<string, string | undefined>, replace = false) {
  const h = href(segments, query);
  if (replace) history.replaceState(null, '', h);
  else location.hash = h;
  if (replace) parse();
}
