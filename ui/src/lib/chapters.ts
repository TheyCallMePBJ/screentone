import { api, type Chapter } from './api';

/**
 * Chapters in reading order (first to latest).
 *
 * Paperback sorts by `sorting_index` (higher first) when sources set it;
 * otherwise by volume and number. Ties keep the source's order reversed,
 * since sources list newest first.
 */
export function readingOrder(chapters: Chapter[]): Chapter[] {
  const indexed = chapters.map((c, i) => ({ c, i }));
  const allIndexed = chapters.length > 0 && chapters.every((c) => c.sorting_index != null);
  indexed.sort((a, b) => {
    if (allIndexed) {
      const d = a.c.sorting_index! - b.c.sorting_index!;
      if (d !== 0) return d;
    } else {
      const va = a.c.volume ?? 0;
      const vb = b.c.volume ?? 0;
      const na = Number.isFinite(a.c.number) ? a.c.number : -1;
      const nb = Number.isFinite(b.c.number) ? b.c.number : -1;
      // Volumes only order chapters when both have one (many sources omit them).
      if (va && vb && va !== vb) return va - vb;
      if (na !== nb) return na - nb;
    }
    return b.i - a.i;
  });
  return indexed.map((x) => x.c);
}

export function chapterLabel(c: Chapter): string {
  const name = c.name?.trim();
  const num = Number.isFinite(c.number) && c.number >= 0 ? `Chapter ${c.number}` : '';
  const vol = c.volume ? `Vol. ${c.volume} ` : '';
  if (name && num && !name.toLowerCase().includes(String(c.number))) return `${vol}${num}: ${name}`;
  return vol + (name || num || 'Chapter');
}

// The manga page and the reader share chapter lists, so opening a chapter
// doesn't refetch them.
const cache = new Map<string, Promise<Chapter[]>>();

export function chaptersFor(source: string, manga: string, refresh = false): Promise<Chapter[]> {
  const key = `${source}\u0000${manga}`;
  let entry = cache.get(key);
  if (!entry || refresh) {
    entry = api.chapters(source, manga).then(readingOrder);
    entry.catch(() => cache.delete(key));
    cache.set(key, entry);
  }
  return entry;
}
