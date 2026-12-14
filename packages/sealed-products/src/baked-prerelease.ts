import * as THREE from "three";
import {
  buildBakedPackMaps,
  createBakedPackFoilMaterial,
  loadBakedPackTemplates,
  type PackTier,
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
import {
  replaceWithCosmeticD20,
  type AttachedCosmeticD20,
} from "./d20-attachment";

export const BAKED_PRERELEASE_MODEL_URL = "/models/sealed/prerelease_pack.glb";

const NATIVE_W = 0.146;
const NATIVE_H = 0.104;
const TARGET_W = 1.56;

export interface BakedPrereleaseInstance {
  readonly group: THREE.Group;
  setOpenProgress(progress: number): void;
  dispose(): void;
}

export function loadBakedPrereleaseTemplate(): Promise<THREE.Group> {
  return loadCachedGlbTemplate(BAKED_PRERELEASE_MODEL_URL);
}

/**
 * Baked 3D Prerelease Pack v2 (`prerelease_pack.glb`) — authentic curved-flap
 * cardboard deckbox with belly-band wrapper, 6 foil boosters, pulled foil promo
 * card, and the player's actual equipped/default Spellwake 3D D20 dice!
 */
export async function createBakedPrereleaseInstance(
  skin: SealedProductSkin,
): Promise<BakedPrereleaseInstance> {
  const uniformScale = TARGET_W / NATIVE_W;

  const [template, artImg, symbolImg, packTemplates] = await Promise.all([
    loadBakedPrereleaseTemplate(),
    skin.artUrl ? fetchImageCors(skin.artUrl) : Promise.resolve(null),
    skin.symbolUrl ? fetchImageCors(skin.symbolUrl) : Promise.resolve(null),
    loadBakedPackTemplates().catch(() => null),
  ]);

  const promoUrl = skin.commanderCardUrl ?? skin.dropCardUrls?.[0] ?? null;
  const promoCard = await createCardFaceMaterial(promoUrl, skin, artImg, true);

  const packCount = skin.packCount ?? 6;
  const frontTex = paintRetailPanelTexture({
    width: 1024,
    height: 768,
    skin,
    artImg,
    symbolImg,
    badgeText: skin.retailBadgeOverride ?? "PRERELEASE PACK",
    subtitleText: skin.contentsLineOverride ?? `${packCount} PLAY BOOSTERS · FOIL PROMO · D20`,
  });
  const sideTex = paintRetailPanelTexture({
    width: 512,
    height: 768,
    skin,
    artImg,
    symbolImg,
    badgeText: skin.setCode,
    darkBackdrop: true,
  });
  const bandTex = paintRetailPanelTexture({
    width: 1024,
    height: 384,
    skin,
    artImg,
    symbolImg,
    badgeText: "PRERELEASE PACK",
    subtitleText: `${packCount} BOOSTERS · PROMO · SPINDOWN D20`,
    darkBackdrop: true,
  });

  const frontMat = new THREE.MeshPhysicalMaterial({
    map: frontTex.texture,
    roughness: 0.42,
    metalness: 0.08,
    clearcoat: 0.25,
    clearcoatRoughness: 0.32,
  });
  const sideMat = new THREE.MeshPhysicalMaterial({
    map: sideTex.texture,
    roughness: 0.48,
    metalness: 0.06,
  });
  const bandMat = new THREE.MeshPhysicalMaterial({
    map: bandTex.texture,
    roughness: 0.34,
    metalness: 0.14,
    clearcoat: 0.35,
  });
  const innerMat = new THREE.MeshStandardMaterial({
    color: 0x181a20,
    roughness: 0.78,
    metalness: 0.02,
  });

  const tier: PackTier = skin.packTier ?? "play";
  const innerPackMaps = await buildBakedPackMaps(
    {
      setName: skin.title,
      kind: tier === "collector" ? "Collector Booster" : "Play Booster",
      cardCountText: "14 CARDS",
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
    { resolution: 1024, anisotropy: 4 },
  );
  const innerPackMat = createBakedPackFoilMaterial(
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

  let bellyBand: THREE.Object3D | null = null;
  let bellyBasePos = new THREE.Vector3();
  let flapPivot: THREE.Object3D | null = null;
  let contentsNode: THREE.Object3D | null = null;
  let contentsBasePos = new THREE.Vector3();
  let promoNode: THREE.Object3D | null = null;
  let promoBasePos = new THREE.Vector3();
  let d20Placeholder: THREE.Object3D | null = null;
  let d20Attached: AttachedCosmeticD20 | null = null;
  const packNodes: Array<{ node: THREE.Object3D; basePos: THREE.Vector3; idx: number }> = [];

  const mapMaterialByName = (name: string): THREE.Material => {
    const n = name.toLowerCase();
    if (n.includes("bellyband")) return bandMat;
    if (n.includes("frontmat") || n.includes("flapmat")) return frontMat;
    if (n.includes("sidemat")) return sideMat;
    if (n.includes("packmat")) return innerPackMat;
    if (n.includes("promomat")) return promoCard.material;
    return innerMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.endsWith("_bellyband")) {
      bellyBand = node;
      bellyBasePos = node.position.clone();
    } else if (lower.endsWith("_flappivot")) {
      flapPivot = node;
    } else if (lower.endsWith("_contents")) {
      contentsNode = node;
      contentsBasePos = node.position.clone();
    } else if (lower.endsWith("_promocard")) {
      promoNode = node;
      promoBasePos = node.position.clone();
    } else if (lower.endsWith("_spindownd20")) {
      d20Placeholder = node;
    } else if (lower.includes("_pack_")) {
      if (skin.hideInnerBoosterPacks) {
        node.visible = false;
      } else {
        const m = lower.match(/_pack_(\d+)/);
        const idx = m ? Number.parseInt(m[1] ?? "1", 10) - 1 : packNodes.length;
        packNodes.push({ node, basePos: node.position.clone(), idx });
      }
    }
    if (node instanceof THREE.Mesh) {
      node.material = Array.isArray(node.material)
        ? node.material.map((m) => mapMaterialByName(m?.name ?? ""))
        : mapMaterialByName(node.material?.name ?? "");
    }
  });

  if (d20Placeholder) {
    d20Attached = replaceWithCosmeticD20(d20Placeholder, skin.diceId, 0.0115);
    await d20Attached?.ready;
  }

  const setOpenProgress = (progress: number): void => {
    const pUp = smoothstep(0.0, 0.24, progress);
    const pOver = smoothstep(0.20, 0.46, progress);
    const pDown = smoothstep(0.42, 0.58, progress);
    const pFlap = smoothstep(0.28, 0.70, progress);
    const pContents = smoothstep(0.55, 1.0, progress);

    if (bellyBand) {
      const bx = bellyBasePos.x + 0.168 * pOver;
      const by = bellyBasePos.y + 0.116 * pUp * (1 - pDown);
      const bz = bellyBasePos.z - 0.012 * pOver;
      bellyBand.position.set(bx, by, bz);
      bellyBand.rotation.set(0, (-10 * Math.PI / 180) * pDown, 0);
    }

    if (flapPivot) {
      flapPivot.rotation.set((-115 * Math.PI / 180) * pFlap, 0, 0);
    }

    if (contentsNode) {
      contentsNode.position.set(
        contentsBasePos.x,
        contentsBasePos.y + 0.056 * pContents,
        contentsBasePos.z,
      );
    }

    for (const p of packNodes) {
      const stagger = smoothstep(0.58 + p.idx * 0.03, 0.96, progress);
      p.node.position.set(
        p.basePos.x,
        p.basePos.y + 0.018 * stagger,
        p.basePos.z,
      );
    }

    if (promoNode) {
      promoNode.position.set(
        promoBasePos.x,
        promoBasePos.y + 0.024 * pContents,
        promoBasePos.z + 0.006 * pContents,
      );
    }

    if (d20Attached) {
      d20Attached.node.position.set(
        d20Attached.basePos.x,
        d20Attached.basePos.y + 0.026 * pContents,
        d20Attached.basePos.z,
      );
      d20Attached.node.rotation.set(0, pContents * 1.45, 0);
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      frontTex.dispose();
      sideTex.dispose();
      bandTex.dispose();
      promoCard.dispose();
      innerPackMaps.dispose();
      frontMat.dispose();
      sideMat.dispose();
      bandMat.dispose();
      innerMat.dispose();
      innerPackMat.dispose();
      d20Attached?.dispose();
    },
  };
}
