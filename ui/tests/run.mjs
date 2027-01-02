// End-to-end UI tests: the real frontend (served by Vite) in headless Chrome,
// with the Rust backend replaced by ui/tests/fake-backend.js.
//
//   npm run test:ui [-- <scenario filter>]
//
// Needs Chrome or Chromium. Set CHROME to its path if it isn't found.

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import puppeteer from 'puppeteer-core';
import { build, createServer, preview } from 'vite';

const DIR = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(DIR, '../..');
const SHOTS = process.env.SHOTS ? path.resolve(process.env.SHOTS) : null;
const FAKE = fs.readFileSync(path.join(DIR, 'fake-backend.js'), 'utf8');
const only = process.argv[2];

function findChrome() {
  const candidates = [
    process.env.CHROME,
    '/usr/bin/google-chrome-stable',
    '/usr/bin/google-chrome',
    '/usr/bin/chromium',
    '/usr/bin/chromium-browser',
    'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
    'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
  ];
  const found = candidates.find((p) => p && fs.existsSync(p));
  if (!found) throw new Error('Chrome not found; set CHROME to its path');
  return found;
}

const results = [];
const check = (name, ok, detail = '') => {
  results.push({ name, ok });
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${name}${detail && !ok ? `  (${detail})` : ''}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Polls `f` until it returns something truthy (or time runs out). */
async function until(f, ms = 3000) {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    last = await f();
    if (last) return last;
    await sleep(50);
  }
  return last;
}

function svg(w, h, label) {
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">
<rect width="100%" height="100%" fill="hsl(${(label.length * 37) % 360} 30% 35%)"/>
<text x="50%" y="50%" font-size="${Math.min(w, h) / 6}" fill="#fff" text-anchor="middle" font-family="sans-serif">${label}</text></svg>`;
}

// PROD=1 tests the production build (what the app ships) instead of dev mode.
const server = process.env.PROD
  ? (await build({ configFile: path.join(ROOT, 'vite.config.ts'), logLevel: 'warn' }),
    await preview({ configFile: path.join(ROOT, 'vite.config.ts'), preview: { port: 0, strictPort: false }, logLevel: 'warn' }))
  : await createServer({ configFile: path.join(ROOT, 'vite.config.ts'), server: { port: 0, strictPort: false }, logLevel: 'warn' });
if (!process.env.PROD) await server.listen();
const BASE = server.resolvedUrls.local[0];
const browser = await puppeteer.launch({ executablePath: findChrome(), headless: true, args: ['--no-sandbox'] });

async function open(route, options = {}) {
  const page = await browser.newPage();
  await page.setViewport({ width: 1280, height: 860 });
  // SLOW_ALL=n: every page on an n-times slower CPU (as on slow CI machines).
  if (process.env.SLOW_ALL) await page.emulateCPUThrottling(+process.env.SLOW_ALL);
  // `expectedErrors`: page errors a test causes on purpose (matched by message).
  page.on('pageerror', (e) => {
    if (!(options.expectedErrors ?? []).some((m) => e.message.includes(m))) check(`no page errors (${route})`, false, e.message);
  });
  page.on('console', (m) => {
    if (m.type() === 'error' && !/502|Failed to load resource/.test(m.text())) console.log('   console:', m.text());
    // Svelte's runtime warnings point at real bugs (stale state and the like).
    if (m.type() === 'warn' && m.text().includes('[svelte]')) check(`no Svelte warnings (${route})`, false, `${m.text().split('\n')[0]} at ${new URL(page.url()).hash}`);
  });
  await page.setRequestInterception(true);
  page.on('request', (req) => {
    const url = new URL(req.url());
    if (url.host !== 'mock.test') return req.continue();
    const p = decodeURIComponent(url.pathname.split('/').slice(2).join('/'));
    const [kind, , b64] = p.split('/');
    if (kind === 'd') {
      // A downloaded page: `d/<base64url JSON [source, manga, chapter, index]>`.
      const [, , chapter, i] = JSON.parse(Buffer.from(p.split('/')[1].replace(/-/g, '+').replace(/_/g, '/'), 'base64').toString());
      return setTimeout(() => req.respond({ status: 200, contentType: 'image/svg+xml', body: svg(800, 2400, `saved ${chapter} ${i}`) }), 10);
    }
    if (kind !== 'i') return req.respond({ status: 404, body: 'no icon' });
    const real = new URL(Buffer.from(b64.replace(/-/g, '+').replace(/_/g, '/'), 'base64').toString());
    // Page 3 of chapter 2 fails until it's retried.
    if (real.pathname === '/c2/2.png' && !url.searchParams.get('attempt') && !options.noFailures) {
      return req.respond({ status: 502, contentType: 'text/plain', headers: { 'access-control-allow-origin': '*' }, body: 'cdn.test answered HTTP 500' });
    }
    const w = +real.searchParams.get('w');
    const h = +real.searchParams.get('h');
    const label = real.pathname.replace(/^\//, '').replace('.png', '');
    setTimeout(() => req.respond({ status: 200, contentType: 'image/svg+xml', body: svg(w, h, label) }), options.imageDelay ?? 30);
  });
  await page.evaluateOnNewDocument(`window.__FAKE_OPTIONS = ${JSON.stringify(options)};\n${FAKE}`);
  await page.goto(BASE + '#/' + route, { waitUntil: 'networkidle0' });
  return page;
}

const text = (page, sel) => page.$$eval(sel, (els) => els.map((e) => e.textContent.trim().replace(/\s+/g, ' ')));
const calls = (page, cmd) => page.evaluate((c) => window.__calls.filter((x) => x.cmd === c).map((x) => x.args), cmd);
const hash = (page) => page.evaluate(() => location.hash);
const shot = (page, name) => SHOTS && page.screenshot({ path: path.join(SHOTS, `${name}.png`) });

async function scenario(name, f) {
  if (only && !name.includes(only)) return;
  console.log(`\n== ${name}`);
  try {
    await f();
  } catch (e) {
    check(`${name}: no exception`, false, e.stack?.split('\n').slice(0, 3).join(' | '));
  }
}

if (SHOTS) fs.mkdirSync(SHOTS, { recursive: true });

// ---- browsing (Milestone 1) ----------------------------------------------------------------

await scenario('browse', async () => {
  const page = await open('browse');
  const names = await text(page, '.source .name');
  check('installed source listed', names.includes('Mock Source'), names.join(','));
  await page.close();

  const b = await open('browse/Mock');
  await sleep(600);
  const titles = await text(b, 'section h2');
  check('sections keep first-seen order after re-emit', JSON.stringify(titles) === '["Popular","Latest"]', titles.join(','));
  check('re-emitted section replaced', (await b.$$eval('section.featured .item', (e) => e.length)) === 6);
  await shot(b, 'browse');
  await b.close();
});

await scenario('view more', async () => {
  const page = await open('browse/Mock/section/latest?title=Latest');
  for (let i = 0; i < 8; i++) {
    await page.evaluate(() => document.querySelector('main').scrollTo({ top: 1e6 }));
    await sleep(250);
  }
  check('all pages loaded by scrolling', (await page.$$eval('.grid .cover', (e) => e.length)) === 36);
  const cursors = (await calls(page, 'view_more')).map((a) => JSON.stringify(a.cursor));
  check('cursors round-trip and stop at the end', JSON.stringify(cursors) === JSON.stringify(['null', '{"page":2}', '{"page":3}']), cursors.join(' '));
  await page.close();
});

await scenario('search', async () => {
  const page = await open('search/Mock?q=hero');
  await sleep(300);
  let s = await calls(page, 'search');
  check('title from the URL searched', s[0]?.query.title === 'hero' && s[0].cursor === null, JSON.stringify(s[0]));
  await page.click('.bar button[aria-expanded]');
  const tags = await page.$$('.tag');
  await tags[0].click(); // include
  await tags[0].click(); // exclude
  await tags[1].click(); // include
  await page.type('.field input', 'Oda');
  await page.click('.filter-actions .btn.primary');
  await sleep(500);
  s = await calls(page, 'search');
  const last = s[s.length - 1].query;
  check('filters sent', JSON.stringify(last.excluded_tags) === '[{"id":"action","label":"Action"}]'
    && JSON.stringify(last.included_tags) === '[{"id":"drama","label":"Drama"}]' && last.parameters.author === 'Oda' && last.title === 'hero', JSON.stringify(last));
  await page.close();
});

await scenario('places are kept across tabs', async () => {
  const page = await open('browse');
  if (process.env.SLOW) await page.emulateCPUThrottling(+process.env.SLOW);
  await until(async () => (await text(page, '.source .name')).length);
  await page.click('.source');
  await until(async () => (await text(page, 'section h2')).length === 2);
  check('home loaded once', (await calls(page, 'home_sections')).length === 1);
  await page.type('.search input', 'hero');
  await page.keyboard.press('Enter');
  await until(async () => (await page.$$('.grid .cover')).length);
  await page.click('.bar button[aria-expanded]');
  await (await page.$$('.tag'))[1].click();
  await page.click('.filter-actions .btn.primary');
  await until(async () => (await calls(page, 'search')).length >= 2);
  await until(async () => (await page.$$('.grid .cover')).length >= 12);
  await page.setViewport({ width: 1280, height: 420 });
  await page.evaluate(() => document.querySelector('main').scrollTo({ top: 300 }));
  await sleep(150);
  const searches = (await calls(page, 'search')).length;

  await page.click('nav .tab:nth-of-type(5)'); // Sources
  await until(async () => (await hash(page)) === '#/sources');
  await page.click('nav .tab:nth-of-type(4)'); // Browse
  await until(async () => (await page.$$('.grid .cover')).length);
  check('Browse tab returns to the search', (await hash(page)) === '#/search/Mock?q=hero', await hash(page));
  check('results shown without searching again', (await calls(page, 'search')).length === searches);
  check('filters kept', (await text(page, '.bar button[aria-expanded]'))[0] === 'Filters (1)', (await text(page, '.bar button[aria-expanded]'))[0]);
  await until(() => page.evaluate(() => document.querySelector('main').scrollTop === 300));
  const st = await page.evaluate(() => [document.querySelector('main').scrollTop, document.querySelector('main').scrollHeight, document.querySelector('main').clientHeight].join());
  check('scroll position kept', st.startsWith('300,'), st);

  // Into a title and back.
  await page.click('.grid .cover');
  await until(async () => (await hash(page)).startsWith('#/manga/'));
  check('a title opened from Browse keeps the Browse tab', (await text(page, 'nav .tab.active'))[0] === 'Browse');
  await sleep(100);
  check('a newly opened title starts at the top', await page.evaluate(() => document.querySelector('main').scrollTop === 0));
  await page.goBack();
  await until(async () => (await hash(page)) === '#/search/Mock?q=hero');
  await until(async () => (await page.$$('.grid .cover')).length);
  check('back to the results without searching again', (await calls(page, 'search')).length === searches);

  await page.click('.page-header a.btn'); // ← to the source's page
  await until(async () => (await hash(page)) === '#/browse/Mock' && (await text(page, 'section h2')).length === 2);
  check('source home not loaded again', (await calls(page, 'home_sections')).length === 1);
  await page.click('nav .tab.active');
  await until(async () => (await hash(page)) === '#/browse');
  check('the open tab goes to its first page', (await hash(page)) === '#/browse');
  await page.close();
});

await scenario('search all sources', async () => {
  const page = await open('browse', { otherSources: ['Down', 'Empty', 'Other'], searchFails: ['Down'], searchEmpty: ['Empty'] });
  await until(async () => (await text(page, '.source .name')).length === 4);
  await page.type('.search input', 'hero');
  await page.keyboard.press('Enter');
  await until(async () => (await hash(page)) === '#/search?q=hero');
  await until(async () => (await page.$$('section[data-source] .cover')).length === 12 && (await text(page, 'section[data-source="Down"]'))[0]?.includes('down'));
  const searched = (await calls(page, 'search')).map((c) => c.source).sort();
  check('every source searched', searched.join() === 'Down,Empty,Mock,Other', searched.join());
  const order = await page.$$eval('section[data-source]', (e) => e.map((s) => s.dataset.source));
  check('sources with no results last', order.at(-1) === 'Empty', order.join());
  check('a failing source shows its error', (await text(page, 'section[data-source="Down"]'))[0].includes('Down is down'), (await text(page, 'section[data-source="Down"]'))[0]);
  check('More links to that source', (await page.$eval('section[data-source="Mock"] .section-head a', (a) => a.getAttribute('href'))) === '#/search/Mock?q=hero');
  await shot(page, 'search-all');
  await page.click('section[data-source="Other"] .cover');
  await until(async () => (await hash(page)).startsWith('#/manga/Other/'));
  await page.goBack();
  await until(async () => (await page.$$('section[data-source] .cover')).length === 12);
  check('results shown again when coming back', (await page.$$('section[data-source] .cover')).length === 12);
  await page.close();

  const t = await open('browse', { tracker: true });
  await until(async () => (await text(t, '.source .name')).length);
  await t.evaluate(() => (location.hash = '#/search?q=x'));
  await until(async () => (await calls(t, 'search')).length);
  await sleep(200);
  check('trackers are not searched', (await calls(t, 'search')).every((c) => c.source !== 'Tracky'));
  await t.close();
});

await scenario('back and forward', async () => {
  const page = await open('', { setup: [['save', 'm1']] });
  const active = async () => (await text(page, 'nav .tab.active'))[0];
  await until(async () => (await page.$$('.grid .cover, .library .cover, a.cover')).length);
  await page.click('a.cover');
  await until(async () => (await hash(page)) === '#/manga/Mock/m1');
  check('a title from the library is under Library', (await active()) === 'Library');
  await page.click('nav .tab:nth-of-type(5)'); // Sources
  await until(async () => (await hash(page)) === '#/sources');
  await until(async () => (await active()) === 'Sources');
  check('Sources tab lit', (await active()) === 'Sources', await active());
  await page.goBack();
  await until(async () => (await hash(page)) === '#/manga/Mock/m1');
  check('back to the title lights Library again', (await active()) === 'Library', await active());
  await page.goForward();
  await until(async () => (await hash(page)) === '#/sources');
  check('forward lights Sources again', (await active()) === 'Sources', await active());
  await page.goBack();
  await until(async () => (await hash(page)) === '#/manga/Mock/m1');

  // The reader: chapters replace each other; leaving goes back, not forward.
  await until(async () => (await text(page, '.chapters li')).length);
  await page.evaluate(() => (location.hash = '#/read/Mock/m1/c1'));
  await until(async () => (await hash(page)) === '#/read/Mock/m1/c1');
  await sleep(300);
  await page.keyboard.press(']');
  await until(async () => (await hash(page)) === '#/read/Mock/m1/c2');
  await page.goBack();
  await until(async () => (await hash(page)) === '#/manga/Mock/m1');
  check('back from the reader skips the chapters read', (await hash(page)) === '#/manga/Mock/m1');
  check('and keeps the Library tab', (await active()) === 'Library', await active());

  await page.evaluate(() => (location.hash = '#/read/Mock/m1/c1'));
  await until(async () => (await hash(page)) === '#/read/Mock/m1/c1');
  await sleep(300);
  await page.keyboard.press('Escape');
  await until(async () => (await hash(page)) === '#/manga/Mock/m1');
  await page.goBack();
  await until(async () => (await hash(page)) !== '#/manga/Mock/m1');
  check('after Esc, back leaves the title (not into the reader)', (await hash(page)) === '#/', await hash(page));
  check('Library lit', (await active()) === 'Library');
  await page.close();

  // Opened straight into the reader (as from Continue reading on another
  // page): leaving shows the title, and back goes to where it came from.
  const r = await open('updates');
  await r.evaluate(() => (location.hash = '#/read/Mock/m1/c1'));
  await until(async () => (await hash(r)) === '#/read/Mock/m1/c1');
  await sleep(300);
  await r.click('header a.btn.ghost');
  await until(async () => (await hash(r)) === '#/manga/Mock/m1');
  await r.goBack();
  await until(async () => (await hash(r)) === '#/updates');
  check('reader opened from Updates: back after leaving returns there', (await hash(r)) === '#/updates');
  await r.close();
});

await scenario('layout uses the window', async () => {
  const setup = [['save', 'm1'], ['save', 'm2', { title: 'Another' }], ['progress', 'm1', 'c2', 9, 30]];
  for (const [w, h, name] of [[2560, 1440, 'wide'], [1080, 1920, 'tall'], [1280, 860, 'normal']]) {
    const page = await open('', { setup });
    await page.setViewport({ width: w, height: h });
    await until(async () => (await page.$$('a.cover')).length >= 3);
    await sleep(200);
    const right = await page.$eval('.check .btn', (b) => b.getBoundingClientRect().right);
    check(`${name}: header reaches the right edge`, w - right < 60, `${right} of ${w}`);
    const cover = await page.$eval('a.cover', (c) => c.getBoundingClientRect().width);
    check(`${name}: cover size fits the window`, cover >= 128 && cover <= 260, String(cover));
    await shot(page, `layout-library-${name}`);
    await page.evaluate(() => (location.hash = '#/browse/Mock'));
    await until(async () => (await text(page, 'section h2')).length === 2);
    await sleep(200);
    await shot(page, `layout-browse-${name}`);
    await page.evaluate(() => (location.hash = '#/manga/Mock/m1'));
    await until(async () => (await text(page, '.chapters li')).length);
    await shot(page, `layout-manga-${name}`);
    await page.close();
  }
});

await scenario('settings page', async () => {
  const page = await open('', { defaultSettings: { mode: 'paged' } });
  await page.click('nav .settings-tab');
  await until(async () => (await hash(page)) === '#/settings');
  await until(async () => (await page.$$('[data-setting]')).length);
  const checked = (k) => page.$eval(`[data-setting="${k}"] input:checked`, (i) => i.value);
  check('Settings tab lit', (await text(page, 'nav .tab.active'))[0] === 'Settings');
  check('shows the saved default mode', (await checked('mode')) === 'paged');
  await page.click('[data-setting="mode"] input[value="strip"]');
  await page.click('[data-setting="direction"] input[value="ltr"]');
  await page.click('[data-setting="chapterOrder"] input[value="oldest"]');
  await until(async () => (await page.evaluate(() => window.__fake.defaults()))?.chapterOrder === 'oldest');
  const d = await page.evaluate(() => window.__fake.defaults());
  check('defaults saved', d.mode === 'strip' && d.direction === 'ltr' && d.chapterOrder === 'oldest', JSON.stringify(d));
  check('one mode checked', (await page.$$('[data-setting="mode"] input:checked')).length === 1);
  check('storage moved here', (await text(page, '[data-section="storage"] .line span'))[0]?.startsWith('Image cache'));
  await until(async () => (await text(page, 'section.about .line')).length);
  check('About shows the version', (await text(page, 'section.about .line'))[0].includes('0.1.0'));
  await clickText(page, 'section.about .btn', 'Project page');
  await clickText(page, 'section.about .btn', 'Report a bug');
  await clickText(page, 'section.about .btn', 'Open folder');
  await until(async () => (await calls(page, 'open_folder')).length);
  const links = (await calls(page, 'open_link')).map((c) => c.url);
  check(
    'About opens the project page and issues',
    links.join() === 'https://github.com/TheyCallMePBJ/screentone,https://github.com/TheyCallMePBJ/screentone/issues',
    links.join(),
  );
  check('About opens the log folder', (await calls(page, 'open_folder'))[0]?.which === 'logs');
  await shot(page, 'settings');

  // New defaults apply to titles that didn't change their own.
  await page.evaluate(() => (location.hash = '#/manga/Mock/m1'));
  await until(async () => (await text(page, '.chapters li')).length);
  check('chapter order default applied', (await text(page, '.chapters-head button'))[0] === 'Oldest first');
  await page.close();
});

await scenario('one series from several sources', async () => {
  const page = await open('manga/Mock/m1', { otherSources: ['Other', 'Third'], setup: [['save', 'm1']] });
  await until(async () => (await text(page, '.sources li')).length);
  check('sources panel for a library title', (await text(page, '.sources li .name')).join() === 'Mock Source');
  await clickText(page, '.chapters li button', 'Read up to here');
  await until(() => page.evaluate(() => [...document.querySelectorAll('.chapters li.read')].length > 0));

  await clickText(page, '.sources .btn', 'Add another source');
  await until(async () => (await page.$$('dialog .group[data-source="Other"] .result')).length);
  check('searches the other sources with the title', (await page.$eval('dialog .search input', (i) => i.value)) === 'Manga m1');
  check('sources already added are left out', !(await page.$('dialog .group[data-source="Mock"]')));
  await shot(page, 'add-source');
  await page.click('dialog .group[data-source="Other"] .result');
  await until(async () => (await text(page, '.sources li')).length === 2);
  check('panel lists both', (await text(page, '.sources li .name')).join() === 'Mock Source,Other Source');
  check('first is main', (await text(page, '.sources li .badge'))[0] === 'Main');
  const attach = (await calls(page, 'attach_source'))[0];
  check('attach sent the picked title', attach?.otherSource === 'Other' && attach.otherManga === 's1-0', JSON.stringify(attach));

  // The other source's page: same entry, read chapters shared.
  const before = await page.evaluate(() => history.length);
  await page.click('.sources li a.name');
  await until(async () => (await hash(page)).startsWith('#/manga/Other/'));
  await until(async () => (await text(page, '.chapters li')).length);
  check('switching sources replaces the page in history', (await page.evaluate(() => history.length)) === before);
  check('in library from the other source too', (await text(page, '.actions button'))[0] === '✓ In library');
  const readHere = await page.$$eval('.chapters li.read', (e) => e.length);
  check('chapters read on Mock count here', readHere > 0, String(readHere));
  check('library shows one entry', (await page.evaluate(() => window.__TAURI_INTERNALS__.invoke('library'))).length === 1);

  await until(async () => (await text(page, '.sources .btn')).includes('Make main'));
  await clickText(page, '.sources .btn', 'Make main');
  await until(async () => (await text(page, '.sources li .name'))[0] === 'Other Source');
  check('made main', (await text(page, '.sources li .name')).join() === 'Other Source,Mock Source');
  await clickText(page, '.sources .btn', 'Remove');
  await until(async () => (await text(page, '.sources li')).length <= 1);
  check('removed the source from the series', (await text(page, '.sources li')).length <= 1);
  await page.close();
});

await scenario('a series opens on its main source', async () => {
  const page = await open('manga/Mock/m1', { otherSources: ['Other'], setup: [['save', 'm1']] });
  await until(async () => (await text(page, '.sources li')).length);
  await clickText(page, '.sources .btn', 'Add another source');
  await until(async () => (await page.$$('dialog .group[data-source="Other"] .result')).length);
  await page.click('dialog .group[data-source="Other"] .result');
  await until(async () => (await text(page, '.sources li')).length === 2);
  // Read partway into a chapter on the other source.
  const otherChapter = await page.evaluate(async () => {
    const invoke = window.__TAURI_INTERNALS__.invoke;
    const list = await invoke('chapters', { source: 'Other', manga: 's1-0' });
    await invoke('save_progress', { source: 'Other', manga: 's1-0', chapter: list[0].id, page: 4, pages: 20 });
    return list[0].id;
  });

  await page.evaluate(() => (location.hash = '#/'));
  await until(async () => (await page.$$('.grid a.cover')).length);
  const cover = await page.$eval('.grid a.cover', (a) => a.getAttribute('href'));
  check('the library opens the main source', cover === '#/manga/Mock/m1', cover);
  const cont = await page.$eval('.row a.cover', (a) => a.getAttribute('href')).catch(() => null);
  check('continue reading stays on the source read last', cont === `#/read/Other/s1-0/${otherChapter}`, cont);

  await page.click('.grid a.cover');
  await until(async () => (await text(page, '.actions .continue')).length);
  const button = (await text(page, '.actions .continue'))[0];
  const link = await page.$eval('.actions .continue', (a) => a.getAttribute('href'));
  check("the main source's Continue leads to the source read last", link === `#/read/Other/s1-0/${otherChapter}`, link);
  check('and says where', button.startsWith('Continue on Other Source · '), button);
  await page.close();
});

