import { useEffect, useMemo, useState } from "react";
import { atomWithStorage } from "jotai/utils";
import type {
  CustomCardFrameAccent,
  CustomCardLayout,
  CustomCardRarity,
} from "@spellwake/application-contracts";
import {
  renderCardFrameToPngBytes,
  type CardFaceFrameInput,
  type CardFrameBorder,
  type CardFrameStyle,
} from "@spellwake/ui";
import type { StudioDraftFace, VaultCard } from "../../custom-cards/studio-draft";

export type BuiltinSetIconId =
  | "crown"
  | "flame"
  | "compass"
  | "sparkles"
  | "shield"
  | "swords"
  | "gem"
  | "moon"
  | "sun"
  | "star";

export const BUILTIN_SET_ICONS: readonly {
  id: BuiltinSetIconId;
  label: string;
  svgPath: string;
}[] = [
  {
    id: "sparkles",
    label: "Arcane Lotus",
    svgPath:
      "M12 2.2C14.2 5.4 15.2 8.4 14.6 11.4C16.8 9.2 19.2 8.2 21.8 8.4C20.8 12.2 18.6 14.8 15.8 16.2C17.4 16.8 18.8 17.8 19.6 19.2C16.6 19.8 14.2 19.2 12 17.8C9.8 19.2 7.4 19.8 4.4 19.2C5.2 17.8 6.6 16.8 8.2 16.2C5.4 14.8 3.2 12.2 2.2 8.4C4.8 8.2 7.2 9.2 9.4 11.4C8.8 8.4 9.8 5.4 12 2.2ZM12 7.6C11.1 9.5 10.9 11.3 12 13.4C13.1 11.3 12.9 9.5 12 7.6Z",
  },
  {
    id: "gem",
    label: "Hedron",
    svgPath:
      "M12 1.5L20 12L12 22.5L4 12L12 1.5ZM12 5.4L8.2 12L12 18.6L15.8 12L12 5.4ZM12 8.8L13.6 12L12 15.2L10.4 12L12 8.8Z",
  },
  {
    id: "moon",
    label: "Eclipse",
    svgPath:
      "M14.2 2.2A9.8 9.8 0 1 0 21.8 14.6A7.6 7.6 0 1 1 14.2 2.2ZM16.8 6.2A2.6 2.6 0 1 0 16.8 11.4A2.6 2.6 0 1 0 16.8 6.2Z",
  },
  {
    id: "flame",
    label: "Dragonfire",
    svgPath:
      "M12.4 1.6C14.8 5.2 19.2 8.4 19.2 13.8A7.2 7.2 0 1 1 4.8 13.8C4.8 10.2 6.9 7.3 8.8 5.4C8.9 7.5 9.9 8.7 11.1 9.2C10.5 6.4 11.2 3.8 12.4 1.6ZM12 11.8C10.4 13.4 9.5 14.9 9.5 16.4A2.5 2.5 0 0 0 14.5 16.4C14.5 14.8 13.4 13.3 12 11.8Z",
  },
  {
    id: "crown",
    label: "Sovereign Crown",
    svgPath:
      "M2.5 19.5L4.5 7.5L9.2 12L12 4.5L14.8 12L19.5 7.5L21.5 19.5H2.5ZM6.4 16.8H17.6L16.9 13.1L14.2 15.1L12 10.1L9.8 15.1L7.1 13.1L6.4 16.8Z",
  },
  {
    id: "shield",
    label: "Guild Signet",
    svgPath:
      "M12 1.8L20.5 5.2V11.6C20.5 16.8 16.8 20.6 12 22.4C7.2 20.6 3.5 16.8 3.5 11.6V5.2L12 1.8ZM12 6.6L8.2 11.6L12 16.8L15.8 11.6L12 6.6Z",
  },
  {
    id: "swords",
    label: "Twin Blades",
    svgPath:
      "M4 3L9.8 3.6L12 9.4L14.2 3.6L20 3L14.8 12.6L18.2 16L16.4 17.8L14 15.4L12 19.8L10 15.4L7.6 17.8L5.8 16L9.2 12.6L4 3ZM12 12.2L10.6 14.6L12 16.6L13.4 14.6L12 12.2Z",
  },
  {
    id: "compass",
    label: "Runic Obelisk",
    svgPath:
      "M12 1.5L16.2 7.2L15.2 19.2H18.5V22H5.5V19.2H8.8L7.8 7.2L12 1.5ZM12 6.8L10.3 11.4L12 15.6L13.7 11.4L12 6.8Z",
  },
  {
    id: "sun",
    label: "Hourglass",
    svgPath:
      "M5 2.5H19V5.2L14.2 11.8L19 18.8V21.5H5V18.8L9.8 11.8L5 5.2V2.5ZM8.2 5.2L12 10.4L15.8 5.2H8.2ZM12 13.6L8.2 18.8H15.8L12 13.6Z",
  },
  {
    id: "star",
    label: "Arcane Eye",
    svgPath:
      "M1.5 12C4.2 7.2 7.8 4.8 12 4.8C16.2 4.8 19.8 7.2 22.5 12C19.8 16.8 16.2 19.2 12 19.2C7.8 19.2 4.2 16.8 1.5 12ZM12 7.6A4.4 4.4 0 1 0 12 16.4A4.4 4.4 0 1 0 12 7.6ZM12 9.2L13.4 12L12 14.8L10.6 12L12 9.2Z",
  },
];

