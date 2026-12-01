// What pages showed (search results, home sections, …), kept for a while so
// going back to a page, or to a tab, shows it as it was instead of loading
// it again.

const MAX_ENTRIES = 40;
const MAX_AGE_MS = 15 * 60_000;

const store = new Map<string, { value: unknown; at: number }>();

export function remember(key: string, value: unknown) {
  store.delete(key);
  store.set(key, { value, at: Date.now() });
  while (store.size > MAX_ENTRIES) store.delete(store.keys().next().value!);
}

export function recall<T>(key: string): T | undefined {
  const e = store.get(key);
  if (!e) return undefined;
  if (Date.now() - e.at > MAX_AGE_MS) {
    store.delete(key);
    return undefined;
  }
  return e.value as T;
}

export function forget(key: string) {
  store.delete(key);
}
