// Drives the real window (index.html with mock.js) in a headless Chrome: the file that was clicked or
// asked for must open, every counted hit must be reachable, and no search result may be a broken picture.
// Run: node ui/window.test.mjs   (needs Chrome, Edge or Chromium; set CHROME to its path if it is not found)
import { execFile } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { createServer } from 'node:http';
import assert from 'node:assert/strict';

async function inPage() {
  const B = window.Backend, q = document.getElementById('q'), body = document.getElementById('body');
  const wait = ms => new Promise(r => setTimeout(r, ms));
  const type = text => { q.value = text; q.dispatchEvent(new Event('input')); };
  const press = (key, more) => q.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, ...more }));
  const check = (ok, what) => { if (!ok) throw new Error(what); };
  const opened = []; B.open = path => { opened.push(path); return Promise.resolve(); };

  await wait(300); press('Escape'); // the demo search and its folder

  // Enter and Ctrl+1 right after typing, before the answer is there.
  for (const go of [() => press('Enter'), () => press('1', { ctrlKey: true })]) {
    type('Hund'); await wait(150);
    type('Rechnung Zahnarzt'); go(); await wait(150);
    check(/Rechnung_Zahnarzt/.test(opened.pop()), 'opened a hit of the search before');
  }
  type('Hund'); press('Enter'); type('Hund im'); await wait(150);
  check(!opened.length, 'typing on calls Enter off');

  // Double click into a scrolled list and into the photo grid.
  for (const item of ['.row', '.tile']) {
    type('Fotos letzten Sommer'); await wait(150);
    const el = body.querySelector('.list'); el.style.maxHeight = '200px';
    el.scrollTop = item === '.row' ? 9999 : 60;
    check(el.scrollTop, 'the list does not scroll');
    const r = [...body.querySelectorAll(item)].at(item === '.row' ? -1 : 5).getBoundingClientRect();
    const at = () => document.elementFromPoint(r.x + r.width / 2, r.y + 20);
    const name = at().closest('[data-n]').querySelector('.name')?.textContent || at().closest('[data-n]').title;
    q.blur(); at().click(); at().click(); at().dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
    check(opened.pop()?.endsWith(name), item + ': opened another file than ' + name);
    check(document.activeElement === q, 'the keys are dead after a click');
  }

  // Every counted hit is on screen; thumbnails that come late replace the placeholder, not the list.
  const search = B.search; let asked = 0;
  B.search = async req => {
    const resp = await search(req);
    if (!asked++) resp.hits.forEach(h => { h.thumbnail_path = null; });
    return resp;
  };
  type('Fotos'); await wait(150);
  check(body.querySelectorAll('[data-n]').length === +body.querySelector('.stage').textContent.match(/\d+/)[0], 'hits are missing');
  check(body.querySelector('.tile .nopic') && !body.querySelector('img[src=""]'), 'no placeholder');
  press('ArrowRight'); await wait(500);
  check(asked === 2 && !body.querySelector('.nopic'), 'thumbnails were not asked for again');
  check(body.querySelector('.on').dataset.n === '1', 'the selection moved');

  // The photo grid: one row down and up, then on to the documents and back.
  type('Fotos Hund Schnee Rechnung'); await wait(150);
  const at = () => +body.querySelector('.on').dataset.n, tiles = [...body.querySelectorAll('.tile')];
  const cols = tiles.filter(t => t.offsetTop === tiles[0].offsetTop).length;
  check(cols > 1 && tiles.length > cols && body.querySelector('.row'), 'not a grid with documents below');
  press('ArrowDown'); check(at() === cols, 'down is the next row');
  press('ArrowUp'); check(at() === 0, 'up is the row before');
  for (let i = 0; i <= Math.floor((tiles.length - 1) / cols); i++) press('ArrowDown');
  check(at() === tiles.length, 'down leaves the grid'); press('ArrowUp'); check(at() === tiles.length - 1, 'up enters it');

  // The space bar types, also after a selection; the preview has its own key.
  check(q.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', cancelable: true })), 'the space bar does not type');
  press('y', { ctrlKey: true }); await wait(50); check(document.querySelector('.ql[open]'), 'no preview');
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); check(!document.querySelector('.ql[open]'), 'the preview stays');

  // A hint stays off while the search goes on, and comes back with the next one.
  const off = () => body.querySelectorAll('.prior.off').length;
  type('Fotos Sommer'); await wait(150); body.querySelector('.prior button').click(); await wait(150);
  type('Fotos Sommer Meer'); await wait(150); check(off() === 1, 'the hint came back');
  type('Garten Fotos'); await wait(150); check(off() === 0 && body.querySelector('.prior'), 'the hint is still off');

  // Folder names with spaces, with and without words behind them.
  const scope = () => document.querySelector('.scope')?.textContent || '';
  type('/Urlaub Bar'); await wait(150); check(/Urlaub Bariloche/.test(body.textContent) && !scope(), 'the space ended the name');
  for (const [text, folder, rest] of [['/Urlaub Bariloche See', 'Urlaub Bariloche', 'See'], ['/Fotos Hund im Schnee', 'Fotos', 'Hund im Schnee']]) {
    type(text); await wait(200); check(scope().startsWith(folder) && q.value === rest, text + ': ' + scope() + '|' + q.value); press('Escape');
  }
  type('/Gibtsnicht Hund'); press('Enter'); await wait(150); check(/Kein Ordner/.test(body.textContent) && !opened.length, 'unknown folder');

  // Counts: a cut-off answer does not pass for a total, one file is not "1 Dateien".
  type('Fotos letzten Sommer'); await wait(150); check(body.querySelector('.stage').textContent === 'Die 14 besten Treffer', 'the limit looks like a total');
  type('/Wohnung'); await wait(150); check(/2 Dateien/.test(body.textContent), 'plural');
  type('/Vorträge'); await wait(150); check(/1 Datei$/.test(body.querySelector('.count').textContent), 'singular');
  press('Enter'); await wait(150); check(body.querySelector('.list .sec')?.textContent === 'Neueste in „Vorträge“', 'the heading is outside the list'); press('Escape');

  // Only what really opened is remembered, and it can be forgotten.
  press('Escape'); body.querySelector('[data-act=clear]').click();
  const saved = []; B.saveHome = async home => { saved.push(home.recent.length); };
  const open = B.open; B.open = () => Promise.reject('blocked');
  type('Mietvertrag'); press('Enter'); await wait(150); check(!saved.length, 'remembered a file that did not open');
  check(/Mietvertrag_Wohnung.pdf nicht öffnen. Bei Programmen/.test(document.querySelector('.toast').textContent), 'the wrong reason');
  B.open = open;
  for (const text of ['Apfelkuchen', 'Haushaltsbuch']) { type(text); press('Enter'); await wait(150); }
  press('Escape'); press('ArrowDown'); press('ArrowDown'); // below the two pinned examples
  body.querySelector('[data-act=forget]').click(); body.querySelector('[data-act=clear]').click();
  check(saved.join() === '1,2,1,0' && !/Zuletzt/.test(body.textContent), 'history: ' + saved);

  // Nothing found: says where it looked, tells screen readers, and the window did not jump while typing.
  const panel = document.getElementById('panel');
  type('Fotos'); await wait(150); const tall = panel.offsetHeight;
  type('xyzq'); await wait(150); check(panel.offsetHeight === tall, 'the window jumps');
  check(/Durchsucht: ~/.test(body.textContent) && body.querySelector('[data-flow=add_folders]'), 'no next step');
  await wait(600); check(panel.offsetHeight < tall, 'the window stays tall');
  check(document.getElementById('say').textContent === 'Keine Treffer', 'screen readers hear nothing');
}