export const CUSTOM_FOIL_FINISHES = [
  { value: "Nonfoil", label: "Nonfoil" },
  { value: "Traditional Foil", label: "Traditional Foil" },
  { value: "Etched Foil", label: "Etched Foil" },
  { value: "Surge Foil", label: "Surge Foil" },
  { value: "Galaxy Foil", label: "Galaxy Foil" },
  { value: "Textured Foil", label: "Textured Foil" },
  { value: "Halo Foil", label: "Halo Foil" },
  { value: "Gilded Foil", label: "Gilded Foil" },
  { value: "Confetti Foil", label: "Confetti Foil" },
  { value: "Raised Foil", label: "Raised Foil" },
  { value: "Fractured Foil", label: "Fractured Foil" },
  { value: "Double Rainbow Foil", label: "Double Rainbow Foil" },
  { value: "Oil Slick Raised Foil", label: "Oil Slick Raised Foil" },
] as const;

export interface CustomSet {
  id: string;
  name: string;
  code: string;
  iconKind: "builtin" | "upload";
  builtinIconId: BuiltinSetIconId;
  uploadedIconDataUrl: string | null;
}

export const CUSTOM_FRAME_STYLES: readonly {
  value: CardFrameStyle;
  label: string;
}[] = [
  { value: "modern", label: "Modern" },
  { value: "borderless", label: "Borderless" },
  { value: "extended", label: "Extended Art" },
  { value: "retro", label: "Retro (Old Border)" },
  { value: "showcase", label: "Showcase" },
  { value: "full_art", label: "Full Art" },
];

export const CUSTOM_BORDER_COLORS: readonly {
  value: CardFrameBorder;
  label: string;
}[] = [
  { value: "black", label: "Black" },
  { value: "white", label: "White" },
  { value: "silver", label: "Silver" },
  { value: "gold", label: "Gold" },
];

export interface CustomCardPrinting {
  id: string;
  label: string;
  setId: string | null;
  collectorNumber: string;
  finish: string;
  frameAccent: CustomCardFrameAccent;
  frameStyle?: CardFrameStyle;
  borderColor?: CardFrameBorder;
  flavorTexts: [string, string];
  artist: string;
  artDataUrls: [string | null, string | null];
}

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
      summary: "Couldn't understand this rules line — try standard Magic phrasing.",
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

export const DEFAULT_CUSTOM_SET: CustomSet = {
  id: "default-custom-set",
  name: "Custom Set",
  code: "CST",
  iconKind: "builtin",
  builtinIconId: "sparkles",
  uploadedIconDataUrl: null,
};