await scenario('tabs and the ← button', async () => {
  // The reported steps: a saved title, Sources, a tracker's settings, ←, Library.
  const page = await open('', { tracker: true, setup: [['save', 'm1']] });
  const active = async () => (await text(page, 'nav .tab.active'))[0];
  await until(async () => (await page.$$('.grid a.cover')).length);
  await until(async () => (await page.$$('.grid a.cover')).length);
  await page.click('.grid a.cover');
  await until(async () => (await hash(page)) === '#/manga/Mock/m1');
  await until(async () => (await text(page, '.tracking p.muted')).length);
  check(
    'tracker login hint links to Sources',
    (await page.$eval('.tracking p.muted a', (a) => a.getAttribute('href'))) === '#/sources',
  );
  await page.click('nav .tab:nth-of-type(5)'); // Sources
  await until(async () => (await text(page, '.list a.btn')).length);
  await page.click('.list a.btn'); // Tracky's Settings
  await until(async () => (await hash(page)) === '#/sources/Tracky/settings');
  await until(async () => (await text(page, '.page-header .btn')).some((t) => t.includes('Back')));
  await clickText(page, '.page-header .btn', 'Back');
  await until(async () => (await hash(page)) === '#/sources');
  check('← on a source\'s settings goes to Sources', (await hash(page)) === '#/sources');
  await page.click('nav .tab:nth-of-type(2)'); // Library
  await until(async () => (await hash(page)) === '#/manga/Mock/m1');
  await until(async () => (await active()) === 'Library');
  check('Library tab reopens the title under Library', (await active()) === 'Library', await active());
  await page.click('nav .tab:nth-of-type(2)');
  await until(async () => (await hash(page)) === '#/');
  check('clicking Library again shows the library', (await hash(page)) === '#/');

  // ← on a title goes up to where it was opened from, even when reopened
  // from its tab.
  await page.click('nav .tab:nth-of-type(5)');
  await until(async () => (await hash(page)) === '#/sources');
  await page.click('nav .tab:nth-of-type(2)');
  await until(async () => (await hash(page)) === '#/');
  await until(async () => (await page.$$('.grid a.cover')).length);
  await page.click('.grid a.cover');
  await until(async () => (await hash(page)) === '#/manga/Mock/m1');
  await page.click('nav .tab:nth-of-type(3)'); // Updates
  await until(async () => (await hash(page)) === '#/updates');
  await page.click('nav .tab:nth-of-type(2)'); // back to the title
  await until(async () => (await hash(page)) === '#/manga/Mock/m1');
  await until(async () => (await page.$$('.page-header .btn')).length);
  await page.click('.page-header .btn');
  await until(async () => (await hash(page)) === '#/');
  check('← on a title reopened by its tab goes to the library', (await hash(page)) === '#/', await hash(page));
  await page.close();

  // From a search, through the reader and back.
  const s = await open('search/Mock?q=hero');
  await until(async () => (await s.$$('.grid .cover')).length);
  await s.click('.grid .cover');
  await until(async () => (await hash(s)).startsWith('#/manga/Mock/'));
  const title = await hash(s);
  await until(async () => (await text(s, '.chapters li')).length);
  await s.click('.chapters li a');
  await until(async () => (await hash(s)).startsWith('#/read/'));
  await sleep(300);
  await s.keyboard.press('[');
  await sleep(200);
  await s.keyboard.press('Escape');
  await until(async () => (await hash(s)) === title);
  await s.click('.page-header .btn');
  await until(async () => (await hash(s)) === '#/search/Mock?q=hero');
  check('← on a title goes to the search it came from, after reading', (await hash(s)) === '#/search/Mock?q=hero', await hash(s));
  await s.click('.page-header a.btn');
  await until(async () => (await hash(s)) === '#/browse/Mock');
  check('← on a search goes to its source', (await hash(s)) === '#/browse/Mock');
  await s.close();
});

