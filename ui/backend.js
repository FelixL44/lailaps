// The UI's only door to the outside. Requests and answers are IPC v2 messages (crates/lailaps-ipc).
// Inside Tauri the shell (crates/lailaps-app) forwards them to the local daemon; in a plain browser mock.js answers.
(function (root) {
  'use strict';
  const tauri = root.__TAURI__;

  const LIMIT = 14;
  const requests = {
    search: ({ query, requestId, scope, disabledPriors, limit = LIMIT }) =>
      ({ type: 'search', query, limit, request_id: requestId, scope, disabled_priors: disabledPriors }),
    listFolders: (prefix, limit = 20) => ({ type: 'list_folders', prefix, limit }),
  };

  async function call(req) {
    if (tauri) return tauri.core.invoke('ipc', { request: req });
    const resp = root.LailapsMock.handle(req);
    // answer after the latency the daemon would report, so the UI is built for out-of-order async answers
    await new Promise(r => setTimeout(r, resp.latency_ms || 5));
    return resp;
  }

  root.Backend = {
    isMock: !tauri,
    requests,
    limit: LIMIT,
    search: opts => call(requests.search(opts)),
    listFolders: (prefix, limit) => call(requests.listFolders(prefix, limit)),
    // The daemon sends thumbnails inline (its cache on disk is encrypted, FEL-226); anything else is dropped.
    thumbUrl: p => p.startsWith('mock-thumb:') ? root.LailapsMock.thumbUrl(p.slice(11)) : p.startsWith('data:image/') ? p : '',
    open: path => tauri ? tauri.core.invoke('open_path', { path }) : Promise.resolve(),
    reveal: path => tauri ? tauri.core.invoke('reveal_path', { path }) : Promise.resolve(),
    // A picture to draw, or null: macOS shows its own Quick Look window, elsewhere a photo or the first page of a PDF.
    preview: path => tauri ? tauri.core.invoke('preview_path', { path }) : Promise.resolve(null),
    // The shell starts the system's own file drag while the mouse button is still down.
    drag: path => tauri ? tauri.core.invoke('drag_path', { path }) : Promise.resolve(),
    // Pins and history; the shell keeps them encrypted next to the index.
    loadHome: () => tauri ? tauri.core.invoke('load_home') : Promise.resolve({ pins: root.LailapsMock.examplePins(), recent: [] }),
    saveHome: home => tauri ? tauri.core.invoke('save_home', { home }) : Promise.resolve(),
    // The buttons of the messages from the shell: download, folders, add_folders, reindex, restart.
    runFlow: flow => tauri ? tauri.core.invoke('run_flow', { flow }) : Promise.resolve(),
    hide: () => tauri.core.invoke('hide_window'),
    fit: height => tauri.core.invoke('fit_window', { height }),
  };
})(typeof window !== 'undefined' ? window : globalThis);
