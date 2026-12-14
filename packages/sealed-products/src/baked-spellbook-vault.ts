import * as THREE from "three";
import { fetchImageCors } from "./fetch-image-cors";
import type { SealedProductSkin } from "./product-spec";
import {
  createCardFaceMaterial,
  loadCachedGlbTemplate,
  paintRetailPanelTexture,
  smoothstep,
} from "./baked-helpers";
import {
  replaceWithCosmeticD20,
  type AttachedCosmeticD20,
} from "./d20-attachment";

export const BAKED_SPELLBOOK_VAULT_MODEL_URL =
  "/models/sealed/spellbook_vault.glb";

const NATIVE_W = 0.132;
const NATIVE_H = 0.184;
const TARGET_W = 1.36;

export interface BakedSpellbookVaultInstance {
  readonly group: THREE.Group;
  setOpenProgress(progress: number): void;
  dispose(): void;
}

export function loadBakedSpellbookVaultTemplate(): Promise<THREE.Group> {
  return loadCachedGlbTemplate(BAKED_SPELLBOOK_VAULT_MODEL_URL);
}

/**
 * Baked 3D From the Vault / Signature Spellbook Tome (`spellbook_vault.glb`) —
 * hardcover Collector's tome with gold spine ribs, gilded edges, recessed velvet
 * card well & D20 pocket, 3 pulled foil cards, and the player's actual equipped /
 * default Spellwake 3D D20 dice!
 */
export async function createBakedSpellbookVaultInstance(
  skin: SealedProductSkin,
): Promise<BakedSpellbookVaultInstance> {
  const uniformScale = TARGET_W / NATIVE_W;

  const [template, artImg, symbolImg] = await Promise.all([
    loadBakedSpellbookVaultTemplate(),
    skin.artUrl ? fetchImageCors(skin.artUrl) : Promise.resolve(null),
    skin.symbolUrl ? fetchImageCors(skin.symbolUrl) : Promise.resolve(null),
  ]);

  const cardUrls = skin.dropCardUrls ?? [];
  const foilCards = await Promise.all(
    Array.from({ length: 3 }, (_, i) =>
      createCardFaceMaterial(
        cardUrls[i] ?? (i === 0 ? skin.commanderCardUrl : null) ?? null,
        skin,
        artImg,
        true,
      ),
    ),
  );

  const coverTex = paintRetailPanelTexture({
    width: 768,
    height: 1024,
    skin,
    artImg,
    symbolImg,
    badgeText: skin.retailBadgeOverride ?? "SIGNATURE SPELLBOOK",
    subtitleText: skin.contentsLineOverride ?? "FOIL COLLECTOR'S VAULT",
    darkBackdrop: true,
    insetArt: true,
  });

  const coverMat = new THREE.MeshPhysicalMaterial({
    map: coverTex.texture,
    roughness: 0.44,
    metalness: 0.14,
    clearcoat: 0.26,
  });
  const spineMat = new THREE.MeshStandardMaterial({
    color: skin.trimColor,
    roughness: 0.52,
    metalness: 0.1,
  });
  const velvetMat = new THREE.MeshStandardMaterial({
    color: 0x160e18,
    roughness: 0.92,
    metalness: 0.02,
  });
  const goldMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.94,
    roughness: 0.18,
    clearcoat: 0.6,
  });

  const cloned = template.clone(true);
  const group = new THREE.Group();
  const wrapper = new THREE.Group();
  wrapper.scale.setScalar(uniformScale);
  wrapper.position.set(0, (-NATIVE_H * 0.5) * uniformScale, 0);
  wrapper.add(cloned);
  group.add(wrapper);

  let coverPivot: THREE.Object3D | null = null;
  let d20Placeholder: THREE.Object3D | null = null;
  let d20Attached: AttachedCosmeticD20 | null = null;
  const vaultCards: Array<{ node: THREE.Object3D; basePos: THREE.Vector3; idx: number }> = [];

  const mapMaterialByName = (name: string): THREE.Material => {
    const n = name.toLowerCase();
    if (n.includes("covermat")) return coverMat;
    if (n.includes("spinemat")) return spineMat;
    if (n.includes("goldrib") || n.includes("gildededge")) return goldMat;
    const cm = n.match(/foilcard_(\d+)/);
    if (cm) {
      const idx = Math.max(0, Math.min(2, Number.parseInt(cm[1] ?? "1", 10) - 1));
      return foilCards[idx]?.material ?? foilCards[0]!.material;
    }
    return velvetMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.endsWith("_coverpivot")) {
      coverPivot = node;
    } else if (lower.endsWith("_vaultd20")) {
      d20Placeholder = node;
    } else if (lower.includes("_vaultcard_")) {
      const m = lower.match(/_vaultcard_(\d+)/);
      const idx = m ? Number.parseInt(m[1] ?? "1", 10) - 1 : vaultCards.length;
      vaultCards.push({ node, basePos: node.position.clone(), idx });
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
    const pCover = smoothstep(0.0, 0.58, progress);
    const pLift = smoothstep(0.35, 0.66, progress);
    const pFan = smoothstep(0.60, 1.0, progress);

    if (coverPivot) {
      coverPivot.rotation.set(0, (-122 * Math.PI / 180) * pCover, 0);
    }

    // Staged forward +Z lift out of the 17mm velvet card well before fanning!
    for (const c of vaultCards) {
      const t = c.idx - 1; // -1, 0, +1
      c.node.position.set(
        c.basePos.x + t * 0.016 * pFan,
        c.basePos.y + 0.018 * pFan,
        c.basePos.z + 0.024 * pLift + c.idx * 0.001,
      );
      c.node.rotation.set(0, 0, -(t * 9.5 * Math.PI / 180) * pFan);
    }

    if (d20Attached) {
      d20Attached.node.position.set(
        d20Attached.basePos.x,
        d20Attached.basePos.y,
        d20Attached.basePos.z + 0.022 * pLift,
      );
      d20Attached.node.rotation.set(pFan * 0.4, pFan * 1.4, 0);
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      coverTex.dispose();
      coverMat.dispose();
      spineMat.dispose();
      velvetMat.dispose();
      goldMat.dispose();
      for (const c of foilCards) c.dispose();
      d20Attached?.dispose();
    },
  };
}
