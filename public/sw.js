// MinPDF 100% Offline PWA Service Worker
const CACHE_NAME = 'minpdf-offline-v4';
const BUILT_PRECACHE_ASSETS = /*__MINPDF_PRECACHE_ASSETS__*/ [];
const PRECACHE_URLS = [
  '/',
  '/index.html',
  '/theme-init.js',
  '/manifest.webmanifest',
  '/minpdf-logo-512.png',
  '/favicon-32x32.png',
  '/fonts/sans-regular.ttf',
  '/fonts/sans-bold.ttf',
  '/fonts/sans-italic.ttf',
  '/fonts/serif-regular.ttf',
  '/fonts/serif-bold.ttf',
  '/fonts/mono-regular.ttf',
  '/fonts/script-signature.ttf',
  ...BUILT_PRECACHE_ASSETS,
];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches
      .open(CACHE_NAME)
      .then((cache) =>
        Promise.allSettled(
          PRECACHE_URLS.map((url) =>
            cache.add(url).catch(() => {
              // Skip optional assets that may not exist in dev preview
            })
          )
        )
      )
      .then(() => self.skipWaiting())
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) =>
        Promise.all(keys.filter((k) => k !== CACHE_NAME).map((k) => caches.delete(k)))
      )
      .then(() => self.clients.claim())
  );
});

self.addEventListener('fetch', (event) => {
  const { request } = event;
  if (request.method !== 'GET') return;

  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;

  if (request.mode === 'navigate') {
    event.respondWith(
      fetch(request)
        .then((res) => {
          if (res && res.ok) {
            const copy = res.clone();
            caches.open(CACHE_NAME).then((c) => c.put(request, copy));
          }
          return res;
        })
        .catch(() => caches.match('/index.html'))
    );
    return;
  }

  event.respondWith(
    caches.match(request).then((cached) => {
      if (cached) return cached;
      return fetch(request).then((res) => {
        if (res && res.ok && res.type === 'basic') {
          const copy = res.clone();
          caches.open(CACHE_NAME).then((c) => c.put(request, copy));
        }
        return res;
      });
    })
  );
});
