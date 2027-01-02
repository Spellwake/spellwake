import { useEffect, useMemo, useState } from "react";
import { atomWithStorage } from "jotai/utils";
import type { SyncStorage } from "jotai/vanilla/utils/atomWithStorage";
import {
  renderCardFrameToPreviewBlob,
  type CardFaceFrameInput,
} from "@spellwake/card-renderer";
import {
  BAKED_CARD_WIDTH,
  computePrintingVisualSignature,
  fetchServerBakedCustomCardFace,
  getOrBakeCustomCardFaceUrl,
  makeBakedCardKey,
  peekBakedCustomCardUrl,
  readBakedCustomCardUrl,
} from "../../custom-cards/baked-card-cache";
import {
  BUILTIN_SET_ICONS,
  DEFAULT_CUSTOM_SET,
  PICKER_BUILTIN_SET_ICONS,
  buildCustomCardFrameInput,
  type CustomCardPrinting,
  type CustomSet,
} from "../../custom-cards/card-printing";
import type { StudioDraftFace, VaultCard } from "../../custom-cards/studio-draft";
import { vaultCardToDraftFaces } from "./custom-cards-types";

export {
  BAKED_CARD_WIDTH,
  bakeAndSaveCustomCardFaces,
  computePrintingVisualSignature,
  deleteBakedCardsForCard,
  getOrBakeCustomCardFaceUrl,
  makeBakedCardKey,
  readBakedCustomCardUrl,
} from "../../custom-cards/baked-card-cache";

export {
  BUILTIN_SET_ICONS,
  CUSTOM_BORDER_COLORS,
  CUSTOM_FOIL_FINISHES,
  CUSTOM_FRAME_EFFECTS,
  CUSTOM_FRAME_STYLES,
  CUSTOM_SHOWCASE_FAMILIES,
  CUSTOM_SECURITY_STAMPS,
  DEFAULT_CUSTOM_SET,
  DEFAULT_PICKER_BUILTIN_ICON_ID,
  PICKER_BUILTIN_SET_ICONS,
  buildCustomCardFrameInput,
  clonePrintingsForDuplication,
  countCardsInCustomSet,
  createDefaultPrinting,
  createDefaultPrintingFromRevision,
  hasActiveSetRulesPlugin,
  hydrateImportedPrintingAndSet,
  isFlippableTwoFaceLayout,
  isSingleSidedTwoFaceLayout,
  readStoredPrintingAndSet,
  resolveBuiltinSetIconId,
  resolvePrintingFaceAccent,
  type BuiltinSetIconId,
  type BuiltinSetIconOption,
  type CustomCardPrinting,
  type CustomSet,
  type ImportedPrintingSeed,
} from "../../custom-cards/card-printing";

const BUILTIN_SET_ICON_URL_CACHE = new Map<string, string>();

