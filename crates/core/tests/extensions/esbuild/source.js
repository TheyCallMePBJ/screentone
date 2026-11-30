"use strict";
// Synthetic test extension in the shape esbuild produces for Paperback 0.8
// (toolchain 0.8.7). Written by hand for screentone's tests; it talks to a
// fake site (https://example.test) served from recorded fixtures.
var _Sources = (() => {
  var __defProp = Object.defineProperty;
  var __getOwnPropNames = Object.getOwnPropertyNames;
  var __hasOwnProp = Object.prototype.hasOwnProperty;
  var __getOwnPropDesc = Object.getOwnPropertyDescriptor;
  var __export = (target, all) => {
    for (var name in all)
      __defProp(target, name, { get: all[name], enumerable: true });
  };
  var __copyProps = (to, from, except, desc) => {
    if (from && typeof from === "object" || typeof from === "function") {
      for (let key of __getOwnPropNames(from))
        if (!__hasOwnProp.call(to, key) && key !== except)
          __defProp(to, key, { get: () => from[key], enumerable: !(desc = __getOwnPropDesc(from, key)) || desc.enumerable });
    }
    return to;
  };
  var __toCommonJS = (mod) => __copyProps(__defProp({}, "__esModule", { value: true }), mod);

  // node_modules/@paperback/types/lib/base/SourceInfo.js (inlined)
  var SourceIntents = { MANGA_CHAPTERS: 1, MANGA_TRACKING: 2, HOMEPAGE_SECTIONS: 4, COLLECTION_MANAGEMENT: 8, CLOUDFLARE_BYPASS_REQUIRED: 16, SETTINGS_UI: 32 };
  var ContentRating = { EVERYONE: "EVERYONE", MATURE: "MATURE", ADULT: "ADULT" };
  var HomeSectionType = { singleRowNormal: "singleRowNormal", singleRowLarge: "singleRowLarge", doubleRow: "doubleRow", featured: "featured" };

  // Like `entities`: decode a base64 table while the module initialises,
  // which needs `atob` before anything else runs.
  var DECODE_TABLE = atob("c2NyZWVudG9uZQ==");

  // src/TestSource/TestSource.ts
  var TestSource_exports = {};
  __export(TestSource_exports, {
    TestSource: () => TestSource,
    TestSourceInfo: () => TestSourceInfo
  });
  var DOMAIN = "https://example.test";
  var TestSourceInfo = {
    version: "1.2.3",
    name: "Test Source",
    icon: "icon.png",
    author: "screentone",
    authorWebsite: "https://example.test/author",
    description: "Synthetic esbuild-shaped source for tests",
    contentRating: ContentRating.MATURE,
    websiteBaseURL: DOMAIN,
    sourceTags: [{ text: "Test", type: "info" }],
    intents: SourceIntents.MANGA_CHAPTERS | SourceIntents.HOMEPAGE_SECTIONS | SourceIntents.CLOUDFLARE_BYPASS_REQUIRED
  };
  var sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  var TestSource = class _TestSource {
    constructor() {
      this.requestManager = App.createRequestManager({
        requestsPerSecond: 20,
        requestTimeout: 5e3,
        interceptor: {
          interceptRequest: async (request) => {
            request.headers = {
              ...request.headers ?? {},
              referer: `${DOMAIN}/`,
              "user-agent": await this.requestManager.getDefaultUserAgent()
            };
            return request;
          },
          interceptResponse: async (response) => {
            if (response.headers["x-test-throw"]) {
              throw new Error(`interceptor rejected ${response.request.url}`);
            }
            return response;
          }
        }
      });
    }
    getMangaShareUrl(mangaId) {
      return `${DOMAIN}/manga/${mangaId}`;
    }
    async getMangaDetails(mangaId) {
      const response = await this.requestManager.schedule(App.createRequest({ url: `${DOMAIN}/api/manga/${mangaId}`, method: "GET" }), 1);
      this.CloudFlareError(response.status);
      const m = JSON.parse(response.data);
      const views = Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 }).format(m.views);
      const site = new URL(m.cover, DOMAIN);
      return App.createSourceManga({
        id: mangaId,
        mangaInfo: App.createMangaInfo({
          titles: [m.title, ...m.alt],
          image: site.href,
          status: m.status,
          author: m.author,
          desc: `${m.desc} (${views} views, big id ${BigInt(m.bigId) + 1n})`,
          hentai: m.adult,
          rating: m.rating,
          tags: [App.createTagSection({ id: "genres", label: "Genres", tags: m.genres.map((g) => App.createTag({ id: g, label: g.toUpperCase() })) })]
        })
      });
    }
    async getChapters(mangaId) {
      const response = await this.requestManager.schedule(App.createRequest({ url: `${DOMAIN}/api/manga/${mangaId}/chapters`, method: "GET" }), 1);
      this.CloudFlareError(response.status);
      return JSON.parse(response.data).map((c, i) => App.createChapter({
        id: String(c.id),
        name: c.name,
        chapNum: c.num,
        time: new Date(c.date),
        langCode: "\u{1F1EC}\u{1F1E7}",
        sortingIndex: -i
      }));
    }
    async getChapterDetails(mangaId, chapterId) {
      const response = await this.requestManager.schedule(App.createRequest({ url: `${DOMAIN}/read/${mangaId}/${chapterId}`, method: "GET" }), 1);
      this.CloudFlareError(response.status);
      // Like MangaKatana: page URLs pulled out of an inline script with a regex.
      const match = response.data.match(/var pages=\[(.*?)\]/);
      const pages = match ? match[1].replace(/'/g, "").split(",") : [];
      return App.createChapterDetails({ id: chapterId, mangaId, pages });
    }
    async getHomePageSections(sectionCallback) {
      const featured = App.createHomeSection({ id: "featured", title: "Featured", type: HomeSectionType.featured, containsMoreItems: false });
      sectionCallback(featured);
      const response = await this.requestManager.schedule(App.createRequest({ url: `${DOMAIN}/api/home`, method: "GET" }), 1);
      const home = JSON.parse(response.data);
      featured.items = home.featured.map(tile);
      sectionCallback(featured);
      await sleep(5);
      const latest = App.createHomeSection({ id: "latest", title: "Latest", type: HomeSectionType.singleRowNormal, containsMoreItems: true });
      latest.items = home.latest.map(tile);
      sectionCallback(latest);
    }
    async getViewMoreItems(homepageSectionId, metadata) {
      if (homepageSectionId !== "latest") throw new Error(`Invalid homeSectionId | ${homepageSectionId}`);
      const page = metadata?.page ?? 1;
      const response = await this.requestManager.schedule(App.createRequest({ url: `${DOMAIN}/api/latest?page=${page}`, method: "GET" }), 1);
      const data = JSON.parse(response.data);
      return App.createPagedResults({ results: data.items.map(tile), metadata: data.hasMore ? { page: page + 1 } : void 0 });
    }
    async getSearchTags() {
      // Concurrent schedules, like AsuraScans.
      const [a, b] = await Promise.all([
        this.requestManager.schedule(App.createRequest({ url: `${DOMAIN}/api/genres`, method: "GET" }), 1),
        this.requestManager.schedule(App.createRequest({ url: `${DOMAIN}/api/statuses`, method: "GET" }), 1)
      ]);
      return [
        App.createTagSection({ id: "0", label: "Genres", tags: JSON.parse(a.data).map((g) => App.createTag(g)) }),
        App.createTagSection({ id: "1", label: "Status", tags: JSON.parse(b.data).map((g) => App.createTag(g)) })
      ];
    }
    async getSearchFields() {
      return [App.createSearchField({ id: "min_chapters", name: "Minimum Chapters", placeholder: "e.g. 10" })];
    }
    async supportsTagExclusion() {
      return false;
    }
    async getSearchResults(query, metadata) {
      const page = metadata?.page ?? 1;
      const params = new URLSearchParams();
      if (query.title) params.set("q", query.title);
      for (const tag of query.includedTags) params.append("tag", tag.id);
      if (query.parameters.min_chapters) params.set("min", query.parameters.min_chapters);
      params.set("page", String(page));
      const response = await this.requestManager.schedule(App.createRequest({ url: `${DOMAIN}/api/search?${params}`, method: "GET" }), 1);
      if (response.status === 404) {
        return App.createPagedResults({ results: [] });
      }
      const data = JSON.parse(response.data);
      return App.createPagedResults({
        results: data.items.map(tile),
        metadata: data.hasMore ? { page: page + 1, seen: data.items.length } : void 0
      });
    }
    CloudFlareError(status) {
      if (status == 503 || status == 403) {
        throw new Error(`CLOUDFLARE BYPASS ERROR:
Please go to the homepage of <${_TestSource.name}> and press the cloud icon.`);
      }
    }
    async getCloudflareBypassRequestAsync() {
      return App.createRequest({
        url: DOMAIN,
        method: "GET",
        headers: { referer: `${DOMAIN}/`, "user-agent": await this.requestManager.getDefaultUserAgent() }
      });
    }

    // ---- not part of the Paperback API: used by the host tests ----
    async testHang() {
      return new Promise(() => {});
    }
    async testSpin() {
      for (;;) {}
    }
    // Allocates until the heap limit. With `leak`, the memory stays reachable
    // from a global, so even the error reporting afterwards can't allocate.
    async testHog(leak) {
      const a = [];
      if (leak) globalThis.__hog = a;
      for (;;) a.push("x".repeat(100) + a.length);
    }
    async testSlow(ms) {
      await sleep(ms);
      return ms;
    }
    async testEnv() {
      const u = new URL("https://user:pw@example.test:8080/a/b?x=1&y=two#frag");
      u.searchParams.append("z", "3 4");
      const rel = new URL("../c?q", "https://example.test/a/b/");
      const order = [];
      await Promise.all([
        new Promise((r) => setTimeout(() => { order.push("slow"); r(); }, 20)),
        new Promise((r) => setTimeout(() => { order.push("fast"); r(); }, 1))
      ]);
      const cancelled = setTimeout(() => order.push("cancelled"), 1);
      clearTimeout(cancelled);
      await sleep(5);
      let invalid = "";
      try { new URL("not a url"); } catch (e) { invalid = e.name; }
      return {
        decodeTable: DECODE_TABLE,
        href: u.href,
        host: u.host,
        port: u.port,
        search: u.search,
        rel: rel.href,
        invalid,
        params: new URLSearchParams("a=1&b=x+y&a=2").getAll("a").concat(new URLSearchParams({ k: "v w" }).toString()),
        compact: [999, 1234, 12345, 765123, 1500000, 2e9].map((n) => Intl.NumberFormat("en-US", { notation: "compact", maximumFractionDigits: 1 }).format(n)),
        grouped: new Intl.NumberFormat("en-US").format(1234567.891),
        order,
        utf8: Array.from(new TextEncoder().encode("é✓")),
        roundTrip: new TextDecoder().decode(new TextEncoder().encode("héllo ✓")),
        hasFetch: typeof fetch,
        hasRequire: typeof require
      };
    }
  };
  function tile(m) {
    return App.createPartialSourceManga({ mangaId: m.id, title: m.title, image: m.cover, subtitle: m.sub ?? void 0 });
  }
  return __toCommonJS(TestSource_exports);
})();
this.Sources = _Sources; if (typeof exports === 'object' && typeof module !== 'undefined') {module.exports.Sources = this.Sources;}
