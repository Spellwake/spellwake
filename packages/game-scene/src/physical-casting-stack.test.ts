import { describe, expect, it } from "bun:test";
import * as THREE from "three";
import {
  PHYSICAL_CASTING_Z_OFFSET,
  PHYSICAL_STACK_HOVER_SCALE,
  PHYSICAL_STACK_HOVER_Z_OFFSET,
  PHYSICAL_STACK_INSPECT_Z_OFFSET,
  PHYSICAL_STACK_Z_MAX,
  PHYSICAL_STACK_Z_MIN,
  areCastingAndStackDistinct,
  clampPhysicalStackScroll,
  computePhysicalStackLayout,
  maxPhysicalStackScroll,
  type LivePhysicalStackItem,
  type LivePhysicalStackState,
} from "./physical-casting-stack";
import {
  CARD_MOTION_PROFILES,
  CardActorPool,
  createCardSpaceRig,
  reparentCardPreservingWorldPose,
  springOmegaForProfile,
  stepCriticallyDampedSpringVec3,
  type CardCoordinateSpace,
  type PoolableCardActor,
} from "./physical-card";

function makeStackItem(
  index: number,
  overrides: Partial<LivePhysicalStackItem> = {},
): LivePhysicalStackItem {
  return {
    stackHandle: `stack-${index}`,
    sourceObjectHandle: `obj-stack-${index}`,
    visualId: `vc.${100 + index}`,
    kind: "spell",
    isCopy: false,
    controllerSeatId: "seat-1",
    faceUrl: `https://cards.example/spell-${index}.png`,
    ...overrides,
  };
}

function makeStackState(
  count: number,
  overrides: Partial<LivePhysicalStackState> = {},
): LivePhysicalStackState {
  const items =
    overrides.items ?? Array.from({ length: count }, (_, i) => makeStackItem(i));
  const scale = overrides.scale ?? 1;
  return {
    items,
    anchorX: 1180,
    anchorY: 220,
    scale,
    cardWidthPx: 178 * scale,
    cardHeightPx: 249 * scale,
    titleStepPx: 34 * scale,
    visibleTitles: 5,
    scrollOffset: maxPhysicalStackScroll(items.length, 5),
    folded: false,
    hoveredStackHandle: null,
    selectedStackHandle: null,
    inspectedStackHandle: null,
    ...overrides,
  };
}

interface ProductionCastingActor extends PoolableCardActor {
  actorInstanceId: number;
  readonly materialInstanceId: number;
  readonly material: THREE.MeshStandardMaterial;
  currentSpace: CardCoordinateSpace;
  readonly posVel: THREE.Vector3;
  releaseFoil?: (() => void) | undefined;
}

function createProductionCastingHarness() {
  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(24, 16 / 9, 1.5, 1024);
  camera.position.set(0, 28, 36);
  camera.lookAt(0, 0, 0);
  scene.add(camera);
  camera.updateMatrixWorld(true);

  const spaces = createCardSpaceRig({ scene, camera, foregroundDistance: 2.38 });
  let nextActorId = 0;
  let nextMatId = 0;
  let activeMaterials = 0;
  let foilLeasesActive = 0;

  const pool = new CardActorPool<ProductionCastingActor>({
    maxPoolSize: 24,
    resetForPool(actor) {
      actor.group.removeFromParent();
      actor.group.visible = false;
      actor.posVel.set(0, 0, 0);
      actor.releaseFoil?.();
      actor.releaseFoil = undefined;
    },
    disposeActor(actor) {
      actor.group.removeFromParent();
      actor.releaseFoil?.();
      actor.releaseFoil = undefined;
      actor.material.dispose();
      activeMaterials -= 1;
    },
  });

  const bindFoil = (actor: ProductionCastingActor) => {
    foilLeasesActive += 1;
    let released = false;
    actor.releaseFoil = () => {
      if (!released) {
        released = true;
        foilLeasesActive -= 1;
      }
    };
  };

  const acquire = (space: CardCoordinateSpace, pos: THREE.Vector3, foil = false) => {
    const actor = pool.acquire(
      "seat-1:default",
      () => {
        activeMaterials += 1;
        return {
          surfaceId: "seat-1:default",
          group: new THREE.Group(),
          actorInstanceId: ++nextActorId,
          materialInstanceId: ++nextMatId,
          material: new THREE.MeshStandardMaterial(),
          currentSpace: space,
          posVel: new THREE.Vector3(),
        };
      },
      (recycled) => {
        recycled.actorInstanceId = ++nextActorId;
        recycled.currentSpace = space;
        recycled.group.visible = true;
      },
    );
    actor.group.position.copy(pos);
    (space === "camera" ? spaces.camera : space === "foreground" ? spaces.foreground : spaces.world).add(
      actor.group,
    );
    if (foil) bindFoil(actor);
    return actor;
  };

  return {
    spaces,
    pool,
    acquire,
    getActiveMaterials: () => activeMaterials,
    getActiveFoilLeases: () => foilLeasesActive,
    dispose() {
      pool.dispose();
      spaces.dispose();
    },
  };
}