export function customSetIconDataUrl(set: CustomSet): string {
  if (set.iconKind === "upload" && set.uploadedIconDataUrl) {
    return set.uploadedIconDataUrl;
  }
  const icon =
    BUILTIN_SET_ICONS.find((entry) => entry.id === set.builtinIconId) ??
    PICKER_BUILTIN_SET_ICONS[0]!;
  if (!icon.svgPath) {
    return `${import.meta.env.BASE_URL}logo.svg`;
  }
  const cached = BUILTIN_SET_ICON_URL_CACHE.get(icon.id);
  if (cached) return cached;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#e8dcc4"><path d="${icon.svgPath}" fill-rule="evenodd"/></svg>`;
  const url = `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
  BUILTIN_SET_ICON_URL_CACHE.set(icon.id, url);
  return url;
}

/**
 * Converts an uploaded PNG/WebP/SVG icon into a crisp 96x96 monochrome white-on-transparent
 * alpha mask so it renders cleanly in menus and tints automatically by card rarity on cards.
 */
export async function processCustomSetSymbolImage(file: File): Promise<string> {
  const objectUrl = URL.createObjectURL(file);
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = () => reject(new Error("Could not load set icon image."));
      el.src = objectUrl;
    });
    const size = 96;
    const canvas = document.createElement("canvas");
    canvas.width = size;
    canvas.height = size;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("Canvas unavailable.");

    const pad = 6;
    const avail = size - pad * 2;
    const scale = Math.min(avail / Math.max(1, img.naturalWidth), avail / Math.max(1, img.naturalHeight));
    const drawW = img.naturalWidth * scale;
    const drawH = img.naturalHeight * scale;
    ctx.clearRect(0, 0, size, size);
    ctx.drawImage(img, (size - drawW) / 2, (size - drawH) / 2, drawW, drawH);

    const imageData = ctx.getImageData(0, 0, size, size);
    const data = imageData.data;

    // Detect whether the uploaded image already has meaningful transparency.
    let transparentCount = 0;
    const totalPixels = size * size;
    for (let i = 3; i < data.length; i += 4) {
      if ((data[i] ?? 255) < 200) transparentCount += 1;
    }
    const hasAlpha = transparentCount > totalPixels * 0.04;

    if (hasAlpha) {
      // Preserve crisp anti-aliased alpha while normalizing silhouette to pure white.
      for (let i = 0; i < data.length; i += 4) {
        const a = data[i + 3] ?? 0;
        if (a < 18) {
          data[i] = 0;
          data[i + 1] = 0;
          data[i + 2] = 0;
          data[i + 3] = 0;
        } else {
          data[i] = 255;
          data[i + 1] = 255;
          data[i + 2] = 255;
          data[i + 3] = Math.min(255, Math.round(a * 1.15));
        }
      }
    } else {
      // Opaque image (e.g. black-on-white or white-on-black): sample corners as background.
      const corners = [
        0,
        (size - 1) * 4,
        (size - 1) * size * 4,
        ((size - 1) * size + (size - 1)) * 4,
      ];
      let bgLumSum = 0;
      for (const idx of corners) {
        const r = data[idx] ?? 255;
        const g = data[idx + 1] ?? 255;
        const b = data[idx + 2] ?? 255;
        bgLumSum += 0.299 * r + 0.587 * g + 0.114 * b;
      }
      const bgLum = bgLumSum / corners.length;
      const lightBg = bgLum >= 128;

      for (let i = 0; i < data.length; i += 4) {
        const r = data[i] ?? 0;
        const g = data[i + 1] ?? 0;
        const b = data[i + 2] ?? 0;
        const lum = 0.299 * r + 0.587 * g + 0.114 * b;
        // Soft-threshold around midpoint for crisp anti-aliased monochrome mask.
        const dist = lightBg ? bgLum - lum : lum - bgLum;
        const norm = Math.max(0, Math.min(1, (dist - 28) / 96));
        const alpha = Math.round(norm * 255);
        data[i] = 255;
        data[i + 1] = 255;
        data[i + 2] = 255;
        data[i + 3] = alpha;
      }
    }

    ctx.putImageData(imageData, 0, 0);
    return canvas.toDataURL("image/png");
  } finally {
    URL.revokeObjectURL(objectUrl);
  }
}

/**
 * Formats compiler/rules diagnostics cleanly for card authors, removing internal
 * product/engine jargon (never mentioning "Spellwake" or internal lowering terms).
 */
export function formatCustomCardDiagnostic(diag: {
  code: string;
  message: string;
  clauseText?: string | null | undefined;
}): { summary: string; clause: string | null } {
  const raw = diag.message.trim();
  const clause = diag.clauseText?.trim() || null;

  if (diag.code === "unsupported-subtype" || diag.code === "requires-other-subtype") {
    const match = /Subtype '([^']+)'/.exec(raw);
    return {
      summary: match
        ? `Unsupported subtype "${match[1]}" for this card type.`
        : "Unsupported subtype for this card type.",
      clause: null,
    };
  }
  if (diag.code === "requires-other-mana-cost") {
    return {
      summary: "Add a valid mana cost (for example, {2}{W}).",
      clause: null,
    };
  }
  if (diag.code === "requires-other-power-toughness") {
    return {
      summary: "Creatures need valid power and toughness values.",
      clause: null,
    };
  }
  if (diag.code === "outside-ordinary-creature-type") {
    return {
      summary: "Enter a valid card type line (for example, Creature — Wizard).",
      clause: null,
    };
  }
  if (diag.code.startsWith("ast-")) {
    const cleaned = raw
      .replace(/^Could not parse clause\s*\(([^)]+)\):\s*/i, "")
      .trim();
    return {
      summary: "Couldn't understand this rules line. Try standardize phrasing.",
      clause: clause ?? (cleaned || null),
    };
  }
  if (raw.includes("could not yet be lowered to a playable")) {
    return {
      summary: "This effect isn't supported for live play yet.",
      clause,
    };
  }
  if (raw.startsWith("Engine validation rejected")) {
    return {
      summary: "Card stats or rules don't match a valid playable card.",
      clause,
    };
  }

  const sanitized = raw
    .replace(/\bSpellwake'?s?\s+/gi, "")
    .replace(/\bSpellwake\b/gi, "")
    .replace(/\s{2,}/g, " ")
    .trim();
  return { summary: sanitized || "Card isn't playable yet.", clause };
}

/**
 * Formats an AI standardization failure reason cleanly for card authors,
 * removing internal compiler/plugin implementation details.
 */
export function formatStandardizeFailure(reason?: string | null): string {
  const fallback =
    "Could not translate this card's text into playable Magic rules.";
  if (!reason) return fallback;
  const cleaned = reason
    .replace(/\s*\(?(?:Set\s+plugin|custom\s+compiler|compiler|Layers?\s+1[–-]3)[^)]*\)?\.?/gi, "")
    .replace(/\bSpellwake'?s?\s+/gi, "")
    .replace(/\bSpellwake\b/gi, "")
    .replace(/[;:]\s*$/, "")
    .replace(/\s{2,}/g, " ")
    .trim();
  if (!cleaned) return fallback;
  return cleaned.endsWith(".") ? cleaned : `${cleaned}.`;
}

/**
 * Module-level singleton Jotai SyncStorage that debounces BOTH `JSON.stringify`
 * and `localStorage.setItem` by `delayMs` (flushing on `pagehide` and
 * `visibilitychange: hidden`), serves fresh pending writes synchronously on
 * `getItem`, and preserves cross-tab `storage` event sync without leaking
 * window listeners.
 */
function createDebouncedJsonStorage<T>(delayMs = 400): SyncStorage<T> {
  const pendingValues = new Map<string, T>();
  let timer: number | null = null;
  let listenersAttached = false;

  const getLocalStorage = (): Storage | null => {
    if (typeof window === "undefined") return null;
    try {
      return window.localStorage;
    } catch {
      return null;
    }
  };

  const flush = (): void => {
    if (timer !== null && typeof window !== "undefined") {
      window.clearTimeout(timer);
      timer = null;
    }
    if (pendingValues.size === 0) return;
    const base = getLocalStorage();
    if (!base) {
      pendingValues.clear();
      return;
    }
    for (const [k, v] of pendingValues) {
      try {
        base.setItem(k, JSON.stringify(v));
      } catch {
        // Ignore quota/storage errors on best-effort local cache.
      }
    }
    pendingValues.clear();
  };

  const ensureFlushListeners = (): void => {
    if (listenersAttached || typeof window === "undefined") return;
    listenersAttached = true;
    window.addEventListener("pagehide", flush);
    if (typeof document !== "undefined") {
      document.addEventListener("visibilitychange", () => {
        if (document.visibilityState === "hidden") flush();
      });
    }
  };

  return {
    getItem(key: string, initialValue: T): T {
      if (pendingValues.has(key)) return pendingValues.get(key) as T;
      const base = getLocalStorage();
      if (!base) return initialValue;
      const raw = base.getItem(key);
      if (raw === null) return initialValue;
      try {
        return JSON.parse(raw) as T;
      } catch {
        return initialValue;
      }
    },
    setItem(key: string, newValue: T): void {
      ensureFlushListeners();
      pendingValues.set(key, newValue);
      if (typeof window === "undefined") return;
      if (timer !== null) window.clearTimeout(timer);
      timer = window.setTimeout(flush, delayMs);
    },
    removeItem(key: string): void {
      pendingValues.delete(key);
      const base = getLocalStorage();
      try {
        base?.removeItem(key);
      } catch {
        // Ignore storage errors.
      }
    },
    subscribe(key: string, callback: (value: T) => void, initialValue: T) {
      if (typeof window === "undefined") return () => {};
      const handler = (event: StorageEvent) => {
        if (event.storageArea !== getLocalStorage() || event.key !== key) return;
        pendingValues.delete(key);
        if (event.newValue === null) {
          callback(initialValue);
          return;
        }
        try {
          callback(JSON.parse(event.newValue) as T);
        } catch {
          callback(initialValue);
        }
      };
      window.addEventListener("storage", handler);
      return () => window.removeEventListener("storage", handler);
    },
  };
}

const debouncedPrintingsStorage = createDebouncedJsonStorage<
  Record<string, CustomCardPrinting[]>
>(400);

export const customSetsAtom = atomWithStorage<CustomSet[]>(
  "spellwake:custom-card-sets:v1",
  [DEFAULT_CUSTOM_SET],
);

export const customCardPrintingsAtom = atomWithStorage<
  Record<string, CustomCardPrinting[]>
>("spellwake:custom-card-printings:v1", {}, debouncedPrintingsStorage);

const MAX_PREVIEW_URL_CACHE = 64;
const previewUrlCache = new Map<string, string>();
const activePreviewUrlRefs = new Map<string, number>();
const pendingRevokePreviewUrls = new Set<string>();
const artDataUrlCache = new Map<string, string>();
const artDataUrlInflight = new Map<string, Promise<string | null>>();

function touchPreviewUrlCache(key: string): string | null {
  const hit = previewUrlCache.get(key);
  if (!hit) return null;
  previewUrlCache.delete(key);
  previewUrlCache.set(key, hit);
  return hit;
}

function retainPreviewUrl(url: string): void {
  activePreviewUrlRefs.set(url, (activePreviewUrlRefs.get(url) ?? 0) + 1);
}

function releasePreviewUrl(url: string): void {
  const next = (activePreviewUrlRefs.get(url) ?? 0) - 1;
  if (next > 0) {
    activePreviewUrlRefs.set(url, next);
    return;
  }
  activePreviewUrlRefs.delete(url);
  if (pendingRevokePreviewUrls.has(url)) {
    pendingRevokePreviewUrls.delete(url);
    URL.revokeObjectURL(url);
  }
}

function schedulePreviewUrlRevoke(url: string): void {
  if ((activePreviewUrlRefs.get(url) ?? 0) > 0) {
    pendingRevokePreviewUrls.add(url);
  } else {
    URL.revokeObjectURL(url);
  }
}

function putPreviewUrlCache(key: string, nextUrl: string): void {
  const existing = previewUrlCache.get(key);
  if (existing && existing !== nextUrl) {
    previewUrlCache.delete(key);
    schedulePreviewUrlRevoke(existing);
  }
  previewUrlCache.set(key, nextUrl);
  if (previewUrlCache.size <= MAX_PREVIEW_URL_CACHE) return;
  for (const [candidateKey, candidateUrl] of previewUrlCache) {
    if (previewUrlCache.size <= MAX_PREVIEW_URL_CACHE) break;
    if (candidateKey === key) continue;
    if ((activePreviewUrlRefs.get(candidateUrl) ?? 0) > 0) continue;
    previewUrlCache.delete(candidateKey);
    URL.revokeObjectURL(candidateUrl);
  }
}

function hashLongValue(value: string): string {
  let h1 = 0x811c9dc5;
  let h2 = 0x9e3779b9;
  for (let i = 0; i < value.length; i += 1) {
    const ch = value.charCodeAt(i);
    h1 = Math.imul(h1 ^ ch, 0x01000193);
    h2 = Math.imul(h2 ^ (ch + i), 0x85ebca6b);
  }
  return `#${value.length}:${(h1 >>> 0).toString(36)}:${(h2 >>> 0).toString(36)}`;
}

