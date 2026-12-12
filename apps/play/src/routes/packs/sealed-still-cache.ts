/**
 * Two-tier persistent cache for rendered 3D sealed product stills:
 *   1. Browser IndexedDB (`spellwake-sealed-stills-v1`, ~2ms local decode)
 *   2. Shared application API (`GET`/`PUT /v1/sealed/stills/{sha256}`, ~20ms
 *      parallel HTTP fetch with immutable browser cache headers so every player
 *      skips GLB downloads, texture painting, and shader compiles once any user
 *      has rendered that SKU).
 */

const DB_NAME = "spellwake-sealed-stills-v1";
const DB_VERSION = 1;
const STORE_NAME = "stills";
const MAX_STORED_STILLS = 240;
const PRUNE_EVERY_N_WRITES = 16;

interface StoredStillRecord {
  readonly key: string;
  readonly blob: Blob;
  readonly savedAt: number;
}

let dbPromise: Promise<IDBDatabase | null> | null = null;
let writesSincePrune = 0;
const serverMissKeys = new Set<string>();
const inflightUploads = new Set<string>();
const serverUnavailableUntil = new Map<string, number>();
const SERVER_UNAVAILABLE_COOLDOWN_MS = 60_000;

function openStillDb(): Promise<IDBDatabase | null> {
  if (typeof indexedDB === "undefined") return Promise.resolve(null);
  if (dbPromise) return dbPromise;
  dbPromise = new Promise<IDBDatabase | null>((resolve) => {
    let settled = false;
    const finish = (db: IDBDatabase | null) => {
      if (settled) return;
      settled = true;
      resolve(db);
    };
    try {
      const request = indexedDB.open(DB_NAME, DB_VERSION);
      request.onupgradeneeded = () => {
        const db = request.result;
        if (!db.objectStoreNames.contains(STORE_NAME)) {
          const store = db.createObjectStore(STORE_NAME, { keyPath: "key" });
          store.createIndex("savedAt", "savedAt", { unique: false });
        }
      };
      request.onsuccess = () => {
        const db = request.result;
        db.onversionchange = () => {
          db.close();
          dbPromise = null;
        };
        db.onclose = () => {
          dbPromise = null;
        };
        finish(db);
      };
      request.onerror = () => {
        dbPromise = null;
        finish(null);
      };
      request.onblocked = () => {
        dbPromise = null;
        finish(null);
      };
    } catch {
      dbPromise = null;
      finish(null);
    }
  });
  return dbPromise;
}

async function bitmapToWebpBlob(bitmap: ImageBitmap): Promise<Blob | null> {
  if (typeof OffscreenCanvas !== "undefined") {
    try {
      const offscreen = new OffscreenCanvas(bitmap.width, bitmap.height);
      const ctx = offscreen.getContext("2d");
      if (ctx) {
        ctx.drawImage(bitmap, 0, 0);
        try {
          return await offscreen.convertToBlob({
            type: "image/webp",
            quality: 0.9,
          });
        } catch {
          return await offscreen.convertToBlob({ type: "image/png" });
        }
      }
    } catch {
      // Fall through to HTMLCanvasElement fallback.
    }
  }
  if (typeof document === "undefined") return null;
  const canvas = document.createElement("canvas");
  canvas.width = bitmap.width;
  canvas.height = bitmap.height;
  const ctx = canvas.getContext("2d");
  if (!ctx) return null;
  ctx.drawImage(bitmap, 0, 0);
  return new Promise<Blob | null>((resolve) => {
    canvas.toBlob(
      (webp) => {
        if (webp) {
          resolve(webp);
          return;
        }
        canvas.toBlob((png) => resolve(png), "image/png");
      },
      "image/webp",
      0.9,
    );
  });
}

async function blobToBase64(blob: Blob): Promise<string | null> {
  try {
    const buffer = await blob.arrayBuffer();
    const bytes = new Uint8Array(buffer);
    let binary = "";
    const chunk = 0x8000;
    for (let i = 0; i < bytes.length; i += chunk) {
      binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
    }
    return btoa(binary);
  } catch {
    return null;
  }
}

