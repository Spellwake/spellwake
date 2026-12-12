import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { PACK, type PackThickness } from "./pack-geometry";
import { inferPackTier, type PackPrint, type PackTier } from "./pack-print";

/**
 * Baked 3D Booster Pack (`booster_openable.glb`) loader, dynamic 2K Scryfall
 * runtime atlas skinner (front U: 0..0.5, back U: 0.5..1.0), and physical
 * left-to-right foil tear + silver-lined mouth flare controller.
 */

export const BAKED_PACK_MODEL_URL = "/models/sealed/booster_openable.glb";
export const BAKED_PACK_NORMAL_URL = "/models/sealed/booster_normal_baked.png";
export const BAKED_PACK_AO_URL = "/models/sealed/booster_ao_baked.png";

/** Native width of `booster_openable.glb` in meters before normalizing to `PACK`. */
const NATIVE_PACK_W = 0.068;
const NORMALIZE_SCALE = PACK.width / NATIVE_PACK_W;
const TEAR_Y_LOCAL = 0.0467;

const THICKNESS_Z_SCALE: Record<PackThickness, number> = {
  slim: 0.72,
  standard: 1.0,
  thick: 1.48,
};

type CachedPackTemplates = {
  bodyGeometry: THREE.BufferGeometry;
  capGeometry: THREE.BufferGeometry;
  normalMap: THREE.Texture | null;
  aoMap: THREE.Texture | null;
};

let templatePromise: Promise<CachedPackTemplates> | null = null;

