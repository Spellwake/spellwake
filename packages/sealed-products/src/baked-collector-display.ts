import * as THREE from "three";
import {
  buildBakedPackMaps,
  createBakedPackFoilMaterial,
  loadBakedPackTemplates,
} from "@spellwake/booster-pack/three";
import { fetchImageCors } from "./fetch-image-cors";
import type { SealedProductSkin } from "./product-spec";
import {
  hexCss,
  loadCachedGlbTemplate,
  paintRetailPanelTexture,
  smoothstep,
} from "./baked-helpers";

export const BAKED_COLLECTOR_DISPLAY_MODEL_URL =
  "/models/sealed/collector_display_box.glb";

const NATIVE_W = 0.154;
const NATIVE_H = 0.066;
const TARGET_W = 1.68;

export interface BakedCollectorDisplayInstance {
  readonly group: THREE.Group;
  setOpenProgress(progress: number): void;
  dispose(): void;
}

export function loadBakedCollectorDisplayTemplate(): Promise<THREE.Group> {
  return loadCachedGlbTemplate(BAKED_COLLECTOR_DISPLAY_MODEL_URL);
}

/**
 * Baked 3D Collector Booster Display (`collector_display_box.glb`) — compact
 * 12-pack 2-column Collector display with matte obsidian & gold foil trim,
 * inner marquee lid, center divider, and staggered foil Collector Booster lift.
 */
export async function createBakedCollectorDisplayInstance(
  skin: SealedProductSkin,
): Promise<BakedCollectorDisplayInstance> {
  const uniformScale = TARGET_W / NATIVE_W;

  const [template, artImg, symbolImg, packTemplates] = await Promise.all([
    loadBakedCollectorDisplayTemplate(),
    skin.artUrl ? fetchImageCors(skin.artUrl) : Promise.resolve(null),
    skin.symbolUrl ? fetchImageCors(skin.symbolUrl) : Promise.resolve(null),
    loadBakedPackTemplates().catch(() => null),
  ]);

  const packCount = skin.packCount ?? 12;
  const lidTex = paintRetailPanelTexture({
    width: 1024,
    height: 880,
    skin,
    artImg,
    symbolImg,
    badgeText: skin.retailBadgeOverride ?? "COLLECTOR BOOSTER DISPLAY",
    subtitleText: skin.contentsLineOverride ?? `${packCount} COLLECTOR BOOSTERS · 15 CARDS`,
    darkBackdrop: true,
  });
  const frontTex = paintRetailPanelTexture({
    width: 1024,
    height: 440,
    skin,
    artImg,
    symbolImg,
    badgeText: "COLLECTOR BOOSTER",
    darkBackdrop: true,
  });
  const sideTex = paintRetailPanelTexture({
    width: 880,
    height: 440,
    skin,
    artImg,
    symbolImg,
    badgeText: skin.setCode,
    darkBackdrop: true,
  });

  const lidMat = new THREE.MeshPhysicalMaterial({
    map: lidTex.texture,
    roughness: 0.28,
    metalness: 0.24,
    clearcoat: 0.55,
    clearcoatRoughness: 0.18,
  });
  const frontMat = new THREE.MeshPhysicalMaterial({
    map: frontTex.texture,
    roughness: 0.32,
    metalness: 0.2,
    clearcoat: 0.45,
  });
  const sideMat = new THREE.MeshPhysicalMaterial({
    map: sideTex.texture,
    roughness: 0.36,
    metalness: 0.16,
  });
  const innerMat = new THREE.MeshStandardMaterial({
    color: 0x12141a,
    roughness: 0.8,
    metalness: 0.04,
  });
  const goldTrimMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.92,
    roughness: 0.18,
    clearcoat: 0.6,
  });

  const innerPackMaps = await buildBakedPackMaps(
    {
      setName: skin.title,
      kind: "Collector Booster",
      cardCountText: "15 CARDS",
      tier: "collector",
      palette: {
        hue: hexCss(skin.primaryColor),
        deep: hexCss(skin.trimColor),
        glow: `${hexCss(skin.accentColor)}95`,
      },
      symbolUrl: skin.symbolUrl ?? null,
      artUrl: skin.artUrl ?? null,
      serif: 'Georgia, "Times New Roman", serif',
    },
    { resolution: 1024, anisotropy: 4 },
  );
  const packFoilMat = createBakedPackFoilMaterial(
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
  const packs: Array<{ node: THREE.Object3D; basePos: THREE.Vector3; idx: number }> = [];

  const mapMaterialByName = (name: string): THREE.Material => {
    const n = name.toLowerCase();
    if (n.includes("lidmat") || n.includes("marqueemat")) return lidMat;
    if (n.includes("frontmat")) return frontMat;
    if (n.includes("sidemat")) return sideMat;
    if (n.includes("goldtrim")) return goldTrimMat;
    if (n.includes("packfoil")) return packFoilMat;
    return innerMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.endsWith("_lidpivot")) {
      lidPivot = node;
    } else if (lower.includes("_collectorpack_")) {
      const m = lower.match(/_collectorpack_(\d+)/);
      const idx = m ? Number.parseInt(m[1] ?? "1", 10) - 1 : packs.length;
      packs.push({ node, basePos: node.position.clone(), idx });
    }
    if (node instanceof THREE.Mesh) {
      node.material = Array.isArray(node.material)
        ? node.material.map((m) => mapMaterialByName(m?.name ?? ""))
        : mapMaterialByName(node.material?.name ?? "");
    }
  });

  const setOpenProgress = (progress: number): void => {
    const pLid = smoothstep(0.0, 0.58, progress);
    const pPacks = smoothstep(0.32, 1.0, progress);

    if (lidPivot) {
      lidPivot.rotation.set((-98 * Math.PI / 180) * pLid, 0, 0);
    }

    for (const p of packs) {
      // Top packs of each 6-pack column lift most while lower stacks stay grounded
      const rowInCol = p.idx % 6; // 0 = bottom, 5 = top
      const liftWeight = rowInCol >= 3 ? (rowInCol - 2) / 3 : 0.12 * (rowInCol / 3);
      const stagger = smoothstep(0.32 + (5 - rowInCol) * 0.05, 1.0, progress);
      p.node.position.set(
        p.basePos.x,
        p.basePos.y + 0.044 * liftWeight * stagger,
        p.basePos.z + (rowInCol >= 4 ? 0.008 * pPacks : 0),
      );
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      lidTex.dispose();
      frontTex.dispose();
      sideTex.dispose();
      innerPackMaps.dispose();
      lidMat.dispose();
      frontMat.dispose();
      sideMat.dispose();
      innerMat.dispose();
      goldTrimMat.dispose();
      packFoilMat.dispose();
    },
  };
}
