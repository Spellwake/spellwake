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
 * Baked 3D Booster Display Box (`booster_box.glb`) loader, 4-panel dynamic
 * Scryfall runtime PBR skinner (Outer Lid, Upper Inner Marquee, Front/Back
 * Walls, 1.5:1 End Walls + sculpted Inner Packs), and physical lid + pack
 * extraction animation.
 */

export const BAKED_BOX_MODEL_URL = "/models/sealed/booster_box.glb";

const NATIVE_BOX_W = 0.21;
const NATIVE_BOX_H = 0.088;

let boxTemplatePromise: Promise<THREE.Group> | null = null;

function resolveAssetUrl(path: string): string {
  const base =
    typeof import.meta !== "undefined" &&
    typeof (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ===
      "string"
      ? (import.meta as { env: { BASE_URL: string } }).env.BASE_URL
      : "/";
  return `${base.replace(/\/$/, "")}/${path.replace(/^\//, "")}`;
}

/** Load and cache the shared `booster_box.glb` scene template. */
export function loadBakedBoxTemplate(): Promise<THREE.Group> {
  if (boxTemplatePromise) return boxTemplatePromise;
  boxTemplatePromise = (async () => {
    const loader = new GLTFLoader();
    const gltf = await loader.loadAsync(resolveAssetUrl(BAKED_BOX_MODEL_URL));
    gltf.scene.updateMatrixWorld(true);
    return gltf.scene;
  })().catch((err) => {
    boxTemplatePromise = null;
    throw err;
  });
  return boxTemplatePromise;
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

type PanelPbrMaps = {
  albedo: THREE.CanvasTexture;
  finish: THREE.CanvasTexture;
  bump: THREE.CanvasTexture;
  dispose: () => void;
};

type PanelKind = "outer_lid" | "inner_marquee" | "front_back" | "end_wall";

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

function paintBoxPanel(
  panelKind: PanelKind,
  width: number,
  height: number,
  skin: SealedProductSkin,
  artImg: ImageBitmap | HTMLImageElement | null,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): PanelPbrMaps {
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
    if (!ctx) throw new Error("2D canvas required for booster box panels.");
    return [c, ctx];
  };

  const [aCanvas, aCtx] = makeCanvas();
  const [fCanvas, fCtx] = makeCanvas();
  const [bCanvas, bCtx] = makeCanvas();

  // Base laminated display-board finish (G = roughness ~0.46, B = metalness ~0.10)
  const isFoil = skin.finish === "collector_foil";
  aCtx.fillStyle = rgbStr(primary);
  aCtx.fillRect(0, 0, width, height);
  fCtx.fillStyle = isFoil ? "rgb(180, 68, 170)" : "rgb(50, 122, 26)";
  fCtx.fillRect(0, 0, width, height);
  bCtx.fillStyle = "rgb(128, 128, 128)";
  bCtx.fillRect(0, 0, width, height);

  // Full-bleed center-cropped Scryfall key art
  if (artImg) {
    const aw = "naturalWidth" in artImg ? artImg.naturalWidth : artImg.width;
    const ah = "naturalHeight" in artImg ? artImg.naturalHeight : artImg.height;
    if (aw > 0 && ah > 0) {
      const scale = Math.max(width / aw, height / ah);
      const dw = aw * scale;
      const dh = ah * scale;
      aCtx.save();
      aCtx.filter =
        panelKind === "front_back" || panelKind === "end_wall"
          ? "brightness(0.42) contrast(1.08) saturate(0.88)"
          : "contrast(1.08) saturate(1.12)";
      aCtx.drawImage(artImg, (width - dw) / 2, (height - dh) / 2, dw, dh);
      aCtx.restore();
    }
  }

  // Tint wash on walls so typography is ultra-legible, directional scrim on lid/marquee
  if (panelKind === "front_back" || panelKind === "end_wall") {
    const wash = aCtx.createLinearGradient(0, 0, 0, height);
    wash.addColorStop(0, rgbStr(primary, 0.72));
    wash.addColorStop(0.5, rgbStr(primary, 0.56));
    wash.addColorStop(1, rgbStr(trim, 0.88));
    aCtx.fillStyle = wash;
    aCtx.fillRect(0, 0, width, height);
  } else if (panelKind === "inner_marquee") {
    // Upper-half scrim so header sits cleanly ABOVE the packed columns!
    const topScrim = aCtx.createLinearGradient(0, 0, 0, height * 0.58);
    topScrim.addColorStop(0, "rgba(8, 10, 15, 0.90)");
    topScrim.addColorStop(0.68, "rgba(8, 10, 15, 0.58)");
    topScrim.addColorStop(1, "rgba(8, 10, 15, 0)");
    aCtx.fillStyle = topScrim;
    aCtx.fillRect(0, 0, width, height * 0.58);
  } else {
    // Outer lid bottom scrim
    const botScrim = aCtx.createLinearGradient(0, height * 0.44, 0, height);
    botScrim.addColorStop(0, "rgba(8, 10, 15, 0)");
    botScrim.addColorStop(0.55, "rgba(8, 10, 15, 0.65)");
    botScrim.addColorStop(1, "rgba(8, 10, 15, 0.94)");
    aCtx.fillStyle = botScrim;
    aCtx.fillRect(0, height * 0.44, width, height * 0.56);
  }

  // Metallic accent frame / top-bottom trim bands
  const pad = Math.round(Math.min(width, height) * 0.032);
  const strokeW = Math.max(2, Math.round(width * 0.003));
  if (panelKind === "outer_lid" || panelKind === "inner_marquee") {
    aCtx.strokeStyle = rgbStr(accent, 0.92);
    aCtx.lineWidth = strokeW;
    aCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);
    fCtx.strokeStyle = "rgb(210, 45, 235)";
    fCtx.lineWidth = strokeW;
    fCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);
    bCtx.strokeStyle = "rgb(185, 185, 185)";
    bCtx.lineWidth = strokeW;
    bCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);

    // Subtle retail fold-back perforation on outer lid
    if (panelKind === "outer_lid") {
      const tearY = Math.round(height * 0.18);
      aCtx.strokeStyle = "rgba(15, 16, 20, 0.55)";
      aCtx.lineWidth = Math.max(1.5, width * 0.0018);
      aCtx.setLineDash([Math.round(width * 0.009), Math.round(width * 0.008)]);
      aCtx.beginPath();
      aCtx.moveTo(pad + 8, tearY);
      aCtx.lineTo(width - pad - 8, tearY);
      aCtx.stroke();
      aCtx.setLineDash([]);
    }
  } else {
    const barH = Math.max(3, Math.round(height * 0.018));
    for (const yBar of [Math.round(height * 0.045), Math.round(height * 0.935)]) {
      aCtx.fillStyle = rgbStr(accent, 0.92);
      aCtx.fillRect(0, yBar, width, barH);
      fCtx.fillStyle = "rgb(210, 44, 240)";
      fCtx.fillRect(0, yBar, width, barH);
    }
  }

  // Layout anchors per panel kind
  const cx = width / 2;
  const symSize =
    panelKind === "front_back"
      ? Math.round(height * 0.24)
      : panelKind === "end_wall"
        ? Math.round(height * 0.22)
        : Math.round(height * 0.16);
  const symTop =
    panelKind === "inner_marquee"
      ? Math.round(height * 0.14)
      : panelKind === "outer_lid"
        ? Math.round(height * 0.5)
        : Math.round(height * 0.14);

  // Debossed hot-foil Scryfall set symbol (no circle medallion!)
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

  // Bold high-contrast embossed set title
  const rawTitle = skin.title.trim().toUpperCase();
  const displayName =
    rawTitle.length <= 20 ? rawTitle : rawTitle.split(":")[0]!.trim();
  const baseTitlePx =
    panelKind === "front_back"
      ? Math.round(height * 0.21)
      : panelKind === "end_wall"
        ? Math.round(height * 0.155)
        : Math.round(height * 0.095);
  let titlePx = baseTitlePx;
  aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  const maxTitleW = width * 0.84;
  while (titlePx > 18 && aCtx.measureText(displayName).width > maxTitleW) {
    titlePx = Math.round(titlePx * 0.9);
    aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  }
  const titleY = symTop + symSize + Math.round(height * 0.045);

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

  // Dark pill plate behind product line + pack count ("PLAY BOOSTER DISPLAY · 36 PACKS")
  const packCount = skin.packCount ?? 36;
  const prodLabel =
    skin.packTier === "collector"
      ? "COLLECTOR BOOSTER DISPLAY"
      : skin.packTier === "set"
        ? "SET BOOSTER DISPLAY"
        : skin.packTier === "draft"
          ? "DRAFT BOOSTER DISPLAY"
          : "PLAY BOOSTER DISPLAY";
  const subTxt =
    panelKind === "end_wall"
      ? `${packCount} PACKS`
      : `${prodLabel}  ·  ${packCount} PACKS`;

  const subPx = Math.max(14, Math.round(titlePx * 0.38));
  aCtx.font = `700 ${subPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  const subW = aCtx.measureText(subTxt).width;
  const pillPadX = Math.round(subPx * 0.85);
  const pillH = Math.round(subPx * 1.72);
  const pillW = Math.min(width * 0.88, subW + pillPadX * 2);
  const pillX = cx - pillW / 2;
  const pillY = titleY + titlePx + Math.round(height * 0.045);

  aCtx.beginPath();
  aCtx.roundRect(pillX, pillY, pillW, pillH, Math.round(pillH * 0.48));
  aCtx.fillStyle = "rgba(8, 10, 16, 0.90)";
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

function makePanelMaterial(
  maps: PanelPbrMaps,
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
    clearcoat: isFoil ? 0.65 : 0.28,
    clearcoatRoughness: isFoil ? 0.18 : 0.28,
    iridescence: isFoil ? 0.72 : 0.14,
    iridescenceIOR: 1.38,
    envMapIntensity: 1.15,
  });
}

export type BakedBoxInstance = {
  readonly group: THREE.Group;
  setOpenProgress(progress: number): void;
  dispose(): void;
};

/**
 * Instantiate the baked articulated `booster_box.glb` display box, dynamically
 * skinned from `skin` across all 4 box panel aspects plus the 18 inner packs.
 */
export async function createBakedBoxInstance(
  skin: SealedProductSkin,
): Promise<BakedBoxInstance> {
  const count = skin.packCount ?? 36;
  const targetWidth =
    count <= 4 ? 1.54 : count <= 12 ? 1.48 : count >= 45 ? 2.08 : 1.82;
  const uniformScale = targetWidth / NATIVE_BOX_W;
  const isFoil = skin.finish === "collector_foil";
  const tier: PackTier =
    skin.packTier ?? (isFoil ? "collector" : "play");

  const [template, packTemplates, artImg, symbolImg, innerPackMaps] =
    await Promise.all([
      loadBakedBoxTemplate(),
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

  const lidMaps = paintBoxPanel("outer_lid", 1024, 640, skin, artImg, symbolImg);
  const marqueeMaps = paintBoxPanel(
    "inner_marquee",
    1024,
    640,
    skin,
    artImg,
    symbolImg,
  );
  const sideMaps = paintBoxPanel(
    "front_back",
    1024,
    430,
    skin,
    artImg,
    symbolImg,
  );
  const endMaps = paintBoxPanel("end_wall", 768, 512, skin, artImg, symbolImg);

  if (artImg && "close" in artImg) artImg.close();
  if (symbolImg && "close" in symbolImg) symbolImg.close();

  const lidMat = makePanelMaterial(lidMaps, isFoil);
  const marqueeMat = makePanelMaterial(marqueeMaps, isFoil);
  const sideMat = makePanelMaterial(sideMaps, isFoil);
  const endMat = makePanelMaterial(endMaps, isFoil);
  const innerMat = new THREE.MeshPhysicalMaterial({
    color: skin.trimColor,
    metalness: 0.08,
    roughness: 0.84,
    envMapIntensity: 0.7,
  });
  const lidEdgeMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.8,
    roughness: 0.26,
    clearcoat: 0.45,
    envMapIntensity: 1.3,
  });
  const innerPackMat = createBakedPackFoilMaterial(
    innerPackMaps,
    packTemplates.normalMap,
    packTemplates.aoMap,
  );

  const cloned = template.clone(true);
  const group = new THREE.Group();
  group.name = "baked-booster-box";
  cloned.scale.setScalar(uniformScale);
  cloned.position.set(0, (-NATIVE_BOX_H / 2) * uniformScale, 0);
  group.add(cloned);

  let lidPivot: THREE.Object3D | null = null;
  const heroPacks: Array<{
    node: THREE.Object3D;
    basePos: THREE.Vector3;
    baseRot: THREE.Euler;
    rowIndex: number;
    colSign: number;
  }> = [];

  const mapMaterialByName = (rawName: string): THREE.Material => {
    const n = rawName.toLowerCase();
    if (n.includes("boxmarquee")) return marqueeMat;
    if (n.includes("boxlidedge")) return lidEdgeMat;
    if (n.includes("boxlid")) return lidMat;
    if (n.includes("boxside")) return sideMat;
    if (n.includes("boxend")) return endMat;
    if (n.includes("innerpack")) return innerPackMat;
    return innerMat;
  };

  cloned.traverse((node) => {
    if (node.name.toLowerCase().includes("boxlidpivot")) {
      lidPivot = node;
    }
    if (node.name.startsWith("InnerPack_")) {
      // Name format: InnerPack_blb_-0.05_0 .. InnerPack_blb_0.05_8
      const parts = node.name.split("_");
      const rowIndex = Number.parseInt(parts[parts.length - 1] ?? "9", 10);
      const colSign = node.position.x < 0 ? -1 : 1;
      if (Number.isFinite(rowIndex) && rowIndex <= 2) {
        heroPacks.push({
          node,
          basePos: node.position.clone(),
          baseRot: node.rotation.clone(),
          rowIndex,
          colSign,
        });
      }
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
    // 1. Flip flush retail lid cleanly upright to display the upper marquee
    const lidT = Math.min(1, t / 0.55);
    const lidEased = 1 - Math.pow(1 - lidT, 3);
    if (lidPivot) {
      lidPivot.rotation.x = -lidEased * 1.72;
    }
    // 2. Hero front packs rise cleanly straight UP out of the open columns before fanning forward
    const extractT = Math.max(0, (t - 0.35) / 0.65);
    const rise = Math.min(1, extractT / 0.68);
    const fan = Math.max(0, (extractT - 0.55) / 0.45);
    const riseEased = 1 - Math.pow(1 - rise, 3);
    const fanEased = 1 - Math.pow(1 - fan, 2);

    for (const hp of heroPacks) {
      const rowFactor = hp.rowIndex === 0 ? 1.0 : hp.rowIndex === 1 ? 0.58 : 0.28;
      hp.node.position.set(
        hp.basePos.x + hp.colSign * fanEased * 0.008 * rowFactor,
        hp.basePos.y + riseEased * 0.068 * rowFactor,
        hp.basePos.z + fanEased * 0.018 * rowFactor,
      );
      hp.node.rotation.set(
        hp.baseRot.x + fanEased * 0.14 * rowFactor,
        hp.baseRot.y - hp.colSign * fanEased * 0.12 * rowFactor,
        hp.baseRot.z,
      );
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      lidMaps.dispose();
      marqueeMaps.dispose();
      sideMaps.dispose();
      endMaps.dispose();
      innerPackMaps.dispose();
      lidMat.dispose();
      marqueeMat.dispose();
      sideMat.dispose();
      endMat.dispose();
      innerMat.dispose();
      lidEdgeMat.dispose();
      innerPackMat.dispose();
    },
  };
}
