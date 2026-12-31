// Per-title settings (chapter order, reader mode, …), stored in the library.
// A title keeps only what was changed for it; everything else follows the
// defaults, which the reader's "Use for all titles" sets.
import { reportError } from './notices.svelte';
import { api } from './api';

export type ChapterOrder = 'newest' | 'oldest';
export type ReaderMode = 'strip' | 'paged';
export type Direction = 'ltr' | 'rtl';
export type Spread = 'single' | 'double';
export type Fit = 'height' | 'width' | 'original';

export interface Settings {
  chapterOrder: ChapterOrder;
  mode: ReaderMode;
  direction: Direction;
  spread: Spread;
  fit: Fit;
  /** Maximum strip width in pixels (0 = full window). */
  stripWidth: number;
  /** Gap between strip pages in pixels. */
  stripGap: number;
  /** New chapters are downloaded automatically (when that's on in Settings;
   *  src-tauri/src/library.rs reads this too). */
  downloadNew: boolean;
}

export const READER_KEYS = ['mode', 'direction', 'spread', 'fit', 'stripWidth', 'stripGap'] as const;

const builtin: Settings = {
  chapterOrder: 'newest',
  mode: 'strip',
  direction: 'rtl',
  spread: 'single',
  fit: 'height',
  stripWidth: 900,
  stripGap: 0,
  downloadNew: true,
};

/** Reader preferences from before settings were per title (localStorage). */
const LEGACY_KEY = 'screentone.reader';

const shared = $state<{ defaults: Partial<Settings>; defaultsReady: boolean }>({ defaults: {}, defaultsReady: false });
let defaultsLoaded = false;

function clean(v: unknown): Partial<Settings> {
  if (!v || typeof v !== 'object' || Array.isArray(v)) return {};
  const out: Record<string, unknown> = {};
  for (const [k, x] of Object.entries(v)) if (k in builtin && typeof x === typeof builtin[k as keyof Settings]) out[k] = x;
  return out as Partial<Settings>;
}

function legacyDefaults(): Partial<Settings> | null {
  try {
    const raw = localStorage.getItem(LEGACY_KEY);
    return raw ? clean(JSON.parse(raw)) : null;
  } catch {
    return null;
  }
}

export class TitleSettings {
  overrides = $state<Partial<Settings>>({});
  loaded = $state(false);
  /** Computed on read, not `$derived`: instances are cached across pages, and
   *  a derived would belong to (and go stale with) the page that made it. */
  get values(): Settings {
    return { ...builtin, ...shared.defaults, ...this.overrides };
  }
  /** The values, assignable (`bind:group={s.edit.mode}` saves for this title). */
  readonly edit: Settings;

  constructor(
    readonly source: string,
    readonly manga: string,
  ) {
    const edit = {} as Settings;
    for (const k of Object.keys(builtin) as (keyof Settings)[]) {
      Object.defineProperty(edit, k, {
        enumerable: true,
        get: () => this.values[k],
        set: (v) => this.set(k, v),
      });
    }
    this.edit = edit;
    this.load();
  }

  /** When this title's settings were last changed here (see `refresh`). */
  private changedAt = 0;

  /** Reads the stored settings again: a series read from several sources
   *  shares them, so another source's page may have changed them. */
  refresh() {
    if (this.loaded && Date.now() - this.changedAt > 2000) this.load();
  }

  private async load() {
    try {
      const r = await api.mangaSettings(this.source, this.manga);
      if (!defaultsLoaded) {
        defaultsLoaded = true;
        let defaults = clean(r.defaults);
        const legacy = r.defaults ? null : legacyDefaults();
        if (legacy) {
          // Carry the old app-wide reader preferences over as the defaults.
          defaults = legacy;
          api.setDefaultMangaSettings(legacy).then(
            () => {
              try {
                localStorage.removeItem(LEGACY_KEY);
              } catch {}
            },
            (e) => reportError("Couldn't save the reader settings", e),
          );
        }
        shared.defaults = defaults;
        shared.defaultsReady = true;
      }
      // Anything changed while loading wins.
      this.overrides = { ...clean(r.settings), ...this.overrides };
    } catch (e) {
      reportError("Couldn't load this title's settings", e);
    } finally {
      this.loaded = true;
    }
  }

  private save() {
    this.changedAt = Date.now();
    api
      .setMangaSettings(this.source, this.manga, $state.snapshot(this.overrides))
      .catch((e) => reportError("Couldn't save this title's settings", e));
  }

  set<K extends keyof Settings>(key: K, value: Settings[K]) {
    if (this.overrides[key] === value) return;
    this.overrides = { ...this.overrides, [key]: value };
    this.save();
  }

  /** True if this title's reader settings differ from the defaults. */
  get readerChanged(): boolean {
    const d = { ...builtin, ...shared.defaults };
    return READER_KEYS.some((k) => k in this.overrides && this.overrides[k] !== d[k]);
  }

  /** Back to the default reader settings. */
  resetReader() {
    const next = { ...this.overrides };
    for (const k of READER_KEYS) delete next[k];
    this.overrides = next;
    this.save();
  }

  /** Makes this title's reader settings the defaults for every title that
   *  hasn't changed its own. */
  useForAll() {
    const defaults = { ...shared.defaults };
    for (const k of READER_KEYS) (defaults as Record<string, unknown>)[k] = this.values[k];
    shared.defaults = defaults;
    api.setDefaultMangaSettings($state.snapshot(defaults)).catch((e) => reportError("Couldn't save the reader settings", e));
    this.resetReader();
  }
}

// One instance per title, so the manga page and the reader share it.
const cache = new Map<string, TitleSettings>();

export function titleSettings(source: string, manga: string): TitleSettings {
  const k = `${source}\u0000${manga}`;
  let s = cache.get(k);
  if (!s) {
    s = new TitleSettings(source, manga);
    cache.set(k, s);
  } else s.refresh();
  return s;
}

// ---- the defaults (the Settings page) ----

/** The settings titles start with. Loads them on first use. */
export function defaults(): { values: Settings; loaded: boolean } {
  if (!defaultsLoaded) {
    defaultsLoaded = true;
    api.defaultMangaSettings().then(
      (d) => {
        shared.defaults = { ...clean(d), ...shared.defaults };
        shared.defaultsReady = true;
      },
      (e) => {
        reportError("Couldn't load the reader settings", e);
        shared.defaultsReady = true;
      },
    );
  }
  return {
    get values() {
      return { ...builtin, ...shared.defaults };
    },
    get loaded() {
      return shared.defaultsReady;
    },
  };
}

/** Changes a default (titles that changed that setting keep theirs). */
export function setDefault<K extends keyof Settings>(key: K, value: Settings[K]) {
  shared.defaults = { ...shared.defaults, [key]: value };
  api.setDefaultMangaSettings($state.snapshot(shared.defaults)).catch((e) => reportError("Couldn't save the default settings", e));
}
