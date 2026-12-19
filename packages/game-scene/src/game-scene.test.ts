import { describe, expect, test } from "bun:test";
import { usesFlame } from "./playable-rim";
import * as THREE from "three";
import {
  CARD_WIDTH,
  createCardSilhouette,
  createCardStockGeometry,
  createDeckLayerGeometry,
  createMappedFaceGeometry,
  createRimGeometry,
  createSoftSleeveGeometries,
} from "spellwake-renderer-benchmark/card-geometry";
import {
  ALL_COSMETIC_DICE_3D_SPECS,
  buildDice3DAssembly,
  dirnameUrl,
  fetchRoomCatalog,
  foldedFan,
  joinAssetUrl,
  parseCameraAngleMode,
  parseGraphicsQuality,
  parseHarnessScreenshotRequest,
  resolveDice3DSpec,
  type RoomManifest,
} from "./index";
import { resolveGraphicsProfile } from "./graphics";
import { RoomCatalogSchema, RoomManifestSchema } from "./room-manifest";
import {
  createBeveledD20Geometry,
  createBeveledD6Geometry,
  createDoubleSidedCoinGeometry,
} from "./cosmetic-dice-3d";
import {
  cardTargetQuaternion,
  stageToHandLocal,
  stageToTableWorld,
  tableCameraDistance,
} from "./live-match-scene";
import { TabletopPropsRig } from "./tabletop-props";
import { SceneVfxManager } from "./vfx";

