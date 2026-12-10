import * as THREE from "three";
import { fetchImageCors } from "./fetch-image-cors";
import type { SealedProductSkin } from "./product-spec";
import {
  createCardFaceMaterial,
  loadCachedGlbTemplate,
  paintRetailPanelTexture,
  smoothstep,
} from "./baked-helpers";

export const BAKED_SECRET_LAIR_MODEL_URL =
  "/models/sealed/secret_lair_sleeve.glb";

const NATIVE_W = 0.156;
const NATIVE_H = 0.122;
const TARGET_W = 1.58;

export interface BakedSecretLairInstance {
  readonly group: THREE.Group;
  setOpenProgress(progress: number): void;
  dispose(): void;
}

export function loadBakedSecretLairTemplate(): Promise<THREE.Group> {
  return loadCachedGlbTemplate(BAKED_SECRET_LAIR_MODEL_URL);
}

/**
 * Baked 3D Secret Lair Drop Series Flat Mailer Envelope v2 (`secret_lair_sleeve.glb`) —
 * matte-obsidian archival cardstock mailer with gold tear strip, thin top flap,
 * inner foil pouch, and 5 fanned drop cards skinned with the real opened card art.
 */
export async function createBakedSecretLairInstance(
  skin: SealedProductSkin,
): Promise<BakedSecretLairInstance> {
  const uniformScale = TARGET_W / NATIVE_W;

  const [template, artImg, symbolImg] = await Promise.all([
    loadBakedSecretLairTemplate(),
    skin.artUrl ? fetchImageCors(skin.artUrl) : Promise.resolve(null),
    skin.symbolUrl ? fetchImageCors(skin.symbolUrl) : Promise.resolve(null),
  ]);

  const cardUrls = skin.dropCardUrls ?? [];
  const cardMats = await Promise.all(
    Array.from({ length: 5 }, (_, i) =>
      createCardFaceMaterial(
        cardUrls[i] ?? skin.commanderCardUrl ?? null,
        skin,
        artImg,
        true,
      ),
    ),
  );

  const envTex = paintRetailPanelTexture({
    width: 1024,
    height: 800,
    skin,
    artImg,
    symbolImg,
    badgeText: skin.retailBadgeOverride ?? "SECRET LAIR DROP SERIES",
    subtitleText: skin.contentsLineOverride ?? "ARCHIVAL FOIL DROP",
    darkBackdrop: true,
    insetArt: true,
  });

  const envFrontMat = new THREE.MeshPhysicalMaterial({
    map: envTex.texture,
    roughness: 0.62,
    metalness: 0.05,
    clearcoat: 0.12,
  });
  const obsidianStockMat = new THREE.MeshStandardMaterial({
    color: 0x111218,
    roughness: 0.72,
    metalness: 0.04,
  });
  const tearStripMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.88,
    roughness: 0.2,
    clearcoat: 0.5,
  });
  const innerSleeveMat = new THREE.MeshPhysicalMaterial({
    color: 0x161820,
    roughness: 0.58,
    metalness: 0.14,
  });

  const cloned = template.clone(true);
  const group = new THREE.Group();
  const wrapper = new THREE.Group();
  wrapper.scale.setScalar(uniformScale);
  wrapper.position.set(0, (-NATIVE_H * 0.5) * uniformScale, 0);
  wrapper.add(cloned);
  group.add(wrapper);

  let tearStrip: THREE.Object3D | null = null;
  let tearBasePos = new THREE.Vector3();
  let flapPivot: THREE.Object3D | null = null;
  let sleeveNode: THREE.Object3D | null = null;
  let sleeveBasePos = new THREE.Vector3();
  let dropTray: THREE.Object3D | null = null;
  let trayBasePos = new THREE.Vector3();
  const cards: Array<{ node: THREE.Object3D; basePos: THREE.Vector3; idx: number }> = [];

  const mapMaterialByName = (name: string): THREE.Material => {
    const n = name.toLowerCase();
    if (n.includes("envfrontmat")) return envFrontMat;
    if (n.includes("tearstrip")) return tearStripMat;
    if (n.includes("innerfoilpouch")) return innerSleeveMat;
    const cm = n.match(/dropcard_(\d+)/);
    if (cm) {
      const idx = Math.max(0, Math.min(4, Number.parseInt(cm[1] ?? "1", 10) - 1));
      return cardMats[idx]?.material ?? cardMats[0]!.material;
    }
    return obsidianStockMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.endsWith("_tearstrip")) {
      tearStrip = node;
      tearBasePos = node.position.clone();
    } else if (lower.endsWith("_flappivot")) {
      flapPivot = node;
    } else if (lower.endsWith("_sleevenode")) {
      sleeveNode = node;
      sleeveBasePos = node.position.clone();
    } else if (lower.endsWith("_droptray")) {
      dropTray = node;
      trayBasePos = node.position.clone();
    } else if (lower.includes("_card_")) {
      const m = lower.match(/_card_(\d+)/);
      const idx = m ? Number.parseInt(m[1] ?? "1", 10) - 1 : cards.length;
      cards.push({ node, basePos: node.position.clone(), idx });
    }
    if (node instanceof THREE.Mesh) {
      node.material = Array.isArray(node.material)
        ? node.material.map((m) => mapMaterialByName(m?.name ?? ""))
        : mapMaterialByName(node.material?.name ?? "");
    }
  });

  const setOpenProgress = (progress: number): void => {
    const pTear = smoothstep(0.0, 0.28, progress);
    const pFlap = smoothstep(0.14, 0.50, progress);
    const pSleeve = smoothstep(0.32, 0.76, progress);
    const pCards = smoothstep(0.40, 0.88, progress);
    const pFan = smoothstep(0.68, 1.0, progress);

    if (tearStrip) {
      tearStrip.position.set(
        tearBasePos.x + 0.14 * pTear,
        tearBasePos.y + 0.014 * pTear,
        tearBasePos.z + 0.012 * pTear,
      );
      tearStrip.rotation.set(0, 0, (-22 * Math.PI / 180) * pTear);
      tearStrip.visible = pTear < 0.96;
    }

    if (flapPivot) {
      flapPivot.rotation.set((-115 * Math.PI / 180) * pFlap, 0, 0);
    }

    if (sleeveNode) {
      sleeveNode.position.set(
        sleeveBasePos.x,
        sleeveBasePos.y + 0.044 * pSleeve,
        sleeveBasePos.z,
      );
    }

    if (dropTray) {
      dropTray.position.set(
        trayBasePos.x,
        trayBasePos.y + 0.092 * pCards,
        trayBasePos.z,
      );
    }

    for (const c of cards) {
      const t = (c.idx - 2) / 2; // -1 .. +1
      c.node.position.set(
        c.basePos.x + t * 0.044 * pFan,
        c.basePos.y + (1 - Math.abs(t)) * 0.012 * pFan,
        c.basePos.z + c.idx * 0.0005,
      );
      c.node.rotation.set(0, 0, -(t * 24 * Math.PI / 180) * pFan);
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      envTex.dispose();
      envFrontMat.dispose();
      obsidianStockMat.dispose();
      tearStripMat.dispose();
      innerSleeveMat.dispose();
      for (const c of cardMats) c.dispose();
    },
  };
}
