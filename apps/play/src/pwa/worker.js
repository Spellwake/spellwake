/* global self, caches, fetch, Response, URL, current, offline, shell */
const prefix = "spellwake-shell-";
const essentials = ["/logo.svg", "/fonts/lora.woff2"];

self.addEventListener("message", (event) => {
  if (event.data?.type === "spellwake:check-entry") {
    event.ports[0]?.postMessage(shell.has(event.data.entry));
  }
});

self.addEventListener("install", (event) => {
  // Let open tables finish on their existing version. Never force a reload.
  event.waitUntil(caches.open(current).then((cache) => cache.addAll(essentials)));
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    (async () => {
      for (const name of await caches.keys()) {
        if (name.startsWith(prefix) && name !== current) await caches.delete(name);
      }
      await self.clients.claim();
    })(),
  );
});

self.addEventListener("fetch", (event) => {
  const { request } = event;
  if (request.method !== "GET" || request.headers.has("authorization") || request.headers.has("range"))
    return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;

  // Never persist URLs, HTML, callbacks, account data or commands. A failed
  // navigation stays at the requested location so retry can reopen that route.
  if (request.mode === "navigate") {
    if (/^\/(api|auth)(\/|$)/.test(url.pathname)) return;
    event.respondWith(
      fetch(request).catch(
        () =>
          new Promise((resolve) => setTimeout(resolve, 600))
            .then(() => fetch(request))
            .catch(
              () =>
                new Response(offline, {
                  headers: { "Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store" },
                }),
            ),
      ),
    );
    return;
  }
  if (url.search || (!essentials.includes(url.pathname) && !shell.has(url.pathname))) return;
  event.respondWith(
    (async () => {
      const hit = await caches.match(request, { cacheName: current }).catch(() => undefined);
      if (hit) return hit;
      const response = await fetch(request);
      const mime = response.headers.get("content-type") || "";
      if (
        response.status !== 200 ||
        response.redirected ||
        !/^(text|application)\/(javascript|css)\b/i.test(mime)
      )
        return response;
      if (/no-store|private/i.test(response.headers.get("cache-control") || "")) return response;
      const copy = response.clone();
      // Storage can be full or unavailable. It must never block play.
      event.waitUntil(
        caches
          .open(current)
          .then((cache) => cache.put(request, copy))
          .catch(() => {}),
      );
      return response;
    })(),
  );
});
