import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import {
  buildBakedPackMaps,
  createBakedPackFoilMaterial,
  loadBakedPackTemplates,
  type PackTier,
} from "@spellwake/booster-pack/three";
import type { SealedProductSkin } from "./product-spec";

/**
 * Baked 3D Bundle / Fat Pack (`bundle_box.glb`) loader, dynamic Scryfall
 * runtime PBR skinner (outer full-bleed slipcase, dark satin foil-stamped
 * inner Collector Storage Box, 9 sculpted foil packs, land brick, and
 * standard glossy black Spindown D20), and physical 3-stage unboxing motion.
 */

export const BAKED_BUNDLE_MODEL_URL = "/models/sealed/bundle_box.glb";

const NATIVE_BUNDLE_W = 0.186;
const NATIVE_BUNDLE_H = 0.103;
const TARGET_BUNDLE_W = 1.62;

let bundleTemplatePromise: Promise<THREE.Group> | null = null;

function resolveAssetUrl(path: string): string {
  const base =
    typeof import.meta !== "undefined" &&
    typeof (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ===
      "string"
      ? (import.meta as { env: { BASE_URL: string } }).env.BASE_URL
      : "/";
  return `${base.replace(/\/$/, "")}/${path.replace(/^\//, "")}`;
}

/** Load and cache the shared `bundle_box.glb` scene template. */
export function loadBakedBundleTemplate(): Promise<THREE.Group> {
  if (bundleTemplatePromise) return bundleTemplatePromise;
  bundleTemplatePromise = (async () => {
    const loader = new GLTFLoader();
    const gltf = await loader.loadAsync(
      resolveAssetUrl(BAKED_BUNDLE_MODEL_URL),
    );
    gltf.scene.updateMatrixWorld(true);
    return gltf.scene;
  })().catch((err) => {
    bundleTemplatePromise = null;
    throw err;
  });
  return bundleTemplatePromise;
}

function intToRgb(hex: number): [number, number, number] {
  return [(hex >> 16) & 255, (hex >> 8) & 255, hex & 255];
}

function hexCss(hex: number): string {
  return `#${hex.toString(16).padStart(6, "0")}`;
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

async function fetchImageCors(
  url: string | null | undefined,
): Promise<ImageBitmap | HTMLImageElement | null> {
  if (!url) return null;
  try {
    const res = await fetch(url, { mode: "cors", credentials: "omit" });
    if (!res.ok) return null;
    const blob = await res.blob();
    if (typeof createImageBitmap === "function") {
      try {
        return await createImageBitmap(blob);
      } catch {
        // Fallback for SVG blobs.
      }
    }
    const objectUrl = URL.createObjectURL(blob);
    try {
      return await new Promise<HTMLImageElement | null>((resolve) => {
        const img = new Image();
        img.onload = () => resolve(img);
        img.onerror = () => resolve(null);
        img.src = objectUrl;
      });
    } finally {
      URL.revokeObjectURL(objectUrl);
    }
  } catch {
    return null;
  }
}

function renderTintedSymbol(
  symbolImg: ImageBitmap | HTMLImageElement | null,
  size: number,
  color: string,
): HTMLCanvasElement | null {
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
}

type BundlePanelMaps = {
  albedo: THREE.CanvasTexture;
  finish: THREE.CanvasTexture;
  bump: THREE.CanvasTexture;
  dispose: () => void;
};

type BundlePanelKind = "slipcase" | "inner_board" | "end_wall";

function paintBundlePanel(
  panelKind: BundlePanelKind,
  width: number,
  height: number,
  skin: SealedProductSkin,
  artImg: ImageBitmap | HTMLImageElement | null,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): BundlePanelMaps {
  const primary = intToRgb(skin.primaryColor);
  const accent = intToRgb(skin.accentColor);
  const trim = intToRgb(skin.trimColor);
  const foilSym = mixRgb(accent, [255, 255, 255], 0.34);
  const brightAccent = mixRgb(accent, [255, 255, 255], 0.36);

  const makeCanvas = (): [HTMLCanvasElement, CanvasRenderingContext2D] => {
    const c = document.createElement("canvas");
    c.width = width;
    c.height = height;
    const ctx = c.getContext("2d");
    if (!ctx) throw new Error("2D canvas required for bundle box textures.");
    return [c, ctx];
  };

  const [aCanvas, aCtx] = makeCanvas();
  const [fCanvas, fCtx] = makeCanvas();
  const [bCanvas, bCtx] = makeCanvas();

  const isFoil = skin.finish === "collector_foil";
  aCtx.fillStyle = rgbStr(panelKind === "slipcase" ? primary : trim);
  aCtx.fillRect(0, 0, width, height);
  fCtx.fillStyle =
    panelKind === "slipcase"
      ? isFoil
        ? "rgb(180, 62, 165)"
        : "rgb(60, 110, 32)"
      : "rgb(40, 138, 24)";
  fCtx.fillRect(0, 0, width, height);
  bCtx.fillStyle = "rgb(128, 128, 128)";
  bCtx.fillRect(0, 0, width, height);

  if (artImg) {
    const aw = "naturalWidth" in artImg ? artImg.naturalWidth : artImg.width;
    const ah = "naturalHeight" in artImg ? artImg.naturalHeight : artImg.height;
    if (aw > 0 && ah > 0) {
      const scale = Math.max(width / aw, height / ah);
      const dw = aw * scale;
      const dh = ah * scale;
      aCtx.save();
      aCtx.filter =
        panelKind === "slipcase"
          ? "contrast(1.1) saturate(1.14)"
          : "brightness(0.32) contrast(1.06) saturate(0.76)";
      aCtx.drawImage(artImg, (width - dw) / 2, (height - dh) / 2, dw, dh);
      aCtx.restore();
    }
  }

  if (panelKind === "slipcase") {
    const botScrim = aCtx.createLinearGradient(0, height * 0.42, 0, height);
    botScrim.addColorStop(0, "rgba(8, 10, 15, 0)");
    botScrim.addColorStop(0.55, "rgba(8, 10, 15, 0.64)");
    botScrim.addColorStop(1, "rgba(8, 10, 15, 0.94)");
    aCtx.fillStyle = botScrim;
    aCtx.fillRect(0, height * 0.42, width, height * 0.58);
  } else {
    const wash = aCtx.createLinearGradient(0, 0, 0, height);
    wash.addColorStop(0, rgbStr(primary, 0.72));
    wash.addColorStop(0.5, rgbStr(primary, 0.62));
    wash.addColorStop(1, rgbStr(trim, 0.92));
    aCtx.fillStyle = wash;
    aCtx.fillRect(0, 0, width, height);
  }

  // Metallic accent inset border
  const pad = Math.round(Math.min(width, height) * 0.042);
  const strokeW = Math.max(2, Math.round(width * 0.0032));
  aCtx.strokeStyle = rgbStr(accent, 0.9);
  aCtx.lineWidth = strokeW;
  aCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);
  fCtx.strokeStyle = "rgb(210, 44, 240)";
  fCtx.lineWidth = strokeW;
  fCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);
  bCtx.strokeStyle = "rgb(185, 185, 185)";
  bCtx.lineWidth = strokeW;
  bCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);

  const cx = width / 2;
  const symSize =
    panelKind === "end_wall"
      ? Math.round(height * 0.24)
      : Math.round(height * 0.2);
  const symTop =
    panelKind === "slipcase"
      ? Math.round(height * 0.48)
      : Math.round(height * 0.18);

  // Debossed hot-foil Scryfall set symbol (no circle medallion)
  if (symbolImg) {
    const sx = Math.round(cx - symSize / 2);
    const darkM = renderTintedSymbol(symbolImg, symSize, "rgba(0, 0, 0, 0.72)");
    const foilM = renderTintedSymbol(symbolImg, symSize, rgbStr(foilSym));
    const finM = renderTintedSymbol(symbolImg, symSize, "rgb(220, 32, 245)");
    const bumpM = renderTintedSymbol(symbolImg, symSize, "rgb(24, 24, 24)");
    if (darkM) {
      aCtx.save();
      aCtx.filter = "blur(3px)";
      aCtx.drawImage(darkM, sx + 2, symTop + 3);
      aCtx.restore();
    }
    if (foilM) aCtx.drawImage(foilM, sx, symTop);
    if (finM) fCtx.drawImage(finM, sx, symTop);
    if (bumpM) {
      bCtx.save();
      bCtx.filter = "blur(2px)";
      bCtx.drawImage(bumpM, sx, symTop);
      bCtx.restore();
    }
  }

  // Bold embossed set title
  const rawTitle = skin.title.trim().toUpperCase();
  const displayName =
    rawTitle.length <= 20 ? rawTitle : rawTitle.split(":")[0]!.trim();
  let titlePx =
    panelKind === "end_wall"
      ? Math.round(height * 0.145)
      : Math.round(height * 0.155);
  aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  const maxTitleW = width * 0.84;
  while (titlePx > 18 && aCtx.measureText(displayName).width > maxTitleW) {
    titlePx = Math.round(titlePx * 0.9);
    aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  }
  const titleY = symTop + symSize + Math.round(height * 0.04);

  aCtx.textAlign = "center";
  aCtx.textBaseline = "top";
  aCtx.lineJoin = "round";
  aCtx.lineWidth = Math.max(2, titlePx * 0.11);
  aCtx.strokeStyle = "rgba(4, 6, 10, 0.94)";
  aCtx.strokeText(displayName, cx + 2, titleY + 3);
  aCtx.lineWidth = Math.max(1.5, titlePx * 0.055);
  aCtx.strokeStyle = "rgba(10, 12, 18, 0.96)";
  aCtx.strokeText(displayName, cx, titleY);
  aCtx.fillStyle = "rgb(252, 248, 240)";
  aCtx.fillText(displayName, cx, titleY);

  fCtx.font = aCtx.font;
  fCtx.textAlign = "center";
  fCtx.textBaseline = "top";
  fCtx.fillStyle = "rgb(190, 46, 215)";
  fCtx.fillText(displayName, cx, titleY);

  bCtx.font = aCtx.font;
  bCtx.textAlign = "center";
  bCtx.textBaseline = "top";
  bCtx.fillStyle = "rgb(210, 210, 210)";
  bCtx.fillText(displayName, cx, titleY);

  // Dark pill badge
  const packCount = skin.packCount ?? 9;
  const subTxt =
    panelKind === "slipcase"
      ? (skin.contentsLineOverride ??
          `BUNDLE  ·  ${packCount} PLAY BOOSTERS  ·  30 LANDS  ·  SPINDOWN D20`)
          .trim()
          .toUpperCase()
      : panelKind === "inner_board"
        ? "BUNDLE  ·  COLLECTOR STORAGE BOX"
        : `BUNDLE  ·  ${packCount} PACKS`;

  let subPx = Math.max(13, Math.round(titlePx * 0.34));
  aCtx.font = `700 ${subPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  while (subPx > 12 && aCtx.measureText(subTxt).width > width * 0.8) {
    subPx -= 1;
    aCtx.font = `700 ${subPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  }
  const subW = aCtx.measureText(subTxt).width;
  const pillPadX = Math.round(subPx * 0.9);
  const pillH = Math.round(subPx * 1.78);
  const pillW = Math.min(width * 0.88, subW + pillPadX * 2);
  const pillX = cx - pillW / 2;
  const pillY = titleY + titlePx + Math.round(height * 0.04);

  aCtx.beginPath();
  aCtx.roundRect(pillX, pillY, pillW, pillH, Math.round(pillH * 0.48));
  aCtx.fillStyle = "rgba(8, 10, 16, 0.92)";
  aCtx.fill();
  aCtx.lineWidth = Math.max(1.5, Math.round(width * 0.0022));
  aCtx.strokeStyle = rgbStr(accent, 0.92);
  aCtx.stroke();

  aCtx.textAlign = "center";
  aCtx.textBaseline = "middle";
  aCtx.fillStyle = rgbStr(brightAccent);
  aCtx.fillText(subTxt, cx, pillY + pillH / 2 + 1);

  const albedo = new THREE.CanvasTexture(aCanvas);
  albedo.flipY = false;
  albedo.colorSpace = THREE.SRGBColorSpace;
  albedo.anisotropy = 4;
  albedo.needsUpdate = true;

  const finish = new THREE.CanvasTexture(fCanvas);
  finish.flipY = false;
  finish.colorSpace = THREE.NoColorSpace;
  finish.anisotropy = 4;
  finish.needsUpdate = true;

  const bump = new THREE.CanvasTexture(bCanvas);
  bump.flipY = false;
  bump.colorSpace = THREE.NoColorSpace;
  bump.anisotropy = 4;
  bump.needsUpdate = true;

  return {
    albedo,
    finish,
    bump,
    dispose() {
      albedo.dispose();
      finish.dispose();
      bump.dispose();
    },
  };
}

