import { describe, expect, it } from "bun:test";
import * as THREE from "three";
import type { TablePrint } from "@spellwake/booster-pack/table-foil";
import {
  CARD_MOTION_PROFILES,
  computeWorldMatrixForSpacePose,
  createCardPose,
  createPhysicalCardRuntime,
  maxMatrixElementDelta,
  type MovementLifecycleEvent,
  type MovementTransitionEvent,
} from "./index";

function makeMockTexture(name: string): THREE.Texture {
  const tex = new THREE.Texture();
  tex.name = name;
  return tex;
}

const WIND_DRAKE_FOIL: TablePrint = {
  finish: "foil",
  edition: "modern",
  set: "m14",
  rarity: "common",
  art: "normal",
  frame: "2015",
};

function createTestRuntime(reducedMotion = false) {
  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(40, 16 / 9, 0.1, 200);
  camera.position.set(0, 15, 11.5);
  camera.lookAt(0, 0, 0);
  scene.add(camera);

  let activeFoilLeases = 0;
  const runtime = createPhysicalCardRuntime({
    scene,
    camera,
    spaces: { foregroundDistance: 5.0 },
    resources: {
      maxIdleTextures: 0,
      loadTexture: async (url) =>
        url.includes("broken") ? null : makeMockTexture(url),
      bindFoil: () => {
        activeFoilLeases += 1;
        let released = false;
        return () => {
          if (!released) {
            released = true;
            activeFoilLeases -= 1;
          }
        };
      },
    },
    maxPoolSize: 8,
    reducedMotion,
  });

  return {
    scene,
    camera,
    runtime,
    getActiveFoilLeases: () => activeFoilLeases,
  };
}

function runUntilSettled(
  step: (dt: number) => boolean,
  dt = 1 / 60,
  maxSteps = 240,
): number {
  let steps = 0;
  while (steps < maxSteps) {
    steps += 1;
    const stillMoving = step(dt);
    if (!stillMoving) break;
  }
  return steps;
}

