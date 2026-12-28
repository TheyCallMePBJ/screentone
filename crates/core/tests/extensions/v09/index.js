// A synthetic Paperback 0.9 extension in the shape the 0.9 toolchain bundles
// (`var source = (function (e) { ...; return e; })({})`), with small
// versions of the helpers `@paperback/types` bundles into real extensions:
// interceptors, a cookie store that keeps `Date`s in state, CloudflareError,
// and form classes.
var source = (function (e) {
  'use strict';

  class PaperbackInterceptor {
    constructor(id) { this.id = id; }
    registerInterceptor() {
      Application.registerInterceptor(this.id, Application.Selector(this, 'interceptRequest'), Application.Selector(this, 'interceptResponse'));
    }
    unregisterInterceptor() { Application.unregisterInterceptor(this.id); }
  }

  class HeaderInterceptor extends PaperbackInterceptor {
    async interceptRequest(request) {
      return { ...request, headers: { ...request.headers, referer: 'https://example.test/', 'user-agent': await Application.getDefaultUserAgent() } };
    }
    async interceptResponse(request, response, data) { return data; }
  }

  // Like CookieStorageInterceptor: cookies (with Date expiries) live in state.
  class CookieStore extends PaperbackInterceptor {
    constructor() {
      super('cookie_store');
      this.cookies = Application.getState('cookie_store_cookies') ?? [];
    }
    setCookie(cookie) {
      this.cookies = this.cookies.filter((c) => c.name !== cookie.name).concat([cookie]);
      Application.setState(this.cookies.filter((c) => c.expires), 'cookie_store_cookies');
    }
    async interceptRequest(request) {
      // Throws if an expiry came back from state as a string.
      const live = this.cookies.filter((c) => !c.expires || c.expires.getTime() > Date.now());
      return { ...request, cookies: { ...Object.fromEntries(live.map((c) => [c.name, c.value])), ...(request.cookies ?? {}) } };
    }
    async interceptResponse(request, response, data) {
      for (const cookie of response.cookies) this.setCookie(cookie);
      return data;
    }
  }

  // Counts requests, like BasicRateLimiter does before sleeping.
  class Counter extends PaperbackInterceptor {
    constructor() { super('counter'); this.count = 0; }
    async interceptRequest(request) { this.count++; return request; }
    async interceptResponse(request, response, data) { return data; }
  }

  class CloudflareError extends Error {
    constructor(resolutionRequest) {
      super('Cloudflare bypass is required');
      this.type = 'cloudflareError';
      this.resolutionRequest = resolutionRequest;
    }
  }

  class Form {
    constructor() { this.requiresExplicitSubmission = false; }
    reloadForm() {
      const id = this['__underlying_formId'];
      if (id) Application.formDidChange(id);
    }
  }
  const closureSelector = (base, id, closure) => {
    base['__closure_selector-' + id] = closure;
    return Application.Selector(base, '__closure_selector-' + id);
  };

  class PickerForm extends Form {
    constructor() {
      super();
      this.requiresExplicitSubmission = true;
      this.value = 'x';
    }
    getSections() {
      return [{
        type: 'listSection', id: 'picker', items: [{
          type: 'menuRow', id: 'choice', title: 'Choice', isHidden: false, isDisabled: false,
          items: [{ id: 'x', title: 'Ex' }, { id: 'y', title: 'Why' }],
          value: this.value,
          onSelect: Application.Selector(this, 'choose'),
        }],
      }];
    }
    async choose(value) { this.value = value; }
    async formDidSubmit() { Application.setState(this.value, 'choice'); }
    formDidCancel() { Application.setState(true, 'cancelled'); }
  }

  class SettingsForm extends Form {
    constructor() {
      super();
      this.picked = null;
    }
    getSections() {
      return [
        {
          type: 'listSection', id: 'main', header: 'Settings', footer: 'Saved as you change them', items: [
            {
              type: 'toggleRow', id: 'hq', title: 'High quality', subtitle: 'Bigger pages', isHidden: false, isDisabled: false,
              value: Application.getState('hq') === true, onValueChange: Application.Selector(this, 'setHq'),
            },
            {
              type: 'inputRow', id: 'name', title: 'Name', isHidden: false, isDisabled: false,
              value: Application.getState('name') ?? '', onValueChange: Application.Selector(this, 'setName'),
            },
            {
              type: 'labelRow', id: 'pick', title: 'Pick me', isHidden: false, isDisabled: false, isSelectable: true,
              value: this.picked ? { symbol: 'checkmark', style: 'success' } : undefined,
              onSelect: closureSelector(this, 'pick', async () => { this.picked = true; this.reloadForm(); }),
            },
            { type: 'navigationRow', id: 'more', title: 'More', value: '2 items', isHidden: false, isDisabled: false, form: new PickerForm() },
            { type: 'buttonRow', id: 'secret', title: 'Hidden', isHidden: true, isDisabled: false, onSelect: Application.Selector(this, 'setName') },
            { type: 'webViewRow', id: 'web', title: 'Web', isHidden: false, isDisabled: false },
          ],
        },
        { type: 'listSection', id: 'other', items: [{ type: 'labelRow', id: 'pick', title: 'Same id', value: 'plain', isHidden: false, isDisabled: false }] },
        { type: 'listSection', id: 'gone', isHidden: true, items: [] },
      ];
    }
    async setHq(value) { Application.setState(value, 'hq'); }
    async setName(value) { Application.setState(value, 'name'); }
  }

  class TestSource {
    async initialise() {
      this.counter = new Counter();
      this.counter.registerInterceptor();
      new HeaderInterceptor('headers').registerInterceptor();
      this.cookies = new CookieStore();
      this.cookies.registerInterceptor();
    }
    async get(url) {
      const [response, buffer] = await Application.scheduleRequest({ url, method: 'GET' });
      if (response.status === 403) throw new CloudflareError({ url: 'https://example.test/', method: 'GET', headers: { 'x-check': '1' } });
      return Application.arrayBufferToUTF8String(buffer);
    }
    async getMangaDetails(mangaId) {
      const m = JSON.parse(await this.get(`https://example.test/manga/${mangaId}`));
      return {
        mangaId,
        mangaInfo: {
          primaryTitle: m.title, secondaryTitles: ['Alt', ''], thumbnailUrl: m.cover, synopsis: 'About it',
          contentRating: 'ADULT', status: 'Ongoing', author: 'Writer', rating: 4.5,
          tagGroups: [{ id: 'genres', title: 'Genres', tags: [{ id: 'action', title: 'Action' }] }],
          shareUrl: `https://example.test/manga/${mangaId}`,
        },
      };
    }
    async getChapters(sourceManga) {
      this.titleSeen = sourceManga.mangaInfo.primaryTitle;
      return [
        { chapterId: 'c2', sourceManga, langCode: 'en', chapNum: 2, title: 'Two', publishDate: new Date('2026-12-01T00:00:00Z'), sortingIndex: 2 },
        { chapterId: 'c1', sourceManga, langCode: 'en', chapNum: 1, volume: 1, version: 'Group', publishDate: new Date('bad'), sortingIndex: 1 },
      ];
    }
    async getChapterDetails(chapter) {
      return { id: chapter.chapterId, mangaId: chapter.sourceManga.mangaId, pages: [`https://cdn.example.test/${chapter.sourceManga.mangaId}/${chapter.chapterId}/1.jpg`, ''] };
    }
    async getSearchResults(query, metadata) {
      const page = metadata?.page ?? 1;
      return {
        items: [{ mangaId: `s${page}`, title: `${query.title} ${page}`, imageUrl: 'https://example.test/s.jpg', subtitle: 'sub' }],
        metadata: page < 2 ? { page: page + 1 } : undefined,
      };
    }
    async getDiscoverSections() {
      return [
        { id: 'hot', title: 'Hot', type: 2 },
        { id: 'genres', title: 'Genres', type: 4 },
        { id: 'broken', title: 'Broken', type: 1 },
      ];
    }
    async getDiscoverSectionItems(section, metadata) {
      if (section.id === 'broken') throw new Error('this section is broken');
      return {
        items: [{ type: 'prominentCarouselItem', mangaId: metadata ? 'm2' : 'm1', title: 'One', imageUrl: 'https://example.test/c.jpg', subtitle: 'Hot' }],
        metadata: metadata ? undefined : { page: 2 },
      };
    }
    async getSettingsForm() { return new SettingsForm(); }
    async cloudflareBypassCompleted(request, cookies) {
      for (const cookie of cookies) if (cookie.name.startsWith('cf')) this.cookies.setCookie(cookie);
    }
    async requestCount() { return this.counter.count; }
    async lastTitle() { return this.titleSeen; }
    async helpers() {
      const decoded = Application.base64Decode(Application.base64Encode('héllo'));
      return {
        md5: Application.crypto_md5Hash('abc'),
        md5Empty: Application.crypto_md5Hash(''),
        base64: Application.base64Encode('héllo'),
        decoded,
        binary: Application.base64Decode('/w==') instanceof ArrayBuffer,
        html: Application.decodeHTMLEntities('&amp; &#39;&#x263A;&hellip; &bogus;'),
        date: (() => { Application.setState({ at: new Date(5000), list: [new Date(6000)] }, 'dates'); const v = Application.getState('dates'); return [v.at instanceof Date && v.at.getTime(), v.list[0] instanceof Date]; })(),
        reset: (() => { Application.setState(1, 'gone'); Application.resetAllState(); return Application.getState('gone') ?? null; })(),
      };
    }
  }

  class TestTracker {
    async getMangaDetails(mangaId) {
      return { mangaId, mangaInfo: { primaryTitle: 'Tracked', secondaryTitles: [], thumbnailUrl: '', synopsis: '', contentRating: 'SAFE' } };
    }
    async getSearchResults() { return { items: [] }; }
    async getMangaProgress(sourceManga) {
      if (sourceManga.mangaId === 'none') return undefined;
      return { sourceManga, lastReadChapter: { chapterId: 'x', sourceManga, langCode: '', chapNum: 12.5, volume: 2 }, lastReadTime: new Date('2026-12-02T00:00:00Z'), userRating: 8 };
    }
    async getMangaProgressManagementForm(sourceManga) {
      const form = new Form();
      form.requiresExplicitSubmission = true;
      form.getSections = () => [{ type: 'listSection', id: 's', items: [{ type: 'labelRow', id: 'id', title: 'Title id', value: sourceManga.mangaId, isHidden: false, isDisabled: false }] }];
      return form;
    }
    async processChapterReadActionQueue(actions) {
      this.seen = actions.map((a) => ({ id: a.id, manga: a.sourceManga.mangaId, chapter: a.chapterNum, date: a.creationDate instanceof Date }));
      return { successfulItems: [actions[0].id, 'unknown'], failedItems: actions.slice(1).map((a) => a.id) };
    }
    async seenActions() { return this.seen; }
  }

  e.TestSource = new TestSource();
  e.TestTracker = new TestTracker();
  e.TestTrackerClass = TestTracker;
  return e;
})({});
