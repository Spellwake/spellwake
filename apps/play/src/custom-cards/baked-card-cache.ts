/**
 * Persistent baked image store for Spellwake Custom Cards.
 *
 * When a custom card is edited and saved in Studio, `@spellwake/card-renderer`
 * renders the final card face image(s) once and persists the resulting Blob in
 * IndexedDB (with an in-memory `blob:` URL layer for synchronous 0ms reads).
 *
 * Gallery tiles, the Studio inspector, and live 3D matches read the saved baked
 * image directly instead of re-downloading raw artwork and re-compositing frames
 * on every view — automatically re-baking only when the card revision or visual
 * printing settings change.
 */

import {
  renderCardFrameToPreviewBlob,
  type CardFaceFrameInput,
} from "@spellwake/card-renderer";
import type {
  CustomCardLayout,
  CustomCardRarity,
} from "@spellwake/application-contracts";
import {
  buildCustomCardFrameInput,
  isFlippableTwoFaceLayout,
  type CustomCardPrinting,
  type CustomSet,
} from "./card-printing";
import type { StudioDraftFace } from "./studio-draft";

const DB_NAME = "spellwake-baked-custom-cards";
const DB_VERSION = 1;
const STORE_NAME = "faces";
const CACHE_SCHEMA_VERSION = "v1";

/** Crisp balanced width (744x1038) for Gallery, Inspector, and 3D Match card textures. */
export const BAKED_CARD_WIDTH = 744;

interface BakedCardRecord {
  key: string;
  cardId: string;
  revisionId: string;
  faceIndex: 0 | 1;
  blob: Blob;
  updatedAt: number;
}

const memoryUrls = new Map<string, { url: string; cardId: string; revisionId: string }>();
const inflightBakes = new Map<string, Promise<string | null>>();
const inflightServerReads = new Map<string, Promise<string | null>>();
const MAX_SERVER_BAKED_FACE_BYTES = 512 * 1024;

function blobToRawBase64(blob: Blob): Promise<string | null> {
  return new Promise((resolve) => {
    try {
      const reader = new FileReader();
      reader.onload = () => {
        const str = typeof reader.result === "string" ? reader.result : "";
        const comma = str.indexOf(",");
        resolve(comma >= 0 ? str.slice(comma + 1) : null);
      };
      reader.onerror = () => resolve(null);
      reader.readAsDataURL(blob);
    } catch {
      resolve(null);
    }
  });
}

/**
 * Best-effort upload of a freshly baked card face WebP/PNG to the server so
 * future loads across devices and reloads skip client-side canvas baking.
 */
export async function uploadBakedCustomCardFace(params: {
  apiOrigin?: string | undefined;
  bearer?: string | null | undefined;
  revisionId: string;
  faceIndex: 0 | 1;
  visualSignature: string;
  blob: Blob;
}): Promise<boolean> {
  const { apiOrigin, bearer, revisionId, faceIndex, visualSignature, blob } = params;
  if (!apiOrigin || !bearer) return false;
  if (blob.size < 1 || blob.size > MAX_SERVER_BAKED_FACE_BYTES) return false;
  const mimeType =
    blob.type === "image/png" || blob.type === "image/webp" ? blob.type : "image/webp";
  const imageBase64 = await blobToRawBase64(blob);
  if (!imageBase64) return false;
  try {
    const resp = await fetch(
      `${apiOrigin}/v1/custom-cards/revisions/${encodeURIComponent(revisionId)}/baked/${faceIndex}`,
      {
        method: "PUT",
        headers: {
          Authorization: `Bearer ${bearer}`,
          "Content-Type": "application/json",
        },
        body: JSON.stringify({ mimeType, imageBase64, visualSignature }),
      },
    );
    return resp.ok;
  } catch {
    return false;
  }
}

/**
 * Fetches a pre-baked card face image from the server and hydrates both memory
 * and IndexedDB caches for instant subsequent reads.
 */
export function fetchServerBakedCustomCardFace(params: {
  apiOrigin: string;
  bearer: string | null;
  cardId: string;
  revisionId: string;
  faceIndex: 0 | 1;
  visualSignature: string;
}): Promise<string | null> {
  const { apiOrigin, bearer, cardId, revisionId, faceIndex, visualSignature } = params;
  if (!apiOrigin || !bearer) return Promise.resolve(null);
  const key = makeBakedCardKey(revisionId, faceIndex, visualSignature);
  const inMem = memoryUrls.get(key);
  if (inMem) return Promise.resolve(inMem.url);

  const pending = inflightServerReads.get(key);
  if (pending) return pending;

  const task = (async (): Promise<string | null> => {
    const resp = await fetch(
      `${apiOrigin}/v1/custom-cards/revisions/${encodeURIComponent(revisionId)}/baked/${faceIndex}`,
      {
        method: "GET",
        headers: { Authorization: `Bearer ${bearer}` },
      },
    );
    if (!resp.ok) return null;
    const blob = await resp.blob();
    if (blob.size < 1) return null;
    return saveBakedCustomCardBlob({
      key,
      cardId,
      revisionId,
      faceIndex,
      blob,
    });
  })()
    .catch(() => null)
    .finally(() => {
      inflightServerReads.delete(key);
    });

  inflightServerReads.set(key, task);
  return task;
}

