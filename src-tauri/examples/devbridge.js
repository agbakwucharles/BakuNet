// Stands in for the Tauri IPC layer when the UI runs in a browser against the dev bridge.
(() => {
  const callbacks = new Map();
  const listeners = new Map(); // listener id → { event, handler }
  let next = 1;
  const post = (path, body) => fetch(path, { method: "POST", headers: { "x-bakunet-bridge": "1" }, body: JSON.stringify(body ?? {}) });
  const id = (fn) => (callbacks.set(next, fn), next++);
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
    transformCallback: id,
    unregisterCallback: (n) => callbacks.delete(n),
    convertFileSrc: (p) => p,
    async invoke(cmd, args) {
      if (cmd === "plugin:event|listen") {
        const n = next++;
        listeners.set(n, { event: args.event, handler: args.handler });
        return n;
      }
      if (cmd === "plugin:event|unlisten") return void listeners.delete(args.eventId);
      const r = await post(`/invoke/${cmd}`, args);
      const body = await r.json();
      if (!r.ok) throw body;
      return body;
    },
  };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_event, n) => listeners.delete(n) };
  (async () => {
    let after = 0;
    for (;;) {
      try {
        const list = await (await post(`/events/${after}`)).json();
        for (const [seq, event, payload] of list) {
          after = seq;
          for (const [n, l] of listeners) if (l.event === event) callbacks.get(l.handler)?.({ event, id: n, payload });
        }
      } catch {
        await new Promise((r) => setTimeout(r, 1000));
      }
    }
  })();
})();
