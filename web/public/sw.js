// Bump CACHE only to purge old entries; hashed /assets/ are immutable and other files revalidate on every fetch.
const CACHE = 'legos-static-v2';
const SHELL = ['/', '/manifest.webmanifest', '/icon-192.png', '/icon-512.png', '/apple-touch-icon.png'];

self.addEventListener('install', (event) => {
  event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(SHELL)).then(() => self.skipWaiting()));
});

self.addEventListener('activate', (event) => {
  event.waitUntil(caches.keys()
    .then((keys) => Promise.all(keys.filter((key) => key !== CACHE).map((key) => caches.delete(key))))
    .then(() => self.clients.claim()));
});

self.addEventListener('fetch', (event) => {
  const { request } = event;
  const url = new URL(request.url);
  if (request.method !== 'GET' || url.origin !== self.location.origin || url.pathname.startsWith('/api/')) return;
  if (request.mode === 'navigate') {
    event.respondWith(fetch(request).then((response) => {
      // Keep the offline copy on the version last served, or a stopped node brings back an old app.
      if (response.ok && url.pathname === '/') {
        const copy = response.clone();
        event.waitUntil(caches.open(CACHE).then((cache) => cache.put('/', copy)));
      }
      return response;
    }).catch(() => caches.match('/')));
    return;
  }
  const refresh = () => fetch(request).then((response) => {
    if (response.ok) {
      const copy = response.clone();
      void caches.open(CACHE).then((cache) => cache.put(request, copy));
    }
    return response;
  });
  if (url.pathname.startsWith('/assets/')) {
    event.respondWith(caches.match(request).then((hit) => hit || refresh()));
    return;
  }
  event.respondWith(caches.match(request).then((hit) => {
    const fresh = refresh();
    if (!hit) return fresh;
    event.waitUntil(fresh.catch(() => undefined));
    return hit;
  }));
});
