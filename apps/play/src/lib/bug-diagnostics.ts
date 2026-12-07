/**
 * Lightweight 10-minute in-memory diagnostics ring buffer and automatic
 * viewport screenshot capture for player bug reports.
 */

export type BugAttachment = {
  id: string;
  name: string;
  mimeType: string;
  dataUrl: string;
  autoCaptured?: boolean;
};

export type ConsoleErrorEntry = {
  at: string;
  message: string;
};

export type FailedRequestEntry = {
  at: string;
  method: string;
  path: string;
  status: number | null;
};

export type RouteTrailEntry = {
  at: string;
  path: string;
};

export type BugDiagnosticsSnapshot = {
  route: string;
  viewport: string;
  userAgent: string;
  appVersion: string;
  consoleErrors: readonly ConsoleErrorEntry[];
  failedRequests: readonly FailedRequestEntry[];
  recentRoutes: readonly RouteTrailEntry[];
};

const WINDOW_MS = 10 * 60 * 1000;
const MAX_ERRORS = 40;
const MAX_REQUESTS = 40;
const MAX_ROUTES = 25;

let installed = false;
const consoleErrors: Array<{ ts: number; entry: ConsoleErrorEntry }> = [];
const failedRequests: Array<{ ts: number; entry: FailedRequestEntry }> = [];
const recentRoutes: Array<{ ts: number; entry: RouteTrailEntry }> = [];

function prune<T extends { ts: number }>(list: T[], max: number): void {
  const cutoff = Date.now() - WINDOW_MS;
  while (list.length > 0 && (list[0]!.ts < cutoff || list.length > max)) {
    list.shift();
  }
}

function pushConsoleError(message: string): void {
  const trimmed = message.trim().slice(0, 500);
  if (!trimmed) return;
  const now = Date.now();
  consoleErrors.push({
    ts: now,
    entry: { at: new Date(now).toISOString(), message: trimmed },
  });
  prune(consoleErrors, MAX_ERRORS);
}

function pushFailedRequest(method: string, url: string, status: number | null): void {
  let path = url;
  try {
    const parsed = new URL(url, window.location.origin);
    path = parsed.pathname + parsed.search;
  } catch {
    // Keep raw string when URL parsing fails.
  }
  const now = Date.now();
  failedRequests.push({
    ts: now,
    entry: {
      at: new Date(now).toISOString(),
      method: method.toUpperCase(),
      path: path.slice(0, 300),
      status,
    },
  });
  prune(failedRequests, MAX_REQUESTS);
}

/** Record a client route change into the 10-minute navigation trail. */
export function recordBugRoute(path: string): void {
  const last = recentRoutes[recentRoutes.length - 1];
  if (last?.entry.path === path) return;
  const now = Date.now();
  recentRoutes.push({
    ts: now,
    entry: { at: new Date(now).toISOString(), path: path.slice(0, 300) },
  });
  prune(recentRoutes, MAX_ROUTES);
}

/** Install lightweight global listeners once at app startup. */
export function installBugDiagnostics(): void {
  if (installed || typeof window === "undefined") return;
  installed = true;

  const originalError = console.error.bind(console);
  console.error = (...args: unknown[]) => {
    try {
      const text = args
        .map((arg) =>
          arg instanceof Error
            ? `${arg.name}: ${arg.message}`
            : typeof arg === "string"
              ? arg
              : JSON.stringify(arg),
        )
        .join(" ");
      pushConsoleError(text);
    } catch {
      // Never interfere with console.error.
    }
    originalError(...args);
  };

  window.addEventListener("error", (event) => {
    pushConsoleError(event.message || "Uncaught error");
  });

  window.addEventListener("unhandledrejection", (event) => {
    const reason = event.reason;
    const msg =
      reason instanceof Error
        ? `${reason.name}: ${reason.message}`
        : typeof reason === "string"
          ? reason
          : "Unhandled promise rejection";
    pushConsoleError(msg);
  });

  const originalFetch = window.fetch.bind(window);
  const wrappedFetch = async (input: RequestInfo | URL, init?: RequestInit) => {
    const method =
      init?.method ??
      (input instanceof Request ? input.method : "GET");
    const url =
      typeof input === "string"
        ? input
        : input instanceof URL
          ? input.href
          : input.url;
    try {
      const response = await originalFetch(input, init);
      if (response.status >= 400 && !url.includes("/v1/bug-reports")) {
        pushFailedRequest(method, url, response.status);
      }
      return response;
    } catch (err) {
      if (!url.includes("/v1/bug-reports")) {
        pushFailedRequest(method, url, null);
      }
      throw err;
    }
  };
  window.fetch = Object.assign(wrappedFetch, window.fetch);
}

