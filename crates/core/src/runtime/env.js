// Browser-ish globals that Paperback bundles expect but QuickJS-ng doesn't
// provide. Runs once per context, before the compat shim and the bundle.
//
// Native hooks (installed from Rust, removed from globalThis at the end):
//   __st_log(level, message)
//   __st_sleep(ms) -> Promise<void>
//   __st_url_parse(input, base | undefined) -> JSON: URL parts, or { error }
//   __st_url_set(href, part, value) -> JSON: URL parts, or { error }
(function (g) {
  'use strict';
  const native = {
    log: g.__st_log,
    sleep: g.__st_sleep,
    urlParse: g.__st_url_parse,
    urlSet: g.__st_url_set,
  };
  // Keep the hooks reachable for the shim, but out of the bundle's way.
  Object.defineProperty(g, '__st_env', { value: native, enumerable: false });
  for (const k of ['__st_log', '__st_sleep', '__st_url_parse', '__st_url_set']) delete g[k];

  const define = (name, value) =>
    Object.defineProperty(g, name, { value, writable: true, configurable: true, enumerable: false });

  // ---- console --------------------------------------------------------------
  const fmt = (v) => {
    if (typeof v === 'string') return v;
    if (v instanceof Error) return v.stack ? `${v.name}: ${v.message}\n${v.stack}` : `${v.name}: ${v.message}`;
    if (typeof v === 'object' && v !== null) {
      try { return JSON.stringify(v); } catch (_) { return String(v); }
    }
    return String(v);
  };
  const logger = (level) => (...args) => native.log(level, args.map(fmt).join(' '));
  define('console', {
    log: logger('info'), info: logger('info'), debug: logger('debug'), trace: logger('trace'),
    warn: logger('warn'), error: logger('error'),
  });

  // ---- timers ---------------------------------------------------------------
  let nextTimer = 1;
  const timers = new Map();
  const schedule = (fn, ms, args, repeat) => {
    const id = nextTimer++;
    const delay = Math.max(0, Number(ms) || 0);
    timers.set(id, true);
    const tick = () => native.sleep(delay).then(() => {
      if (!timers.has(id)) return;
      if (!repeat) timers.delete(id);
      try { typeof fn === 'function' ? fn(...args) : (0, eval)(String(fn)); }
      catch (e) { native.log('error', 'uncaught exception in timer: ' + fmt(e)); }
      if (repeat && timers.has(id)) tick();
    });
    tick();
    return id;
  };
  define('setTimeout', (fn, ms, ...args) => schedule(fn, ms, args, false));
  define('setInterval', (fn, ms, ...args) => schedule(fn, ms, args, true));
  define('clearTimeout', (id) => { timers.delete(id); });
  define('clearInterval', (id) => { timers.delete(id); });

  // ---- URLSearchParams ------------------------------------------------------
  const formEncode = (s) => encodeURIComponent(s).replace(/%20/g, '+')
    .replace(/[!'()~]/g, (c) => '%' + c.charCodeAt(0).toString(16).toUpperCase());
  const formDecode = (s) => {
    s = s.replace(/\+/g, ' ');
    try { return decodeURIComponent(s); } catch (_) { return s; }
  };
  class URLSearchParams {
    constructor(init) {
      this._list = [];
      this._url = null;
      if (init == null) return;
      if (init instanceof URLSearchParams) { this._list = init._list.map((p) => p.slice()); return; }
      if (typeof init === 'object') {
        const entries = typeof init[Symbol.iterator] === 'function' ? init : Object.entries(init);
        for (const pair of entries) {
          const [k, v] = Array.from(pair);
          this._list.push([String(k), String(v)]);
        }
        return;
      }
      this._parse(String(init));
    }
    _parse(s) {
      this._list = [];
      if (s.startsWith('?')) s = s.slice(1);
      for (const part of s.split('&')) {
        if (!part) continue;
        const i = part.indexOf('=');
        const k = i < 0 ? part : part.slice(0, i);
        const v = i < 0 ? '' : part.slice(i + 1);
        this._list.push([formDecode(k), formDecode(v)]);
      }
    }
    _update() { if (this._url) this._url._setSearchFromParams(this.toString()); }
    get size() { return this._list.length; }
    append(k, v) { this._list.push([String(k), String(v)]); this._update(); }
    delete(k, v) {
      k = String(k);
      this._list = this._list.filter(([a, b]) => !(a === k && (v === undefined || b === String(v))));
      this._update();
    }
    get(k) { k = String(k); const p = this._list.find(([a]) => a === k); return p ? p[1] : null; }
    getAll(k) { k = String(k); return this._list.filter(([a]) => a === k).map(([, b]) => b); }
    has(k, v) { k = String(k); return this._list.some(([a, b]) => a === k && (v === undefined || b === String(v))); }
    set(k, v) {
      k = String(k); v = String(v);
      const i = this._list.findIndex(([a]) => a === k);
      if (i < 0) this._list.push([k, v]);
      else { this._list[i][1] = v; this._list = this._list.filter(([a], j) => a !== k || j === i); }
      this._update();
    }
    sort() { this._list.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0)); this._update(); }
    forEach(cb, thisArg) { for (const [k, v] of this._list) cb.call(thisArg, v, k, this); }
    keys() { return this._list.map(([k]) => k)[Symbol.iterator](); }
    values() { return this._list.map(([, v]) => v)[Symbol.iterator](); }
    entries() { return this._list.map((p) => p.slice())[Symbol.iterator](); }
    [Symbol.iterator]() { return this.entries(); }
    toString() { return this._list.map(([k, v]) => formEncode(k) + '=' + formEncode(v)).join('&'); }
  }
  define('URLSearchParams', URLSearchParams);

  // ---- URL (parsing done by the Rust `url` crate, so it's WHATWG-correct) ----
  const parts = (json) => {
    const p = JSON.parse(json);
    if (p.error) throw new TypeError(p.error);
    return p;
  };
  class URL {
    constructor(input, base) {
      this._p = parts(native.urlParse(String(input), base === undefined ? undefined : String(base)));
      this._sp = null;
    }
    static canParse(input, base) { try { new URL(input, base); return true; } catch (_) { return false; } }
    static parse(input, base) { try { return new URL(input, base); } catch (_) { return null; } }
    _set(part, value) { this._p = parts(native.urlSet(this._p.href, part, String(value))); if (part === 'search' || part === 'href') this._syncParams(); }
    _syncParams() { if (this._sp) this._sp._parse(this._p.search); }
    _setSearchFromParams(s) { this._p = parts(native.urlSet(this._p.href, 'search', s)); }
    get searchParams() {
      if (!this._sp) { this._sp = new URLSearchParams(this._p.search); this._sp._url = this; }
      return this._sp;
    }
    toString() { return this._p.href; }
    toJSON() { return this._p.href; }
  }
  for (const part of ['href', 'protocol', 'username', 'password', 'host', 'hostname', 'port', 'pathname', 'search', 'hash']) {
    Object.defineProperty(URL.prototype, part, {
      get() { return this._p[part]; },
      set(v) { this._set(part, v); },
      enumerable: true,
    });
  }
  Object.defineProperty(URL.prototype, 'origin', { get() { return this._p.origin; }, enumerable: true });
  define('URL', URL);

  // ---- TextEncoder / TextDecoder (UTF-8 only) --------------------------------
  class TextEncoder {
    get encoding() { return 'utf-8'; }
    encode(s = '') {
      const str = unescape(encodeURIComponent(String(s)));
      const out = new Uint8Array(str.length);
      for (let i = 0; i < str.length; i++) out[i] = str.charCodeAt(i);
      return out;
    }
  }
  class TextDecoder {
    constructor(label = 'utf-8') {
      const l = String(label).toLowerCase();
      if (l !== 'utf-8' && l !== 'utf8') throw new RangeError(`TextDecoder: unsupported encoding ${label}`);
    }
    get encoding() { return 'utf-8'; }
    decode(buf) {
      if (buf == null) return '';
      const bytes = buf instanceof Uint8Array ? buf : new Uint8Array(buf.buffer ? buf.buffer : buf);
      let s = '';
      for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
      try { return decodeURIComponent(escape(s)); } catch (_) { return s; }
    }
  }
  define('TextEncoder', TextEncoder);
  define('TextDecoder', TextDecoder);

  // ---- Intl (just enough; QuickJS-ng has no Intl) -----------------------------
  const group = (intPart) => intPart.replace(/\B(?=(\d{3})+(?!\d))/g, ',');
  const fixed = (n, minFd, maxFd) => {
    let s = n.toFixed(maxFd);
    if (maxFd > minFd && s.includes('.')) {
      s = s.replace(/0+$/, '');
      const fd = s.split('.')[1] ?? '';
      if (fd.length < minFd) s += '0'.repeat(minFd - fd.length);
      if (s.endsWith('.')) s = s.slice(0, -1);
    }
    return s;
  };
  class NumberFormat {
    constructor(locales, options = {}) {
      this._o = { ...options };
      this._locale = Array.isArray(locales) ? (locales[0] ?? 'en-US') : (locales ?? 'en-US');
    }
    resolvedOptions() { return { locale: this._locale, numberingSystem: 'latn', notation: 'standard', ...this._o }; }
    format(value) {
      let n = Number(value);
      if (!Number.isFinite(n)) return Number.isNaN(n) ? 'NaN' : (n < 0 ? '-∞' : '∞');
      const o = this._o;
      const sign = n < 0 ? '-' : '';
      n = Math.abs(n);
      if (o.style === 'percent') n *= 100;
      let suffix = '';
      let minFd = o.minimumFractionDigits ?? 0;
      let maxFd = o.maximumFractionDigits ?? Math.max(minFd, o.style === 'currency' ? 2 : 3);
      if (o.notation === 'compact') {
        const units = [[1e12, 'T'], [1e9, 'B'], [1e6, 'M'], [1e3, 'K']];
        const unit = units.find(([d]) => n >= d);
        if (unit) { n /= unit[0]; suffix = unit[1]; }
        if (o.maximumFractionDigits === undefined) {
          // Intl's compact default: two significant digits, no trailing zeros.
          maxFd = n < 10 ? 1 : 0;
        }
        if (Number(fixed(n, minFd, maxFd)) >= 1000 && unit && unit[1] !== 'T') {
          const bigger = units[units.indexOf(unit) - 1];
          n = (n * unit[0]) / bigger[0]; suffix = bigger[1];
        }
      }
      let [int, frac] = fixed(n, minFd, maxFd).split('.');
      if (o.useGrouping !== false && o.notation !== 'compact') int = group(int);
      let out = sign + int + (frac ? '.' + frac : '') + suffix;
      if (o.style === 'percent') out += '%';
      if (o.style === 'currency') out = (o.currency === 'USD' || !o.currency ? '$' : o.currency + ' ') + out;
      return out;
    }
    formatToParts(value) { return [{ type: 'literal', value: this.format(value) }]; }
    static supportedLocalesOf(l) { return Array.isArray(l) ? l : [l]; }
  }
  const pad = (v, n = 2) => String(v).padStart(n, '0');
  const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
  class DateTimeFormat {
    constructor(locales, options = {}) {
      this._o = { ...options };
      this._locale = Array.isArray(locales) ? (locales[0] ?? 'en-US') : (locales ?? 'en-US');
    }
    resolvedOptions() { return { locale: this._locale, calendar: 'gregory', numberingSystem: 'latn', timeZone: 'UTC', ...this._o }; }
    format(date) {
      const d = date === undefined ? new Date() : new Date(date);
      if (Number.isNaN(d.getTime())) throw new RangeError('Invalid time value');
      const o = this._o;
      if (o.month === 'long' || o.month === 'short') {
        const m = MONTHS[d.getUTCMonth()];
        return `${o.month === 'short' ? m.slice(0, 3) : m} ${d.getUTCDate()}, ${d.getUTCFullYear()}`;
      }
      return `${d.getUTCMonth() + 1}/${d.getUTCDate()}/${d.getUTCFullYear()}`
        + (o.hour ? `, ${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}` : '');
    }
    formatToParts(date) { return [{ type: 'literal', value: this.format(date) }]; }
    static supportedLocalesOf(l) { return Array.isArray(l) ? l : [l]; }
  }
  class PluralRules {
    constructor(locales, options = {}) { this._o = options; }
    select(n) { return Number(n) === 1 ? 'one' : 'other'; }
    resolvedOptions() { return { locale: 'en-US', type: 'cardinal', ...this._o }; }
  }
  define('Intl', {
    NumberFormat: function (l, o) { return new NumberFormat(l, o); },
    DateTimeFormat: function (l, o) { return new DateTimeFormat(l, o); },
    PluralRules: function (l, o) { return new PluralRules(l, o); },
    getCanonicalLocales: (l) => (l == null ? [] : Array.isArray(l) ? l : [l]),
  });
})(globalThis);
