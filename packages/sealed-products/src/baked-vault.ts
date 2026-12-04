import * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import {
  buildBakedPackMaps,
  createBakedPackFoilMaterial,
  loadBakedPackTemplates,
} from "@spellwake/booster-pack/three";
import type { SealedProductSkin } from "./product-spec";

/**
 * Baked 3D Collector Vault / Gift Bundle / Anthology Box (`collector_vault_box.glb`)
 * loader, dynamic Scryfall runtime PBR skinner (outer collector foil lid, upper-half
 * inner marquee, front/back/end walls, brushed metallic corner guards & magnetic
 * clasp, plush velvet bed, 4 Collector Boosters, Foil Promo card, and shared standard
 * glossy black Spindown D20), and smooth calm clamshell opening motion (zero wiggle).
 */

export const BAKED_VAULT_MODEL_URL = "/models/sealed/collector_vault_box.glb";

const NATIVE_VAULT_W = 0.196;
const NATIVE_VAULT_H = 0.088;
const TARGET_VAULT_W = 1.84;

let vaultTemplatePromise: Promise<THREE.Group> | null = null;

function resolveAssetUrl(path: string): string {
  const base =
    typeof import.meta !== "undefined" &&
    typeof (import.meta as { env?: { BASE_URL?: string } }).env?.BASE_URL ===
      "string"
      ? (import.meta as { env: { BASE_URL: string } }).env.BASE_URL
      : "/";
  return `${base.replace(/\/$/, "")}/${path.replace(/^\//, "")}`;
}

