// AtomCode WebUI Service Worker
// Handles offline caching, push notifications, and PWA installability

const CACHE_NAME = "atomcode-webui-v1";
const STATIC_ASSETS = [
  "/",
  "/index.html",
  "/favicon.png",
  "/manifest.json",
  "/pwa-icon-192.png",
  "/pwa-icon-512.png"
];

// Install: cache static assets
self.addEventListener("install", (event) => {
  event.waitUntil(
    caches.open(CACHE_NAME).then((cache) => {
      return cache.addAll(STATIC_ASSETS);
    })
  );
  // Activate immediately without waiting for page reload
  self.skipWaiting();
});

// Activate: clean old caches
self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys().then((keys) => {
      return Promise.all(
        keys
          .filter((key) => key !== CACHE_NAME)
          .map((key) => caches.delete(key))
      );
    })
  );
  // Take control of all open pages immediately
  self.clients.claim();
});

// Fetch: network-first with cache fallback (API calls bypass cache)
self.addEventListener("fetch", (event) => {
  const url = new URL(event.request.url);

  // Skip non-GET requests
  if (event.request.method !== "GET") return;

  // Skip streaming API calls (SSE / chat)
  if (url.pathname.includes("/chat") || url.pathname.includes("/stream")) {
    return;
  }

  // Skip API calls
  if (url.pathname.startsWith("/api/")) {
    return;
  }

  // Network-first strategy
  event.respondWith(
    fetch(event.request)
      .then((response) => {
        // Only cache successful responses (status 2xx)
        if (response.ok || response.type === "opaque") {
          const clone = response.clone();
          caches.open(CACHE_NAME).then((cache) => {
            cache.put(event.request, clone);
          }).catch(() => {
            // Silently ignore cache write failures
          });
        }
        return response;
      })
      .catch(() => {
        // Offline: serve from cache
        return caches.match(event.request).then((cached) => {
          return (
            cached ||
            new Response("Offline", {
              status: 503,
              statusText: "Service Unavailable",
            })
          );
        });
      })
  );
});

// Handle push notifications (for future use)
self.addEventListener("push", (event) => {
  let data = { title: "AtomCode", body: "Task completed" };
  try {
    if (event.data) {
      const parsed = event.data.json();
      data.title = parsed.title || data.title;
      data.body = parsed.body || data.body;
    }
  } catch {
    data.body = event.data.text() || data.body;
  }
  const options = {
    body: data.body,
    icon: "/favicon.png",
    badge: "/favicon.png",
    tag: "atomcode-notification",
  };
  event.waitUntil(self.registration.showNotification(data.title, options));
});

// Handle notification click
self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  event.waitUntil(
    clients.matchAll({ type: "window" }).then((windowClients) => {
      if (windowClients.length > 0) {
        windowClients[0].focus();
      } else {
        clients.openWindow("/");
      }
    })
  );
});