async function pruneOldestStills(db: IDBDatabase): Promise<void> {
  return new Promise<void>((resolve) => {
    try {
      const tx = db.transaction(STORE_NAME, "readwrite");
      const store = tx.objectStore(STORE_NAME);
      const countReq = store.count();
      countReq.onsuccess = () => {
        const excess = countReq.result - MAX_STORED_STILLS;
        if (excess <= 0) return;
        const index = store.index("savedAt");
        let remaining = excess;
        const cursorReq = index.openCursor();
        cursorReq.onsuccess = () => {
          const cursor = cursorReq.result;
          if (!cursor || remaining <= 0) return;
          cursor.delete();
          remaining -= 1;
          cursor.continue();
        };
      };
      tx.oncomplete = () => resolve();
      tx.onerror = () => resolve();
      tx.onabort = () => resolve();
    } catch {
      resolve();
    }
  });
}

/** Build a deterministic cache signature from the exact React Query still key parts. */
export function makeSealedStillCacheKey(
  parts: readonly (string | number | null | undefined)[],
): string {
  return parts.map((part) => (part == null ? "" : String(part))).join("\u001f");
}

/** Compute a 64-char lowercase SHA-256 hex digest for the server still endpoint. */
export async function hashStillSignatureHex(
  signature: string,
): Promise<string | null> {
  if (
    typeof crypto === "undefined" ||
    !crypto.subtle ||
    typeof TextEncoder === "undefined"
  ) {
    return null;
  }
  try {
    const data = new TextEncoder().encode(signature);
    const digest = await crypto.subtle.digest("SHA-256", data);
    const bytes = new Uint8Array(digest);
    let hex = "";
    for (const byte of bytes) {
      hex += byte.toString(16).padStart(2, "0");
    }
    return hex;
  } catch {
    return null;
  }
}

async function putStillBlobInDb(key: string, blob: Blob): Promise<void> {
  const db = await openStillDb();
  if (!db) return;
  await new Promise<void>((resolve) => {
    try {
      const tx = db.transaction(STORE_NAME, "readwrite");
      const record: StoredStillRecord = { key, blob, savedAt: Date.now() };
      tx.objectStore(STORE_NAME).put(record);
      tx.oncomplete = () => resolve();
      tx.onerror = () => resolve();
      tx.onabort = () => resolve();
    } catch {
      resolve();
    }
  });
  writesSincePrune += 1;
  if (writesSincePrune >= PRUNE_EVERY_N_WRITES) {
    writesSincePrune = 0;
    await pruneOldestStills(db);
  }
}