describe("physical-casting-stack layout, continuity & 50-cycle soak", () => {
  it("keeps Casting and Stack physically distinct across viewports even on an empty stack", () => {
    expect(areCastingAndStackDistinct({ x: 1200, y: 460 }, { x: 1200, y: 268 })).toBe(true);
    expect(areCastingAndStackDistinct({ x: 600, y: 232 }, { x: 600, y: 161 })).toBe(true);
    expect(areCastingAndStackDistinct({ x: 1200, y: 312 }, { x: 1200, y: 312 })).toBe(false);
    expect(PHYSICAL_CASTING_Z_OFFSET).toBeGreaterThan(PHYSICAL_STACK_Z_MAX);
    expect(PHYSICAL_STACK_HOVER_Z_OFFSET).toBeGreaterThan(PHYSICAL_CASTING_Z_OFFSET);
    expect(PHYSICAL_STACK_INSPECT_Z_OFFSET).toBeGreaterThan(PHYSICAL_STACK_HOVER_Z_OFFSET);
  });

  it("keeps Foreground Z depths strictly bounded for 1..30 stack items and elevates hovered & inspected actors cleanly", () => {
    const viewport = { width: 1440, height: 900 };
    for (const count of [1, 2, 6, 15, 30]) {
      const state = makeStackState(count);
      const layout = computePhysicalStackLayout(state, viewport);
      const visible = layout.slots.filter((s) => s.visible);
      expect(visible.length).toBeLessThanOrEqual(6);
      for (const slot of visible) {
        expect(slot.depthZOffset).toBeGreaterThanOrEqual(PHYSICAL_STACK_Z_MIN - 1e-6);
        expect(slot.depthZOffset).toBeLessThanOrEqual(PHYSICAL_STACK_Z_MAX + 1e-6);
        expect(slot.raised).toBe(false);
        expect(slot.reserved).toBe(false);
      }
      for (let i = 1; i < visible.length; i += 1) {
        expect(visible[i]!.depthZOffset).toBeGreaterThan(visible[i - 1]!.depthZOffset);
        expect(visible[i]!.stageCenterY).toBeGreaterThan(visible[i - 1]!.stageCenterY);
      }
    }

    const hoveredState = makeStackState(4, { hoveredStackHandle: "stack-1" });
    const hoveredLayout = computePhysicalStackLayout(hoveredState, viewport);
    const buried = hoveredLayout.slotsByHandle.get("stack-1")!;
    const front = hoveredLayout.slotsByHandle.get("stack-3")!;
    expect(buried.raised).toBe(true);
    expect(buried.depthZOffset).toBe(PHYSICAL_STACK_HOVER_Z_OFFSET);
    expect(buried.depthZOffset).toBeGreaterThan(front.depthZOffset);
    // It lifts over its own slot instead of jutting out of the column.
    expect(buried.stageWidth).toBeCloseTo(front.stageWidth * PHYSICAL_STACK_HOVER_SCALE);
    expect(buried.stageCenterX).toBe(front.stageCenterX);
    expect(buried.stageCenterY).toBe(
      computePhysicalStackLayout(makeStackState(4), viewport).slotsByHandle.get("stack-1")!.stageCenterY,
    );
    expect(buried.stageCenterX - buried.stageWidth / 2).toBeGreaterThanOrEqual(12);
    expect(buried.stageCenterX + buried.stageWidth / 2).toBeLessThanOrEqual(viewport.width - 12);

    const inspectedState = makeStackState(3, { inspectedStackHandle: "stack-1" });
    const inspectedLayout = computePhysicalStackLayout(inspectedState, viewport);
    expect(inspectedLayout.slotsByHandle.get("stack-1")!.reserved).toBe(true);
    expect(inspectedLayout.slotsByHandle.get("stack-0")!.depthZOffset).toBeLessThan(
      PHYSICAL_STACK_Z_MIN,
    );
    expect(inspectedLayout.slotsByHandle.get("stack-2")!.depthZOffset).toBeLessThan(
      PHYSICAL_STACK_Z_MIN,
    );
  });

  it("clamps stack scroll offsets safely for tall stacks and folded compact portrait mode", () => {
    expect(maxPhysicalStackScroll(4, 5)).toBe(0);
    expect(maxPhysicalStackScroll(6, 5)).toBe(0);
    expect(maxPhysicalStackScroll(10, 5)).toBe(4);
    expect(clampPhysicalStackScroll(-3, 10, 5)).toBe(0);
    expect(clampPhysicalStackScroll(99, 10, 5)).toBe(4);
    expect(clampPhysicalStackScroll(Number.NaN, 10, 5)).toBe(4);

    const folded = computePhysicalStackLayout(
      makeStackState(4, { folded: true }),
      { width: 390, height: 844 },
    );
    expect(folded.slots.every((s) => !s.visible)).toBe(true);
  });

  it("preserves exact actorInstanceId, materialInstanceId, and momentum across hand -> Casting -> Stack -> inspect -> return", () => {
    const harness = createProductionCastingHarness();
    try {
      const handPos = new THREE.Vector3(-0.35, -0.58, -3.2);
      const actor = harness.acquire("camera", handPos, true);
      const origActorId = actor.actorInstanceId;
      const origMatId = actor.materialInstanceId;

      // Build drag velocity in camera space before releasing into Casting.
      const dragOmega = springOmegaForProfile(CARD_MOTION_PROFILES.dragFollow);
      const dragPos = new THREE.Vector3(0.2, -0.1, -2.9);
      for (let i = 0; i < 3; i += 1) {
        stepCriticallyDampedSpringVec3(actor.group.position, dragPos, actor.posVel, dragOmega, 1 / 60);
      }
      expect(actor.posVel.length()).toBeGreaterThan(0.5);

      // Reparent camera -> foreground preserving world pose & velocity.
      harness.spaces.updateMatrices();
      const toCasting = reparentCardPreservingWorldPose(
        actor.group,
        "camera",
        "foreground",
        harness.spaces,
        { linear: actor.posVel.clone(), angular: new THREE.Vector3(), scale: new THREE.Vector3() },
      );
      actor.currentSpace = "foreground";
      actor.posVel.copy(toCasting.velocity.linear);
      expect(actor.posVel.length()).toBeGreaterThan(0.5);

      const castingTarget = new THREE.Vector3(0.58, -0.18, PHYSICAL_CASTING_Z_OFFSET);
      const castOmega = springOmegaForProfile(CARD_MOTION_PROFILES.releaseToCasting);
      for (let i = 0; i < 45; i += 1) {
        if (stepCriticallyDampedSpringVec3(actor.group.position, castingTarget, actor.posVel, castOmega, 1 / 60).settled) {
          break;
        }
      }
      expect(actor.group.position.distanceTo(castingTarget)).toBeLessThan(0.01);
      expect(actor.actorInstanceId).toBe(origActorId);
      expect(actor.materialInstanceId).toBe(origMatId);

      // Commit to Stack in Foreground space.
      const stackTarget = new THREE.Vector3(0.58, 0.16, 0.04);
      const stackOmega = springOmegaForProfile(CARD_MOTION_PROFILES.castingToStack);
      for (let i = 0; i < 45; i += 1) {
        if (stepCriticallyDampedSpringVec3(actor.group.position, stackTarget, actor.posVel, stackOmega, 1 / 60).settled) {
          break;
        }
      }
      expect(actor.group.position.y).toBeGreaterThan(castingTarget.y + 0.25);
      expect(actor.actorInstanceId).toBe(origActorId);
      expect(actor.materialInstanceId).toBe(origMatId);

      // Inspect from Stack and return to exact reserved stack slot.
      const inspectTarget = new THREE.Vector3(0, 0, PHYSICAL_STACK_INSPECT_Z_OFFSET);
      const enterOmega = springOmegaForProfile(CARD_MOTION_PROFILES.inspectEnter);
      for (let i = 0; i < 20; i += 1) {
        stepCriticallyDampedSpringVec3(actor.group.position, inspectTarget, actor.posVel, enterOmega, 1 / 60);
      }
      const returnOmega = springOmegaForProfile(CARD_MOTION_PROFILES.inspectReturn);
      for (let i = 0; i < 60; i += 1) {
        if (stepCriticallyDampedSpringVec3(actor.group.position, stackTarget, actor.posVel, returnOmega, 1 / 60).settled) {
          break;
        }
      }
      expect(actor.group.position.distanceTo(stackTarget)).toBeLessThan(0.01);
      expect(actor.actorInstanceId).toBe(origActorId);

      expect(CARD_MOTION_PROFILES.releaseToCasting.durationMs).toBeGreaterThanOrEqual(180);
      expect(CARD_MOTION_PROFILES.releaseToCasting.durationMs).toBeLessThanOrEqual(260);
      expect(CARD_MOTION_PROFILES.castingToStack.durationMs).toBeGreaterThanOrEqual(130);
      expect(CARD_MOTION_PROFILES.castingToStack.durationMs).toBeLessThanOrEqual(200);

      harness.pool.release(actor);
    } finally {
      harness.dispose();
    }
    expect(harness.getActiveFoilLeases()).toBe(0);
    expect(harness.getActiveMaterials()).toBe(0);
  });

  it("passes a 50-cycle cast / stack / copy / pool soak with flat materials and zero leaked foil leases", () => {
    const harness = createProductionCastingHarness();
    try {
      const spell = harness.acquire("camera", new THREE.Vector3(0, -0.6, -3.2), true);
      const origActorId = spell.actorInstanceId;
      const origMatId = spell.materialInstanceId;
      let warmupMaterials = 0;

      for (let cycle = 1; cycle <= 50; cycle += 1) {
        harness.spaces.updateMatrices();
        reparentCardPreservingWorldPose(spell.group, "camera", "foreground", harness.spaces);
        spell.currentSpace = "foreground";

        if (cycle % 2 === 0) {
          const copy = harness.acquire(
            "foreground",
            new THREE.Vector3(0.55, 0.24, 0.04),
            true,
          );
          harness.pool.release(copy);
        }

        reparentCardPreservingWorldPose(spell.group, "foreground", "camera", harness.spaces);
        spell.currentSpace = "camera";
        expect(spell.actorInstanceId).toBe(origActorId);
        expect(spell.materialInstanceId).toBe(origMatId);

        if (cycle === 5) {
          warmupMaterials = harness.getActiveMaterials();
        }
      }

      expect(harness.getActiveMaterials()).toBe(warmupMaterials);
      expect(harness.pool.getMetrics().poolReuses).toBeGreaterThanOrEqual(24);
      expect(harness.getActiveFoilLeases()).toBe(1);
      harness.pool.release(spell);
    } finally {
      harness.dispose();
    }
    expect(harness.getActiveFoilLeases()).toBe(0);
    expect(harness.getActiveMaterials()).toBe(0);
  });
});