function computeFramePreviewKey(
  input: CardFaceFrameInput,
  width: number,
): string {
  // Replace huge base64 strings (e.g. 200 KB artwork/set data URLs) with compact
  // deterministic hashes so typing never allocates/retains megabytes of Map keys.
  return `${width}:${JSON.stringify(input, (_k, v) =>
    typeof v === "string" && v.length > 160 ? hashLongValue(v) : v,
  )}`;
}

function blobToDataUrl(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(new Error("Could not read artwork blob"));
    reader.readAsDataURL(blob);
  });
}

function fetchCustomArtDataUrl(
  apiOrigin: string,
  artPath: string,
  bearer: string | null,
): Promise<string | null> {
  if (!artPath || !bearer) return Promise.resolve(null);
  if (artPath.startsWith("data:")) return Promise.resolve(artPath);
  const key = `${apiOrigin}${artPath}`;
  const cached = artDataUrlCache.get(key);
  if (cached) return Promise.resolve(cached);
  const pending = artDataUrlInflight.get(key);
  if (pending) return pending;

  const task = fetch(key, {
    method: "GET",
    headers: { Authorization: `Bearer ${bearer}` },
  })
    .then(async (resp) => {
      if (!resp.ok) return null;
      const blob = await resp.blob();
      const dataUrl = await blobToDataUrl(blob);
      artDataUrlCache.set(key, dataUrl);
      if (artDataUrlCache.size > 96) {
        const oldest = artDataUrlCache.keys().next().value;
        if (oldest) artDataUrlCache.delete(oldest);
      }
      return dataUrl;
    })
    .catch(() => null)
    .finally(() => {
      artDataUrlInflight.delete(key);
    });

  artDataUrlInflight.set(key, task);
  return task;
}

