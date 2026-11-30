// A stand-in for the Rust backend, injected before the app loads: it
// implements `window.__TAURI_INTERNALS__` (commands, channels, events) over
// one fake source ("Mock") and an in-memory library with the same rules as
// crates/core/src/library. Tests read `window.__calls` and drive it through
// `window.__fake`.
(() => {
  const delay = (ms) => new Promise((r) => setTimeout(r, ms));
  const now = () => Date.now();
  const tile = (id, title) => ({ id, title, image: `https://cdn.test/cover/${id}.png?w=300&h=450`, subtitle: 'Ch. 1' });
  const pageUrl = (chapter, i, w, h) => `https://cdn.test/${chapter}/${i}.png?w=${w}&h=${h}`;
  const opts = window.__FAKE_OPTIONS ?? {};
  window.__calls = [];

  // ---- the source -------------------------------------------------------------
  const chapterCount = opts.chapters ?? 5;
  const sourceChapters = () =>
    Array.from({ length: fake.chapterCount }, (_, i) => i + 1).map((n) => ({
      id: `c${n}`, name: `Chapter ${n}`, number: n, volume: null, group: 'Team', language: '🇬🇧',
      published: `2026-11-0${(n % 9) + 1}T00:00:00.000Z`, sorting_index: null,
    }));
  const details = (id) => ({
    id, titles: [`Manga ${id}`, 'Alt'], image: `https://cdn.test/cover/${id}.png?w=300&h=450`, author: 'A', artist: 'B',
    description: '<p>Hello &amp; welcome</p>', status: 'Ongoing', adult: false, rating: 4.2, banner: null, covers: [],
    tags: [{ id: 'g', label: 'Genres', tags: [{ id: 'action', label: 'Action' }] }],
  });

  // ---- the library (mirrors crates/core/src/library) ---------------------------
  const key = (s, m) => `${s}\u0000${m}`;
  const manga = new Map(); // key -> { source_id, manga_id, title, cover, in_library, added_at, last_read_at, ... }
  const stored = new Map(); // key -> [{ chapter, first_seen, is_new }] in reading order
  const progress = new Map(); // key -> Map(chapterId -> { chapter_id, page, pages, read, updated_at })
  let lastCheck = null;

  const remember = (s, m, title = '', cover = '') => {
    const k = key(s, m);
    const existing = manga.get(k);
    if (existing) {
      if (title) existing.title = title;
      if (cover) existing.cover = cover;
      return false;
    }
    manga.set(k, { source_id: s, manga_id: m, title, cover, in_library: false, added_at: null, last_read_at: null, last_checked_at: null, check_error: null });
    return true;
  };
  const sync = (s, m, chapters) => {
    const k = key(s, m);
    const old = stored.get(k) ?? [];
    const known = new Set(old.map((x) => x.chapter.id));
    const first = old.length === 0;
    const added = [];
    if (chapters.length === 0) return added;
    stored.set(k, chapters.map((c) => {
      const prev = old.find((x) => x.chapter.id === c.id);
      if (prev) return { ...prev, chapter: c };
      const isNew = !first && !known.has(c.id);
      if (isNew) added.push(c);
      return { chapter: c, first_seen: now(), is_new: isNew };
    }));
    return added;
  };
  const prog = (s, m) => {
    const k = key(s, m);
    if (!progress.has(k)) progress.set(k, new Map());
    return progress.get(k);
  };
  const resume = (s, m) => {
    const list = stored.get(key(s, m)) ?? [];
    const pos = (id) => list.findIndex((x) => x.chapter.id === id);
    const p = [...prog(s, m).values()].sort((a, b) => b.updated_at - a.updated_at || pos(b.chapter_id) - pos(a.chapter_id))[0];
    if (!p) return list[0] ? { chapter: list[0].chapter, page: 0, pages: 0, started: false } : null;
    const i = list.findIndex((x) => x.chapter.id === p.chapter_id);
    if (i === -1) return null;
    if (!p.read) return { chapter: list[i].chapter, page: p.page, pages: p.pages, started: true };
    const next = list.slice(i + 1).find((x) => !prog(s, m).get(x.chapter.id)?.read);
    return next ? { chapter: next.chapter, page: 0, pages: 0, started: true } : null;
  };
  const entry = (s, m) => {
    const e = manga.get(key(s, m));
    if (!e) return null;
    const list = stored.get(key(s, m)) ?? [];
    const pr = prog(s, m);
    const unreadList = list.filter((x) => !pr.get(x.chapter.id)?.read);
    const news = list.filter((x) => x.is_new);
    return {
      ...e,
      chapters: list.length,
      unread: unreadList.length,
      new: unreadList.filter((x) => x.is_new).length,
      last_update_at: news.length ? Math.max(...news.map((x) => x.first_seen)) : null,
      resume: resume(s, m),
    };
  };
  const library = () => [...manga.values()].filter((e) => e.in_library).map((e) => entry(e.source_id, e.manga_id));

  // ---- events ---------------------------------------------------------------------
  const listeners = []; // { event, id }
  const emit = (event, payload) => {
    for (const l of listeners) if (l.event === event) internals.callbacks.get(l.id)?.({ event, id: 0, payload });
  };

  // ---- commands ---------------------------------------------------------------------
  const handlers = {
    installed_sources: () => [{ id: 'Mock', name: 'Mock Source', version: '1.0.0', author: 'tests', description: '', repo: 'https://r.test', content_rating: 'EVERYONE', website_base_url: null, tags: [], intents: 5, has_icon: false }],
    source_info: () => ({
      id: 'Mock', name: 'Mock Source', version: '1.0.0', author: 'tests', description: '', icon: '', website_base_url: 'https://mock.test',
      author_website: null, language: null, content_rating: 'EVERYONE', badges: [], intents: 5,
      capabilities: { chapters: true, home_sections: true, search_tags: true, search_fields: true, tag_exclusion: true, cloudflare_bypass: false, source_menu: false, tracking: false, share_url: false },
    }),
    home_sections: async ({ onSection }) => {
      const id = Number(String(onSection).replace('__CHANNEL__:', ''));
      const send = (index, message) => internals.callbacks.get(id)?.({ index, message });
      send(0, { id: 'popular', title: 'Popular', layout: 'featured', items: [], has_more: true });
      await delay(150);
      send(1, { id: 'latest', title: 'Latest', layout: 'singleRowNormal', items: Array.from({ length: 8 }, (_, i) => tile(`l${i}`, `Latest ${i}`)), has_more: true });
      await delay(150);
      send(2, { id: 'popular', title: 'Popular', layout: 'featured', items: Array.from({ length: 6 }, (_, i) => tile(`p${i}`, `Popular ${i}`)), has_more: true });
      return null;
    },
    view_more: async ({ cursor }) => {
      const n = cursor?.page ?? 1;
      await delay(80);
      return { items: Array.from({ length: 12 }, (_, i) => tile(`v${n}-${i}`, `More ${n}.${i}`)), next: n < 3 ? { page: n + 1 } : null };
    },
    search_options: () => ({
      tags: [{ id: 'genres', label: 'Genres', tags: [{ id: 'action', label: 'Action' }, { id: 'drama', label: 'Drama' }] }],
      fields: [{ id: 'author', name: 'Author', placeholder: 'Any author' }],
      tag_exclusion: true,
    }),
    search: async ({ query, cursor }) => {
      const n = cursor?.page ?? 1;
      return { items: Array.from({ length: 6 }, (_, i) => tile(`s${n}-${i}`, `${query.title ?? 'tagged'} ${n}.${i}`)), next: n < 2 ? { page: n + 1 } : null };
    },
    manga_details: ({ manga: m }) => details(m),
    chapters: ({ source, manga: m, refresh }) => {
      const k = key(source, m);
      if (!refresh && stored.get(k)?.length) return stored.get(k).map((x) => x.chapter);
      const list = sourceChapters();
      if (manga.has(k)) sync(source, m, list);
      return list;
    },
    pages: ({ chapter }) => {
      if (chapter === 'c3') {
        // Paged test: page 4 (index 3) is a two-page spread.
        return Array.from({ length: 8 }, (_, i) => (i === 3 ? pageUrl(chapter, i, 1600, 1200) : pageUrl(chapter, i, 800, 1200)));
      }
      return Array.from({ length: 30 }, (_, i) => pageUrl(chapter, i, 800, 2400));
    },

    library: () => library(),
    history: ({ limit }) =>
      [...manga.values()].filter((e) => e.last_read_at).sort((a, b) => b.last_read_at - a.last_read_at).slice(0, limit).map((e) => entry(e.source_id, e.manga_id)),
    manga_state: ({ source, manga: m }) => ({ entry: entry(source, m), progress: [...prog(source, m).values()] }),
    set_in_library: ({ source, manga: m, inLibrary, title, cover }) => {
      remember(source, m, title, cover);
      const e = manga.get(key(source, m));
      e.in_library = inLibrary;
      e.added_at = inLibrary ? (e.added_at ?? now()) : null;
      if (inLibrary && !stored.get(key(source, m))?.length) sync(source, m, sourceChapters());
      return entry(source, m);
    },
    save_progress: ({ source, manga: m, chapter, page, pages }) => {
      remember(source, m);
      const pr = prog(source, m);
      const old = pr.get(chapter);
      pr.set(chapter, { chapter_id: chapter, page, pages, read: !!old?.read || (pages > 0 && page + 1 >= pages), updated_at: now() });
      manga.get(key(source, m)).last_read_at = now();
      return null;
    },
    set_read: ({ source, manga: m, chapters, read }) => {
      remember(source, m);
      const pr = prog(source, m);
      for (const id of chapters) {
        const old = pr.get(id);
        pr.set(id, { chapter_id: id, page: read ? (old?.page ?? 0) : 0, pages: old?.pages ?? 0, read, updated_at: old?.updated_at ?? 0 });
      }
      return null;
    },
    updates: ({ limit }) => {
      const out = [];
      for (const [k, list] of stored) {
        const e = manga.get(k);
        if (!e?.in_library) continue;
        for (const x of list) {
          if (!x.is_new) continue;
          out.push({ source_id: e.source_id, manga_id: e.manga_id, title: e.title, cover: e.cover, chapter: x.chapter, found_at: x.first_seen, read: !!prog(e.source_id, e.manga_id).get(x.chapter.id)?.read });
        }
      }
      return out.sort((a, b) => b.found_at - a.found_at).slice(0, limit);
    },
    update_status: () => ({ running: false, last_check: lastCheck }),
    check_updates: async () => {
      const titles = library();
      const failures = [];
      let added = 0;
      emit('update-progress', { done: 0, total: titles.length, new_chapters: 0 });
      for (const [i, e] of titles.entries()) {
        await delay(60);
        if (fake.failing.has(e.manga_id)) {
          failures.push({ source_id: e.source_id, manga_id: e.manga_id, title: e.title, error: 'Cloudflare challenge on https://mock.test' });
        } else {
          added += sync(e.source_id, e.manga_id, sourceChapters()).length;
        }
        emit('update-progress', { done: i + 1, total: titles.length, new_chapters: added });
      }
      lastCheck = now();
      emit('library-changed', null);
      return { checked: titles.length - failures.length, new_chapters: added, failures, skipped: false };
    },

    'plugin:event|listen': ({ event, handler }) => {
      listeners.push({ event, id: handler });
      return handler;
    },
    'plugin:event|unlisten': ({ eventId }) => {
      const i = listeners.findIndex((l) => l.id === eventId);
      if (i >= 0) listeners.splice(i, 1);
      return null;
    },
  };

  const internals = {
    callbacks: new Map(),
    nextId: 1,
    transformCallback(cb) {
      const id = this.nextId++;
      this.callbacks.set(id, cb);
      return id;
    },
    unregisterCallback(id) {
      this.callbacks.delete(id);
    },
    convertFileSrc(path, protocol) {
      return `http://mock.test/${protocol}/${encodeURIComponent(path)}`;
    },
    async invoke(cmd, args) {
      const plain = JSON.parse(JSON.stringify(args ?? {}));
      if (!cmd.startsWith('plugin:')) window.__calls.push({ cmd, args: plain });
      const h = handlers[cmd];
      if (!h) throw { kind: 'other', message: `fake backend: no handler for ${cmd}` };
      return h(plain);
    },
  };
  window.__TAURI_INTERNALS__ = internals;
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };

  // Test hooks.
  const fake = {
    chapterCount,
    failing: new Set(),
    /** Saves a title with its chapters, as if added from its page. */
    save(m, { title = `Manga ${m}`, chapters } = {}) {
      handlers.set_in_library({ source: 'Mock', manga: m, inLibrary: true, title, cover: `https://cdn.test/cover/${m}.png?w=300&h=450` });
      if (chapters) sync('Mock', m, chapters);
    },
    progress(m, chapter, page, pages) {
      handlers.save_progress({ source: 'Mock', manga: m, chapter, page, pages });
    },
    emit,
  };
  window.__fake = fake;
  for (const step of opts.setup ?? []) fake[step[0]](...step.slice(1));

  try {
    if (opts.prefs) localStorage.setItem('screentone.reader', JSON.stringify(opts.prefs));
    else localStorage.removeItem('screentone.reader');
  } catch {}
})();
