// Typed wrappers around the Rust commands (src-tauri/src/commands.rs).
// Field names follow the Rust models (snake_case), except the repo index,
// which keeps Paperback's camelCase.

import { Channel, convertFileSrc, invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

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
  language?: string | null;
  /** The Paperback API the source is built for. */
  api?: PaperbackApi;
}

export type PaperbackApi = '0.8' | '0.9';

export interface RepoSource {
  id: string;
  name: string;
  author: string;
  desc: string;
  version: string;
  contentRating: string | null;
  tags: Badge[];
  intents: number | null;
  api: PaperbackApi;
}

export interface RepoIndex {
  api: PaperbackApi;
  buildTime: string | null;
  sources: RepoSource[];
}

export interface ChapterProgress {
  chapter_id: string;
  /** Last page shown, 0-based. */
  page: number;
  /** Page count when last read; 0 if unknown. */
  pages: number;
  read: boolean;
  /** Already read, and being read again (not finished yet). */
  rereading?: boolean;
  updated_at: number;
}

export interface Resume {
  chapter: Chapter;
  page: number;
  pages: number;
  /** False when nothing of the title has been read yet. */
  started: boolean;
}

export interface Category {
  id: number;
  name: string;
}

export interface AppUpdate {
  version: string;
  notes: string | null;
  /** False for a copy not installed from a release package (download it
   *  instead), or one a package manager updates. */
  can_install: boolean;
  /** Where the copy's package comes from (e.g. "the AUR"), when a package
   *  manager updates it. */
  managed_by: string | null;
  /** The release's page. */
  page: string;
}

export interface AppInfo {
  version: string;
  repository: string;
  license: string;
  data_dir: string;
  cache_dir: string;
  log_file: string;
}

export interface LibraryEntry {
  source_id: string;
  manga_id: string;
  title: string;
  cover: string;
  in_library: boolean;
  added_at: number | null;
  last_read_at: number | null;
  last_checked_at: number | null;
  check_error: string | null;
  last_update_at: number | null;
  /** `last_update_at` of the series' main title alone. */
  main_update_at: number | null;
  chapters: number;
  unread: number;
  new: number;
  resume: Resume | null;
  /** The sources the series is read from, the main title first. */
  sources: SourceRef[];
  /** Which of `sources` the counts and `resume` are for (read from last). */
  reading: SourceRef;
  /** The categories the series is in (ids, in category order). */
  categories: number[];
}

export interface SourceRef {
  source_id: string;
  manga_id: string;
}

export interface MangaState {
  entry: LibraryEntry | null;
  progress: ChapterProgress[];
  /** The details kept from the source last time, shown until fresh ones arrive. */
  details?: Manga | null;
}

export interface UpdateEntry {
  source_id: string;
  manga_id: string;
  title: string;
  cover: string;
  chapter: Chapter;
  found_at: number;
  read: boolean;
}

export interface UpdateProgress {
  done: number;
  total: number;
  new_chapters: number;
}

export interface CheckSummary {
  checked: number;
  new_chapters: number;
  failures: { source_id: string; manga_id: string; title: string; error: string }[];
  skipped: boolean;
}

export interface UpdateStatus {
  running: boolean;
  last_check: number | null;
}

export interface SelectOption {
  value: string;
  label: string;
}

export interface OAuthRequest {
  authorize_endpoint: string;
  client_id: string;
  redirect_uri: string | null;
  scopes: string[];
  response_type: {
    type: string;
    token_endpoint: string | null;
    pkce_code_length: number | null;
    pkce_code_method: string | null;
    form_encode_grant: boolean;
  };
}