export function createDefaultPrinting(
  overrides: Partial<CustomCardPrinting> = {},
): CustomCardPrinting {
  return {
    id: overrides.id ?? crypto.randomUUID(),
    label: overrides.label ?? "Original",
    setId: overrides.setId !== undefined ? overrides.setId : DEFAULT_CUSTOM_SET.id,
    collectorNumber: overrides.collectorNumber ?? "001",
    finish: overrides.finish ?? "Nonfoil",
    frameAccent: overrides.frameAccent ?? "auto",
    frameStyle: overrides.frameStyle ?? "modern",
    borderColor: overrides.borderColor ?? "black",
    flavorTexts: overrides.flavorTexts ?? ["", ""],
    artist: overrides.artist ?? "",
    artDataUrls: overrides.artDataUrls ?? [null, null],
  };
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
): readonly StudioDraftFace[] {
  const frontRev = faces[0]?.artUrl ? null : (faces[0]?.copyFromRevisionId ?? null);
  const backRev = faces[1]?.artUrl ? null : (faces[1]?.copyFromRevisionId ?? null);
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

export function buildCustomCardFrameInput(params: {
  layout: CustomCardLayout;
  rarity: CustomCardRarity;
  faces: readonly StudioDraftFace[];
  faceIndex: 0 | 1;
  printing?: CustomCardPrinting | null;
  setCode?: string | null;
  customSet?: CustomSet | null;
}): CardFaceFrameInput {
  const primary = params.faces[params.faceIndex] ?? params.faces[0]!;
  const secondary =
    params.faces.length > 1
      ? (params.faces[params.faceIndex === 0 ? 1 : 0] ?? null)
      : null;
  const printing = params.printing;
  const rawPrintingArt = printing?.artDataUrls[params.faceIndex] ?? null;
  const safePrintingArt =
    rawPrintingArt && !rawPrintingArt.startsWith("blob:")
      ? rawPrintingArt
      : null;
  const artUrl = safePrintingArt ?? primary.artUrl ?? null;
  const flavorText =
    (printing?.flavorTexts[params.faceIndex] || primary.flavorText) || null;
  const artist = printing?.artist || primary.artist || null;
  const effectiveSetCode = params.customSet?.code ?? params.setCode ?? null;
  const collectorParts = [
    effectiveSetCode ? effectiveSetCode.toUpperCase() : null,
    printing?.collectorNumber ? `#${printing.collectorNumber}` : null,
  ].filter(Boolean);
  const setSymbolPath =
    params.customSet && params.customSet.iconKind === "builtin"
      ? (BUILTIN_SET_ICONS.find((i) => i.id === params.customSet?.builtinIconId)
          ?.svgPath ?? null)
      : null;
  const setSymbolUrl =
    params.customSet && params.customSet.iconKind === "upload"
      ? params.customSet.uploadedIconDataUrl
      : null;

  return {
    kind: "card_face",
    layout: params.layout,
    rarity: params.rarity,
    frameAccent: printing?.frameAccent ?? primary.frameAccent,
    frameStyle: printing?.frameStyle ?? "modern",
    borderColor: printing?.borderColor ?? "black",
    faceIndex: params.faceIndex,
    collectorNote: collectorParts.length > 0 ? collectorParts.join(" · ") : null,
    setSymbolPath,
    setSymbolUrl,
    face: {
      name: primary.name || "Untitled Card",
      manaCost: primary.manaCost,
      typeLine: primary.typeLine || "Card",
      oracleText: primary.oracleText,
      flavorText,
      power: primary.power,
      toughness: primary.toughness,
      loyalty: primary.loyalty,
      defense: primary.defense,
      colorIndicator: primary.colorIndicator,
      artist,
      artUrl,
      cropX: primary.cropX,
      cropY: primary.cropY,
      zoom: primary.zoom,
    },
    ...(secondary
      ? {
          secondaryFace: {
            name: secondary.name || "Back Face",
            manaCost: secondary.manaCost,
            typeLine: secondary.typeLine || "Card",
            oracleText: secondary.oracleText,
            flavorText: secondary.flavorText || null,
            power: secondary.power,
            toughness: secondary.toughness,
            loyalty: secondary.loyalty,
            defense: secondary.defense,
            colorIndicator: secondary.colorIndicator,
            artist: secondary.artist || null,
            artUrl:
              printing?.artDataUrls[params.faceIndex === 0 ? 1 : 0] ??
              secondary.artUrl ??
              null,
            cropX: secondary.cropX,
            cropY: secondary.cropY,
            zoom: secondary.zoom,
          },
        }
      : {}),
  };
}

/**
 * Renders a `CardFaceFrameInput` into a cached object URL PNG so custom cards
 * display inside the exact same 3D interactive `CardPreviewStage` + WebGL foil
 * shader pipeline as official MTG cards.
 */
export function useCustomCardPreviewUrl(
  input: CardFaceFrameInput | null,
  debounceMs = 120,
): string | null {
  const key = input ? JSON.stringify(input) : null;
  const [url, setUrl] = useState<string | null>(() =>
    key ? (previewUrlCache.get(key) ?? null) : null,
  );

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
    const timer = window.setTimeout(() => {
      void renderCardFrameToPngBytes(input, { width: 745 })
        .then((bytes) => {
          if (!alive) return;
          const copy = new Uint8Array(bytes.byteLength);
          copy.set(bytes);
          const blob = new Blob([copy.buffer], { type: "image/png" });
          const nextUrl = URL.createObjectURL(blob);
          previewUrlCache.set(key, nextUrl);
          if (previewUrlCache.size > 160) {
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
    }, debounceMs);
    return () => {
      alive = false;
      window.clearTimeout(timer);
    };
  }, [key, input, debounceMs]);

  return url;
}