await scenario('touch', async () => {
  const prefs = { mode: 'paged', direction: 'ltr', spread: 'single', fit: 'height', stripWidth: 900, stripGap: 0 };
  const page = await open('read/Mock/m1/c1', { prefs });
  await page.setViewport({ width: 1280, height: 860, hasTouch: true });
  const cdp = await page.createCDPSession();
  const touch = (type, pts) => cdp.send('Input.dispatchTouchEvent', { type, touchPoints: pts.map(([x, y], id) => ({ x, y, id })) });
  /** One finger from `a` to `b`. */
  const drag = async (a, b, steps = 6) => {
    await touch('touchStart', [a]);
    for (let i = 1; i <= steps; i++) await touch('touchMove', [[a[0] + ((b[0] - a[0]) * i) / steps, a[1] + ((b[1] - a[1]) * i) / steps]]);
    await touch('touchEnd', []);
    await sleep(150);
  };
  /** Two fingers around `c`, spreading from `d0` apart to `d1`. */
  const pinch = async (c, d0, d1, steps = 6) => {
    const at = (d) => [[c[0] - d / 2, c[1]], [c[0] + d / 2, c[1]]];
    await touch('touchStart', at(d0));
    for (let i = 1; i <= steps; i++) await touch('touchMove', at(d0 + ((d1 - d0) * i) / steps));
    await touch('touchEnd', []);
    await sleep(150);
  };
  const tap = async (p) => {
    await touch('touchStart', [p]);
    await touch('touchEnd', []);
  };
  const shown = () => page.$$eval('.spread img.page-img', (e) => e.map((i) => i.alt).join(','));
  const scale = () =>
    page.$eval('.spread', (e) => {
      const m = getComputedStyle(e).transform;
      return m === 'none' ? 1 : new DOMMatrix(m).a;
    });

  await until(async () => (await shown()) === 'Page 1');
  await drag([900, 400], [300, 410]);
  await until(async () => (await shown()) === 'Page 2');
  check('touch marks the input as touch', (await page.evaluate(() => document.documentElement.dataset.input)) === 'touch');
  check('swiping left turns to the next page (left to right)', (await shown()) === 'Page 2', await shown());
  await drag([300, 400], [900, 400]);
  await until(async () => (await shown()) === 'Page 1');
  check('swiping right goes back', (await shown()) === 'Page 1', await shown());
  await drag([640, 200], [650, 600]);
  check('an up-down drag doesn\'t turn the page', (await shown()) === 'Page 1', await shown());
  await tap([1150, 430]);
  await until(async () => (await shown()) === 'Page 2');
  check('tapping the right side turns the page', (await shown()) === 'Page 2');
  await tap([120, 430]);
  await until(async () => (await shown()) === 'Page 1');
  check('tapping the left side goes back', (await shown()) === 'Page 1');
  const bar = async () => !!(await page.$('header.bar'));
  const had = await bar();
  await tap([640, 430]);
  await until(async () => (await bar()) !== had);
  check('tapping the middle shows or hides the toolbar', (await bar()) !== had);
  await tap([640, 430]);
  await until(async () => (await bar()) === had);
  await sleep(300);

  await tap([640, 430]);
  await sleep(60);
  await tap([642, 432]);
  await until(async () => (await scale()) > 1.5);
  check('double tap zooms in', (await scale()) > 1.5, String(await scale()));
  const uiBefore = await page.$('header.bar');
  await sleep(400);
  check('a double tap doesn\'t also toggle the toolbar', !!(await page.$('header.bar')) === !!uiBefore);
  await tap([640, 430]);
  await sleep(60);
  await tap([640, 430]);
  await until(async () => (await scale()) === 1);
  check('double tap again zooms out', (await scale()) === 1);

  await pinch([640, 430], 100, 300);
  const z = await scale();
  check('pinch zooms the page', z > 2.5 && z <= 4, String(z));
  check('pinch keeps the page', (await shown()) === 'Page 1');
  const before = await page.$eval('.spread', (e) => new DOMMatrix(getComputedStyle(e).transform).e);
  await drag([600, 400], [900, 400]);
  const after = await page.$eval('.spread', (e) => new DOMMatrix(getComputedStyle(e).transform).e);
  check('one finger pans the zoomed page', after > before, `${before} → ${after}`);
  check('panning doesn\'t turn the page', (await shown()) === 'Page 1');
  await pinch([640, 430], 300, 60);
  await until(async () => (await scale()) === 1);
  check('pinching back out returns to fit', (await scale()) === 1);
  await page.keyboard.press('ArrowRight');
  await sleep(200);
  check('the app itself never zooms', (await page.evaluate(() => visualViewport.scale)) === 1);

  // The settings menu closes on a tap or click outside it, without turning the page.
  const menu = async () => !!(await page.$('.settings'));
  if (!(await page.$('header.bar'))) await page.keyboard.press('m');
  await until(async () => !!(await page.$('header.bar')));
  const pageNow = await shown();
  await clickText(page, 'header.bar .btn', 'Settings');
  await until(menu);
  await tap([300, 500]);
  await until(async () => !(await menu()));
  await sleep(400);
  check('a tap outside closes the reader menu', !(await menu()));
  check('…without turning the page', (await shown()) === pageNow, await shown());
  check('…or hiding the bar', !!(await page.$('header.bar')));
  await clickText(page, 'header.bar .btn', 'Settings');
  await until(menu);
  await sleep(700);
  await page.mouse.click(150, 500);
  await until(async () => !(await menu()));
  await sleep(200);
  check('a click outside closes it too, without turning the page', (await shown()) === pageNow, await shown());
  await clickText(page, 'header.bar .btn', 'Settings');
  await until(menu);
  await page.keyboard.press('m');
  await until(async () => !(await menu()));
  check('hiding the bar closes the menu', !(await menu()) && !(await page.$('header.bar')));

  // Right to left: a swipe the other way goes forward.
  await page.close();

  const rtl = await open('read/Mock/m1/c1', { prefs: { ...prefs, direction: 'rtl' } });
  await rtl.setViewport({ width: 1280, height: 860, hasTouch: true });
  const c2 = await rtl.createCDPSession();
  const t2 = (type, pts) => c2.send('Input.dispatchTouchEvent', { type, touchPoints: pts.map(([x, y], id) => ({ x, y, id })) });
  await until(async () => (await rtl.$$('.spread img.page-img')).length);
  await t2('touchStart', [[300, 400]]);
  for (let i = 1; i <= 6; i++) await t2('touchMove', [[300 + i * 100, 400]]);
  await t2('touchEnd', []);
  await until(async () => (await rtl.$$eval('.spread img.page-img', (e) => e.map((i) => i.alt).join(','))) === 'Page 2');
  check('right to left: swiping right goes forward', true);
  await rtl.close();

  // Long strip: a pinch widens the strip around the fingers.
  const s = await open('read/Mock/m1/c1', { prefs: { ...prefs, mode: 'strip' } });
  await s.setViewport({ width: 1280, height: 860, hasTouch: true });
  const c3 = await s.createCDPSession();
  const t3 = (type, pts) => c3.send('Input.dispatchTouchEvent', { type, touchPoints: pts.map(([x, y], id) => ({ x, y, id })) });
  await until(async () => (await s.$$('.strip .slot img')).length);
  await sleep(300);
  const width = () => s.$eval('.strip', (e) => e.getBoundingClientRect().width);
  const w0 = await width();
  await t3('touchStart', [[540, 430], [740, 430]]);
  for (let i = 1; i <= 6; i++) await t3('touchMove', [[540 - i * 30, 430], [740 + i * 30, 430]]);
  await t3('touchEnd', []);
  await sleep(150);
  const w1 = await width();
  check('pinch widens the strip', w1 > w0 * 1.5, `${w0} → ${w1}`);
  check('the strip can be panned sideways', await s.$eval('.scroller', (e) => e.scrollWidth > e.clientWidth && e.scrollLeft > 0));
  await t3('touchStart', [[640, 430]]);
  await t3('touchEnd', []);
  await sleep(60);
  await t3('touchStart', [[640, 430]]);
  await t3('touchEnd', []);
  await until(async () => Math.abs((await width()) - w0) < 2);
  check('double tap returns the strip to its width', Math.abs((await width()) - w0) < 2, String(await width()));
  await s.close();

  // Buttons that need hover show while using touch.
  const m = await open('manga/Mock/m1');
  await m.setViewport({ width: 1280, height: 860, hasTouch: true });
  await until(async () => (await m.$$('.chapters li')).length);
  const vis = () => m.$eval('.chapters li .row-actions .extra', (b) => (getComputedStyle(b).opacity === '0' ? 'hidden' : 'visible'));
  await m.mouse.move(5, 5);
  await sleep(50);
  check('with a mouse, row buttons wait for hover', (await vis()) === 'hidden');
  const c4 = await m.createCDPSession();
  await c4.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x: 640, y: 30, id: 0 }] });
  await c4.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
  await until(async () => (await vis()) === 'visible');
  check('with touch, row buttons are always shown', (await vis()) === 'visible');
  await sleep(900);
  await m.mouse.move(20, 20);
  await m.mouse.move(30, 30);
  await until(async () => (await vis()) === 'hidden');
  check('moving the mouse goes back to mouse styles', (await vis()) === 'hidden');
  const btnHeight = () => m.$eval('.chapters li .row-actions .btn', (b) => b.getBoundingClientRect().height);
  const touchHeight = await btnHeight();
  check('buttons keep their touch size with the mouse (no layout shift)', touchHeight >= 36, String(touchHeight));

  // The action row wraps and a long Continue label shortens, within its column.
  await m.setViewport({ width: 1700, height: 860, hasTouch: true });
  await until(async () => (await m.$$('.actions .btn')).length >= 2);
  const fits = await m.evaluate(() => {
    const span = document.querySelector('.actions .continue span');
    if (span) span.textContent = 'Continue · Ch. 1 - Seven Days Before School Starts, and then a good deal more besides';
    const about = document.querySelector('.about').getBoundingClientRect();
    return [...document.querySelectorAll('.actions .btn')].every((b) => b.getBoundingClientRect().right <= about.right + 1);
  });
  check('manga page buttons stay inside their column', fits);
  await shot(m, 'touch-chapters');
  await m.close();
});