function useCustomArtDataUrlState(
  apiOrigin: string,
  artPath: string | null | undefined,
  bearer: string | null,
): { url: string | null; isSettled: boolean } {
  const key = artPath ? `${apiOrigin}${artPath}` : null;
  const [state, setState] = useState<{
    key: string | null;
    url: string | null;
    settled: boolean;
  }>(() => {
    if (!artPath) return { key: null, url: null, settled: true };
    if (artPath.startsWith("data:")) {
      return { key, url: artPath, settled: true };
    }
    const hit = key ? artDataUrlCache.get(key) : undefined;
    return { key, url: hit ?? null, settled: hit !== undefined || !bearer };
  });

  useEffect(() => {
    if (!artPath) {
      setState({ key: null, url: null, settled: true });
      return;
    }
    if (artPath.startsWith("data:")) {
      setState({ key, url: artPath, settled: true });
      return;
    }
    const cached = key ? artDataUrlCache.get(key) : undefined;
    if (cached) {
      setState({ key, url: cached, settled: true });
      return;
    }
    if (!bearer) {
      setState({ key, url: null, settled: true });
      return;
    }
    let alive = true;
    setState({ key, url: null, settled: false });
    void fetchCustomArtDataUrl(apiOrigin, artPath, bearer).then((resolved) => {
      if (alive) {
        setState({ key, url: resolved, settled: true });
      }
    });
    return () => {
      alive = false;
    };
  }, [apiOrigin, artPath, bearer, key]);

  if (!artPath) return { url: null, isSettled: true };
  if (artPath.startsWith("data:")) return { url: artPath, isSettled: true };
  const hit = key ? artDataUrlCache.get(key) : undefined;
  if (hit) return { url: hit, isSettled: true };
  if (state.key === key) {
    return { url: state.url, isSettled: state.settled };
  }
  return { url: null, isSettled: !bearer };
}

