// Mock daemon: answers `search` and `list_folders` with the IPC v2 shapes from crates/indexer-ipc
// (checked against fixtures/ipc-v2.json by contract.test.mjs). Synthetic files only, no real data.
// shortcut: ranking is a toy keyword scorer, replace by the real daemon once FEL-229 lands.
(function (root) {
  'use strict';
  const H = '/Users/familie';
  const FOLDERS = [
    H + '/Bilder/Fotos', H + '/Bilder/Fotos/2019', H + '/Bilder/Fotos/2026', H + '/Bilder/Fotos/Urlaub Bariloche',
    H + '/Downloads/Fotos', '/Volumes/Familie/Fotos', '/Volumes/Familie/Fotos/Weihnachten',
    H + '/Dokumente', H + '/Dokumente/Uni/Mexiko', H + '/Dokumente/Steuer', H + '/Dokumente/Steuer/2024', H + '/Dokumente/Steuer/2023',
    H + '/Dokumente/Scans', H + '/Dokumente/Wohnung', H + '/Dokumente/Rezepte', H + '/Dokumente/Vorträge',
  ];
  const ITEMS = [
    { file: 'IMG_4021.HEIC', kind: 'photo', folder: H + '/Bilder/Fotos/2019', date: '2019-01-14', visual: 'hund schnee winter weiss wiese spielen', place: 'Bariloche', th: 'snowdog' },
    { file: 'IMG_4022.HEIC', kind: 'photo', folder: H + '/Bilder/Fotos/2019', date: '2019-01-14', visual: 'hund schnee winter rennen', place: 'Bariloche', th: 'snowdog2' },
    { file: 'IMG_5530.JPG', kind: 'photo', folder: '/Volumes/Familie/Fotos/Weihnachten', date: '2019-12-24', visual: 'weihnachten schnee familie baum lichter abend', place: 'Freiburg', th: 'xmas' },
    { file: 'DSC_0193.JPG', kind: 'photo', folder: H + '/Bilder/Fotos/Urlaub Bariloche', date: '2024-08-03', visual: 'berge see schnee gipfel landschaft', place: 'Bariloche', th: 'lake' },
    { file: 'IMG_8812.JPG', kind: 'photo', folder: H + '/Bilder/Fotos/2026', date: '2026-07-19', visual: 'strand meer sonne sommer', place: 'Cádiz', th: 'beach' },
    { file: 'IMG_8830.JPG', kind: 'photo', folder: H + '/Bilder/Fotos/2026', date: '2026-08-02', visual: 'grillen garten familie sommer abend', place: 'Freiburg', th: 'garden' },
    { file: 'WhatsApp Image 2026-06-11.jpeg', kind: 'photo', folder: H + '/Downloads/Fotos', date: '2026-06-11', visual: 'hund strand meer sand', place: 'Cádiz', th: 'beachdog' },
    { file: 'IMG_1102.HEIC', kind: 'photo', folder: H + '/Downloads/Fotos', date: '2023-03-09', visual: 'geburtstag kuchen kerzen feier', place: 'Freiburg', th: 'cake' },
    { file: 'IMG_2290.JPG', kind: 'photo', folder: '/Volumes/Familie/Fotos', date: '2008-02-02', visual: 'kinder schlitten schnee hund winter', place: 'Feldberg', th: 'sled' },
    { file: 'Scan_0004.jpg', kind: 'photo', scan: true, folder: H + '/Dokumente/Scans', date: '2024-08-21', visual: 'dokument papier', ocr: 'constancia de estudios universidad de guadalajara alumno inscrito semestre 2024 studienbescheinigung mexiko', place: 'Guadalajara', th: 'scan', snippet: 'Constancia de estudios … Universidad de Guadalajara', lang: 'Spanisch' },
    { file: 'Studienbescheinigung_UdeG_2024.pdf', kind: 'pdf', folder: H + '/Dokumente/Uni/Mexiko', date: '2024-08-20', text: 'constancia de estudios universidad de guadalajara alumno inscrito semestre agosto 2024 studienbescheinigung', page: 1, lang: 'Spanisch', place: 'Guadalajara', snippet: 'Constancia de estudios: se hace constar que el alumno está inscrito …' },
    { file: 'Rechnung_Zahnarzt_März2024.pdf', kind: 'pdf', folder: H + '/Dokumente/Steuer/2024', date: '2024-03-28', text: 'rechnung zahnarzt praxis behandlung füllung betrag', page: 1, lang: 'Deutsch', snippet: 'Rechnung Nr. 2024-0331 · Zahnärztliche Behandlung · Betrag 184,20 €' },
    { file: 'Steuerbescheid_2023.pdf', kind: 'pdf', folder: H + '/Dokumente/Steuer/2023', date: '2024-06-12', text: 'steuerbescheid einkommensteuer finanzamt 2023 erstattung', page: 1, lang: 'Deutsch', snippet: 'Bescheid für 2023 über Einkommensteuer … Erstattung' },
    { file: 'Lohnsteuerbescheinigung_2024.pdf', kind: 'pdf', folder: H + '/Dokumente/Steuer/2024', date: '2025-02-10', text: 'lohnsteuerbescheinigung arbeitgeber 2024 bruttoarbeitslohn', page: 1, lang: 'Deutsch', snippet: 'Ausdruck der elektronischen Lohnsteuerbescheinigung für 2024' },
    { file: 'Spendenquittung_2024.pdf', kind: 'pdf', folder: H + '/Dokumente/Steuer/2024', date: '2024-12-30', text: 'spende zuwendungsbestätigung verein 2024', page: 1, lang: 'Deutsch', snippet: 'Bestätigung über Geldzuwendungen … 2024' },
    { file: 'Mietvertrag_Wohnung.pdf', kind: 'pdf', folder: H + '/Dokumente/Wohnung', date: '2022-09-01', text: 'mietvertrag wohnung vermieter miete kaution nebenkosten', page: 3, lang: 'Deutsch', snippet: '§ 4 Kaution: Der Mieter leistet eine Sicherheit in Höhe von …' },
    { file: 'Garantie_Waschmaschine.pdf', kind: 'pdf', folder: H + '/Dokumente/Wohnung', date: '2021-05-17', text: 'garantie waschmaschine kaufbeleg rechnung händler', page: 1, lang: 'Deutsch', snippet: 'Garantieschein · Kaufdatum 17.05.2021 · Seriennummer …' },
    { file: 'Apfelkuchen_Oma.docx', kind: 'document', folder: H + '/Dokumente/Rezepte', date: '2020-11-02', text: 'rezept apfelkuchen oma zimt butter mehl', page: 1, lang: 'Deutsch', snippet: 'Omas Apfelkuchen: 250 g Mehl, 125 g Butter, 3 Äpfel, Zimt …' },
    { file: 'Haushaltsbuch_2025.xlsx', kind: 'spreadsheet', folder: H + '/Dokumente', date: '2025-12-31', text: 'haushaltsbuch ausgaben einnahmen 2025 tabelle miete strom', lang: 'Deutsch', snippet: 'Blatt „Dezember“ · Strom, Miete, Lebensmittel' },
    { file: 'Retrieval_Vortrag.pptx', kind: 'slides', folder: H + '/Dokumente/Vorträge', date: '2026-11-05', text: 'präsentation folie suche retrieval ranking vortrag', page: 4, lang: 'Englisch', snippet: 'Folie 4 · Hybrid search: BM25 + dense + reranker' },
  ];

  const STOP = new Set('im in der die das vom von mit und ein eine einen am auf den dem des zu zum zur fur aus bei mein meine meinen wo wie was ich alle alles the a of'.split(' '));
  const KIND_WORDS = { photo: ['foto', 'fotos', 'bild', 'bilder', 'photo'], pdf: ['pdf'], spreadsheet: ['tabelle', 'excel'], slides: ['folie', 'folien', 'praesentation', 'prasentation'] };
  const KIND_LABEL = { photo: 'Foto', pdf: 'PDF', document: 'Dokument', spreadsheet: 'Tabelle', slides: 'Folien', other: 'Datei' };
  const SEASONS = { sommer: ['summer', 'Sommer', [6, 7, 8]], winter: ['winter', 'Winter', [12, 1, 2]], fruhling: ['spring', 'Frühling', [3, 4, 5]], herbst: ['autumn', 'Herbst', [9, 10, 11]] };
  const MONTHS = ['Jan', 'Feb', 'März', 'Apr', 'Mai', 'Juni', 'Juli', 'Aug', 'Sep', 'Okt', 'Nov', 'Dez'];
  const THIS_YEAR = 2026;

  const fold = s => s.toLowerCase().normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/ß/g, 'ss');
  const words = s => fold(s).split(/[^a-z0-9]+/).filter(Boolean);
  const segs = p => p.split(/[\\/]/).filter(Boolean);
  const fmtDate = d => { const [y, m] = d.split('-'); return MONTHS[+m - 1] + ' ' + y; };
  const pathOf = it => it.folder + '/' + it.file;
  const inScope = (it, scope) => !scope.length || scope.some(p => it.folder === p || it.folder.startsWith(p + '/'));

  function parse(query) {
    const toks = words(query), priors = [], terms = [];
    for (let i = 0; i < toks.length; i++) {
      const t = toks[i];
      const kind = Object.keys(KIND_WORDS).find(k => KIND_WORDS[k].includes(t));
      if (kind) { priors.push({ key: 'kind:' + kind, label: 'Typ: ' + KIND_LABEL[kind], kind }); continue; }
      if (/^(19|20)\d\d$/.test(t)) { priors.push({ key: 'year:' + t, label: 'Jahr: ' + t, year: +t }); continue; }
      if (SEASONS[t]) {
        const [id, name, months] = SEASONS[t]; const last = i > 0 && /^letzt/.test(toks[i - 1]);
        priors.push(last ? { key: 'season:' + id + ':' + THIS_YEAR, label: 'Zeit: ' + name + ' ' + THIS_YEAR, months, year: THIS_YEAR }
                         : { key: 'season:' + id, label: 'Zeit: ' + name, months });
        continue;
      }
      if (/^letzt/.test(t) && SEASONS[toks[i + 1]]) continue;
      if (!STOP.has(t)) terms.push(t);
    }
    const seen = new Set();
    return { terms, priors: priors.filter(p => !seen.has(p.key) && seen.add(p.key)) };
  }

  const FIELDS = [['file', 3, 'filename', () => 'Dateiname'], ['visual', 2.2, 'image_content', () => 'Bildinhalt'], ['ocr', 1.8, 'ocr', () => 'Texterkennung'],
    ['text', 1.7, 'text', it => it.page ? (it.kind === 'slides' ? 'Folie ' : 'Text S. ') + it.page : 'Text'], ['place', 2, 'place', it => 'Ort ' + it.place],
    ['folder', 0.8, 'folder', () => 'Ordner']];

  function score(it, terms, priors, disabled, rerank) {
    let s = 0, hit = 0; const reasons = new Map();
    for (const t of terms) {
      let best = 0, bestReason = null;
      for (const [f, w, kind, label] of FIELDS) {
        if (!it[f]) continue;
        const ws = f === 'folder' ? words(segs(it.folder).pop()) : words(it[f]);
        const m = ws.includes(t) ? 1 : ws.some(x => t.length >= 2 && x.startsWith(t)) ? 0.7 : 0;
        if (m * w > best) { best = m * w; bestReason = { kind, label: label(it) }; }
      }
      if (best) { s += best; hit++; reasons.set(bestReason.label, bestReason); }
    }
    if (terms.length && !hit) return null;
    const [y, m] = it.date.split('-').map(Number);
    for (const p of priors) {
      if (disabled.includes(p.key)) continue;
      if (p.kind && it.kind === p.kind) { s += 1.5; reasons.set('Typ', { kind: 'modality', label: 'Typ ' + KIND_LABEL[p.kind] }); }
      const dateHit = p.months ? p.months.includes(m) && (!p.year || p.year === y) : p.year === y;
      if (!p.kind && dateHit) { s += 1.4; reasons.set('Datum', { kind: 'date', label: 'Datum ' + fmtDate(it.date) }); }
    }
    // stand-in for the cross-encoder: reward hits that cover the whole query
    if (rerank && terms.length > 1) s += (hit / terms.length) ** 2 * 2.5;
    return { s: s + y / 1e5, reasons: [...reasons.values()] };
  }

  const badge = it => it.kind === 'photo'
    ? [it.scan ? 'Foto eines Dokuments' : 'Foto', fmtDate(it.date), it.place].join(' · ')
    : [KIND_LABEL[it.kind], it.page ? (it.kind === 'slides' ? 'Folie ' : 'S. ') + it.page : null, it.lang, fmtDate(it.date)].filter(Boolean).join(' · ');

  const toHit = (it, r) => ({
    abs_path: pathOf(it), filename: it.file, score: r.s, badge: badge(it), snippet: it.snippet || null,
    modality: it.kind, date: it.date, reasons: r.reasons, thumbnail_path: it.th ? 'mock-thumb:' + it.th : null,
  });

  function search(req) {
    const t0 = performance.now();
    const { terms, priors } = parse(req.query);
    const hits = [];
    for (const it of ITEMS) {
      if (!inScope(it, req.scope)) continue;
      const r = score(it, terms, priors, req.disabled_priors, req.rerank);
      if (r) hits.push(toHit(it, r));
    }
    if (req.query.trim()) hits.sort((a, b) => b.score - a.score);
    else hits.sort((a, b) => b.date.localeCompare(a.date));
    const fake = (req.rerank ? 70 : 12) + Math.random() * 22; // what the real stages cost, not this toy
    return {
      type: 'search_results', request_id: req.request_id, stage: req.rerank ? 'refined' : 'fast',
      hits: hits.slice(0, req.limit), latency_ms: Math.round((performance.now() - t0 + fake) * 10) / 10,
      priors: priors.map(p => ({ key: p.key, label: p.label })),
    };
  }

  function listFolders(req) {
    const parts = fold(req.prefix).split('/').filter(Boolean);
    const match = parts.length
      ? FOLDERS.filter(f => {
          const tail = segs(f).map(fold).slice(-parts.length);
          return tail.length === parts.length && parts.every((p, i) => i === parts.length - 1 ? tail[i].startsWith(p) : tail[i] === p);
        })
      : FOLDERS.filter(f => segs(f).length <= 4);
    return { type: 'folders', folders: match.slice(0, req.limit).map(path => ({ path, file_count: ITEMS.filter(it => inScope(it, [path])).length })) };
  }

  function handle(req) {
    if (req.type === 'search') return search(req);
    if (req.type === 'list_folders') return listFolders(req);
    return { type: 'error', message: 'Mock kennt ' + req.type + ' nicht' };
  }

  // Drawn thumbnails so the mock needs no image files.
  const thumbCache = {};
  function thumbUrl(name) {
    if (thumbCache[name]) return thumbCache[name];
    const c = document.createElement('canvas'); c.width = 240; c.height = 180; const g = c.getContext('2d');
    const sky = (a, b) => { const gr = g.createLinearGradient(0, 0, 0, 120); gr.addColorStop(0, a); gr.addColorStop(1, b); g.fillStyle = gr; g.fillRect(0, 0, 240, 180); };
    const ground = (col, y) => { g.fillStyle = col; g.beginPath(); g.moveTo(0, y); g.quadraticCurveTo(120, y - 14, 240, y + 4); g.lineTo(240, 180); g.lineTo(0, 180); g.fill(); };
    const dog = (x, y, s, col = '#8a5a3b') => { g.fillStyle = col; g.beginPath(); g.ellipse(x, y, 26 * s, 14 * s, 0, 0, 7); g.fill(); g.beginPath(); g.ellipse(x + 26 * s, y - 12 * s, 11 * s, 10 * s, 0, 0, 7); g.fill();
      g.fillRect(x - 18 * s, y + 6 * s, 5 * s, 16 * s); g.fillRect(x + 12 * s, y + 6 * s, 5 * s, 16 * s); g.beginPath(); g.ellipse(x + 22 * s, y - 20 * s, 4 * s, 7 * s, -0.4, 0, 7); g.fill(); };
    const dot = (x, y, r, col) => { g.fillStyle = col; g.beginPath(); g.arc(x, y, r, 0, 7); g.fill(); };
    const flakes = () => { for (let i = 0; i < 40; i++) dot((i * 53) % 240, (i * 37) % 120, 1.6, 'rgba(255,255,255,.9)'); };
    switch (name) {
      case 'snowdog': sky('#b9cfe2', '#e7eef5'); ground('#f7f9fb', 110); dog(110, 128, 1); flakes(); break;
      case 'snowdog2': sky('#a9c3da', '#e1eaf3'); ground('#f3f6f9', 118); dog(70, 135, 0.8); dog(160, 125, 0.55, '#3b302a'); flakes(); break;
      case 'sled': sky('#c7d6e4', '#eef3f8'); ground('#fbfcfd', 100); g.fillStyle = '#b0372f'; g.fillRect(70, 132, 70, 8); dot(90, 118, 12, '#2d4f86'); dot(118, 120, 10, '#e0a530'); dog(185, 140, 0.5, '#5a4636'); flakes(); break;
      case 'xmas': sky('#1d2942', '#33476b'); ground('#dfe7f0', 128); g.fillStyle = '#245a3a'; g.beginPath(); g.moveTo(120, 30); g.lineTo(165, 135); g.lineTo(75, 135); g.fill(); for (let i = 0; i < 14; i++) dot(90 + (i * 29) % 65, 60 + (i * 17) % 70, 2.6, i % 2 ? '#f2c14e' : '#f07c5a'); flakes(); break;
      case 'lake': sky('#7fb5e0', '#cfe6f6'); g.fillStyle = '#5d7a8c'; g.beginPath(); g.moveTo(0, 110); g.lineTo(60, 45); g.lineTo(110, 100); g.lineTo(160, 35); g.lineTo(240, 108); g.fill();
        g.fillStyle = '#fff'; g.beginPath(); g.moveTo(160, 35); g.lineTo(176, 52); g.lineTo(145, 52); g.fill(); g.fillStyle = '#3f86b5'; g.fillRect(0, 108, 240, 72); break;
      case 'beach': sky('#8fcdf0', '#d6eefb'); dot(190, 35, 18, '#ffd66b'); g.fillStyle = '#2f8fc0'; g.fillRect(0, 95, 240, 30); ground('#ead9b0', 125); break;
      case 'beachdog': sky('#9fd3f0', '#ddf1fb'); g.fillStyle = '#3496c6'; g.fillRect(0, 90, 240, 34); ground('#e8d6a8', 122); dog(120, 140, 0.75, '#c9a36a'); break;
      case 'garden': sky('#bfe3f5', '#eaf6fc'); ground('#6aa152', 105); g.fillStyle = '#333'; g.fillRect(100, 110, 40, 6); g.fillRect(117, 116, 6, 30); dot(110, 104, 4, '#c4452f'); dot(128, 104, 4, '#e07a3a'); break;
      case 'cake': sky('#e9c9a8', '#f3dcc4'); g.fillStyle = '#c99a6e'; g.fillRect(0, 120, 240, 60); g.fillStyle = '#fbf3ea'; g.fillRect(70, 90, 100, 40); g.fillStyle = '#e8a0b4'; g.fillRect(70, 86, 100, 8);
        for (let i = 0; i < 5; i++) { g.fillStyle = '#e05a5a'; g.fillRect(84 + i * 18, 70, 4, 16); dot(86 + i * 18, 66, 3.5, '#ffcf5a'); } break;
      case 'scan': g.fillStyle = '#7b6f63'; g.fillRect(0, 0, 240, 180); g.save(); g.translate(120, 92); g.rotate(-0.06); g.fillStyle = '#fbfaf7'; g.fillRect(-70, -82, 140, 170);
        g.fillStyle = '#9aa0aa'; g.fillRect(-55, -66, 70, 7); for (let i = 0; i < 9; i++) { g.fillStyle = '#c9cdd4'; g.fillRect(-55, -46 + i * 13, i % 3 === 2 ? 70 : 110, 4); } g.restore(); break;
    }
    return (thumbCache[name] = c.toDataURL('image/png'));
  }

  // two pinned example files so the empty-field view has something to show
  root.IndexerMock = { handle, thumbUrl, examplePins: () => [ITEMS[10], ITEMS[15]].map(it => toHit(it, { s: 0, reasons: [] })) };
})(typeof window !== 'undefined' ? window : globalThis);
