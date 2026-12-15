const MAX_SNAPSHOTS = 32;
const STORAGE_KEY = "sw:box-snapshots:v1";
const snapshots = new Map<string, string>();
let hydrated = false;

function hydrate(): void {
  if (hydrated) return;
  hydrated = true;
  if (typeof window === "undefined") return;
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) return;
    const parsed = JSON.parse(raw) as unknown;
    if (!Array.isArray(parsed)) return;
    for (const entry of parsed) {
      if (
        Array.isArray(entry) &&
        typeof entry[0] === "string" &&
        typeof entry[1] === "string" &&
        entry[1].startsWith("data:image/")
      ) {
        snapshots.set(entry[0], entry[1]);
      }
    }
  } catch {
    // Ignore storage read failures (private mode / corrupted entry).
  }
}

let persistTimer: number | null = null;
let pageHideBound = false;

function persistNow(): void {
  if (persistTimer !== null && typeof window !== "undefined") {
    window.clearTimeout(persistTimer);
    persistTimer = null;
  }
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify([...snapshots.entries()]),
    );
  } catch {
    // Quota exceeded: evict oldest half and retry once.
    const drop = Math.max(1, Math.floor(snapshots.size / 2));
    for (let i = 0; i < drop; i++) {
      const oldest = snapshots.keys().next().value;
      if (oldest !== undefined) snapshots.delete(oldest);
    }
    try {
      window.localStorage.setItem(
        STORAGE_KEY,
        JSON.stringify([...snapshots.entries()]),
      );
    } catch {
      // Give up silently; in-memory cache still works for this session.
    }
  }
}

function schedulePersist(): void {
  if (typeof window === "undefined") return;
  if (!pageHideBound) {
    pageHideBound = true;
    window.addEventListener("pagehide", () => {
      if (persistTimer !== null) persistNow();
    });
  }
  if (persistTimer !== null) window.clearTimeout(persistTimer);
  persistTimer = window.setTimeout(persistNow, 600);
}

/** Reads a cached resting-frame snapshot data URL synchronously for instant 0ms paint. */
export function getBoxSnapshot(key: string): string | null {
  hydrate();
  const hit = snapshots.get(key);
  if (!hit) return null;
  snapshots.delete(key);
  snapshots.set(key, hit);
  return hit;
}

/** Stores a resting-frame snapshot data URL in memory + debounced localStorage for instant reloads. */
export function setBoxSnapshot(key: string, dataUrl: string): void {
  if (!dataUrl || dataUrl.length < 64) return;
  hydrate();
  if (snapshots.has(key)) snapshots.delete(key);
  snapshots.set(key, dataUrl);
  while (snapshots.size > MAX_SNAPSHOTS) {
    const oldest = snapshots.keys().next().value;
    if (oldest !== undefined) snapshots.delete(oldest);
    else break;
  }
  schedulePersist();
}

/** Copy this draw synchronously, but let the browser encode its WebP off the input thread. */
export async function captureBoxSnapshot(
  host: HTMLElement | null,
  maxDim = 280,
): Promise<string | null> {
  if (!host) return null;
  const source = host.querySelector("canvas");
  if (!source || source.width === 0 || source.height === 0) return null;
  try {
    const scale = Math.min(1, maxDim / Math.max(source.width, source.height));
    const w = Math.max(1, Math.round(source.width * scale));
    const h = Math.max(1, Math.round(source.height * scale));
    const thumb = document.createElement("canvas");
    thumb.width = w;
    thumb.height = h;
    const ctx = thumb.getContext("2d");
    if (!ctx) return null;
    ctx.drawImage(source, 0, 0, w, h);
    // A readback immediately after the 3D draw forces the GPU queue to drain.
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));
    return await new Promise<string | null>((resolve) => {
      thumb.toBlob((blob) => {
        if (!blob) return resolve(null);
        const reader = new FileReader();
        reader.onloadend = () => resolve(typeof reader.result === "string" ? reader.result : null);
        reader.readAsDataURL(blob);
      }, "image/webp", 0.84);
    });
  } catch {
    return null;
  }
}