/** Returns the authenticated API path for a saved custom card revision's face art, if present. */
export function customCardArtPath(
  card: VaultCard | null | undefined,
  faceIndex: 0 | 1,
): string | null {
  if (!card) return null;
  const rev = card.currentRevision;
  const meta = rev.art.find((a) => a.faceIndex === faceIndex);
  if (!meta?.hasArt) return null;
  return `/v1/custom-cards/revisions/${encodeURIComponent(rev.revisionId)}/art/${faceIndex}`;
}

function useResolvedCustomCardFacesState(
  faces: readonly StudioDraftFace[],
  apiOrigin: string,
  bearer: string | null,
  enabled = true,
): { faces: readonly StudioDraftFace[]; isPending: boolean } {
  const frontRev =
    enabled && !faces[0]?.artUrl ? (faces[0]?.copyFromRevisionId ?? null) : null;
  const backRev =
    enabled && !faces[1]?.artUrl ? (faces[1]?.copyFromRevisionId ?? null) : null;
  const frontPath = frontRev
    ? `/v1/custom-cards/revisions/${encodeURIComponent(frontRev)}/art/0`
    : null;
  const backPath = backRev
    ? `/v1/custom-cards/revisions/${encodeURIComponent(backRev)}/art/1`
    : null;

  const frontArt = useCustomArtDataUrlState(apiOrigin, frontPath, bearer);
  const backArt = useCustomArtDataUrlState(apiOrigin, backPath, bearer);

  const resolvedFaces = useMemo(() => {
    const f0 = faces[0];
    const f1 = faces[1];
    const needs0 = Boolean(f0 && !f0.artUrl && frontArt.url);
    const needs1 = Boolean(f1 && !f1.artUrl && backArt.url);
    if (!needs0 && !needs1) return faces;
    return faces.map((face, idx) => {
      if (idx === 0 && !face.artUrl && frontArt.url) {
        return { ...face, artUrl: frontArt.url };
      }
      if (idx === 1 && !face.artUrl && backArt.url) {
        return { ...face, artUrl: backArt.url };
      }
      return face;
    });
  }, [faces, frontArt.url, backArt.url]);

  return {
    faces: resolvedFaces,
    isPending: Boolean(
      enabled && (!frontArt.isSettled || !backArt.isSettled),
    ),
  };
}