/** Collect a fresh snapshot of the last 10 minutes of client diagnostics. */
export function collectBugDiagnostics(): BugDiagnosticsSnapshot {
  prune(consoleErrors, MAX_ERRORS);
  prune(failedRequests, MAX_REQUESTS);
  prune(recentRoutes, MAX_ROUTES);
  const route =
    typeof window !== "undefined"
      ? `${window.location.pathname}${window.location.search}`
      : "/";
  const viewport =
    typeof window !== "undefined"
      ? `${window.innerWidth}x${window.innerHeight}`
      : "unknown";
  return {
    route,
    viewport,
    userAgent: typeof navigator !== "undefined" ? navigator.userAgent : "unknown",
    appVersion: import.meta.env.MODE ?? "production",
    consoleErrors: consoleErrors.map((e) => e.entry),
    failedRequests: failedRequests.map((e) => e.entry),
    recentRoutes: recentRoutes.map((e) => e.entry),
  };
}

/**
 * Capture a best-effort screenshot of the current viewport right before opening
 * the Report Bug modal. Uses canvas serialization of visible canvases + DOM
 * snapshot via SVG foreignObject; returns null quietly if the browser blocks
 * cross-origin rasterization.
 */
export async function captureViewportScreenshot(): Promise<BugAttachment | null> {
  if (typeof window === "undefined" || typeof document === "undefined") {
    return null;
  }
  try {
    const w = Math.min(window.innerWidth, 1440);
    const h = Math.min(window.innerHeight, 900);
    if (w < 32 || h < 32) return null;

    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d");
    if (!ctx) return null;

    ctx.fillStyle = "#0b0d12";
    ctx.fillRect(0, 0, w, h);

    // Clone the current body into an inline SVG foreignObject for a fast,
    // zero-dependency viewport capture.
    const clone = document.body.cloneNode(true) as HTMLElement;
    clone.querySelectorAll("script, iframe, video").forEach((el) => el.remove());
    // Replace live canvases in the clone with data URLs where readable.
    const origCanvases = Array.from(document.body.querySelectorAll("canvas"));
    const cloneCanvases = Array.from(clone.querySelectorAll("canvas"));
    origCanvases.forEach((orig, idx) => {
      const target = cloneCanvases[idx];
      if (!target) return;
      try {
        const img = document.createElement("img");
        img.src = orig.toDataURL("image/png");
        img.style.width = `${orig.clientWidth}px`;
        img.style.height = `${orig.clientHeight}px`;
        target.replaceWith(img);
      } catch {
        target.remove();
      }
    });

    // Inline readable images and strip external URLs so SVG foreignObject
    // rasterization never fails or taints the canvas.
    const origImages = Array.from(document.body.querySelectorAll("img"));
    const cloneImages = Array.from(clone.querySelectorAll("img"));
    const blankPixel =
      "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
    origImages.forEach((orig, idx) => {
      const target = cloneImages[idx];
      if (!target) return;
      const src = target.getAttribute("src") ?? "";
      if (src.startsWith("data:")) return;
      try {
        if (orig.complete && orig.naturalWidth > 0) {
          const tmp = document.createElement("canvas");
          const cw = Math.min(orig.naturalWidth, 400);
          const ch = Math.max(1, Math.round((orig.naturalHeight / orig.naturalWidth) * cw));
          tmp.width = cw;
          tmp.height = ch;
          const tctx = tmp.getContext("2d");
          if (tctx) {
            tctx.drawImage(orig, 0, 0, cw, ch);
            target.setAttribute("src", tmp.toDataURL("image/jpeg", 0.72));
            return;
          }
        }
      } catch {
        // Cross-origin image tainted tmp canvas; fall through to blank placeholder.
      }
      target.setAttribute("src", blankPixel);
    });

    const styleChunks: string[] = [];
    for (const sheet of Array.from(document.styleSheets)) {
      try {
        for (const rule of Array.from(sheet.cssRules)) {
          styleChunks.push(rule.cssText);
        }
      } catch {
        // Cross-origin stylesheet; skip.
      }
    }
    const styles = styleChunks.join("\n").replace(/\]\]>/g, "]]&gt;");
    const serialized = new XMLSerializer().serializeToString(clone);
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}"><foreignObject width="100%" height="100%"><div xmlns="http://www.w3.org/1999/xhtml" style="width:${w}px;height:${h}px;overflow:hidden;background:#0b0d12;"><style><![CDATA[${styles}]]></style>${serialized}</div></foreignObject></svg>`;
    const svgDataUrl = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;

    const img = await new Promise<HTMLImageElement | null>((resolve) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = () => resolve(null);
      el.src = svgDataUrl;
    });
    if (!img) return null;
    ctx.drawImage(img, 0, 0, w, h);
    const dataUrl = canvas.toDataURL("image/jpeg", 0.78);
    return {
      id: `auto-${Date.now()}`,
      name: "current-screen.jpg",
      mimeType: "image/jpeg",
      dataUrl,
      autoCaptured: true,
    };
  } catch {
    return null;
  }
}
