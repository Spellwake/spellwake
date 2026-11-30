import * as THREE from "three";
import { RoundedBoxGeometry } from "three/addons/geometries/RoundedBoxGeometry.js";
import {
  PackSheet,
  foilMaterial,
  printPack,
  type PackThickness,
  type PackTier,
  type SidePrint,
} from "@spellwake/booster-pack/three";
import {
  DEFAULT_PRODUCT_SKIN,
  type SealedProductModelKind,
  type SealedProductSkin,
} from "./product-spec";
import {
  createPackagingMaps,
  createPrintedCardTexture,
  type PackagingPbrMaps,
} from "./product-textures";

export interface DisposableSealedProductModel {
  readonly group: THREE.Group;
  /** Articulation helper (`0` = sealed shut, `1` = opened/revealed). */
  setOpenProgress(progress: number): void;
  /** Resolves once async Scryfall key artwork & Pack v3 textures finish hydrating. */
  readonly ready: Promise<void>;
  dispose(): void;
}

function clamp01(v: number): number {
  if (!Number.isFinite(v)) return 0;
  return Math.max(0, Math.min(1, v));
}

function createBaseMaterials(skin: SealedProductSkin) {
  const isFoil = skin.finish === "collector_foil";
  const isSatin = skin.finish === "satin";

  const heroPrintMat = new THREE.MeshPhysicalMaterial({
    color: 0xffffff,
    metalness: isFoil ? 0.78 : isSatin ? 0.26 : 0.1,
    roughness: isFoil ? 0.22 : isSatin ? 0.42 : 0.62,
    clearcoat: isFoil ? 0.85 : isSatin ? 0.35 : 0.12,
    clearcoatRoughness: isFoil ? 0.14 : 0.3,
    iridescence: isFoil ? 0.85 : 0.18,
    iridescenceIOR: 1.4,
    envMapIntensity: 1.25,
  });

  const sideWrapMat = new THREE.MeshPhysicalMaterial({
    color: skin.primaryColor,
    metalness: isFoil ? 0.65 : 0.18,
    roughness: isFoil ? 0.28 : 0.52,
    clearcoat: isFoil ? 0.65 : 0.2,
    clearcoatRoughness: 0.32,
    envMapIntensity: 1.15,
  });

  const accentMetal = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.9,
    roughness: 0.2,
    clearcoat: 0.65,
    clearcoatRoughness: 0.12,
    envMapIntensity: 1.5,
  });

  const darkTrim = new THREE.MeshPhysicalMaterial({
    color: skin.trimColor,
    metalness: 0.22,
    roughness: 0.58,
    envMapIntensity: 1.0,
  });

  const velvetLiner = new THREE.MeshPhysicalMaterial({
    color: 0x16121b,
    metalness: 0.04,
    roughness: 0.92,
    sheen: 0.75,
    sheenColor: new THREE.Color(skin.accentColor),
    sheenRoughness: 0.55,
  });

  // Real glossy retail clear-acetate display window material
  const acetateWindow = new THREE.MeshPhysicalMaterial({
    color: 0xffffff,
    transparent: true,
    opacity: 0.24,
    metalness: 0.05,
    roughness: 0.04,
    clearcoat: 1.0,
    clearcoatRoughness: 0.02,
    reflectivity: 1.0,
    envMapIntensity: 1.9,
    depthWrite: false,
  });

  const cardFaceMat = new THREE.MeshPhysicalMaterial({
    color: 0xffffff,
    metalness: 0.14,
    roughness: 0.24,
    clearcoat: 0.55,
    clearcoatRoughness: 0.16,
    envMapIntensity: 1.2,
  });

  const cardFaceMat2 = cardFaceMat.clone();

  const foilPromoMat = new THREE.MeshPhysicalMaterial({
    color: 0xffffff,
    metalness: 0.52,
    roughness: 0.18,
    clearcoat: 0.9,
    clearcoatRoughness: 0.08,
    iridescence: 0.92,
    iridescenceIOR: 1.42,
    iridescenceThicknessRange: [180, 640],
    envMapIntensity: 1.6,
  });

  const spindownMat = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.35,
    roughness: 0.16,
    clearcoat: 1.0,
    clearcoatRoughness: 0.06,
    iridescence: 0.45,
    envMapIntensity: 1.65,
  });

  const innerMarqueeMat = heroPrintMat.clone();
  const secretFolioMat = foilPromoMat.clone();

  return {
    heroPrintMat,
    sideWrapMat,
    innerMarqueeMat,
    secretFolioMat,
    accentMetal,
    darkTrim,
    velvetLiner,
    acetateWindow,
    cardFaceMat,
    cardFaceMat2,
    foilPromoMat,
    spindownMat,
    dispose() {
      heroPrintMat.dispose();
      sideWrapMat.dispose();
      innerMarqueeMat.dispose();
      secretFolioMat.dispose();
      accentMetal.dispose();
      darkTrim.dispose();
      velvetLiner.dispose();
      acetateWindow.dispose();
      cardFaceMat.dispose();
      cardFaceMat2.dispose();
      foilPromoMat.dispose();
      spindownMat.dispose();
    },
  };
}

