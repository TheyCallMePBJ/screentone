import { api, type Chapter } from './api';

export function chapterLabel(c: Chapter): string {
  const name = c.name?.trim();
  const num = Number.isFinite(c.number) && c.number >= 0 ? `Chapter ${c.number}` : '';
  const vol = c.volume ? `Vol. ${c.volume} ` : '';
  if (name && num && !name.toLowerCase().includes(String(c.number))) return `${vol}${num}: ${name}`;
  return vol + (name || num || 'Chapter');
}

// The manga page and the reader share chapter lists (in reading order), so
// opening a chapter doesn't refetch them.
const cache = new Map<string, Promise<Chapter[]>>();

export function chaptersFor(source: string, manga: string, refresh = false): Promise<Chapter[]> {
  const key = `${source}\u0000${manga}`;
  let entry = cache.get(key);
  if (!entry || refresh) {
    entry = api.chapters(source, manga, refresh);
    entry.catch(() => cache.delete(key));
    cache.set(key, entry);
  }
  return entry;
}

/** "Chapter 12 · p. 5/20", for resume buttons and cards. */
export function resumeLabel(chapter: Chapter, page: number, pages: number): string {
  const where = page > 0 && pages > 0 ? ` · p. ${page + 1}/${pages}` : '';
  return chapterLabel(chapter) + where;
}

/** "3 hours ago", "yesterday", or a date. */
export function relativeTime(ms: number, now = Date.now()): string {
  const s = Math.round((now - ms) / 1000);
  if (s < 60) return 'just now';
  const m = Math.round(s / 60);
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} hour${h === 1 ? '' : 's'} ago`;
  const d = Math.round(h / 24);
  if (d === 1) return 'yesterday';
  if (d < 7) return `${d} days ago`;
  return new Date(ms).toLocaleDateString(undefined, { dateStyle: 'medium' });
}