let dbPromise: Promise<IDBDatabase | null> | null = null;

function openBakedDb(): Promise<IDBDatabase | null> {
  if (typeof indexedDB === "undefined") {
    return Promise.resolve(null);
  }
  if (dbPromise) return dbPromise;
  dbPromise = new Promise<IDBDatabase | null>((resolve) => {
    try {
      const req = indexedDB.open(DB_NAME, DB_VERSION);
      req.onupgradeneeded = () => {
        const db = req.result;
        if (!db.objectStoreNames.contains(STORE_NAME)) {
          const store = db.createObjectStore(STORE_NAME, { keyPath: "key" });
          store.createIndex("by_cardId", "cardId", { unique: false });
          store.createIndex("by_revisionId", "revisionId", { unique: false });
        }
      };
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
  return dbPromise;
}

function hashString(input: string): string {
  // Fast deterministic FNV-1a 64-bit-ish pair (two 32-bit hashes) for cache key compactness.
  let h1 = 0x811c9dc5;
  let h2 = 0x9e3779b9;
  for (let i = 0; i < input.length; i += 1) {
    const ch = input.charCodeAt(i);
    h1 = Math.imul(h1 ^ ch, 0x01000193);
    h2 = Math.imul(h2 ^ (ch + i), 0x85ebca6b);
  }
  return `${(h1 >>> 0).toString(36)}${(h2 >>> 0).toString(36)}`;
}

/**
 * Deterministic fingerprint of every local visual printing & set-symbol property that can
 * alter the rendered card image independently of the server-stored `revisionId`.
 */
export function computePrintingVisualSignature(
  printing: CustomCardPrinting | null | undefined,
  customSet: CustomSet | null | undefined,
): string {
  const payload = JSON.stringify({
    frameAccent: printing?.frameAccent ?? "auto",
    frameAccents: printing?.frameAccents ?? null,
    frameStyle: printing?.frameStyle ?? "modern",
    frameGeometry: 7,
    borderColor: printing?.borderColor ?? "black",
    frameEffects: printing?.frameEffects ?? [],
    securityStamp: printing?.securityStamp ?? null,
    showcaseFamily: printing?.showcaseFamily ?? null,
    watermark: printing?.watermark ?? null,
    flavorTexts: printing?.flavorTexts ?? [null, null],
    artist: printing?.artist ?? "",
    collectorNumber: printing?.collectorNumber ?? "",
    collectorTotal: printing?.collectorTotal ?? "",
    collectorLanguage: printing?.collectorLanguage ?? "EN",
    collectorCopyright: printing?.collectorCopyright ?? "",
    artOverrides: printing?.artDataUrls
      ? printing.artDataUrls.map((u) => (u && !u.startsWith("blob:") ? hashString(u) : null))
      : [null, null],
    setCode: customSet?.code ?? null,
    setIconKind: customSet?.iconKind ?? null,
    setBuiltinIconId: customSet?.builtinIconId ?? null,
    setUploadHash: customSet?.uploadedIconDataUrl
      ? hashString(customSet.uploadedIconDataUrl)
      : null,
  });
  return hashString(payload);
}

export function makeBakedCardKey(
  revisionId: string,
  faceIndex: 0 | 1,
  visualSignature: string,
): string {
  return `${CACHE_SCHEMA_VERSION}:${revisionId}:${faceIndex}:${visualSignature}`;
}

function rememberMemoryUrl(
  key: string,
  cardId: string,
  revisionId: string,
  blob: Blob,
): string {
  const existing = memoryUrls.get(key);
  if (existing) {
    return existing.url;
  }
  const url = URL.createObjectURL(blob);
  memoryUrls.set(key, { url, cardId, revisionId });
  if (memoryUrls.size > 320) {
    const oldestKey = memoryUrls.keys().next().value;
    if (oldestKey) {
      const oldest = memoryUrls.get(oldestKey);
      if (oldest) URL.revokeObjectURL(oldest.url);
      memoryUrls.delete(oldestKey);
    }
  }
  return url;
}

/** Synchronous hit check for an already-loaded baked card face URL. */
export function peekBakedCustomCardUrl(key: string): string | null {
  return memoryUrls.get(key)?.url ?? null;
}

/**
 * Reads a persisted baked card face image from memory or IndexedDB without re-rendering.
 * Returns `null` on cache miss.
 */
export async function readBakedCustomCardUrl(key: string): Promise<string | null> {
  const inMem = memoryUrls.get(key);
  if (inMem) return inMem.url;

  const db = await openBakedDb();
  if (!db) return null;

  const record = await new Promise<BakedCardRecord | null>((resolve) => {
    try {
      const tx = db.transaction(STORE_NAME, "readonly");
      const req = tx.objectStore(STORE_NAME).get(key);
      req.onsuccess = () => resolve((req.result as BakedCardRecord | undefined) ?? null);
      req.onerror = () => resolve(null);
    } catch {
      resolve(null);
    }
  });

  if (!record?.blob) return null;
  return rememberMemoryUrl(record.key, record.cardId, record.revisionId, record.blob);
}

/** Persists a baked card face Blob to IndexedDB + memory cache and returns its `blob:` URL. */
export async function saveBakedCustomCardBlob(params: {
  key: string;
  cardId: string;
  revisionId: string;
  faceIndex: 0 | 1;
  blob: Blob;
}): Promise<string> {
  const url = rememberMemoryUrl(params.key, params.cardId, params.revisionId, params.blob);
  const db = await openBakedDb();
  if (!db) return url;

  const record: BakedCardRecord = {
    key: params.key,
    cardId: params.cardId,
    revisionId: params.revisionId,
    faceIndex: params.faceIndex,
    blob: params.blob,
    updatedAt: Date.now(),
  };

  await new Promise<void>((resolve) => {
    try {
      const tx = db.transaction(STORE_NAME, "readwrite");
      tx.objectStore(STORE_NAME).put(record);
      tx.oncomplete = () => resolve();
      tx.onerror = () => resolve();
    } catch {
      resolve();
    }
  });

  return url;
}

/**
 * Deletes all stored baked images for a custom card (or optionally keeps only `keepRevisionId`
 * so editing a card immediately evicts stale pre-edit images).
 */
export async function deleteBakedCardsForCard(
  cardId: string,
  keepRevisionId?: string,
): Promise<void> {
  for (const [key, entry] of memoryUrls.entries()) {
    if (entry.cardId === cardId && (!keepRevisionId || entry.revisionId !== keepRevisionId)) {
      URL.revokeObjectURL(entry.url);
      memoryUrls.delete(key);
    }
  }

  const db = await openBakedDb();
  if (!db) return;

  await new Promise<void>((resolve) => {
    try {
      const tx = db.transaction(STORE_NAME, "readwrite");
      const store = tx.objectStore(STORE_NAME);
      const index = store.index("by_cardId");
      const req = index.openCursor(IDBKeyRange.only(cardId));
      req.onsuccess = () => {
        const cursor = req.result;
        if (!cursor) return;
        const rec = cursor.value as BakedCardRecord;
        if (!keepRevisionId || rec.revisionId !== keepRevisionId) {
          cursor.delete();
        }
        cursor.continue();
      };
      tx.oncomplete = () => resolve();
      tx.onerror = () => resolve();
    } catch {
      resolve();
    }
  });
}

const MAX_CONCURRENT_BAKES = 1;
let activeBakeCount = 0;
const bakeWaiters: Array<() => void> = [];

function yieldBakeFrame(): Promise<void> {
  return new Promise((resolve) => {
    const isHidden =
      typeof document !== "undefined" && document.hidden === true;
    if (!isHidden && typeof requestAnimationFrame === "function") {
      requestAnimationFrame(() => resolve());
    } else {
      setTimeout(resolve, 0);
    }
  });
}

async function withBakeSlot<T>(task: () => Promise<T>): Promise<T> {
  let waited = false;
  if (activeBakeCount < MAX_CONCURRENT_BAKES) {
    activeBakeCount += 1;
  } else {
    waited = true;
    // Wait until a finishing bake hands its reserved slot directly to us.
    await new Promise<void>((resolve) => {
      bakeWaiters.push(resolve);
    });
  }
  try {
    if (waited) await yieldBakeFrame();
    return await task();
  } finally {
    const next = bakeWaiters.shift();
    if (next) {
      // Transfer our reserved slot directly so activeBakeCount never exceeds MAX_CONCURRENT_BAKES.
      next();
    } else {
      activeBakeCount -= 1;
    }
  }
}

/**
 * Returns a saved baked card face URL if present; otherwise renders once via
 * `@spellwake/card-renderer`, persists the result until edited again, and returns it.
 */
export function getOrBakeCustomCardFaceUrl(params: {
  cardId: string;
  revisionId: string;
  faceIndex: 0 | 1;
  visualSignature: string;
  input: CardFaceFrameInput;
  width?: number;
  apiOrigin?: string;
  bearer?: string | null;
  renderBlob?: (input: CardFaceFrameInput, options?: { width?: number }) => Promise<Blob>;
}): Promise<string | null> {
  const key = makeBakedCardKey(params.revisionId, params.faceIndex, params.visualSignature);
  const inMem = memoryUrls.get(key);
  if (inMem) return Promise.resolve(inMem.url);

  const pending = inflightBakes.get(key);
  if (pending) return pending;

  const task = (async (): Promise<string | null> => {
    const stored = await readBakedCustomCardUrl(key);
    if (stored) return stored;

    const renderer = params.renderBlob ?? renderCardFrameToPreviewBlob;
    const blob = await withBakeSlot(() =>
      renderer(params.input, {
        width: params.width ?? BAKED_CARD_WIDTH,
      }),
    );
    const url = await saveBakedCustomCardBlob({
      key,
      cardId: params.cardId,
      revisionId: params.revisionId,
      faceIndex: params.faceIndex,
      blob,
    });
    if (params.apiOrigin && params.bearer) {
      void uploadBakedCustomCardFace({
        apiOrigin: params.apiOrigin,
        bearer: params.bearer,
        revisionId: params.revisionId,
        faceIndex: params.faceIndex,
        visualSignature: params.visualSignature,
        blob,
      });
    }
    return url;
  })()
    .catch(() => null)
    .finally(() => {
      inflightBakes.delete(key);
    });

  inflightBakes.set(key, task);
  return task;
}

/**
 * Bakes and persists the rendered face image(s) for a saved custom card revision
 * immediately upon save, evicting any older revisions for the same card.
 */
export async function bakeAndSaveCustomCardFaces(params: {
  cardId: string;
  revisionId: string;
  layout: CustomCardLayout;
  rarity: CustomCardRarity;
  faces: readonly StudioDraftFace[];
  printing: CustomCardPrinting | null | undefined;
  customSet: CustomSet | null | undefined;
  width?: number;
  apiOrigin?: string;
  bearer?: string | null;
  renderBlob?: (input: CardFaceFrameInput, options?: { width?: number }) => Promise<Blob>;
}): Promise<{ frontUrl: string | null; backUrl: string | null }> {
  await deleteBakedCardsForCard(params.cardId, params.revisionId);

  const visualSignature = computePrintingVisualSignature(params.printing, params.customSet);
  const printing = params.printing ?? null;
  const customSet = params.customSet ?? null;
  const optionalRenderArgs = {
    ...(params.width !== undefined ? { width: params.width } : {}),
    ...(params.apiOrigin !== undefined ? { apiOrigin: params.apiOrigin } : {}),
    ...(params.bearer !== undefined ? { bearer: params.bearer } : {}),
    ...(params.renderBlob !== undefined ? { renderBlob: params.renderBlob } : {}),
  };
  const frontInput = buildCustomCardFrameInput({
    layout: params.layout,
    rarity: params.rarity,
    faces: params.faces,
    faceIndex: 0,
    printing,
    setCode: customSet?.code ?? null,
    customSet,
  });

  const frontTask = getOrBakeCustomCardFaceUrl({
    cardId: params.cardId,
    revisionId: params.revisionId,
    faceIndex: 0,
    visualSignature,
    input: frontInput,
    ...optionalRenderArgs,
  });

  const hasFlippableBack =
    params.faces.length > 1 && isFlippableTwoFaceLayout(params.layout);
  const backTask = hasFlippableBack
    ? getOrBakeCustomCardFaceUrl({
        cardId: params.cardId,
        revisionId: params.revisionId,
        faceIndex: 1,
        visualSignature,
        input: buildCustomCardFrameInput({
          layout: params.layout,
          rarity: params.rarity,
          faces: params.faces,
          faceIndex: 1,
          printing,
          setCode: customSet?.code ?? null,
          customSet,
        }),
        ...optionalRenderArgs,
      })
    : Promise.resolve(null);

  const [frontUrl, backUrl] = await Promise.all([frontTask, backTask]);
  return { frontUrl, backUrl };
}

/** Clears all baked custom card images from memory and IndexedDB. */
export async function clearBakedCardCache(): Promise<void> {
  for (const entry of memoryUrls.values()) {
    URL.revokeObjectURL(entry.url);
  }
  memoryUrls.clear();
  inflightBakes.clear();

  const db = await openBakedDb();
  if (!db) return;

  await new Promise<void>((resolve) => {
    try {
      const tx = db.transaction(STORE_NAME, "readwrite");
      tx.objectStore(STORE_NAME).clear();
      tx.oncomplete = () => resolve();
      tx.onerror = () => resolve();
    } catch {
      resolve();
    }
  });
}
