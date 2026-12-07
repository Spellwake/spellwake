import { useEffect, useMemo, useState } from "react";
import { atomWithStorage } from "jotai/utils";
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
  CUSTOM_SECURITY_STAMPS,
  CUSTOM_WATERMARKS,
  DEFAULT_CUSTOM_SET,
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
  type CustomCardPrinting,
  type CustomSet,
  type ImportedPrintingSeed,
} from "../../custom-cards/card-printing";

export function customSetIconDataUrl(set: CustomSet): string {
  if (set.iconKind === "upload" && set.uploadedIconDataUrl) {
    return set.uploadedIconDataUrl;
  }
  const icon =
    BUILTIN_SET_ICONS.find((entry) => entry.id === set.builtinIconId) ??
    BUILTIN_SET_ICONS[0]!;
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#e8dcc4"><path d="${icon.svgPath}" fill-rule="evenodd"/></svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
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

  if (diag.code === "unsupported-subtype") {
    const match = /Subtype '([^']+)'/.exec(raw);
    return {
      summary: match
        ? `Unsupported subtype "${match[1]}" for this card type.`
        : "Unsupported subtype for this card type.",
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

export const customSetsAtom = atomWithStorage<CustomSet[]>(
  "spellwake:custom-card-sets:v1",
  [DEFAULT_CUSTOM_SET],
);

export const customCardPrintingsAtom = atomWithStorage<
  Record<string, CustomCardPrinting[]>
>("spellwake:custom-card-printings:v1", {});

const previewUrlCache = new Map<string, string>();
const artDataUrlCache = new Map<string, string>();
const artDataUrlInflight = new Map<string, Promise<string | null>>();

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

function useCustomArtDataUrl(
  apiOrigin: string,
  artPath: string | null | undefined,
  bearer: string | null,
): string | null {
  const key = artPath ? `${apiOrigin}${artPath}` : null;
  const [url, setUrl] = useState<string | null>(() => {
    if (!artPath) return null;
    if (artPath.startsWith("data:")) return artPath;
    return key ? (artDataUrlCache.get(key) ?? null) : null;
  });

  useEffect(() => {
    if (!artPath) {
      setUrl(null);
      return;
    }
    if (artPath.startsWith("data:")) {
      setUrl(artPath);
      return;
    }
    const cached = key ? artDataUrlCache.get(key) : undefined;
    if (cached) {
      setUrl(cached);
      return;
    }
    if (!bearer) return;
    let alive = true;
    void fetchCustomArtDataUrl(apiOrigin, artPath, bearer).then((resolved) => {
      if (alive && resolved) setUrl(resolved);
    });
    return () => {
      alive = false;
    };
  }, [apiOrigin, artPath, bearer, key]);

  return url;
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

  const frontArtUrl = useCustomArtDataUrl(apiOrigin, frontPath, bearer);
  const backArtUrl = useCustomArtDataUrl(apiOrigin, backPath, bearer);

  return useMemo(() => {
    const f0 = faces[0];
    const f1 = faces[1];
    const needs0 = Boolean(f0 && !f0.artUrl && frontArtUrl);
    const needs1 = Boolean(f1 && !f1.artUrl && backArtUrl);
    if (!needs0 && !needs1) return faces;
    return faces.map((face, idx) => {
      if (idx === 0 && !face.artUrl && frontArtUrl) {
        return { ...face, artUrl: frontArtUrl };
      }
      if (idx === 1 && !face.artUrl && backArtUrl) {
        return { ...face, artUrl: backArtUrl };
      }
      return face;
    });
  }, [faces, frontArtUrl, backArtUrl]);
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
  const key = input ? `${width}:${JSON.stringify(input)}` : null;
  const cachedNow = key ? (previewUrlCache.get(key) ?? null) : null;
  const [url, setUrl] = useState<string | null>(cachedNow);

  useEffect(() => {
    if (!input || !key) {
      setUrl(null);
      return;
    }
    const cached = previewUrlCache.get(key);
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
          previewUrlCache.set(key, nextUrl);
          if (previewUrlCache.size > 240) {
            const firstKey = previewUrlCache.keys().next().value;
            if (firstKey) {
              const old = previewUrlCache.get(firstKey);
              if (old) URL.revokeObjectURL(old);
              previewUrlCache.delete(firstKey);
            }
          }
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

  return cachedNow ?? url;
}

/**
 * Loads a saved custom card face image directly from the persistent IndexedDB baked-image
 * cache (0ms memory hit / ~2ms IndexedDB hit — no raw-art download or Canvas work).
 * Only falls back to rendering via `@spellwake/card-renderer` when no baked image exists
 * yet for this `(revisionId, faceIndex, printingVisualSignature)`, persisting the output
 * immediately so subsequent views and matches stay instant until the card is edited again.
 */
export function useBakedCustomCardUrl(params: {
  card: VaultCard;
  printing: CustomCardPrinting;
  customSet: CustomSet | null;
  faceIndex: 0 | 1;
  apiOrigin: string;
  bearer: string | null;
  enabled?: boolean;
}): string | null {
  const { card, printing, customSet, faceIndex, apiOrigin, bearer, enabled = true } = params;
  const revisionId = card.currentRevision.revisionId;
  const visualSignature = useMemo(
    () => computePrintingVisualSignature(printing, customSet),
    [printing, customSet],
  );
  const bakedKey = makeBakedCardKey(revisionId, faceIndex, visualSignature);
  const memHit = enabled ? peekBakedCustomCardUrl(bakedKey) : null;

  const [state, setState] = useState<{ key: string; url: string | null; missed: boolean }>(() => ({
    key: bakedKey,
    url: memHit,
    missed: false,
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
      setState({ key: bakedKey, url: hitNow, missed: false });
      return;
    }
    let alive = true;
    void readBakedCustomCardUrl(bakedKey).then(async (stored) => {
      if (!alive) return;
      if (stored) {
        setState({ key: bakedKey, url: stored, missed: false });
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
          setState({ key: bakedKey, url: remote, missed: false });
          return;
        }
      }
      setState({ key: bakedKey, url: null, missed: true });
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

  const needsBake = Boolean(enabled && !memHit && state.key === bakedKey && state.missed);
  const rawFaces = useMemo(() => vaultCardToDraftFaces(card), [card]);
  const resolvedFaces = useResolvedCustomCardFaces(rawFaces, apiOrigin, bearer, needsBake);

  const waitingForSavedArt = Boolean(
    needsBake &&
      bearer &&
      apiOrigin &&
      ((rawFaces[0]?.copyFromRevisionId && !resolvedFaces[0]?.artUrl) ||
        (rawFaces[1]?.copyFromRevisionId && !resolvedFaces[1]?.artUrl)),
  );

  useEffect(() => {
    if (!needsBake || waitingForSavedArt) return;
    let alive = true;
    const frameInput = buildCustomCardFrameInput({
      layout: card.currentRevision.layout,
      rarity: card.currentRevision.rarity,
      faces: resolvedFaces,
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
    }).then((bakedUrl) => {
      if (alive && bakedUrl) {
        setState({ key: bakedKey, url: bakedUrl, missed: false });
      }
    });
    return () => {
      alive = false;
    };
  }, [
    needsBake,
    waitingForSavedArt,
    card,
    resolvedFaces,
    faceIndex,
    printing,
    customSet,
    revisionId,
    visualSignature,
    bakedKey,
  ]);

  if (memHit) return memHit;
  return state.key === bakedKey ? state.url : null;
}
