import * as THREE from "three";
import {
  buildBakedPackMaps,
  createBakedPackFoilMaterial,
  loadBakedPackTemplates,
} from "@spellwake/booster-pack/three";
import { fetchImageCors } from "./fetch-image-cors";
import type { SealedProductSkin } from "./product-spec";
import {
  createCardFaceMaterial,
  hexCss,
  loadCachedGlbTemplate,
  paintRetailPanelTexture,
  smoothstep,
} from "./baked-helpers";

export const BAKED_PLANESWALKER_BOX_MODEL_URL =
  "/models/sealed/planeswalker_window_box.glb";

const NATIVE_W = 0.098;
const NATIVE_H = 0.194;
const TARGET_W = 1.18;

export interface BakedPlaneswalkerBoxInstance {
  readonly group: THREE.Group;
  setOpenProgress(progress: number): void;
  dispose(): void;
}

export function loadBakedPlaneswalkerBoxTemplate(): Promise<THREE.Group> {
  return loadCachedGlbTemplate(BAKED_PLANESWALKER_BOX_MODEL_URL);
}

/**
 * Baked 3D Planeswalker Deck / Intro Pack Window Box (`planeswalker_window_box.glb`) —
 * tall retail hang-tab box with acetate display window showing the foil face card,
 * inner 60-card deck brick, and 2 splayed booster packs.
 */
