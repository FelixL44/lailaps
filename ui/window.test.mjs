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

  // Double click into a scrolled list and a scrolled photo strip.
  for (const [box, item] of [['.list', '.row'], ['.strip', '.tile']]) {
    type('Fotos letzten Sommer'); await wait(150);
    const el = body.querySelector(box); el.style.maxHeight = '260px';
    el.scrollTop = el.scrollLeft = 9999;
    const { top, left } = el.scrollTop ? { top: el.scrollTop, left: 0 } : { top: 0, left: el.scrollLeft };
    check(top || left, box + ' does not scroll');
    const r = [...body.querySelectorAll(item)].pop().getBoundingClientRect();
    const at = () => document.elementFromPoint(r.x + r.width / 2, r.y + 20);
    const name = at().closest('[data-n]').querySelector('.name')?.textContent || at().closest('[data-n]').title;
    q.blur(); at().click(); at().click(); at().dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
    check(opened.pop()?.endsWith(name), box + ': opened another file than ' + name);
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
  check(body.querySelectorAll('[data-n]').length === parseInt(body.querySelector('.stage').textContent, 10), 'hits are missing');
  check(body.querySelector('.tile .nopic') && !body.querySelector('img[src=""]'), 'no placeholder');
  press('ArrowRight'); await wait(500);
  check(asked === 2 && !body.querySelector('.nopic'), 'thumbnails were not asked for again');
  check(body.querySelector('.on').dataset.n === '1', 'the selection moved');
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
