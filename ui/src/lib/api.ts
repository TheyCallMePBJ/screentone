// Typed wrappers around the Rust commands (src-tauri/src/commands.rs).
// Field names follow the Rust models (snake_case), except the repo index,
// which keeps Paperback's camelCase.

import { Channel, convertFileSrc, invoke } from '@tauri-apps/api/core';

/** The source's opaque pagination state. Pass it back exactly as received. */
export type Cursor = unknown;

export interface Paged<T> {
  items: T[];
  next: Cursor | null;
}

export interface MangaTile {
  id: string;
  title: string;
  image: string;
  subtitle: string | null;
}

export interface Tag {
  id: string;
  label: string;
}

export interface TagSection {
  id: string;
  label: string;
  tags: Tag[];
}

export interface Manga {
  id: string;
  titles: string[];
  image: string;
  author: string | null;
  artist: string | null;
  description: string;
  status: string;
  adult: boolean;
  rating: number | null;
  banner: string | null;
  covers: string[];
  tags: TagSection[];
}

export interface Chapter {
  id: string;
  name: string;
  number: number;
  volume: number | null;
  group: string | null;
  language: string | null;
  published: string | null;
  sorting_index: number | null;
}

export interface HomeSection {
  id: string;
  title: string;
  layout: string;
  items: MangaTile[];
  has_more: boolean;
}

export interface SearchField {
  id: string;
  name: string;
  placeholder: string;
}

export interface SearchQuery {
  title?: string | null;
  included_tags?: Tag[];
  excluded_tags?: Tag[];
  parameters?: Record<string, unknown>;
}

export interface SearchOptions {
  tags: TagSection[];
  fields: SearchField[];
  tag_exclusion: boolean;
}

export interface Badge {
  text: string;
  type: string;
}

export interface Capabilities {
  chapters: boolean;
  home_sections: boolean;
  search_tags: boolean;
  search_fields: boolean;
  tag_exclusion: boolean;
  cloudflare_bypass: boolean;
  source_menu: boolean;
  tracking: boolean;
  share_url: boolean;
}

export interface SourceMeta {
  id: string;
  name: string;
  version: string;
  author: string;
  description: string;
  website_base_url: string;
  content_rating: 'EVERYONE' | 'MATURE' | 'ADULT';
  badges: Badge[];
  capabilities: Capabilities;
}

export interface InstalledSource {
  id: string;
  name: string;
  version: string;
  author: string;
  description: string;
  repo: string;
  content_rating: string | null;
  website_base_url: string | null;
  tags: Badge[];
  intents: number | null;
  has_icon: boolean;
}

export interface RepoSource {
  id: string;
  name: string;
  author: string;
  desc: string;
  version: string;
  contentRating: string | null;
  tags: Badge[];
  intents: number | null;
}

export interface RepoIndex {
  buildTime: string | null;
  sources: RepoSource[];
}

/** Errors from commands: `{ kind, message, url? }`. */
export interface AppError {
  kind: 'cloudflare' | 'unsupported' | 'timeout' | 'extension' | 'other';
  message: string;
  url?: string;
}

export function isAppError(e: unknown): e is AppError {
  return typeof e === 'object' && e !== null && 'kind' in e && 'message' in e;
}

export function errorMessage(e: unknown): string {
  if (isAppError(e)) return e.message;
  if (e instanceof Error) return e.message;
  return String(e);
}

export const api = {
  repos: () => invoke<string[]>('repos'),
  repoIndex: (url: string, remember: boolean) => invoke<RepoIndex>('repo_index', { url, remember }),
  removeRepo: (url: string) => invoke<void>('remove_repo', { url }),
  installedSources: () => invoke<InstalledSource[]>('installed_sources'),
  installSource: (repo: string, id: string) => invoke<InstalledSource>('install_source', { repo, id }),
  removeSource: (id: string) => invoke<void>('remove_source', { id }),

  sourceInfo: (source: string) => invoke<SourceMeta>('source_info', { source }),
  homeSections: (source: string, onSection: (s: HomeSection) => void) => {
    const channel = new Channel<HomeSection>();
    channel.onmessage = onSection;
    return invoke<void>('home_sections', { source, onSection: channel });
  },
  viewMore: (source: string, section: string, cursor: Cursor | null) =>
    invoke<Paged<MangaTile>>('view_more', { source, section, cursor }),
  searchOptions: (source: string) => invoke<SearchOptions>('search_options', { source }),
  search: (source: string, query: SearchQuery, cursor: Cursor | null) =>
    invoke<Paged<MangaTile>>('search', { source, query, cursor }),
  mangaDetails: (source: string, manga: string) => invoke<Manga>('manga_details', { source, manga }),
  chapters: (source: string, manga: string) => invoke<Chapter[]>('chapters', { source, manga }),
  pages: (source: string, manga: string, chapter: string) =>
    invoke<string[]>('pages', { source, manga, chapter }),
  shareUrl: (source: string, manga: string) => invoke<string | null>('share_url', { source, manga }),

  solveCloudflare: (source: string) =>
    invoke<'passed' | 'closed'>('solve_cloudflare', { source, userAgent: navigator.userAgent }),
  imageCacheSize: () => invoke<number>('image_cache_size'),
  clearImageCache: () => invoke<void>('clear_image_cache'),
};

function base64url(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let binary = '';
  for (const b of bytes) binary += String.fromCharCode(b);
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

/**
 * URL for an image (page or cover) fetched through the source's request
 * interceptor and cached on disk. `attempt` busts the webview's cache after
 * a failure.
 */
export function imageUrl(source: string, url: string, attempt = 0): string {
  if (!url) return '';
  if (url.startsWith('data:')) return url;
  const src = convertFileSrc(`i/${source}/${base64url(url)}`, 'img');
  return attempt ? `${src}?attempt=${attempt}` : src;
}

export function iconUrl(source: string): string {
  return convertFileSrc(`icon/${source}`, 'img');
}

/** Why an image URL failed, from the protocol's plain-text error body. */
export async function imageFailure(src: string): Promise<{ cloudflare: boolean; message: string }> {
  try {
    const res = await fetch(src);
    if (res.ok) return { cloudflare: false, message: 'The image loaded on retry.' };
    const text = await res.text();
    return { cloudflare: text === 'cloudflare', message: text || `HTTP ${res.status}` };
  } catch (e) {
    return { cloudflare: false, message: errorMessage(e) };
  }
}