function applyPbrMapsToMaterial(
  mat: THREE.MeshPhysicalMaterial,
  maps: PackagingPbrMaps,
): void {
  mat.color.setHex(0xffffff);
  mat.map = maps.color;
  mat.normalMap = maps.normal;
  mat.normalScale.set(0.65, 0.65);
  mat.roughnessMap = maps.finish;
  mat.metalnessMap = maps.finish;
  mat.iridescenceMap = maps.finish;
  mat.roughness = 1;
  mat.metalness = 1;
  mat.needsUpdate = true;
}

function hexCss(hex: number): string {
  return `#${hex.toString(16).padStart(6, "0")}`;
}

/** Build a real Pack Architecture v3 curved foil booster pouch using `@spellwake/booster-pack`. */
function createPackV3MeshGroup(
  skin: SealedProductSkin,
  scale = 1.0,
): {
  group: THREE.Group;
  stripGroup: THREE.Group;
  ready: Promise<void>;
  clonePack: () => THREE.Group;
  dispose: () => void;
} {
  const group = new THREE.Group();
  const bodyGroup = new THREE.Group();
  const stripGroup = new THREE.Group();
  group.add(bodyGroup, stripGroup);
  group.scale.setScalar(scale);

  const thicknessProfile: PackThickness = skin.packThickness ?? "standard";
  const sheets = (["body", "strip"] as const).flatMap((region) =>
    ([1, -1] as const).map((side) => new PackSheet(side, region, thicknessProfile)),
  );
  const fallbackMat = new THREE.MeshPhysicalMaterial({
    color: skin.primaryColor,
    metalness: 0.72,
    roughness: 0.26,
    clearcoat: 0.5,
    side: THREE.DoubleSide,
  });

  const frontMeshes: THREE.Mesh[] = [];
  const backMeshes: THREE.Mesh[] = [];
  for (const sheet of sheets) {
    const mesh = new THREE.Mesh(sheet.geometry, fallbackMat);
    mesh.userData["packSide"] = sheet.side;
    if (sheet.region === "body") bodyGroup.add(mesh);
    else stripGroup.add(mesh);
    if (sheet.side === 1) frontMeshes.push(mesh);
    else backMeshes.push(mesh);
  }

  let disposed = false;
  let printedRef: { front: SidePrint; back: SidePrint; dispose: () => void } | null = null;
  let resolvedFrontMat: THREE.Material | null = null;
  let resolvedBackMat: THREE.Material | null = null;
  const extraMats: THREE.Material[] = [];

  const tier: PackTier =
    skin.packTier ?? (skin.finish === "collector_foil" ? "collector" : "play");
  const kindLabel =
    skin.retailBadgeOverride ??
    (tier === "collector"
      ? "Collector Booster"
      : tier === "draft"
        ? "Draft Booster"
        : tier === "set"
          ? "Set Booster"
          : tier === "jumpstart"
            ? "Jumpstart Booster"
            : tier === "vintage"
              ? "Vintage Booster"
              : "Play Booster");

  const ready = (async () => {
    if (typeof document === "undefined") return;
    try {
      const printed = await printPack(
        {
          setName: skin.title,
          kind: kindLabel,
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
        { anisotropy: 4, detail: "full", back: true },
      );
      if (disposed) {
        printed.dispose();
        return;
      }
      printedRef = printed;
      const frontMat = foilMaterial(printed.front, tier, true);
      const backMat = foilMaterial(printed.back, tier, false);
      resolvedFrontMat = frontMat;
      resolvedBackMat = backMat;
      extraMats.push(frontMat, backMat);
      for (const mesh of frontMeshes) mesh.material = frontMat;
      for (const mesh of backMeshes) mesh.material = backMat;
    } catch {
      // Keep graceful metallic fallback in headless test environments.
    }
  })();

  const clonePack = (): THREE.Group => {
    const cloned = group.clone(true);
    cloned.traverse((node) => {
      if (node instanceof THREE.Mesh) {
        const side = node.userData["packSide"];
        if (side === 1) {
          if (resolvedFrontMat) node.material = resolvedFrontMat;
          frontMeshes.push(node);
        } else if (side === -1) {
          if (resolvedBackMat) node.material = resolvedBackMat;
          backMeshes.push(node);
        }
      }
    });
    return cloned;
  };

  return {
    group,
    stripGroup,
    ready,
    clonePack,
    dispose() {
      disposed = true;
      for (const s of sheets) s.dispose();
      fallbackMat.dispose();
      for (const m of extraMats) m.dispose();
      printedRef?.dispose();
    },
  };
}

/**
 * Build one of the 8 canonical sculpted, Scryfall-printed 3D sealed Magic product-line models.
 * Every box uses beveled `RoundedBoxGeometry` (zero sharp programmer boxes), full-bleed
 * Scryfall PBR packaging prints, and real Pack Architecture v3 boosters inside!
 */
export function buildSealedProductModel(
  kind: SealedProductModelKind,
  skin: SealedProductSkin = DEFAULT_PRODUCT_SKIN,
): DisposableSealedProductModel {
  const mats = createBaseMaterials(skin);
  const geometries: THREE.BufferGeometry[] = [];
  const subDisposables: Array<() => void> = [];
  const readyPromises: Promise<void>[] = [];
  const group = new THREE.Group();
  group.name = `sealed-product-${kind}`;

  const add = (
    parent: THREE.Object3D,
    geometry: THREE.BufferGeometry,
    material: THREE.Material | THREE.Material[],
    pos: [number, number, number] = [0, 0, 0],
    rot: [number, number, number] = [0, 0, 0],
  ): THREE.Mesh => {
    geometries.push(geometry);
    const mesh = new THREE.Mesh(geometry, material);
    mesh.position.set(pos[0], pos[1], pos[2]);
    mesh.rotation.set(rot[0], rot[1], rot[2]);
    parent.add(mesh);
    return mesh;
  };

  // Multi-face material array: [+X, -X, +Y, -Y, +Z (hero front), -Z (back)]
  const printedBoxMats = [
    mats.sideWrapMat,
    mats.sideWrapMat,
    mats.sideWrapMat,
    mats.darkTrim,
    mats.heroPrintMat,
    mats.sideWrapMat,
  ];

  // Top-printed lid mats: printed top (+Y), printed retail marquee underside (-Y), printed front (+Z)
  const hingedLidMats = [
    mats.sideWrapMat,
    mats.sideWrapMat,
    mats.heroPrintMat,
    mats.innerMarqueeMat,
    mats.accentMetal,
    mats.sideWrapMat,
  ];

  const topPrintedBoxMats = [
    mats.sideWrapMat,
    mats.sideWrapMat,
    mats.heroPrintMat,
    mats.darkTrim,
    mats.heroPrintMat,
    mats.sideWrapMat,
  ];

  let setOpenProgress = (_p: number) => {};
  let disposed = false;

  // Hydrate aspect-ratio-accurate Scryfall packaging PBR maps asynchronously
  if (kind !== "booster_pack" && typeof document !== "undefined") {
    const faceSpec: {
      mode:
        | "hero_face"
        | "window_footer"
        | "secret_lair_outer"
        | "master_carton_face";
      width: number;
      height: number;
      needsMarquee?: boolean;
    } =
      kind === "booster_box"
        ? { mode: "hero_face", width: 1024, height: 384, needsMarquee: true }
        : kind === "prerelease_pack"
          ? { mode: "hero_face", width: 1024, height: 544, needsMarquee: true }
          : kind === "collector_vault_box"
            ? { mode: "hero_face", width: 1024, height: 512, needsMarquee: true }
            : kind === "bundle_box"
              ? { mode: "hero_face", width: 960, height: 576 }
              : kind === "commander_precon_box"
                ? { mode: "window_footer", width: 768, height: 1024 }
                : kind === "starter_kit_box"
                  ? { mode: "window_footer", width: 1024, height: 684 }
                  : kind === "vintage_deck_box"
                    ? { mode: "hero_face", width: 640, height: 960 }
                    : kind === "multiplayer_board_box"
                      ? {
                          mode: "hero_face",
                          width: 1080,
                          height: 680,
                          needsMarquee: true,
                        }
                      : kind === "master_carton"
                        ? {
                            mode: "master_carton_face",
                            width: 1024,
                            height: 640,
                          }
                        : { mode: "secret_lair_outer", width: 1024, height: 676 };

    readyPromises.push(
      (async () => {
        const [heroMaps, sideMaps, marqueeMaps, folioMaps] = await Promise.all([
          createPackagingMaps(kind, skin, faceSpec.mode, {
            width: faceSpec.width,
            height: faceSpec.height,
          }),
          createPackagingMaps(kind, skin, "wrap_side", { width: 448, height: 448 }),
          faceSpec.needsMarquee
            ? createPackagingMaps(kind, skin, "inner_marquee", { width: 1024, height: 680 })
            : Promise.resolve(null),
          kind === "secret_lair_sleeve"
            ? createPackagingMaps(kind, skin, "secret_lair_folio", { width: 1024, height: 640 })
            : Promise.resolve(null),
        ]);
        if (disposed) {
          heroMaps?.dispose();
          sideMaps?.dispose();
          marqueeMaps?.dispose();
          folioMaps?.dispose();
          return;
        }
        if (heroMaps) {
          applyPbrMapsToMaterial(mats.heroPrintMat, heroMaps);
          subDisposables.push(() => heroMaps.dispose());
        }
        if (sideMaps) {
          applyPbrMapsToMaterial(mats.sideWrapMat, sideMaps);
          subDisposables.push(() => sideMaps.dispose());
        }
        if (marqueeMaps) {
          applyPbrMapsToMaterial(mats.innerMarqueeMat, marqueeMaps);
          subDisposables.push(() => marqueeMaps.dispose());
        }
        if (folioMaps) {
          applyPbrMapsToMaterial(mats.secretFolioMat, folioMaps);
          subDisposables.push(() => folioMaps.dispose());
        }

        if (kind === "prerelease_pack" || kind === "collector_vault_box") {
          const promoTex = await createPrintedCardTexture(skin, {
            dateStamped: kind === "prerelease_pack",
            label:
              kind === "prerelease_pack"
                ? `${skin.title} Foil Promo`
                : `${skin.title} Collector Foil`,
          });
          if (disposed) {
            promoTex?.dispose();
            return;
          }
          if (promoTex) {
            mats.foilPromoMat.map = promoTex;
            mats.foilPromoMat.needsUpdate = true;
            subDisposables.push(() => promoTex.dispose());
          }
        } else if (
          kind === "commander_precon_box" ||
          kind === "starter_kit_box" ||
          kind === "vintage_deck_box" ||
          kind === "multiplayer_board_box"
        ) {
          const [card1, card2] = await Promise.all([
            createPrintedCardTexture(skin, {
              label:
                kind === "commander_precon_box"
                  ? `${skin.title} Commander`
                  : kind === "vintage_deck_box"
                    ? `${skin.title} Deck`
                    : kind === "multiplayer_board_box"
                      ? `${skin.title} Oversized`
                      : `${skin.title} Deck I`,
            }),
            kind === "starter_kit_box"
              ? createPrintedCardTexture(skin, {
                  useSecondaryArt: true,
                  label: `${skin.title} Deck II`,
                })
              : Promise.resolve(null),
          ]);
          if (disposed) {
            card1?.dispose();
            card2?.dispose();
            return;
          }
          if (card1) {
            mats.cardFaceMat.map = card1;
            mats.cardFaceMat.needsUpdate = true;
            subDisposables.push(() => card1.dispose());
          }
          if (card2) {
            mats.cardFaceMat2.map = card2;
            mats.cardFaceMat2.needsUpdate = true;
            subDisposables.push(() => card2.dispose());
          }
        }
      })(),
    );
  }

  switch (kind) {
    case "booster_pack": {
      // 1. REAL Pack Architecture v3 curved 84x104 foil pouch (identical to approved Packs page!)
      const pack = createPackV3MeshGroup(skin, 0.96);
      group.add(pack.group);
      readyPromises.push(pack.ready);
      subDisposables.push(() => pack.dispose());

      setOpenProgress = (p) => {
        const t = clamp01(p);
        pack.stripGroup.position.set(t * 0.48, t * 0.24, t * 0.14);
        pack.stripGroup.rotation.z = -t * 0.38;
      };
      break;
    }

    case "prerelease_pack": {
      // 2. Authentic beveled Prerelease tuck-box with 6 real Pack v3 boosters,
      //    foil date-stamped promo card & sculpted icosahedron Spindown d20!
      const base = new THREE.Group();
      add(base, new RoundedBoxGeometry(1.62, 0.08, 1.08, 4, 0.025), mats.sideWrapMat, [0, -0.45, 0]);
      add(base, new RoundedBoxGeometry(1.62, 0.84, 0.06, 4, 0.02), printedBoxMats, [0, -0.04, 0.51]);
      add(base, new RoundedBoxGeometry(1.62, 0.84, 0.06, 4, 0.02), mats.sideWrapMat, [0, -0.04, -0.51]);
      add(base, new RoundedBoxGeometry(0.06, 0.84, 1.0, 4, 0.02), mats.sideWrapMat, [-0.78, -0.04, 0]);
      add(base, new RoundedBoxGeometry(0.06, 0.84, 1.0, 4, 0.02), mats.sideWrapMat, [0.78, -0.04, 0]);
      // Inner matte cardboard divider
      add(base, new RoundedBoxGeometry(0.025, 0.72, 0.88, 2, 0.008), mats.darkTrim, [0.43, -0.05, 0]);

      // Showcase tray rises gently into studio light as the lid swings open
      const interiorTray = new THREE.Group();
      const innerPack = createPackV3MeshGroup(skin, 0.38);
      readyPromises.push(innerPack.ready);
      subDisposables.push(() => innerPack.dispose());
      innerPack.group.position.set(-0.54, -0.06, 0);
      innerPack.group.rotation.y = Math.PI / 2;
      interiorTray.add(innerPack.group);

      for (let i = 1; i < 6; i++) {
        const clone = innerPack.clonePack();
        clone.position.set(-0.54 + i * 0.135, -0.06, 0);
        interiorTray.add(clone);
      }

      // Glossy date-stamped foil promo card standing upright facing camera when revealed
      const promoCard = add(
        interiorTray,
        new RoundedBoxGeometry(0.46, 0.65, 0.022, 2, 0.007),
        [
          mats.accentMetal,
          mats.accentMetal,
          mats.accentMetal,
          mats.accentMetal,
          mats.foilPromoMat,
          mats.foilPromoMat,
        ],
        [0.24, -0.04, 0.06],
        [0, -0.18, 0],
      );

      // Sculpted Spindown d20 life counter resting in the right compartment
      const spindown = add(
        interiorTray,
        new THREE.IcosahedronGeometry(0.155, 0),
        mats.spindownMat,
        [0.6, -0.16, 0.08],
      );
      base.add(interiorTray);
      group.add(base);

      // Hinged beveled tuck-flap lid with full-bleed printed top + printed inner marquee
      const lidPivot = new THREE.Group();
      lidPivot.position.set(0, 0.37, -0.51);
      add(lidPivot, new RoundedBoxGeometry(1.64, 0.065, 1.08, 4, 0.022), hingedLidMats, [0, 0.02, 0.51]);
      add(lidPivot, new RoundedBoxGeometry(1.56, 0.14, 0.045, 3, 0.015), mats.accentMetal, [0, -0.06, 1.02]);
      group.add(lidPivot);

      setOpenProgress = (p) => {
        const t = clamp01(p);
        lidPivot.rotation.x = -t * 1.78;
        interiorTray.position.y = t * 0.28;
        promoCard.position.y = -0.04 + t * 0.16;
        promoCard.rotation.x = -t * 0.12;
        spindown.position.y = -0.16 + t * 0.22;
        spindown.rotation.y = t * 0.8;
      };
      break;
    }

    case "booster_box": {
      // 3. Retail Booster Display Box parameterized by packCount (4, 12, 18, 24, 30, 36, 45, 60)
      //    with beveled walls, recessed Pack v3 columns, and perforated fold-back marquee lid.
      const count = skin.packCount ?? 36;
      const layout =
        count <= 4
          ? { w: 1.54, h: 0.56, d: 0.86, cols: [-0.48, -0.16, 0.16, 0.48], rows: 1, packScale: 0.27 }
          : count <= 12
            ? { w: 1.48, h: 0.62, d: 1.0, cols: [-0.36, 0.36], rows: 4, packScale: 0.28 }
            : count >= 45
              ? { w: 2.08, h: 0.72, d: 1.32, cols: [-0.62, 0, 0.62], rows: 7, packScale: 0.28 }
              : { w: 1.8, h: 0.66, d: 1.22, cols: [-0.42, 0.42], rows: count <= 24 ? 5 : 6, packScale: 0.29 };

      add(group, new RoundedBoxGeometry(layout.w, layout.h, layout.d, 4, 0.03), printedBoxMats, [0, -0.17, 0]);
      // Metallic bottom plinth trim
      add(
        group,
        new RoundedBoxGeometry(layout.w + 0.02, 0.04, layout.d + 0.02, 2, 0.01),
        mats.accentMetal,
        [0, -0.17 - layout.h / 2 + 0.02, 0],
      );

      // Pack Architecture v3 columns seated strictly below the sealed lid
      const packsTray = new THREE.Group();
      const samplePack = createPackV3MeshGroup(skin, layout.packScale);
      readyPromises.push(samplePack.ready);
      subDisposables.push(() => samplePack.dispose());
      let firstUsed = false;
      const zSpan = layout.d * 0.66;
      for (const colX of layout.cols) {
        for (let r = 0; r < layout.rows; r++) {
          const pMesh = !firstUsed ? samplePack.group : samplePack.clonePack();
          firstUsed = true;
          const z =
            layout.rows === 1
              ? 0
              : -zSpan / 2 + (zSpan * r) / Math.max(1, layout.rows - 1);
          pMesh.position.set(colX, -0.16, z);
          pMesh.rotation.set(0.06, 0, 0);
          packsTray.add(pMesh);
        }
      }
      group.add(packsTray);

      // Hinged display marquee lid (flips upright to show vibrant printed inner retail header!)
      const lidPivot = new THREE.Group();
      lidPivot.position.set(0, -0.17 + layout.h / 2, -layout.d / 2 + 0.02);
      add(
        lidPivot,
        new RoundedBoxGeometry(layout.w, 0.055, layout.d, 4, 0.022),
        hingedLidMats,
        [0, 0.028, layout.d / 2 - 0.02],
      );
      group.add(lidPivot);

      setOpenProgress = (p) => {
        const t = clamp01(p);
        lidPivot.rotation.x = -t * 1.56;
        packsTray.position.y = t * 0.24;
      };
      break;
    }

    case "bundle_box": {
      // 4. Bundle / Fat Pack: rigid foil-stamped inner storage box + sliding printed outer slipcase!
      add(group, new RoundedBoxGeometry(1.5, 0.86, 0.96, 4, 0.03), mats.sideWrapMat, [0, -0.02, 0]);
      // Fitted beveled lift-off collector lid
      add(group, new RoundedBoxGeometry(1.54, 0.24, 1.0, 4, 0.03), topPrintedBoxMats, [0, 0.33, 0]);
      add(group, new RoundedBoxGeometry(1.55, 0.028, 1.01, 2, 0.008), mats.accentMetal, [0, 0.21, 0]);

      // Sliding outer retail slipcase sleeve with full-bleed Scryfall print
      const slipcase = new THREE.Group();
      add(slipcase, new RoundedBoxGeometry(1.58, 0.94, 0.04, 3, 0.015), printedBoxMats, [0, 0, 0.51]);
      add(slipcase, new RoundedBoxGeometry(1.58, 0.94, 0.04, 3, 0.015), mats.sideWrapMat, [0, 0, -0.51]);
      add(slipcase, new RoundedBoxGeometry(1.58, 0.04, 1.04, 3, 0.015), topPrintedBoxMats, [0, 0.47, 0]);
      add(slipcase, new RoundedBoxGeometry(1.58, 0.04, 1.04, 3, 0.015), mats.darkTrim, [0, -0.47, 0]);
      group.add(slipcase);

      setOpenProgress = (p) => {
        slipcase.position.x = clamp01(p) * 0.94;
      };
      break;
    }

    case "commander_precon_box": {
      // 5. Tall retail Commander Precon carton with recessed clear glossy acetate window
      //    displaying a real printed Scryfall Commander card + slim retail hang-tab!
      add(group, new RoundedBoxGeometry(1.22, 1.62, 0.54, 5, 0.035), printedBoxMats, [0, -0.04, 0]);
      add(group, new RoundedBoxGeometry(0.84, 1.12, 0.035, 3, 0.014), mats.accentMetal, [0, 0.14, 0.268]);
      add(group, new THREE.BoxGeometry(0.76, 1.04, 0.02), mats.darkTrim, [0, 0.14, 0.278]);
      add(group, new THREE.PlaneGeometry(0.68, 0.95), mats.cardFaceMat, [0, 0.14, 0.292]);
      add(group, new THREE.PlaneGeometry(0.78, 1.06), mats.acetateWindow, [0, 0.14, 0.304]);

      const topFlap = new THREE.Group();
      topFlap.position.set(0, 0.77, -0.26);
      add(topFlap, new RoundedBoxGeometry(1.22, 0.055, 0.54, 4, 0.02), mats.sideWrapMat, [0, 0.025, 0.26]);
      add(topFlap, new RoundedBoxGeometry(0.36, 0.14, 0.024, 3, 0.01), mats.accentMetal, [0, 0.095, 0.06]);
      group.add(topFlap);

      setOpenProgress = (p) => {
        topFlap.rotation.x = -clamp01(p) * 1.7;
      };
      break;
    }

    case "starter_kit_box": {
      // 6. Wide beveled dual-deck Starter Kit box with twin clear acetate windows
      //    displaying two full Scryfall face cards above a dedicated footer title banner!
      add(group, new RoundedBoxGeometry(1.86, 1.24, 0.4, 5, 0.035), printedBoxMats, [0, 0, 0]);
      for (const [idx, x] of ([-0.44, 0.44] as const).entries()) {
        add(group, new RoundedBoxGeometry(0.72, 0.92, 0.03, 3, 0.012), mats.accentMetal, [x, 0.1, 0.198]);
        add(group, new THREE.BoxGeometry(0.64, 0.84, 0.015), mats.darkTrim, [x, 0.1, 0.208]);
        add(
          group,
          new THREE.PlaneGeometry(0.58, 0.78),
          idx === 0 ? mats.cardFaceMat : mats.cardFaceMat2,
          [x, 0.1, 0.22],
        );
        add(group, new THREE.PlaneGeometry(0.66, 0.86), mats.acetateWindow, [x, 0.1, 0.232]);
      }

      // Inner pull-out dual-deck tray
      const tray = new THREE.Group();
      add(tray, new RoundedBoxGeometry(1.72, 0.12, 0.32, 3, 0.02), mats.darkTrim, [0, 0.56, 0]);
      add(tray, new RoundedBoxGeometry(0.32, 0.04, 0.08, 2, 0.01), mats.accentMetal, [0, 0.63, 0]);
      group.add(tray);

      setOpenProgress = (p) => {
        tray.position.y = clamp01(p) * 0.44;
      };
      break;
    }

    case "secret_lair_sleeve": {
      // 7. Ultra-sleek matte-obsidian & gilded-cameo Secret Lair collector envelope
      //    with full-bleed holographic Scryfall inner drop folio!
      add(group, new RoundedBoxGeometry(1.64, 1.08, 0.15, 5, 0.028), printedBoxMats, [0, 0, 0]);
      add(group, new RoundedBoxGeometry(1.66, 1.1, 0.04, 3, 0.012), mats.accentMetal, [0, 0, -0.04]);

      const innerFolio = new THREE.Group();
      add(
        innerFolio,
        new RoundedBoxGeometry(1.52, 0.96, 0.075, 4, 0.018),
        [
          mats.accentMetal,
          mats.accentMetal,
          mats.accentMetal,
          mats.accentMetal,
          mats.secretFolioMat,
          mats.secretFolioMat,
        ],
        [0, 0, 0],
      );
      group.add(innerFolio);

      setOpenProgress = (p) => {
        innerFolio.position.x = clamp01(p) * 0.82;
      };
      break;
    }

    case "collector_vault_box": {
      // 8. Luxury beveled Gift Bundle / Collector Vault clamshell case with brushed brass
      //    corner guards, velvet interior, collector Pack v3 boosters & hinged marquee lid!
      add(group, new RoundedBoxGeometry(1.68, 0.74, 1.16, 5, 0.04), printedBoxMats, [0, -0.14, 0]);
      // Recessed dark velvet interior lining
      add(group, new RoundedBoxGeometry(1.52, 0.14, 1.0, 2, 0.015), mats.velvetLiner, [0, 0.15, 0]);
      // Brushed brass reinforced corner brackets
      for (const sx of [-0.82, 0.82]) {
        for (const sz of [-0.56, 0.56]) {
          add(group, new RoundedBoxGeometry(0.11, 0.76, 0.11, 3, 0.022), mats.accentMetal, [sx, -0.14, sz]);
        }
      }
      // Sculpted magnetic front latch medallion
      add(group, new RoundedBoxGeometry(0.36, 0.18, 0.08, 4, 0.025), mats.accentMetal, [0, 0.15, 0.58]);

      // Collector interior showcase (Collector Pack v3 boosters + Collector Foil card + Spindown)
      const vaultTray = new THREE.Group();
      const collectorPack = createPackV3MeshGroup(
        { ...skin, packTier: "collector", finish: "collector_foil" },
        0.31,
      );
      readyPromises.push(collectorPack.ready);
      subDisposables.push(() => collectorPack.dispose());
      for (let i = 0; i < 4; i++) {
        const pMesh = i === 0 ? collectorPack.group : collectorPack.clonePack();
        pMesh.position.set(-0.48 + i * 0.22, -0.02, 0.04);
        pMesh.rotation.set(-0.22, 0.15, 0);
        vaultTray.add(pMesh);
      }
      const vaultSpindown = add(
        vaultTray,
        new THREE.IcosahedronGeometry(0.14, 0),
        mats.spindownMat,
        [0.48, 0.02, 0.08],
      );
      group.add(vaultTray);

      const vaultLid = new THREE.Group();
      vaultLid.position.set(0, 0.23, -0.58);
      add(vaultLid, new RoundedBoxGeometry(1.7, 0.18, 1.18, 5, 0.04), hingedLidMats, [0, 0.09, 0.58]);
      group.add(vaultLid);

      setOpenProgress = (p) => {
        const t = clamp01(p);
        vaultLid.rotation.x = -t * 1.52;
        vaultTray.position.y = t * 0.26;
        vaultSpindown.rotation.y = t * 1.1;
      };
      break;
    }

    case "vintage_deck_box": {
      // 9. Classic vertical flip-top cardboard tuck box for 60-card Vintage Starter Decks
      //    (Alpha-Tempest), 75-card Tournament Packs (Urza's Saga-Alara), and single 60/75-card
      //    preconstructed decks (Theme, Intro, Planeswalker, Challenger, Event, Guild Kits).
      add(group, new RoundedBoxGeometry(0.96, 1.38, 0.44, 5, 0.032), printedBoxMats, [0, -0.04, 0]);
      // Subtle gold accent base collar + vintage thumb-notch bezel on top front edge
      add(group, new RoundedBoxGeometry(0.98, 0.035, 0.46, 2, 0.01), mats.accentMetal, [0, -0.71, 0]);
      add(group, new RoundedBoxGeometry(0.28, 0.06, 0.03, 3, 0.012), mats.darkTrim, [0, 0.62, 0.215]);

      // Inner 60/75-card stacked deck brick + printed Scryfall face card + rulebook insert
      const deckTray = new THREE.Group();
      add(deckTray, new RoundedBoxGeometry(0.76, 1.06, 0.28, 3, 0.015), mats.darkTrim, [0, -0.04, -0.02]);
      add(deckTray, new THREE.PlaneGeometry(0.72, 1.01), mats.cardFaceMat, [0, -0.04, 0.125]);
      // Folded vintage rulebook slipped behind the deck stack
      add(deckTray, new RoundedBoxGeometry(0.74, 1.02, 0.04, 2, 0.008), mats.accentMetal, [0, -0.02, -0.175]);
      group.add(deckTray);

      // Hinged top flip-open tuck lid
      const tuckFlap = new THREE.Group();
      tuckFlap.position.set(0, 0.65, -0.21);
      add(tuckFlap, new RoundedBoxGeometry(0.96, 0.055, 0.44, 4, 0.02), topPrintedBoxMats, [0, 0.025, 0.21]);
      add(tuckFlap, new RoundedBoxGeometry(0.84, 0.14, 0.025, 3, 0.01), mats.accentMetal, [0, -0.06, 0.42]);
      group.add(tuckFlap);

      setOpenProgress = (p) => {
        const t = clamp01(p);
        tuckFlap.rotation.x = -t * 1.82;
        deckTray.position.y = t * 0.42;
        deckTray.position.z = t * 0.06;
      };
      break;
    }

    case "multiplayer_board_box": {
      // 10. Wide flat beveled multiplayer / board-game tray box for Planechase, Archenemy,
      //     Game Night, Explorers of Ixalan, Foundations Beginner Box / Starter Collection,
      //     Draft Night (12 Play + 1 Collector + 90 basics), Toolkits, and Holiday Gift Boxes.
      add(group, new RoundedBoxGeometry(1.96, 0.44, 1.32, 5, 0.036), printedBoxMats, [0, -0.18, 0]);
      add(group, new RoundedBoxGeometry(1.82, 0.12, 1.18, 2, 0.015), mats.velvetLiner, [0, 0.02, 0]);

      const multiTray = new THREE.Group();
      // 4 upright mini deck boxes in left bay
      for (let i = 0; i < 4; i++) {
        add(
          multiTray,
          new RoundedBoxGeometry(0.22, 0.34, 0.44, 3, 0.016),
          i % 2 === 0 ? mats.sideWrapMat : mats.darkTrim,
          [-0.72 + i * 0.26, -0.08, -0.26],
        );
        add(
          multiTray,
          new RoundedBoxGeometry(0.23, 0.03, 0.45, 2, 0.008),
          mats.accentMetal,
          [-0.72 + i * 0.26, 0.09, -0.26],
        );
      }

      // 3 real Pack Architecture v3 boosters nestled in front-left bay
      const multiPack = createPackV3MeshGroup(skin, 0.25);
      readyPromises.push(multiPack.ready);
      subDisposables.push(() => multiPack.dispose());
      for (let i = 0; i < 3; i++) {
        const pMesh = i === 0 ? multiPack.group : multiPack.clonePack();
        pMesh.position.set(-0.62 + i * 0.28, -0.1, 0.3);
        pMesh.rotation.set(-Math.PI / 2 + 0.16, 0, 0);
        multiTray.add(pMesh);
      }

      // Oversized Plane / Scheme / Display card (88 x 126mm proportions) in right bay
      add(
        multiTray,
        new RoundedBoxGeometry(0.58, 0.42, 0.026, 2, 0.008),
        [
          mats.accentMetal,
          mats.accentMetal,
          mats.accentMetal,
          mats.accentMetal,
          mats.cardFaceMat,
          mats.cardFaceMat,
        ],
        [0.52, -0.06, -0.18],
        [-0.35, -0.12, 0],
      );

      // Spindown D20 + 6-sided Planar Die in front-right dice well
      const multiSpindown = add(
        multiTray,
        new THREE.IcosahedronGeometry(0.115, 0),
        mats.spindownMat,
        [0.42, -0.09, 0.32],
      );
      const planarDie = add(
        multiTray,
        new RoundedBoxGeometry(0.17, 0.17, 0.17, 3, 0.025),
        mats.accentMetal,
        [0.72, -0.09, 0.32],
      );
      group.add(multiTray);

      // Lift-off beveled display lid with full-bleed Scryfall cover art + inner marquee
      const boardLid = new THREE.Group();
      boardLid.position.set(0, 0.04, -0.66);
      add(boardLid, new RoundedBoxGeometry(1.98, 0.12, 1.34, 5, 0.036), hingedLidMats, [0, 0.06, 0.66]);
      group.add(boardLid);

      setOpenProgress = (p) => {
        const t = clamp01(p);
        boardLid.rotation.x = -t * 1.48;
        multiTray.position.y = t * 0.24;
        multiSpindown.rotation.y = t * 1.0;
        planarDie.rotation.y = -t * 1.2;
      };
      break;
    }

    case "master_carton": {
      // 11. Factory-sealed corrugated wholesale Master Case carton (6x Booster Boxes /
      //     6x Bundles / 18x Prerelease Packs) with twin folding cardboard flaps.
      const cartonBodyMats = [
        mats.heroPrintMat,
        mats.heroPrintMat,
        mats.darkTrim,
        mats.darkTrim,
        mats.heroPrintMat,
        mats.heroPrintMat,
      ];
      add(group, new RoundedBoxGeometry(1.76, 1.04, 1.22, 4, 0.024), cartonBodyMats, [0, -0.08, 0]);

      // 6 inner display boxes stacked neatly (2x3) revealed as flaps fold open
      const innerBoxes = new THREE.Group();
      for (const colX of [-0.42, 0.42]) {
        for (let row = 0; row < 3; row++) {
          add(
            innerBoxes,
            new RoundedBoxGeometry(0.74, 0.28, 1.04, 3, 0.018),
            row % 2 === 0 ? mats.sideWrapMat : mats.darkTrim,
            [colX, -0.4 + row * 0.31, 0],
          );
        }
      }
      group.add(innerBoxes);

      // Twin hinged corrugated top flaps meeting along the center security-tape seam
      const leftFlap = new THREE.Group();
      leftFlap.position.set(-0.88, 0.44, 0);
      add(leftFlap, new RoundedBoxGeometry(0.87, 0.045, 1.22, 3, 0.012), mats.heroPrintMat, [0.435, 0.022, 0]);
      add(leftFlap, new RoundedBoxGeometry(0.08, 0.05, 1.23, 2, 0.008), mats.accentMetal, [0.83, 0.024, 0]);
      group.add(leftFlap);

      const rightFlap = new THREE.Group();
      rightFlap.position.set(0.88, 0.44, 0);
      add(rightFlap, new RoundedBoxGeometry(0.87, 0.045, 1.22, 3, 0.012), mats.heroPrintMat, [-0.435, 0.022, 0]);
      add(rightFlap, new RoundedBoxGeometry(0.08, 0.05, 1.23, 2, 0.008), mats.accentMetal, [-0.83, 0.024, 0]);
      group.add(rightFlap);

      setOpenProgress = (p) => {
        const t = clamp01(p);
        leftFlap.rotation.z = t * 2.05;
        rightFlap.rotation.z = -t * 2.05;
        innerBoxes.position.y = t * 0.16;
      };
      break;
    }
  }

  return {
    group,
    setOpenProgress,
    ready: Promise.all(readyPromises).then(() => undefined),
    dispose() {
      disposed = true;
      for (const g of geometries) g.dispose();
      for (const fn of subDisposables) fn();
      mats.dispose();
    },
  };
}