/**
 * Resolves authenticated server-stored face artwork as immutable `data:` URLs
 * for any face that has saved revision artwork (`copyFromRevisionId`) without a local data URL.
 */
export function useResolvedCustomCardFaces(
  faces: readonly StudioDraftFace[],
  apiOrigin: string,
  bearer: string | null,
  enabled = true,
): readonly StudioDraftFace[] {
  return useResolvedCustomCardFacesState(faces, apiOrigin, bearer, enabled).faces;
}

/**
 * Renders a `CardFaceFrameInput` into a cached object URL PNG so custom cards
 * display inside the exact same 3D interactive `CardPreviewStage` + WebGL foil
 * shader pipeline as official MTG cards.
 */
export function useCustomCardPreviewUrl(
  input: CardFaceFrameInput | null,
  debounceMs = 120,
  width = 560,
): string | null {
  const key = useMemo(
    () => (input ? computeFramePreviewKey(input, width) : null),
    [input, width],
  );
  const cachedNow = key ? touchPreviewUrlCache(key) : null;
  const [url, setUrl] = useState<string | null>(cachedNow);
  const displayedUrl = cachedNow ?? url;

  useEffect(() => {
    if (!displayedUrl) return;
    retainPreviewUrl(displayedUrl);
    return () => releasePreviewUrl(displayedUrl);
  }, [displayedUrl]);

  useEffect(() => {
    if (!input || !key) {
      setUrl(null);
      return;
    }
    const cached = touchPreviewUrlCache(key);
    if (cached) {
      setUrl(cached);
      return;
    }
    let alive = true;
    const render = () => {
      void renderCardFrameToPreviewBlob(input, { width })
        .then((blob) => {
          if (!alive) return;
          const nextUrl = URL.createObjectURL(blob);
          putPreviewUrlCache(key, nextUrl);
          setUrl(nextUrl);
        })
        .catch(() => {
          /* keep previous rendered frame on transient canvas error */
        });
    };
    if (debounceMs <= 0) {
      render();
      return () => {
        alive = false;
      };
    }
    const timer = window.setTimeout(render, debounceMs);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [key, input, debounceMs, width]);

  return displayedUrl;
}

/**
 * Loads a saved custom card face image directly from the persistent IndexedDB baked-image
 * cache (0ms memory hit / ~2ms IndexedDB hit — no raw-art download or Canvas work).
 * Only falls back to rendering via `@spellwake/card-renderer` when no baked image exists
 * yet for this `(revisionId, faceIndex, printingVisualSignature)`, persisting the output
 * immediately so subsequent views and matches stay instant until the card is edited again.
 */
export function useBakedCustomCardState(params: {
  card: VaultCard;
  printing: CustomCardPrinting;
  customSet: CustomSet | null;
  faceIndex: 0 | 1;
  apiOrigin: string;
  bearer: string | null;
  enabled?: boolean;
}): { url: string | null; isPending: boolean } {
  const { card, printing, customSet, faceIndex, apiOrigin, bearer, enabled = true } = params;
  const revisionId = card.currentRevision.revisionId;
  const visualSignature = useMemo(
    () => computePrintingVisualSignature(printing, customSet),
    [printing, customSet],
  );
  const bakedKey = makeBakedCardKey(revisionId, faceIndex, visualSignature);
  const memHit = enabled ? peekBakedCustomCardUrl(bakedKey) : null;

  const [state, setState] = useState<{
    key: string;
    url: string | null;
    missed: boolean;
    failed: boolean;
  }>(() => ({
    key: bakedKey,
    url: memHit,
    missed: false,
    failed: false,
  }));

  const hasMatchingServerBake = Boolean(
    card.currentRevision.bakedFaces?.some(
      (b) => b.faceIndex === faceIndex && b.visualSignature === visualSignature,
    ),
  );

  useEffect(() => {
    if (!enabled) return;
    const hitNow = peekBakedCustomCardUrl(bakedKey);
    if (hitNow) {
      setState({ key: bakedKey, url: hitNow, missed: false, failed: false });
      return;
    }
    let alive = true;
    void readBakedCustomCardUrl(bakedKey).then(async (stored) => {
      if (!alive) return;
      if (stored) {
        setState({ key: bakedKey, url: stored, missed: false, failed: false });
        return;
      }
      if (hasMatchingServerBake && apiOrigin && bearer) {
        const remote = await fetchServerBakedCustomCardFace({
          apiOrigin,
          bearer,
          cardId: card.id,
          revisionId,
          faceIndex,
          visualSignature,
        });
        if (!alive) return;
        if (remote) {
          setState({ key: bakedKey, url: remote, missed: false, failed: false });
          return;
        }
      }
      setState({ key: bakedKey, url: null, missed: true, failed: false });
    });
    return () => {
      alive = false;
    };
  }, [
    bakedKey,
    enabled,
    hasMatchingServerBake,
    apiOrigin,
    bearer,
    card.id,
    revisionId,
    faceIndex,
    visualSignature,
  ]);

  const needsBake = Boolean(
    enabled && !memHit && state.key === bakedKey && state.missed && !state.failed,
  );
  const rawFaces = useMemo(() => vaultCardToDraftFaces(card), [card]);
  const resolved = useResolvedCustomCardFacesState(
    rawFaces,
    apiOrigin,
    bearer,
    needsBake,
  );

  const waitingForSavedArt = Boolean(
    needsBake && bearer && apiOrigin && resolved.isPending,
  );

  useEffect(() => {
    if (!needsBake || waitingForSavedArt) return;
    let alive = true;
    const frameInput = buildCustomCardFrameInput({
      layout: card.currentRevision.layout,
      rarity: card.currentRevision.rarity,
      faces: resolved.faces,
      faceIndex,
      printing,
      setCode: customSet?.code ?? null,
      customSet,
    });
    void getOrBakeCustomCardFaceUrl({
      cardId: card.id,
      revisionId,
      faceIndex,
      visualSignature,
      input: frameInput,
      width: BAKED_CARD_WIDTH,
      apiOrigin,
      bearer,
    })
      .then((bakedUrl) => {
        if (!alive) return;
        if (bakedUrl) {
          setState({ key: bakedKey, url: bakedUrl, missed: false, failed: false });
        } else {
          setState({ key: bakedKey, url: null, missed: false, failed: true });
        }
      })
      .catch(() => {
        if (alive) {
          setState({ key: bakedKey, url: null, missed: false, failed: true });
        }
      });
    return () => {
      alive = false;
    };
  }, [
    needsBake,
    waitingForSavedArt,
    card,
    resolved.faces,
    faceIndex,
    printing,
    customSet,
    revisionId,
    visualSignature,
    bakedKey,
    apiOrigin,
    bearer,
  ]);

  if (memHit) return { url: memHit, isPending: false };
  if (!enabled) return { url: null, isPending: false };
  if (state.key !== bakedKey) return { url: null, isPending: true };
  if (state.url) return { url: state.url, isPending: false };
  return { url: null, isPending: !state.failed };
}
