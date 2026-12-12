import * as THREE from "three";
import { fetchImageCors } from "./fetch-image-cors";
import type { SealedProductSkin } from "./product-spec";
import {
  createCardFaceMaterial,
  loadCachedGlbTemplate,
  paintRetailPanelTexture,
  smoothstep,
} from "./baked-helpers";

export const BAKED_THEME_BOOSTER_MODEL_URL = "/models/sealed/theme_booster.glb";

const NATIVE_W = 0.092;
const NATIVE_H = 0.172;
const TARGET_W = 1.12;

export interface BakedThemeBoosterInstance {
  readonly group: THREE.Group;
  setOpenProgress(progress: number): void;
  dispose(): void;
}

export function loadBakedThemeBoosterTemplate(): Promise<THREE.Group> {
  return loadCachedGlbTemplate(BAKED_THEME_BOOSTER_MODEL_URL);
}

/**
 * Baked 3D Theme Booster (`theme_booster.glb`) — tall 35-card gusseted retail
 * hang-pack with punched peg header, peeling top tear strip, and seated 35-card
 * brick + 3 pulled hero cards that emerge and fan out smoothly on open.
 */
export async function createBakedThemeBoosterInstance(
  skin: SealedProductSkin,
): Promise<BakedThemeBoosterInstance> {
  const uniformScale = TARGET_W / NATIVE_W;

  const [template, artImg, symbolImg] = await Promise.all([
    loadBakedThemeBoosterTemplate(),
    skin.artUrl ? fetchImageCors(skin.artUrl) : Promise.resolve(null),
    skin.symbolUrl ? fetchImageCors(skin.symbolUrl) : Promise.resolve(null),
  ]);

  const cardUrls = skin.dropCardUrls ?? [];
  const heroCards = await Promise.all(
    Array.from({ length: 3 }, (_, i) =>
      createCardFaceMaterial(
        cardUrls[i] ?? (i === 0 ? skin.commanderCardUrl : null) ?? null,
        skin,
        artImg,
        i === 1,
        true,
      ),
    ),
  );

  const pouchTex = paintRetailPanelTexture({
    width: 768,
    height: 1024,
    skin,
    artImg,
    symbolImg,
    badgeText: skin.retailBadgeOverride ?? "THEME BOOSTER",
    subtitleText: skin.contentsLineOverride ?? "35 CARDS",
  });
  const backerTex = paintRetailPanelTexture({
    width: 768,
    height: 1024,
    skin,
    artImg,
    symbolImg,
    badgeText: skin.setCode,
    darkBackdrop: true,
  });

  const pouchMat = new THREE.MeshPhysicalMaterial({
    map: pouchTex.texture,
    roughness: 0.28,
    metalness: 0.35,
    clearcoat: 0.52,
    clearcoatRoughness: 0.16,
  });
  const backerMat = new THREE.MeshStandardMaterial({
    map: backerTex.texture,
    roughness: 0.56,
    metalness: 0.06,
  });
  const tearCapMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.72,
    roughness: 0.24,
  });
  const innerMat = new THREE.MeshStandardMaterial({
    color: 0x15171d,
    roughness: 0.82,
    metalness: 0.02,
  });
  const brickEdgeMat = new THREE.MeshStandardMaterial({
    color: 0xd6cfc2,
    roughness: 0.7,
    metalness: 0.02,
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

  const mapMaterialByName = (name: string): THREE.Material => {
    const n = name.toLowerCase();
    if (n.includes("pouchmat")) return pouchMat;
    if (n.includes("backermat") || n.includes("backerheadermat")) return backerMat;
    if (n.includes("tearcap")) return tearCapMat;
    return innerMat;
  };

  cloned.traverse((node) => {
    const lower = node.name.toLowerCase();
    if (lower.endsWith("_toptearstrip")) {
      tearStrip = node;
      tearBasePos = node.position.clone();
    }
    if (node instanceof THREE.Mesh) {
      node.material = Array.isArray(node.material)
        ? node.material.map((m) => mapMaterialByName(m?.name ?? ""))
        : mapMaterialByName(node.material?.name ?? "");
    }
  });

  // Build the 35-card stack + 3 pulled hero cards seated inside the pouch
  // (hidden until the top tear strip opens so zero cards ever clip through closed foil).
  const cardTray = new THREE.Group();
  cardTray.visible = false;
  cardTray.position.set(0, 0.068, 0.002);
  wrapper.add(cardTray);

  const brickGeo = new THREE.BoxGeometry(0.063, 0.088, 0.0105);
  const brickMesh = new THREE.Mesh(brickGeo, brickEdgeMat);
  brickMesh.position.set(0, 0, -0.004);
  cardTray.add(brickMesh);

  const cardGeo = new THREE.BoxGeometry(0.063, 0.088, 0.0005);
  const heroMeshes: THREE.Mesh[] = [];
  for (let i = 0; i < 3; i += 1) {
    // BoxGeometry material order: +X, -X, +Y, -Y, +Z (front), -Z (back)
    const mesh = new THREE.Mesh(cardGeo, [
      brickEdgeMat,
      brickEdgeMat,
      brickEdgeMat,
      brickEdgeMat,
      heroCards[i]!.material,
      innerMat,
    ]);
    mesh.position.set(0, 0, 0.002 + i * 0.0009);
    cardTray.add(mesh);
    heroMeshes.push(mesh);
  }

  const setOpenProgress = (progress: number): void => {
    const pMouth = smoothstep(0.0, 0.34, progress);
    const pSlide = smoothstep(0.20, 0.78, progress);
    const pFan = smoothstep(0.72, 1.0, progress);

    if (tearStrip) {
      tearStrip.position.set(
        tearBasePos.x + 0.056 * pMouth,
        tearBasePos.y + 0.024 * pMouth,
        tearBasePos.z + 0.008 * pMouth,
      );
      tearStrip.rotation.set(0, 0, (-38 * Math.PI / 180) * pMouth);
      tearStrip.visible = pMouth < 0.96;
    }

    cardTray.visible = pSlide > 0.04;
    if (cardTray.visible) {
      cardTray.position.set(0, 0.068 + 0.094 * pSlide, 0.002);
      for (let i = 0; i < heroMeshes.length; i += 1) {
        const mesh = heroMeshes[i]!;
        const t = i - 1; // -1, 0, +1
        mesh.position.set(
          t * 0.022 * pFan,
          (1 - Math.abs(t)) * 0.008 * pFan,
          0.002 + i * 0.0009,
        );
        mesh.rotation.set(0, 0, -(t * 11 * Math.PI / 180) * pFan);
      }
    }
  };

  return {
    group,
    setOpenProgress,
    dispose() {
      pouchTex.dispose();
      backerTex.dispose();
      pouchMat.dispose();
      backerMat.dispose();
      tearCapMat.dispose();
      innerMat.dispose();
      brickEdgeMat.dispose();
      brickGeo.dispose();
      cardGeo.dispose();
      for (const c of heroCards) c.dispose();
    },
  };
}