await scenario('errors are shown and logged', async () => {
  // A save that fails in the background shows once, counting repeats.
  const page = await open('read/Mock/m1/c1', {
    prefs: { mode: 'paged', direction: 'ltr', spread: 'single', fit: 'height', stripWidth: 900, stripGap: 0 },
    expectedErrors: ['boom'],
  });
  await until(async () => (await page.$$('.spread img.page-img')).length);
  // Let the save from opening the chapter land first; only later ones fail.
  await sleep(1200);
  await page.evaluate(() => window.__fake.fail('save_progress', { kind: 'other', message: 'library database: disk is full' }));
  for (let i = 0; i < 2; i++) {
    const before = (await calls(page, 'save_progress')).length;
    await page.keyboard.press('ArrowRight');
    await until(async () => (await calls(page, 'save_progress')).length > before);
  }
  await until(async () => (await text(page, '.toast strong')).length);
  await until(async () => /×[2-9]/.test((await text(page, '.toast strong'))[0] ?? ''));
  const toasts = await text(page, '.toast');
  check('a failed progress save is shown', toasts[0]?.includes("Couldn't save your reading progress") && toasts[0].includes('disk is full'), toasts.join(' | '));
  check('repeats count up instead of stacking', toasts.length === 1 && /×[2-9]/.test(toasts[0]), toasts.join(' | '));
  check('the failure goes in the log', (await calls(page, 'log_ui_error')).some((c) => c.message.includes('disk is full')));
  await shot(page, 'toast');
  await page.click('.toast button');
  await until(async () => !(await page.$('.toast')));
  check('a message can be dismissed', !(await page.$('.toast')));

  // Promise failures nothing handled are shown too.
  await page.evaluate(() => setTimeout(() => Promise.reject(new Error('boom'))));
  await until(async () => (await text(page, '.toast')).some((t) => t.includes('boom')));
  check('unhandled failures are shown', true);
  await page.close();

  // Error boxes say what kind of failure it was.
  const s = await open('search/Mock?q=hero');
  await s.evaluate(() => window.__fake.fail('search', { kind: 'network', message: 'request to https://mock.test/search failed: dns error' }));
  await s.evaluate(() => (location.hash = '#/search/Mock?q=villain'));
  await until(async () => (await text(s, '.notice strong')).length);
  check('network failures say the site couldn\'t be reached', (await text(s, '.notice strong'))[0] === "Couldn't reach the site.", (await text(s, '.notice strong'))[0]);
  await s.evaluate(() => window.__fake.fail('search', { kind: 'timeout', message: 'Mock.search timed out after 90s' }));
  await clickText(s, '.notice .btn', 'Try again');
  await until(async () => (await text(s, '.notice strong'))[0] === 'The site took too long to answer.');
  check('timeouts say so', (await text(s, '.notice strong'))[0] === 'The site took too long to answer.');
  await s.close();

  // Failed background checks show in the library and on the title.
  const lib = await open('', { setup: [['save', 'm1'], ['save', 'm2'], ['checkError', 'm2', 'Mock.chapters timed out after 90s']] });
  await until(async () => (await text(lib, '.failures summary')).length);
  check('the library lists titles whose check failed', (await text(lib, '.failures summary'))[0] === "1 title couldn't be checked");
  await lib.evaluate(() => (location.hash = '#/manga/Mock/m2'));
  await until(async () => (await text(lib, '.chapters li')).length);
  await until(async () => (await text(lib, '.refresh-failed')).length);
  check('the title shows its failed check', (await text(lib, '.refresh-failed'))[0]?.includes('timed out'));

  // A refresh that fails keeps the stored list.
  await lib.evaluate(() => window.__fake.fail('chapters', { kind: 'network', message: 'request to https://mock.test failed: offline' }));
  const count = (await text(lib, '.chapters li')).length;
  await clickText(lib, '.chapters-head .btn', 'Refresh');
  await until(async () => (await text(lib, '.refresh-failed'))[0]?.includes('offline'));
  check('a failed refresh keeps the saved chapters', (await text(lib, '.chapters li')).length === count && count > 0);
  check('…and says the refresh failed', (await text(lib, '.refresh-failed'))[0].startsWith("Couldn't refresh the chapter list"));
  await lib.close();
});

await scenario('app updates', async () => {
  const page = await open('settings');
  const line = () => page.$eval('[data-setting="appUpdates"]', (e) => e.textContent.replace(/\s+/g, ' ').trim());
  await until(async () => !!(await page.$('[data-setting="appUpdates"]')));
  await clickText(page, '[data-setting="appUpdates"] .btn', 'Check for updates');
  await until(async () => (await line()).includes('latest version'));
  check('no update: says this is the latest', (await line()).includes('This is the latest version.'));
  check('no banner without an update', !(await page.$('.banner')));

  const release = 'https://github.com/TheyCallMePBJ/screentone/releases/tag/v0.2.0';
  await page.evaluate((page) => (window.__fake.appUpdate = { version: '0.2.0', notes: 'Fixes', can_install: true, page }), release);
  await clickText(page, '[data-setting="appUpdates"] .btn', 'Check for updates');
  await until(async () => !!(await page.$('.banner')));
  check('an update shows the banner', (await text(page, '.banner strong'))[0] === 'screentone 0.2.0 is out.');
  check('…and in Settings', (await line()).includes('Version 0.2.0 is out.'));
  await shot(page, 'update-banner');
  await clickText(page, '.banner .btn', "What's new");
  await until(async () => (await calls(page, 'open_link')).length);
  check("What's new opens the release", (await calls(page, 'open_link'))[0]?.url === release);
  await clickText(page, '.banner .btn', 'Install and restart');
  await until(async () => (await calls(page, 'install_app_update')).length);
  check('Install and restart installs', (await calls(page, 'install_app_update')).length === 1);
  await clickText(page, '.banner .btn', 'Later');
  await until(async () => !(await page.$('.banner')));
  check('Later hides the banner', !(await page.$('.banner')));
  await page.close();

  // A copy not installed from a package is sent to the release page.
  const dev = await open('settings', { appUpdate: { version: '0.2.0', notes: null, can_install: false, page: release } });
  await until(async () => !!(await dev.$('[data-setting="appUpdates"]')));
  await clickText(dev, '[data-setting="appUpdates"] .btn', 'Check for updates');
  await until(async () => !!(await dev.$('.banner')));
  check('without a package: Download instead of Install', (await text(dev, '.banner .btn')).includes('Download') && !(await text(dev, '.banner .btn')).includes('Install and restart'));
  await clickText(dev, '.banner .btn', 'Download');
  await until(async () => (await calls(dev, 'open_link')).length);
  check('Download opens the release page', (await calls(dev, 'open_link'))[0]?.url === release);
  check('the startup check is off for development builds', (await calls(dev, 'check_app_update')).length === 1);
  await dev.close();

  // A copy from a distribution package (the AUR) is updated by its package manager.
  const aur = await open('settings', { appUpdate: { version: '0.2.0', notes: null, can_install: false, managed_by: 'the AUR', page: release } });
  await until(async () => !!(await aur.$('[data-setting="appUpdates"]')));
  await clickText(aur, '[data-setting="appUpdates"] .btn', 'Check for updates');
  await until(async () => !!(await aur.$('.banner')));
  const buttons = await text(aur, '.banner .btn');
  check('from a package: no Install or Download', !buttons.includes('Install and restart') && !buttons.includes('Download'), buttons.join());
  check('the banner says to use the package manager', (await text(aur, '.banner .text'))[0]?.includes('Update it with your package manager (this copy came from the AUR).'), (await text(aur, '.banner .text'))[0]);
  const status = (await text(aur, '[data-setting="appUpdates"] .path > span'))[0];
  check('so does Settings', status?.includes('package manager') && status.includes('the AUR'), status);
  await shot(aur, 'update-aur');
  await aur.close();
});

await scenario('library categories', async () => {
  // m1 in Reading, m2 in Later, m3 in none; m1 started, m3 all read.
  const page = await open('', {
    categories: ['Reading', 'Later'],
    setup: [
      ['save', 'm1'],
      ['save', 'm2'],
      ['save', 'm3'],
      ['categorise', 'm1', 'Reading'],
      ['categorise', 'm2', 'Later'],
      ['progress', 'm1', 'c1', 29, 30],
      ...['c1', 'c2', 'c3', 'c4', 'c5'].map((c) => ['progress', 'm3', c, 0, 1]),
    ],
  });
  const titles = async () => (await text(page, '.grid .cover .title, .grid a.cover')).map((t) => t.trim());
  const shownIds = () => page.$$eval('.grid a.cover', (as) => as.map((a) => decodeURIComponent(a.getAttribute('href')).split('/').pop()).sort().join());
  await until(async () => (await text(page, '.tabs .chip')).length);
  check('a tab per category, plus All and No category', (await text(page, '.tabs .chip')).map((t) => t.replace(/\s+/g, ' ').trim()).join('|') === 'All 3|Reading 1|Later 1|No category 1', (await text(page, '.tabs .chip')).join('|'));
  await clickText(page, '.tabs .chip', 'Reading');
  await until(async () => (await shownIds()) === 'm1');
  check('a category tab shows its titles', (await shownIds()) === 'm1');
  await clickText(page, '.tabs .chip', 'No category');
  await until(async () => (await shownIds()) === 'm3');
  check('No category shows the rest', (await shownIds()) === 'm3');
  await clickText(page, '.tabs .chip', 'All');
  await until(async () => (await shownIds()) === 'm1,m2,m3');

  // How far along: m1 started, m2 not, m3 all read.
  await clickText(page, '.shows .chip', 'In progress');
  await until(async () => (await shownIds()) === 'm1');
  check('In progress', (await shownIds()) === 'm1', await shownIds());
  await clickText(page, '.shows .chip', 'Not started');
  await until(async () => (await shownIds()) === 'm2');
  check('Not started', (await shownIds()) === 'm2', await shownIds());
  await clickText(page, '.shows .chip', 'Caught up');
  await until(async () => (await shownIds()) === 'm3');
  check('Caught up', (await shownIds()) === 'm3', await shownIds());
  await page.reload();
  await until(async () => (await text(page, '.shows .chip.active')).length);
  check('the choice is remembered', (await text(page, '.shows .chip.active'))[0] === 'Caught up');
  await clickText(page, '.shows .chip', 'All');
  await until(async () => (await shownIds()) === 'm1,m2,m3');
  await shot(page, 'categories');

  // Put a title in categories from its page, making one on the way.
  await page.evaluate(() => (location.hash = '#/manga/Mock/m3'));
  await until(async () => (await text(page, '.categories')).length);
  check('the title page says it has none', (await text(page, '.categories .muted'))[0] === 'Not in a category');
  await clickText(page, '.categories .btn', 'Add to a category');
  await until(async () => (await page.$$('dialog .choices input')).length === 2);
  await page.click('dialog .choices li:nth-child(2) input');
  await until(async () => (await text(page, '.categories .muted'))[0] === 'In Later');
  await page.type('dialog .new input', 'Favourites');
  await page.click('dialog .new button');
  await until(async () => (await text(page, '.categories .muted'))[0] === 'In Later · Favourites');
  check('picking and making categories from the title page', (await text(page, '.categories .muted'))[0] === 'In Later · Favourites');
  await page.type('dialog .new input', 'later');
  await page.click('dialog .new button');
  await until(async () => (await text(page, 'dialog .error')).length);
  check('names are unique', (await text(page, 'dialog .error'))[0].includes('already a category'));
  await page.keyboard.press('Escape');

  // Manage them in Settings: rename, reorder, delete (asks first).
  await page.evaluate(() => (location.hash = '#/settings'));
  await until(async () => (await page.$$('[data-section="categories"] .category')).length === 3);
  const names = () => page.$$eval('[data-section="categories"] .category input', (i) => i.map((x) => x.value).join());
  check('Settings lists them in order', (await names()) === 'Reading,Later,Favourites', await names());
  const first = await page.$('[data-section="categories"] .category input');
  await first.click({ clickCount: 3 });
  await first.type('Reading now');
  await page.keyboard.press('Enter');
  await until(async () => (await names()).startsWith('Reading now'));
  await page.click('[data-section="categories"] .category:nth-child(3) button[aria-label^="Move"][aria-label$="up"]');
  await until(async () => (await names()) === 'Reading now,Favourites,Later');
  check('rename and reorder', (await names()) === 'Reading now,Favourites,Later', await names());
  await clickText(page, '[data-section="categories"] .category:nth-child(3) .btn', 'Delete');
  check('delete asks first', (await names()).split(',').length === 3);
  await clickText(page, '[data-section="categories"] .category:nth-child(3) .btn', 'Delete it?');
  await until(async () => (await names()) === 'Reading now,Favourites');
  check('delete removes it', (await names()) === 'Reading now,Favourites');

  await page.evaluate(() => (location.hash = '#/'));
  await until(async () => (await text(page, '.tabs .chip')).length);
  check('the library follows', (await text(page, '.tabs .chip')).map((t) => t.replace(/\s+\d+$/, '').trim()).join('|') === 'All|Reading now|Favourites|No category', (await text(page, '.tabs .chip')).join('|'));
  await page.close();
});

// ---- reading (Milestone 1) ------------------------------------------------------------------

await scenario('strip reader', async () => {
  const page = await open('read/Mock/m1/c2');
  await sleep(800);
  const imgs = await page.$$eval('img.page-img', (e) => e.length);
  check('only pages near the viewport are rendered', imgs > 0 && imgs <= 9, String(imgs));
  const failed = await text(page, '.failed .muted');
  check('a failed page shows its error', failed.some((t) => t.includes('HTTP 500')), failed.join(' | '));
  await page.click('.failed button');
  await sleep(400);
  check('retry loads the page', (await page.$$('.failed')).length === 0);

  for (let i = 0; i < 300; i++) {
    const atEnd = await page.evaluate(() => {
      const sc = document.querySelector('.scroller');
      sc.scrollBy({ top: 900 });
      return sc.scrollTop >= sc.scrollHeight - sc.clientHeight - 1;
    });
    await sleep(40);
    if (atEnd) break;
  }
  await sleep(600);
  const indices = await page.$$eval('img.page-img', (e) => e.map((i) => +i.alt.replace('Page ', '')));
  check('pages far behind are dropped', Math.min(...indices) > 10, String(Math.min(...indices)));
  check('page indicator reaches the end', (await text(page, '.bar .small'))[0] === 'Page 30 / 30');
  check('end card offers the next chapter', (await text(page, '.end-card .btn.primary'))[0] === 'Next: Chapter 3');
  const saved = await until(async () => (await calls(page, 'save_progress')).find((c) => c.page === 29));
  check('reaching the end saves the last page (marks it read)', saved?.pages === 30 && saved.chapter === 'c2', JSON.stringify(saved));

  const before = await page.evaluate(() => document.querySelector('.scroller').scrollHeight);
  await page.evaluate(() => document.querySelector('.scroller').scrollTo({ top: 0 }));
  await sleep(600);
  const after = await page.evaluate(() => document.querySelector('.scroller').scrollHeight);
  check('strip height stable when pages unload and reload', Math.abs(before - after) < 5, `${before} → ${after}`);
  await page.keyboard.press(']');
  await sleep(300);
  check('] opens the next chapter', (await hash(page)) === '#/read/Mock/m1/c3');
  await page.close();
});

