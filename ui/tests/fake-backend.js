// A stand-in for the Rust backend, injected before the app loads: it
// implements `window.__TAURI_INTERNALS__` (commands, channels, events) over
// one fake source ("Mock") and an in-memory library with the same rules as
// crates/core/src/library. Tests read `window.__calls` and drive it through
// `window.__fake`.
(() => {
  const delay = (ms) => new Promise((r) => setTimeout(r, ms));
  // Strictly increasing, so saves made in the same millisecond keep their order.
  let lastNow = 0;
  const now = () => (lastNow = Math.max(Date.now(), lastNow + 1));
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
  const titleSettings = new Map(Object.entries(opts.titleSettings ?? {}).map(([k, v]) => [key(...k.split('/')), v])); // key -> partial settings
  let defaultSettings = opts.defaultSettings ?? null;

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
    if (!p.read || (p.rereading && p.page > 0)) return { chapter: list[i].chapter, page: p.page, pages: p.pages, started: true };
    const next = list.slice(i + 1).find((x) => !prog(s, m).get(x.chapter.id)?.read);
    return next ? { chapter: next.chapter, page: 0, pages: 0, started: true } : null;
  };
  // Series read from several sources: attached title key -> main title key.
  const groups = new Map();
  // Categories: { id, name } in order; main title key -> Set of ids.
  let categories = (opts.categories ?? []).map((name, i) => ({ id: i + 1, name }));
  let nextCategory = categories.length + 1;
  const inCategories = new Map();
  const categoriesOf = (s, m) => {
    const set = inCategories.get(mainOf(s, m)) ?? new Set();
    return categories.filter((c) => set.has(c.id)).map((c) => c.id);
  };
  const moveCategories = (from, to) => {
    const set = new Set([...(inCategories.get(to) ?? []), ...(inCategories.get(from) ?? [])]);
    inCategories.delete(from);
    if (set.size) inCategories.set(to, set);
  };
  const mainOf = (s, m) => groups.get(key(s, m)) ?? key(s, m);
  const members = (s, m) => {
    const main = mainOf(s, m);
    return [main, ...[...groups].filter(([, v]) => v === main).map(([k]) => k)].map((k) => {
      const [source_id, manga_id] = k.split('\u0000');
      return { source_id, manga_id };
    });
  };
  /** Marks the same-numbered chapters of the series' other titles. */
  const shareRead = (s, m, ids, read) => {
    const list = stored.get(key(s, m)) ?? [];
    const numbers = ids.map((id) => list.find((x) => x.chapter.id === id)?.chapter.number).filter((n) => n !== undefined);
    for (const o of members(s, m)) {
      if (o.source_id === s && o.manga_id === m) continue;
      for (const x of stored.get(key(o.source_id, o.manga_id)) ?? []) {
        if (!numbers.includes(x.chapter.number)) continue;
        const pr = prog(o.source_id, o.manga_id);
        const old = pr.get(x.chapter.id);
        pr.set(x.chapter.id, { chapter_id: x.chapter.id, page: old?.page ?? 0, pages: old?.pages ?? 0, read, updated_at: old?.updated_at ?? 0 });
      }
    }
  };
  /** The member of a series read from last (marking doesn't count), else its main. */
  const readingOf = (s, m) => {
    const all = members(s, m);
    let best = [0, all[0]];
    for (const x of all) {
      const at = Math.max(0, ...[...prog(x.source_id, x.manga_id).values()].map((p) => p.updated_at || 0));
      if (at > best[0]) best = [at, x];
    }
    return best[1];
  };
  // The newest chapter: the source's date, or when it was first seen if that's earlier or missing.
  const latest = (k) => {
    const list = stored.get(k) ?? [];
    return list.length ? Math.max(...list.map((x) => Math.min(Date.parse(x.chapter.published) || x.first_seen, x.first_seen))) : null;
  };
  const newest = (dates) => (dates.some((d) => d != null) ? Math.max(...dates.filter((d) => d != null)) : null);
  const entry = (s, m) => {
    const e = manga.get(key(s, m));
    if (!e) return null;
    const main = manga.get(mainOf(s, m));
    const list = stored.get(key(s, m)) ?? [];
    const pr = prog(s, m);
    const unreadList = list.filter((x) => !pr.get(x.chapter.id)?.read);
    return {
      ...e,
      chapters: list.length,
      unread: unreadList.length,
      new: unreadList.filter((x) => x.is_new).length,
      // A series' entry (its main title's) has the newest of any source.
      last_update_at: mainOf(s, m) === key(s, m) ? newest(members(s, m).map((x) => latest(key(x.source_id, x.manga_id)))) : latest(key(s, m)),
      main_update_at: latest(mainOf(s, m)),
      resume: resume(readingOf(s, m).source_id, readingOf(s, m).manga_id),
      in_library: main?.in_library ?? e.in_library,
      sources: members(s, m),
      reading: readingOf(s, m),
      categories: categoriesOf(s, m),
    };
  };
  const library = () => [...manga.values()].filter((e) => e.in_library && !groups.has(key(e.source_id, e.manga_id))).map((e) => entry(e.source_id, e.manga_id));

  // ---- events ---------------------------------------------------------------------
  const listeners = []; // { event, id }
  const emit = (event, payload) => {
    for (const l of listeners) if (l.event === event) internals.callbacks.get(l.id)?.({ event, id: 0, payload });
  };

  // ---- a tracker ("Tracky", with `tracker: true`), its forms and sync queue ----------------
  const tracker = {
    loggedIn: false,
    lists: ['reading'],
    remote: new Map([['t1', { chapter: 3, status: 'CURRENT' }]]), // tracker manga id -> progress
    links: new Map(), // key(source, manga) -> [link]
    queue: [], // { tracker_id, tracker_manga_id, source_id, manga_id, chapter_id, number }
    submitted: null,
    /** With `pickList`: a 0.9-style pick list (tappable rows, a submit). */
    picked: [],
  };
  const forms = new Map(); // handle -> { kind, mangaId?, edits }
  let nextHandle = 1;
  const openForm = (kind, extra = {}) => {
    const handle = nextHandle++;
    forms.set(handle, { kind, edits: {}, ...extra });
    return render(handle);
  };
  const STATUS = [{ value: 'CURRENT', label: 'Reading' }, { value: 'COMPLETED', label: 'Completed' }];
  const render = (handle) => {
    const f = forms.get(handle);
    if (!f) throw { kind: 'extension', message: 'this form was closed; open it again' };
    const v = (id, value) => (id in f.edits ? f.edits[id] : value);
    let sections;
    if (f.kind === 'menu') {
      sections = [{ id: 'sourceMenu', header: 'Source Menu', footer: null, rows: tracker.loggedIn
        ? [{ kind: 'navigation_button', id: 'settings', label: 'Tracker Settings' },
           { kind: 'label', id: 'user', label: 'Logged-in as', value: 'tester' },
           { kind: 'button', id: 'logout', label: 'Logout' }]
        : [{ kind: 'navigation_button', id: 'settings', label: 'Tracker Settings' },
           { kind: 'oauth', id: 'login', label: 'Login with Tracky', oauth: { authorize_endpoint: 'https://tracky.test/authorize', client_id: 'c', redirect_uri: 'paperback://tracky', scopes: [], response_type: { type: 'pkce', token_endpoint: 'https://tracky.test/token', pkce_code_length: 64, pkce_code_method: 'plain', form_encode_grant: true } } }] }];
      if (opts.pickList) {
        sections[0].rows.unshift({ kind: 'navigation_button', id: 'pick', label: 'Genres', value: `${tracker.picked.length} picked`, subtitle: 'What to show' });
      }
    } else if (f.kind === 'pick') {
      sections = [{ id: 'pick', header: 'Genres', footer: null, rows: ['Action', 'Drama'].map((g) => (
        { kind: 'label', id: g, label: g, value: f.picked.includes(g) ? '✓' : null, subtitle: null, selectable: true })) }];
    } else if (f.kind === 'settings') {
      sections = [{ id: 'prefs', header: 'Status Settings', footer: null, rows: [
        { kind: 'select', id: 'lists', label: 'Lists', multi: true, value: tracker.lists, options: [{ value: 'reading', label: 'Reading' }, { value: 'completed', label: 'Completed' }, { value: 'dropped', label: 'Dropped' }] },
      ] }];
    } else {
      const remote = tracker.remote.get(f.mangaId) ?? { chapter: 0, status: 'CURRENT' };
      sections = [
        { id: 'user', header: null, footer: null, rows: [{ kind: 'header', id: 'header', title: 'tester', subtitle: null, image_url: 'https://cdn.test/avatar.png?w=100&h=100' }] },
        { id: 'status', header: 'Manga Status', footer: null, rows: [{ kind: 'select', id: 'status', label: 'Status', multi: false, value: v('status', [remote.status]), options: STATUS }] },
        { id: 'progress', header: 'Progress', footer: 'Your progress on Tracky', rows: [
          { kind: 'stepper', id: 'chapter', label: 'Chapter', value: v('chapter', remote.chapter), min: 0, max: null, step: 1 },
          { kind: 'switch', id: 'private', label: 'Private', value: v('private', false) },
          { kind: 'input', id: 'notes', label: 'Notes', secure: false, value: v('notes', '') },
        ] },
      ];
    }
    return { handle, submittable: f.kind === 'progress' || f.kind === 'pick', sections };
  };
  const links = (s, m) => (tracker.links.get(key(s, m)) ?? []).map((l) => ({
    ...l, pending: tracker.queue.filter((q) => q.source_id === s && q.manga_id === m && q.tracker_id === l.tracker_id).length, last_error: null,
  }));
  const queueRead = (s, m, ids) => {
    const list = (stored.get(key(s, m)) ?? []).map((x) => x.chapter);
    const furthest = list.filter((c) => ids.includes(c.id)).at(-1);
    if (!furthest) return;
    for (const l of tracker.links.get(key(s, m)) ?? []) {
      tracker.queue = tracker.queue.filter((q) => !(q.tracker_id === l.tracker_id && q.source_id === s && q.manga_id === m && q.chapter_id === furthest.id));
      tracker.queue.push({ tracker_id: l.tracker_id, tracker_manga_id: l.tracker_manga_id, source_id: s, manga_id: m, chapter_id: furthest.id, number: furthest.number });
    }
  };

  const trackerHandlers = {
    source_menu: () => openForm('menu'),
    progress_form: ({ trackerManga }) => openForm('progress', { mangaId: trackerManga }),
    form_action: async ({ handle, action }) => {
      await delay(20);
      const f = forms.get(handle);
      if (!f) throw { kind: 'extension', message: 'this form was closed; open it again' };
      switch (action.type) {
        case 'render': if (action.reload) f.edits = {}; return render(handle);
        case 'set':
          if (action.row === 'lists') tracker.lists = action.value;
          else f.edits[action.row] = action.value;
          return render(handle);
        case 'tap':
          if (f.kind === 'pick') f.picked = f.picked.includes(action.row) ? f.picked.filter((g) => g !== action.row) : [...f.picked, action.row];
          else if (action.row === 'logout') tracker.loggedIn = false;
          return render(handle);
        case 'open': return action.row === 'pick' ? openForm('pick', { picked: [...tracker.picked] }) : openForm('settings');
        case 'submit': {
          if (f.kind === 'pick') {
            tracker.picked = f.picked;
            return null;
          }
          const r = render(handle);
          const values = {};
          for (const row of r.sections.flatMap((x) => x.rows)) if ('value' in row && row.kind !== 'label') values[row.id] = row.value;
          tracker.submitted = values;
          tracker.remote.set(f.mangaId, { chapter: values.chapter, status: values.status[0] });
          return null;
        }
        case 'close': forms.delete(handle); return null;
      }
      throw { kind: 'other', message: `bad action ${action.type}` };
    },
    oauth_login: async ({ handle }) => {
      await delay(50);
      tracker.loggedIn = true;
      return render(handle);
    },
    tracker_links: ({ source, manga: m }) => links(source, m),
    link_tracker: ({ source, manga: m, title, cover, tracker: t, trackerManga, trackerTitle }) => {
      remember(source, m, title, cover);
      if (!stored.get(key(source, m))?.length) sync(source, m, sourceChapters());
      const list = (tracker.links.get(key(source, m)) ?? []).filter((l) => l.tracker_id !== t);
      list.push({ tracker_id: t, tracker_manga_id: trackerManga, title: trackerTitle, linked_at: now() });
      tracker.links.set(key(source, m), list);
      return links(source, m);
    },
    unlink_tracker: ({ source, manga: m, tracker: t }) => {
      tracker.links.set(key(source, m), (tracker.links.get(key(source, m)) ?? []).filter((l) => l.tracker_id !== t));
      tracker.queue = tracker.queue.filter((q) => !(q.tracker_id === t && q.source_id === source && q.manga_id === m));
      return links(source, m);
    },
    tracked_progress: ({ trackerManga }) => {
      const r = tracker.remote.get(trackerManga);
      return r ? { last_read_chapter: r.chapter, last_read_volume: null, list: STATUS.find((x) => x.value === r.status)?.label ?? r.status, last_read_at: null, rating: null } : null;
    },
    sync_trackers: () => {
      const synced = tracker.queue.length;
      for (const q of tracker.queue) {
        const r = tracker.remote.get(q.tracker_manga_id) ?? { chapter: 0, status: 'CURRENT' };
        tracker.remote.set(q.tracker_manga_id, { ...r, chapter: Math.max(r.chapter, q.number) });
      }
      tracker.queue = [];
      emit('trackers-synced', null);
      return { synced, waiting: 0, errors: [], skipped: false };
    },
  };

  // ---- commands ---------------------------------------------------------------------
  const handlers = {
    ...trackerHandlers,
    repos: () => Object.keys(opts.repoIndexes ?? { 'https://r.test': null }),
    repo_index: ({ url }) => opts.repoIndexes?.[url] ?? { api: '0.8', buildTime: null, sources: [] },
    // Installs from a repo given in `repoIndexes`, replacing a source with the same id.
    install_source: ({ repo, id }) => {
      const entry = opts.repoIndexes?.[repo]?.sources.find((x) => x.id === id);
      if (!entry) throw { kind: 'other', message: `${id} is not in ${repo}` };
      fake.installed.set(id, { repo, version: entry.version, api: entry.api });
      return handlers.installed_sources().find((x) => x.id === id);
    },
    image_cache_size: () => 0,
    app_info: () => ({
      version: '0.1.0',
      repository: 'https://github.com/TheyCallMePBJ/screentone',
      license: 'MIT OR Apache-2.0',
      data_dir: '/home/test/.local/share/io.github.theycallmepbj.screentone',
      cache_dir: '/home/test/.cache/io.github.theycallmepbj.screentone',
      log_file: '/home/test/.local/share/io.github.theycallmepbj.screentone/logs/screentone.log',
    }),
    open_folder: () => null,
    open_link: () => null,
    check_app_update: () => fake.appUpdate,
    install_app_update: () => null,
    installed_sources: () => [
      { id: 'Mock', name: 'Mock Source', version: '1.0.0', author: 'tests', description: '', repo: 'https://r.test', content_rating: 'EVERYONE', website_base_url: null, tags: [], intents: 5, has_icon: false, api: '0.8' },
      ...(opts.otherSources ?? []).map((id) => ({ id, name: `${id} Source`, version: '1.0.0', author: 'tests', description: '', repo: 'https://r.test', content_rating: 'EVERYONE', website_base_url: null, tags: [], intents: 5, has_icon: false })),
      ...(opts.cloudflareSource ? [{ id: 'Guarded', name: 'Guarded', version: '1.0.0', author: 'tests', description: '', repo: 'https://r.test', content_rating: 'EVERYONE', website_base_url: null, tags: [], intents: 21, has_icon: false }] : []),
      ...(opts.tracker ? [{ id: 'Tracky', name: 'Tracky', version: '1.0.0', author: 'tests', description: '', repo: 'https://r.test', content_rating: 'EVERYONE', website_base_url: null, tags: [], intents: 34, has_icon: false }] : []),
    ].map((x) => ({ ...x, ...(fake.installed.get(x.id) ?? {}) })),
    // The check window: answers after `opts.cloudflareDelay` ms with
    // `opts.cloudflareOutcome` (default "passed").
    solve_cloudflare: async () => {
      await new Promise((r) => setTimeout(r, opts.cloudflareDelay ?? 0));
      return opts.cloudflareOutcome ?? 'passed';
    },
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
    search: async ({ source, query, cursor }) => {
      if (fake.searchFails?.has(source)) throw { kind: 'network', message: `${source} is down` };
      if (fake.searchEmpty?.has(source)) return { items: [], next: null };
      const n = cursor?.page ?? 1;
      return { items: Array.from({ length: 6 }, (_, i) => tile(`s${n}-${i}`, `${query.title ?? 'tagged'} ${n}.${i}`)), next: n < 2 ? { page: n + 1 } : null };
    },
    manga_details: async ({ source, manga: m }) => {
      if (opts.detailsDelay) await delay(opts.detailsDelay);
      const d = details(m);
      // Known titles keep them (shown first next time), and their title and
      // cover follow them.
      const e = manga.get(key(source, m));
      if (e) Object.assign(e, { details: d, title: d.titles[0] || e.title, cover: d.image || e.cover });
      return d;
    },
    chapters: ({ source, manga: m, refresh }) => {
      const k = key(source, m);
      if (!refresh && stored.get(k)?.length) return stored.get(k).map((x) => x.chapter);
      const list = sourceChapters();
      if (manga.has(k)) queueNew(source, m, sync(source, m, list));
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
      [...manga.values()]
        .filter((e) => e.last_read_at)
        .sort((a, b) => b.last_read_at - a.last_read_at)
        .map((e) => entry(e.source_id, e.manga_id))
        .filter((e) => !(e.chapters > 0 && !e.resume)) // caught up
        .slice(0, limit),
    manga_state: ({ source, manga: m }) => ({ entry: entry(source, m), progress: [...prog(source, m).values()], details: manga.get(key(source, m))?.details ?? null }),
    set_in_library: ({ source, manga: m, inLibrary, title, cover }) => {
      remember(source, m, title, cover);
      const e = manga.get(key(source, m));
      e.in_library = inLibrary;
      e.added_at = inLibrary ? (e.added_at ?? now()) : null;
      if (inLibrary && !stored.get(key(source, m))?.length) sync(source, m, sourceChapters());
      return entry(source, m);
    },
    save_progress: ({ source, manga: m, chapter, page, pages, rereading = false }) => {
      remember(source, m);
      const pr = prog(source, m);
      const old = pr.get(chapter);
      const finished = pages > 0 && page + 1 >= pages;
      pr.set(chapter, { chapter_id: chapter, page, pages, read: !!old?.read || finished, rereading: !!old?.read && rereading && !finished, updated_at: now() });
      manga.get(key(source, m)).last_read_at = now();
      if (!old?.read && pr.get(chapter).read) {
        queueRead(source, m, [chapter]);
        shareRead(source, m, [chapter], true);
      }
      return null;
    },
    set_read: ({ source, manga: m, chapters, read }) => {
      remember(source, m);
      const pr = prog(source, m);
      for (const id of chapters) {
        const old = pr.get(id);
        pr.set(id, { chapter_id: id, page: read ? (old?.page ?? 0) : 0, pages: old?.pages ?? 0, read, updated_at: old?.updated_at ?? 0 });
      }
      if (read) queueRead(source, m, chapters);
      shareRead(source, m, chapters, read);
      return null;
    },
    attach_source: ({ source, manga: m, otherSource, otherManga, title, cover }) => {
      remember(otherSource, otherManga, title, cover);
      const main = mainOf(source, m);
      const other = key(otherSource, otherManga);
      groups.set(other, main);
      moveCategories(other, main);
      const o = manga.get(other);
      if (o.in_library) manga.get(main).in_library = true;
      o.in_library = false;
      if (!stored.get(other)?.length) sync(otherSource, otherManga, sourceChapters());
      // What was read on either side counts on both.
      for (const t of members(source, m)) {
        const read = [...prog(t.source_id, t.manga_id).values()].filter((p) => p.read).map((p) => p.chapter_id);
        shareRead(t.source_id, t.manga_id, read, true);
      }
      return handlers.manga_state({ source, manga: m });
    },
    detach_source: ({ source, manga: m }) => {
      const k = key(source, m);
      const list = members(source, m).map((x) => key(x.source_id, x.manga_id));
      if (list[0] === k && list.length > 1) {
        const next = list[1];
        groups.delete(next);
        for (const other of list.slice(2)) groups.set(other, next);
        manga.get(next).in_library = manga.get(k).in_library;
        manga.get(k).in_library = false;
      } else groups.delete(k);
      return handlers.manga_state({ source, manga: m });
    },
    set_main_source: ({ source, manga: m }) => {
      const k = key(source, m);
      const old = mainOf(source, m);
      if (old !== k) {
        for (const [a, b] of groups) if (b === old) groups.set(a, k);
        groups.delete(k);
        groups.set(old, k);
        moveCategories(old, k);
        manga.get(k).in_library = manga.get(old).in_library;
        manga.get(old).in_library = false;
      }
      return handlers.manga_state({ source, manga: m });
    },
    default_manga_settings: () => defaultSettings,
    categories: () => categories.map((c) => ({ ...c })),
    add_category: ({ name }) => {
      name = name.trim();
      if (!name) throw { kind: 'other', message: 'a category needs a name' };
      if (categories.some((c) => c.name.toLowerCase() === name.toLowerCase())) throw { kind: 'other', message: `there's already a category called "${name}"` };
      const c = { id: nextCategory++, name };
      categories.push(c);
      return { ...c };
    },
    rename_category: ({ id, name }) => {
      name = name.trim();
      if (!name) throw { kind: 'other', message: 'a category needs a name' };
      if (categories.some((c) => c.id !== id && c.name.toLowerCase() === name.toLowerCase())) throw { kind: 'other', message: `there's already a category called "${name}"` };
      categories.find((c) => c.id === id).name = name;
      return null;
    },
    remove_category: ({ id }) => {
      categories = categories.filter((c) => c.id !== id);
      for (const set of inCategories.values()) set.delete(id);
      return null;
    },
    order_categories: ({ ids }) => {
      categories = [...ids.map((id) => categories.find((c) => c.id === id)).filter(Boolean), ...categories.filter((c) => !ids.includes(c.id))];
      return null;
    },
    set_manga_categories: ({ source, manga: m, ids }) => {
      inCategories.set(mainOf(source, m), new Set(ids.filter((id) => categories.some((c) => c.id === id))));
      return categoriesOf(source, m);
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
    manga_settings: ({ source, manga: m }) => ({ settings: titleSettings.get(key(source, m)) ?? null, defaults: defaultSettings }),
    set_manga_settings: ({ source, manga: m, settings }) => {
      if (settings && Object.keys(settings).length) titleSettings.set(key(source, m), settings);
      else titleSettings.delete(key(source, m));
    },
    set_default_manga_settings: ({ settings }) => {
      defaultSettings = settings;
    },
    check_updates: async () => {
      // Every source of each library series (library.rs check_targets).
      const titles = library().flatMap((e) => e.sources.map((x) => entry(x.source_id, x.manga_id)));
      const failures = [];
      let added = 0;
      emit('update-progress', { done: 0, total: titles.length, new_chapters: 0 });
      for (const [i, e] of titles.entries()) {
        await delay(60);
        if (fake.failing.has(e.manga_id)) {
          failures.push({ source_id: e.source_id, manga_id: e.manga_id, title: e.title, error: 'Cloudflare challenge on https://mock.test' });
        } else {
          const found = sync(e.source_id, e.manga_id, sourceChapters());
          queueNew(e.source_id, e.manga_id, found);
          added += found.length;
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

  // ---- downloads (mirrors src-tauri/src/downloads.rs) ------------------------------
  // Queued chapters advance by `downloadStep` pages every `downloadTick` ms
  // (opts), a chapter at a time per source; `fake.holdDownloads` stops them.
  const downloads = new Map(); // key + chapter -> Download
  const dkey = (s, m, c) => `${key(s, m)}\u0000${c}`;
  const downloadInfo = { dir: '/data/downloads', default: true, paused: false, auto_new: !!opts.autoNew, delete_read: !!opts.deleteRead };
  const pageCount = (chapter) => (chapter === 'c3' ? 8 : 30);
  const b64 = (text) => btoa(unescape(encodeURIComponent(text))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
  const titleOf = (s, m) => manga.get(key(s, m))?.title || m;
  let downloadTimer = null;
  const downloadTick = () => {
    downloadTimer = null;
    if (downloadInfo.paused || fake.holdDownloads) return;
    const busy = new Set();
    let left = false;
    for (const d of [...downloads.values()].sort((a, b) => a.queued_at - b.queued_at)) {
      if (d.state !== 'queued' || busy.has(d.source_id)) continue;
      busy.add(d.source_id);
      if (fake.downloadFails.has(d.chapter_id)) {
        const cloudflare = fake.downloadFails.get(d.chapter_id) === 'cloudflare';
        Object.assign(d, { state: 'failed', error: cloudflare ? 'The source needs a Cloudflare check' : 'Page 3 didn\'t download: cdn.test answered HTTP 500', cloudflare });
        emit('downloads-changed', null);
        left = true;
        continue;
      }
      d.pages = pageCount(d.chapter_id);
      d.saved = Math.min(d.pages, d.saved + (opts.downloadStep ?? 10));
      emit('download-progress', { source_id: d.source_id, manga_id: d.manga_id, chapter_id: d.chapter_id, saved: d.saved, pages: d.pages });
      if (d.saved >= d.pages) {
        Object.assign(d, { state: 'done', bytes: d.pages * 200_000, done_at: now() });
        emit('downloads-changed', null);
      }
      left = true;
    }
    if (left) kickDownloads();
  };
  const kickDownloads = () => {
    if (!downloadTimer) downloadTimer = setTimeout(downloadTick, opts.downloadTick ?? 40);
  };
  // New chapters an update check or refresh found (downloads.rs queue_new):
  // queued when that's on, the title is in the library, and the title
  // hasn't turned it off (library.rs downloads_new_chapters).
  const queueNew = (s, m, added) => {
    if (!added.length || !downloadInfo.auto_new || !entry(s, m)?.in_library) return;
    if (mainOf(s, m) !== key(s, m)) return; // only the series' main title
    const own = titleSettings.get(key(s, m))?.downloadNew;
    if ((own ?? defaultSettings?.downloadNew) === false) return;
    queueDownloads(s, m, added.map((c) => c.id));
  };
  const queueDownloads = (s, m, ids) => {
    let n = 0;
    for (const { chapter: c } of stored.get(key(s, m)) ?? []) {
      if (!ids.includes(c.id)) continue;
      const old = downloads.get(dkey(s, m, c.id));
      if (old && old.state !== 'failed') continue;
      if (old) Object.assign(old, { state: 'queued', error: null, cloudflare: false, queued_at: now() });
      else {
        const dir = `${s}/${titleOf(s, m)}/${c.name}`;
        downloads.set(dkey(s, m, c.id), { source_id: s, manga_id: m, chapter_id: c.id, dir, state: 'queued', pages: 0, saved: 0, bytes: 0, error: null, cloudflare: false, queued_at: now(), done_at: null });
      }
      n++;
    }
    if (n) {
      emit('downloads-changed', null);
      kickDownloads();
    }
    return n;
  };
  const downloadSize = () => [...downloads.values()].reduce((n, d) => n + (d.state === 'done' ? d.bytes : d.saved * 200_000), 0);
  const info = () => ({ ...downloadInfo, size: downloadSize() });
  const sourcePages = handlers.pages;
  const plainSetRead = handlers.set_read;
  /** Deletes read chapters' downloads, when that's turned on. */
  const deleteRead = (source, m, chapters) => {
    if (!downloadInfo.delete_read) return;
    let any = false;
    for (const c of chapters) any = downloads.delete(dkey(source, m, c)) || any;
    if (any) emit('downloads-changed', null);
  };
  Object.assign(handlers, {
    set_read: (args) => {
      const result = plainSetRead(args);
      if (args.read) deleteRead(args.source, args.manga, args.chapters);
      return result;
    },
    finished_chapter: ({ source, manga: m, chapter }) => {
      deleteRead(source, m, [chapter]);
      return null;
    },
    set_download_options: ({ autoNew, deleteRead: del }) => {
      if (autoNew !== undefined) downloadInfo.auto_new = autoNew;
      if (del !== undefined) downloadInfo.delete_read = del;
      emit('downloads-changed', null);
      return null;
    },
    pages: (args) => {
      const d = downloads.get(dkey(args.source, args.manga, args.chapter));
      if (d?.state === 'done') return Array.from({ length: d.pages }, (_, i) => `download:${b64(JSON.stringify([args.source, args.manga, args.chapter, i]))}`);
      return sourcePages(args);
    },
    download_chapters: ({ source, manga: m, chapters, title, cover }) => {
      remember(source, m, title, cover);
      if (!stored.get(key(source, m))?.length) sync(source, m, sourceChapters());
      return queueDownloads(source, m, chapters);
    },
    title_downloads: ({ source, manga: m }) => [...downloads.values()].filter((d) => d.source_id === source && d.manga_id === m).sort((a, b) => a.queued_at - b.queued_at),
    download_queue: () =>
      [...downloads.values()]
        .filter((d) => d.state !== 'done')
        .sort((a, b) => a.queued_at - b.queued_at)
        .map((d) => ({ ...d, title: titleOf(d.source_id, d.manga_id), chapter: stored.get(key(d.source_id, d.manga_id))?.find((x) => x.chapter.id === d.chapter_id)?.chapter })),
    remove_downloads: ({ source, manga: m, chapters }) => {
      for (const d of [...downloads.values()]) {
        if (d.source_id === source && d.manga_id === m && (!chapters || chapters.includes(d.chapter_id))) downloads.delete(dkey(source, m, d.chapter_id));
      }
      emit('downloads-changed', null);
      return null;
    },
    retry_downloads: () => {
      for (const d of downloads.values()) if (d.state === 'failed') Object.assign(d, { state: 'queued', error: null, cloudflare: false });
      fake.downloadFails.clear();
      emit('downloads-changed', null);
      kickDownloads();
      return null;
    },
    pause_downloads: ({ paused }) => {
      downloadInfo.paused = paused;
      emit('downloads-changed', null);
      kickDownloads();
      return null;
    },
    downloads_info: () => info(),
    choose_downloads_dir: () => {
      if (fake.pickFolder === null) return null;
      Object.assign(downloadInfo, { dir: fake.pickFolder, default: false });
      emit('downloads-changed', null);
      return info();
    },
    reset_downloads_dir: () => {
      Object.assign(downloadInfo, { dir: '/data/downloads', default: true });
      emit('downloads-changed', null);
      return info();
    },
    open_downloads_folder: () => null,
  });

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
      const failure = fake.failures.get(cmd);
      if (failure) throw failure;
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
    /** Installed sources' repo, version and API after `install_source`, by id. */
    installed: new Map(),
    failing: new Set(),
    /** What `check_app_update` finds. */
    appUpdate: opts.appUpdate ?? null,
    /** Commands that fail, with the error they throw. */
    failures: new Map(),
    fail(cmd, error = { kind: 'other', message: 'it broke' }) {
      fake.failures.set(cmd, error);
    },
    /** As if the background update check failed for a title. */
    checkError(m, message) {
      manga.get(key('Mock', m)).check_error = message;
    },
    /** Saves a title with its chapters, as if added from its page. */
    save(m, { title = `Manga ${m}`, chapters } = {}) {
      handlers.set_in_library({ source: 'Mock', manga: m, inLibrary: true, title, cover: `https://cdn.test/cover/${m}.png?w=300&h=450` });
      if (chapters) sync('Mock', m, chapters);
    },
    /** Reads Mock/`m` from another source too (`chapters` there, else the mock ones). */
    attach(m, otherSource, otherManga, { title = `${otherManga} on ${otherSource}`, chapters } = {}) {
      if (chapters) {
        remember(otherSource, otherManga, title, '');
        sync(otherSource, otherManga, chapters);
      }
      handlers.attach_source({ source: 'Mock', manga: m, otherSource, otherManga, title, cover: '' });
    },
    progress(m, chapter, page, pages, rereading = false) {
      handlers.save_progress({ source: 'Mock', manga: m, chapter, page, pages, rereading });
    },
    emit,
    tracker,
    titleSettings,
    searchFails: new Set(opts.searchFails ?? []),
    searchEmpty: new Set(opts.searchEmpty ?? []),
    defaults: () => defaultSettings,
    sync: () => handlers.sync_trackers(),
    groups,
    /** As if a title's details had been kept, with this title. */
    keptDetails(m, title) {
      manga.get(key('Mock', m)).details = { ...details(m), titles: [title] };
    },
    /** Chapters whose download fails (`'cloudflare'` or `'error'`, by id). */
    downloadFails: new Map(Object.entries(opts.downloadFails ?? {})),
    /** Downloads don't move on while this is set. */
    holdDownloads: !!opts.holdDownloads,
    releaseDownloads() {
      fake.holdDownloads = false;
      kickDownloads();
    },
    /** The folder the folder picker answers with (null: cancelled). */
    pickFolder: '/media/manga',
    /** As if these chapters of a title had been downloaded. */
    downloaded(m, ...ids) {
      for (const c of ids) {
        downloads.set(dkey('Mock', m, c), { source_id: 'Mock', manga_id: m, chapter_id: c, dir: `Mock/${titleOf('Mock', m)}/${c}`, state: 'done', pages: pageCount(c), saved: pageCount(c), bytes: pageCount(c) * 200_000, error: null, cloudflare: false, queued_at: now(), done_at: now() });
      }
    },
    /** Whether a chapter has a download (done, queued or failed). */
    hasDownload(source, m, chapter) {
      return downloads.has(dkey(source, m, chapter));
    },
    /** Queues chapters as the title page would. */
    queue(m, ...ids) {
      queueDownloads('Mock', m, ids);
    },
    /** Puts a saved title in categories (by name). */
    categorise(m, ...names) {
      inCategories.set(key('Mock', m), new Set(categories.filter((c) => names.includes(c.name)).map((c) => c.id)));
    },
  };
  window.__fake = fake;
  for (const step of opts.setup ?? []) fake[step[0]](...step.slice(1));

  try {
    if (opts.prefs) localStorage.setItem('screentone.reader', JSON.stringify(opts.prefs));
    else localStorage.removeItem('screentone.reader');
  } catch {}
})();
