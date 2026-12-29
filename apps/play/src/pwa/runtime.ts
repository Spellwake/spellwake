import { trackWebRelease } from "../play/match-admission";

export function standalone(): boolean {
  return (
    matchMedia("(display-mode: standalone)").matches ||
    ("standalone" in navigator && navigator.standalone === true)
  );
}

export function mobilePlatform(): "iphone" | "android" | null {
  const { userAgent, maxTouchPoints } = navigator;
  if (/Android/i.test(userAgent)) return "android";
  if (
    /iPhone|iPod|iPad/i.test(userAgent) ||
    (/Macintosh/i.test(userAgent) && maxTouchPoints > 1)
  )
    return "iphone";
  return null;
}

export const webHost =
  import.meta.env.MODE !== "tauri" && import.meta.env.BASE_URL === "/";

export function registerWebApp() {
  if (!webHost || !import.meta.env.PROD || !("serviceWorker" in navigator))
    return;
  // One per document. Check on launch, reconnect and return from a long suspension.
  // Only stage a new worker. Open games keep their controller until all clients leave.
  let registration: ServiceWorkerRegistration | undefined;
  let checking = false;
  let lastCheck = 0;
  let lastReconnect = 0;
  let reconnected = false;
  const check = async () => {
    if (checking || document.hidden || !navigator.onLine) return;
    const now = Date.now();
    const reconnect = reconnected && now - lastReconnect >= 30_000;
    reconnected = false;
    if (!reconnect && now - lastCheck < 15 * 60_000) return;
    if (registration?.installing || registration?.waiting) return;
    if (reconnect) lastReconnect = now;
    checking = true;
    lastCheck = now;
    try {
      if (registration) await registration.update();
      else {
        registration = await navigator.serviceWorker.register("/sw.js", {
          updateViaCache: "none",
        });
        const entry = document.querySelector<HTMLScriptElement>('script[type="module"][src]');
        const url = entry && new URL(entry.src);
        trackWebRelease(registration, url?.origin === location.origin ? url.pathname : undefined);
      }
    } catch {
      // Failed checks and disabled storage must never block sign-in or play.
    } finally {
      checking = false;
      // A network change can race a request that was still using the old connection.
      if (reconnected) void check();
    }
  };
  window.addEventListener("online", () => {
    reconnected = true;
    void check();
  });
  document.addEventListener("visibilitychange", check);
  window.addEventListener("pageshow", check);
  void check();
}
