// miniquad plugin: browser WebSocket transport, clipboard and page URL helpers for the client.
// Loaded after mq_js_bundle.js; functions are exposed to Rust as `extern "C"` imports (env.dg_*).
(function () {
  "use strict";
  var sockets = {};
  var nextId = 1;

  function view(ptr, len) {
    return new Uint8Array(wasm_memory.buffer, ptr, len);
  }

  function dg_ws_open(ptr, len) {
    var url = UTF8ToString(ptr, len);
    var id = nextId++;
    var s = { ws: null, state: 0, queue: [] };
    sockets[id] = s;
    try {
      s.ws = new WebSocket(url);
    } catch (e) {
      console.error("WebSocket open failed", e);
      s.state = 3;
      return id;
    }
    s.ws.binaryType = "arraybuffer";
    s.ws.onopen = function () { s.state = 1; };
    s.ws.onclose = function () { s.state = 3; };
    s.ws.onerror = function () { s.state = 3; };
    s.ws.onmessage = function (e) {
      if (typeof e.data !== "string") s.queue.push(new Uint8Array(e.data));
    };
    return id;
  }

  // 0 connecting, 1 open, 3 closed
  function dg_ws_state(id) {
    var s = sockets[id];
    return s ? s.state : 3;
  }

  function dg_ws_send(id, ptr, len) {
    var s = sockets[id];
    if (!s || s.state !== 1) return 0;
    s.ws.send(view(ptr, len).slice());
    return 1;
  }

  // length of the next queued message, -1 if none
  function dg_ws_peek(id) {
    var s = sockets[id];
    return s && s.queue.length ? s.queue[0].length : -1;
  }

  function dg_ws_recv(id, ptr, cap) {
    var s = sockets[id];
    if (!s || !s.queue.length) return -1;
    var m = s.queue[0];
    if (m.length > cap) return -2;
    s.queue.shift();
    view(ptr, m.length).set(m);
    return m.length;
  }

  function dg_ws_close(id) {
    var s = sockets[id];
    if (!s) return;
    try { if (s.ws) s.ws.close(); } catch (e) { /* ignore */ }
    delete sockets[id];
  }

  function dg_clipboard_write(ptr, len) {
    var text = UTF8ToString(ptr, len);
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).catch(function (e) { console.warn("clipboard", e); });
    }
  }

  // kind 0: page origin, 1: ?room= parameter, 2: ?solo= parameter (dev quick-start). Returns length or -1.
  function dg_location(kind, ptr, cap) {
    var q = new URLSearchParams(window.location.search);
    var v = kind === 0 ? window.location.origin : (q.get(kind === 1 ? "room" : "solo") || "");
    var enc = new TextEncoder().encode(v);
    if (enc.length > cap) return -1;
    view(ptr, enc.length).set(enc);
    return enc.length;
  }

  function dg_set_room(ptr, len) {
    var code = UTF8ToString(ptr, len);
    var u = new URL(window.location.href);
    if (code) u.searchParams.set("room", code); else u.searchParams.delete("room");
    window.history.replaceState(null, "", u.toString());
  }

  miniquad_add_plugin({
    register_plugin: function (importObject) {
      importObject.env.dg_ws_open = dg_ws_open;
      importObject.env.dg_ws_state = dg_ws_state;
      importObject.env.dg_ws_send = dg_ws_send;
      importObject.env.dg_ws_peek = dg_ws_peek;
      importObject.env.dg_ws_recv = dg_ws_recv;
      importObject.env.dg_ws_close = dg_ws_close;
      importObject.env.dg_clipboard_write = dg_clipboard_write;
      importObject.env.dg_location = dg_location;
      importObject.env.dg_set_room = dg_set_room;
    },
    version: 1,
    name: "deadgrid_net",
  });
})();
