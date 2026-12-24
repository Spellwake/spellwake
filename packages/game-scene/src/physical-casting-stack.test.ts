import { describe, expect, it } from "bun:test";
import * as THREE from "three";
import {
  PHYSICAL_CASTING_Z_OFFSET,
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
  createCardPose,
  createPhysicalCardRuntime,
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

function createHeadlessRuntime() {
  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(24, 16 / 9, 1.5, 1024);
  camera.position.set(0, 28, 36);
  camera.lookAt(0, 0, 0);
  scene.add(camera);
  camera.updateMatrixWorld(true);

  const worldRoot = new THREE.Group();
  const cameraRoot = new THREE.Group();
  scene.add(worldRoot);
  camera.add(cameraRoot);

  let foilLeasesActive = 0;
  let foilLeasesCreated = 0;
  let foilLeasesReleased = 0;
  const texCache = new Map<string, THREE.Texture>();

  const runtime = createPhysicalCardRuntime({
    scene,
    camera,
    worldRoot,
    cameraRoot,
    foregroundDistance: 2.38,
    resources: {
      loadTexture: async (url) => {
        let tex = texCache.get(url);
        if (!tex) {
          tex = new THREE.DataTexture(new Uint8Array([255, 255, 255, 255]), 1, 1);
          tex.name = url;
          tex.needsUpdate = true;
          texCache.set(url, tex);
        }
        return tex;
      },
      bindFoil: () => {
        foilLeasesActive += 1;
        foilLeasesCreated += 1;
        let released = false;
        return () => {
          if (released) return;
          released = true;
          foilLeasesActive -= 1;
          foilLeasesReleased += 1;
        };
      },
    },
  });

  return {
    runtime,
    foilStats: () => ({
      active: foilLeasesActive,
      created: foilLeasesCreated,
      released: foilLeasesReleased,
    }),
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

    // Hovering a buried older stack spell lifts and enlarges that exact 3D stack
    // actor in place above all newer spells without clipping viewport edges.
    const hoveredState = makeStackState(4, { hoveredStackHandle: "stack-1" });
    const hoveredLayout = computePhysicalStackLayout(hoveredState, viewport);
    const buried = hoveredLayout.slotsByHandle.get("stack-1")!;
    const front = hoveredLayout.slotsByHandle.get("stack-3")!;
    expect(buried.raised).toBe(true);
    expect(buried.depthZOffset).toBe(PHYSICAL_STACK_HOVER_Z_OFFSET);
    expect(buried.depthZOffset).toBeGreaterThan(front.depthZOffset);
    expect(buried.stageWidth).toBeGreaterThan(front.stageWidth);
    expect(buried.stageCenterX - buried.stageWidth / 2).toBeGreaterThanOrEqual(12);
    expect(buried.stageCenterX + buried.stageWidth / 2).toBeLessThanOrEqual(viewport.width - 12);

    // Inspecting a stack item reserves its slot and tucks sibling stack cards back.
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

  it("preserves exact actorInstanceId & materialInstanceId across hand -> Casting -> Stack handle rotation, cancel return, and multi-spell shifts", async () => {
    const { runtime, foilStats } = createHeadlessRuntime();

    // 1. Spawn a foil hand card with handle H1 (`obj-hand-6`).
    const handActor = runtime.registry.acquireActor({
      visualId: "vc.cast.1",
      actionHandle: "obj-hand-6",
      ownerSeatId: "seat-1",
      controllerSeatId: "seat-1",
      zone: "hand",
      visibility: "known",
      space: "camera",
      pose: createCardPose({ position: new THREE.Vector3(-0.35, -0.58, -3.2) }),
      appearance: {
        frontFaceUrl: "https://cards.example/piledriver.png",
        finish: "foil",
        foilParams: { finish: "foil" },
      },
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    const origActorId = handActor.rendering.actorInstanceId;
    const origMatId = handActor.rendering.materialInstanceId;

    // 2. Drag release -> Casting in Foreground space (same actor!).
    const castingPose = createCardPose({
      position: new THREE.Vector3(0.58, -0.18, PHYSICAL_CASTING_Z_OFFSET),
    });
    expect(
      runtime.motion.moveActorTo({
        visualId: "vc.cast.1",
        toSpace: "foreground",
        toPose: castingPose,
        profile: "releaseToCasting",
        reason: "cast-prepare",
      }),
    ).toBe(true);
    for (let i = 0; i < 20; i += 1) runtime.motion.step(1 / 60);

    expect(handActor.physical.space).toBe("foreground");
    expect(handActor.rendering.actorInstanceId).toBe(origActorId);
    expect(handActor.rendering.materialInstanceId).toBe(origMatId);

    // 3. Cancel cast -> exact same actor returns smoothly back to Hand!
    expect(
      runtime.motion.returnActorToRest("vc.cast.1", "inspectReturn", "cast-cancel"),
    ).toBe(true);
    for (let i = 0; i < 25; i += 1) runtime.motion.step(1 / 60);
    expect(handActor.physical.space).toBe("camera");
    expect(handActor.rendering.actorInstanceId).toBe(origActorId);
    expect(handActor.rendering.materialInstanceId).toBe(origMatId);

    // 4. Cast from Inspection -> Casting directly (no return to hand) -> Commit to Stack
    //    with rotated handle `obj-hand-6 -> obj-stack-piledriver-1`!
    runtime.motion.moveActorTo({
      visualId: "vc.cast.1",
      toSpace: "foreground",
      toPose: createCardPose({ position: new THREE.Vector3(0, 0, 0.3) }),
      profile: "inspectEnter",
      reason: "inspect",
    });
    for (let i = 0; i < 15; i += 1) runtime.motion.step(1 / 60);
    expect(handActor.physical.space).toBe("foreground");

    runtime.motion.moveActorTo({
      visualId: "vc.cast.1",
      toSpace: "foreground",
      toPose: castingPose,
      profile: "releaseToCasting",
      reason: "cast-from-inspect",
    });
    for (let i = 0; i < 15; i += 1) runtime.motion.step(1 / 60);

    // Commit to distinct Stack destination and rotate handle in place!
    runtime.registry.rebindActionHandle("vc.cast.1", "obj-stack-piledriver-1");
    const stackPose = createCardPose({
      position: new THREE.Vector3(0.58, 0.16, 0.04),
    });
    runtime.motion.moveActorTo({
      visualId: "vc.cast.1",
      toSpace: "foreground",
      toPose: stackPose,
      profile: "castingToStack",
      reason: "commit-stack",
      updateRestingPose: true,
    });
    for (let i = 0; i < 25; i += 1) runtime.motion.step(1 / 60);

    const onStack = runtime.registry.getByActionHandle("obj-stack-piledriver-1");
    expect(onStack).toBe(handActor);
    expect(onStack!.rendering.actorInstanceId).toBe(origActorId);
    expect(onStack!.rendering.materialInstanceId).toBe(origMatId);
    expect(onStack!.physical.pose.position.y).toBeGreaterThan(castingPose.position.y + 0.25);

    // 5. Spawn a distinct physical spell copy / triggered ability in the same Foreground stack
    //    and rotate the original spell's handle again without remounting!
    const triggerActor = runtime.registry.acquireActor({
      visualId: "vc.trigger.1",
      actionHandle: "stack-trigger-1",
      ownerSeatId: "seat-2",
      controllerSeatId: "seat-2",
      zone: "stack",
      visibility: "known",
      space: "foreground",
      pose: createCardPose({ position: new THREE.Vector3(0.58, 0.26, 0.04) }),
      appearance: { frontFaceUrl: "https://cards.example/trigger.png", finish: "nonfoil" },
    });
    runtime.registry.rebindActionHandle("vc.cast.1", "obj-stack-piledriver-rotated-2");
    expect(runtime.registry.getByActionHandle("obj-stack-piledriver-rotated-2")).toBe(handActor);
    expect(triggerActor.rendering.actorInstanceId).not.toBe(origActorId);

    // 6. Inspect the stack spell and dismiss back to its reserved stack slot.
    runtime.motion.moveActorTo({
      visualId: "vc.cast.1",
      toSpace: "foreground",
      toPose: createCardPose({ position: new THREE.Vector3(0, 0, PHYSICAL_STACK_INSPECT_Z_OFFSET) }),
      profile: "inspectEnter",
      reason: "stack-inspect",
    });
    for (let i = 0; i < 15; i += 1) runtime.motion.step(1 / 60);
    runtime.motion.returnActorToRest("vc.cast.1", "inspectReturn", "stack-inspect-dismiss");
    for (let i = 0; i < 25; i += 1) runtime.motion.step(1 / 60);
    expect(handActor.physical.pose.position.distanceTo(stackPose.position)).toBeLessThan(0.01);
    expect(handActor.rendering.actorInstanceId).toBe(origActorId);

    // Verify planned motion durations match Phase 5 specs.
    expect(CARD_MOTION_PROFILES.releaseToCasting.durationMs).toBeGreaterThanOrEqual(180);
    expect(CARD_MOTION_PROFILES.releaseToCasting.durationMs).toBeLessThanOrEqual(260);
    expect(CARD_MOTION_PROFILES.castingToStack.durationMs).toBeGreaterThanOrEqual(130);
    expect(CARD_MOTION_PROFILES.castingToStack.durationMs).toBeLessThanOrEqual(200);

    runtime.dispose();
    expect(foilStats().active).toBe(0);
  });

  it("passes a 50-cycle cast / cancel / stack / copy / inspect soak with zero leaked GPU resources or foil leases", async () => {
    const { runtime, foilStats } = createHeadlessRuntime();
    const handActor = runtime.registry.acquireActor({
      visualId: "vc.soak.spell",
      actionHandle: "obj-hand-soak-0",
      ownerSeatId: "seat-1",
      controllerSeatId: "seat-1",
      zone: "hand",
      visibility: "known",
      space: "camera",
      pose: createCardPose({ position: new THREE.Vector3(0, -0.6, -3.2) }),
      appearance: {
        frontFaceUrl: "https://cards.example/bolt-foil.png",
        finish: "foil",
        foilParams: { finish: "foil" },
      },
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    const origActorId = handActor.rendering.actorInstanceId;
    const origMatId = handActor.rendering.materialInstanceId;
    let warmupSnap = runtime.resources.getDiagnosticsSnapshot();

    for (let cycle = 1; cycle <= 50; cycle += 1) {
      // Hand -> Casting
      runtime.motion.moveActorTo({
        visualId: "vc.soak.spell",
        toSpace: "foreground",
        toPose: createCardPose({
          position: new THREE.Vector3(0.55, -0.2, PHYSICAL_CASTING_Z_OFFSET),
        }),
        profile: "releaseToCasting",
        reducedMotion: true,
      });

      if (cycle % 2 === 1) {
        // Odd cycles: cancel and return smoothly to Hand
        runtime.motion.returnActorToRest("vc.soak.spell", "inspectReturn");
        runtime.motion.step(0.5);
      } else {
        // Even cycles: commit to Stack with rotated handle + spawn a temporary copy,
        // inspect, dismiss, retire copy, and return spell to hand for next cycle.
        runtime.registry.rebindActionHandle("vc.soak.spell", `obj-stack-soak-${cycle}`);
        runtime.motion.moveActorTo({
          visualId: "vc.soak.spell",
          toSpace: "foreground",
          toPose: createCardPose({ position: new THREE.Vector3(0.55, 0.16, 0.04) }),
          profile: "castingToStack",
          reducedMotion: true,
        });

        const copyId = `vc.soak.copy.${cycle}`;
        runtime.registry.acquireActor({
          visualId: copyId,
          actionHandle: `stack-copy-${cycle}`,
          ownerSeatId: "seat-1",
          controllerSeatId: "seat-1",
          zone: "stack",
          visibility: "known",
          space: "foreground",
          pose: createCardPose({ position: new THREE.Vector3(0.55, 0.24, 0.04) }),
          appearance: {
            frontFaceUrl: "https://cards.example/bolt-foil.png",
            finish: "foil",
            foilParams: { finish: "foil" },
          },
        });
        await new Promise((resolve) => setTimeout(resolve, 0));

        runtime.registry.retireActor(copyId, { breaksContinuity: true });
        runtime.registry.rebindActionHandle("vc.soak.spell", `obj-hand-soak-${cycle}`);
        runtime.motion.moveActorTo({
          visualId: "vc.soak.spell",
          toSpace: "camera",
          toPose: createCardPose({ position: new THREE.Vector3(0, -0.6, -3.2) }),
          profile: "immediate",
          reducedMotion: true,
        });
      }

      expect(handActor.rendering.actorInstanceId).toBe(origActorId);
      expect(handActor.rendering.materialInstanceId).toBe(origMatId);

      if (cycle === 5) {
        warmupSnap = runtime.resources.getDiagnosticsSnapshot();
      }
    }

    const endSnap = runtime.resources.getDiagnosticsSnapshot();
    expect(
      endSnap.ownedResources.geometries - warmupSnap.ownedResources.geometries,
    ).toBeLessThanOrEqual(0);
    expect(
      endSnap.ownedResources.materials - warmupSnap.ownedResources.materials,
    ).toBeLessThanOrEqual(0);
    expect(
      endSnap.ownedResources.textures - warmupSnap.ownedResources.textures,
    ).toBeLessThanOrEqual(0);
    expect(endSnap.activeLeases.textures).toBe(1);
    expect(endSnap.activeLeases.foil).toBe(1);
    expect(foilStats().active).toBe(1);

    runtime.dispose();
    expect(foilStats().active).toBe(0);
    expect(runtime.resources.getDiagnosticsSnapshot().activeLeases.textures).toBe(0);
    expect(runtime.resources.getDiagnosticsSnapshot().activeLeases.foil).toBe(0);
  });
});
