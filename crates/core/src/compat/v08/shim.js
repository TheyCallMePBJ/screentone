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
  // Rows keep their callbacks; the handle registry that renders and drives them
  // arrives with the tracker work (Milestone 2). Until then they are plain objects
  // tagged with their kind.
  const dui = (kind) => (info = {}) => Object.assign({ __dui: kind }, info);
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
  App.createDUISection = (info = {}) => Object.assign({ __dui: 'section', isHidden: false }, info, {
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