describe("@spellwake/game-scene core contracts and geometry", () => {
  test("playable cards use steady light at lower tiers and under reduced motion", () => {
    for (const tier of ["potato", "medium", "high", "ultra"] as const) {
      expect(usesFlame(tier, true)).toBe(false);
      expect(usesFlame(tier, false)).toBe(tier === "high" || tier === "ultra");
    }
  });

  test("approved card, pressed sleeve, rim, and deck geometries construct finite vertices", () => {
    const shape = createCardSilhouette();
    const face = createMappedFaceGeometry(shape, CARD_WIDTH, 3.49);
    const stock = createCardStockGeometry(shape);
    const sleeve = createSoftSleeveGeometries();
    const layer = createDeckLayerGeometry();
    const rim = createRimGeometry();

    for (const geo of [
      face,
      stock,
      sleeve.backFace,
      sleeve.stock,
      sleeve.seam,
      sleeve.frontFilm,
      layer,
      rim,
    ]) {
      const pos = geo.getAttribute("position");
      expect(pos.count).toBeGreaterThan(0);
      for (let i = 0; i < pos.count; i++) {
        expect(Number.isFinite(pos.getX(i))).toBe(true);
        expect(Number.isFinite(pos.getY(i))).toBe(true);
        expect(Number.isFinite(pos.getZ(i))).toBe(true);
      }
      geo.dispose();
    }
  });

  test("stageToTableWorld and stageToHandLocal map coordinates deterministically", () => {
    const center = stageToTableWorld(720, 450, 120, {
      width: 1440,
      height: 900,
    });
    expect(center.x).toBeCloseTo(0, 5);
    expect(center.z).toBeCloseTo(0, 5);
    expect(center.scale).toBeGreaterThan(0);

    const hand = stageToHandLocal(720, 820, 160, { width: 1440, height: 900 });
    expect(hand.x).toBeCloseTo(0, 5);
    expect(hand.y).toBeLessThan(0);
    expect(tableCameraDistance()).toBeGreaterThan(40);
  });

  test("cardTargetQuaternion lays battlefield cards face-up, flips face-down, and rotates tapped", () => {
    const up = cardTargetQuaternion("battlefield", false, 0);
    const frontNormal = new THREE.Vector3(0, 0, 1).applyQuaternion(up);
    const topDir = new THREE.Vector3(0, 1, 0).applyQuaternion(up);
    expect(frontNormal.y).toBeCloseTo(1, 4);
    expect(topDir.z).toBeCloseTo(-1, 4);

    const tapped = cardTargetQuaternion("battlefield", false, 90);
    const tappedTop = new THREE.Vector3(0, 1, 0).applyQuaternion(tapped);
    expect(tappedTop.x).toBeCloseTo(1, 4);

    const faceDown = cardTargetQuaternion("pile", true, 0);
    const backNormal = new THREE.Vector3(0, 0, -1).applyQuaternion(faceDown);
    expect(backNormal.y).toBeCloseTo(1, 4);
  });

  test("graphics quality presets scale down predictably to Potato", () => {
    const ultra = resolveGraphicsProfile("ultra", 2);
    const high = resolveGraphicsProfile("high", 2);
    const med = resolveGraphicsProfile("medium", 2);
    const potato = resolveGraphicsProfile("potato", 2);

    expect(ultra.effectivePixelRatio).toBe(2);
    expect(high.effectivePixelRatio).toBe(1.5);
    expect(med.shadowMapSize).toBe(1024);
    expect(potato.shadowsEnabled).toBe(false);
    expect(potato.pomScale).toBe(0);
    expect(potato.specularLightsEnabled).toBe(false);
    expect(potato.vfxEnabled).toBe(false);

    expect(parseGraphicsQuality("invalid", "high")).toBe("high");
    expect(parseCameraAngleMode("room", "classic")).toBe("room");
  });

  test("table window reflections are opt-in and require finite, positive pane sizes", () => {
    const room = {
      glbFile: "table.glb",
      probeFile: "lighting.hdr",
      tableCenterThree: [0, 0.72, 0],
      atlases: {},
      meshToAtlas: {},
    };
    const skylight = {
      center: [-1, 1, -1],
      size: [0.8, 1],
      intensity: 0.12,
    } satisfies NonNullable<RoomManifest["hero"]>["skylight"];
    const parse = (size: number[], intensity = skylight.intensity) =>
      RoomManifestSchema.safeParse({
        ...room,
        hero: { skylight: { ...skylight, size, intensity } },
      });
    expect(RoomManifestSchema.parse(room).hero?.skylight).toBeUndefined();
    expect(parse(skylight.size).data?.hero?.skylight).toEqual(skylight);
    expect(parse([0, 1]).success).toBe(false);
    expect(parse([1, Infinity]).success).toBe(false);
    expect(parse([1, 1], -1).success).toBe(false);
  });

  test("a room host is required", async () => {
    expect((await fetchRoomCatalog("   ")).status).toBe("fail");
  });

  test("room manifest and catalog schemas validate Cycles room packs and URL helpers", () => {
    const manifest = RoomManifestSchema.parse({
      sceneName: "Window Seat · Café",
      glbFile: "table.glb",
      glbSizeMB: 17.27,
      probeFile: "window.hdr",
      tableCenterThree: [-3.81, 1.01, -2.23],
      recommendedYawRad: Math.PI / 2,
      lightmapHeadroom: 1.0,
      atlases: { "0": "lightmap_0.hdr" },
      meshToAtlas: { "PPR Dinner Table": 0 },
      specularLights: [
        {
          name: "Lamp1",
          kind: "spot",
          posThree: [0, 2.5, 0],
          targetThree: [0, 1.0, 0],
          color: "#ffd9a8",
          intensity: 4.5,
          distance: 7,
        },
      ],
    });
    expect(manifest.tableMode).toBe("native");
    expect(manifest.maxSeats).toBe(6);

    const catalog = RoomCatalogSchema.parse({
      rooms: [
        {
          id: "window-seat",
          name: "Window Seat · Café",
          manifestPath: "window-seat/manifest.json",
        },
      ],
    });
    expect(RoomCatalogSchema.safeParse({ rooms: [] }).success).toBe(false);
    expect(catalog.rooms[0]?.id).toBe("window-seat");
    expect(joinAssetUrl("/__rooms/", "window-seat/manifest.json")).toBe(
      "/__rooms/window-seat/manifest.json",
    );
    expect(dirnameUrl("/__rooms/window-seat/manifest.json?t=1")).toBe(
      "/__rooms/window-seat",
    );
  });

  test("VFX manager supports impact-scaled stack, counterspell, turn-start, and Spike Fast Mode", () => {
    const vfx = new SceneVfxManager();
    vfx.configure({ enabled: true, reducedMotion: false, fastMode: true });
    expect(vfx.trigger({ kind: "stack-resolve", at: { x: 0, z: 0 } })).toBe(true);
    expect(vfx.trigger({ kind: "counterspell", at: { x: 1, z: -1 } })).toBe(true);
    expect(vfx.trigger({ kind: "turn-start", at: { x: 0, z: 5 } })).toBe(true);
    expect(
      vfx.trigger({
        kind: "damage-hit",
        at: { x: 0, z: -4 },
        amount: 8,
        impactTier: "epic",
      }),
    ).toBe(true);
    expect(vfx.hasActive).toBe(true);
    for (let i = 0; i < 40; i++) vfx.step(0.05);
    expect(vfx.hasActive).toBe(false);
    vfx.dispose();
  });

  test("TabletopPropsRig stays hidden while idle, rolls d20, flips d2 coin, aligns to playmat, and auto-hides cleanly", () => {
    const rig = new TabletopPropsRig({ diceStyle: "gold-relic" });
    rig.alignToViewerPlaymat(0, 6.5, 10.5, 6.1, true);
    expect(rig.group.visible).toBe(false);
    const rolled = rig.rollD20(17);
    expect(rolled).toBe(17);
    const side = rig.flipCoin("heads");
    expect(side).toBe("heads");
    expect(rig.group.visible).toBe(true);
    expect(rig.hasActive).toBe(true);
    for (let i = 0; i < 80; i++) rig.step(0.04);
    expect(rig.hasActive).toBe(false);
    expect(rig.group.visible).toBe(false);
    rig.setDiceStyle("obsidian-ember");
    rig.setDeckBoxColors(["U", "B"]);
    rig.dispose();
  });

  test("VFX manager spawns, steps, and settles cleanly while respecting reducedMotion", () => {
    const vfx = new SceneVfxManager();
    expect(vfx.hasActive).toBe(false);
    expect(vfx.trigger({ kind: "card-play", at: { x: 0, z: 0 } })).toBe(true);
    expect(
      vfx.trigger({
        kind: "spell-cast",
        from: { x: -4, z: 6 },
        to: { x: 3, z: -5 },
      }),
    ).toBe(true);
    expect(vfx.hasActive).toBe(true);

    vfx.step(0.25);
    expect(vfx.hasActive).toBe(true);
    vfx.step(1.0);
    expect(vfx.hasActive).toBe(false);

    vfx.configure({ enabled: true, reducedMotion: true });
    expect(vfx.trigger({ kind: "mana-tap", at: { x: 1, z: 1 } })).toBe(false);
    vfx.dispose();
  });

  test("harness screenshot request parser validates and rejects malformed input", () => {
    const ok = parseHarnessScreenshotRequest({
      format: "image/webp",
      quality: 0.85,
      maxWidth: 1024,
      viewMode: "overview",
    });
    expect(ok.status).toBe("success");
    if (ok.status === "success") {
      expect(ok.data.tiltedOverride).toBe(false);
      expect(ok.data.maxWidth).toBe(1024);
    }

    const bad = parseHarnessScreenshotRequest({ maxWidth: 42 });
    expect(bad.status).toBe("fail");
  });

  test("foldedFan preserves card order and folds large stacks continuously around focus", () => {
    expect(foldedFan(0, 0)).toEqual([]);
    const small = foldedFan(5, 2);
    expect(small).toHaveLength(5);
    expect(small.every((pose) => !pose.folded)).toBe(true);

    const large = foldedFan(40, 20);
    expect(large).toHaveLength(40);
    expect(large[0]?.folded).toBe(true);
    expect(large[20]?.folded).toBe(false);
    expect(large[39]?.folded).toBe(true);
    for (let i = 1; i < large.length; i += 1) {
      expect(large[i]!.x).toBeGreaterThanOrEqual(large[i - 1]!.x - 1e-6);
    }
  });

  test("all 18 canonical 3D cosmetic dice sets resolve, build finite geometry, animate, and dispose cleanly", () => {
    expect(ALL_COSMETIC_DICE_3D_SPECS).toHaveLength(18);

    const expectedCanonicalIds = [
      "default-dice-classic-cream",
      "default-dice-classic-charcoal",
      "patreon-01-initiate-dice",
      "patreon-02-adept-dice",
      "patreon-03-mage-dice",
      "patreon-04-archmage-dice",
      "patreon-05-benefactor-dice",
      "store-dice-molten-ember-obsidian",
      "store-dice-white-marble",
      "store-dice-dark-onyx",
      "store-dice-astral-brass-enamel",
      "store-dice-labradorite-relic",
      "store-dice-opalite-moonstone-store",
      "store-dice-dichroic-prism-crystal",
      "store-dice-aurora-nebula-resin",
      "store-dice-living-flame-glass",
      "store-dice-hollow-filigree-cage-ruby",
      "store-dice-chrono-astrolabe-cage",
    ];
    for (const id of expectedCanonicalIds) {
      const spec = resolveDice3DSpec(id);
      expect(spec).not.toBeNull();
      expect(spec?.id).toBe(id);
    }

    // Legacy & starter aliases resolve properly
    expect(resolveDice3DSpec("cream")?.id).toBe("default-dice-classic-cream");
    expect(resolveDice3DSpec("charcoal")?.id).toBe("default-dice-classic-charcoal");
    expect(resolveDice3DSpec("obsidian-ember")?.id).toBe("store-dice-molten-ember-obsidian");
    expect(resolveDice3DSpec("gold-relic")?.id).toBe("patreon-05-benefactor-dice");
    expect(resolveDice3DSpec("00000000-0000-4000-8000-000000000003")?.id).toBe(
      "default-dice-classic-charcoal",
    );
    expect(resolveDice3DSpec("00000000-0000-4000-8000-000000000015")?.id).toBe(
      "default-dice-classic-cream",
    );

    // Core procedural geometries construct finite vertices
    for (const geo of [
      createBeveledD20Geometry(0.86, 0.115),
      createBeveledD6Geometry(0.39, 0.15),
      createDoubleSidedCoinGeometry(0.42, 0.092, 32),
    ]) {
      const pos = geo.getAttribute("position");
      expect(pos.count).toBeGreaterThan(0);
      for (let i = 0; i < pos.count; i++) {
        expect(Number.isFinite(pos.getX(i))).toBe(true);
        expect(Number.isFinite(pos.getY(i))).toBe(true);
        expect(Number.isFinite(pos.getZ(i))).toBe(true);
      }
      geo.dispose();
    }

    // Every one of the 18 dice sets builds D20 + D6 + Coin, animates, and disposes cleanly
    const q = new THREE.Quaternion();
    for (const spec of ALL_COSMETIC_DICE_3D_SPECS) {
      const built = buildDice3DAssembly(spec, { includeD6: true, includeCoin: true });
      expect(built.d20.children.length).toBeGreaterThan(0);
      expect(built.d6?.children.length).toBeGreaterThan(0);
      expect(built.coin?.children.length).toBeGreaterThan(0);
      built.animate(1.25, q, q);
      built.dispose();
    }

    // TabletopPropsRig hot-swaps across all archetypes without throwing
    const rig = new TabletopPropsRig({ diceStyle: "store-dice-living-flame-glass" });
    expect(rig.getActiveDiceSpecId()).toBe("store-dice-living-flame-glass");
    rig.setDiceStyle("store-dice-chrono-astrolabe-cage");
    expect(rig.getActiveDiceSpecId()).toBe("store-dice-chrono-astrolabe-cage");
    rig.setDiceStyle("store-dice-hollow-filigree-cage-ruby");
    expect(rig.getActiveDiceSpecId()).toBe("store-dice-hollow-filigree-cage-ruby");
    rig.rollD20(20);
    rig.step(0.05);
    rig.dispose();
  });
});
