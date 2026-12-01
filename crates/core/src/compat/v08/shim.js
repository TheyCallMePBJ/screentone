// Paperback 0.8 (`@paperback/types` 0.8.x) host shim.
//
// Defines the `App` namespace the bundles call into, and `__st_v08`, the
// dispatcher Rust uses to call source methods.
//
// Native hooks (installed from Rust, hidden at the end):
//   __st_register_rm(requestsPerSecond, requestTimeoutMs) -> manager id
//   __st_fetch(managerId, requestJson, retries) -> Promise<JSON: response, or { error }>
//   __st_user_agent() -> string
//   __st_state(op, scope, key, valueJson) -> valueJson | undefined
//        op: 'get' | 'set' | 'delete'; scope: 'state' | 'keychain'
//   __st_settle(callId, ok, json)
//   __st_emit(callId, json)
(function (g) {
  'use strict';
  const native = {
    registerRm: g.__st_register_rm,
    fetch: g.__st_fetch,
    userAgent: g.__st_user_agent,
    state: g.__st_state,
    settle: g.__st_settle,
    emit: g.__st_emit,
  };
  for (const k of ['__st_register_rm', '__st_fetch', '__st_user_agent', '__st_state', '__st_settle', '__st_emit']) delete g[k];

  const App = {};
  const plain = (defaults) => (info = {}) => Object.assign({}, defaults, info);

  // ---- content model ----------------------------------------------------------
  App.createTag = plain({});
  App.createTagSection = plain({ tags: [] });
  App.createSearchField = plain({});
  App.createPartialSourceManga = plain({});
  App.createSourceManga = plain({});
  App.createMangaInfo = plain({ artist: '', author: '', hentai: false, tags: [], covers: [] });
  App.createChapter = (info = {}) => {
    const c = Object.assign({ volume: 0, group: '', name: '', langCode: '', sortingIndex: 0 }, info);
    if (c.time === undefined) c.time = new Date();
    return c;
  };
  App.createChapterDetails = plain({ pages: [] });
  App.createPagedResults = plain({ results: [] });
  App.createHomeSection = plain({ items: [], containsMoreItems: false });
  App.createIconText = plain({});
  App.createMangaUpdates = plain({ ids: [] });
  App.createMangaProgress = plain({});
  App.createCookie = plain({ path: '/' });

  // ---- raw data ---------------------------------------------------------------
  const rawData = (bytes) => {
    const arr = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
    const rd = new Proxy(arr, {
      get(t, k) {
        if (k === 'toString') return () => new TextDecoder().decode(t);
        const v = Reflect.get(t, k, t);
        return typeof v === 'function' ? v.bind(t) : v;
      },
    });
    return rd;
  };
  App.createRawData = (info = {}) => rawData(info.byteArray ?? []);
  App.createByteArray = (raw) => (raw instanceof Uint8Array ? raw : Uint8Array.from(raw ?? []));
  const b64decode = (s) => {
    const bin = atob(s);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
  };
  const b64encode = (bytes) => {
    let s = '';
    for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    return btoa(s);
  };
  const unsupported = (name) => () => { throw new Error(`${name} is not supported by screentone yet`); };
  App.createPBImage = unsupported('App.createPBImage');
  App.createPBCanvas = unsupported('App.createPBCanvas');

  // ---- requests ---------------------------------------------------------------
  App.createRequest = (info = {}) => Object.assign({ headers: {}, cookies: [] }, info, {
    headers: Object.assign({}, info.headers ?? {}),
    cookies: (info.cookies ?? []).slice(),
  });

  const lowerHeaders = (h) => {
    const out = {};
    for (const [k, v] of Object.entries(h ?? {})) if (v !== undefined && v !== null) out[String(k).toLowerCase()] = String(v);
    return out;
  };

  const toWire = (req) => {
    if (!req || typeof req.url !== 'string') throw new TypeError('schedule: request.url must be a string');
    let url = req.url;
    if (req.param) url += req.param;
    const headers = lowerHeaders(req.headers);
    let body = null;
    if (req.data !== undefined && req.data !== null) {
      if (typeof req.data === 'string') body = req.data;
      else if (req.data instanceof Uint8Array) body = { base64: b64encode(req.data) };
      else body = JSON.stringify(req.data);
    }
    const cookies = (req.cookies ?? []).map((c) => ({ name: String(c.name), value: String(c.value) }));
    return { url, method: String(req.method ?? 'GET').toUpperCase(), headers, body, cookies };
  };

  // Every manager the source created, in creation order: [{ id, manager }].
  const managers = [];

  App.createRequestManager = (info = {}) => {
    const requestsPerSecond = info.requestsPerSecond ?? 2.5;
    const requestTimeout = info.requestTimeout ?? 20000;
    const id = native.registerRm(requestsPerSecond, requestTimeout);
    const manager = {
      requestsPerSecond,
      requestTimeout,
      interceptor: info.interceptor,
      cookieStore: undefined,
      async getDefaultUserAgent() { return native.userAgent(); },
      async schedule(request, retries) {
        let req = request;
        const interceptor = manager.interceptor;
        if (interceptor && typeof interceptor.interceptRequest === 'function') {
          req = (await interceptor.interceptRequest(req)) ?? req;
        }
        const wire = toWire(req);
        const raw = JSON.parse(await native.fetch(id, JSON.stringify(wire), Math.max(0, Number(retries) || 0)));
        if (raw.error) throw new Error(raw.error);
        let bytes = null;
        const response = {
          status: raw.status,
          headers: raw.headers,
          request: req,
          data: raw.data,
          get rawData() {
            if (!bytes) bytes = raw.base64 != null ? b64decode(raw.base64) : new TextEncoder().encode(raw.data ?? '');
            return rawData(bytes);
          },
        };
        let res = response;
        if (interceptor && typeof interceptor.interceptResponse === 'function') {
          res = (await interceptor.interceptResponse(res)) ?? res;
        }
        return res;
      },
    };
    managers.push({ id, manager });
    return manager;
  };

  // Paperback loads page images and covers with the source's request
  // manager, so its interceptor adds the referer, UA, cookies, … the image
  // host expects. Prefer the manager on `instance.requestManager` (the
  // convention every source follows), else the first one created.
  const prepareImage = async (url) => {
    const entry = managers.find((m) => m.manager === instance.requestManager) ?? managers[0];
    let req = App.createRequest({ url, method: 'GET' });
    const interceptor = entry?.manager.interceptor;
    if (interceptor && typeof interceptor.interceptRequest === 'function') {
      req = (await interceptor.interceptRequest(req)) ?? req;
    }
    return { manager: entry ? entry.id : null, request: toWire(req) };
  };

  // ---- state ------------------------------------------------------------------
  const store = (scope) => ({
    async store(key, value) {
      if (value === undefined) native.state('delete', scope, String(key), undefined);
      else native.state('set', scope, String(key), JSON.stringify(value));
    },
    async retrieve(key) {
      const json = native.state('get', scope, String(key), undefined);
      return json === undefined || json === null ? undefined : JSON.parse(json);
    },
  });
  App.createSourceStateManager = () => Object.assign(store('state'), { keychain: store('keychain') });
  App.createSecureStateManager = () => store('keychain');

  // ---- dynamic UI ---------------------------------------------------------------
  // Forms are trees of live callbacks, so they stay here. Rust and the UI get
  // snapshots (`renderForm`) and act on rows by form handle + row id.
  const dui = (kind) => (info = {}) => Object.assign({}, info, { __dui: kind });
  App.createDUIBinding = (info = {}) => ({
    __dui: 'binding',
    get: info.get ?? (async () => undefined),
    set: info.set ?? (async () => {}),
  });
  App.createDUIForm = (info = {}) => ({
    __dui: 'form',
    sections: info.sections ?? (async () => []),
    onSubmit: info.onSubmit,
  });
  App.createDUISection = (info = {}) => Object.assign({ isHidden: false }, info, {
    __dui: 'section',
    _rows: info.rows ?? (async () => []),
  });
  for (const kind of ['Button', 'Header', 'InputField', 'Label', 'Link', 'MultilineLabel', 'NavigationButton',
    'OAuthButton', 'SecureInputField', 'Select', 'Stepper', 'Switch']) {
    App['createDUI' + kind] = dui(kind.charAt(0).toLowerCase() + kind.slice(1));
  }
  // Older names kept by `@paperback/types` compat/DyamicUI.
  for (const kind of ['Section', 'Button', 'Header', 'InputField', 'Label', 'Link', 'MultilineLabel', 'NavigationButton',
    'OAuthButton', 'SecureInputField', 'Select', 'Stepper', 'Switch']) {
    App['create' + kind] = (info) => App['createDUI' + kind](info);
  }

  // handle -> { form, sections (fetched once; trackers hit the network in
  // `sections()`), rows: Map(rowId -> row) from the last render,
  // edits: Map(rowId -> value) for rows holding plain values }
  const forms = new Map();
  let nextForm = 1;
  const openForm = (form) => {
    if (!form || typeof form !== 'object') throw new Error('the extension returned no form');
    // A source menu is a single section; show it as a form without a submit.
    if (form.__dui === 'section') {
      const section = form;
      form = App.createDUIForm({ sections: async () => [section] });
    }
    const handle = nextForm++;
    forms.set(handle, { form, sections: null, rows: new Map(), edits: new Map() });
    return handle;
  };
  const formAt = (handle) => {
    const f = forms.get(Number(handle));
    if (!f) throw new Error('this form was closed; open it again');
    return f;
  };
  const rowAt = (f, id) => {
    const row = f.rows.get(String(id));
    if (!row) throw new Error(`the form has no row "${id}"`);
    return row;
  };
  const isBinding = (v) => v && typeof v === 'object' && v.__dui === 'binding';
  // Rows hold a binding or, in practice, often a plain value.
  const valueOf = async (f, row) => {
    if (f.edits.has(row.id)) return f.edits.get(row.id);
    return isBinding(row.value) ? row.value.get() : row.value;
  };
  const INPUTS = new Set(['select', 'stepper', 'switch', 'inputField', 'secureInputField']);
  const str = (v) => (v === undefined || v === null ? null : String(v));
  const num = (v) => (typeof v === 'number' && Number.isFinite(v) ? v : null);

  const renderRow = async (f, row) => {
    const id = String(row.id);
    const base = { id, label: str(row.label) ?? '' };
    switch (row.__dui) {
      case 'label':
      case 'multilineLabel':
      case 'link': {
        const value = await valueOf(f, row);
        const kind = row.__dui === 'multilineLabel' ? 'multiline_label' : row.__dui;
        return { kind, ...base, value: str(value) };
      }
      case 'header':
        return { kind: 'header', id, title: str(row.title) ?? '', subtitle: str(row.subtitle) || null, image_url: str(row.imageUrl) || null };
      case 'button':
      case 'navigationButton':
        return { kind: row.__dui === 'button' ? 'button' : 'navigation_button', ...base };
      case 'select': {
        const options = (row.options ?? []).map(String);
        const labels = await Promise.all(options.map(async (o) => {
          try { return typeof row.labelResolver === 'function' ? String(await row.labelResolver(o)) : o; }
          catch { return o; }
        }));
        const v = await valueOf(f, row);
        const value = (Array.isArray(v) ? v : v === undefined || v === null ? [] : [v]).map(String);
        return { kind: 'select', ...base, options: options.map((value, i) => ({ value, label: labels[i] })), multi: !!row.allowsMultiselect, value };
      }
      case 'stepper':
        return { kind: 'stepper', ...base, value: Number(await valueOf(f, row)) || 0, min: num(row.min), max: num(row.max), step: num(row.step) };
      case 'switch':
        return { kind: 'switch', ...base, value: !!(await valueOf(f, row)) };
      case 'inputField':
      case 'secureInputField':
        return { kind: 'input', ...base, secure: row.__dui === 'secureInputField', value: str(await valueOf(f, row)) ?? '' };
      case 'oAuthButton':
      case 'oauthButton': {
        const rt = row.responseType ?? {};
        return {
          kind: 'oauth', ...base,
          oauth: {
            authorize_endpoint: String(row.authorizeEndpoint ?? ''),
            client_id: String(row.clientId ?? ''),
            redirect_uri: str(row.redirectUri),
            scopes: Array.isArray(row.scopes) ? row.scopes.map(String) : [],
            response_type: {
              type: String(rt.type ?? 'token'),
              token_endpoint: str(rt.tokenEndpoint),
              pkce_code_length: num(rt.pkceCodeLength),
              pkce_code_method: str(rt.pkceCodeMethod),
              form_encode_grant: !!rt.formEncodeGrant,
            },
          },
        };
      }
      default:
        return { kind: 'unknown', ...base };
    }
  };

  // Rows are asked for again on every render, like Paperback reloading a
  // form after a change; sections only when `reload` is set.
  const renderForm = async (handle, reload = false) => {
    const f = formAt(handle);
    if (!f.sections || reload) {
      f.sections = (await f.form.sections()) ?? [];
      if (reload) f.edits.clear();
    }
    const sections = f.sections;
    const rows = new Map();
    const out = [];
    for (const section of sections) {
      if (!section || section.isHidden) continue;
      const list = (await section._rows()) ?? [];
      const views = [];
      for (const row of list) {
        if (!row || row.id === undefined) continue;
        rows.set(String(row.id), row);
        views.push(await renderRow(f, row));
      }
      out.push({ id: String(section.id ?? ''), header: str(section.header), footer: str(section.footer), rows: views });
    }
    f.rows = rows;
    return { handle: Number(handle), submittable: typeof f.form.onSubmit === 'function', sections: out };
  };

  const need = (m) => {
    if (typeof instance[m] !== 'function') throw new Error(`${sourceId} does not implement ${m}`);
    return instance[m].bind(instance);
  };
  const duiActions = {
    // Opens the source's settings/account menu.
    __sourceMenu: async () => renderForm(openForm(await need('getSourceMenu')())),
    __progressForm: async (mangaId) => renderForm(openForm(await need('getMangaProgressManagementForm')(String(mangaId)))),
    __duiRender: (handle, reload) => renderForm(handle, !!reload),
    __duiSet: async (handle, id, value) => {
      const f = formAt(handle);
      const row = rowAt(f, id);
      if (isBinding(row.value)) {
        await row.value.set(value);
        f.edits.delete(row.id);
      } else {
        f.edits.set(row.id, value);
      }
      return renderForm(handle);
    },
    __duiTap: async (handle, id) => {
      const f = formAt(handle);
      const row = rowAt(f, id);
      if (typeof row.onTap === 'function') await row.onTap();
      return renderForm(handle);
    },
    __duiOpen: async (handle, id) => {
      const row = rowAt(formAt(handle), id);
      return renderForm(openForm(row.form));
    },
    __duiOAuth: async (handle, id, args) => {
      const row = rowAt(formAt(handle), id);
      await row.successHandler(...(args ?? []));
      return renderForm(handle);
    },
    __duiSubmit: async (handle) => {
      const f = formAt(handle);
      if (typeof f.form.onSubmit !== 'function') return null;
      const values = {};
      for (const row of f.rows.values()) if (INPUTS.has(row.__dui)) values[row.id] = await valueOf(f, row);
      await f.form.onSubmit(values);
      return null;
    },
    __duiClose: (handle) => {
      forms.delete(Number(handle));
      return null;
    },
    // Runs the tracker's queue over `actions` (read actions from the host).
    // Returns which were discarded (done) and which should be retried.
    __processQueue: async (actions) => {
      const objects = (actions ?? []).map((a) => Object.freeze({
        mangaId: String(a.tracker_manga_id),
        sourceMangaId: String(a.source_manga_id),
        sourceChapterId: String(a.source_chapter_id),
        sourceId: String(a.source_id),
        chapterNumber: Number(a.chapter_number),
        volumeNumber: Number(a.volume_number ?? 0),
        readTime: new Date(a.read_at),
      }));
      const ids = new Map(objects.map((o, i) => [o, actions[i].id]));
      // Extensions may pass back a copy of the action; match it by content.
      const idOf = (o) => ids.get(o) ?? actions.find((a) => String(a.source_chapter_id) === String(o?.sourceChapterId)
        && String(a.tracker_manga_id) === String(o?.mangaId))?.id;
      const discarded = new Set();
      const retried = new Set();
      await need('processChapterReadActionQueue')({
        queuedChapterReadActions: async () => objects.slice(),
        discardChapterReadAction: async (o) => { const id = idOf(o); if (id !== undefined) { discarded.add(id); retried.delete(id); } },
        retryChapterReadAction: async (o) => { const id = idOf(o); if (id !== undefined && !discarded.has(id)) retried.add(id); },
      });
      return { discarded: [...discarded], retried: [...retried] };
    },
  };

  Object.defineProperty(g, 'App', { value: App, writable: false, configurable: false, enumerable: false });

  // ---- dispatcher (called from Rust) ------------------------------------------------
  const describeError = (e) => {
    if (e instanceof Error) return { name: e.name, message: String(e.message), stack: e.stack ? String(e.stack) : undefined };
    if (e === undefined) return { name: 'Error', message: 'rejected without a reason' };
    if (typeof e === 'object' && e !== null && 'message' in e) return { name: 'Error', message: String(e.message) };
    return { name: 'Error', message: String(e) };
  };

  let instance = null;
  let info = null;
  let sourceId = null;

  const searchRequest = (q = {}) => ({
    title: q.title ?? undefined,
    includedTags: q.includedTags ?? [],
    excludedTags: q.excludedTags ?? [],
    includeOperator: q.includeOperator ?? undefined,
    excludeOperator: q.excludeOperator ?? undefined,
    parameters: q.parameters ?? {},
  });
  const meta = (m) => (m === null ? undefined : m);

  const methods = {
    getMangaDetails: (id) => instance.getMangaDetails(id),
    getChapters: (id) => instance.getChapters(id),
    getChapterDetails: (mangaId, chapterId) => instance.getChapterDetails(mangaId, chapterId),
    getSearchResults: (query, metadata) => instance.getSearchResults(searchRequest(query), meta(metadata)),
    getSearchTags: () => (instance.getSearchTags ? instance.getSearchTags() : instance.getTags()),
    getSearchFields: () => instance.getSearchFields(),
    supportsTagExclusion: () => instance.supportsTagExclusion(),
    supportsSearchOperators: () => instance.supportsSearchOperators(),
    getViewMoreItems: (sectionId, metadata) => instance.getViewMoreItems(sectionId, meta(metadata)),
    getMangaShareUrl: (id) => instance.getMangaShareUrl(id),
    getCloudflareBypassRequest: async () => (instance.getCloudflareBypassRequestAsync
      ? instance.getCloudflareBypassRequestAsync()
      : instance.getCloudflareBypassRequest()),
    getMangaProgress: (id) => instance.getMangaProgress(id),
  };

  const KNOWN = ['getMangaDetails', 'getChapters', 'getChapterDetails', 'getSearchResults', 'getSearchTags', 'getTags',
    'getSearchFields', 'supportsTagExclusion', 'supportsSearchOperators', 'getHomePageSections', 'getViewMoreItems',
    'getMangaShareUrl', 'getCloudflareBypassRequest', 'getCloudflareBypassRequestAsync', 'getSourceMenu',
    'getMangaProgress', 'getMangaProgressManagementForm', 'processChapterReadActionQueue'];

  const v08 = {
    // Finds the source class in `this.Sources` and instantiates it.
    // Returns JSON: { id, info, methods }.
    load(preferredId) {
      const S = g.Sources;
      if (!S || (typeof S !== 'object' && typeof S !== 'function')) throw new Error('bundle did not define `Sources`');
      const candidates = Object.keys(S).filter((k) => typeof S[k] === 'function' && S[k + 'Info'] && typeof S[k + 'Info'] === 'object');
      let id = preferredId && candidates.includes(preferredId) ? preferredId : candidates[0];
      if (!id) throw new Error(`no source class with a matching <Id>Info export (exports: ${Object.keys(S).join(', ')})`);
      if (preferredId && id !== preferredId) throw new Error(`bundle exports ${candidates.join(', ')}, not ${preferredId}`);
      sourceId = id;
      info = S[id + 'Info'];
      instance = new S[id]();
      const available = KNOWN.filter((m) => typeof instance[m] === 'function');
      return JSON.stringify({ id, info, methods: available });
    },

    call(callId, method, argsJson) {
      Promise.resolve().then(() => {
        if (!instance) throw new Error('source is not loaded');
        const args = JSON.parse(argsJson);
        if (method === '__prepareImage') return prepareImage(String(args[0]));
        if (Object.prototype.hasOwnProperty.call(duiActions, method)) return duiActions[method](...args);
        if (method === 'getHomePageSections') {
          return instance.getHomePageSections((section) => {
            try { native.emit(callId, JSON.stringify(section)); }
            catch (e) { console.error('dropping home section that failed to serialize: ' + describeError(e).message); }
          }).then(() => null);
        }
        const has = (m) => typeof instance[m] === 'function';
        const implemented = method === 'getSearchTags' ? has('getSearchTags') || has('getTags')
          : method === 'getCloudflareBypassRequest' ? has('getCloudflareBypassRequestAsync') || has('getCloudflareBypassRequest')
            : has(method);
        if (!implemented) throw new Error(`${sourceId} does not implement ${method}`);
        // Known methods get their arguments normalised; anything else the
        // source defines is called as-is.
        const fn = methods[method];
        return fn ? fn(...args) : instance[method](...args);
      }).then(
        (value) => {
          let json;
          try { json = JSON.stringify(value === undefined ? null : value); }
          catch (e) { native.settle(callId, false, JSON.stringify(describeError(e))); return; }
          native.settle(callId, true, json);
        },
        (error) => native.settle(callId, false, JSON.stringify(describeError(error))),
      );
    },
  };
  Object.defineProperty(g, '__st_v08', { value: v08, enumerable: false });
})(globalThis);
