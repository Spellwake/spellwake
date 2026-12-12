import * as THREE from "three";
import {
  PACK,
  PACK_PUFF_SCALE,
  createBakedPackInstance,
  type BakedPackInstance,
  type PackThickness,
  type PackTier,
} from "@spellwake/booster-pack/three";
import {
  createBakedBoxInstance,
  type BakedBoxInstance,
} from "./baked-box";
import {
  createBakedBundleInstance,
  type BakedBundleInstance,
} from "./baked-bundle";
import {
  createBakedPreconInstance,
  type BakedPreconInstance,
} from "./baked-precon";
import {
  createBakedPrereleaseInstance,
  type BakedPrereleaseInstance,
} from "./baked-prerelease";
import {
  createBakedVaultInstance,
  type BakedVaultInstance,
} from "./baked-vault";
import {
  createBakedStarterKitInstance,
  type BakedStarterKitInstance,
} from "./baked-starter-kit";
import {
  createBakedSecretLairInstance,
  type BakedSecretLairInstance,
} from "./baked-secret-lair";
import {
  createBakedVintageDeckInstance,
  type BakedVintageDeckInstance,
} from "./baked-vintage-deck";
import {
  createBakedMultiplayerBoxInstance,
  type BakedMultiplayerBoxInstance,
} from "./baked-multiplayer-box";
import {
  createBakedMasterCartonInstance,
  type BakedMasterCartonInstance,
} from "./baked-master-carton";
import {
  createBakedCollectorDisplayInstance,
  type BakedCollectorDisplayInstance,
} from "./baked-collector-display";
import {
  createBakedPlaneswalkerBoxInstance,
  type BakedPlaneswalkerBoxInstance,
} from "./baked-planeswalker-box";
import {
  createBakedThemeBoosterInstance,
  type BakedThemeBoosterInstance,
} from "./baked-theme-booster";
import {
  createBakedSceneBoxInstance,
  type BakedSceneBoxInstance,
} from "./baked-scene-box";
import {
  createBakedSpellbookVaultInstance,
  type BakedSpellbookVaultInstance,
} from "./baked-spellbook-vault";
import {
  DEFAULT_PRODUCT_SKIN,
  type SealedProductModelKind,
  type SealedProductSkin,
} from "./product-spec";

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

function createHeadlessPlaceholderMaterials(skin: SealedProductSkin) {
  const heroPrintMat = new THREE.MeshPhysicalMaterial({
    color: 0xffffff,
    metalness: 0.2,
    roughness: 0.45,
  });

  const sideWrapMat = new THREE.MeshPhysicalMaterial({
    color: skin.primaryColor,
    metalness: 0.18,
    roughness: 0.52,
  });

  const accentMetal = new THREE.MeshPhysicalMaterial({
    color: skin.accentColor,
    metalness: 0.9,
    roughness: 0.2,
  });

  const darkTrim = new THREE.MeshPhysicalMaterial({
    color: skin.trimColor,
    metalness: 0.22,
    roughness: 0.58,
  });

  return {
    heroPrintMat,
    sideWrapMat,
    accentMetal,
    darkTrim,
    dispose() {
      heroPrintMat.dispose();
      sideWrapMat.dispose();
      accentMetal.dispose();
      darkTrim.dispose();
    },
  };
}

function hexCss(hex: number): string {
  return `#${hex.toString(16).padStart(6, "0")}`;
}