/** A row of an extension's form. */
export type FormRow =
  /** `selectable` labels do something when tapped (0.9 pick lists). */
  | { kind: 'label'; id: string; label: string; value: string | null; subtitle?: string | null; selectable?: boolean }
  | { kind: 'multiline_label' | 'link'; id: string; label: string; value: string | null }
  | { kind: 'header'; id: string; title: string; subtitle: string | null; image_url: string | null }
  | { kind: 'button' | 'unknown'; id: string; label: string }
  | { kind: 'navigation_button'; id: string; label: string; value?: string | null; subtitle?: string | null }
  | { kind: 'select'; id: string; label: string; options: SelectOption[]; multi: boolean; value: string[] }
  | { kind: 'stepper'; id: string; label: string; subtitle?: string | null; value: number; min: number | null; max: number | null; step: number | null }
  | { kind: 'switch'; id: string; label: string; subtitle?: string | null; value: boolean }
  | { kind: 'input'; id: string; label: string; secure: boolean; value: string }
  | { kind: 'oauth'; id: string; label: string; subtitle?: string | null; oauth: OAuthRequest };

export interface FormSection {
  id: string;
  header: string | null;
  footer: string | null;
  rows: FormRow[];
}

/** One rendering of an extension's form; act on it by `handle`. */
export interface Form {
  handle: number;
  submittable: boolean;
  sections: FormSection[];
}

export type FormAction =
  | { type: 'render'; reload?: boolean }
  | { type: 'set'; row: string; value: unknown }
  | { type: 'tap'; row: string }
  | { type: 'open'; row: string }
  | { type: 'submit' }
  | { type: 'close' };

export interface TrackerLink {
  tracker_id: string;
  tracker_manga_id: string;
  title: string;
  linked_at: number;
  pending: number;
  last_error: string | null;
}

export interface TrackedProgress {
  last_read_chapter: number;
  last_read_volume: number | null;
  list: string | null;
  last_read_at: string | null;
  rating: number | null;
}

export interface SyncSummary {
  synced: number;
  waiting: number;
  errors: string[];
  skipped: boolean;
}

export type DownloadState = 'queued' | 'failed' | 'done';

/** A downloaded chapter, or one waiting (or failed) to be. */
export interface Download {
  source_id: string;
  manga_id: string;
  chapter_id: string;
  /** Its folder, relative to the downloads folder. */
  dir: string;
  state: DownloadState;
  /** Page count, once known. */
  pages: number;
  /** Pages on disk so far. */
  saved: number;
  bytes: number;
  error: string | null;
  /** It failed on a Cloudflare check. */
  cloudflare: boolean;
  queued_at: number;
  done_at: number | null;
}

export interface QueuedDownload extends Download {
  title: string;
  chapter: Chapter;
}

export interface DownloadsInfo {
  dir: string;
  /** The folder is the default one, in the app's data folder. */
  default: boolean;
  paused: boolean;
  /** Bytes the downloads take up. */
  size: number;
  /** New chapters of library titles are downloaded as they're found. */
  auto_new: boolean;
  /** Chapters are deleted once read. */
  delete_read: boolean;
}

export interface DownloadProgress {
  source_id: string;
  manga_id: string;
  chapter_id: string;
  saved: number;
  pages: number;
}

/** How a Cloudflare check window ended: passed, closed by the user, or the
 *  site's page loaded without asking for a check. */
export type CloudflareOutcome = 'passed' | 'closed' | 'not_needed';

/** Paperback `SourceIntents` bits, from the repo index. */
export const INTENT_TRACKING = 2;
/** The source's site is behind Cloudflare. */
export const INTENT_CLOUDFLARE = 16;
export const INTENT_SETTINGS = 32;

/** Errors from commands: `{ kind, message, url? }`. */
export interface AppError {
  kind: 'cloudflare' | 'unsupported' | 'timeout' | 'extension' | 'cancelled' | 'other';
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
  /** In reading order. Saved titles answer from the stored list unless `refresh`. */
  chapters: (source: string, manga: string, refresh = false) =>
    invoke<Chapter[]>('chapters', { source, manga, refresh }),
  pages: (source: string, manga: string, chapter: string) =>
    invoke<string[]>('pages', { source, manga, chapter }),
  shareUrl: (source: string, manga: string) => invoke<string | null>('share_url', { source, manga }),

