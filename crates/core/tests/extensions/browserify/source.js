(function(f){if(typeof exports==="object"&&typeof module!=="undefined"){module.exports=f()}else if(typeof define==="function"&&define.amd){define([],f)}else{var g;if(typeof window!=="undefined"){g=window}else if(typeof global!=="undefined"){g=global}else if(typeof self!=="undefined"){g=self}else{g=this}g.Sources = f()}})(function(){var define,module,exports;return (function(){function r(e,n,t){function o(i,f){if(!n[i]){if(!e[i]){var c="function"==typeof require&&require;if(!f&&c)return c(i,!0);if(u)return u(i,!0);var a=new Error("Cannot find module '"+i+"'");throw a.code="MODULE_NOT_FOUND",a}var p=n[i]={exports:{}};e[i][0].call(p.exports,function(r){var n=e[i][1][r];return o(n||r)},p,p.exports,r,e,n,t)}return n[i].exports}for(var u="function"==typeof require&&require,i=0;i<t.length;i++)o(t[i]);return o}return r})()({1:[function(require,module,exports){
"use strict";
// Synthetic test extension in the shape browserify produces for Paperback
// 0.8 alphas (tsc -> ES2017 generators + __awaiter). Written by hand for
// screentone's tests; models a tracker like Anilist / MyAnimeList.
Object.defineProperty(exports, "__esModule", { value: true });
exports.ContentRating = exports.SourceIntents = void 0;
var SourceIntents;
(function (SourceIntents) {
    SourceIntents[SourceIntents["MANGA_CHAPTERS"] = 1] = "MANGA_CHAPTERS";
    SourceIntents[SourceIntents["MANGA_TRACKING"] = 2] = "MANGA_TRACKING";
    SourceIntents[SourceIntents["HOMEPAGE_SECTIONS"] = 4] = "HOMEPAGE_SECTIONS";
    SourceIntents[SourceIntents["COLLECTION_MANAGEMENT"] = 8] = "COLLECTION_MANAGEMENT";
    SourceIntents[SourceIntents["CLOUDFLARE_BYPASS_REQUIRED"] = 16] = "CLOUDFLARE_BYPASS_REQUIRED";
    SourceIntents[SourceIntents["SETTINGS_UI"] = 32] = "SETTINGS_UI";
})(SourceIntents = exports.SourceIntents || (exports.SourceIntents = {}));
var ContentRating;
(function (ContentRating) {
    ContentRating["EVERYONE"] = "EVERYONE";
    ContentRating["MATURE"] = "MATURE";
    ContentRating["ADULT"] = "ADULT";
})(ContentRating = exports.ContentRating || (exports.ContentRating = {}));

},{}],2:[function(require,module,exports){
"use strict";
Object.defineProperty(exports, "__esModule", { value: true });
exports.stringify = void 0;
// Stand-in for the bundled `querystring` module.
function stringify(obj) {
    return Object.keys(obj).map(function (k) { return encodeURIComponent(k) + "=" + encodeURIComponent(obj[k]); }).join("&");
}
exports.stringify = stringify;

},{}],3:[function(require,module,exports){
"use strict";
var __awaiter = (this && this.__awaiter) || function (thisArg, _arguments, P, generator) {
    function adopt(value) { return value instanceof P ? value : new P(function (resolve) { resolve(value); }); }
    return new (P || (P = Promise))(function (resolve, reject) {
        function fulfilled(value) { try { step(generator.next(value)); } catch (e) { reject(e); } }
        function rejected(value) { try { step(generator["throw"](value)); } catch (e) { reject(e); } }
        function step(result) { result.done ? resolve(result.value) : adopt(result.value).then(fulfilled, rejected); }
        step((generator = generator.apply(thisArg, _arguments || [])).next());
    });
};
Object.defineProperty(exports, "__esModule", { value: true });
exports.TestTracker = exports.TestTrackerInfo = void 0;
const types_1 = require("@paperback/types");
const querystring_1 = require("querystring");
const API = 'https://tracker.test/api';
exports.TestTrackerInfo = {
    name: 'Test Tracker',
    author: 'screentone',
    contentRating: types_1.ContentRating.EVERYONE,
    icon: 'icon.png',
    version: '0.9.0',
    description: 'Synthetic browserify-shaped tracker for tests',
    websiteBaseURL: 'https://tracker.test',
    intents: types_1.SourceIntents.MANGA_TRACKING | types_1.SourceIntents.SETTINGS_UI
};
class TestTracker {
    constructor() {
        this.stateManager = App.createSourceStateManager();
        this.requestManager = App.createRequestManager({
            requestsPerSecond: 50,
            requestTimeout: 5000,
            interceptor: {
                interceptRequest: (request) => __awaiter(this, void 0, void 0, function* () {
                    var _a;
                    let token = yield this.stateManager.keychain.retrieve('token');
                    if (token != null && token.expires < Date.now()) {
                        // Re-entrant: schedules on another manager from inside an interceptor.
                        yield this.refresh(token);
                        token = yield this.stateManager.keychain.retrieve('token');
                    }
                    request.headers = Object.assign(Object.assign({}, ((_a = request.headers) !== null && _a !== void 0 ? _a : {})), (token != null ? { authorization: `Bearer ${token.access}` } : {}));
                    return request;
                }),
                interceptResponse: (response) => __awaiter(this, void 0, void 0, function* () {
                    if (response.status === 401) {
                        yield this.stateManager.store('lastError', 'unauthorized');
                    }
                    return response;
                })
            }
        });
        this.authRequestManager = App.createRequestManager({ requestsPerSecond: 1, requestTimeout: 5000 });
    }
    refresh(token) {
        return __awaiter(this, void 0, void 0, function* () {
            const response = yield this.authRequestManager.schedule(App.createRequest({
                url: `${API}/token`,
                method: 'POST',
                headers: { 'content-type': 'application/x-www-form-urlencoded' },
                data: (0, querystring_1.stringify)({ grant_type: 'refresh_token', refresh_token: token.refresh })
            }), 0);
            const fresh = JSON.parse(response.data);
            yield this.stateManager.keychain.store('token', { access: fresh.access_token, refresh: fresh.refresh_token, expires: Date.now() + 3600000 });
        });
    }
    getSearchResults(query, metadata) {
        var _a;
        return __awaiter(this, void 0, void 0, function* () {
            // Like MAL: the cursor is the next page's URL, a plain string.
            const url = typeof metadata === 'string' ? metadata : `${API}/search?q=${encodeURIComponent((_a = query.title) !== null && _a !== void 0 ? _a : '')}`;
            const response = yield this.requestManager.schedule(App.createRequest({ url, method: 'GET' }), 1);
            const page = JSON.parse(response.data);
            return App.createPagedResults({
                results: page.data.map((m) => App.createPartialSourceManga({ mangaId: m.id.toString(), title: m.title, image: m.image, subtitle: undefined })),
                metadata: page.next
            });
        });
    }
    getMangaDetails(mangaId) {
        return __awaiter(this, void 0, void 0, function* () {
            // Like Anilist: GraphQL body as a plain object.
            const response = yield this.requestManager.schedule(App.createRequest({
                url: `${API}/graphql`,
                method: 'POST',
                headers: { 'content-type': 'application/json' },
                data: { query: 'query($id: Int) { Media(id: $id) { title } }', variables: { id: parseInt(mangaId) } }
            }), 1);
            const media = JSON.parse(response.data).data.Media;
            return App.createSourceManga({
                id: mangaId,
                mangaInfo: App.createMangaInfo({ image: media.image, titles: [media.title], desc: '', status: media.status, hentai: false })
            });
        });
    }
    getMangaProgress(mangaId) {
        return __awaiter(this, void 0, void 0, function* () {
            const response = yield this.requestManager.schedule(App.createRequest({ url: `${API}/progress/${mangaId}`, method: 'GET' }), 0);
            if (response.status === 404) {
                return undefined;
            }
            const p = JSON.parse(response.data);
            return App.createMangaProgress({ mangaId, lastReadChapterNumber: p.chapter, trackedListName: p.status });
        });
    }
    saveProgress(mangaId, chapter) {
        return __awaiter(this, void 0, void 0, function* () {
            const response = yield this.requestManager.schedule(App.createRequest({
                url: `${API}/progress/${mangaId}`,
                method: 'PUT',
                headers: { 'content-type': 'application/x-www-form-urlencoded' },
                data: (0, querystring_1.stringify)({ chapter, status: 'reading' })
            }), 0);
            return response.status;
        });
    }
    getMangaProgressManagementForm(mangaId) {
        return __awaiter(this, void 0, void 0, function* () {
            // Like Anilist: plain values (no bindings), read back on submit.
            return App.createDUIForm({
                sections: () => __awaiter(this, void 0, void 0, function* () {
                    this.formLoads = (this.formLoads || 0) + 1;
                    return [
                        App.createDUISection({
                            id: 'user',
                            isHidden: false,
                            rows: () => __awaiter(this, void 0, void 0, function* () {
                                return [App.createDUIHeader({ id: 'header', imageUrl: 'https://tracker.test/avatar.png', title: 'tester', subtitle: '' })];
                            })
                        }),
                        App.createDUISection({
                            id: 'hidden',
                            isHidden: true,
                            rows: () => __awaiter(this, void 0, void 0, function* () { return [App.createDUILabel({ id: 'secret', label: 'Hidden' })]; })
                        }),
                        App.createDUISection({
                            id: 'progress',
                            header: 'Progress',
                            footer: `loads: ${this.formLoads}`,
                            isHidden: false,
                            rows: () => __awaiter(this, void 0, void 0, function* () {
                                return [
                                    App.createDUILabel({ id: 'mediaId', label: 'Manga ID', value: mangaId }),
                                    App.createDUISelect({
                                        id: 'status',
                                        label: 'Status',
                                        options: ['CURRENT', 'COMPLETED'],
                                        value: ['CURRENT'],
                                        allowsMultiselect: false,
                                        labelResolver: (v) => __awaiter(this, void 0, void 0, function* () { return v === 'CURRENT' ? 'Reading' : 'Completed'; })
                                    }),
                                    App.createDUIStepper({ id: 'chapter', label: 'Chapter', value: 12, min: 0, step: 1 }),
                                    App.createDUISwitch({ id: 'private', label: 'Private', value: false }),
                                    App.createDUIInputField({ id: 'notes', label: 'Notes', value: '' })
                                ];
                            })
                        })
                    ];
                }),
                onSubmit: (values) => __awaiter(this, void 0, void 0, function* () {
                    yield this.stateManager.store('submitted', values);
                })
            });
        });
    }
    processChapterReadActionQueue(actionQueue) {
        return __awaiter(this, void 0, void 0, function* () {
            const actions = yield actionQueue.queuedChapterReadActions();
            for (const a of actions) {
                if (!(a.readTime instanceof Date)) throw new Error('readTime is not a Date');
                if (a.chapterNumber <= 10) {
                    // Passes a copy back, like extensions that rebuild the object.
                    yield actionQueue.discardChapterReadAction(Object.assign({}, a));
                } else if (a.chapterNumber < 100) {
                    yield actionQueue.retryChapterReadAction(a);
                }
                // 100+: left alone.
            }
        });
    }
    getSourceMenu() {
        return __awaiter(this, void 0, void 0, function* () {
            return App.createDUISection({
                id: 'sourceMenu',
                header: 'Source Menu',
                isHidden: false,
                rows: () => __awaiter(this, void 0, void 0, function* () {
                    const token = yield this.stateManager.keychain.retrieve('token');
                    const settings = App.createDUINavigationButton({
                        id: 'settings',
                        label: 'Settings',
                        form: App.createDUIForm({
                            sections: () => Promise.resolve([
                                App.createDUISection({
                                    id: 'prefs',
                                    isHidden: false,
                                    rows: () => __awaiter(this, void 0, void 0, function* () {
                                        return [
                                            App.createDUISelect({
                                                id: 'lists',
                                                label: 'Lists',
                                                options: ['reading', 'completed', 'dropped'],
                                                allowsMultiselect: true,
                                                labelResolver: (v) => __awaiter(this, void 0, void 0, function* () { return v.toUpperCase(); }),
                                                value: App.createDUIBinding({
                                                    get: () => __awaiter(this, void 0, void 0, function* () { var _a; return (_a = (yield this.stateManager.retrieve('lists'))) !== null && _a !== void 0 ? _a : ['reading']; }),
                                                    set: (v) => __awaiter(this, void 0, void 0, function* () { yield this.stateManager.store('lists', v); })
                                                })
                                            })
                                        ];
                                    })
                                })
                            ])
                        })
                    });
                    if (token == null) {
                        return [
                            settings,
                            App.createDUIOAuthButton({
                                id: 'login',
                                label: 'Login',
                                authorizeEndpoint: 'https://tracker.test/oauth/authorize',
                                clientId: 'client-1',
                                redirectUri: 'paperback://testAuth',
                                responseType: { type: 'pkce', pkceCodeLength: 64, pkceCodeMethod: 'plain', formEncodeGrant: true, tokenEndpoint: 'https://tracker.test/oauth/token' },
                                successHandler: (access, refresh) => __awaiter(this, void 0, void 0, function* () {
                                    yield this.stateManager.keychain.store('token', { access, refresh, expires: Date.now() + 3600000 });
                                })
                            })
                        ];
                    }
                    return [
                        settings,
                        App.createDUILabel({ id: 'status', label: 'Status', value: 'ok' }),
                        App.createDUIButton({ id: 'logout', label: 'Logout', onTap: () => __awaiter(this, void 0, void 0, function* () { yield this.stateManager.keychain.store('token', undefined); }) })
                    ];
                })
            });
        });
    }
    // ---- not part of the Paperback API: used by the host tests ----
    testLogin(token) {
        return __awaiter(this, void 0, void 0, function* () {
            yield this.stateManager.keychain.store('token', token);
            yield this.stateManager.store('prefs', { lists: ['reading', 'completed'], nsfw: true });
            return yield this.stateManager.retrieve('prefs');
        });
    }
    testState() {
        return __awaiter(this, void 0, void 0, function* () {
            return {
                token: yield this.stateManager.keychain.retrieve('token'),
                prefs: yield this.stateManager.retrieve('prefs'),
                lastError: yield this.stateManager.retrieve('lastError'),
                missing: (yield this.stateManager.retrieve('nope')) === undefined
            };
        });
    }
}
exports.TestTracker = TestTracker;

},{"@paperback/types":1,"querystring":2}]},{},[3])(3)
});