function makeBoardMaterial(
  maps: BundlePanelMaps,
  isFoil: boolean,
): THREE.MeshPhysicalMaterial {
  return new THREE.MeshPhysicalMaterial({
    map: maps.albedo,
    roughnessMap: maps.finish,
    metalnessMap: maps.finish,
    iridescenceMap: maps.finish,
    bumpMap: maps.bump,
    bumpScale: 0.0035,
    roughness: 1,
    metalness: 1,
    clearcoat: isFoil ? 0.6 : 0.26,
    clearcoatRoughness: 0.24,
    iridescence: isFoil ? 0.65 : 0.12,
    iridescenceIOR: 1.38,
    envMapIntensity: 1.15,
  });
}

export type BakedBundleInstance = {
  readonly group: THREE.Group;
  setOpenProgress(progress: number): void;
  dispose(): void;
};

/**
 * Instantiate the baked articulated `bundle_box.glb` (Slipcase + InnerBase +
 * InnerLid + 9 sculpted foil packs + land brick + standard glossy black D20).
 */
export async function createBakedBundleInstance(
  skin: SealedProductSkin,
): Promise<BakedBundleInstance> {
  const uniformScale = TARGET_BUNDLE_W / NATIVE_BUNDLE_W;
  const isFoil = skin.finish === "collector_foil";
  const tier: PackTier = skin.packTier ?? (isFoil ? "collector" : "play");

  const [template, packTemplates, artImg, symbolImg, innerPackMaps] =
    await Promise.all([
      loadBakedBundleTemplate(),
      loadBakedPackTemplates(),
      fetchImageCors(skin.artUrl ?? null),
      fetchImageCors(skin.symbolUrl ?? null),
      buildBakedPackMaps(
        {
          setName: skin.title,
          kind:
            tier === "collector"
              ? "Collector Booster"
              : tier === "set"
                ? "Set Booster"
                : tier === "draft"
                  ? "Draft Booster"
                  : "Play Booster",
          tier,
          palette: {
            hue: hexCss(skin.primaryColor),
            deep: hexCss(skin.trimColor),
            glow: `${hexCss(skin.accentColor)}90`,
          },
          symbolUrl: skin.symbolUrl ?? null,
          artUrl: skin.artUrl ?? null,
          serif: 'Georgia, "Times New Roman", serif',
        },
        { anisotropy: 4, resolution: 1024 },
      ),
    ]);

  const slipMaps = paintBundlePanel(
    "slipcase",
    1024,
    576,
    skin,
    artImg,
    symbolImg,
  );
  const boardMaps = paintBundlePanel(
    "inner_board",
    1024,
    576,
    skin,
    artImg,
    symbolImg,
  );
  const endMaps = paintBundlePanel(
    "end_wall",
    640,
    576,
    skin,
    artImg,
    symbolImg,
  );

  if (artImg && "close" in artImg) artImg.close();
  if (symbolImg && "close" in symbolImg) symbolImg.close();

  const slipMat = makeBoardMaterial(slipMaps, isFoil);
  const boardMat = makeBoardMaterial(boardMaps, isFoil);
  const endMat = makeBoardMaterial(endMaps, isFoil);
  const darkPrimary = mixRgb(intToRgb(skin.primaryColor), [10, 12, 16], 0.68);
  const darkInteriorMat = new THREE.MeshPhysicalMaterial({
    color: new THREE.Color(
      darkPrimary[0] / 255,
      darkPrimary[1] / 255,
      darkPrimary[2] / 255,
    ),
    metalness: 0.05,
    roughness: 0.88,
    envMapIntensity: 0.45,
  });
  const lidSkirtRgb = mixRgb(intToRgb(skin.primaryColor), [14, 16, 22], 0.48);
  const lidSkirtMat = new THREE.MeshPhysicalMaterial({
    color: new THREE.Color(
      lidSkirtRgb[0] / 255,
      lidSkirtRgb[1] / 255,
      lidSkirtRgb[2] / 255,
    ),
    metalness: 0.14,
    roughness: 0.42,
    clearcoat: 0.25,
    clearcoatRoughness: 0.35,
    envMapIntensity: 0.9,
  });
  const accentMetalMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.84,
    roughness: 0.24,
    clearcoat: 0.5,
    envMapIntensity: 1.35,
  });
  // Standard glossy black D20 shared by every Spellwake account (no per-set custom die).
  const standardBlackD20Mat = new THREE.MeshPhysicalMaterial({
    color: 0x101319,
    metalness: 0.28,
    roughness: 0.14,
    clearcoat: 1.0,
    clearcoatRoughness: 0.05,
    envMapIntensity: 1.65,
  });
  const innerPackMat = createBakedPackFoilMaterial(
    innerPackMaps,
    packTemplates.normalMap,
    packTemplates.aoMap,
  );

  const cloned = template.clone(true);
  const group = new THREE.Group();
  group.name = "baked-bundle-box";
  cloned.scale.setScalar(uniformScale);
  cloned.position.set(0, (-NATIVE_BUNDLE_H / 2) * uniformScale, 0);
  group.add(cloned);

  let slipcase: THREE.Object3D | null = null;
  let innerLid: THREE.Object3D | null = null;
  let d20Node: THREE.Object3D | null = null;
  let d20BasePos = new THREE.Vector3();
  const packNodes: Array<{
    node: THREE.Object3D;
    basePos: THREE.Vector3;
    baseRot: THREE.Euler;
    index: number;
  }> = [];

  const mapMaterialByName = (rawName: string): THREE.Material => {
    const n = rawName.toLowerCase();
    if (n.includes("bundleslip")) return slipMat;
    if (n.includes("bundleinner")) return boardMat;
    if (n.includes("bundledarkboard")) return darkInteriorMat;
    if (n.includes("bundleend")) return endMat;
    if (n.includes("bundlepack")) return innerPackMat;
    if (n.includes("blackd20") || n.includes("spindown"))
      return standardBlackD20Mat;
    if (n.includes("accentmetal")) return accentMetalMat;
    if (n.includes("trimedge")) return lidSkirtMat;
    return darkInteriorMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.startsWith("slipcase_")) slipcase = node;
    else if (lower.startsWith("innerlid_")) innerLid = node;
    else if (lower.startsWith("spindownd20_")) {
      d20Node = node;
      d20BasePos = node.position.clone();
    } else if (lower.startsWith("bundlepack_")) {
      const parts = node.name.split("_");
      const idx = Number.parseInt(parts[parts.length - 1] ?? "0", 10);
      packNodes.push({
        node,
        basePos: node.position.clone(),
        baseRot: node.rotation.clone(),
        index: Number.isFinite(idx) ? idx : 0,
      });
    }
    if (node instanceof THREE.Mesh) {
      if (Array.isArray(node.material)) {
        node.material = node.material.map((m) =>
          mapMaterialByName(m?.name ?? ""),
        );
      } else {
        node.material = mapMaterialByName(node.material?.name ?? "");
      }
    }
  });

  const setOpenProgress = (progress: number): void => {
    const t = Number.isFinite(progress)
      ? Math.max(0, Math.min(1, progress))
      : 0;
    // Stage 1 (0..0.42): Outer slipcase slides cleanly off to +X
    const slipT = Math.min(1, t / 0.42);
    const slipEased = 1 - Math.pow(1 - slipT, 3);
    if (slipcase) {
      slipcase.position.x = slipEased * 0.21;
    }
    // Stage 2 (0.34..0.74): Telescoping collector lid lifts straight up & rests cleanly behind
    const lidT = Math.max(0, Math.min(1, (t - 0.34) / 0.4));
    const lidLift = Math.min(1, lidT / 0.55);
    const lidBack = Math.max(0, (lidT - 0.45) / 0.55);
    if (innerLid) {
      innerLid.position.set(
        0,
        (1 - Math.pow(1 - lidLift, 3)) * 0.088 - lidBack * 0.056,
        -lidBack * 0.118,
      );
      innerLid.rotation.x = -lidBack * 0.22;
    }
    // Stage 3 (0.62..1.0): 9 foil packs & standard glossy black D20 rise & fan subtly
    const revealT = Math.max(0, (t - 0.62) / 0.38);
    const revealEased = 1 - Math.pow(1 - revealT, 3);
    for (const p of packNodes) {
      const stagger = Math.max(0, Math.min(1, revealEased * 1.25 - p.index * 0.03));
      p.node.position.set(
        p.basePos.x,
        p.basePos.y + stagger * 0.038,
        p.basePos.z,
      );
      p.node.rotation.set(
        p.baseRot.x,
        p.baseRot.y,
        p.baseRot.z - (p.index - 4) * 0.015 * stagger,
      );
    }
    if (d20Node) {
      d20Node.position.set(
        d20BasePos.x,
        d20BasePos.y + revealEased * 0.082,
        d20BasePos.z,
      );
      d20Node.rotation.y = revealEased * 1.1;
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      slipMaps.dispose();
      boardMaps.dispose();
      endMaps.dispose();
      innerPackMaps.dispose();
      slipMat.dispose();
      boardMat.dispose();
      endMat.dispose();
      darkInteriorMat.dispose();
      lidSkirtMat.dispose();
      accentMetalMat.dispose();
      standardBlackD20Mat.dispose();
      innerPackMat.dispose();
    },
  };
}