function resolveAssetUrl(path: string): string {
  const base =
    typeof import.meta !== "undefined" &&
    typeof (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ===
      "string"
      ? (import.meta as { env: { BASE_URL: string } }).env.BASE_URL
      : "/";
  return `${base.replace(/\/$/, "")}/${path.replace(/^\//, "")}`;
}

function loadTextureSafe(
  loader: THREE.TextureLoader,
  url: string,
): Promise<THREE.Texture | null> {
  return new Promise((resolve) => {
    loader.load(
      url,
      (tex) => {
        tex.flipY = false;
        tex.colorSpace = THREE.NoColorSpace;
        tex.needsUpdate = true;
        resolve(tex);
      },
      undefined,
      () => resolve(null),
    );
  });
}

/** Load and cache the shared `booster_openable.glb` geometries + baked 2K normal/AO maps. */
export function loadBakedPackTemplates(): Promise<CachedPackTemplates> {
  if (templatePromise) return templatePromise;
  templatePromise = (async () => {
    const gltfLoader = new GLTFLoader();
    const texLoader = new THREE.TextureLoader();

    const [gltf, normalMap, aoMap] = await Promise.all([
      gltfLoader.loadAsync(resolveAssetUrl(BAKED_PACK_MODEL_URL)),
      loadTextureSafe(texLoader, resolveAssetUrl(BAKED_PACK_NORMAL_URL)),
      loadTextureSafe(texLoader, resolveAssetUrl(BAKED_PACK_AO_URL)),
    ]);

    let bodyGeo: THREE.BufferGeometry | null = null;
    let capGeo: THREE.BufferGeometry | null = null;

    gltf.scene.updateMatrixWorld(true);
    gltf.scene.traverse((node) => {
      if (!(node instanceof THREE.Mesh)) return;
      const lower = node.name.toLowerCase();
      if (lower.includes("tearcap") || lower.includes("cap")) {
        capGeo = node.geometry.clone();
      } else if (lower.includes("body")) {
        bodyGeo = node.geometry.clone();
      }
    });

    if (!bodyGeo || !capGeo) {
      throw new Error(
        "booster_openable.glb missing expected Body / TearCap meshes.",
      );
    }

    // Center the native meshes around Y=0 (GLB nodes sit at translation Y=+0.068)
    // and scale uniformly to Spellwake's canonical PACK units (1.0 x 1.794).
    const body = bodyGeo as THREE.BufferGeometry;
    const cap = capGeo as THREE.BufferGeometry;
    body.scale(NORMALIZE_SCALE, NORMALIZE_SCALE, NORMALIZE_SCALE);
    cap.scale(NORMALIZE_SCALE, NORMALIZE_SCALE, NORMALIZE_SCALE);
    // Shift cap geometry so its local origin sits directly on the tear seam for clean pivoting.
    const tearWorldY = TEAR_Y_LOCAL * NORMALIZE_SCALE;
    cap.translate(0, -tearWorldY, 0);
    body.computeVertexNormals();
    cap.computeVertexNormals();

    // Verify TearCap front (+Z) winding matches Body so outer foil faces gl_FrontFacing=true.
    const ensureOutwardWinding = (geo: THREE.BufferGeometry): void => {
      const pos = geo.getAttribute("position");
      const norm = geo.getAttribute("normal");
      if (!pos || !norm) return;
      let dotSum = 0;
      for (let i = 0; i < pos.count; i += 1) {
        const z = pos.getZ(i);
        if (Math.abs(z) > 0.002) {
          dotSum += Math.sign(z) * norm.getZ(i);
        }
      }
      if (dotSum < 0) {
        const idx = geo.getIndex();
        if (idx) {
          for (let i = 0; i < idx.count; i += 3) {
            const b = idx.getX(i + 1);
            const c = idx.getX(i + 2);
            idx.setX(i + 1, c);
            idx.setX(i + 2, b);
          }
          idx.needsUpdate = true;
        }
        geo.computeVertexNormals();
      }
    };
    ensureOutwardWinding(body);
    ensureOutwardWinding(cap);

    // Ensure AO map reads UV0 (Three.js r151+ supports channel 0 directly).
    if (aoMap) {
      aoMap.channel = 0;
    }

    return { bodyGeometry: body, capGeometry: cap, normalMap, aoMap };
  })().catch((err) => {
    templatePromise = null;
    throw err;
  });
  return templatePromise;
}

function parseHexRgb(hex: string, fallback: [number, number, number]): [number, number, number] {
  const clean = hex.trim().replace(/^#/, "").slice(0, 6);
  if (clean.length !== 6) return fallback;
  const n = Number.parseInt(clean, 16);
  if (!Number.isFinite(n)) return fallback;
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

function rgbStr(c: readonly [number, number, number], a = 1): string {
  return a >= 1
    ? `rgb(${c[0]}, ${c[1]}, ${c[2]})`
    : `rgba(${c[0]}, ${c[1]}, ${c[2]}, ${a})`;
}

function mixRgb(
  a: readonly [number, number, number],
  b: readonly [number, number, number],
  t: number,
): [number, number, number] {
  return [
    Math.min(255, Math.round(a[0] * (1 - t) + b[0] * t)),
    Math.min(255, Math.round(a[1] * (1 - t) + b[1] * t)),
    Math.min(255, Math.round(a[2] * (1 - t) + b[2] * t)),
  ];
}

const SVG_RASTER_MAX = 512;

function isSvgBlob(blob: Blob, url: string): boolean {
  if (blob.type.toLowerCase().includes("svg")) return true;
  return /\.svg(?:[?#]|$)/i.test(url);
}

async function fetchImageBitmapCors(
  url: string | null | undefined,
  signal?: AbortSignal,
): Promise<ImageBitmap | HTMLImageElement | null> {
  if (!url) return null;
  try {
    const res = await fetch(url, {
      mode: "cors",
      credentials: "omit",
      ...(signal ? { signal } : {}),
    });
    if (!res.ok) return null;
    const blob = await res.blob();
    const svg = isSvgBlob(blob, url);
    if (!svg && typeof createImageBitmap === "function") {
      try {
        return await createImageBitmap(blob);
      } catch {
        // Fall through to <img> decoding.
      }
    }
    const objectUrl = URL.createObjectURL(blob);
    try {
      const img = await new Promise<HTMLImageElement | null>((resolve) => {
        const el = new Image();
        el.onload = () => resolve(el);
        el.onerror = () => resolve(null);
        el.src = objectUrl;
      });
      if (!img) return null;
      if (typeof img.decode === "function") {
        await img.decode().catch(() => undefined);
      }
      const nw = img.naturalWidth || img.width;
      const nh = img.naturalHeight || img.height;
      if (
        svg &&
        nw > 0 &&
        nh > 0 &&
        typeof document !== "undefined" &&
        typeof createImageBitmap === "function"
      ) {
        const scale = SVG_RASTER_MAX / Math.max(nw, nh);
        const canvas = document.createElement("canvas");
        canvas.width = Math.max(1, Math.round(nw * scale));
        canvas.height = Math.max(1, Math.round(nh * scale));
        const ctx = canvas.getContext("2d");
        if (ctx) {
          ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
          try {
            return await createImageBitmap(canvas);
          } catch {
            // Fall back to decoded <img>.
          }
        }
      }
      return img;
    } finally {
      URL.revokeObjectURL(objectUrl);
    }
  } catch {
    return null;
  }
}

export type BakedPackAtlasMaps = {
  albedo: THREE.CanvasTexture;
  /** G = roughness, B = metalness, R = iridescence mask (Three.js channel layout). */
  finish: THREE.CanvasTexture;
  /** Grayscale deboss/emboss height map (`128` neutral, `<128` pressed IN, `>128` raised). */
  bump: THREE.CanvasTexture;
  tier: PackTier;
  dispose: () => void;
};

/**
 * Dynamically composite the 2D UV atlas (`Front U: 0..0.5`, `Back U: 0.5..1.0`)
 * for `booster_openable.glb` directly from Scryfall key art + official set SVG,
 * matching `fetch_scryfall_packs.py` (debossed hot-foil symbol, no circle medallion,
 * bold embossed serif title, dark pill plate, metallic top/bottom crimps).
 */
export async function buildBakedPackMaps(
  print: PackPrint,
  options: {
    anisotropy?: number;
    resolution?: 512 | 1024 | 2048;
    signal?: AbortSignal;
  } = {},
): Promise<BakedPackAtlasMaps> {
  const tier = print.tier ?? inferPackTier(print.kind);
  const W = options.resolution ?? 1024;
  const H = W;
  const HALF = W / 2;
  const S = W / 2048; // scale factor relative to 2048px reference script
  const CRIMP_H = Math.round(H * 0.085);
  const bodyH = H - 2 * CRIMP_H;

  const bg = parseHexRgb(print.palette.deep, [22, 30, 44]);
  const hue = parseHexRgb(print.palette.hue, [34, 48, 30]);
  const accent = parseHexRgb(print.palette.glow, [218, 165, 62]);
  const foilTint = mixRgb(accent, [245, 245, 245], 0.55);
  const brightAccent = mixRgb(accent, [255, 255, 255], 0.35);

  const [artImg, symbolImg] = await Promise.all([
    fetchImageBitmapCors(print.artUrl ?? null, options.signal),
    fetchImageBitmapCors(print.symbolUrl, options.signal),
  ]);

  const makeCanvas = (): [HTMLCanvasElement, CanvasRenderingContext2D] => {
    const c = document.createElement("canvas");
    c.width = W;
    c.height = H;
    const ctx = c.getContext("2d");
    if (!ctx) throw new Error("2D canvas required for booster pack textures.");
    return [c, ctx];
  };

  const [albedoCanvas, aCtx] = makeCanvas();
  const [finishCanvas, fCtx] = makeCanvas();
  const [bumpCanvas, bCtx] = makeCanvas();

  // Base fills:
  // Finish channel mapping: R = iridescence, G = roughness, B = metalness.
  const baseIridescence = tier === "collector" ? 220 : 110;
  const baseRough = tier === "collector" ? 68 : 85; // ~0.33 satin ink
  const baseMetal = tier === "collector" ? 140 : 84; // ~0.33 subtle foil base
  aCtx.fillStyle = rgbStr(bg);
  aCtx.fillRect(0, 0, W, H);
  fCtx.fillStyle = `rgb(${baseIridescence}, ${baseRough}, ${baseMetal})`;
  fCtx.fillRect(0, 0, W, H);
  bCtx.fillStyle = "rgb(128, 128, 128)";
  bCtx.fillRect(0, 0, W, H);

  // === 1. FRONT HALF (0..HALF): Full-bleed Scryfall key art ===
  if (artImg) {
    const aw = "naturalWidth" in artImg ? artImg.naturalWidth : artImg.width;
    const ah = "naturalHeight" in artImg ? artImg.naturalHeight : artImg.height;
    if (aw > 0 && ah > 0) {
      const scale = Math.max(HALF / aw, bodyH / ah);
      const dw = aw * scale;
      const dh = ah * scale;
      const dx = (HALF - dw) / 2;
      const dy = CRIMP_H + (bodyH - dh) / 2;
      aCtx.save();
      aCtx.beginPath();
      aCtx.rect(0, CRIMP_H, HALF, bodyH);
      aCtx.clip();
      aCtx.filter = "contrast(1.12) saturate(1.15)";
      aCtx.drawImage(artImg, dx, dy, dw, dh);
      aCtx.restore();
    }
  } else {
    const grad = aCtx.createLinearGradient(0, CRIMP_H, 0, H - CRIMP_H);
    grad.addColorStop(0, rgbStr(bg));
    grad.addColorStop(0.45, rgbStr(hue));
    grad.addColorStop(1, rgbStr(bg));
    aCtx.fillStyle = grad;
    aCtx.fillRect(0, CRIMP_H, HALF, bodyH);
  }

  // Top & bottom cinematic vignette + deep bottom scrim so pressed symbol & text pop
  const topGrad = aCtx.createLinearGradient(0, CRIMP_H, 0, CRIMP_H + 420 * S);
  topGrad.addColorStop(0, rgbStr(bg, 0.84));
  topGrad.addColorStop(1, rgbStr(bg, 0));
  aCtx.fillStyle = topGrad;
  aCtx.fillRect(0, CRIMP_H, HALF, 420 * S);

  const scrimStart = Math.round(H * 0.44);
  const scrimEnd = H - CRIMP_H;
  const botGrad = aCtx.createLinearGradient(0, scrimStart, 0, scrimEnd);
  botGrad.addColorStop(0, "rgba(8, 10, 15, 0)");
  botGrad.addColorStop(0.55, "rgba(8, 10, 15, 0.62)");
  botGrad.addColorStop(1, "rgba(8, 10, 15, 0.94)");
  aCtx.fillStyle = botGrad;
  aCtx.fillRect(0, scrimStart, HALF, scrimEnd - scrimStart);

  // === 2. BACK HALF (HALF..W): Metallic foil gradient + center fin line ===
  const backGrad = aCtx.createLinearGradient(HALF, CRIMP_H, HALF, H - CRIMP_H);
  const backMid = mixRgb(hue, accent, 0.14);
  backGrad.addColorStop(0, rgbStr(bg));
  backGrad.addColorStop(0.5, rgbStr(backMid));
  backGrad.addColorStop(1, rgbStr(bg));
  aCtx.fillStyle = backGrad;
  aCtx.fillRect(HALF, CRIMP_H, HALF, bodyH);
  fCtx.fillStyle = `rgb(${baseIridescence}, 62, 165)`;
  fCtx.fillRect(HALF, CRIMP_H, HALF, bodyH);

  // === 3. METALLIC CRIMP BANDS (top & bottom, front + back) ===
  const crimpCol = mixRgb(bg, accent, 0.45);
  const crimpHi = mixRgb(accent, [255, 255, 255], 0.25);
  for (const [y0, y1] of [
    [0, CRIMP_H],
    [H - CRIMP_H, H],
  ] as const) {
    aCtx.fillStyle = rgbStr(crimpCol);
    aCtx.fillRect(0, y0, W, y1 - y0);
    aCtx.fillStyle = rgbStr(crimpHi, 0.72);
    const step = Math.max(4, Math.round(16 * S));
    const barW = Math.max(2, Math.round(6 * S));
    for (let x = 0; x < W; x += step) {
      aCtx.fillRect(x, y0, barW, y1 - y0);
    }
    fCtx.fillStyle = "rgb(180, 48, 235)";
    fCtx.fillRect(0, y0, W, y1 - y0);
  }

  // Metallic accent trim rules bordering the crimps
  const trimH = Math.max(2, Math.round(8 * S));
  for (const yLine of [
    CRIMP_H,
    CRIMP_H + Math.round(8 * S),
    H - CRIMP_H - Math.round(8 * S),
    H - CRIMP_H,
  ]) {
    aCtx.fillStyle = rgbStr(accent);
    aCtx.fillRect(0, yLine - trimH / 2, W, trimH);
    fCtx.fillStyle = "rgb(210, 42, 245)";
    fCtx.fillRect(0, yLine - trimH / 2, W, trimH);
  }

  // Helper to tint an SVG ImageBitmap onto a small scratch canvas.
  const renderTintedSymbol = (
    size: number,
    color: string,
  ): HTMLCanvasElement | null => {
    if (!symbolImg) return null;
    const sc = document.createElement("canvas");
    sc.width = size;
    sc.height = size;
    const sctx = sc.getContext("2d");
    if (!sctx) return null;
    const sw =
      "naturalWidth" in symbolImg ? symbolImg.naturalWidth : symbolImg.width;
    const sh =
      "naturalHeight" in symbolImg ? symbolImg.naturalHeight : symbolImg.height;
    const ratio = sw > 0 && sh > 0 ? Math.min(size / sw, size / sh) : 1;
    const dw = sw * ratio;
    const dh = sh * ratio;
    sctx.drawImage(symbolImg, (size - dw) / 2, (size - dh) / 2, dw, dh);
    sctx.globalCompositeOperation = "source-in";
    sctx.fillStyle = color;
    sctx.fillRect(0, 0, size, size);
    return sc;
  };

  // === 4. PRESSED-IN / DEBOSSED HOT-FOIL SET SYMBOL (NO CIRCLE MEDALLION) ===
  const iconSize = Math.round(270 * S);
  const ix = Math.round((HALF - iconSize) / 2);
  const iy = Math.round(H * 0.52);
  const cyCenter = iy + iconSize / 2;

  if (symbolImg) {
    const darkStamp = renderTintedSymbol(iconSize, "rgba(6, 8, 12, 0.82)");
    const rimStamp = renderTintedSymbol(iconSize, "rgba(255, 250, 238, 0.45)");
    const foilStamp = renderTintedSymbol(iconSize, rgbStr(foilTint, 0.94));
    const metalStamp = renderTintedSymbol(iconSize, "rgb(230, 34, 248)");
    const lipBump = renderTintedSymbol(iconSize, "rgb(176, 176, 176)");
    const pressBump = renderTintedSymbol(iconSize, "rgb(28, 28, 28)");

    if (darkStamp) {
      aCtx.save();
      aCtx.filter = `blur(${Math.max(1, 3.5 * S)}px)`;
      aCtx.drawImage(darkStamp, ix, iy - Math.round(5 * S));
      aCtx.restore();
    }
    if (rimStamp) {
      aCtx.save();
      aCtx.filter = `blur(${Math.max(1, 1.5 * S)}px)`;
      aCtx.drawImage(rimStamp, ix, iy + Math.round(3 * S));
      aCtx.restore();
    }
    if (foilStamp) {
      aCtx.drawImage(foilStamp, ix, iy);
    }
    if (metalStamp) {
      fCtx.drawImage(metalStamp, ix, iy);
    }
    // Deboss height map: soft raised lip around perimeter + deep recessed press inside SVG
    if (lipBump) {
      bCtx.save();
      bCtx.filter = `blur(${Math.max(2, 8 * S)}px)`;
      bCtx.drawImage(lipBump, ix, iy);
      bCtx.restore();
    }
    if (pressBump) {
      bCtx.save();
      bCtx.filter = `blur(${Math.max(1, 3 * S)}px)`;
      bCtx.drawImage(pressBump, ix, iy);
      bCtx.restore();
    }

    // Back panel subtle debossed watermark
    const backIconSize = Math.round(320 * S);
    const bix = Math.round(HALF + (HALF - backIconSize) / 2);
    const biy = Math.round(H * 0.5 - 250 * S);
    const backStamp = renderTintedSymbol(backIconSize, rgbStr(accent, 0.42));
    const backBump = renderTintedSymbol(backIconSize, "rgb(68, 68, 68)");
    if (backStamp) aCtx.drawImage(backStamp, bix, biy);
    if (backBump) {
      bCtx.save();
      bCtx.filter = `blur(${Math.max(1, 2.5 * S)}px)`;
      bCtx.drawImage(backBump, bix, biy);
      bCtx.restore();
    }
  }

  // === 5. BOLD EMBOSSED SET TITLE + DARK PILL PLATE ===
  const rawName = print.setName.trim().toUpperCase();
  const displayName =
    rawName.length <= 22 ? rawName : rawName.split(":")[0]!.trim();
  const serifFamily =
    print.serif && !print.serif.includes("var(")
      ? print.serif
      : 'Cinzel, Georgia, "Times New Roman", serif';
  const maxTitleW = HALF - Math.round(110 * S);

  const layoutTitleLines = (): { lines: string[]; fontPx: number } => {
    const setFont = (px: number) => {
      aCtx.font = `700 ${px}px ${serifFamily}`;
    };
    const pxLarge = Math.round(68 * S);
    setFont(pxLarge);
    if (aCtx.measureText(displayName).width <= maxTitleW) {
      return { lines: [displayName], fontPx: pxLarge };
    }
    const pxMed = Math.round(54 * S);
    setFont(pxMed);
    if (aCtx.measureText(displayName).width <= maxTitleW) {
      return { lines: [displayName], fontPx: pxMed };
    }

    const words = displayName.split(/\s+/).filter(Boolean);
    if (words.length >= 2) {
      // Choose the word boundary that produces the most balanced 2-line split.
      let bestLines: [string, string] = [words[0]!, words.slice(1).join(" ")];
      let bestMaxW = Number.POSITIVE_INFINITY;
      for (let split = 1; split < words.length; split += 1) {
        const l1 = words.slice(0, split).join(" ");
        const l2 = words.slice(split).join(" ");
        const maxW = Math.max(
          aCtx.measureText(l1).width,
          aCtx.measureText(l2).width,
        );
        if (maxW < bestMaxW) {
          bestMaxW = maxW;
          bestLines = [l1, l2];
        }
      }
      for (let basePx = 54; basePx >= 32; basePx -= 2) {
        const px = Math.round(basePx * S);
        setFont(px);
        const w1 = aCtx.measureText(bestLines[0]).width;
        const w2 = aCtx.measureText(bestLines[1]).width;
        if (Math.max(w1, w2) <= maxTitleW) {
          return { lines: bestLines, fontPx: px };
        }
      }
      return { lines: bestLines, fontPx: Math.round(32 * S) };
    }

    for (let basePx = 50; basePx >= 32; basePx -= 2) {
      const px = Math.round(basePx * S);
      setFont(px);
      if (aCtx.measureText(displayName).width <= maxTitleW) {
        return { lines: [displayName], fontPx: px };
      }
    }
    return { lines: [displayName], fontPx: Math.round(32 * S) };
  };

  const { lines: titleLines, fontPx: titlePx } = layoutTitleLines();
  const titleFont = `700 ${titlePx}px ${serifFamily}`;
  aCtx.font = titleFont;
  aCtx.textAlign = "center";
  aCtx.textBaseline = "top";
  const titleX = HALF / 2;
  const titleY = Math.round(
    cyCenter + (titleLines.length > 1 ? 148 : 168) * S,
  );
  const titleLineH = Math.round(titlePx * 1.15);

  fCtx.font = titleFont;
  fCtx.textAlign = "center";
  fCtx.textBaseline = "top";
  fCtx.fillStyle = "rgb(190, 36, 215)";

  bCtx.font = titleFont;
  bCtx.textAlign = "center";
  bCtx.textBaseline = "top";
  bCtx.fillStyle = "rgb(205, 205, 205)";

  // Drop shadow + dark stroke + warm cream foil ink for each wrapped line
  aCtx.lineJoin = "round";
  titleLines.forEach((line, idx) => {
    const ly = titleY + idx * titleLineH;
    aCtx.lineWidth = Math.max(2, 10 * S);
    aCtx.strokeStyle = "rgba(4, 5, 8, 0.92)";
    aCtx.strokeText(line, titleX + 3 * S, ly + 5 * S, maxTitleW);
    aCtx.lineWidth = Math.max(1.5, 5 * S);
    aCtx.strokeStyle = "rgba(10, 12, 18, 0.95)";
    aCtx.strokeText(line, titleX, ly, maxTitleW);
    aCtx.fillStyle = "rgb(255, 252, 244)";
    aCtx.fillText(line, titleX, ly, maxTitleW);

    fCtx.fillText(line, titleX, ly, maxTitleW);
    bCtx.fillText(line, titleX, ly, maxTitleW);
  });

  // Metallic accent divider rule
  const ruleY =
    titleLines.length > 1
      ? titleY + titleLines.length * titleLineH + Math.round(14 * S)
      : titleY + Math.round(86 * S);
  const ruleHalfW = Math.round(165 * S);
  aCtx.fillStyle = "rgba(6, 8, 12, 0.9)";
  aCtx.fillRect(
    titleX - ruleHalfW - 4 * S,
    ruleY - 1 * S,
    (ruleHalfW + 4 * S) * 2,
    Math.max(2, 5 * S),
  );
  aCtx.fillStyle = rgbStr(accent);
  aCtx.fillRect(titleX - ruleHalfW, ruleY, ruleHalfW * 2, Math.max(1.5, 3 * S));
  fCtx.fillStyle = "rgb(210, 42, 245)";
  fCtx.fillRect(titleX - ruleHalfW, ruleY, ruleHalfW * 2, Math.max(1.5, 3 * S));

  // Dark pill plate behind product / count line ("PLAY BOOSTER · 14 CARDS")
  const kindText = (print.kind || "PLAY BOOSTER").trim().toUpperCase();
  const countText = (print.cardCountText || "14 CARDS")
    .trim()
    .toUpperCase()
    .replace("MAGIC ", "");
  const badgeText = `${kindText}  ·  ${countText}`;
  const pillPadX = Math.round(28 * S);
  const maxBadgeW = HALF - Math.round(110 * S) - pillPadX * 2;
  let badgePx = Math.round(34 * S);
  aCtx.font = `700 ${badgePx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  while (badgePx > Math.round(20 * S) && aCtx.measureText(badgeText).width > maxBadgeW) {
    badgePx -= Math.max(1, Math.round(2 * S));
    aCtx.font = `700 ${badgePx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  }
  const badgeW = Math.min(aCtx.measureText(badgeText).width, maxBadgeW);
  const pillH = Math.round(58 * S);
  const pillX = titleX - badgeW / 2 - pillPadX;
  const pillY = ruleY + Math.round(20 * S);
  const pillW = badgeW + pillPadX * 2;
  const pillR = Math.round(22 * S);

  aCtx.beginPath();
  aCtx.roundRect(pillX, pillY, pillW, pillH, pillR);
  aCtx.fillStyle = "rgba(10, 12, 18, 0.92)";
  aCtx.fill();
  aCtx.lineWidth = Math.max(1.5, 3 * S);
  aCtx.strokeStyle = rgbStr(accent);
  aCtx.stroke();

  aCtx.textAlign = "center";
  aCtx.textBaseline = "middle";
  aCtx.fillStyle = rgbStr(brightAccent);
  aCtx.fillText(badgeText, titleX, pillY + pillH / 2 + 1 * S, maxBadgeW);

  // Back center fin seam + clean Spellwake info lines
  const finX = HALF + HALF / 2;
  aCtx.fillStyle = "rgba(12, 14, 18, 0.85)";
  aCtx.fillRect(finX - Math.round(4 * S), CRIMP_H, Math.round(8 * S), bodyH);

  const smallPx = Math.round(26 * S);
  const maxBackW = HALF - Math.round(110 * S);
  aCtx.font = `500 ${smallPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  aCtx.fillStyle = "rgba(218, 222, 232, 0.78)";
  aCtx.textAlign = "center";
  aCtx.textBaseline = "top";
  const backLines = [...titleLines, `${kindText} · ${countText}`, "SPELLWAKE"];
  backLines.forEach((line, idx) => {
    aCtx.fillText(
      line,
      finX,
      Math.round(H * 0.5 + 150 * S + idx * 44 * S),
      maxBackW,
    );
  });

  if (artImg && "close" in artImg) artImg.close();
  if (symbolImg && "close" in symbolImg) symbolImg.close();

  const anisotropy = options.anisotropy ?? 4;
  const albedo = new THREE.CanvasTexture(albedoCanvas);
  albedo.flipY = false;
  albedo.colorSpace = THREE.SRGBColorSpace;
  albedo.anisotropy = anisotropy;
  albedo.needsUpdate = true;

  const finish = new THREE.CanvasTexture(finishCanvas);
  finish.flipY = false;
  finish.colorSpace = THREE.NoColorSpace;
  finish.anisotropy = anisotropy;
  finish.needsUpdate = true;

  const bump = new THREE.CanvasTexture(bumpCanvas);
  bump.flipY = false;
  bump.colorSpace = THREE.NoColorSpace;
  bump.anisotropy = anisotropy;
  bump.needsUpdate = true;

  return {
    albedo,
    finish,
    bump,
    tier,
    dispose() {
      albedo.dispose();
      finish.dispose();
      bump.dispose();
    },
  };
}

/**
 * Create the two-sided metallic foil material for `booster_openable.glb`:
 * - Outer face (`gl_FrontFacing`): Scryfall albedo + baked normal/AO + dynamic SVG deboss bump + foil sheen.
 * - Inner face (`!gl_FrontFacing`): shiny silver-aluminum Mylar lining visible when the pouch rips open!
 */
export function createBakedPackFoilMaterial(
  maps: BakedPackAtlasMaps,
  sharedNormal: THREE.Texture | null,
  sharedAo: THREE.Texture | null,
): THREE.MeshPhysicalMaterial {
  const isCollector = maps.tier === "collector";
  const mat = new THREE.MeshPhysicalMaterial({
    map: maps.albedo,
    ...(sharedNormal
      ? { normalMap: sharedNormal, normalScale: new THREE.Vector2(0.85, 0.85) }
      : {}),
    ...(sharedAo ? { aoMap: sharedAo, aoMapIntensity: 0.35 } : {}),
    bumpMap: maps.bump,
    bumpScale: 0.0085,
    roughnessMap: maps.finish,
    metalnessMap: maps.finish,
    iridescenceMap: maps.finish,
    roughness: 1,
    metalness: 1,
    iridescence: isCollector ? 0.88 : 0.42,
    iridescenceIOR: 1.38,
    iridescenceThicknessRange: [180, 620],
    clearcoat: isCollector ? 0.56 : 0.38,
    clearcoatRoughness: 0.16,
    envMapIntensity: 1.15,
    side: THREE.DoubleSide,
  });

  mat.onBeforeCompile = (shader) => {
    shader.fragmentShader = shader.fragmentShader
      .replace(
        "#include <map_fragment>",
        `#include <map_fragment>
        if (!gl_FrontFacing) {
          diffuseColor.rgb = vec3(0.78, 0.80, 0.84);
        }`,
      )
      .replace(
        "#include <roughnessmap_fragment>",
        `#include <roughnessmap_fragment>
        if (!gl_FrontFacing) {
          roughnessFactor = 0.22;
        }`,
      )
      .replace(
        "#include <metalnessmap_fragment>",
        `#include <metalnessmap_fragment>
        if (!gl_FrontFacing) {
          metalnessFactor = 0.96;
        }`,
      );
  };
  mat.customProgramCacheKey = () => `baked-pack-foil-${maps.tier}`;
  return mat;
}

export type BakedPackInstance = {
  readonly group: THREE.Group;
  readonly bodyMesh: THREE.Mesh;
  readonly capGroup: THREE.Group;
  readonly capMesh: THREE.Mesh;
  readonly tearY: number;
  /** Physical progressive left-to-right tear (`0` = sealed, `1` = ripped off & mouth flared). */
  setOpenProgress(progress: number): void;
  dispose(): void;
};

/**
 * Instantiate one baked openable booster pack normalized to `PACK.width x PACK.height`,
 * dynamically skinned with `print` and backed by the shared `booster_openable.glb` + 2K maps.
 */
export async function createBakedPackInstance(
  print: PackPrint,
  options: {
    thickness?: PackThickness;
    anisotropy?: number;
    resolution?: 512 | 1024 | 2048;
    signal?: AbortSignal;
  } = {},
): Promise<BakedPackInstance> {
  const [templates, maps] = await Promise.all([
    loadBakedPackTemplates(),
    buildBakedPackMaps(print, {
      ...(options.anisotropy !== undefined
        ? { anisotropy: options.anisotropy }
        : {}),
      ...(options.resolution !== undefined
        ? { resolution: options.resolution }
        : {}),
      ...(options.signal ? { signal: options.signal } : {}),
    }),
  ]);

  const material = createBakedPackFoilMaterial(
    maps,
    templates.normalMap,
    templates.aoMap,
  );
  const tearY = TEAR_Y_LOCAL * NORMALIZE_SCALE;
  const zScale = THICKNESS_Z_SCALE[options.thickness ?? "standard"];

  const group = new THREE.Group();
  group.name = "baked-booster-pack";

  const bodyMesh = new THREE.Mesh(templates.bodyGeometry, material);
  bodyMesh.name = "BLB_Openable_Body";
  bodyMesh.scale.z = zScale;
  group.add(bodyMesh);

  const capGroup = new THREE.Group();
  capGroup.name = "BLB_Openable_TearCap_Pivot";
  capGroup.position.set(0, tearY, 0);
  const capMesh = new THREE.Mesh(templates.capGeometry, material);
  capMesh.name = "BLB_Openable_TearCap";
  capMesh.scale.z = zScale;
  capGroup.add(capMesh);
  group.add(capGroup);

  const setOpenProgress = (progress: number): void => {
    const t = Number.isFinite(progress)
      ? Math.max(0, Math.min(1, progress))
      : 0;
    // Progressive left-to-right tear: cap peels upward-right and lifts clear of the mouth
    const peel = Math.min(1, t / 0.65);
    const flight = Math.max(0, (t - 0.55) / 0.45);
    capGroup.position.set(
      peel * 0.22 + flight * 0.55,
      tearY + peel * 0.14 + flight * 0.34,
      peel * 0.08 + flight * 0.22,
    );
    capGroup.rotation.set(
      -peel * 0.24 - flight * 0.32,
      peel * 0.14,
      -peel * 0.36 - flight * 0.28,
    );
    // Subtle mouth flare in Z as the top unseals so cards glide straight up with zero clipping.
    bodyMesh.scale.z = zScale * (1 + peel * 0.28);
  };

  return {
    group,
    bodyMesh,
    capGroup,
    capMesh,
    tearY,
    setOpenProgress,
    dispose() {
      material.dispose();
      maps.dispose();
    },
  };
}