/** Read and decode a persisted 3D still from IndexedDB, or null on cache miss. */
export async function readPersistedSealedStill(
  key: string,
  signal?: AbortSignal,
): Promise<ImageBitmap | null> {
  if (signal?.aborted) return null;
  const db = await openStillDb();
  if (!db || signal?.aborted) return null;
  const record = await new Promise<StoredStillRecord | null>((resolve) => {
    try {
      const tx = db.transaction(STORE_NAME, "readonly");
      const req = tx.objectStore(STORE_NAME).get(key);
      req.onsuccess = () =>
        resolve((req.result as StoredStillRecord | undefined) ?? null);
      req.onerror = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
  if (!record?.blob || signal?.aborted) return null;
  try {
    const bitmap = await createImageBitmap(record.blob);
    if (signal?.aborted) {
      bitmap.close();
      return null;
    }
    return bitmap;
  } catch {
    return null;
  }
}

/**
 * Fetch a pre-baked 2D WebP/PNG still from the shared application API cache.
 * On hit, mirrors the blob into IndexedDB for ~2ms future decodes.
 */
export async function fetchServerSealedStill(
  apiOrigin: string,
  persistedKey: string,
  stillKeyHex: string,
  signal?: AbortSignal,
): Promise<ImageBitmap | null> {
  if (!apiOrigin || !stillKeyHex || signal?.aborted) return null;
  if (serverMissKeys.has(stillKeyHex)) return null;
  const blockedUntil = serverUnavailableUntil.get(apiOrigin);
  if (blockedUntil !== undefined && Date.now() < blockedUntil) return null;
  try {
    const response = await fetch(
      `${apiOrigin}/v1/sealed/stills/${stillKeyHex}`,
      {
        method: "GET",
        ...(signal ? { signal } : {}),
      },
    );
    if (response.status === 404) {
      serverMissKeys.add(stillKeyHex);
      return null;
    }
    if (
      response.status === 502 ||
      response.status === 503 ||
      response.status === 504
    ) {
      serverUnavailableUntil.set(
        apiOrigin,
        Date.now() + SERVER_UNAVAILABLE_COOLDOWN_MS,
      );
      return null;
    }
    if (!response.ok) return null;
    const blob = await response.blob();
    if (!blob || blob.size === 0 || signal?.aborted) return null;
    const bitmap = await createImageBitmap(blob);
    if (signal?.aborted) {
      bitmap.close();
      return null;
    }
    void putStillBlobInDb(persistedKey, blob);
    return bitmap;
  } catch {
    return null;
  }
}

/**
 * Quick 32x32 alpha coverage probe to guarantee we never persist or upload an
 * all-transparent / blank still after a transient GLB or WebGL failure.
 */
function hasSubstantialStillPixels(bitmap: ImageBitmap): boolean {
  try {
    const sampleSize = 32;
    const canvas =
      typeof OffscreenCanvas !== "undefined"
        ? new OffscreenCanvas(sampleSize, sampleSize)
        : typeof document !== "undefined"
          ? Object.assign(document.createElement("canvas"), {
              width: sampleSize,
              height: sampleSize,
            })
          : null;
    if (!canvas) return true;
    const ctx = canvas.getContext("2d", {
      willReadFrequently: true,
    }) as CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D | null;
    if (!ctx) return true;
    ctx.clearRect(0, 0, sampleSize, sampleSize);
    ctx.drawImage(bitmap, 0, 0, sampleSize, sampleSize);
    const data = ctx.getImageData(0, 0, sampleSize, sampleSize).data;
    let opaqueCount = 0;
    for (let i = 3; i < data.length; i += 4) {
      if ((data[i] ?? 0) > 24) opaqueCount += 1;
    }
    return opaqueCount >= Math.floor(sampleSize * sampleSize * 0.04);
  } catch {
    return true;
  }
}

/**
 * Persist a rendered 3D still to IndexedDB and return its encoded WebP/PNG Blob
 * (never closes `bitmap`). Returns `null` if the bitmap appears blank so we
 * never poison either local IndexedDB or the shared server cache.
 */
export async function writePersistedSealedStill(
  key: string,
  bitmap: ImageBitmap,
): Promise<Blob | null> {
  // Yield a macrotask so the freshly rendered ImageBitmap paints to screen before
  // running the 32x32 alpha probe and WebP encode (avoids a same-frame GPU readback stall).
  await new Promise<void>((resolve) => {
    setTimeout(resolve, 0);
  });
  if (bitmap.width === 0 || bitmap.height === 0) return null;
  if (!hasSubstantialStillPixels(bitmap)) return null;
  const blob = await bitmapToWebpBlob(bitmap);
  if (!blob) return null;
  await putStillBlobInDb(key, blob);
  return blob;
}

/**
 * Upload a client-rendered sealed product still to the shared server cache so
 * subsequent players load it as an instant immutable WebP image.
 */
export async function uploadServerSealedStill(
  apiOrigin: string,
  bearer: string,
  stillKeyHex: string,
  blob: Blob,
): Promise<void> {
  if (!apiOrigin || !bearer || !stillKeyHex || blob.size === 0) return;
  if (blob.size > 256 * 1024) return;
  if (inflightUploads.has(stillKeyHex)) return;
  const blockedUntil = serverUnavailableUntil.get(apiOrigin);
  if (blockedUntil !== undefined && Date.now() < blockedUntil) return;
  const mimeType =
    blob.type === "image/png" ? "image/png" : "image/webp";
  const imageBase64 = await blobToBase64(blob);
  if (!imageBase64) return;

  inflightUploads.add(stillKeyHex);
  try {
    const response = await fetch(
      `${apiOrigin}/v1/sealed/stills/${stillKeyHex}`,
      {
        method: "PUT",
        headers: {
          "Content-Type": "application/json",
          Authorization: `Bearer ${bearer}`,
        },
        body: JSON.stringify({ mimeType, imageBase64 }),
      },
    );
    if (response.ok) {
      serverMissKeys.delete(stillKeyHex);
    } else if (
      response.status === 502 ||
      response.status === 503 ||
      response.status === 504
    ) {
      serverUnavailableUntil.set(
        apiOrigin,
        Date.now() + SERVER_UNAVAILABLE_COOLDOWN_MS,
      );
    }
  } catch {
    // Best-effort cache population; local IndexedDB still already succeeded.
  } finally {
    inflightUploads.delete(stillKeyHex);
  }
}
