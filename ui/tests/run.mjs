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
import { createServer } from 'vite';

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

const server = await createServer({
  configFile: path.join(ROOT, 'vite.config.ts'),
  server: { port: 0, strictPort: false },
  logLevel: 'warn',
});
await server.listen();
const BASE = server.resolvedUrls.local[0];
const browser = await puppeteer.launch({ executablePath: findChrome(), headless: true, args: ['--no-sandbox'] });

async function open(route, options = {}) {
  const page = await browser.newPage();
  await page.setViewport({ width: 1280, height: 860 });
  page.on('pageerror', (e) => check(`no page errors (${route})`, false, e.message));
  page.on('console', (m) => {
    if (m.type() === 'error' && !/502|Failed to load resource/.test(m.text())) console.log('   console:', m.text());
  });
  await page.setRequestInterception(true);
  page.on('request', (req) => {
    const url = new URL(req.url());
    if (url.host !== 'mock.test') return req.continue();
    const p = decodeURIComponent(url.pathname.split('/').slice(2).join('/'));
    const [kind, , b64] = p.split('/');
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
      await (await r.$('.row-actions .btn:not(.mark)')).click();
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