/** Load and cache the shared `collector_vault_box.glb` scene template. */
export function loadBakedVaultTemplate(): Promise<THREE.Group> {
  if (vaultTemplatePromise) return vaultTemplatePromise;
  vaultTemplatePromise = (async () => {
    const loader = new GLTFLoader();
    const gltf = await loader.loadAsync(resolveAssetUrl(BAKED_VAULT_MODEL_URL));
    gltf.scene.updateMatrixWorld(true);
    return gltf.scene;
  })().catch((err) => {
    vaultTemplatePromise = null;
    throw err;
  });
  return vaultTemplatePromise;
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

function drawCoverImage(
  ctx: CanvasRenderingContext2D,
  img: ImageBitmap | HTMLImageElement,
  dx: number,
  dy: number,
  dw: number,
  dh: number,
): void {
  const sw = "naturalWidth" in img ? img.naturalWidth : img.width;
  const sh = "naturalHeight" in img ? img.naturalHeight : img.height;
  if (sw <= 0 || sh <= 0) return;
  const targetAr = dw / dh;
  const srcAr = sw / sh;
  let sx = 0;
  let sy = 0;
  let cw = sw;
  let ch = sh;
  if (srcAr > targetAr) {
    cw = sh * targetAr;
    sx = (sw - cw) / 2;
  } else {
    ch = sw / targetAr;
    sy = (sh - ch) / 2;
  }
  ctx.drawImage(img, sx, sy, cw, ch, dx, dy, dw, dh);
}

interface VaultPanelTextures {
  albedo: THREE.CanvasTexture;
  roughness: THREE.CanvasTexture;
  metalness: THREE.CanvasTexture;
  bump: THREE.CanvasTexture;
  dispose: () => void;
}

function makeCanvasTexture(
  canvas: HTMLCanvasElement,
  srgb: boolean,
): THREE.CanvasTexture {
  const tex = new THREE.CanvasTexture(canvas);
  tex.flipY = false;
  tex.colorSpace = srgb ? THREE.SRGBColorSpace : THREE.NoColorSpace;
  tex.anisotropy = 4;
  tex.wrapS = THREE.ClampToEdgeWrapping;
  tex.wrapT = THREE.ClampToEdgeWrapping;
  tex.needsUpdate = true;
  return tex;
}

function paintVaultPanel(
  panelKind: "lid" | "marquee" | "front" | "end",
  width: number,
  height: number,
  skin: SealedProductSkin,
  artImg: ImageBitmap | HTMLImageElement | null,
  symbolImg: ImageBitmap | HTMLImageElement | null,
): VaultPanelTextures {
  const primary = intToRgb(skin.primaryColor);
  const accent = intToRgb(skin.accentColor);
  const trim = intToRgb(skin.trimColor);
  const foilTint = mixRgb(accent, [255, 250, 236], 0.34);

  const albedoC = document.createElement("canvas");
  albedoC.width = width;
  albedoC.height = height;
  const aCtx = albedoC.getContext("2d")!;

  const roughC = document.createElement("canvas");
  roughC.width = width;
  roughC.height = height;
  const rCtx = roughC.getContext("2d")!;

  const metalC = document.createElement("canvas");
  metalC.width = width;
  metalC.height = height;
  const mCtx = metalC.getContext("2d")!;

  const bumpC = document.createElement("canvas");
  bumpC.width = width;
  bumpC.height = height;
  const bCtx = bumpC.getContext("2d")!;

  rCtx.fillStyle = "rgb(112, 112, 112)";
  rCtx.fillRect(0, 0, width, height);
  mCtx.fillStyle = "rgb(38, 38, 38)";
  mCtx.fillRect(0, 0, width, height);
  bCtx.fillStyle = "rgb(128, 128, 128)";
  bCtx.fillRect(0, 0, width, height);

  const bgGrad = aCtx.createLinearGradient(0, 0, 0, height);
  bgGrad.addColorStop(0, rgbStr(mixRgb(primary, trim, 0.2)));
  bgGrad.addColorStop(1, rgbStr(mixRgb(trim, [8, 10, 14], 0.55)));
  aCtx.fillStyle = bgGrad;
  aCtx.fillRect(0, 0, width, height);

  if (artImg) {
    drawCoverImage(aCtx, artImg, 0, 0, width, height);
  }
  aCtx.fillStyle = rgbStr(primary, 0.28);
  aCtx.fillRect(0, 0, width, height);

  if (panelKind === "marquee") {
    const topScrim = aCtx.createLinearGradient(0, 0, 0, height * 0.62);
    topScrim.addColorStop(0, "rgba(8, 10, 15, 0.9)");
    topScrim.addColorStop(0.65, "rgba(8, 10, 15, 0.56)");
    topScrim.addColorStop(1, "rgba(8, 10, 15, 0)");
    aCtx.fillStyle = topScrim;
    aCtx.fillRect(0, 0, width, height * 0.62);
  } else {
    const botScrim = aCtx.createLinearGradient(0, height * 0.18, 0, height);
    botScrim.addColorStop(0, "rgba(8, 10, 15, 0.15)");
    botScrim.addColorStop(0.55, "rgba(8, 10, 15, 0.58)");
    botScrim.addColorStop(1, "rgba(8, 10, 15, 0.9)");
    aCtx.fillStyle = botScrim;
    aCtx.fillRect(0, height * 0.18, width, height * 0.82);
  }

  // Metallic collector foil frame
  const pad = Math.round(Math.min(width, height) * 0.045);
  const borderW = Math.max(3, Math.round(width * 0.0042));
  aCtx.strokeStyle = rgbStr(accent, 0.94);
  aCtx.lineWidth = borderW;
  aCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);

  mCtx.strokeStyle = "rgb(245, 245, 245)";
  mCtx.lineWidth = borderW;
  mCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);

  rCtx.strokeStyle = "rgb(36, 36, 36)";
  rCtx.lineWidth = borderW;
  rCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);

  bCtx.strokeStyle = "rgb(192, 192, 192)";
  bCtx.lineWidth = borderW;
  bCtx.strokeRect(pad, pad, width - pad * 2, height - pad * 2);

  const cx = width / 2;
  const symSize = Math.round(
    Math.min(width, height) * (panelKind === "marquee" ? 0.15 : 0.2),
  );
  const symX = Math.round(cx - symSize / 2);
  const symY = Math.round(
    height *
      (panelKind === "marquee"
        ? 0.08
        : panelKind === "front" || panelKind === "end"
          ? 0.18
          : 0.26),
  );

  if (symbolImg) {
    const darkStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgba(0, 0, 0, 0.72)",
    );
    const foilStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      rgbStr(foilTint, 0.98),
    );
    const metalStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(248, 248, 248)",
    );
    const roughStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(28, 28, 28)",
    );
    const debossStamp = renderTintedSymbol(
      symbolImg,
      symSize,
      "rgb(30, 30, 30)",
    );
    if (darkStamp) {
      aCtx.save();
      aCtx.filter = "blur(3px)";
      aCtx.drawImage(darkStamp, symX + 2, symY + 4);
      aCtx.restore();
    }
    if (foilStamp) aCtx.drawImage(foilStamp, symX, symY);
    if (metalStamp) mCtx.drawImage(metalStamp, symX, symY);
    if (roughStamp) rCtx.drawImage(roughStamp, symX, symY);
    if (debossStamp) {
      bCtx.save();
      bCtx.filter = "blur(1.5px)";
      bCtx.drawImage(debossStamp, symX, symY);
      bCtx.restore();
    }
  }

  const scale = width / 1024;
  const displayName = (skin.title || "COLLECTOR VAULT").trim().toUpperCase();
  let titlePx = Math.round(
    (panelKind === "front" || panelKind === "end"
      ? 58
      : panelKind === "marquee"
        ? 62
        : 68) * scale,
  );
  aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  while (titlePx > 20 && aCtx.measureText(displayName).width > width * 0.82) {
    titlePx -= 2;
    aCtx.font = `700 ${titlePx}px Georgia, "Times New Roman", serif`;
  }
  aCtx.textAlign = "center";
  aCtx.textBaseline = "alphabetic";
  const tm = aCtx.measureText(displayName);
  const tAscent = tm.actualBoundingBoxAscent || titlePx * 0.74;
  const tDescent = tm.actualBoundingBoxDescent || titlePx * 0.12;
  const titleTopY = symY + symSize + Math.round(20 * scale);
  const titleBaselineY = titleTopY + tAscent;
  const titleBottomY = titleBaselineY + tDescent;

  aCtx.lineJoin = "round";
  aCtx.lineWidth = Math.max(4, Math.round(8 * scale));
  aCtx.strokeStyle = "rgba(0, 0, 0, 0.9)";
  aCtx.strokeText(displayName, cx + 2, titleBaselineY + 4);
  aCtx.lineWidth = Math.max(2, Math.round(4 * scale));
  aCtx.strokeStyle = "rgba(10, 12, 18, 0.95)";
  aCtx.strokeText(displayName, cx, titleBaselineY);
  aCtx.fillStyle = "rgb(252, 248, 240)";
  aCtx.fillText(displayName, cx, titleBaselineY);

  mCtx.font = aCtx.font;
  mCtx.textAlign = "center";
  mCtx.textBaseline = "alphabetic";
  mCtx.fillStyle = "rgb(220, 220, 220)";
  mCtx.fillText(displayName, cx, titleBaselineY);

  rCtx.font = aCtx.font;
  rCtx.textAlign = "center";
  rCtx.textBaseline = "alphabetic";
  rCtx.fillStyle = "rgb(44, 44, 44)";
  rCtx.fillText(displayName, cx, titleBaselineY);

  bCtx.font = aCtx.font;
  bCtx.textAlign = "center";
  bCtx.textBaseline = "alphabetic";
  bCtx.fillStyle = "rgb(212, 212, 212)";
  bCtx.fillText(displayName, cx, titleBaselineY);

  const subTxt =
    panelKind === "lid" || panelKind === "marquee"
      ? (
          skin.contentsLineOverride ??
          "COLLECTOR VAULT  ·  GIFT EDITION  ·  COLLECTOR BOOSTERS  ·  FOIL PROMO"
        )
          .trim()
          .toUpperCase()
      : "COLLECTOR VAULT";

  let subPx = Math.max(
    12,
    Math.round((panelKind === "lid" || panelKind === "marquee" ? 19 : 22) * scale),
  );
  aCtx.font = `700 ${subPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  while (subPx > 11 && aCtx.measureText(subTxt).width > width * 0.8) {
    subPx -= 1;
    aCtx.font = `700 ${subPx}px system-ui, -apple-system, "Segoe UI", sans-serif`;
  }
  const subW = aCtx.measureText(subTxt).width;
  const pillTopY = titleBottomY + Math.round(22 * scale);
  const pillH = Math.round(subPx * 1.82);
  const pillW = Math.min(width * 0.86, subW + Math.round(44 * scale));
  const pillX = cx - pillW / 2;

  aCtx.beginPath();
  aCtx.roundRect(pillX, pillTopY, pillW, pillH, Math.round(pillH * 0.48));
  aCtx.fillStyle = "rgba(8, 10, 16, 0.92)";
  aCtx.fill();
  aCtx.lineWidth = Math.max(2, Math.round(3 * scale));
  aCtx.strokeStyle = rgbStr(accent, 0.94);
  aCtx.stroke();

  mCtx.beginPath();
  mCtx.roundRect(pillX, pillTopY, pillW, pillH, Math.round(pillH * 0.48));
  mCtx.lineWidth = Math.max(2, Math.round(3 * scale));
  mCtx.strokeStyle = "rgb(235, 235, 235)";
  mCtx.stroke();

  aCtx.textBaseline = "middle";
  const pillCenterY = pillTopY + pillH / 2 + 1;
  aCtx.fillStyle = "rgba(0, 0, 0, 0.85)";
  aCtx.fillText(subTxt, cx + 1, pillCenterY + 2);
  aCtx.fillStyle = rgbStr(foilTint, 0.98);
  aCtx.fillText(subTxt, cx, pillCenterY);

  mCtx.font = aCtx.font;
  mCtx.textAlign = "center";
  mCtx.textBaseline = "middle";
  mCtx.fillStyle = "rgb(215, 215, 215)";
  mCtx.fillText(subTxt, cx, pillCenterY);

  bCtx.font = aCtx.font;
  bCtx.textAlign = "center";
  bCtx.textBaseline = "middle";
  bCtx.fillStyle = "rgb(190, 190, 190)";
  bCtx.fillText(subTxt, cx, pillCenterY);

  const albedo = makeCanvasTexture(albedoC, true);
  const roughness = makeCanvasTexture(roughC, false);
  const metalness = makeCanvasTexture(metalC, false);
  const bump = makeCanvasTexture(bumpC, false);

  return {
    albedo,
    roughness,
    metalness,
    bump,
    dispose() {
      albedo.dispose();
      roughness.dispose();
      metalness.dispose();
      bump.dispose();
    },
  };
}

function paintVaultPromoCard(
  skin: SealedProductSkin,
  cardImg: ImageBitmap | HTMLImageElement | null,
): THREE.CanvasTexture {
  const width = 744;
  const height = 1040;
  const c = document.createElement("canvas");
  c.width = width;
  c.height = height;
  const ctx = c.getContext("2d")!;

  if (cardImg) {
    drawCoverImage(ctx, cardImg, 0, 0, width, height);
  } else {
    const primary = intToRgb(skin.primaryColor);
    const accent = intToRgb(skin.accentColor);
    const grad = ctx.createLinearGradient(0, 0, 0, height);
    grad.addColorStop(0, rgbStr(primary));
    grad.addColorStop(1, "rgb(12, 14, 20)");
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, width, height);
    ctx.strokeStyle = rgbStr(accent, 0.92);
    ctx.lineWidth = 22;
    ctx.strokeRect(24, 24, width - 48, height - 48);
    ctx.fillStyle = "rgb(248, 244, 236)";
    ctx.font = '700 46px Georgia, "Times New Roman", serif';
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(
      `${(skin.title || "COLLECTOR").toUpperCase()} FOIL`,
      width / 2,
      height / 2,
    );
  }

  return makeCanvasTexture(c, true);
}

function makeVaultBoardMaterial(
  maps: VaultPanelTextures,
): THREE.MeshPhysicalMaterial {
  return new THREE.MeshPhysicalMaterial({
    map: maps.albedo,
    roughnessMap: maps.roughness,
    metalnessMap: maps.metalness,
    bumpMap: maps.bump,
    bumpScale: 0.0085,
    metalness: 0.88,
    roughness: 0.62,
    clearcoat: 0.52,
    clearcoatRoughness: 0.12,
    envMapIntensity: 1.4,
  });
}

export interface BakedVaultInstance {
  group: THREE.Group;
  setOpenProgress: (progress: number) => void;
  dispose: () => void;
}

/**
 * Instantiate the baked `collector_vault_box.glb`, skin its outer collector
 * foil shell, brushed metallic corner guards & magnetic clasp, velvet interior
 * bed, 4 Collector Boosters, Foil Promo card, and shared glossy black D20, and
 * wire the smooth calm clamshell opening motion (zero automatic wiggle).
 */
export async function createBakedVaultInstance(
  skin: SealedProductSkin,
): Promise<BakedVaultInstance> {
  const uniformScale = TARGET_VAULT_W / NATIVE_VAULT_W;
  const promoUrl =
    skin.commanderCardUrl ?? skin.secondaryArtUrl ?? skin.artUrl ?? null;

  const [template, packTemplates, artImg, symbolImg, promoImg, innerPackMaps] =
    await Promise.all([
      loadBakedVaultTemplate(),
      loadBakedPackTemplates(),
      fetchImageCors(skin.artUrl),
      fetchImageCors(skin.symbolUrl),
      promoUrl && promoUrl !== skin.artUrl
        ? fetchImageCors(promoUrl)
        : Promise.resolve(null),
      buildBakedPackMaps(
        {
          setName: skin.title,
          kind: "Collector Booster",
          tier: "collector",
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

  const lidMaps = paintVaultPanel("lid", 1024, 690, skin, artImg, symbolImg);
  const marqueeMaps = paintVaultPanel(
    "marquee",
    1024,
    690,
    skin,
    artImg,
    symbolImg,
  );
  const frontMaps = paintVaultPanel("front", 1024, 360, skin, artImg, symbolImg);
  const endMaps = paintVaultPanel("end", 690, 360, skin, artImg, symbolImg);
  const promoTex = paintVaultPromoCard(skin, promoImg ?? artImg);

  if (artImg && "close" in artImg) artImg.close();
  if (symbolImg && "close" in symbolImg) symbolImg.close();
  if (promoImg && "close" in promoImg) promoImg.close();

  const lidMat = makeVaultBoardMaterial(lidMaps);
  const marqueeMat = makeVaultBoardMaterial(marqueeMaps);
  const frontMat = makeVaultBoardMaterial(frontMaps);
  const endMat = makeVaultBoardMaterial(endMaps);
  const innerPackMat = createBakedPackFoilMaterial(
    innerPackMaps,
    packTemplates.normalMap,
    packTemplates.aoMap,
  );

  const velvetMat = new THREE.MeshPhysicalMaterial({
    color: 0x0b0910,
    metalness: 0.02,
    roughness: 0.94,
    sheen: 0.8,
    sheenRoughness: 0.65,
    envMapIntensity: 0.35,
  });
  const trimRgb = mixRgb(intToRgb(skin.primaryColor), [12, 14, 20], 0.45);
  const trimMat = new THREE.MeshPhysicalMaterial({
    color: new THREE.Color(trimRgb[0] / 255, trimRgb[1] / 255, trimRgb[2] / 255),
    metalness: 0.22,
    roughness: 0.36,
    clearcoat: 0.35,
    clearcoatRoughness: 0.25,
    envMapIntensity: 1.0,
  });
  const metalMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.94,
    roughness: 0.18,
    clearcoat: 0.65,
    clearcoatRoughness: 0.1,
    envMapIntensity: 1.5,
  });
  // Shared standard glossy black D20.
  const standardBlackD20Mat = new THREE.MeshPhysicalMaterial({
    color: 0x101319,
    metalness: 0.28,
    roughness: 0.14,
    clearcoat: 1.0,
    clearcoatRoughness: 0.05,
    envMapIntensity: 1.65,
  });
  const promoCardMat = new THREE.MeshPhysicalMaterial({
    map: promoTex,
    metalness: 0.4,
    roughness: 0.14,
    clearcoat: 0.88,
    clearcoatRoughness: 0.05,
    envMapIntensity: 1.5,
  });

  const cloned = template.clone(true);
  const group = new THREE.Group();
  group.name = "baked-collector-vault-box";
  cloned.scale.setScalar(uniformScale);
  cloned.position.set(0, (-NATIVE_VAULT_H / 2) * uniformScale, 0);
  group.add(cloned);

  let lidPivot: THREE.Object3D | null = null;
  let promoNode: THREE.Object3D | null = null;
  let promoBasePos = new THREE.Vector3();
  let promoBaseScale = new THREE.Vector3(1, 1, 1);
  let d20Node: THREE.Object3D | null = null;
  let d20BasePos = new THREE.Vector3();
  const packNodes: Array<{
    node: THREE.Object3D;
    basePos: THREE.Vector3;
    baseScale: THREE.Vector3;
  }> = [];

  const mapMaterialByName = (rawName: string): THREE.Material => {
    const n = rawName.toLowerCase();
    if (n.includes("vaultlid")) return lidMat;
    if (n.includes("vaultmarquee")) return marqueeMat;
    if (n.includes("vaultfront")) return frontMat;
    if (n.includes("vaultend")) return endMat;
    if (n.includes("vaultpack")) return innerPackMat;
    if (n.includes("vaultpromomat")) return promoCardMat;
    if (n.includes("blackd20") || n.includes("spindown"))
      return standardBlackD20Mat;
    if (n.includes("vaultmetal")) return metalMat;
    if (n.includes("vaulttrim")) return trimMat;
    return velvetMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.startsWith("vaultlidpivot_")) lidPivot = node;
    else if (lower.startsWith("vaultpromo_")) {
      promoNode = node;
      promoBasePos = node.position.clone();
      promoBaseScale = node.scale.clone();
    } else if (lower.startsWith("spindownd20_")) {
      d20Node = node;
      d20BasePos = node.position.clone();
    } else if (lower.startsWith("vaultpack_")) {
      packNodes.push({
        node,
        basePos: node.position.clone(),
        baseScale: node.scale.clone(),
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
    const st = t * t * (3 - 2 * t);
    if (lidPivot) {
      lidPivot.rotation.x = -((96 * Math.PI) / 180) * st;
    }
    for (const p of packNodes) {
      p.node.position.set(
        p.basePos.x,
        p.basePos.y + 0.024 * st,
        p.basePos.z,
      );
      p.node.scale.set(
        p.baseScale.x,
        p.baseScale.y * (1 + 0.42 * st),
        p.baseScale.z,
      );
    }
    if (promoNode) {
      promoNode.position.set(
        promoBasePos.x,
        promoBasePos.y + 0.03 * st,
        promoBasePos.z + 0.008 * st,
      );
      promoNode.scale.set(
        promoBaseScale.x * (1 + 0.14 * st),
        promoBaseScale.y * (1 + 0.38 * st),
        promoBaseScale.z,
      );
    }
    if (d20Node) {
      d20Node.position.set(
        d20BasePos.x,
        d20BasePos.y + 0.034 * st,
        d20BasePos.z,
      );
      d20Node.rotation.set(st * 0.8, st * 1.5, st * 0.6);
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      lidMaps.dispose();
      marqueeMaps.dispose();
      frontMaps.dispose();
      endMaps.dispose();
      innerPackMaps.dispose();
      promoTex.dispose();
      lidMat.dispose();
      marqueeMat.dispose();
      frontMat.dispose();
      endMat.dispose();
      innerPackMat.dispose();
      velvetMat.dispose();
      trimMat.dispose();
      metalMat.dispose();
      standardBlackD20Mat.dispose();
      promoCardMat.dispose();
    },
  };
}