  solveCloudflare: (source: string) =>
    invoke<CloudflareOutcome>('solve_cloudflare', { source, userAgent: navigator.userAgent }),
  imageCacheSize: () => invoke<number>('image_cache_size'),
  clearImageCache: () => invoke<void>('clear_image_cache'),
  appInfo: () => invoke<AppInfo>('app_info'),
  openFolder: (which: 'data' | 'logs') => invoke<void>('open_folder', { which }),
  /** Opens a page of the project's site in the browser (nothing else). */
  openLink: (url: string) => invoke<void>('open_link', { url }),
  /** Puts a failure the UI noticed in the app's log file. */
  logUiError: (message: string) => invoke<void>('log_ui_error', { message }),
  checkAppUpdate: () => invoke<AppUpdate | null>('check_app_update'),
  categories: () => invoke<Category[]>('categories'),
  addCategory: (name: string) => invoke<Category>('add_category', { name }),
  renameCategory: (id: number, name: string) => invoke<void>('rename_category', { id, name }),
  removeCategory: (id: number) => invoke<void>('remove_category', { id }),
  orderCategories: (ids: number[]) => invoke<void>('order_categories', { ids }),
  /** Puts a series in exactly these categories; resolves to the ones it's in. */
  setMangaCategories: (source: string, manga: string, ids: number[]) =>
    invoke<number[]>('set_manga_categories', { source, manga, ids }),
  /** Installs the update and restarts; resolves only if it failed to. */
  installAppUpdate: () => invoke<void>('install_app_update'),

  library: () => invoke<LibraryEntry[]>('library'),
  history: (limit: number) => invoke<LibraryEntry[]>('history', { limit }),
  mangaState: (source: string, manga: string) => invoke<MangaState>('manga_state', { source, manga }),
  setInLibrary: (source: string, manga: string, inLibrary: boolean, title: string, cover: string) =>
    invoke<LibraryEntry | null>('set_in_library', { source, manga, inLibrary, title, cover }),
  /** `rereading`: the chapter was already read when it was opened. */
  saveProgress: (source: string, manga: string, chapter: string, page: number, pages: number, rereading = false) =>
    invoke<void>('save_progress', { source, manga, chapter, page, pages, rereading }),
  setRead: (source: string, manga: string, chapters: string[], read: boolean) =>
    invoke<void>('set_read', { source, manga, chapters, read }),
  updates: (limit: number) => invoke<UpdateEntry[]>('updates', { limit }),
  checkUpdates: () => invoke<CheckSummary>('check_updates'),
  updateStatus: () => invoke<UpdateStatus>('update_status'),
  /** What was changed for a title, and the defaults (both partial; see lib/settings). */
  mangaSettings: (source: string, manga: string) =>
    invoke<{ settings: unknown; defaults: unknown }>('manga_settings', { source, manga }),
  setMangaSettings: (source: string, manga: string, settings: object | null) =>
    invoke<void>('set_manga_settings', { source, manga, settings }),
  setDefaultMangaSettings: (settings: object) => invoke<void>('set_default_manga_settings', { settings }),
  defaultMangaSettings: () => invoke<unknown>('default_manga_settings'),
  /** Adds another source's copy of the series `source`/`manga` belongs to. */
  attachSource: (source: string, manga: string, otherSource: string, otherManga: string, title: string, cover: string) =>
    invoke<MangaState>('attach_source', { source, manga, otherSource, otherManga, title, cover }),
  detachSource: (source: string, manga: string) => invoke<MangaState>('detach_source', { source, manga }),
  setMainSource: (source: string, manga: string) => invoke<MangaState>('set_main_source', { source, manga }),

  sourceMenu: (source: string) => invoke<Form>('source_menu', { source }),
  progressForm: (tracker: string, trackerManga: string) =>
    invoke<Form>('progress_form', { tracker, trackerManga }),
  /** The form rendered again (or the opened form); null after submit/close. */
  formAction: (source: string, handle: number, action: FormAction) =>
    invoke<Form | null>('form_action', { source, handle, action }),
  oauthLogin: (source: string, handle: number, row: string) =>
    invoke<Form | null>('oauth_login', { source, handle, row }),
  trackerLinks: (source: string, manga: string) => invoke<TrackerLink[]>('tracker_links', { source, manga }),
  linkTracker: (
    source: string,
    manga: string,
    title: string,
    cover: string,
    tracker: string,
    trackerManga: string,
    trackerTitle: string,
  ) =>
    invoke<TrackerLink[]>('link_tracker', { source, manga, title, cover, tracker, trackerManga, trackerTitle }),
  unlinkTracker: (source: string, manga: string, tracker: string) =>
    invoke<TrackerLink[]>('unlink_tracker', { source, manga, tracker }),
  trackedProgress: (tracker: string, trackerManga: string) =>
    invoke<TrackedProgress | null>('tracked_progress', { tracker, trackerManga }),
  syncTrackers: () => invoke<SyncSummary>('sync_trackers'),

