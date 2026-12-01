const cacheName = "beacon-rust-__ASSET_VERSION__";
const appFiles = [
  "./", "./index.html", "./app.webmanifest", "./styles.css", "./app.js", "./engine.js", "./workspace.js",
  "./monitor.js", "./client.js", "./jobs.js", "./legacy.js", "./network.js", "./assistant.js", "./scenario-results.js", "./provider.js", "./releases.js", "./filings.js", "./bea.js", "./assets/jpm-filings-excerpt.json", "./table.js", "./records.js", "./calculation-tools.js", "./mcp-client.js", "./mcp-panel.js", "./sources.js",
  "./companion.js",
  "./bank-failures.js",
  "./liquidity.js", "./outlook.js", "./custom-sources.js", "./monthly.js",
  "./fed-borrowing.js", "./assets/fed-march-2023.json", "./assets/fed-2018-2026.json",
  "./weekly-funding.js", "./portfolio.js", "./assets/eba-portfolio-case.json",
  "./pkg/beacon_wasm.js", "./pkg/beacon_wasm_bg.wasm", "./assets/beacon-mark.png",
  "./assets/natural-earth-land-lines.json", "./assets/beacon-icon-192.png", "./assets/beacon-icon-512.png",
];
const base = self.registration.scope;
const localAssets = new Set(appFiles.map((file) => new URL(file, base).href));
const sterlingCopy = new URL("./public-feeds/sterling-funding.json", base).href;

self.addEventListener("install", (event) => {
  event.waitUntil(caches.open(cacheName).then((cache) =>
    cache.addAll(appFiles.map((file) => new Request(file, { cache: "reload" })))));
});

self.addEventListener("message", (event) => {
  if (event.data === "activate-beacon-update") event.waitUntil(self.skipWaiting());
});

self.addEventListener("activate", (event) => {
  event.waitUntil(caches.keys().then((names) => Promise.all(names
    .filter((name) => name.startsWith("beacon-rust-") && name !== cacheName)
    .map((name) => caches.delete(name)))).then(() => self.clients.claim()));
});

self.addEventListener("fetch", (event) => {
  if (event.request.method !== "GET") return;
  const url = new URL(event.request.url);
  url.hash = "";
  if (url.href === sterlingCopy) {
    event.respondWith(caches.open(cacheName).then(async (cache) => {
      try {
        const response = await fetch(event.request);
        if (response.ok) {
          await cache.put(sterlingCopy, response.clone()).catch(() => {});
          return response;
        }
        return (await cache.match(sterlingCopy)) ?? response;
      } catch (error) {
        const last = await cache.match(sterlingCopy);
        if (last) return last;
        throw error;
      }
    }));
    return;
  }
  if (!localAssets.has(url.href)) return;
  event.respondWith(caches.open(cacheName).then(async (cache) =>
    (await cache.match(url.href)) ?? fetch(event.request)));
});
