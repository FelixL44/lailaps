// Checks the JS side of the IPC v2 contract: requests built by backend.js and answers from mock.js
// must have the same shape as fixtures/ipc-v2.json, which `cargo test -p indexer-ipc` checks against Rust.
// Run: node ui/contract.test.mjs
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import assert from 'node:assert/strict';

const require = createRequire(import.meta.url);
require('./mock.js');
require('./backend.js');
const { IndexerMock: mock, Backend: backend } = globalThis;
const fixture = JSON.parse(readFileSync(new URL('./fixtures/ipc-v2.json', import.meta.url), 'utf8'));
const byType = list => Object.fromEntries(list.map(m => [m.type, m]));
const fxReq = byType(fixture.requests), fxResp = byType(fixture.responses);

// Mirrors the serde enums in crates/indexer-ipc/src/lib.rs.
const ENUMS = {
  stage: ['fast', 'refined'],
  modality: ['photo', 'pdf', 'document', 'spreadsheet', 'slides', 'other'],
  kind: ['filename', 'folder', 'text', 'ocr', 'image_content', 'place', 'date', 'modality', 'provenance'],
};

function sameShape(expected, actual, path = '$') {
  if (expected === null || actual === null) return; // Option<T>: either side may be None
  if (Array.isArray(expected)) {
    assert.ok(Array.isArray(actual), `${path}: expected array`);
    if (expected.length) actual.forEach((a, i) => sameShape(expected[0], a, `${path}[${i}]`));
    return;
  }
  assert.equal(typeof actual, typeof expected, `${path}: type`);
  if (typeof expected !== 'object') return;
  assert.deepEqual(Object.keys(actual).sort(), Object.keys(expected).sort(), `${path}: fields`);
  for (const k of Object.keys(expected)) {
    if (ENUMS[k] && typeof actual[k] === 'string') assert.ok(ENUMS[k].includes(actual[k]), `${path}.${k}: unknown value ${actual[k]}`);
    sameShape(expected[k], actual[k], `${path}.${k}`);
  }
}

const searchReq = backend.requests.search({ query: 'Hund im Schnee', requestId: 1, rerank: true, scope: ['/Users/familie/Bilder/Fotos'], disabledPriors: [] });
sameShape(fxReq.search, searchReq);
sameShape(fxReq.list_folders, backend.requests.listFolders('Fotos'));

const results = mock.handle(searchReq);
assert.ok(results.hits.length > 0, 'mock search should find the snow dogs');
assert.equal(results.request_id, 1);
sameShape(fxResp.search_results, results);

// scope is a hard filter: nothing outside the chosen folder
assert.ok(results.hits.every(h => h.abs_path.startsWith('/Users/familie/Bilder/Fotos/')), 'scope leaked');

// no query, only a folder: its newest files first
const newest = mock.handle(backend.requests.search({ query: '', requestId: 3, rerank: false, scope: ['/Users/familie/Bilder/Fotos'], disabledPriors: [] })).hits;
assert.ok(newest.length > 1 && newest.every((h, i) => !i || newest[i - 1].date >= h.date), 'newest first');

// priors are reported and can be switched off
const summer = mock.handle(backend.requests.search({ query: 'Fotos letzten Sommer', requestId: 2, rerank: false, scope: [], disabledPriors: [] }));
assert.deepEqual(summer.priors.map(p => p.key), ['kind:photo', 'season:summer:2026']);
assert.equal(summer.hits[0].date.slice(0, 7) >= '2026-06', true, 'summer 2026 photo should rank first');

const folders = mock.handle(backend.requests.listFolders('Fotos/20'));
sameShape(fxResp.folders, folders);
assert.ok(folders.folders.some(f => f.path.endsWith('/Fotos/2019')));

sameShape(fxResp.error, mock.handle({ type: 'status' }));
console.log('ui contract ok');