  /** Queues chapters for download; resolves to how many were queued. */
  downloadChapters: (source: string, manga: string, chapters: string[], title: string, cover: string) =>
    invoke<number>('download_chapters', { source, manga, chapters, title, cover }),
  titleDownloads: (source: string, manga: string) => invoke<Download[]>('title_downloads', { source, manga }),
  downloadQueue: () => invoke<QueuedDownload[]>('download_queue'),
  /** Deletes a title's downloads (these chapters, or all), cancelling queued ones. */
  removeDownloads: (source: string, manga: string, chapters: string[] | null) =>
    invoke<void>('remove_downloads', { source, manga, chapters }),
  retryDownloads: () => invoke<void>('retry_downloads'),
  pauseDownloads: (paused: boolean) => invoke<void>('pause_downloads', { paused }),
  downloadsInfo: () => invoke<DownloadsInfo>('downloads_info'),
  setDownloadOptions: (options: { autoNew?: boolean; deleteRead?: boolean }) =>
    invoke<void>('set_download_options', options),
  /** The reader left a chapter it read to the end (deletes its download
   *  when "delete after reading" is on). */
  finishedChapter: (source: string, manga: string, chapter: string) =>
    invoke<void>('finished_chapter', { source, manga, chapter }),
  /** Asks for a folder and moves the downloads there; null if none was picked. */
  chooseDownloadsDir: () => invoke<DownloadsInfo | null>('choose_downloads_dir'),
  resetDownloadsDir: () => invoke<DownloadsInfo>('reset_downloads_dir'),
  openDownloadsFolder: () => invoke<void>('open_downloads_folder'),
};

/** The download queue or a title's downloads changed. */
export function onDownloadsChanged(f: () => void): Promise<UnlistenFn> {
  return listen('downloads-changed', f);
}

export function onDownloadProgress(f: (p: DownloadProgress) => void): Promise<UnlistenFn> {
  return listen<DownloadProgress>('download-progress', (e) => f(e.payload));
}

export function onTrackersSynced(f: () => void): Promise<UnlistenFn> {
  return listen('trackers-synced', f);
}

/** Called when the library changes behind the page's back (update checks). */
export function onLibraryChanged(f: () => void): Promise<UnlistenFn> {
  return listen('library-changed', f);
}

/** Download progress of an app update: bytes so far, and the total if known. */
export function onAppUpdateProgress(f: (done: number, total: number | null) => void): Promise<UnlistenFn> {
  return listen<[number, number | null]>('app-update-progress', (e) => f(e.payload[0], e.payload[1]));
}

export function onUpdateProgress(f: (p: UpdateProgress) => void): Promise<UnlistenFn> {
  return listen<UpdateProgress>('update-progress', (e) => f(e.payload));
}

function base64url(text: string): string {
  const bytes = new TextEncoder().encode(text);
  let binary = '';
  for (const b of bytes) binary += String.fromCharCode(b);
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

/**
 * URL for an image (page or cover) fetched through the source's request
 * interceptor and cached on disk, or (`download:` pages) read from a
 * downloaded chapter. `attempt` busts the webview's cache after a failure.
 */
export function imageUrl(source: string, url: string, attempt = 0): string {
  if (!url) return '';
  if (url.startsWith('data:')) return url;
  const src = url.startsWith('download:')
    ? convertFileSrc(`d/${url.slice('download:'.length)}`, 'img')
    : convertFileSrc(`i/${source}/${base64url(url)}`, 'img');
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
