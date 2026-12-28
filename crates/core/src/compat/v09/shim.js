// Paperback 0.9 (`@paperback/types` 1.0.0) host shim.
//
// Defines the `Application` namespace the bundles call into, and `__st_v09`,
// the dispatcher Rust uses to call the extension. Unlike the 0.8 shim, this
// one converts results to screentone's neutral shapes itself (see
// `crate::source`), so Rust deserialises them directly.
//
// The helpers a 0.9 extension uses (BasicRateLimiter, CookieStorageInterceptor,
// the form classes, Section, LabelRow, …) are bundled into the extension from
// `@paperback/types`; only `Application` comes from the host.
//
// Native hooks (installed from Rust, hidden at the end):
//   __st_register_rm(requestsPerSecond, requestTimeoutMs) -> manager id
//   __st_fetch(managerId, requestJson, retries) -> Promise<JSON: response, or { error }>
//   __st_user_agent() -> string
//   __st_state(op, scope, key, valueJson) -> valueJson | undefined
//        op: 'get' | 'set' | 'delete' | 'clear'; scope: 'state' | 'keychain'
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
    sleep: g.__st_env.sleep,
  };
  for (const k of ['__st_register_rm', '__st_fetch', '__st_user_agent', '__st_state', '__st_settle', '__st_emit']) delete g[k];

  // 0.9 extensions rate-limit themselves (BasicRateLimiter), so the host's
  // manager only sets the timeout.
  const manager = native.registerRm(0, 30000);

  // ---- bytes ------------------------------------------------------------------
  const toBytes = (buf) => {
    if (buf instanceof Uint8Array) return buf;
    if (ArrayBuffer.isView(buf)) return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
    return new Uint8Array(buf ?? []);
  };
  // Response bodies arrive as text; remember it so decoding the buffer back
  // (what every source does next) is free.
  const texts = new WeakMap();
  const latin1 = (bytes) => {
    let s = '';
    for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
    return s;
  };
  const b64encode = (bytes) => btoa(latin1(bytes));
  const b64decode = (s) => {
    const bin = atob(String(s));
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
  };
  const utf8Bytes = (s) => new TextEncoder().encode(String(s));
  // The string, if the bytes are valid UTF-8.
  const strictUtf8 = (bytes) => {
    try { return decodeURIComponent(escape(latin1(bytes))); } catch (_) { return undefined; }
  };
  const bufferOf = (bytes) => (bytes.byteOffset === 0 && bytes.byteLength === bytes.buffer.byteLength
    ? bytes.buffer : bytes.slice().buffer);

  // ---- MD5 (RFC 1321) ------------------------------------------------------------
  const md5 = (bytes) => {
    const K = new Int32Array(64);
    for (let i = 0; i < 64; i++) K[i] = Math.floor(Math.abs(Math.sin(i + 1)) * 2 ** 32) | 0;
    const S = [7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21];
    const len = bytes.length;
    const padded = new Uint8Array(((len + 8) >> 6) * 64 + 64);
    padded.set(bytes);
    padded[len] = 0x80;
    const bits = len * 8;
    const view = new DataView(padded.buffer);
    view.setUint32(padded.length - 8, bits >>> 0, true);
    view.setUint32(padded.length - 4, Math.floor(bits / 2 ** 32), true);
    let a0 = 0x67452301, b0 = 0xefcdab89 | 0, c0 = 0x98badcfe | 0, d0 = 0x10325476;
    const M = new Int32Array(16);
    for (let off = 0; off < padded.length; off += 64) {
      for (let i = 0; i < 16; i++) M[i] = view.getInt32(off + i * 4, true);
      let a = a0, b = b0, c = c0, d = d0;
      for (let i = 0; i < 64; i++) {
        let f, gi;
        if (i < 16) { f = (b & c) | (~b & d); gi = i; }
        else if (i < 32) { f = (d & b) | (~d & c); gi = (5 * i + 1) % 16; }
        else if (i < 48) { f = b ^ c ^ d; gi = (3 * i + 5) % 16; }
        else { f = c ^ (b | ~d); gi = (7 * i) % 16; }
        const s = S[(i >> 4) * 4 + (i % 4)];
        const sum = (a + f + K[i] + M[gi]) | 0;
        a = d; d = c; c = b;
        b = (b + ((sum << s) | (sum >>> (32 - s)))) | 0;
      }
      a0 = (a0 + a) | 0; b0 = (b0 + b) | 0; c0 = (c0 + c) | 0; d0 = (d0 + d) | 0;
    }
    const out = new DataView(new ArrayBuffer(16));
    [a0, b0, c0, d0].forEach((v, i) => out.setInt32(i * 4, v, true));
    let hex = '';
    for (let i = 0; i < 16; i++) hex += out.getUint8(i).toString(16).padStart(2, '0');
    return hex;
  };

  // ---- HTML entities ---------------------------------------------------------------
  const ENTITIES = {
    amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: '\u00a0', hellip: '…', mdash: '—', ndash: '–',
    lsquo: '‘', rsquo: '’', ldquo: '“', rdquo: '”', laquo: '«', raquo: '»', middot: '·', bull: '•',
    copy: '©', reg: '®', trade: '™', deg: '°', times: '×', divide: '÷', euro: '€', pound: '£', yen: '¥',
    cent: '¢', sect: '§', para: '¶', iexcl: '¡', iquest: '¿', shy: '\u00ad', zwj: '\u200d', zwnj: '\u200c',
  };
  const decodeHTMLEntities = (str) => String(str ?? '').replace(/&(#x[0-9a-f]+|#[0-9]+|[a-z][a-z0-9]*);/gi, (m, e) => {
    if (e[0] === '#') {
      const code = e[1] === 'x' || e[1] === 'X' ? parseInt(e.slice(2), 16) : parseInt(e.slice(1), 10);
      return Number.isFinite(code) && code >= 0 && code <= 0x10ffff ? String.fromCodePoint(code) : m;
    }
    return ENTITIES[e] ?? ENTITIES[e.toLowerCase()] ?? m;
  });

  // ---- state -----------------------------------------------------------------------
  // Values keep their `Date`s (CookieStorageInterceptor reads cookie expiry
  // dates back with `.getTime()`), so dates are stored tagged.
  const DATE = '__st_date';
  const encodeState = (value) => JSON.stringify(value, function (key, v) {
    const raw = this[key];
    return raw instanceof Date ? { [DATE]: raw.getTime() } : v;
  });
  const decodeState = (json) => JSON.parse(json, (_, v) => (
    v && typeof v === 'object' && !Array.isArray(v) && typeof v[DATE] === 'number' && Object.keys(v).length === 1
      ? new Date(v[DATE]) : v));
  const getState = (scope, key) => {
    const json = native.state('get', scope, String(key), undefined);
    if (json === undefined || json === null) return undefined;
    try { return decodeState(json); } catch (_) { return undefined; }
  };
  const setState = (scope, value, key) => {
    const json = value === undefined ? undefined : encodeState(value);
    if (json === undefined) native.state('delete', scope, String(key), undefined);
    else native.state('set', scope, String(key), json);
  };

  // ---- selectors ----------------------------------------------------------------------
  // Paperback passes callbacks across its bridge by name. Here everything is
  // in one context, so a selector is a function that calls `obj[key]` at the
  // time it's called (closureSelector replaces that member on every render).
  const named = new Map();
  const Selector = (obj, key) => {
    if (obj === null || (typeof obj !== 'object' && typeof obj !== 'function')) {
      throw new TypeError(`Application.Selector: expected an object for "${String(key)}"`);
    }
    return (...args) => {
      const fn = obj[key];
      if (typeof fn !== 'function') throw new TypeError(`selector "${String(key)}" is not a function`);
      return fn.apply(obj, args);
    };
  };
  const resolve = (selector) => {
    if (typeof selector === 'function') return selector;
    if (typeof selector === 'string' && named.has(selector)) return named.get(selector);
    throw new Error(`unknown selector ${String(selector)}`);
  };
  const SelectorRegistry = Object.freeze({
    registerSelector(id, obj, key) { named.set(String(id), Selector(obj, key)); },
    unregisterSelector(id) { named.delete(String(id)); },
    selector(id) { return resolve(id); },
  });

  // ---- requests -------------------------------------------------------------------------
  const interceptors = new Map(); // id -> { request, response }

  const normalizeRequest = (r) => {
    if (!r || typeof r.url !== 'string') throw new TypeError('scheduleRequest: request.url must be a string');
    return Object.assign({}, r, {
      method: String(r.method ?? 'GET').toUpperCase(),
      headers: Object.assign({}, r.headers ?? {}),
      cookies: Object.assign({}, r.cookies ?? {}),
    });
  };
  const interceptRequest = async (request) => {
    let req = request;
    for (const i of [...interceptors.values()]) {
      const next = await resolve(i.request)(req);
      if (next && typeof next === 'object') req = next;
    }
    return req;
  };
  const toWire = (req) => {
    const headers = {};
    for (const [k, v] of Object.entries(req.headers ?? {})) if (v !== undefined && v !== null) headers[String(k).toLowerCase()] = String(v);
    let body = null;
    const b = req.body;
    if (b !== undefined && b !== null) {
      if (typeof b === 'string') body = b;
      else if (b instanceof ArrayBuffer || ArrayBuffer.isView(b)) body = { base64: b64encode(toBytes(b)) };
      else {
        body = JSON.stringify(b);
        if (!headers['content-type']) headers['content-type'] = 'application/json';
      }
    }
    const cookies = Object.entries(req.cookies ?? {}).map(([name, value]) => ({ name: String(name), value: String(value) }));
    return { url: String(req.url), method: String(req.method ?? 'GET').toUpperCase(), headers, body, cookies };
  };
  const hostOf = (url) => { try { return new URL(url).hostname; } catch (_) { return ''; } };
  // `Set-Cookie` headers arrive joined with newlines.
  const parseCookies = (header, url) => {
    if (!header) return [];
    const out = [];
    for (const line of String(header).split('\n')) {
      const [pair, ...attrs] = line.split(';');
      const eq = pair.indexOf('=');
      if (eq <= 0) continue;
      const cookie = { name: pair.slice(0, eq).trim(), value: pair.slice(eq + 1).trim(), domain: hostOf(url), path: '/' };
      let maxAge;
      for (const attr of attrs) {
        const i = attr.indexOf('=');
        const k = (i < 0 ? attr : attr.slice(0, i)).trim().toLowerCase();
        const v = i < 0 ? '' : attr.slice(i + 1).trim();
        if (k === 'domain' && v) cookie.domain = v.replace(/^\./, '');
        else if (k === 'path' && v) cookie.path = v;
        else if (k === 'expires') { const d = new Date(v); if (!Number.isNaN(d.getTime())) cookie.expires = d; }
        else if (k === 'max-age' && v) maxAge = Number(v);
      }
      if (Number.isFinite(maxAge)) cookie.expires = new Date(Date.now() + maxAge * 1000);
      out.push(cookie);
    }
    return out;
  };
  const scheduleRequest = async (request) => {
    const req = await interceptRequest(normalizeRequest(request));
    const raw = JSON.parse(await native.fetch(manager, JSON.stringify(toWire(req)), 0));
    if (raw.error) throw new Error(raw.error);
    let data;
    if (raw.base64 !== undefined && raw.base64 !== null) data = bufferOf(b64decode(raw.base64));
    else {
      data = bufferOf(utf8Bytes(raw.data ?? ''));
      texts.set(data, raw.data ?? '');
    }
    const headers = raw.headers ?? {};
    const response = Object.freeze({
      url: String(raw.url ?? req.url),
      status: raw.status,
      headers,
      mimeType: headers['content-type'] ? String(headers['content-type']).split(';')[0].trim() : undefined,
      cookies: parseCookies(headers['set-cookie'], raw.url ?? req.url),
    });
    for (const i of [...interceptors.values()]) {
      const next = await resolve(i.response)(req, response, data);
      if (next !== undefined && next !== null) data = next;
    }
    return [response, data];
  };

  // Pages and covers go through the extension's request interceptors too
  // (referer, cookies, user agent), like they do in Paperback.
  const prepareImage = async (url) => {
    const req = await interceptRequest(normalizeRequest({ url, method: 'GET' }));
    return { manager, request: toWire(req) };
  };

  // ---- Application --------------------------------------------------------------------
  const discoverRegistry = new Map(); // id -> { section, selector }
  const unsupported = (name) => () => { throw new Error(`Application.${name} is not supported by screentone yet`); };
  const logArgs = (level) => (messages) => console[level](...(Array.isArray(messages) ? messages : [messages]));

  const Application = {
    isResourceLimited: false,
    filterAdultTitles: false,
    filterMatureTitles: false,
    decodeHTMLEntities,
    sleep: (seconds) => native.sleep(Math.max(0, Number(seconds) || 0) * 1000),
    registerDiscoverSection(section, selector) {
      discoverRegistry.set(String(section.id), { section, selector });
    },
    unregisterDiscoverSection(id) { discoverRegistry.delete(String(id)); },
    registeredDiscoverSections: () => [...discoverRegistry.values()].map((r) => r.section),
    invalidateDiscoverSections() { discoverRegistry.clear(); sectionsById.clear(); },
    registerInterceptor(id, request, response) { interceptors.set(String(id), { request, response }); },
    unregisterInterceptor(id) { interceptors.delete(String(id)); },
    // Redirects are followed by the host's HTTP client.
    setRedirectHandler() {},
    getDefaultUserAgent: async () => native.userAgent(),
    scheduleRequest,
    arrayBufferToUTF8String(buffer) {
      if (texts.has(buffer)) return texts.get(buffer);
      return new TextDecoder().decode(toBytes(buffer));
    },
    arrayBufferToASCIIString: (buffer) => latin1(toBytes(buffer)),
    arrayBufferToUTF16String(buffer) {
      const bytes = toBytes(buffer);
      const units = new Uint16Array(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + (bytes.byteLength & ~1)));
      let s = '';
      for (let i = 0; i < units.length; i += 0x8000) s += String.fromCharCode.apply(null, units.subarray(i, i + 0x8000));
      return s;
    },
    base64Encode: (value) => b64encode(typeof value === 'string' ? utf8Bytes(value) : toBytes(value)),
    base64Decode(value) {
      const bytes = b64decode(typeof value === 'string' ? value : latin1(toBytes(value)));
      return strictUtf8(bytes) ?? bufferOf(bytes);
    },
    crypto_md5Hash: (value) => md5(typeof value === 'string' ? utf8Bytes(value) : toBytes(value)),
    getSecureState: (key) => getState('keychain', key),
    setSecureState: (value, key) => setState('keychain', value, key),
    getState: (key) => getState('state', key),
    setState: (value, key) => setState('state', value, key),
    resetAllState() { native.state('clear', 'state', '', undefined); },
    executeInWebView: unsupported('executeInWebView'),
    SelectorRegistry,
    Selector,
    // Forms call this from `reloadForm()`. Every action renders the form
    // again anyway.
    formDidChange() {},
    console_log: logArgs('log'),
    console_warn: logArgs('warn'),
    console_error: logArgs('error'),
  };
  for (const name of ['crypto_getRandomValues', 'crypto_digest', 'crypto_encrypt', 'crypto_decrypt', 'crypto_sign',
    'crypto_verify', 'crypto_generateKey', 'crypto_importKey', 'crypto_exportKey', 'crypto_deriveKey', 'crypto_deriveBits']) {
    Application[name] = unsupported(name);
  }
  Object.defineProperty(g, 'Application', { value: Object.freeze(Application), writable: false, configurable: false, enumerable: false });

  // ---- converting to neutral shapes -------------------------------------------------------
  const str = (v) => (v === undefined || v === null ? null : String(v));
  const text = (v) => str(v) ?? '';
  const num = (v) => { const n = typeof v === 'string' ? Number(v.trim()) : v; return typeof n === 'number' && Number.isFinite(n) ? n : null; };
  const isoDate = (v) => {
    if (v === undefined || v === null || v === '') return null;
    const d = v instanceof Date ? v : new Date(v);
    return Number.isNaN(d.getTime()) ? null : d.toISOString();
  };
  const tile = (item) => ({
    id: text(item.mangaId),
    title: text(item.title),
    image: text(item.imageUrl),
    subtitle: str(item.subtitle ?? item.supertitle) || null,
  });
  const page = (paged) => ({
    items: (paged?.items ?? []).filter((i) => i && i.mangaId !== undefined).map(tile),
    next: paged?.metadata === undefined ? null : paged.metadata,
  });
  const manga = (id, sm) => {
    const info = sm?.mangaInfo ?? {};
    const titles = [info.primaryTitle, ...(info.secondaryTitles ?? [])].map(str).filter((t) => t);
    return {
      id: String(id),
      titles,
      image: text(info.thumbnailUrl),
      author: str(info.author) || null,
      artist: str(info.artist) || null,
      description: text(info.synopsis),
      status: text(info.status),
      adult: String(info.contentRating ?? '').toUpperCase() === 'ADULT',
      rating: num(info.rating),
      banner: str(info.bannerUrl) || null,
      covers: (info.artworkUrls ?? []).map(str).filter((u) => u),
      tags: (info.tagGroups ?? []).filter((s) => s).map((s) => ({
        id: text(s.id),
        label: text(s.title),
        tags: (s.tags ?? []).filter((t) => t).map((t) => ({ id: text(t.id), label: text(t.title) })),
      })),
    };
  };
  const chapter = (c) => ({
    id: text(c.chapterId),
    name: text(c.title),
    number: num(c.chapNum) ?? 0,
    volume: num(c.volume),
    group: str(c.version) || null,
    language: str(c.langCode) || null,
    published: isoDate(c.publishDate ?? c.creationDate),
    sorting_index: num(c.sortingIndex),
  });

  // Paperback passes the stored title and chapter objects; the host only has
  // ids. Keep the latest ones the extension returned, and build stand-ins
  // for the rest (sources mostly read just the ids).
  const remember = (map, key, value, limit) => {
    map.delete(key);
    map.set(key, value);
    if (map.size > limit) map.delete(map.keys().next().value);
  };
  const detailsById = new Map();
  const chaptersById = new Map(); // manga id -> Map(chapter id -> chapter)
  const sourceManga = (id) => detailsById.get(String(id)) ?? {
    mangaId: String(id),
    mangaInfo: { primaryTitle: '', secondaryTitles: [], thumbnailUrl: '', synopsis: '', contentRating: 'SAFE' },
  };
  const chapterObject = (mangaId, chapterId) => chaptersById.get(String(mangaId))?.get(String(chapterId)) ?? {
    chapterId: String(chapterId),
    sourceManga: sourceManga(mangaId),
    langCode: '',
    chapNum: 0,
  };
  const fetchDetails = async (id) => {
    const sm = await instance.getMangaDetails(String(id));
    if (!sm || typeof sm !== 'object') throw new Error(`${sourceId} returned no details for ${id}`);
    remember(detailsById, String(id), sm, 200);
    return sm;
  };

  // ---- discover sections --------------------------------------------------------------------
  const LAYOUTS = { 0: 'featured', 1: 'singleRowNormal', 2: 'singleRowLarge', 3: 'singleRowNormal' };
  const GENRES = 4;
  const sectionsById = new Map();
  const discoverSections = async () => {
    const list = discoverRegistry.size
      ? [...discoverRegistry.values()].map((r) => r.section)
      : (await instance.getDiscoverSections()) ?? [];
    sectionsById.clear();
    for (const s of list) if (s && s.id !== undefined) sectionsById.set(String(s.id), s);
    return list.filter((s) => s && s.id !== undefined && s.type !== GENRES);
  };
  const sectionItems = (section, metadata) => {
    const registered = discoverRegistry.get(String(section.id));
    if (registered && registered.selector) return resolve(registered.selector)(section, metadata);
    return instance.getDiscoverSectionItems(section, metadata);
  };
  const homeSection = (s, paged) => ({
    id: String(s.id),
    title: text(s.title),
    layout: LAYOUTS[s.type] ?? 'singleRowNormal',
    items: page(paged).items,
    has_more: paged?.metadata !== undefined && paged?.metadata !== null,
  });
  const homeSections = async (callId) => {
    const emit = (section) => native.emit(callId, JSON.stringify(section));
    const list = await discoverSections();
    for (const s of list) emit(homeSection(s, { items: [] }));
    const errors = [];
    await Promise.all(list.map(async (s) => {
      try {
        emit(homeSection(s, await sectionItems(s, undefined)));
      } catch (e) {
        errors.push(e);
        console.error(`section ${s.id} failed: ${describeError(e).message}`);
      }
    }));
    // A section that fails is left empty, unless they all failed.
    if (list.length && errors.length === list.length) throw errors[0];
    return null;
  };
  const viewMore = async (sectionId, metadata) => {
    if (!sectionsById.has(String(sectionId))) await discoverSections();
    const section = sectionsById.get(String(sectionId));
    if (!section) throw new Error(`${sourceId} has no section "${sectionId}"`);
    return page(await sectionItems(section, metadata ?? undefined));
  };

  // ---- forms ----------------------------------------------------------------------------------
  // A form is a live object in here; Rust and the UI get renderings of it and
  // act on rows by form handle + row id. Rows call back into the extension
  // straight away, and the form is rendered again from `getSections()`.
  const forms = new Map(); // handle -> { form, rows: Map(id -> row), submitted }
  let nextForm = 1;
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
  const symbolText = (symbol) => {
    const s = String(symbol);
    if (s.startsWith('checkmark')) return '✓';
    if (s.startsWith('xmark')) return '✕';
    if (s.startsWith('exclamationmark')) return '!';
    return '•';
  };
  const labelValue = (value) => {
    if (value === undefined || value === null) return null;
    if (typeof value !== 'object') return String(value);
    if ('text' in value) return str(value.text);
    if ('symbol' in value) return symbolText(value.symbol);
    return null;
  };
  const renderRow = (row, id) => {
    const label = text(row.title);
    const subtitle = str(row.subtitle) || null;
    const disabled = !!row.isDisabled;
    switch (row.type) {
      case 'labelRow':
        return { kind: 'label', id, label, value: labelValue(row.value), subtitle, selectable: !!row.onSelect && !disabled };
      case 'inputRow':
        return { kind: 'input', id, label, secure: !!row.isSecureEntry, value: text(row.value) };
      case 'stepperRow':
        return {
          kind: 'stepper', id, label, subtitle, value: num(row.value) ?? 0,
          min: num(row.minValue), max: num(row.maxValue), step: num(row.stepValue),
        };
      case 'toggleRow':
        return { kind: 'switch', id, label, subtitle, value: !!row.value };
      case 'buttonRow':
        return disabled ? { kind: 'label', id, label, value: null, subtitle: null, selectable: false } : { kind: 'button', id, label };
      case 'navigationRow':
        return disabled
          ? { kind: 'label', id, label, value: str(row.value), subtitle, selectable: false }
          : { kind: 'navigation_button', id, label, value: str(row.value) || null, subtitle };
      case 'menuRow':
        return {
          kind: 'select', id, label,
          options: (row.items ?? []).map((o) => ({ value: text(o.id), label: text(o.title) })),
          multi: false,
          value: row.value === undefined || row.value === null ? [] : [String(row.value)],
        };
      case 'oauthButtonRow': {
        const rt = row.responseType ?? {};
        return {
          kind: 'oauth', id, label, subtitle,
          oauth: {
            authorize_endpoint: text(row.authorizeEndpoint),
            client_id: text(row.clientId),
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
        return { kind: 'unknown', id, label };
    }
  };
  const renderForm = async (handle) => {
    const f = formAt(handle);
    const sections = (await f.form.getSections()) ?? [];
    const rows = new Map();
    const out = [];
    for (const [index, section] of sections.entries()) {
      if (!section || section.isHidden) continue;
      const sectionId = str(section.id) ?? String(index);
      const views = [];
      for (const row of section.items ?? []) {
        if (!row || row.isHidden || row.id === undefined || row.id === null) continue;
        // Row ids are only unique within a section.
        let id = String(row.id);
        if (rows.has(id)) id = `${sectionId}/${row.id}`;
        for (let n = 2; rows.has(id); n++) id = `${sectionId}/${row.id}#${n}`;
        rows.set(id, row);
        views.push(renderRow(row, id));
      }
      out.push({ id: sectionId, header: str(section.header), footer: str(section.footer), rows: views });
    }
    f.rows = rows;
    return { handle: Number(handle), submittable: f.form.requiresExplicitSubmission === true, sections: out };
  };
  const openForm = async (form) => {
    if (!form || typeof form.getSections !== 'function') throw new Error('the extension returned no form');
    const handle = nextForm++;
    // Form.reloadForm() looks for this.
    Object.defineProperty(form, '__underlying_formId', { value: handle, configurable: true, writable: true, enumerable: false });
    forms.set(handle, { form, rows: new Map(), submitted: false });
    if (typeof form.formWillAppear === 'function') await form.formWillAppear();
    const view = await renderForm(handle);
    if (typeof form.formDidAppear === 'function') await form.formDidAppear();
    return view;
  };
  const SET = {
    inputRow: (row, v) => resolve(row.onValueChange)(v === undefined || v === null ? '' : String(v)),
    stepperRow: (row, v) => resolve(row.onValueChange)(Number(v) || 0),
    toggleRow: (row, v) => resolve(row.onValueChange)(!!v),
    menuRow: (row, v) => resolve(row.onSelect)(String(Array.isArray(v) ? v[0] : v)),
  };
  const formActions = {
    __sourceMenu: async () => openForm(await need('getSettingsForm')()),
    __progressForm: async (mangaId) => openForm(await need('getMangaProgressManagementForm')(sourceManga(mangaId))),
    __duiRender: (handle) => renderForm(handle),
    __duiSet: async (handle, id, value) => {
      const f = formAt(handle);
      const row = rowAt(f, id);
      const set = SET[row.type];
      if (!set) throw new Error(`the row "${id}" can't be changed`);
      await set(row, value);
      return renderForm(handle);
    },
    __duiTap: async (handle, id) => {
      const f = formAt(handle);
      const row = rowAt(f, id);
      if (!row.onSelect || row.isDisabled) throw new Error(`the row "${id}" can't be tapped`);
      await resolve(row.onSelect)();
      return renderForm(handle);
    },
    __duiOpen: async (handle, id) => {
      const row = rowAt(formAt(handle), id);
      if (row.type !== 'navigationRow') throw new Error(`the row "${id}" doesn't open a form`);
      return openForm(row.form);
    },
    __duiOAuth: async (handle, id, tokens) => {
      const f = formAt(handle);
      await resolve(rowAt(f, id).onSuccess)(...(tokens ?? []));
      return renderForm(handle);
    },
    __duiSubmit: async (handle) => {
      const f = formAt(handle);
      if (typeof f.form.formDidSubmit === 'function') await f.form.formDidSubmit();
      f.submitted = true;
      return null;
    },
    __duiClose: async (handle) => {
      const f = forms.get(Number(handle));
      if (!f) return null;
      forms.delete(Number(handle));
      try {
        if (!f.submitted && typeof f.form.formDidCancel === 'function') await f.form.formDidCancel();
        if (typeof f.form.formWillDisappear === 'function') await f.form.formWillDisappear();
        if (typeof f.form.formDidDisappear === 'function') await f.form.formDidDisappear();
      } catch (e) {
        console.warn(`closing a form failed: ${describeError(e).message}`);
      }
      return null;
    },
  };

  // ---- dispatcher (called from Rust) ---------------------------------------------------------
  const plainRequest = (r) => (r && typeof r === 'object' && typeof r.url === 'string'
    ? { url: r.url, method: String(r.method ?? 'GET').toUpperCase(), headers: Object.assign({}, r.headers ?? {}) }
    : undefined);
  const describeError = (e) => {
    const base = e instanceof Error
      ? { name: e.name, message: String(e.message), stack: e.stack ? String(e.stack) : undefined }
      : e === undefined ? { name: 'Error', message: 'rejected without a reason' }
        : typeof e === 'object' && e !== null && 'message' in e ? { name: 'Error', message: String(e.message) }
          : { name: 'Error', message: String(e) };
    if (e && typeof e === 'object' && e.type === 'cloudflareError') base.cloudflare = plainRequest(e.resolutionRequest) ?? null;
    return base;
  };

  let instance = null;
  let sourceId = null;
  const need = (m) => {
    if (typeof instance[m] !== 'function') throw new Error(`${sourceId} does not implement ${m}`);
    return instance[m].bind(instance);
  };

  const methods = {
    __initialise: async () => { if (typeof instance.initialise === 'function') await instance.initialise(); return null; },
    getMangaDetails: async (id) => manga(id, await fetchDetails(id)),
    getChapters: async (id) => {
      const list = (await need('getChapters')(sourceManga(id), undefined)) ?? [];
      const byId = new Map();
      for (const c of list) if (c && c.chapterId !== undefined) byId.set(String(c.chapterId), c);
      remember(chaptersById, String(id), byId, 50);
      return list.filter((c) => c && c.chapterId !== undefined).map(chapter);
    },
    getChapterDetails: async (mangaId, chapterId) => {
      const details = await need('getChapterDetails')(chapterObject(mangaId, chapterId));
      const type = details?.type ?? 'images';
      if (type !== 'images') throw new Error(`${type === 'html' ? 'Novel' : 'File'} chapters aren't supported yet`);
      return (details.pages ?? []).map(str).filter((p) => p);
    },
    getSearchResults: async (query, metadata) => page(await need('getSearchResults')(
      { title: text(query?.title), metadata: undefined },
      metadata === null ? undefined : metadata,
      undefined,
    )),
    getViewMoreItems: (sectionId, metadata) => viewMore(sectionId, metadata),
    __shareUrl: async (id) => str((detailsById.get(String(id)) ?? (await fetchDetails(id)))?.mangaInfo?.shareUrl) || null,
    cloudflareBypassCompleted: async (request, cookies) => {
      const list = (cookies ?? []).map((c) => ({
        name: String(c.name),
        value: String(c.value),
        domain: String(c.domain),
        path: c.path ?? undefined,
        expires: typeof c.expires === 'number' ? new Date(c.expires) : undefined,
      }));
      if (typeof instance.cloudflareBypassCompleted === 'function') await instance.cloudflareBypassCompleted(request, list, {});
      else if (typeof instance.saveCloudflareBypassCookies === 'function') await instance.saveCloudflareBypassCookies(list);
      return null;
    },
    getMangaProgress: async (id) => {
      const p = await need('getMangaProgress')(sourceManga(id));
      if (!p) return null;
      return {
        last_read_chapter: num(p.lastReadChapter?.chapNum) ?? 0,
        last_read_volume: num(p.lastReadChapter?.volume),
        list: null,
        last_read_at: isoDate(p.lastReadTime),
        rating: num(p.userRating),
      };
    },
    // Runs the tracker's queue over `actions` (read actions from the host).
    __processQueue: async (actions) => {
      const list = (actions ?? []).map((a) => Object.freeze({
        id: String(a.id),
        sourceManga: sourceManga(a.tracker_manga_id),
        chapterId: String(a.source_chapter_id),
        chapterSourceId: String(a.source_id),
        chapterMangaId: String(a.source_manga_id),
        chapterNum: Number(a.chapter_number),
        chapterVolume: a.volume_number === null || a.volume_number === undefined ? undefined : Number(a.volume_number),
        creationDate: new Date(a.read_at),
        errorCount: 0,
      }));
      const known = new Map((actions ?? []).map((a) => [String(a.id), a.id]));
      const ids = (items) => [...new Set((items ?? []).map(String))].filter((id) => known.has(id)).map((id) => known.get(id));
      const result = (await need('processChapterReadActionQueue')(list)) ?? {};
      const discarded = ids(result.successfulItems);
      const retried = ids(result.failedItems).filter((id) => !discarded.includes(id));
      return { discarded, retried };
    },
  };

  const KNOWN = ['initialise', 'getMangaDetails', 'getChapters', 'getChapterDetails', 'processTitlesForUpdates',
    'getSearchResults', 'getSortingOptions', 'getAdvancedSearchForm', 'getDiscoverSections', 'getDiscoverSectionItems',
    'getSettingsForm', 'cloudflareBypassCompleted', 'saveCloudflareBypassCookies', 'getMangaProgress',
    'getMangaProgressManagementForm', 'processChapterReadActionQueue', 'getManagedCollections'];

  const v09 = {
    // Finds the extension instance among the bundle's exports (`source.<Id>`).
    // Returns JSON: { id, methods }.
    load(preferredId) {
      const exports = g.source;
      if (!exports || (typeof exports !== 'object' && typeof exports !== 'function')) throw new Error('bundle did not define `source`');
      const isExtension = (v) => v !== null && typeof v === 'object' && typeof v.getMangaDetails === 'function';
      const candidates = Object.keys(exports).filter((k) => isExtension(exports[k]));
      const id = preferredId && candidates.includes(preferredId) ? preferredId : candidates[0];
      if (!id) throw new Error(`no extension instance among the exports (${Object.keys(exports).join(', ')})`);
      if (preferredId && id !== preferredId) throw new Error(`bundle exports ${candidates.join(', ')}, not ${preferredId}`);
      sourceId = id;
      instance = exports[id];
      return JSON.stringify({ id, methods: KNOWN.filter((m) => typeof instance[m] === 'function') });
    },

    call(callId, method, argsJson) {
      Promise.resolve().then(() => {
        if (!instance) throw new Error('source is not loaded');
        const args = JSON.parse(argsJson);
        if (method === '__prepareImage') return prepareImage(String(args[0]));
        if (method === 'getHomePageSections') return homeSections(callId);
        if (Object.prototype.hasOwnProperty.call(formActions, method)) return formActions[method](...args);
        if (Object.prototype.hasOwnProperty.call(methods, method)) return methods[method](...args);
        // Anything else the extension defines is called as-is.
        return need(method)(...args);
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
  Object.defineProperty(g, '__st_v09', { value: v09, enumerable: false });
})(globalThis);