describe("physical-card runtime — Phase 2 exit-gate proof", () => {
  it("carries ONE persistent physical card across hand -> inspect -> mid-flight interrupt -> hand -> casting -> stack [H1->H2] -> battlefield [H2->H3] -> graveyard [H3->H4] -> concealed library retire", async () => {
    const { runtime, getActiveFoilLeases } = createTestRuntime();
    const events: MovementLifecycleEvent[] = [];
    const unsubscribe = runtime.motion.onLifecycle((event) => events.push(event));

    // 1. Spawn Wind Drake in Hand (camera space, handle H1).
    const handPose = createCardPose({
      position: [-0.8, -1.65, -3.4],
      quaternion: new THREE.Quaternion().setFromEuler(new THREE.Euler(0.08, 0.04, 0.12)),
      scale: 0.92,
    });
    const actor = runtime.registry.acquireActor({
      visualId: "card-42",
      actionHandle: "H1",
      ownerSeatId: "seat-0",
      zone: "hand",
      space: "camera",
      pose: handPose,
      appearance: {
        printingId: "wind-drake-m14-foil",
        frontFaceUrl: "https://cards.test/wind-drake.webp",
        finish: "foil",
        foilParams: WIND_DRAKE_FOIL,
        sleeveId: "obsidian",
        sleeveFinish: "matte",
      },
    });
    // Wait for initial async texture/foil bind to complete.
    await new Promise((resolve) => setTimeout(resolve, 0));

    const initialRoot = actor.rendering.root;
    const initialActorInstanceId = actor.rendering.actorInstanceId;
    const initialMaterialInstanceId = actor.rendering.materialInstanceId;
    expect(actor.rendering.bundle.hasFoilLease).toBe(true);
    expect(getActiveFoilLeases()).toBe(1);
    expect(runtime.registry.getByActionHandle("H1")).toBe(actor);

    const assertSamePersistentActor = () => {
      const current = runtime.registry.getByVisualId("card-42");
      expect(current).toBe(actor);
      expect(current?.rendering.root).toBe(initialRoot);
      expect(current?.rendering.actorInstanceId).toBe(initialActorInstanceId);
      expect(current?.rendering.materialInstanceId).toBe(initialMaterialInstanceId);
    };

    // 2. Click to inspect: camera -> foreground, verify exact matrix preservation at handoff!
    const worldBeforeInspect = computeWorldMatrixForSpacePose(
      actor.physical.pose,
      actor.physical.space,
      runtime.spaces,
    );
    const inspectPose = createCardPose({
      position: [0, 0.05, 0.3],
      quaternion: new THREE.Quaternion(),
      scale: 1.42,
    });
    runtime.registry.updateInteraction("card-42", { inspected: true });
    runtime.motion.moveActorTo({
      visualId: "card-42",
      toSpace: "foreground",
      toPose: inspectPose,
      profile: "inspectEnter",
      reason: "inspect-open",
    });
    assertSamePersistentActor();
    expect(actor.physical.space).toBe("foreground");
    expect(actor.rendering.root.parent).toBe(runtime.spaces.foreground);

    const worldAtInspectHandoff = computeWorldMatrixForSpacePose(
      actor.physical.pose,
      actor.physical.space,
      runtime.spaces,
    );
    expect(maxMatrixElementDelta(worldBeforeInspect, worldAtInspectHandoff)).toBeLessThan(1e-4);

    // Advance partway (~40% through lift) and interrupt inspection mid-flight!
    for (let i = 0; i < 5; i++) runtime.step(1 / 60);
    expect(runtime.motion.isMoving("card-42")).toBe(true);
    const midFlightWorldBeforeInterrupt = actor.rendering.root.matrixWorld.clone();
    const midFlightSpeed = actor.physical.velocity.linear.length();
    expect(midFlightSpeed).toBeGreaterThan(0.1);

    // 3. Mid-flight interrupt: dismiss inspection -> returns smoothly to live hand slot!
    runtime.registry.updateInteraction("card-42", { inspected: false });
    runtime.motion.returnActorToRest("card-42", "inspectReturn", "inspect-interrupt");
    assertSamePersistentActor();
    expect(actor.physical.space).toBe("camera");
    expect(actor.rendering.root.parent).toBe(runtime.spaces.camera);

    // World matrix at the exact instant of mid-flight interrupt must match (< 1e-4) — ZERO pop!
    const worldAtInterruptHandoff = computeWorldMatrixForSpacePose(
      actor.physical.pose,
      actor.physical.space,
      runtime.spaces,
    );
    expect(
      maxMatrixElementDelta(midFlightWorldBeforeInterrupt, worldAtInterruptHandoff),
    ).toBeLessThan(1e-4);
    // Velocity must still be preserved (non-zero momentum carried across space transfer).
    expect(actor.physical.velocity.linear.length()).toBeGreaterThan(0.1);

    // Let return-to-hand settle cleanly.
    runUntilSettled((dt) => runtime.step(dt));
    expect(actor.physical.pose.position.distanceTo(handPose.position)).toBeLessThan(1e-4);
    expect(actor.interaction.moving).toBe(false);

    // 4. Drag release -> Casting (camera -> foreground).
    const castingPose = createCardPose({
      position: [1.4, -0.35, 0.1],
      quaternion: new THREE.Quaternion(),
      scale: 1.05,
    });
    const worldBeforeCast = actor.rendering.root.matrixWorld.clone();
    runtime.motion.moveActorTo({
      visualId: "card-42",
      toSpace: "foreground",
      toPose: castingPose,
      profile: "releaseToCasting",
      reason: "cast-begin",
    });
    const worldAtCastHandoff = computeWorldMatrixForSpacePose(
      actor.physical.pose,
      actor.physical.space,
      runtime.spaces,
    );
    expect(maxMatrixElementDelta(worldBeforeCast, worldAtCastHandoff)).toBeLessThan(1e-4);
    runUntilSettled((dt) => runtime.step(dt));
    assertSamePersistentActor();

    // 5. Commit onto Stack (distinct destination from Casting, handle rotates H1 -> H2!).
    const stackPose = createCardPose({
      position: [1.4, 0.75, 0.15],
      quaternion: new THREE.Quaternion(),
      scale: 1.0,
    });
    runtime.registry.rebindActionHandle("card-42", "H2");
    expect(runtime.registry.getByActionHandle("H1")).toBeUndefined();
    expect(runtime.registry.getByActionHandle("H2")).toBe(actor);
    runtime.motion.moveActorTo({
      visualId: "card-42",
      toSpace: "foreground",
      toPose: stackPose,
      profile: "castingToStack",
      reason: "cast-commit-stack",
    });
    runUntilSettled((dt) => runtime.step(dt));
    assertSamePersistentActor();

    // 6. Resolve onto Battlefield via MovementTransitionEvent (foreground -> world, handle rotates H2 -> H3!).
    const battlefieldPose = createCardPose({
      position: [1.2, 0.03, 1.8],
      quaternion: new THREE.Quaternion().setFromEuler(new THREE.Euler(-Math.PI / 2, 0, 0)),
      scale: 1.0,
    });
    const resolveTransition: MovementTransitionEvent = {
      batchId: "batch-resolve-1",
      category: "zone-change",
      reason: "resolve-permanent",
      continuityMode: "continuous",
      breaksContinuity: false,
      sources: [{ visualId: "card-42", actionHandle: "H2", zone: "stack", seatId: "seat-0" }],
      destinations: [{ visualId: "card-42", actionHandle: "H3", zone: "battlefield", seatId: "seat-0" }],
    };

    const worldBeforeResolve = actor.rendering.root.matrixWorld.clone();
    const resolvedIds = runtime.motion.applyMovementTransition(resolveTransition, {
      resolveDestination: () => ({
        space: "world",
        pose: battlefieldPose,
        profile: "stackToDestination",
      }),
    });
    expect(resolvedIds).toEqual(["card-42"]);
    expect(runtime.registry.getByActionHandle("H2")).toBeUndefined();
    expect(runtime.registry.getByActionHandle("H3")).toBe(actor);
    expect(actor.physical.space).toBe("world");
    const worldAtResolveHandoff = computeWorldMatrixForSpacePose(
      actor.physical.pose,
      actor.physical.space,
      runtime.spaces,
    );
    expect(maxMatrixElementDelta(worldBeforeResolve, worldAtResolveHandoff)).toBeLessThan(1e-4);
    runUntilSettled((dt) => runtime.step(dt));
    assertSamePersistentActor();
    expect(actor.physical.pose.position.distanceTo(battlefieldPose.position)).toBeLessThan(1e-4);

    // 7. Destroy -> Graveyard (world -> world, handle rotates H3 -> H4!).
    const graveyardPose = createCardPose({
      position: [6.4, 0.05, 3.1],
      quaternion: new THREE.Quaternion().setFromEuler(
        new THREE.Euler(-Math.PI / 2, 0, Math.PI / 2),
      ),
      scale: 0.96,
    });
    runtime.motion.applyMovementTransition(
      {
        batchId: "batch-destroy-1",
        category: "zone-change",
        reason: "destroy",
        continuityMode: "continuous",
        breaksContinuity: false,
        sources: [{ actionHandle: "H3", zone: "battlefield" }],
        destinations: [{ actionHandle: "H4", zone: "graveyard" }],
      },
      {
        resolveDestination: () => ({
          space: "world",
          pose: graveyardPose,
          profile: "zoneTravel",
        }),
      },
    );
    expect(runtime.registry.getByActionHandle("H4")).toBe(actor);
    runUntilSettled((dt) => runtime.step(dt));
    assertSamePersistentActor();

    // Verify lifecycle hook phases fired cleanly in order for resolve & destroy.
    const resolvePhases = events
      .filter((e) => e.reason === "resolve-permanent")
      .map((e) => e.phase);
    expect(resolvePhases[0]).toBe("pickup");
    expect(resolvePhases[1]).toBe("leave");
    expect(resolvePhases).toContain("travel");
    expect(resolvePhases).toContain("impact");
    expect(resolvePhases[resolvePhases.length - 1]).toBe("settle");
    expect(resolvePhases.indexOf("impact")).toBeLessThan(
      resolvePhases.indexOf("settle"),
    );

    // Verify diagnostics snapshot reflects the exact persistent actor & single creation.
    const metrics = runtime.registry.getMetrics();
    expect(metrics.createdCount).toBe(1);
    expect(metrics.handleRebinds).toBe(3); // H1->H2, H2->H3, H3->H4
    expect(metrics.spaceTransfers).toBeGreaterThanOrEqual(4);

    // 8. Concealed shuffle into library (breaksContinuity: true) -> travels and cleanly retires!
    runtime.motion.applyMovementTransition(
      {
        batchId: "batch-shuffle-1",
        category: "hidden",
        reason: "shuffle-into-library",
        continuityMode: "anonymous",
        breaksContinuity: true,
        sources: [{ actionHandle: "H4", zone: "graveyard" }],
        destinations: [{ zone: "library" }],
      },
      {
        resolveDestination: () => ({
          space: "world",
          pose: createCardPose({ position: [7.8, 0.2, 3.1] }),
          profile: "zoneTravel",
        }),
      },
    );
    runUntilSettled((dt) => runtime.step(dt));

    expect(runtime.registry.getByVisualId("card-42")).toBeUndefined();
    expect(runtime.registry.getByActionHandle("H4")).toBeUndefined();
    expect(actor.retired).toBe(true);
    expect(getActiveFoilLeases()).toBe(0);

    const resSnap = runtime.resources.getDiagnosticsSnapshot();
    expect(resSnap.ownedResources).toEqual({ geometries: 0, materials: 0, textures: 0 });
    expect(resSnap.activeLeases).toEqual({
      geometrySets: 0,
      sleeveSets: 0,
      textures: 0,
      foil: 0,
      faceDownOverlays: 0,
    });

    unsubscribe();
    runtime.dispose();
  });

  it("is frame-rate independent across 60Hz, 120Hz, and 240Hz stepping", () => {
    const runAtHz = (hz: number) => {
      const { runtime } = createTestRuntime();
      const actor = runtime.registry.acquireActor({
        visualId: "fps-card",
        ownerSeatId: "seat-0",
        space: "world",
        pose: { position: [0, 0, 0], scale: 1 },
      });
      runtime.motion.moveActorTo({
        visualId: "fps-card",
        toSpace: "world",
        toPose: {
          position: [3.2, 0.5, -2.4],
          quaternion: new THREE.Quaternion().setFromEuler(new THREE.Euler(0, Math.PI / 2, 0)),
          scale: 1.25,
        },
        profile: "stackToDestination",
      });
      const totalTime = 0.1; // 100ms
      const steps = Math.round(totalTime * hz);
      const dt = totalTime / steps;
      for (let i = 0; i < steps; i++) runtime.step(dt);
      const snapshot = {
        pos: actor.physical.pose.position.clone(),
        quat: actor.physical.pose.quaternion.clone(),
        scale: actor.physical.pose.scale.clone(),
        vel: actor.physical.velocity.linear.clone(),
      };
      runtime.dispose();
      return snapshot;
    };

    const s60 = runAtHz(60);
    const s120 = runAtHz(120);
    const s240 = runAtHz(240);

    expect(s60.pos.distanceTo(s120.pos)).toBeLessThan(1e-5);
    expect(s60.pos.distanceTo(s240.pos)).toBeLessThan(1e-5);
    expect(s60.scale.distanceTo(s240.scale)).toBeLessThan(1e-5);
    expect(s60.vel.distanceTo(s240.vel)).toBeLessThan(1e-4);
    expect(Math.abs(s60.quat.dot(s240.quat))).toBeGreaterThan(0.99999);
  });

  it("respects reducedMotion while still emitting deterministic lifecycle hooks", () => {
    const { runtime } = createTestRuntime(true);
    const phases: string[] = [];
    runtime.motion.onLifecycle((e) => phases.push(e.phase));

    const actor = runtime.registry.acquireActor({
      visualId: "rm-card",
      ownerSeatId: "seat-0",
      space: "camera",
      pose: { position: [0, -1, -3] },
    });

    runtime.motion.moveActorTo({
      visualId: "rm-card",
      toSpace: "foreground",
      toPose: { position: [0, 0, 0], scale: 1.4 },
      profile: "inspectEnter",
      reason: "inspect",
    });

    expect(runtime.motion.activeMotionCount).toBe(0);
    expect(actor.physical.space).toBe("foreground");
    expect(actor.physical.pose.scale.x).toBeCloseTo(1.4, 5);
    expect(phases).toEqual(["pickup", "leave", "impact", "settle"]);

    runtime.dispose();
  });

  it("supports split (1:many), merge (many:1), spawn, and cease movement transitions", () => {
    const { runtime } = createTestRuntime();

    // Spawn a Mutate/Meld pile root.
    const root = runtime.registry.acquireActor({
      visualId: "mutate-pile",
      actionHandle: "M1",
      ownerSeatId: "seat-0",
      zone: "battlefield",
      space: "world",
      pose: { position: [0, 0.03, 0] },
    });

    // Split 1 -> 2 (primary keeps actorInstanceId, secondary spawns from exact root pose).
    const splitIds = runtime.motion.applyMovementTransition(
      {
        category: "separation",
        reason: "separate-mutate",
        continuityMode: "split",
        breaksContinuity: false,
        sources: [{ visualId: "mutate-pile", actionHandle: "M1", zone: "battlefield" }],
        destinations: [
          { visualId: "mutate-pile", actionHandle: "M2", zone: "graveyard", seatId: "seat-0" },
          { visualId: "mutate-part-2", actionHandle: "M3", zone: "graveyard", seatId: "seat-0" },
        ],
      },
      {
        resolveDestination: (_ep, _t, idx) => ({
          space: "world",
          pose: { position: [5 + idx * 0.4, 0.04, 2] },
          profile: "zoneTravel",
        }),
      },
    );
    expect(splitIds).toEqual(["mutate-pile", "mutate-part-2"]);
    expect(runtime.registry.getByActionHandle("M2")).toBe(root);
    expect(runtime.registry.getByActionHandle("M3")).toBeDefined();
    runUntilSettled((dt) => runtime.step(dt));

    // Merge 2 -> 1 (primary survives, secondary pools cleanly).
    runtime.motion.applyMovementTransition(
      {
        category: "merge",
        reason: "meld-pair",
        continuityMode: "merge",
        breaksContinuity: false,
        sources: [
          { visualId: "mutate-pile", actionHandle: "M2", zone: "graveyard" },
          { visualId: "mutate-part-2", actionHandle: "M3", zone: "graveyard" },
        ],
        destinations: [
          { visualId: "mutate-pile", actionHandle: "M4", zone: "battlefield" },
        ],
      },
      {
        resolveDestination: () => ({
          space: "world",
          pose: { position: [1, 0.04, 0] },
          profile: "zoneTravel",
        }),
      },
    );
    runUntilSettled((dt) => runtime.step(dt));
    expect(runtime.registry.getByActionHandle("M4")).toBe(root);
    expect(runtime.registry.getByVisualId("mutate-part-2")).toBeUndefined();
    expect(runtime.registry.listPooled().length).toBe(1);

    // Spawn a spell copy and then cease it.
    const spawned = runtime.motion.applyMovementTransition(
      {
        category: "creation",
        reason: "spell-copy",
        continuityMode: "spawn",
        breaksContinuity: false,
        sources: [],
        destinations: [{ visualId: "copy-1", actionHandle: "C1", zone: "stack", seatId: "seat-0" }],
      },
      {
        resolveDestination: () => ({
          space: "foreground",
          pose: { position: [1.4, 0.9, 0.2] },
          profile: "immediate",
        }),
      },
    );
    expect(spawned).toEqual(["copy-1"]);
    expect(runtime.registry.getByActionHandle("C1")).toBeDefined();

    runtime.motion.applyMovementTransition(
      {
        category: "cease",
        reason: "copy-resolved",
        continuityMode: "cease",
        breaksContinuity: false,
        sources: [{ visualId: "copy-1", actionHandle: "C1", zone: "stack" }],
        destinations: [],
      },
      { resolveDestination: () => null },
    );
    expect(runtime.registry.getByVisualId("copy-1")).toBeUndefined();

    runtime.dispose();
  });

  it("passes a 50-cycle inspect/transfer/pool soak via PhysicalCardRuntime with 0 leaked GPU resources", async () => {
    const { runtime, getActiveFoilLeases } = createTestRuntime();

    for (let i = 0; i < 50; i++) {
      const id = `soak-card-${i}`;
      const actor = runtime.registry.acquireActor({
        visualId: id,
        actionHandle: `H-${i}-a`,
        ownerSeatId: "seat-0",
        zone: "hand",
        space: "camera",
        pose: { position: [0, -1.5, -3.5] },
        appearance: {
          printingId: `print-${i % 8}`,
          frontFaceUrl: `https://cards.test/soak-${i % 8}.webp`,
          finish: i % 2 === 0 ? "foil" : "nonfoil",
          foilParams: i % 2 === 0 ? WIND_DRAKE_FOIL : null,
          faceDownOverlayUrl: i % 4 === 0 ? "https://cards.test/morph.webp" : null,
        },
      });
      await new Promise((resolve) => setTimeout(resolve, 0));

      const actorId = actor.rendering.actorInstanceId;
      runtime.registry.rebindActionHandle(id, `H-${i}-b`);
      runtime.motion.moveActorTo({
        visualId: id,
        toSpace: "foreground",
        toPose: { position: [0, 0, 0], scale: 1.4 },
        profile: "inspectEnter",
      });
      runtime.step(1 / 60);
      runtime.motion.moveActorTo({
        visualId: id,
        toSpace: "world",
        toPose: { position: [1, 0.03, 1] },
        profile: "stackToDestination",
      });
      runUntilSettled((dt) => runtime.step(dt));
      expect(actor.rendering.actorInstanceId).toBe(actorId);

      if (i % 2 === 0) {
        runtime.registry.poolActor(id);
      } else {
        runtime.registry.retireActor(id, { breaksContinuity: true });
      }
    }

    // Active cards should be 0; dispose drains any remaining pooled shells.
    expect(runtime.registry.listActive().length).toBe(0);
    expect(getActiveFoilLeases()).toBe(0);

    runtime.dispose();
    const diag = runtime.resources.getDiagnosticsSnapshot();
    expect(diag.ownedResources).toEqual({ geometries: 0, materials: 0, textures: 0 });
    expect(diag.activeLeases).toEqual({
      geometrySets: 0,
      sleeveSets: 0,
      textures: 0,
      foil: 0,
      faceDownOverlays: 0,
    });
    expect(diag.counters.gpuReadbacks).toBe(0);
  });

  it("calibrates all built-in motion profile durations within planned ranges", () => {
    expect(CARD_MOTION_PROFILES.handLift.durationMs).toBeGreaterThanOrEqual(140);
    expect(CARD_MOTION_PROFILES.handLift.durationMs).toBeLessThanOrEqual(190);
    expect(CARD_MOTION_PROFILES.handReturn.durationMs).toBeGreaterThanOrEqual(100);
    expect(CARD_MOTION_PROFILES.handReturn.durationMs).toBeLessThanOrEqual(150);
    expect(CARD_MOTION_PROFILES.inspectEnter.durationMs).toBeGreaterThanOrEqual(180);
    expect(CARD_MOTION_PROFILES.inspectEnter.durationMs).toBeLessThanOrEqual(240);
    expect(CARD_MOTION_PROFILES.inspectReturn.durationMs).toBeGreaterThanOrEqual(140);
    expect(CARD_MOTION_PROFILES.inspectReturn.durationMs).toBeLessThanOrEqual(190);
    expect(CARD_MOTION_PROFILES.tapUntap.durationMs).toBeGreaterThanOrEqual(130);
    expect(CARD_MOTION_PROFILES.tapUntap.durationMs).toBeLessThanOrEqual(180);
    expect(CARD_MOTION_PROFILES.pileExpand.durationMs).toBeGreaterThanOrEqual(200);
    expect(CARD_MOTION_PROFILES.pileExpand.durationMs).toBeLessThanOrEqual(280);
    expect(CARD_MOTION_PROFILES.pileCollapse.durationMs).toBeGreaterThanOrEqual(160);
    expect(CARD_MOTION_PROFILES.pileCollapse.durationMs).toBeLessThanOrEqual(230);
    expect(CARD_MOTION_PROFILES.releaseToCasting.durationMs).toBeGreaterThanOrEqual(180);
    expect(CARD_MOTION_PROFILES.releaseToCasting.durationMs).toBeLessThanOrEqual(260);
    expect(CARD_MOTION_PROFILES.castingToStack.durationMs).toBeGreaterThanOrEqual(130);
    expect(CARD_MOTION_PROFILES.castingToStack.durationMs).toBeLessThanOrEqual(200);
    expect(CARD_MOTION_PROFILES.stackToDestination.durationMs).toBeGreaterThanOrEqual(220);
    expect(CARD_MOTION_PROFILES.stackToDestination.durationMs).toBeLessThanOrEqual(350);
  });

  it("handles batched handle swaps (H1<->H2), re-entrant lifecycle interrupts, delayed moves, and rotated battlefield bounds", () => {
    const { runtime } = createTestRuntime();

    // 1. Batched handle swap (H1 -> H2 and H2 -> H1 in one transition) without aliasing!
    const cardA = runtime.registry.acquireActor({
      visualId: "card-a",
      actionHandle: "H1",
      ownerSeatId: "seat-0",
      zone: "battlefield",
      space: "world",
      pose: {
        position: [-2, 0.03, 0],
        quaternion: new THREE.Quaternion().setFromEuler(new THREE.Euler(-Math.PI / 2, 0, 0)),
      },
    });
    const cardB = runtime.registry.acquireActor({
      visualId: "card-b",
      actionHandle: "H2",
      ownerSeatId: "seat-0",
      zone: "battlefield",
      space: "world",
      pose: {
        position: [2, 0.03, 0],
        quaternion: new THREE.Quaternion().setFromEuler(new THREE.Euler(-Math.PI / 2, 0, 0)),
      },
    });

    // Verify rotated battlefield AABB lies flat (thin in Y, wide in X & Z).
    const sizeA = new THREE.Vector3();
    cardA.rendering.interactionBounds.getSize(sizeA);
    expect(sizeA.y).toBeLessThan(0.2);
    expect(sizeA.z).toBeGreaterThan(3.0);

    runtime.motion.applyMovementTransition(
      {
        category: "reorder",
        reason: "swap-handles",
        continuityMode: "continuous",
        breaksContinuity: false,
        sources: [
          { actionHandle: "H1", zone: "battlefield" },
          { actionHandle: "H2", zone: "battlefield" },
        ],
        destinations: [
          { actionHandle: "H2", zone: "battlefield" },
          { actionHandle: "H1", zone: "battlefield" },
        ],
      },
      {
        resolveDestination: (_ep, _t, idx) => ({
          space: "world",
          pose: { position: [idx === 0 ? 2 : -2, 0.03, 0] },
          profile: "immediate",
        }),
      },
    );
    expect(runtime.registry.getByActionHandle("H2")).toBe(cardA);
    expect(runtime.registry.getByActionHandle("H1")).toBe(cardB);

    // 2. Re-entrant listener interrupting motion during `travel` must NOT corrupt replacement track!
    let interruptedOnce = false;
    const unsub = runtime.motion.onPhase("travel", (evt) => {
      if (evt.visualId === "card-a" && evt.reason === "first-move" && !interruptedOnce) {
        interruptedOnce = true;
        runtime.motion.moveActorTo({
          visualId: "card-a",
          toSpace: "world",
          toPose: { position: [0, 0.03, -4] },
          profile: "zoneTravel",
          reason: "second-move",
        });
      }
    });

    runtime.motion.moveActorTo({
      visualId: "card-a",
      toSpace: "world",
      toPose: { position: [5, 0.03, 5] },
      profile: "zoneTravel",
      reason: "first-move",
    });
    runUntilSettled((dt) => runtime.step(dt));
    expect(interruptedOnce).toBe(true);
    expect(cardA.physical.pose.position.distanceTo(new THREE.Vector3(0, 0.03, -4))).toBeLessThan(1e-3);
    unsub();

    // 3. Delayed moves remain frame-rate independent and hold 0 velocity during delay!
    const runDelayedAtHz = (hz: number) => {
      const ctx = createTestRuntime();
      const actor = ctx.runtime.registry.acquireActor({
        visualId: "delayed",
        ownerSeatId: "seat-0",
        space: "world",
        pose: { position: [0, 0, 0] },
      });
      ctx.runtime.motion.moveActorTo({
        visualId: "delayed",
        toSpace: "world",
        toPose: { position: [3, 0, 0] },
        profile: "zoneTravel",
        delaySec: 0.045,
      });
      // During delay, actor must remain stationary.
      expect(actor.physical.velocity.linear.length()).toBe(0);
      const total = 0.12;
      const steps = Math.round(total * hz);
      for (let i = 0; i < steps; i++) ctx.runtime.step(total / steps);
      const pos = actor.physical.pose.position.clone();
      ctx.runtime.dispose();
      return pos;
    };
    const d60 = runDelayedAtHz(60);
    const d240 = runDelayedAtHz(240);
    expect(d60.distanceTo(d240)).toBeLessThan(1e-4);

    runtime.dispose();
  });
});