await scenario('paged reader', async () => {
  const page = await open('read/Mock/m1/c3', { prefs: { mode: 'paged', direction: 'rtl', spread: 'double', fit: 'height', stripWidth: 900, stripGap: 0 } });
  await sleep(800);
  const shown = () => page.$$eval('.spread img.page-img', (e) => e.map((i) => i.alt).join(','));
  check('cover alone first', (await shown()) === 'Page 1', await shown());
  await page.keyboard.press('ArrowLeft');
  await sleep(400);
  check('pages 2-3 as a spread', (await shown()) === 'Page 2,Page 3', await shown());
  const order = await page.$$eval('.spread img.page-img', (e) =>
    e.map((i) => {
      const r = i.getBoundingClientRect();
      return { left: r.left, right: r.right };
    }),
  );
  check('RTL puts the first page on the right', order[0].left > order[1].left);
  check('the pages of a spread meet at the spine', Math.abs(order[1].right - order[0].left) < 2, `${order[1].right} vs ${order[0].left}`);
  await shot(page, 'paged-spread');
  await page.keyboard.press('ArrowLeft');
  await sleep(400);
  check('a wide page stands alone', (await shown()) === 'Page 4', await shown());
  await page.keyboard.press('ArrowLeft');
  await sleep(300);
  check('pairs resume after the wide page', (await shown()) === 'Page 5,Page 6', await shown());
  for (let i = 0; i < 2; i++) {
    await page.keyboard.press('ArrowLeft');
    await sleep(250);
  }
  check('end screen after the last spread', (await text(page, '.end-card .btn.primary'))[0] === 'Next: Chapter 4');
  await page.keyboard.press('ArrowLeft');
  await sleep(300);
  check('paging past the end opens the next chapter', (await hash(page)) === '#/read/Mock/m1/c4');
  check('old app-wide reader settings become the defaults', (await page.evaluate(() => window.__fake.defaults()))?.mode === 'paged');
  await page.close();
});

await scenario('settings per title', async () => {
  const page = await open('manga/Mock/m1');
  const order = async () => (await text(page, '.chapters-head button'))[0];
  const first = async () => page.$eval('.chapters li', (li) => li.textContent);
  await until(async () => (await order()) === 'Newest first');
  check('newest first by default', (await first()).includes('Chapter 5'));
  await clickText(page, '.chapters-head button', 'Newest first');
  await until(async () => (await order()) === 'Oldest first');
  check('order flips', (await first()).includes('Chapter 1'));
  check(
    'order saved for the title',
    (await page.evaluate(() => window.__fake.titleSettings.get('Mock\u0000m1')))?.chapterOrder === 'oldest',
  );
  await page.evaluate(() => (location.hash = '#/manga/Mock/m2'));
  await until(async () => (await text(page, 'h1'))[0] === 'Manga m2' && (await order()));
  check('another title keeps the default order', (await order()) === 'Newest first');
  await page.close();

  const again = await open('manga/Mock/m1', { titleSettings: { 'Mock/m1': { chapterOrder: 'oldest' } } });
  await until(async () => (await text(again, '.chapters li')).length);
  check('saved order used when the title opens', (await text(again, '.chapters-head button'))[0] === 'Oldest first');
  check('saved order applied straight away', (await again.$eval('.chapters li', (li) => li.textContent)).includes('Chapter 1'));
  await again.close();

  const r = await open('read/Mock/m1/c1');
  const isPaged = () => r.evaluate(() => !!document.querySelector('.spread'));
  const isStrip = () => r.evaluate(() => !!document.querySelector('.scroller'));
  await until(isStrip);
  await clickText(r, 'header .btn', 'Settings');
  check('reader starts on the defaults', (await text(r, '.scope span'))[0] === 'Using the defaults.');
  await r.click('.settings input[value=paged]');
  await until(isPaged);
  check('reader mode saved for the title', (await r.evaluate(() => window.__fake.titleSettings.get('Mock\u0000m1')))?.mode === 'paged');
  check('says the settings are the title\'s', (await text(r, '.scope span'))[0] === 'Set for this title.');
  await r.evaluate(() => (location.hash = '#/read/Mock/m2/c1'));
  await until(isStrip);
  check('another title reads with the defaults', !(await isPaged()));
  await r.evaluate(() => (location.hash = '#/read/Mock/m1/c1'));
  await until(isPaged);
  check('back to the first title: its mode again', await isPaged());
  await clickText(r, '.scope .btn', 'Use for all titles');
  await until(async () => (await r.evaluate(() => window.__fake.defaults()))?.mode === 'paged');
  check('used for all titles: defaults saved', (await r.evaluate(() => window.__fake.defaults()))?.mode === 'paged');
  check('and the title follows the defaults again', !(await r.evaluate(() => window.__fake.titleSettings.get('Mock\u0000m1')?.mode)));
  await r.evaluate(() => (location.hash = '#/read/Mock/m2/c1'));
  await until(isPaged);
  check('other titles get the new default', await isPaged());
  await r.close();

  // Defaults of "pages": switching a title back to the long strip.
  const d = await open('read/Mock/m1/c1', { defaultSettings: { mode: 'paged' } });
  const dPaged = () => d.evaluate(() => !!document.querySelector('.spread'));
  const dStrip = () => d.evaluate(() => !!document.querySelector('.scroller'));
  const checkedModes = () => d.$$eval('.settings fieldset:first-of-type input', (e) => e.filter((i) => i.checked).map((i) => i.value));
  await until(dPaged);
  await clickText(d, 'header .btn', 'Settings');
  check('default mode checked', (await checkedModes()).join() === 'paged', (await checkedModes()).join());
  await d.click('.settings input[value=strip]');
  await until(dStrip);
  check('long strip chosen over a pages default', await dStrip());
  check('one mode checked at a time', (await checkedModes()).join() === 'strip', (await checkedModes()).join());
  await d.click('.settings input[value=paged]');
  await until(dPaged);
  check('and back to pages', (await checkedModes()).join() === 'paged', (await checkedModes()).join());
  await d.close();

  // A title set to pages, opened from its page, switched to the long strip.
  const t = await open('manga/Mock/m1', {
    defaultSettings: { direction: 'rtl', fit: 'height', mode: 'strip', spread: 'single', stripGap: 0, stripWidth: 900 },
    titleSettings: { 'Mock/m1': { chapterOrder: 'oldest', mode: 'paged' } },
  });
  await until(async () => (await text(t, '.chapters li')).length);
  await t.evaluate(() => (location.hash = '#/read/Mock/m1/c1'));
  const tPaged = () => t.evaluate(() => !!document.querySelector('.spread'));
  const tStrip = () => t.evaluate(() => !!document.querySelector('.scroller'));
  const tModes = () => t.$$eval('.settings fieldset:first-of-type input', (e) => e.filter((i) => i.checked).map((i) => i.value));
  await until(tPaged);
  await clickText(t, 'header .btn', 'Settings');
  await t.click('.settings input[value=strip]');
  await until(tStrip);
  check('a title on pages switches to the strip', await tStrip());
  check('only the strip is checked', (await tModes()).join() === 'strip', (await tModes()).join());
  await t.close();
});

// ---- library (Milestone 2) --------------------------------------------------------------------

await scenario('library basics', async () => {
  const page = await open('');
  await sleep(300);
  check('empty library explains itself', (await text(page, '.empty p'))[0]?.includes('Add to library'));

  const m = await open('manga/Mock/m1');
  await sleep(400);
  const button = async () => (await text(m, '.actions button'))[0];
  check('unsaved title offers Add to library', (await button()) === 'Add to library', await button());
  check('unsaved title starts at chapter 1', (await text(m, '.actions .btn.primary'))[0] === 'Start reading');
  await m.click('.actions button');
  await until(async () => (await button()) === '✓ In library');
  check('adding shows In library', (await button()) === '✓ In library', await button());
  const add = (await calls(m, 'set_in_library'))[0];
  check('adding sends title and cover', add?.title === 'Manga m1' && add.cover.includes('/cover/m1.png'), JSON.stringify(add));
  await m.close();
});

await scenario('library list and continue reading', async () => {
  const page = await open('', { setup: [['save', 'm1'], ['save', 'm2', { title: 'Another' }], ['progress', 'm1', 'c2', 9, 30]] });
  await sleep(400);
  const titles = await text(page, '.grid .cover .title');
  check('saved titles listed (recently read first)', JSON.stringify(titles) === '["Manga m1","Another"]', titles.join(','));
  const badges = await text(page, '.grid .count');
  check('unread counts shown', JSON.stringify(badges) === '["5","5"]', badges.join(','));
  const cont = await page.$$eval('.row .cover', (e) => e.map((a) => ({ href: a.getAttribute('href'), sub: a.querySelector('.subtitle')?.textContent })));
  check('continue reading resumes the chapter in progress', cont.length === 1 && cont[0].href === '#/read/Mock/m1/c2' && cont[0].sub === 'Chapter 2 · p. 10/30', JSON.stringify(cont));
  await page.type('.toolbar input', 'anoth');
  await sleep(100);
  check('filter narrows the list', JSON.stringify(await text(page, '.grid .cover .title')) === '["Another"]');
  await shot(page, 'library');
  await page.close();
});

await scenario('sorting by latest update', async () => {
  const dated = (date) => [{ id: 'x1', name: 'Chapter 1', number: 1, volume: null, group: null, language: null, published: date, sorting_index: null }];
  const page = await open('', {
    setup: [
      ['save', 'm1', { title: 'Middle', chapters: dated('2026-06-01T00:00:00.000Z') }],
      ['save', 'm2', { title: 'Newest' }], // the mock chapters, from November 2026
      ['save', 'm3', { title: 'Oldest', chapters: dated('2025-01-01T00:00:00.000Z') }],
      ['progress', 'm1', 'x1', 0, 30], // read last, so the default sort puts it first
    ],
  });
  await until(async () => (await text(page, '.grid .cover .title')).length === 3);
  await page.select('.toolbar select', 'updated');
  await until(async () => (await text(page, '.grid .cover .title'))[0] === 'Newest');
  const order = (await text(page, '.grid .cover .title')).join();
  check('newest chapter first', order === 'Newest,Middle,Oldest', order);
  await page.select('.toolbar select', 'read'); // the choice is remembered; leave the default for later tests
  await page.close();
});

await scenario('latest update from the main source only', async () => {
  const dated = (id, date) => [{ id, name: 'Chapter 1', number: 1, volume: null, group: null, language: null, published: date, sorting_index: null }];
  // "Series": old on its main source, newer on another it's read from.
  const setup = [
    ['save', 'm1', { title: 'Series', chapters: dated('x1', '2025-01-01T00:00:00.000Z') }],
    ['attach', 'm1', 'Other', 'o1', { chapters: dated('o1', '2026-12-01T00:00:00.000Z') }],
    ['save', 'm2', { title: 'Middle', chapters: dated('x2', '2026-06-01T00:00:00.000Z') }],
  ];
  const page = await open('', { setup, otherSources: ['Other'] });
  const order = async () => (await text(page, '.grid .cover .title')).join();
  await until(async () => (await text(page, '.grid .cover .title')).length === 2);
  await page.select('.toolbar select', 'updated');
  await until(async () => (await order()) === 'Series,Middle');
  check('by default, any source counts', (await order()) === 'Series,Middle', await order());

  const settings = await open('settings', { setup, otherSources: ['Other'] });
  const box = '[data-setting="otherSourcesSort"] input';
  await until(async () => (await settings.$(box)) !== null);
  check('Settings has it, on at first', await settings.$eval(box, (i) => i.checked));
  await settings.click(box);
  await settings.$eval('[data-section="library"]', (el) => el.scrollIntoView());
  await shot(settings, 'settings-library-sources');

  await page.reload();
  await until(async () => (await text(page, '.grid .cover .title')).length === 2);
  check('off: only the main source counts', (await order()) === 'Middle,Series', await order());
  // Leave the defaults for later tests.
  await settings.click(box);
  await page.select('.toolbar select', 'read');
  await sleep(100);
  await settings.close();
  await page.close();
});