const CHROME = [process.env.CHROME, '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
  '/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge', '/usr/bin/google-chrome', '/usr/bin/chromium',
  'C:/Program Files/Google/Chrome/Application/chrome.exe', 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
].find(p => p && existsSync(p));
assert.ok(CHROME, 'no Chrome found, set CHROME');

const TYPES = { js: 'text/javascript', css: 'text/css', html: 'text/html', png: 'image/png', gif: 'image/gif' };
const server = createServer((req, res) => {
  const name = req.url.slice(1) || 'index.html';
  const run = `(${inPage})().then(() => 'ok', e => e.message).then(t => { document.title = 'result: ' + t; });`;
  try {
    let data = name === 'run.js' ? run : readFileSync(new URL('./' + name, import.meta.url));
    if (name === 'index.html') data = String(data).replace('</body>', '<script src="run.js"></script></body>');
    res.writeHead(200, { 'content-type': TYPES[name.split('.').pop()] }).end(data);
  } catch { res.writeHead(404).end(); }
}).listen(0, '127.0.0.1', () => {
  const args = ['--headless', '--disable-gpu', '--window-size=1000,900', '--virtual-time-budget=8000', '--dump-dom', `http://127.0.0.1:${server.address().port}/`];
  execFile(CHROME, args, { timeout: 40_000, maxBuffer: 1e8 }, (err, html) => {
    server.close();
    if (err) throw err;
    assert.equal(html.match(/<title>(.*?)<\/title>/)?.[1], 'result: ok');
    console.log('ui window ok');
  });
});