export async function createBakedPlaneswalkerBoxInstance(
  skin: SealedProductSkin,
): Promise<BakedPlaneswalkerBoxInstance> {
  const uniformScale = TARGET_W / NATIVE_W;

  const [template, artImg, symbolImg, packTemplates] = await Promise.all([
    loadBakedPlaneswalkerBoxTemplate(),
    skin.artUrl ? fetchImageCors(skin.artUrl) : Promise.resolve(null),
    skin.symbolUrl ? fetchImageCors(skin.symbolUrl) : Promise.resolve(null),
    loadBakedPackTemplates().catch(() => null),
  ]);

  const faceUrl = skin.commanderCardUrl ?? skin.dropCardUrls?.[0] ?? null;
  const faceCard = await createCardFaceMaterial(faceUrl, skin, artImg, true);

  const lowerTex = paintRetailPanelTexture({
    width: 768,
    height: 512,
    skin,
    artImg,
    symbolImg,
    badgeText: skin.retailBadgeOverride ?? "PLANESWALKER DECK",
    subtitleText: skin.contentsLineOverride ?? "60-CARD DECK · 2 BOOSTERS",
  });
  const sideTex = paintRetailPanelTexture({
    width: 384,
    height: 1024,
    skin,
    artImg,
    symbolImg,
    badgeText: skin.setCode,
    darkBackdrop: true,
  });

  const lowerMat = new THREE.MeshPhysicalMaterial({
    map: lowerTex.texture,
    roughness: 0.42,
    metalness: 0.08,
    clearcoat: 0.25,
  });
  const surroundMat = new THREE.MeshStandardMaterial({
    color: skin.primaryColor,
    roughness: 0.56,
    metalness: 0.06,
  });
  const sideMat = new THREE.MeshStandardMaterial({
    map: sideTex.texture,
    roughness: 0.48,
    metalness: 0.06,
  });
  const innerMat = new THREE.MeshStandardMaterial({
    color: 0x161820,
    roughness: 0.82,
    metalness: 0.02,
  });
  const deckEdgeMat = new THREE.MeshStandardMaterial({
    color: 0xd8d2c5,
    roughness: 0.72,
    metalness: 0.02,
  });
  const trimMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.85,
    roughness: 0.22,
  });
  const acetateMat = new THREE.MeshPhysicalMaterial({
    color: 0xffffff,
    transparent: true,
    opacity: 0.14,
    roughness: 0.06,
    metalness: 0.0,
    clearcoat: 1.0,
    depthWrite: false,
  });

  const innerPackMaps = await buildBakedPackMaps(
    {
      setName: skin.title,
      kind: "Draft Booster",
      cardCountText: "15 CARDS",
      tier: skin.packTier ?? "draft",
      palette: {
        hue: hexCss(skin.primaryColor),
        deep: hexCss(skin.trimColor),
        glow: `${hexCss(skin.accentColor)}90`,
      },
      symbolUrl: skin.symbolUrl ?? null,
      artUrl: skin.artUrl ?? null,
      serif: 'Georgia, "Times New Roman", serif',
    },
    { resolution: 1024, anisotropy: 4 },
  );
  const packMat = createBakedPackFoilMaterial(
    innerPackMaps,
    packTemplates?.normalMap ?? null,
    packTemplates?.aoMap ?? null,
  );

  const cloned = template.clone(true);
  const group = new THREE.Group();
  const wrapper = new THREE.Group();
  wrapper.scale.setScalar(uniformScale);
  wrapper.position.set(0, (-NATIVE_H * 0.5) * uniformScale, 0);
  wrapper.add(cloned);
  group.add(wrapper);

  let lidPivot: THREE.Object3D | null = null;
  let trayNode: THREE.Object3D | null = null;
  let trayBasePos = new THREE.Vector3();
  let booster1: THREE.Object3D | null = null;
  let booster1Base = new THREE.Vector3();
  let booster2: THREE.Object3D | null = null;
  let booster2Base = new THREE.Vector3();

  const mapMaterialByName = (name: string): THREE.Material => {
    const n = name.toLowerCase();
    if (n.includes("lowermat")) return lowerMat;
    if (n.includes("surroundmat") || n.includes("framemat")) return surroundMat;
    if (n.includes("sidemat")) return sideMat;
    if (n.includes("packmat")) return packMat;
    if (n.includes("deckedge")) return deckEdgeMat;
    if (n.includes("facecardmat")) return faceCard.material;
    if (n.includes("windowacetate")) return acetateMat;
    if (n.includes("windowtrim")) return trimMat;
    return innerMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.endsWith("_lidpivot")) {
      lidPivot = node;
    } else if (lower.endsWith("_tray")) {
      trayNode = node;
      trayBasePos = node.position.clone();
    } else if (lower.endsWith("_booster1")) {
      booster1 = node;
      booster1Base = node.position.clone();
      if (skin.hideInnerBoosterPacks) node.visible = false;
    } else if (lower.endsWith("_booster2")) {
      booster2 = node;
      booster2Base = node.position.clone();
      if (skin.hideInnerBoosterPacks) node.visible = false;
    }
    if (node instanceof THREE.Mesh) {
      node.material = Array.isArray(node.material)
        ? node.material.map((m) => mapMaterialByName(m?.name ?? ""))
        : mapMaterialByName(node.material?.name ?? "");
    }
  });

  const setOpenProgress = (progress: number): void => {
    const pLid = smoothstep(0.0, 0.45, progress);
    const pTray = smoothstep(0.22, 0.92, progress);
    const pSplay = smoothstep(0.62, 1.0, progress);

    if (lidPivot) {
      lidPivot.rotation.set((-105 * Math.PI / 180) * pLid, 0, 0);
    }
    if (trayNode) {
      trayNode.position.set(
        trayBasePos.x,
        trayBasePos.y + 0.088 * pTray,
        trayBasePos.z,
      );
    }
    if (booster1 && !skin.hideInnerBoosterPacks) {
      booster1.position.set(
        booster1Base.x - 0.016 * pSplay,
        booster1Base.y + 0.012 * pSplay,
        booster1Base.z,
      );
      booster1.rotation.set(0, 0, (10 * Math.PI / 180) * pSplay);
    }
    if (booster2 && !skin.hideInnerBoosterPacks) {
      booster2.position.set(
        booster2Base.x + 0.016 * pSplay,
        booster2Base.y + 0.012 * pSplay,
        booster2Base.z,
      );
      booster2.rotation.set(0, 0, (-10 * Math.PI / 180) * pSplay);
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      lowerTex.dispose();
      sideTex.dispose();
      faceCard.dispose();
      innerPackMaps.dispose();
      lowerMat.dispose();
      surroundMat.dispose();
      sideMat.dispose();
      innerMat.dispose();
      deckEdgeMat.dispose();
      trimMat.dispose();
      acetateMat.dispose();
      packMat.dispose();
    },
  };
}