await scenario('new chapters of other sources are not downloaded', async () => {
  const page = await open('', { setup: [['save', 'm1'], ['attach', 'm1', 'Other', 'o1']], otherSources: ['Other'], autoNew: true, holdDownloads: true });
  await sleep(200);
  // A check finds a new chapter on both sources of the series.
  await page.evaluate(() => (window.__fake.chapterCount = 6));
  await page.evaluate(() => window.__TAURI_INTERNALS__.invoke('check_updates'));
  const queue = () => page.evaluate(() => window.__TAURI_INTERNALS__.invoke('download_queue'));
  await until(async () => (await queue()).length);
  await sleep(300); // the check has looked at both sources
  const queued = (await queue()).map((d) => `${d.source_id}/${d.chapter_id}`);
  check('only the main source downloads it', JSON.stringify(queued) === '["Mock/c6"]', queued.join());
  await page.close();
});

await scenario('unread first', async () => {
  // Sorted by title: Alpha (caught up), Beta, Gamma.
  const setup = [
    ['save', 'm1', { title: 'Alpha' }],
    ['save', 'm2', { title: 'Beta' }],
    ['save', 'm3', { title: 'Gamma' }],
    ...['c1', 'c2', 'c3', 'c4', 'c5'].map((c) => ['progress', 'm1', c, 29, 30]),
  ];
  const page = await open('', { setup });
  const order = async () => (await text(page, '.grid .cover .title')).join();
  await until(async () => (await text(page, '.grid .cover .title')).length === 3);
  await page.select('.toolbar select', 'title');
  await until(async () => (await order()) === 'Alpha,Beta,Gamma');
  check('off: just the sort', (await order()) === 'Alpha,Beta,Gamma', await order());

  const settings = await open('settings', { setup });
  const box = '[data-setting="unreadFirst"] input';
  await until(async () => (await settings.$(box)) !== null);
  check('Settings has it, off at first', !(await settings.$eval(box, (i) => i.checked)));
  await settings.click(box);
  await settings.reload();
  await until(async () => (await settings.$(box)) !== null);
  check('the setting is remembered', await settings.$eval(box, (i) => i.checked));
  await settings.$eval('[data-section="library"]', (el) => el.scrollIntoView());
  await shot(settings, 'settings-library');

  await page.reload();
  await until(async () => (await text(page, '.grid .cover .title')).length === 3);
  check('on: unread titles first, each part in sort order', (await order()) === 'Beta,Gamma,Alpha', await order());
  // Leave the defaults for later tests.
  await settings.click(box);
  await page.select('.toolbar select', 'read');
  await sleep(100);
  await settings.close();
  await page.close();
});

await scenario('resume and progress', async () => {
  const page = await open('read/Mock/m1/c2', { setup: [['save', 'm1'], ['progress', 'm1', 'c2', 12, 30]], noFailures: true, imageDelay: 120 });
  await sleep(1500);
  check('reopening resumes at the saved page', (await text(page, '.bar .small'))[0] === 'Page 13 / 30', (await text(page, '.bar .small'))[0]);
  // Pages above the start load after the jump; the view must not move.
  const drift = await page.evaluate(() => {
    const sc = document.querySelector('.scroller');
    return Math.abs(document.querySelector('.slot[data-index="12"]').getBoundingClientRect().top - sc.getBoundingClientRect().top);
  });
  check('pages loading above keep the view in place', drift < 4, `${drift}px`);
  check('opening a chapter saves where it opened', (await until(async () => (await calls(page, 'save_progress')).length)) >= 1);
  await page.evaluate(() => document.querySelector('.scroller').scrollBy({ top: 4000 }));
  const saved = await until(async () => (await calls(page, 'save_progress')).find((c) => c.page > 12));
  check('scrolling saves the new position', saved?.chapter === 'c2', JSON.stringify(await calls(page, 'save_progress')));
  await page.close();

  const m = await open('manga/Mock/m1', { setup: [['save', 'm1'], ['progress', 'm1', 'c2', 29, 30]] });
  await sleep(500);
  check('a finished chapter is shown read', (await m.$$eval('.chapters li.read .name', (e) => e.map((x) => x.textContent))).join() === 'Chapter 2');
  check('continue moves to the next chapter', (await text(m, '.actions .btn.primary'))[0] === 'Continue · Chapter 3', (await text(m, '.actions .btn.primary'))[0]);
  // Mark chapter 4 read with its ✓, then everything up to chapter 3.
  const rows = await m.$$('.chapters li');
  const name = async (r) => r.$eval('.name', (e) => e.textContent);
  for (const r of rows) if ((await name(r)) === 'Chapter 4') await (await r.$('.mark')).click();
  await sleep(300);
  for (const r of await m.$$('.chapters li')) {
    if ((await name(r)) === 'Chapter 3') {
      await r.hover();
      await (await r.$('.row-actions [title="Mark this and earlier chapters read"]')).click();
    }
  }
  await sleep(300);
  const read = await m.$$eval('.chapters li.read .name', (e) => e.map((x) => x.textContent).sort());
  check('mark read and read-up-to-here', read.join() === 'Chapter 1,Chapter 2,Chapter 3,Chapter 4', read.join());
  const markAll = () => m.evaluate(() => [...document.querySelectorAll('.chapters-head .btn')].find((b) => b.textContent.includes('Mark all')).click());
  await markAll();
  await sleep(300);
  check('mark all read', (await m.$$('.chapters li.read')).length === 5);
  await markAll();
  await sleep(300);
  check('mark all unread', (await m.$$('.chapters li.read')).length === 0);
  await shot(m, 'manga');
  await m.close();
});

await scenario('re-reading a chapter', async () => {
  // Everything read; chapter 4 finished and scrolled back a little;
  // chapter 2 opened again and read partway.
  const setup = [
    ['save', 'm1'],
    ...['c1', 'c2', 'c3', 'c4', 'c5'].map((c) => ['progress', 'm1', c, 29, 30]),
    ['progress', 'm1', 'c4', 20, 30],
    ['progress', 'm1', 'c2', 9, 30, true],
  ];
  // Before the re-read the title is caught up, and Continue reading leaves it out.
  const caughtUp = await open('', { setup: [...setup.slice(0, -1), ['save', 'm2', { title: 'Another' }], ['progress', 'm2', 'c1', 9, 30]] });
  await until(async () => (await caughtUp.$$('.row .cover')).length);
  const shown = await caughtUp.$$eval('.row .cover', (e) => e.map((a) => a.getAttribute('href')));
  check('continue reading leaves out a caught-up title', shown.join() === '#/read/Mock/m2/c1', shown.join());
  await caughtUp.close();

  const lib = await open('', { setup });
  await until(async () => (await lib.$$('.row .cover')).length);
  const cont = await lib.$$eval('.row .cover', (e) => e.map((a) => ({ href: a.getAttribute('href'), sub: a.querySelector('.subtitle')?.textContent })));
  check('continue reading picks up a re-read', cont[0]?.href === '#/read/Mock/m1/c2' && cont[0]?.sub === 'Chapter 2 · p. 10/30', JSON.stringify(cont));
  await lib.close();

  const m = await open('manga/Mock/m1', { setup });
  await until(async () => (await text(m, '.actions .btn.primary')).length);
  check('the title page continues the re-read', (await text(m, '.actions .btn.primary'))[0] === 'Continue · Chapter 2 · p. 10/30', (await text(m, '.actions .btn.primary'))[0]);
  const where = await m.$$eval('.chapters li', (rows) => rows.map((r) => `${r.querySelector('.name')?.textContent}:${r.querySelector('.where')?.textContent ?? ''}`).filter((x) => !x.endsWith(':')));
  check('its chapter shows the page', where.join() === 'Chapter 2:p. 10/30', where.join());
  await m.close();

  const page = await open('read/Mock/m1/c2', { setup, noFailures: true });
  await until(async () => (await text(page, '.bar .small'))[0] === 'Page 10 / 30');
  check('a re-read opens where it was left', (await text(page, '.bar .small'))[0] === 'Page 10 / 30', (await text(page, '.bar .small'))[0]);
  const first = await until(async () => (await calls(page, 'save_progress'))[0]);
  check('it saves as a re-read', first?.rereading === true, JSON.stringify(first));
  await page.evaluate(() => document.querySelector('.scroller').scrollTo({ top: 1e9 }));
  const end = await until(async () => (await calls(page, 'save_progress')).find((c) => c.page === 29));
  check('finishing ends the re-read', end?.rereading === false, JSON.stringify(end));
  const before = (await calls(page, 'save_progress')).length;
  await page.evaluate(() => document.querySelector('.scroller').scrollBy({ top: -3000 }));
  const back = await until(async () => (await calls(page, 'save_progress')).slice(before).find((c) => c.page < 29));
  check('scrolling back after finishing is not a re-read', back?.rereading === false, JSON.stringify(back));
  await page.close();

  const other = await open('read/Mock/m1/c4', { setup, noFailures: true });
  await until(async () => (await text(other, '.bar .small'))[0]?.startsWith('Page'));
  await sleep(300);
  check('a read chapter otherwise opens at the start', (await text(other, '.bar .small'))[0] === 'Page 1 / 30', (await text(other, '.bar .small'))[0]);
  await other.close();
});

await scenario('downloads on the title page', async () => {
  const page = await open('manga/Mock/m1', { setup: [['save', 'm1'], ['progress', 'm1', 'c1', 29, 30]], holdDownloads: true });
  await until(async () => (await text(page, '.chapters li')).length === 5);
  const status = async () => Object.fromEntries(await page.$$eval('.chapters li', (rows) => rows.map((r) => [r.querySelector('.name').textContent, r.querySelector('.dl')?.textContent.trim() ?? ''])));
  // Read and unread rows have different buttons; their columns still line up.
  const edges = () => page.$$eval('.chapters .meta', (els) => els.map((e) => Math.round(e.getBoundingClientRect().right)));
  check('read and unread rows line up', new Set(await edges()).size === 1, (await edges()).join());
  await page.click('.menu summary');
  const items = await text(page, '.menu-items .btn');
  check('the menu offers unread and all chapters', items[0] === 'Unread chapters (4)' && items[1] === 'All chapters (5)', items.join('|'));
  await clickText(page, '.menu-items .btn', 'Unread chapters');
  const queued = await until(async () => (await calls(page, 'download_chapters'))[0]);
  check('it queues the unread chapters', queued?.chapters.join() === 'c2,c3,c4,c5' && queued.title === 'Manga m1', JSON.stringify(queued));
  check('the menu closes', !(await page.$eval('.menu', (m) => m.open)));
  await until(async () => (await status())['Chapter 2'] === 'Queued');
  let st = await status();
  check('queued chapters say so', st['Chapter 1'] === '' && ['Chapter 2', 'Chapter 3', 'Chapter 4', 'Chapter 5'].every((c) => st[c] === 'Queued'), JSON.stringify(st));
  await page.evaluate(() => window.__fake.releaseDownloads());
  await until(async () => (await status())['Chapter 2'].startsWith('Downloading'), 2000);
  st = await status();
  check('the one downloading shows its pages', /^Downloading \d+\/30$/.test(st['Chapter 2']), st['Chapter 2']);
  await until(async () => Object.values(await status()).filter((x) => x === 'Downloaded').length === 4, 5000);
  check('then they are downloaded', Object.values(await status()).filter((x) => x === 'Downloaded').length === 4, JSON.stringify(await status()));
  check('downloaded rows line up too', new Set(await edges()).size === 1, (await edges()).join());
  await (await page.$$('.chapters li'))[3].hover();
  await sleep(100);
  await shot(page, 'chapter-rows');

  await page.click('[aria-label="Delete the download of Chapter 2"]');
  await until(async () => (await status())['Chapter 2'] === '');
  check('a download can be deleted from its row', JSON.stringify((await calls(page, 'remove_downloads'))[0]) === JSON.stringify({ source: 'Mock', manga: 'm1', chapters: ['c2'] }), JSON.stringify(await calls(page, 'remove_downloads')));
  await page.click('[aria-label="Download Chapter 1"]');
  await until(async () => (await status())['Chapter 1'] === 'Downloaded', 5000);
  check('and one chapter downloaded from its row', (await status())['Chapter 1'] === 'Downloaded');

  // Deleting them all asks first.
  await page.click('.menu summary');
  await clickText(page, '.menu-items .btn', 'Delete downloads');
  check('deleting all asks first', (await text(page, '.menu-items .btn.danger'))[0] === 'Delete 4 downloads?', (await text(page, '.menu-items .btn')).join('|'));
  await clickText(page, '.menu-items .btn', 'Delete 4 downloads?');
  await until(async () => Object.values(await status()).every((x) => x === ''));
  check('then deletes them', (await calls(page, 'remove_downloads')).at(-1)?.chapters === null);

  // Choosing chapters: a click, then a shift-click picks the range.
  await clickText(page, '.chapters-head .btn', 'Select');
  await until(async () => (await page.$$('.chapters .pick')).length === 5);
  const pickRow = (name) => page.$$eval('.chapters li', (rows, n) => rows.findIndex((r) => r.querySelector('.name').textContent === n), name);
  const rows = await page.$$('.chapters .pick');
  await rows[await pickRow('Chapter 2')].click();
  await page.keyboard.down('Shift');
  await rows[await pickRow('Chapter 4')].click();
  await page.keyboard.up('Shift');
  check('shift-click selects the range', (await text(page, '.chapters-head .muted'))[0] === '3 selected', (await text(page, '.chapters-head .muted'))[0]);
  check('picked rows are marked', (await page.$$('.chapters li.picked')).length === 3);
  await clickText(page, '.chapters-head .btn', 'Download');
  const chosen = await until(async () => (await calls(page, 'download_chapters')).at(-1)?.chapters.length === 3 && (await calls(page, 'download_chapters')).at(-1));
  check('the chosen chapters are downloaded', [...chosen.chapters].sort().join() === 'c2,c3,c4', JSON.stringify(chosen));
  check('choosing ends after an action', (await page.$$('.chapters .pick')).length === 0);
  await clickText(page, '.chapters-head .btn', 'Select');
  await until(async () => (await page.$$('.chapters .pick')).length === 5);
  await (await page.$$('.chapters .pick'))[await pickRow('Chapter 5')].click();
  await clickText(page, '.chapters-head .btn', 'Mark read');
  const marked = await until(async () => (await calls(page, 'set_read')).at(-1));
  check('chosen chapters can be marked read', marked?.chapters.join() === 'c5' && marked.read === true, JSON.stringify(marked));
  await page.close();
});

