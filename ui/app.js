// Search window UI. Talks only to window.Backend (backend.js) with IPC v2 messages.
(() => {
  'use strict';
  const B = window.Backend;
  const MONTHS = ['Jan', 'Feb', 'März', 'Apr', 'Mai', 'Juni', 'Juli', 'Aug', 'Sep', 'Okt', 'Nov', 'Dez'];
  const TAG_COLOR = { pdf: '#d64541', document: '#2b6cd4', spreadsheet: '#1f8a4c', slides: '#d9682b', other: '#6b6e78' };
  const FOLDER_SVG = '<svg width="20" height="20" viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d="M3 6a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>';
  const PIN_SVG = '<svg width="11" height="11" viewBox="0 0 24 24" aria-label="angeheftet"><path fill="currentColor" d="M16 3l5 5-3 1-4 4 1 5-2 2-4-4-5 5-1-1 5-5-4-4 2-2 5 1 4-4z"/></svg>';

  const PHOTO_SVG = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" aria-hidden="true"><rect x="3" y="5" width="18" height="14" rx="2"/><circle cx="8.5" cy="10" r="1.5"/><path d="M4 18l5.5-5 3.5 3 3-2.5 4.5 4"/></svg>';
  const EXAMPLES = ['Rechnung Zahnarzt', 'Hund im Schnee', 'Fotos letzten Sommer'];

  const fold = s => s.toLowerCase().normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/ß/g, 'ss');
  const esc = s => String(s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  const segs = p => p.split(/[\\/]/).filter(Boolean);
  const parentOf = p => p.replace(/[\\/][^\\/]*$/, '') || '/';
  const pretty = p => p.replace(/^\/Users\/[^/]+/, '~').replace(/^[A-Za-z]:\\Users\\[^\\]+/, '~');
  const fmtDate = d => { const [y, m] = d.split('-'); return MONTHS[+m - 1] + ' ' + y; };
  // The keys work with both modifiers everywhere; the hints show the ones this system has.
  const MAC = /Mac/.test(navigator.platform);
  const CMD = MAC ? '⌘' : 'Ctrl+', ALT = MAC ? '⌥' : 'Alt+';
  // The input keeps the focus, so screen readers learn the selection through aria-activedescendant.
  const option = (n, on) => ` id="opt${n}" role="option" aria-selected="${on}"`;
  const ext = f => (f.match(/\.([a-z0-9]+)$/i) || [, '?'])[1].toUpperCase();
  const isFolderMode = () => q.value.startsWith('/') && !/\s/.test(q.value);

  const $ = id => document.getElementById(id);
  const q = $('q'), body = $('body'), field = $('field'), panel = $('panel');
  const S = {
    scopes: [], disabled: new Set(), sel: 0, nav: [], userNav: false, last: null, error: false,
    reqId: 0, answered: 0, next: null, sugg: [], kept: '',
    pins: new Map(), recent: [], homeLoaded: false, looking: null,
    // From the shell: ready | starting | todo | working | failed, with the texts to show.
    app: { state: B.isMock ? 'ready' : 'starting', hotkey: B.isMock ? (MAC ? '⌥ Leertaste' : 'Alt+Leertaste') : null },
  };
  const scopePaths = () => S.scopes.flatMap(sc => sc.paths);

  /* ---------- talking to the daemon ---------- */
  const canSearch = () => S.app.state !== 'todo' && S.app.state !== 'working';
  function update(keepSel) {
    const id = ++S.reqId; // from here on, answers to older input no longer count
    S.error = false;
    if (!keepSel) { S.sel = 0; S.userNav = false; }
    if (canSearch() && isFolderMode()) return refreshFolders(q.value.slice(1), id);
    const raw = q.value;
    if (!canSearch() || (!raw.trim() && !S.scopes.length)) { S.last = null; render(); return settle(id); }
    const req = { query: raw, requestId: id, scope: scopePaths(), disabledPriors: [...S.disabled] };
    B.search(req).then(resp => {
      if (id !== S.reqId) return;
      if (resp.type === 'error') return fail(id);
      if (S.app.state === 'failed') S.app = { ...S.app, state: 'ready' }; // searching works again
      S.last = resp; render(); fetchThumbs(req); settle(id);
    }, () => fail(id));
  }
  function fail(id) { if (id !== S.reqId) return; S.error = true; S.next = null; render(); settle(id); }

  // Until the answer to the current input is there, the list still shows the search before it.
  // Enter and the other keys wait for that answer; typing on calls them off.
  function whenReady(fn) { if (S.answered === S.reqId) fn(); else S.next = fn; }
  function settle(id) { S.answered = id; const next = S.next; S.next = null; if (next) next(); }

  // The daemon makes a missing thumbnail only after it has answered: ask again for those.
  function fetchThumbs(req, waits = [300, 1200, 4000]) {
    if (!waits.length || !S.nav.some(h => h.modality === 'photo' && !h.thumbnail_path)) return;
    setTimeout(() => {
      if (req.requestId !== S.reqId) return;
      B.search(req).then(resp => {
        if (req.requestId !== S.reqId || resp.type === 'error') return;
        const made = new Map(resp.hits.map(h => [h.abs_path, h.thumbnail_path]));
        S.nav.forEach((h, n) => {
          if (h.thumbnail_path || !made.get(h.abs_path)) return;
          h.thumbnail_path = made.get(h.abs_path);
          const el = body.querySelector(`[data-n="${n}"] .pic`); if (el) el.innerHTML = pic(h);
          if (n === S.sel) body.querySelector('.peek').innerHTML = peek(h, queryWords());
        });
        fetchThumbs(req, waits.slice(1));
      }, () => {});
    }, waits[0]);
  }

  function refreshFolders(seg, id) {
    B.listFolders(seg, 20).then(resp => {
      if (id !== S.reqId) return;
      if (resp.type !== 'folders') return fail(id);
      S.sugg = groupFolders(resp.folders, seg);
      if (S.sel >= S.sugg.length) S.sel = 0;
      renderSuggestions(seg); settle(id);
    }, () => fail(id));
  }

  // `/Fotos Hund` without Tab: an exact folder name followed by a space becomes the scope (all same-named folders).
  function autoScope() {
    const m = q.value.match(/^\/(\S+)\s/);
    if (!m || !canSearch()) return false;
    const seg = m[1].replace(/[\\/]$/, ''), parts = fold(seg).split('/'), typed = '/' + m[1];
    const id = S.reqId;
    B.listFolders(seg, 50).then(resp => {
      if (id !== S.reqId) return;
      const exact = resp.type === 'folders' ? resp.folders.map(f => f.path).filter(p => {
        const tail = segs(p).map(fold).slice(-parts.length);
        return tail.length === parts.length && tail.every((x, i) => x === parts[i]);
      }) : [];
      if (exact.length) {
        setScope({ label: segs(exact[0]).slice(-parts.length).join('/'), paths: exact, all: exact.length > 1 });
        q.value = (q.value.slice(typed.length) + S.kept).trimStart(); S.kept = '';
      }
      update();
    }, () => fail(id));
    return true;
  }

  /* ---------- folder scope ---------- */
  function groupFolders(folders, seg) {
    const depth = Math.max(1, fold(seg).split('/').filter(Boolean).length);
    const groups = new Map();
    for (const f of folders) {
      const k = segs(f.path).slice(-depth).join('/');
      if (!groups.has(k)) groups.set(k, []);
      groups.get(k).push(f);
    }
    const out = [];
    for (const [k, fs] of groups) {
      const count = fs.reduce((n, f) => n + f.file_count, 0);
      if (fs.length > 1) out.push({ label: k, paths: fs.map(f => f.path), hint: fs.length + ' Ordner mit diesem Namen', count, all: true });
      for (const f of fs) out.push({ label: k, paths: [f.path], hint: pretty(parentOf(f.path)), count: f.file_count, sub: fs.length > 1 });
    }
    return out.slice(0, 9);
  }
  function setScope(sc) {
    S.scopes = [{ label: sc.label, paths: sc.paths, hint: sc.all ? 'alle ' + sc.paths.length : segs(parentOf(sc.paths[0])).pop() }];
    renderScopes();
  }
  function clearScope() { S.scopes = []; renderScopes(); }
  function acceptSuggestion(i) {
    const s = S.sugg[i]; if (!s) return;
    setScope(s); q.value = S.kept; S.kept = ''; update(); q.focus();
  }
  // The button does what typing `/` does, and puts words that are already there aside until a folder is chosen.
  function toggleFolders() {
    if (isFolderMode()) { q.value = S.kept; S.kept = ''; } else { S.kept = q.value; q.value = '/'; }
    update(); q.focus();
  }

  /* ---------- rendering ---------- */
  function renderScopes() {
    field.querySelectorAll('.scope').forEach(n => n.remove());
    for (const sc of S.scopes) {
      const el = document.createElement('span'); el.className = 'scope'; el.title = sc.paths.map(pretty).join('\n');
      el.innerHTML = `${FOLDER_SVG.replace(/20/g, '14')}${esc(sc.label)}${sc.hint ? ` <small>${esc(sc.hint)}</small>` : ''}<button aria-label="Ordnerfilter entfernen">×</button>`;
      el.querySelector('button').onclick = () => { clearScope(); update(); q.focus(); };
      field.insertBefore(el, q);
    }
    q.placeholder = S.scopes.length ? 'In diesem Ordner suchen …' : 'Suchen … (/ für Ordner)';
  }

  const queryWords = () => fold(q.value).split(/[^a-z0-9]+/).filter(w => w.length >= 3);
  function hl(text, words) {
    let out = esc(text);
    for (const t of words) {
      const re = new RegExp('(^|[^\\p{L}\\p{N}])(' + t.replace(/[.*+?^${}()|[\]\\]/g, '\\$&') + '[\\p{L}\\p{N}]*)', 'giu');
      out = out.replace(re, (m0, a, b) => fold(b).startsWith(t) ? a + '<mark>' + b + '</mark>' : m0);
    }
    return out;
  }
  const thumb = h => h.thumbnail_path ? B.thumbUrl(h.thumbnail_path) : '';
  // A neutral picture sign stands in for a photo whose thumbnail is missing or broken.
  const pic = h => thumb(h) ? `<img src="${thumb(h)}" alt="">` : `<div class="nopic">${PHOTO_SVG}</div>`;
  const icon = h => h.modality === 'photo' ? `<div class="pic">${pic(h)}</div>`
    : `<div class="doc-ico"><b style="background:${TAG_COLOR[h.modality] || TAG_COLOR.other}">${esc(ext(h.abs_path))}</b></div>`;
  const hotkey = n => (S.pins.has(S.nav[n].abs_path) ? PIN_SVG : '') + (n < 9 ? CMD + (n + 1) : '');

  function rowHtml(h, n, words) {
    return `<div class="row${n === S.sel ? ' on' : ''}"${option(n, n === S.sel)} data-n="${n}" draggable="true">
      <div class="ico">${icon(h)}</div>
      <div style="min-width:0"><div class="name">${hl(h.filename, words)}</div><div class="sub">${esc(h.badge)}${h.snippet ? ' — ' + hl(h.snippet, words) : ''}</div></div>
      <span class="hk">${hotkey(n)}</span></div>`;
  }
  function peek(h, words) {
    if (!h) return '';
    const vis = h.modality === 'photo' ? `<div class="big">${pic(h)}</div>`
      : `<div class="page"><div class="ln" style="width:45%"></div><p>${hl(h.snippet || h.filename, words)}</p><div class="ln"></div><div class="ln" style="width:80%"></div><div class="ln" style="width:65%"></div></div>`;
    return `<button class="shot" aria-label="Große Vorschau von ${esc(h.filename)}">${vis}</button><h3>${esc(h.filename)}</h3><div class="badge">${esc(h.badge)}</div>
      ${h.reasons.length ? `<div class="lbl">Gefunden über</div><div class="why">${h.reasons.map(r => `<span>${esc(r.label)}</span>`).join('')}</div>` : ''}
      <div class="lbl">Ort</div><div class="path">${esc(pretty(parentOf(h.abs_path)))}/</div><button class="btn" data-act="copy">Pfad kopieren</button>`;
  }
  const revealLabel = h => !MAC ? 'Im Explorer zeigen' : /\.photoslibrary\//.test(h.abs_path) ? 'In Fotos zeigen' : 'Im Finder zeigen';
  function actions() {
    const h = S.nav[S.sel]; if (!h) return '';
    const button = (act, label, key, title = '') => `<button data-act="${act}"${title && ` title="${title}"`}>${label}<kbd aria-hidden="true">${key}</kbd></button>`;
    return `<span class="acts">${button('open', 'Öffnen', '↵', 'Auch per Doppelklick auf den Treffer')}${button('reveal', revealLabel(h), CMD + '↵')}${
      button('pin', S.pins.has(h.abs_path) ? 'Lösen' : 'Anheften', ALT + 'P')}${button('look', 'Vorschau', '␣')}</span>`;
  }

  function announce() {
    const on = body.hidden ? null : body.querySelector('[aria-selected="true"]');
    q.setAttribute('aria-expanded', String(!!on));
    if (on) q.setAttribute('aria-activedescendant', on.id); else q.removeAttribute('aria-activedescendant');
  }

  function renderSuggestions(seg) {
    S.nav = [];
    body.hidden = false;
    if (!S.sugg.length) { body.innerHTML = `<div class="empty">Kein Ordner heißt „${esc(seg)}“. Tippe weiter oder lösche den Schrägstrich, um normal zu suchen.</div>`; return announce(); }
    body.innerHTML = `<div class="sec" style="padding:10px 18px 2px">Nur in diesem Ordner suchen</div><div class="sugg" role="listbox" aria-label="Ordner">${S.sugg.map((s, i) => `
      <div class="row${i === S.sel ? ' on' : ''}"${option(i, i === S.sel)} data-i="${i}"${s.sub ? ' style="padding-left:34px"' : ''}>
        <div class="ico">${FOLDER_SVG}</div>
        <div style="min-width:0"><div class="name">${s.all ? 'Alle „' + esc(s.label) + '“' : esc(s.label)}</div><div class="sub">${esc(s.hint)}</div></div>
        <div class="count">${s.count} Dateien</div>
      </div>`).join('')}</div>
      <div class="foot"><span class="keys"><span><kbd>Tab</kbd>übernehmen</span><span><kbd>↑</kbd><kbd>↓</kbd>wählen</span></span><span>Ordner aus dem Index</span></div>`;
    announce();
  }

  // Empty field: pinned files and files opened through the search, so the window helps before typing.
  function homeHtml() {
    const pinned = [...S.pins.values()];
    const recent = S.recent.filter(h => !S.pins.has(h.abs_path));
    if (!pinned.length && !recent.length) return null;
    S.nav = [...pinned, ...recent];
    if (S.sel >= S.nav.length) S.sel = 0;
    return `<div class="cols"><div class="list" role="listbox" aria-label="Treffer">`
      + (pinned.length ? `<div class="sec">Angeheftet</div>` + pinned.map((h, i) => rowHtml(h, i, [])).join('') : '')
      + (recent.length ? `<div class="sec">Zuletzt geöffnet</div>` + recent.map((h, j) => rowHtml(h, pinned.length + j, [])).join('') : '')
      + `</div><aside class="peek">${peek(S.nav[S.sel], [])}</aside></div><div class="foot"><span>Tippen zum Suchen</span>${actions()}</div>`;
  }

  /* ---------- in place of results: setup, reading files, errors, first use ---------- */
  const dog = moving => `<picture>${moving ? '<source srcset="dog.gif" media="(prefers-reduced-motion: no-preference)">' : ''}<img class="dog" src="dog.png" alt=""></picture>`;
  const reopenHint = () => S.app.hotkey ? `<kbd>${esc(S.app.hotkey)}</kbd> öffnet dieses Fenster jederzeit wieder.`
    : `Das Symbol ${MAC ? 'in der Menüleiste' : 'im Infobereich'} öffnet dieses Fenster jederzeit wieder.`;
  const step = a => `<p>${esc(a.text)}</p><div class="load"><progress max="100"${a.percent == null ? '' : ` value="${a.percent}"`} aria-label="${esc(a.title)}"></progress>${a.percent == null ? '' : a.percent + ' %'}</div>`;

  // What there is to say instead of results; null while the search works.
  function message() {
    const a = S.app, idle = !q.value.trim() && !S.scopes.length;
    if (!canSearch() || (a.state === 'failed' && (idle || S.error))) return a;
    if (!S.error) return null;
    return a.state === 'starting' ? { title: 'Einen Moment noch', text: 'Lailaps startet gerade. Deine Suche läuft gleich von selbst.' }
      : { state: 'failed', title: 'Die Suche antwortet nicht', text: 'Starte sie neu, deine Eingabe bleibt stehen.', actions: [['restart', 'Suche neu starten']] };
  }
  function messageHtml(a) {
    const buttons = (a.actions || []).map(([flow, label], i) => `<button class="btn${i ? '' : ' main'}" data-flow="${flow}">${esc(label)}</button>`).join('');
    return `<div class="state">${a.state === 'failed' ? '' : dog(a.state === 'working')}<div><h2>${esc(a.title)}</h2>${
      a.state === 'working' ? `<div class="step">${step(a)}</div><p>${q.value.trim() ? 'Deine Suche läuft danach von selbst. ' : ''}Du kannst solange weiterarbeiten. ${reopenHint()}</p>` : `<p>${esc(a.text)}</p>`
    }${buttons && `<div class="btns">${buttons}</div>`}${a.log ? `<details><summary>Log anzeigen</summary><pre>${esc(a.log)}</pre></details>` : ''}</div></div>`;
  }
  const introHtml = () => `<div class="state">${dog()}<div><h2>Wonach suchst du?</h2><p>Beschreibe die Datei oder das Foto mit deinen Worten, zum Beispiel:</p>
    <div class="btns">${EXAMPLES.map(t => `<button class="btn" data-example="${t}">${t}</button>`).join('')}</div><p>${reopenHint()}</p></div></div>`;

  function render() {
    const said = message();
    if (!said && isFolderMode()) return;
    let html;
    if (said) {
      S.nav = [];
      html = messageHtml(said);
    } else if (!S.last) {
      html = homeHtml();
      if (html === null) {
        S.nav = [];
        // Until the first file was opened through the search.
        if (S.homeLoaded && S.app.state === 'ready') html = introHtml();
        else { body.hidden = true; body.innerHTML = ''; return announce(); }
      }
    } else {
      html = resultsHtml(S.last);
    }
    body.hidden = false;
    body.innerHTML = html;
    announce(); showSelected();
  }
  const showSelected = () => { const on = body.querySelector('.on'); if (on) on.scrollIntoView({ block: 'nearest', inline: 'nearest' }); };

  // Moves the highlight without rebuilding the list. It keeps its scroll position that way, and the
  // second click of a double click meets the same file as the first.
  function select(n) { S.sel = n; S.userNav = true; paint(); }
  function paint() {
    body.querySelectorAll('[data-n]').forEach(el => {
      const n = +el.dataset.n, on = n === S.sel, hk = el.querySelector('span.hk');
      el.classList.toggle('on', on); el.setAttribute('aria-selected', on);
      if (hk) hk.innerHTML = hotkey(n);
    });
    body.querySelector('.peek').innerHTML = peek(S.nav[S.sel], queryWords());
    body.querySelector('.acts').outerHTML = actions();
    announce();
  }

  function resultsHtml(resp) {
    const { hits, priors } = resp, words = queryWords();
    const photos = hits.filter(h => h.modality === 'photo');
    const useStrip = q.value.trim() && photos.length >= 3 && hits.slice(0, 3).some(h => h.modality === 'photo');
    const strip = useStrip ? photos : [];
    const docs = useStrip ? hits.filter(h => h.modality !== 'photo') : hits;
    S.nav = [...strip, ...docs];
    if (S.sel >= S.nav.length) S.sel = Math.max(0, S.nav.length - 1);

    // No query, only a folder: its newest files in date order, photos and documents mixed.
    const newest = !q.value.trim() && S.scopes.length && hits.length;
    let html = newest ? `<div class="sec">Neueste in „${esc(S.scopes[0].label)}“</div>` : '';
    if (priors.length) html += `<div class="priors">Verstanden:${priors.map(p => {
      const off = S.disabled.has(p.key);
      return `<span class="prior${off ? ' off' : ''}">${esc(p.label)}<button data-k="${esc(p.key)}" aria-label="${off ? 'Wieder berücksichtigen' : 'Nicht berücksichtigen'}">${off ? '↺' : '×'}</button></span>`;
    }).join('')}</div>`;
    if (!hits.length) {
      const sc = S.scopes[0];
      html += `<div class="state">${dog()}<div><h2>Keine Treffer${sc ? ` in „${esc(sc.label)}“` : ''}</h2>${sc ? `<div class="btns"><button class="btn" data-act="everywhere">Überall suchen</button></div>` : ''}</div></div>`;
    } else {
      html += `<div class="cols"><div class="list" role="listbox" aria-label="Treffer">`;
      if (strip.length) {
        html += `<div class="sec">Fotos</div><div class="strip">${strip.map((h, i) => `
          <div class="tile${i === S.sel ? ' on' : ''}"${option(i, i === S.sel)} data-n="${i}" draggable="true" aria-label="${esc(h.filename)}" title="${esc(h.filename)}"><div class="pic">${pic(h)}</div>${i < 9 ? `<b class="hk">${CMD}${i + 1}</b>` : ''}<span>${h.date ? esc(fmtDate(h.date)) : ''}</span></div>`).join('')}</div>`;
        if (docs.length) html += `<div class="sec">Dokumente</div>`;
      }
      html += docs.map((h, j) => rowHtml(h, strip.length + j, words)).join('');
      html += `</div><aside class="peek">${peek(S.nav[S.sel], words)}</aside></div>`;
    }
    return html + `<div class="foot"><span class="stage">${hits.length} Treffer · ${resp.latency_ms} ms</span>${actions()}</div>`;
  }

  /* ---------- mouse ---------- */
  body.addEventListener('click', e => {
    const at = sel => e.target.closest(sel), button = at('button');
    if (at('details')) return; // text to select and copy
    if (at('[data-n]')) select(+at('[data-n]').dataset.n);
    else if (at('[data-i]')) acceptSuggestion(+at('[data-i]').dataset.i);
    else if (at('.shot')) quickLook();
    else if (button) {
      const { k, act: kind, flow, example } = button.dataset;
      if (k) { S.disabled.has(k) ? S.disabled.delete(k) : S.disabled.add(k); update(true); }
      else if (example) { q.value = example; onInput(); }
      else if (flow) B.runFlow(flow);
      else if (kind === 'everywhere') { clearScope(); update(); }
      else whenReady(() => kind === 'look' ? quickLook() : act(kind));
    }
    if (!qlOpen()) q.focus(); // the keys work only there
  });
  body.addEventListener('dblclick', e => {
    const el = e.target.closest('[data-n]'); if (el) { S.sel = +el.dataset.n; act('open'); }
  });
  body.addEventListener('dragstart', e => {
    e.preventDefault(); // the page can only drag text; the shell drags the file
    const el = e.target.closest('[data-n]'); if (!el) return;
    const h = S.nav[+el.dataset.n];
    B.drag(h.abs_path).then(() => { if (B.isMock) toast('Würde als Datei ziehen: ' + h.filename); },
      err => toast(/^Die Datei liegt/.test(err) ? err : 'Konnte ' + h.filename + ' nicht ziehen. Wurde die Datei verschoben?'));
  });
  body.addEventListener('error', e => { if (e.target.closest('.pic, .big')) e.target.outerHTML = pic({}); }, true);
  $('folders').onclick = toggleFolders;

  /* ---------- actions ---------- */
  function toast(msg) {
    document.querySelectorAll('.toast').forEach(t => t.remove());
    const t = document.createElement('div'); t.className = 'toast'; t.textContent = msg; (qlOpen() || document.body).appendChild(t);
    setTimeout(() => t.remove(), 2200);
  }
  // Not saved before the stored list has been read, so a failed read can never overwrite it.
  function saveHome() {
    if (!S.homeLoaded) return;
    B.saveHome({ pins: [...S.pins.values()], recent: S.recent }).catch(() => toast('Angeheftete und Verlauf wurden nicht gespeichert.'));
  }
  function loadHome() {
    B.loadHome().then(home => {
      S.pins = new Map([...home.pins.map(h => [h.abs_path, h]), ...S.pins]);
      S.recent = [...S.recent, ...home.recent.filter(h => !S.recent.some(r => r.abs_path === h.abs_path))].slice(0, 5);
      S.homeLoaded = true;
      render();
    }, () => toast('Angeheftete und Verlauf konnten nicht geladen werden.'));
  }
  function act(kind) {
    const h = S.nav[S.sel]; if (!h) return;
    if (kind === 'open' || kind === 'reveal') {
      S.recent = [h, ...S.recent.filter(r => r.abs_path !== h.abs_path)].slice(0, 5);
      (kind === 'open' ? B.open : B.reveal)(h.abs_path).then(
        () => { if (B.isMock) toast((kind === 'open' ? 'Würde öffnen: ' : 'Würde im Ordner zeigen: ') + h.filename); },
        err => toast(/^Fotos darf/.test(err) ? err : 'Konnte ' + h.filename + ' nicht öffnen. Wurde die Datei verschoben?'));
      saveHome();
    }
    if (kind === 'copy') {
      try { navigator.clipboard.writeText(h.abs_path).then(() => toast('Pfad kopiert'), () => toast(h.abs_path)); } catch (e) { toast(h.abs_path); }
    }
    if (kind === 'pin') {
      const had = S.pins.delete(h.abs_path); if (!had) S.pins.set(h.abs_path, h);
      toast((had ? 'Losgelöst: ' : 'Angeheftet: ') + h.filename); saveHome();
      if (S.last) paint(); else render();
    }
  }
  function quickLook() {
    const h = S.nav[S.sel]; if (!h) return;
    const here = B.isMock || !MAC, photo = h.modality === 'photo' && h.thumbnail_path;
    if (here && photo) showPreview(h); // the thumbnail at once, the full picture when it is read
    if (h === S.looking) return;
    S.looking = h;
    if (!MAC && h.modality === 'pdf') toast('Vorschau wird geladen …'); // Windows takes a second or two to draw the page
    B.preview(h.abs_path).finally(() => { if (S.looking === h) S.looking = null; }).then(url => {
      const ql = document.querySelector('.ql');
      if (here && photo) { if (url && ql && ql.hit === h) sharpen(ql, url); }
      else if (here && S.nav[S.sel] === h) showPreview(h, url); // not over a newer selection
    }, err => toast(/^Die Datei liegt/.test(err) ? err : 'Keine Vorschau für ' + h.filename + '. Wurde die Datei verschoben?'));
  }
  function showPreview(h, url) {
    let ql = document.querySelector('.ql');
    if (ql && ql.hit !== h) { ql.remove(); ql = null; }
    if (!ql) {
      document.querySelectorAll('.toast').forEach(t => t.remove());
      const photo = h.modality === 'photo' && h.thumbnail_path;
      ql = document.createElement('dialog'); ql.className = 'ql'; ql.hit = h;
      ql.setAttribute('aria-label', 'Vorschau von ' + h.filename);
      ql.innerHTML = `<div class="card" tabindex="-1" autofocus><header><b>${esc(h.filename)}</b><span>Leertaste oder Esc schließt</span><button aria-label="Vorschau schließen">×</button></header><div class="content${photo ? '' : ' fly'}">${
        photo ? `<img class="fly" src="${thumb(h)}" alt="${esc(h.filename)}">` : url ? `<img src="${url}" alt="${h.modality === 'photo' ? '' : 'Erste Seite von '}${esc(h.filename)}">`
          : h.modality === 'photo' ? `<div class="big">${pic(h)}</div>` : `<div class="page"><div class="ln" style="width:40%"></div><p>${esc(h.snippet || '')}</p><div class="ln"></div><div class="ln" style="width:85%"></div><div class="ln" style="width:70%"></div></div>`
      }</div></div>`;
      const img = ql.querySelector('img.fly'), shown = photo && body.querySelector('.on img');
      if (shown && shown.naturalWidth) img.style.setProperty('--ratio', shown.naturalWidth / shown.naturalHeight);
      ql.onclick = e => { if (e.target === ql || e.target.closest('header button')) fly(ql, false); };
      ql.oncancel = e => { e.preventDefault(); fly(ql, false); };
      document.body.appendChild(ql);
    }
    if (!ql.open) fly(ql, true);
  }
  // Thumbnails are cut to a square: the frame then opens up to the shape of the whole picture.
  function sharpen(ql, url) {
    const full = new Image(); full.src = url;
    full.decode().then(() => {
      const img = ql.querySelector('img.fly');
      img.src = url; img.style.setProperty('--ratio', full.naturalWidth / full.naturalHeight);
    }, () => {}); // unreadable: the thumbnail stays
  }

  /* The picture in the list is the anchor: it grows into the card and shrinks back into its place.
     Timing follows two recordings (open-ui 1312027121, 1093833219): fastest at once, then a soft landing. */
  const calm = matchMedia('(prefers-reduced-motion: reduce)');
  const REST = { transform: 'none', clipPath: 'inset(0px round 8px)', opacity: 1 };
  // The largest copy on screen: the preview column, in a narrow window the row or tile.
  const anchor = () => [...body.querySelectorAll('.shot img, .shot .page, .shot .nopic, .on img, .on .nopic, .on .doc-ico')].filter(el => el.offsetWidth).sort((a, b) => b.offsetWidth - a.offsetWidth)[0];
  // `el` (without its transform) laid over `src`: scaled evenly, the overhang cut off like object-fit: cover.
  function over(src, el) {
    const s = src.getBoundingClientRect(), f = el.getBoundingClientRect();
    const k = Math.max(s.width / f.width, s.height / f.height);
    const cut = (full, seen) => Math.max(0, (full - seen / k) / 2) + 'px';
    return {
      transform: `translate(${s.x + s.width / 2 - f.x - f.width / 2}px, ${s.y + s.height / 2 - f.y - f.height / 2}px) scale(${k})`,
      clipPath: `inset(${cut(f.height, s.height)} ${cut(f.width, s.width)} round ${parseFloat(getComputedStyle(src).borderRadius) / k}px)`,
      opacity: el.tagName === 'IMG' ? 1 : 0, // a page only resembles its miniature, so it fades
    };
  }
  // Can be turned around at any moment: it always starts from what is on screen now.
  function fly(ql, open) {
    const el = ql.querySelector('.fly'), src = anchor(), css = getComputedStyle(el);
    const now = ql.flight && { transform: css.transform, clipPath: css.clipPath, opacity: css.opacity };
    if (ql.flight) ql.flight.cancel();
    const away = src && !calm.matches ? over(src, el) : { ...REST, opacity: 0 };
    ql.classList.toggle('on', open);
    // Closed at once, only the picture is still on its way: the next key already goes to the search field.
    if (open) ql.showModal(); else { ql.close(); q.focus(); }
    if (open && away.opacity) src.classList.add('out');
    ql.flight = el.animate(open ? [now || away, REST] : [now, away], { duration: calm.matches ? 120 : open ? 320 : 240, easing: 'cubic-bezier(.16, 1, .3, 1)', fill: 'forwards' });
    if (!open) ql.flight.onfinish = () => { ql.remove(); body.querySelectorAll('.out').forEach(n => n.classList.remove('out')); };
  }
  const qlOpen = () => document.querySelector('.ql[open]');
  function setOpen(open) {
    if (!open && !B.isMock) return B.hide();
    panel.classList.toggle('closed', !open); $('reopen').hidden = open;
    if (open) setTimeout(() => q.focus(), 30);
  }

  /* ---------- keyboard ---------- */
  function onInput() {
    ++S.reqId; S.next = null;
    if (!q.value.startsWith('/')) S.kept = '';
    if (!autoScope()) update();
  }
  q.addEventListener('input', onInput);
  q.addEventListener('keydown', e => {
    const folderMode = isFolderMode();
    const n = folderMode ? S.sugg.length : S.nav.length;
    const atEnd = q.selectionStart === q.value.length;
    const inStrip = !!body.querySelector('.tile.on');
    const move = to => {
      e.preventDefault(); if (!n) return;
      if (!folderMode) { select(to); return showSelected(); }
      S.sel = to; renderSuggestions(q.value.slice(1));
    };
    if (e.key === 'ArrowDown' || (e.key === 'ArrowRight' && inStrip && atEnd)) {
      return move(Math.min(S.sel + 1, n - 1));
    }
    if (e.key === 'ArrowUp' || (e.key === 'ArrowLeft' && inStrip && atEnd)) {
      return move(Math.max(S.sel - 1, 0));
    }
    if (folderMode && (e.key === 'Tab' || e.key === 'Enter')) { e.preventDefault(); return whenReady(() => acceptSuggestion(S.sel)); }
    if (e.key === 'Backspace' && q.selectionStart === 0 && q.selectionEnd === 0 && S.scopes.length) { e.preventDefault(); clearScope(); return update(); }
    if ((e.metaKey || e.ctrlKey) && /^[1-9]$/.test(e.key) && !folderMode) {
      e.preventDefault();
      return whenReady(() => { if (S.nav[+e.key - 1]) { select(+e.key - 1); act('open'); } });
    }
    if (e.altKey && e.code === 'KeyP') { e.preventDefault(); return whenReady(() => act('pin')); }
    if (e.key === 'Enter') { e.preventDefault(); return whenReady(() => act(e.metaKey || e.ctrlKey ? 'reveal' : 'open')); }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'c' && q.selectionStart === q.selectionEnd) { e.preventDefault(); return whenReady(() => act('copy')); }
    if (e.key === ' ' && S.userNav && S.nav[S.sel]) { e.preventDefault(); return quickLook(); }
    if (e.key === 'Escape') {
      e.preventDefault();
      if (S.kept) toggleFolders();
      else if (q.value || S.scopes.length) { q.value = ''; clearScope(); update(); } else setOpen(false);
    }
  });
  document.addEventListener('keydown', e => {
    const ql = qlOpen(); if (!ql) return;
    const open = e.key === 'Enter' && e.target.tagName !== 'BUTTON';
    if (e.key !== ' ' && e.key !== 'Escape' && !open) return;
    e.preventDefault(); e.stopPropagation();
    if (e.repeat) return; // a held space bar would open and close in turn
    fly(ql, false);
    if (open) act(e.metaKey || e.ctrlKey ? 'reveal' : 'open');
  }, true);
  $('reopen').onclick = () => setOpen(true);

  /* ---------- start ---------- */
  if (B.isMock) {
    $('helper').hidden = false;
    $('exs').querySelectorAll('.ex').forEach(b => b.onclick = () => {
      setOpen(true); clearScope(); S.disabled.clear();
      q.value = b.textContent; onInput(); q.focus();
    });
    q.value = '/Fotos Hund im Schnee'; onInput();
  } else {
    document.body.classList.add('app', MAC ? 'mac' : 'other');
    // The window has no frame and is as tall as the panel.
    new ResizeObserver(() => B.fit(panel.offsetHeight)).observe(panel);
    window.addEventListener('focus', () => {
      q.focus(); q.select(); // the hotkey: type over the last search
      fadeNotice();
    });
    render();
  }
  // Good news goes away by itself, but only once the window is in front to be read.
  let noticeTimer;
  function fadeNotice() { clearTimeout(noticeTimer); noticeTimer = setTimeout(() => { $('status').hidden = true; }, 8000); }
  // The shell reports setup, reading files and errors here (`Status` in crates/lailaps-app).
  window.showStatus = a => {
    const old = S.app; S.app = a;
    if ((a.notice || '') !== (old.notice || '')) {
      $('status').textContent = a.notice; $('status').hidden = !a.notice;
      if (document.hasFocus()) fadeNotice();
    }
    const live = body.querySelector('.state .step');
    if (live && a.state === 'working' && a.title === old.title) live.innerHTML = step(a); // the dog runs on
    else if (a.state !== old.state) update(true); // also runs the search that had to wait
    else render();
  };

  loadHome();
  q.focus();
})();