/** Build a baked 3D foil booster pouch (`booster_openable.glb`) using `@spellwake/booster-pack`. */
function createPackV3MeshGroup(
  skin: SealedProductSkin,
  scale = 1.0,
): {
  group: THREE.Group;
  setOpenProgress: (progress: number) => void;
  ready: Promise<void>;
  clonePack: () => THREE.Group;
  dispose: () => void;
} {
  const group = new THREE.Group();
  group.scale.setScalar(scale);

  const thicknessProfile: PackThickness = skin.packThickness ?? "standard";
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

  const cardCountText =
    tier === "play"
      ? "14 CARDS"
      : tier === "set"
        ? "12 CARDS"
        : tier === "jumpstart"
          ? "20 CARDS"
          : "15 CARDS";

  let disposed = false;
  let bakedRef: BakedPackInstance | null = null;
  let pendingProgress = 0;
  const cloneHosts: THREE.Group[] = [];
  const headlessGeos: THREE.BufferGeometry[] = [];
  const headlessMats: THREE.Material[] = [];

  // Headless non-DOM test environment placeholder matching exact PACK bounds.
  if (typeof document === "undefined") {
    const zDepth = (PACK.seal + PACK.puff * PACK_PUFF_SCALE[thicknessProfile]) * 2;
    const mat = new THREE.MeshPhysicalMaterial({
      color: skin.primaryColor,
      metalness: 0.72,
      roughness: 0.26,
    });
    headlessMats.push(mat);
    const bodyGeo = new THREE.BoxGeometry(PACK.width, PACK.height * 0.88, zDepth);
    const capGeo = new THREE.BoxGeometry(PACK.width, PACK.height * 0.12, zDepth * 0.5);
    const crimpGeo = new THREE.BoxGeometry(PACK.width, PACK.crimp, zDepth * 0.35);
    headlessGeos.push(bodyGeo, capGeo, crimpGeo);
    const bodyMesh = new THREE.Mesh(bodyGeo, mat);
    bodyMesh.position.y = -PACK.height * 0.06;
    const capMesh = new THREE.Mesh(capGeo, mat);
    capMesh.position.y = PACK.height * 0.44;
    const crimpMesh = new THREE.Mesh(crimpGeo, mat);
    crimpMesh.position.y = -PACK.height * 0.48;
    group.add(bodyMesh, capMesh, crimpMesh);
  }

  const ready = (async () => {
    if (typeof document === "undefined") return;
    try {
      const baked = await createBakedPackInstance(
        {
          setName: skin.title,
          kind: kindLabel,
          cardCountText,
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
        {
          thickness: thicknessProfile,
          anisotropy: 4,
          resolution: skin.thumbnailMode ? 512 : 1024,
        },
      );
      if (disposed) {
        baked.dispose();
        return;
      }
      bakedRef = baked;
      baked.setOpenProgress(pendingProgress);
      group.add(baked.group);
      for (const host of cloneHosts) {
        host.add(baked.group.clone(true));
      }
    } catch {
      // Graceful no-op when GLB fetch is unavailable in offline/headless probes.
    }
  })();

  const clonePack = (): THREE.Group => {
    const host = new THREE.Group();
    host.scale.setScalar(scale);
    if (bakedRef) {
      host.add(bakedRef.group.clone(true));
    } else if (typeof document === "undefined") {
      host.add(group.clone(true));
    } else {
      cloneHosts.push(host);
    }
    return host;
  };

  return {
    group,
    setOpenProgress(progress: number) {
      pendingProgress = clamp01(progress);
      bakedRef?.setOpenProgress(pendingProgress);
    },
    ready,
    clonePack,
    dispose() {
      disposed = true;
      bakedRef?.dispose();
      for (const g of headlessGeos) g.dispose();
      for (const m of headlessMats) m.dispose();
    },
  };
}

/**
 * Build one of the 11 canonical baked 3D sealed Magic product-line models.
 * Every model loads its dedicated articulated `.glb` with live Scryfall PBR skinning
 * and calm, zero-clip opening choreography.
 */
export function buildSealedProductModel(
  kind: SealedProductModelKind,
  skin: SealedProductSkin = DEFAULT_PRODUCT_SKIN,
): DisposableSealedProductModel {
  const mats = createHeadlessPlaceholderMaterials(skin);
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

  let setOpenProgress = (_p: number) => {};
  let disposed = false;

  switch (kind) {
    case "booster_pack": {
      // 1. Baked openable 3D foil booster pouch (`booster_openable.glb` + 2K Scryfall atlas)
      const pack = createPackV3MeshGroup(skin, 0.96);
      group.add(pack.group);
      readyPromises.push(pack.ready);
      subDisposables.push(() => pack.dispose());

      setOpenProgress = (p) => {
        pack.setOpenProgress(p);
      };
      break;
    }

    case "prerelease_pack": {
      // 2. Baked articulated Prerelease Pack (`prerelease_pack.glb`) with flush
      //    hinged lid + upper marquee, 6 sculpted foil packs, Foil Promo card,
      //    and shared standard glossy black Spindown D20.
      let bakedPrerelease: BakedPrereleaseInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        // Headless non-DOM test placeholder matching real Prerelease Pack silhouette.
        add(group, new THREE.BoxGeometry(1.64, 0.86, 1.04), mats.sideWrapMat, [0, 0, 0]);
        add(group, new THREE.BoxGeometry(1.64, 0.05, 1.04), mats.heroPrintMat, [0, 0.44, 0]);
        add(group, new THREE.BoxGeometry(1.2, 0.7, 0.8), mats.darkTrim, [0, 0, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedPrereleaseInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedPrerelease = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedPrerelease?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "booster_box": {
      // 3. Baked articulated Retail Booster Display Box (`booster_box.glb`) with
      //    4-panel Scryfall PBR skinning, flush lid + upper marquee, and 2 columns of sculpted packs.
      let bakedBox: BakedBoxInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        // Headless non-DOM test placeholder scaled cleanly by packCount.
        const count = skin.packCount ?? 36;
        const w =
          count <= 4 ? 1.54 : count <= 12 ? 1.48 : count >= 45 ? 2.08 : 1.82;
        const h = w * (0.088 / 0.21);
        const d = w * (0.132 / 0.21);
        add(group, new THREE.BoxGeometry(w, h, d), mats.sideWrapMat, [0, 0, 0]);
        add(group, new THREE.BoxGeometry(w, 0.04, d), mats.heroPrintMat, [0, h / 2, 0]);
        add(group, new THREE.BoxGeometry(w * 0.8, h * 0.7, d * 0.8), mats.darkTrim, [0, 0, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedBoxInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedBox = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedBox?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "bundle_box": {
      // 4. Baked articulated Bundle / Fat Pack (`bundle_box.glb`): sliding Scryfall
      //    slipcase, telescoping Collector Storage Box lid, 9 sculpted foil packs,
      //    land brick, and standard glossy black Spindown D20.
      let bakedBundle: BakedBundleInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        add(group, new THREE.BoxGeometry(1.62, 0.9, 0.96), mats.sideWrapMat, [0, 0, 0]);
        add(group, new THREE.BoxGeometry(1.64, 0.22, 0.98), mats.heroPrintMat, [0, 0.34, 0]);
        add(group, new THREE.BoxGeometry(1.66, 0.92, 1.0), mats.darkTrim, [0, 0, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedBundleInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedBundle = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedBundle?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "commander_precon_box": {
      // 5. Baked articulated Commander Precon Deck Box (`commander_precon_box.glb`)
      //    with true recessed die-cut glossy acetate display window, metallic bezel,
      //    real Foil Commander Face Card, 100-card deck brick, and 165-deg top flap.
      let bakedPrecon: BakedPreconInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        // Headless non-DOM test placeholder matching real Commander Precon silhouette.
        add(group, new THREE.BoxGeometry(1.1, 1.62, 0.52), mats.sideWrapMat, [0, 0, 0]);
        add(group, new THREE.BoxGeometry(0.64, 0.86, 0.04), mats.accentMetal, [0, 0.14, 0.25]);
        add(group, new THREE.BoxGeometry(1.1, 0.05, 0.52), mats.darkTrim, [0, 0.82, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedPreconInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedPrecon = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedPrecon?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "starter_kit_box": {
      // 6. Baked articulated Dual-Deck Starter Kit Box (`starter_kit_box.glb`)
      //    with twin recessed die-cut glossy acetate windows, metallic bezels,
      //    2x 60-card deck bricks, 2x Foil Face Cards, and 165-deg hinged top flap.
      let bakedStarterKit: BakedStarterKitInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        // Headless non-DOM test placeholder matching real Starter Kit silhouette.
        add(group, new THREE.BoxGeometry(1.86, 1.36, 0.42), mats.sideWrapMat, [0, 0, 0]);
        add(group, new THREE.BoxGeometry(0.56, 0.76, 0.04), mats.accentMetal, [-0.42, 0.14, 0.2]);
        add(group, new THREE.BoxGeometry(0.56, 0.76, 0.04), mats.accentMetal, [0.42, 0.14, 0.2]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedStarterKitInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedStarterKit = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedStarterKit?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "secret_lair_sleeve": {
      // 7. Baked Secret Lair Drop Sleeve (`secret_lair_sleeve.glb`) with velvet-matte
      //    obsidian outer envelope, sliding satin-holographic inner folio, and 5
      //    individual beveled foil drop cards fanning into a calm collector arc.
      let bakedSecretLair: BakedSecretLairInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        // Headless non-DOM test placeholder matching real Secret Lair silhouette.
        add(group, new THREE.BoxGeometry(1.64, 1.08, 0.14), mats.sideWrapMat, [0, 0, 0]);
        add(group, new THREE.BoxGeometry(1.56, 1.0, 0.08), mats.accentMetal, [0.02, 0, 0]);
        add(group, new THREE.BoxGeometry(1.48, 0.94, 0.04), mats.darkTrim, [0.02, 0, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedSecretLairInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedSecretLair = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedSecretLair?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "collector_vault_box": {
      // 8. Baked luxury Collector Vault / Gift Bundle / Anthology Box (`collector_vault_box.glb`)
      //    with brushed metallic corner guards, magnetic front clasp, velvet bed,
      //    4 Collector Boosters, Foil Promo card, and shared glossy black D20.
      let bakedVault: BakedVaultInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        // Headless non-DOM test placeholder matching Collector Vault silhouette.
        add(group, new THREE.BoxGeometry(1.84, 0.64, 1.24), mats.sideWrapMat, [0, -0.1, 0]);
        add(group, new THREE.BoxGeometry(1.86, 0.19, 1.26), mats.heroPrintMat, [0, 0.31, 0]);
        add(group, new THREE.BoxGeometry(1.5, 0.5, 1.0), mats.darkTrim, [0, -0.05, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedVaultInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedVault = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedVault?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "vintage_deck_box": {
      // 9. Baked Vintage Starter Deck / Tournament Pack Tuck Box (`vintage_deck_box.glb`)
      //    with rear-hinged top lid (-155 deg), unfolding inner dust flaps, matte-black
      //    deck brick, vintage rulebook, and 3 Scryfall reveal cards in a calm fan.
      let bakedVintage: BakedVintageDeckInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        // Headless non-DOM test placeholder matching real Vintage Deck Box silhouette.
        add(group, new THREE.BoxGeometry(1.02, 1.38, 0.44), mats.sideWrapMat, [0, 0, 0]);
        add(group, new THREE.BoxGeometry(1.02, 0.04, 0.44), mats.heroPrintMat, [0, 0.7, 0]);
        add(group, new THREE.BoxGeometry(0.84, 1.18, 0.3), mats.darkTrim, [0, 0, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedVintageDeckInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedVintage = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedVintage?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "multiplayer_board_box": {
      // 10. Baked Multiplayer / Board-Game Box (`multiplayer_board_box.glb`) for
      //     Game Night, Planechase, Archenemy, Foundations Beginner Box, and Draft Night.
      let bakedMultiplayer: BakedMultiplayerBoxInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        // Headless non-DOM test placeholder matching Multiplayer Board Box silhouette.
        add(group, new THREE.BoxGeometry(1.96, 0.4, 1.48), mats.sideWrapMat, [0, -0.08, 0]);
        add(group, new THREE.BoxGeometry(1.98, 0.14, 1.5), mats.heroPrintMat, [0, 0.14, 0]);
        add(group, new THREE.BoxGeometry(1.7, 0.25, 1.25), mats.darkTrim, [0, -0.04, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedMultiplayerBoxInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedMultiplayer = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedMultiplayer?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "master_carton": {
      // 11. Baked Wholesale 6-Box Master Case Carton (`master_carton.glb`) with
      //     corrugated kraft stencil, white thermal FACTORY SEALED manifest sticker,
      //     4 articulated RSC top flaps + packing tape, and 6 flat landscape inner
      //     Booster Display Boxes with calm hero extraction & +42 deg pitch.
      let bakedCarton: BakedMasterCartonInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        // Headless non-DOM test placeholder matching Master Carton silhouette.
        add(group, new THREE.BoxGeometry(2.12, 1.07, 0.82), mats.sideWrapMat, [0, -0.04, 0]);
        add(group, new THREE.BoxGeometry(2.12, 0.05, 0.82), mats.heroPrintMat, [0, 0.51, 0]);
        add(group, new THREE.BoxGeometry(1.9, 0.9, 0.68), mats.darkTrim, [0, -0.04, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedMasterCartonInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedCarton = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedCarton?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "collector_display_box": {
      let bakedCollector: BakedCollectorDisplayInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        add(group, new THREE.BoxGeometry(1.68, 0.72, 1.44), mats.sideWrapMat, [0, 0, 0]);
        add(group, new THREE.BoxGeometry(1.68, 0.05, 1.44), mats.heroPrintMat, [0, 0.38, 0]);
        add(group, new THREE.BoxGeometry(1.48, 0.54, 1.24), mats.darkTrim, [0, 0, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedCollectorDisplayInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedCollector = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedCollector?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "planeswalker_window_box": {
      let bakedPlaneswalker: BakedPlaneswalkerBoxInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        add(group, new THREE.BoxGeometry(1.18, 2.02, 0.6), mats.sideWrapMat, [0, 0, 0]);
        add(group, new THREE.BoxGeometry(0.92, 1.24, 0.06), mats.heroPrintMat, [0, 0.14, 0.31]);
        add(group, new THREE.BoxGeometry(0.96, 1.6, 0.44), mats.darkTrim, [0, -0.1, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedPlaneswalkerBoxInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedPlaneswalker = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedPlaneswalker?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "theme_booster": {
      let bakedTheme: BakedThemeBoosterInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        add(group, new THREE.BoxGeometry(1.12, 2.08, 0.26), mats.heroPrintMat, [0, 0, 0]);
        add(group, new THREE.BoxGeometry(1.12, 0.18, 0.06), mats.sideWrapMat, [0, 0.96, -0.1]);
        add(group, new THREE.BoxGeometry(0.84, 1.22, 0.16), mats.darkTrim, [0, -0.12, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedThemeBoosterInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedTheme = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedTheme?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "scene_box": {
      let bakedScene: BakedSceneBoxInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        add(group, new THREE.BoxGeometry(1.72, 1.54, 0.32), mats.sideWrapMat, [0, 0, 0]);
        add(group, new THREE.BoxGeometry(1.52, 1.06, 0.05), mats.heroPrintMat, [0, 0.08, 0.17]);
        add(group, new THREE.BoxGeometry(1.56, 1.22, 0.2), mats.darkTrim, [0, -0.06, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedSceneBoxInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedScene = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedScene?.setOpenProgress(pendingOpen);
      };
      break;
    }

    case "spellbook_vault": {
      let bakedSpellbook: BakedSpellbookVaultInstance | null = null;
      let pendingOpen = 0;

      if (typeof document === "undefined") {
        add(group, new THREE.BoxGeometry(1.36, 1.9, 0.48), mats.heroPrintMat, [0, 0, 0]);
        add(group, new THREE.BoxGeometry(0.14, 1.9, 0.48), mats.accentMetal, [-0.66, 0, 0]);
        add(group, new THREE.BoxGeometry(1.12, 1.66, 0.34), mats.darkTrim, [0.02, 0, 0]);
      } else {
        readyPromises.push(
          (async () => {
            try {
              const instance = await createBakedSpellbookVaultInstance(skin);
              if (disposed) {
                instance.dispose();
                return;
              }
              bakedSpellbook = instance;
              instance.setOpenProgress(pendingOpen);
              group.add(instance.group);
              subDisposables.push(() => instance.dispose());
            } catch {
              // Graceful no-op if GLB is unavailable.
            }
          })(),
        );
      }

      setOpenProgress = (p) => {
        pendingOpen = clamp01(p);
        bakedSpellbook?.setOpenProgress(pendingOpen);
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