await scenario('new chapter downloads per title', async () => {
  const page = await open('manga/Mock/m1', { setup: [['save', 'm1'], ['save', 'm2', { title: 'Another' }]], autoNew: true, holdDownloads: true });
  await until(async () => (await text(page, '.chapters li')).length === 5);
  const option = '.menu-items [data-setting="downloadNew"]';
  await page.click('.menu summary');
  await until(async () => (await page.$(option)) !== null);
  check('library titles have the option, on by default', await page.$eval(`${option} input`, (i) => i.checked && !i.disabled));
  await shot(page, 'download-new-option');
  await page.click(`${option} input`);
  const saved = await until(async () => (await calls(page, 'set_manga_settings')).at(-1));
  check('turning it off saves it for the title', saved?.settings?.downloadNew === false && saved.manga === 'm1', JSON.stringify(saved));
  check('the menu stays open', await page.$eval('.menu', (m) => m.open));

  // An update check finds a new chapter of each title: only m2 downloads it.
  await page.evaluate(() => (window.__fake.chapterCount = 6));
  await page.evaluate(() => window.__TAURI_INTERNALS__.invoke('check_updates'));
  const queued = await until(async () => {
    const q = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke('download_queue'));
    return q.length ? q : null;
  });
  check('new chapters of a title with it off are not downloaded', JSON.stringify(queued?.map((d) => `${d.manga_id}/${d.chapter_id}`)) === '["m2/c6"]', JSON.stringify(queued));
  await page.close();

  // Off for every title in Settings: the option says so and can't be changed.
  const off = await open('manga/Mock/m1', { setup: [['save', 'm1']] });
  await until(async () => (await text(off, '.chapters li')).length === 5);
  await off.click('.menu summary');
  await until(async () => off.$eval(`${option} input`, (i) => i.disabled).catch(() => false));
  check('with downloads of new chapters off, it points to Settings', (await text(off, `${option} .muted`))[0]?.includes('Settings → Downloads'), (await text(off, `${option} .muted`)).join());
  await off.close();

  // Not in the library: nothing is downloaded automatically, so no option.
  const other = await open('manga/Mock/m3', { autoNew: true });
  await until(async () => (await text(other, '.chapters li')).length === 5);
  await other.click('.menu summary');
  await sleep(100);
  check('titles outside the library have no option', (await other.$(option)) === null);
  await other.close();
});

await scenario('kept title details', async () => {
  // A slow source: the details kept last time show until it answers.
  let page = await open('manga/Mock/m1', { setup: [['save', 'm1'], ['keptDetails', 'm1', 'Kept title']], detailsDelay: 1500 });
  await until(async () => (await text(page, 'h1'))[0] === 'Kept title', 1000);
  check('kept details show while the source answers', (await text(page, 'h1'))[0] === 'Kept title', (await text(page, 'h1')).join());
  await until(async () => (await text(page, 'h1'))[0] === 'Manga m1', 5000);
  check('then the fresh ones replace them', (await text(page, 'h1'))[0] === 'Manga m1', (await text(page, 'h1')).join());
  await page.close();
  // A source asking for a Cloudflare check: the check shows, the kept details stay.
  page = await open('manga/Mock/m1', {
    setup: [['save', 'm1'], ['keptDetails', 'm1', 'Kept title'], ['fail', 'manga_details', { kind: 'cloudflare', message: 'Cloudflare challenge', url: 'https://mock.test' }]],
  });
  await until(async () => (await text(page, '.notice')).length && (await text(page, 'h1')).length);
  check('a failure keeps the kept details', (await text(page, 'h1'))[0] === 'Kept title' && (await text(page, '.notice strong'))[0]?.includes('Cloudflare'), (await text(page, '.notice, h1')).join('|'));
  await page.close();
});

await scenario('reading a downloaded chapter', async () => {
  const page = await open('read/Mock/m1/c2', { setup: [['save', 'm1'], ['downloaded', 'm1', 'c2']], noFailures: true });
  await until(async () => (await page.$$('.reader img')).length);
  const src = await page.$eval('.reader img', (i) => i.getAttribute('src'));
  check('its pages come from the download', decodeURIComponent(src).includes('/img/d/'), src);
  const loaded = await until(() => page.$eval('.reader img', (i) => i.complete && i.naturalWidth > 0));
  check('and load', loaded);
  await page.close();
});

await scenario('deleting chapters after reading', async () => {
  // Off: finishing a downloaded chapter keeps it.
  const keep = await open('read/Mock/m1/c3', { setup: [['save', 'm1'], ['downloaded', 'm1', 'c3']], noFailures: true });
  await until(async () => (await keep.$$('.reader img')).length);
  await keep.keyboard.press('End');
  await sleep(300);
  await clickText(keep, '.btn', 'Next ›');
  await until(async () => (await calls(keep, 'finished_chapter')).length);
  check('leaving a finished chapter says so', (await calls(keep, 'finished_chapter'))[0]?.chapter === 'c3', JSON.stringify(await calls(keep, 'finished_chapter')));
  check('with the setting off, the download stays', await keep.evaluate(() => window.__fake.hasDownload('Mock', 'm1', 'c3')));
  await keep.close();

  // On: the download goes once the reader has left the chapter, not before.
  const page = await open('read/Mock/m1/c3', { setup: [['save', 'm1'], ['downloaded', 'm1', 'c3'], ['downloaded', 'm1', 'c5']], deleteRead: true, noFailures: true });
  await until(async () => (await page.$$('.reader img')).length);
  await page.keyboard.press('End');
  await sleep(300);
  check('still there on its last page', await page.evaluate(() => window.__fake.hasDownload('Mock', 'm1', 'c3')));
  await clickText(page, '.btn', 'Next ›');
  await until(async () => !(await page.evaluate(() => window.__fake.hasDownload('Mock', 'm1', 'c3'))));
  check('gone after moving on', !(await page.evaluate(() => window.__fake.hasDownload('Mock', 'm1', 'c3'))));
  // Leaving a chapter that wasn't finished keeps it.
  await page.evaluate(() => (location.hash = '#/read/Mock/m1/c5'));
  await until(async () => (await page.$$('.reader img')).length);
  await page.evaluate(() => (location.hash = '#/manga/Mock/m1'));
  await sleep(300);
  check('an unfinished chapter stays', await page.evaluate(() => window.__fake.hasDownload('Mock', 'm1', 'c5')));
  // Marked read by hand: gone right away.
  await until(async () => (await page.$$('.chapters li')).length);
  for (const r of await page.$$('.chapters li')) {
    if ((await r.$eval('.name', (e) => e.textContent.trim()).catch(() => '')) === 'Chapter 5') {
      await r.hover();
      await (await r.$('.row-actions [title="Mark this and earlier chapters read"]')).click();
    }
  }
  await until(async () => !(await page.evaluate(() => window.__fake.hasDownload('Mock', 'm1', 'c5'))));
  check('marking it read deletes it', !(await page.evaluate(() => window.__fake.hasDownload('Mock', 'm1', 'c5'))));
  await page.close();

  // The two switches in Settings.
  const settings = await open('settings', {});
  const section = '[data-section="downloads"]';
  await until(async () => (await settings.$(`${section} [data-setting="autoNew"] input`)) !== null);
  check('both off at first', !(await settings.$eval(`${section} [data-setting="autoNew"] input`, (i) => i.checked)) && !(await settings.$eval(`${section} [data-setting="deleteRead"] input`, (i) => i.checked)));
  await settings.click(`${section} [data-setting="autoNew"] input`);
  await until(async () => (await calls(settings, 'set_download_options')).length);
  await settings.click(`${section} [data-setting="deleteRead"] input`);
  await until(async () => (await calls(settings, 'set_download_options')).length === 2);
  const sent = (await calls(settings, 'set_download_options')).map((c) => JSON.stringify(c));
  check('each switch sets its option', sent.join() === '{"autoNew":true},{"deleteRead":true}', sent.join());
  await settings.reload();
  await until(async () => (await settings.$(`${section} [data-setting="autoNew"] input`)) !== null);
  await settings.$eval(section, (el) => el.scrollIntoView());
  await shot(settings, 'settings-downloads');
  await settings.close();
});

await scenario('downloads in Settings', async () => {
  const page = await open('settings', { setup: [['save', 'm1'], ['queue', 'm1', 'c2', 'c3', 'c4']], holdDownloads: true, downloadFails: { c4: 'cloudflare' } });
  const section = '[data-section="downloads"]';
  await until(async () => (await text(page, `${section} .queue li`)).length === 3);
  const line = async () => (await text(page, `${section} [data-setting="queue"] > span`))[0];
  check('the queue is listed', (await line()) === '3 chapters waiting', await line());
  check('waiting chapters say so', (await text(page, `${section} .status`)).every((t) => t === 'Waiting'), (await text(page, `${section} .status`)).join());
  check('the folder is shown', (await text(page, `${section} code`))[0] === '/data/downloads');

  await clickText(page, `${section} .queue li .btn`, 'Cancel');
  await until(async () => (await text(page, `${section} .queue li`)).length === 2);
  check('a download can be cancelled', (await calls(page, 'remove_downloads'))[0]?.chapters.join() === 'c2');

  await clickText(page, `${section} .btn`, 'Pause');
  await until(async () => (await line())?.includes('paused'));
  check('pausing', (await calls(page, 'pause_downloads'))[0]?.paused === true && (await line()) === '2 chapters waiting · paused', await line());
  await page.evaluate(() => window.__fake.releaseDownloads());
  await sleep(200);
  check('nothing moves while paused', (await text(page, `${section} .status`)).every((t) => t === 'Paused'), (await text(page, `${section} .status`)).join());
  await clickText(page, `${section} .btn`, 'Resume');
  await until(async () => (await line()) === 'Nothing waiting · 1 failed', 5000);
  check('one finishes, one fails', (await line()) === 'Nothing waiting · 1 failed', await line());
  check('a Cloudflare failure offers the check', (await text(page, `${section} .queue .error`))[0] === 'The source needs a Cloudflare check.' && (await text(page, `${section} .queue .btn`)).includes('Open the check'), (await text(page, `${section} .queue li`)).join('|'));
  await clickText(page, `${section} .btn`, 'Retry failed');
  await until(async () => (await line()) === 'Nothing waiting to download.', 5000);
  check('retrying downloads it', (await line()) === 'Nothing waiting to download.', await line());
  check('the size is shown', /^Downloads take up [\d.]+ MB\.$/.test((await text(page, `${section} .path .muted`))[0]), (await text(page, `${section} .path .muted`))[0]);

  await clickText(page, `${section} .btn`, 'Change…');
  await until(async () => (await text(page, `${section} code`))[0] === '/media/manga');
  check('the folder can be changed', (await text(page, `${section} .path > span`))[0] === 'Downloads folder (your choice)');
  await clickText(page, `${section} .btn`, 'Use the default');
  await until(async () => (await text(page, `${section} code`))[0] === '/data/downloads');
  check('and set back to the default', (await calls(page, 'reset_downloads_dir')).length === 1);
  await page.close();
});

await scenario('updates', async () => {
  const page = await open('', { setup: [['save', 'm1'], ['save', 'm2', { title: 'Another' }]] });
  await sleep(300);
  await page.evaluate(() => {
    window.__fake.chapterCount = 7;
    window.__fake.failing.add('m2');
  });
  await page.click('.check .btn');
  await until(async () => (await text(page, '.check .small'))[0]?.includes('new chapter'));
  check('summary after a check', (await text(page, '.check .small'))[0] === '2 new chapters', (await text(page, '.check .small'))[0]);
  check('failures listed', (await text(page, '.failures summary'))[0] === "1 title couldn't be checked");
  const badge = await page.$$eval('.grid .count', (e) => e.map((x) => `${x.textContent}${x.classList.contains('accent') ? '*' : ''}`));
  check('new chapters raise the badge (highlighted)', badge.includes('7*'), badge.join(','));
  await page.close();

  const u = await open('updates', { setup: [['save', 'm1']] });
  await u.evaluate(() => (window.__fake.chapterCount = 6));
  await u.evaluate(() => window.__TAURI_INTERNALS__.invoke('check_updates'));
  await sleep(300);
  const items = await text(u, 'li .title');
  check('updates list new chapters after a check', JSON.stringify(items) === '["Manga m1"]', items.join(','));
  check('grouped under Today', (await text(u, 'section h2'))[0] === 'Today');
  check('links to the reader', (await u.$eval('li a', (a) => a.getAttribute('href'))) === '#/read/Mock/m1/c6');
  await shot(u, 'updates');
  await u.close();
});

