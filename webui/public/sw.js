// AtomCode WebUI Service Worker — Production
// Strategy: Network-first with cache fallback for assets, bypass for API/stream
const CACHE_NAME = 'atomcode-webui-v1';
const STATIC_CACHE = 'atomcode-static-v1';
const PRECACHE = ['/', '/index.html', '/favicon.png', '/manifest.json'];

self.addEventListener('install', (e) => {
  e.waitUntil(
    caches.open(STATIC_CACHE).then((c) =>
      Promise.allSettled(PRECACHE.map((url) =>
self.addEventListener('install', (e) => {
  e.waitUntil(
    caches.open(STATIC_CACHE).then(async (cache) => {
      const results = await Promise.allSettled(
        PRECACHE.map(url => cache.add(url).catch(err => console.warn('Precache failed for', url, err)))
      );
      const failed = results.filter(r => r.status === 'rejected').length;
      if (failed) console.warn(`${failed}/${PRECACHE.length} precache entries failed`);
      return self.skipWaiting();
    })
  );
});
      ))
    ).then(() => self.skipWaiting())
  );
self.addEventListener('install', (e) => {
  e.waitUntil(
    caches.open(STATIC_CACHE).then(async (cache) => {
      const results = await Promise.allSettled(
        PRECACHE.map(url => cache.add(url).catch(err => console.warn('Precache failed for', url, err)))
      );
      const failed = results.filter(r => r.status === 'rejected').length;
      if (failed) console.warn(`${failed}/${PRECACHE.length} precache entries failed`);
      return self.skipWaiting();
    })
  );
});

self.addEventListener('activate', (e) => {
  e.waitUntil(
    caches.keys().then((ks) =>
      Promise.all(ks.filter((k) => k !== CACHE_NAME && k !== STATIC_CACHE).map((k) => caches.delete(k)))
    ).then(() => self.clients.claim())
  );
});

self.addEventListener('fetch', (e) => {
  if (e.request.method !== 'GET') return;
  const url = new URL(e.request.url);
  if (url.pathname.includes('/chat') || url.pathname.includes('/stream') || url.pathname.startsWith('/api/')) return;
  e.respondWith(networkFirst(e.request));
});

async function networkFirst(req) {
  try {
    const res = await fetch(req);
    const cache = await caches.open(CACHE_NAME);
    // 限制缓存条目数最多 50，防止无限占用存储
    const keys = await cache.keys();
    if (keys.length >= 50) {
      await cache.delete(keys[0]);
    }
    cache.put(req, res.clone());
    return res;
  } catch {
    const cached = await caches.match(req);
    return cached || new Response(JSON.stringify({ error: 'offline' }), { status: 503, headers: { 'Content-Type': 'application/json' } });
  }
}

self.addEventListener('push', (e) => {
  let data = { title: 'AtomCode', body: '任务已完成', icon: '/favicon.png' };
  try { data = e.data?.json() || data; } catch {}
  e.waitUntil(self.registration.showNotification(data.title, { body: data.body, icon: data.icon, badge: '/favicon.png', tag: 'ac-' + Date.now(), renotify: true }));
});

self.addEventListener('notificationclick', (e) => {
  e.notification.close();
  e.waitUntil(clients.matchAll({ type: 'window' }).then((cs) => cs.length ? cs[0].focus() : clients.openWindow('/')));
});
