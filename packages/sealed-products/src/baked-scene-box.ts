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

export const BAKED_SCENE_BOX_MODEL_URL = "/models/sealed/scene_box.glb";

const NATIVE_W = 0.244;
const NATIVE_H = 0.218;
const TARGET_W = 1.72;

export interface BakedSceneBoxInstance {
  readonly group: THREE.Group;
  setOpenProgress(progress: number): void;
  dispose(): void;
}

export function loadBakedSceneBoxTemplate(): Promise<THREE.Group> {
  return loadCachedGlbTemplate(BAKED_SCENE_BOX_MODEL_URL);
}

/**
 * Baked 3D Scene Box (`scene_box.glb`) — wide panoramic 3×2 acetate window box
 * displaying 6 borderless foil Scene Cards (skinned with real pulled card art)
 * plus 3 rising Set/Play Boosters behind the backing tray.
 */
export async function createBakedSceneBoxInstance(
  skin: SealedProductSkin,
): Promise<BakedSceneBoxInstance> {
  const uniformScale = TARGET_W / NATIVE_W;

  const [template, artImg, symbolImg, packTemplates] = await Promise.all([
    loadBakedSceneBoxTemplate(),
    skin.artUrl ? fetchImageCors(skin.artUrl) : Promise.resolve(null),
    skin.symbolUrl ? fetchImageCors(skin.symbolUrl) : Promise.resolve(null),
    loadBakedPackTemplates().catch(() => null),
  ]);

  const cardUrls = skin.dropCardUrls ?? [];
  const sceneCards = await Promise.all(
    Array.from({ length: 6 }, (_, i) =>
      createCardFaceMaterial(
        cardUrls[i] ?? (i === 0 ? skin.commanderCardUrl : null) ?? null,
        skin,
        artImg,
        true,
      ),
    ),
  );

  const bannerTex = paintRetailPanelTexture({
    width: 1024,
    height: 320,
    skin,
    artImg,
    symbolImg,
    badgeText: skin.retailBadgeOverride ?? "SCENE BOX",
    subtitleText: skin.contentsLineOverride ?? "6 FOIL SCENE CARDS · 3 BOOSTERS",
    darkBackdrop: true,
  });

  const bannerMat = new THREE.MeshPhysicalMaterial({
    map: bannerTex.texture,
    roughness: 0.42,
    metalness: 0.12,
    clearcoat: 0.28,
  });
  const surroundMat = new THREE.MeshStandardMaterial({
    color: skin.primaryColor,
    roughness: 0.56,
    metalness: 0.08,
  });
  const innerTrayMat = new THREE.MeshStandardMaterial({
    color: 0x15171e,
    roughness: 0.82,
    metalness: 0.02,
  });
  const goldTrimMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.88,
    roughness: 0.2,
  });
  const acetateMat = new THREE.MeshPhysicalMaterial({
    color: 0xffffff,
    transparent: true,
    opacity: 0.13,
    roughness: 0.06,
    metalness: 0.0,
    clearcoat: 1.0,
    depthWrite: false,
  });

  const innerPackMaps = await buildBakedPackMaps(
    {
      setName: skin.title,
      kind: "Set Booster",
      cardCountText: "12 CARDS",
      tier: skin.packTier ?? "set",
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
  let sceneTray: THREE.Object3D | null = null;
  let trayBasePos = new THREE.Vector3();
  let boosterGroup: THREE.Object3D | null = null;
  let boosterBasePos = new THREE.Vector3();

  const mapMaterialByName = (name: string): THREE.Material => {
    const n = name.toLowerCase();
    if (n.includes("bannermat")) return bannerMat;
    if (n.includes("surroundmat") || n.includes("framemat")) return surroundMat;
    if (n.includes("packmat")) return packMat;
    if (n.includes("goldtrim")) return goldTrimMat;
    if (n.includes("acetate")) return acetateMat;
    const cm = n.match(/scenecard_(\d+)/);
    if (cm) {
      const idx = Math.max(0, Math.min(5, Number.parseInt(cm[1] ?? "1", 10) - 1));
      return sceneCards[idx]?.material ?? sceneCards[0]!.material;
    }
    return innerTrayMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.endsWith("_lidpivot")) {
      lidPivot = node;
    } else if (lower.endsWith("_scenetray")) {
      sceneTray = node;
      trayBasePos = node.position.clone();
    } else if (lower.endsWith("_boostergroup")) {
      boosterGroup = node;
      boosterBasePos = node.position.clone();
      if (skin.hideInnerBoosterPacks) node.visible = false;
    }
    if (node instanceof THREE.Mesh) {
      node.material = Array.isArray(node.material)
        ? node.material.map((m) => mapMaterialByName(m?.name ?? ""))
        : mapMaterialByName(node.material?.name ?? "");
    }
  });

  const setOpenProgress = (progress: number): void => {
    const pLid = smoothstep(0.0, 0.42, progress);
    const pTray = smoothstep(0.22, 0.90, progress);
    const pBoosters = smoothstep(0.35, 1.0, progress);

    if (lidPivot) {
      lidPivot.rotation.set((-108 * Math.PI / 180) * pLid, 0, 0);
    }
    if (sceneTray) {
      sceneTray.position.set(
        trayBasePos.x,
        trayBasePos.y + 0.092 * pTray,
        trayBasePos.z,
      );
    }
    if (boosterGroup && !skin.hideInnerBoosterPacks) {
      boosterGroup.position.set(
        boosterBasePos.x,
        boosterBasePos.y + 0.212 * pBoosters,
        boosterBasePos.z,
      );
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      bannerTex.dispose();
      innerPackMaps.dispose();
      bannerMat.dispose();
      surroundMat.dispose();
      innerTrayMat.dispose();
      goldTrimMat.dispose();
      acetateMat.dispose();
      packMat.dispose();
      for (const c of sceneCards) c.dispose();
    },
  };
}