// ---- trackers and extension forms (Milestone 2b) --------------------------------------------

/** Clicks the first element matching `sel` whose text includes `label`. */
async function clickText(page, sel, label) {
  const ok = await page.$$eval(
    sel,
    (els, l) => {
      const el = els.find((e) => e.textContent.includes(l));
      el?.click();
      return !!el;
    },
    label,
  );
  if (!ok) throw new Error(`no ${sel} with "${label}"`);
}

const rowTexts = (page) => text(page, '.dui .row');
/** Waits until the form has no action in flight. */
const idle = (page) => until(async () => !(await page.$('.dui[aria-busy=true]')));

await scenario('Cloudflare check from Sources', async () => {
  const page = await open('sources', { cloudflareSource: true, cloudflareDelay: 300 });
  const button = '.list [data-action="cloudflare"]';
  await until(async () => (await text(page, '.list .name')).length >= 2);
  const buttons = await page.$$(button);
  check('only the source behind Cloudflare gets the button', buttons.length === 1, buttons.length);
  await page.click(button);
  await until(async () => (await text(page, button))[0] === 'Waiting for the check…');
  check('it waits for the window', (await text(page, button))[0] === 'Waiting for the check…');
  await until(async () => (await text(page, '.list .checked')).length);
  check('then says how it went', (await text(page, '.list .checked'))[0] === 'Check passed.', (await text(page, '.list .checked')).join());
  check('and is ready again', (await text(page, button))[0] === 'Cloudflare check');
  check('for that source', ((await calls(page, 'solve_cloudflare'))[0] ?? {}).source === 'Guarded');
  await page.close();

  const quiet = await open('sources', { cloudflareSource: true, cloudflareOutcome: 'not_needed' });
  await until(async () => (await quiet.$(button)) !== null);
  await quiet.click(button);
  await until(async () => (await text(quiet, '.list .checked')).length);
  check("a site that didn't ask says so", (await text(quiet, '.list .checked'))[0] === "The site didn't ask for a check right now.");
  await shot(quiet, 'sources-cloudflare');
  await quiet.close();
});

await scenario('source settings and login', async () => {
  const page = await open('sources', { tracker: true });
  await until(async () => (await text(page, '.list a.btn')).length);
  check('trackers get a Settings button', (await text(page, '.list a.btn')).join() === 'Settings');
  await page.click('.list a.btn');
  await until(async () => (await rowTexts(page)).length);
  check('settings page for the tracker', (await hash(page)) === '#/sources/Tracky/settings');
  check('menu section header', (await text(page, '.dui h3'))[0] === 'Source Menu');
  check('login button shown', (await text(page, '.dui .row-oauth .btn'))[0] === 'Login with Tracky');
  await shot(page, 'settings-logged-out');

  await page.click('.dui .row-oauth .btn');
  await until(async () => (await rowTexts(page)).some((t) => t.includes('tester')));
  const rows = await rowTexts(page);
  check('logged in after the login flow', rows.includes('Logged-in as tester'), rows.join(' | '));
  check('login went through the backend', (await calls(page, 'oauth_login'))[0]?.row === 'login');

  // Nested form, multi-select bound to the extension.
  await clickText(page, '.dui .nav-btn', 'Tracker Settings');
  await until(async () => (await text(page, '.dui .nav strong'))[0] === 'Tracker Settings');
  const boxes = await page.$$('.dui .row-select input[type=checkbox]');
  check('multi-select as checkboxes', boxes.length === 3);
  await boxes[2].click();
  await until(() => page.evaluate(() => window.__fake.tracker.lists.length === 2));
  check(
    'select change reaches the extension',
    JSON.stringify(await page.evaluate(() => window.__fake.tracker.lists)) === '["reading","dropped"]',
  );
  await shot(page, 'settings-nested');
  await clickText(page, '.dui .nav .btn', 'Back');
  await until(async () => (await text(page, '.dui h3'))[0] === 'Source Menu');
  await idle(page);
  check('closed the nested form on back', (await calls(page, 'form_action')).some((a) => a.action.type === 'close'));

  await clickText(page, '.dui .row-button .btn', 'Logout');
  await until(async () => (await text(page, '.dui .row-oauth .btn')).length);
  check('logout re-renders the menu', (await text(page, '.dui .row-oauth .btn'))[0] === 'Login with Tracky');
  await page.close();
});

await scenario('pick lists in settings (Paperback 0.9 forms)', async () => {
  const page = await open('sources/Tracky/settings', { tracker: true, pickList: true });
  await until(async () => (await text(page, '.dui .nav-btn')).length === 2);
  const nav = (await text(page, '.dui .nav-btn'))[0];
  check('a navigation row shows its subtitle and value', nav === 'Genres What to show 0 picked ›', nav);
  await clickText(page, '.dui .nav-btn', 'Genres');
  await until(async () => (await text(page, '.dui .pick')).length === 2);
  check('the list is a submittable nested form', (await text(page, '.dui .submit')).length === 1);
  await clickText(page, '.dui .pick', 'Drama');
  await until(async () => (await text(page, '.dui .pick')).join(' | ') === 'Action | Drama ✓');
  check('tapping a row picks it', (await text(page, '.dui .pick')).join(' | ') === 'Action | Drama ✓', (await text(page, '.dui .pick')).join(' | '));
  await shot(page, 'settings-pick-list');
  await page.click('.dui .submit');
  await until(async () => (await text(page, '.dui h3'))[0] === 'Source Menu');
  check('saving a nested form goes back to the form that opened it', (await text(page, '.dui h3'))[0] === 'Source Menu');
  await until(async () => ((await text(page, '.dui .nav-btn'))[0] ?? '').includes('1 picked'));
  check('which shows the change', ((await text(page, '.dui .nav-btn'))[0] ?? '').includes('1 picked'));
  check('the extension got it', JSON.stringify(await page.evaluate(() => window.__fake.tracker.picked)) === '["Drama"]');
  await idle(page);
  const actions = (await calls(page, 'form_action')).map((a) => a.action.type);
  check('the nested form was closed after the submit', actions.indexOf('close') > actions.indexOf('submit'), actions.join());
  await page.close();
});

await scenario('repositories for Paperback 0.8 and 0.9', async () => {
  const entry = (version, api, intents) => ({ id: 'Mock', name: 'Mock Source', author: 'tests', desc: '', version, contentRating: 'EVERYONE', tags: [], intents, api });
  const repoIndexes = {
    'https://r.test': { api: '0.8', buildTime: null, sources: [entry('1.5.0', '0.8', 5)] },
    'https://new.test/0.9': { api: '0.9', buildTime: null, sources: [entry('1.0.0', '0.9', 85)] },
  };
  const page = await open('sources', { repoIndexes });
  await until(async () => (await text(page, '[data-api]')).length === 2);
  check('each repo says which Paperback it is for', (await text(page, '[data-api]')).join() === 'Paperback 0.8,Paperback 0.9');
  check('so do installed sources', (await text(page, '.list .info .small'))[0].startsWith('v1.0.0 · Paperback 0.8 · https://r.test'));
  const offers = () => page.$$eval('section', (secs) => secs.filter((x) => x.querySelector('.repo-url')).map((x) =>
    `${x.querySelector('.repo-url').textContent}: ${x.querySelector('li > .btn, li > .muted.small').textContent.trim()}`));
  check(
    'the same id in another repo is offered as a switch, not an update',
    (await offers()).join(' | ') === 'https://r.test: Update to v1.5.0 | https://new.test/0.9: Use this one',
    (await offers()).join(' | '),
  );
  await page.click('[data-action="switch"]');
  await until(async () => (await text(page, '.list .info .small'))[0].includes('Paperback 0.9'));
  check('switching installs it from that repo', (await calls(page, 'install_source'))[0]?.repo === 'https://new.test/0.9');
  check('now from the 0.9 repo', (await text(page, '.list .info .small'))[0].startsWith('v1.0.0 · Paperback 0.9 · https://new.test/0.9'));
  check('and the 0.8 copy is the one to switch to', (await offers()).join(' | ') === 'https://r.test: Use this one | https://new.test/0.9: Installed', (await offers()).join(' | '));
  await shot(page, 'sources-both-versions');
  await page.close();
});

await scenario('tracking a title', async () => {
  const page = await open('manga/Mock/m1', { tracker: true });
  await until(async () => (await text(page, '.tracking li')).length);
  check('tracking panel lists the tracker', (await text(page, '.tracking .name'))[0] === 'Tracky');
  await clickText(page, '.tracking .btn', 'Link');
  await until(async () => (await page.$$('dialog .result')).length);
  check('search starts with the title', (await page.$eval('dialog .search input', (i) => i.value)) === 'Manga m1');
  check('searched the tracker', (await calls(page, 'search')).at(-1)?.source === 'Tracky');
  await shot(page, 'tracking-search');
  await page.evaluate(() => window.__fake.tracker.remote.set('s1-0', { chapter: 3, status: 'CURRENT' }));
  await page.click('dialog .result');
  await until(async () => (await text(page, '.tracking .remote'))[0]?.includes('Chapter'));
  check('linked title shown', (await text(page, '.tracking .linked'))[0] === 'Manga m1 1.0');
  check('progress on the tracker shown', (await text(page, '.tracking .remote'))[0] === 'Reading · Chapter 3');
  check('dialog closed after linking', !(await page.$('dialog[open]')));

  // Edit the progress form and submit it.
  await clickText(page, '.tracking .btn', 'Edit progress');
  await until(async () => (await page.$$('dialog .dui .row-stepper')).length);
  check('progress form header row', (await text(page, 'dialog .row-header strong'))[0] === 'tester');
  check('select uses labels', (await text(page, 'dialog .row-select option')).join() === 'Reading,Completed');
  await page.click('dialog .row-stepper button[aria-label^="Increase"]');
  await until(async () => (await page.$eval('dialog .row-stepper input', (i) => i.value)) === '4');
  await page.select('dialog .row-select select', 'COMPLETED');
  await until(
    async () =>
      (await page.$eval('dialog .row-select select', (s) => s.value)) === 'COMPLETED' &&
      !(await page.$('dialog .dui[aria-busy=true]')),
  );
  await page.type('dialog .row-input input', 'great');
  await page.$eval('dialog .row-input input', (i) => i.dispatchEvent(new Event('change', { bubbles: true })));
  await until(async () => (await calls(page, 'form_action')).some((a) => a.action.row === 'notes'));
  await shot(page, 'tracking-form');
  await page.click('dialog .submit');
  await until(() => page.evaluate(() => !!window.__fake.tracker.submitted));
  const submitted = await page.evaluate(() => window.__fake.tracker.submitted);
  check(
    'submitted values',
    JSON.stringify(submitted) === '{"status":["COMPLETED"],"chapter":4,"private":false,"notes":"great"}',
    JSON.stringify(submitted),
  );
  await until(async () => !(await page.$('dialog[open]')));
  check('form closes after saving', !(await page.$('dialog[open]')));
  await until(async () => (await text(page, '.tracking .remote'))[0] === 'Completed · Chapter 4');
  check('progress refreshed after saving', (await text(page, '.tracking .remote'))[0] === 'Completed · Chapter 4');
  check('form handles closed', (await calls(page, 'form_action')).some((a) => a.action.type === 'close'));

  // Read chapters queue for the tracker and sync.
  await clickText(page, '.chapters li button', 'Read up to here');
  await until(() => page.evaluate(() => window.__fake.tracker.queue.length === 1));
  const q = await page.evaluate(() => window.__fake.tracker.queue);
  check('marking read queues the furthest chapter', q.length === 1 && q[0].chapter_id === 'c5', JSON.stringify(q));
  await page.evaluate(() => window.__fake.tracker.remote.set('s1-0', { chapter: 3, status: 'CURRENT' }));
  await page.evaluate(() => window.__fake.sync());
  await until(async () => (await text(page, '.tracking .remote'))[0] === 'Reading · Chapter 5');
  check('a sync refreshes the panel', (await text(page, '.tracking .remote'))[0] === 'Reading · Chapter 5');
  await shot(page, 'tracking-linked');

  await clickText(page, '.tracking .btn', 'Unlink');
  await until(async () => (await text(page, '.tracking .btn')).includes('Link'));
  check('unlinked', (await text(page, '.tracking .linked')).length === 0);
  await page.close();

  const plain = await open('manga/Mock/m1');
  await until(async () => (await text(plain, 'h1')).length);
  await sleep(200);
  check('no tracking panel without trackers', !(await plain.$('.tracking')));
  await plain.close();
});

await browser.close();
await server.close();
const failed = results.filter((r) => !r.ok);
console.log(`\n${results.length - failed.length}/${results.length} checks passed`);
process.exit(failed.length ? 1 : 0);
