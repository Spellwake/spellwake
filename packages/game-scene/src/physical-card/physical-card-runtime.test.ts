import { describe, expect, it } from "bun:test";
import * as THREE from "three";
import {
  CARD_MOTION_PROFILES,
  CardActorPool,
  CardInteractionController,
  computeWorldMatrixForSpacePose,
  createCardDragGripState,
  createCardSpaceRig,
  maxMatrixElementDelta,
  reparentCardPreservingWorldPose,
  springOmegaForProfile,
  stepCriticallyDampedSpringScalar,
  stepCriticallyDampedSpringVec3,
  updateCardDragGrip,
  type PoolableCardActor,
} from "./index";

interface TestLiveCardActor extends PoolableCardActor {
  actorInstanceId: number;
  readonly materialInstanceId: number;
  readonly faceMaterial: THREE.MeshStandardMaterial;
  faceSourceKey: string;
  hasFoilLease: boolean;
  releaseFoil?: (() => void) | undefined;
  hasFaceDownOverlay: boolean;
  readonly posVel: THREE.Vector3;
}

function createMockLivePool(maxPoolSize = 8) {
  let nextActorId = 0;
  let nextMatId = 0;
  let activeMaterials = 0;
  let activeFoilLeases = 0;

  const pool = new CardActorPool<TestLiveCardActor>({
    maxPoolSize,
    resetForPool(actor) {
      actor.group.removeFromParent();
      actor.group.visible = false;
      actor.group.position.set(0, 0, 0);
      actor.group.quaternion.identity();
      actor.group.scale.set(1, 1, 1);
      actor.releaseFoil?.();
      actor.releaseFoil = undefined;
      actor.hasFoilLease = false;
      actor.hasFaceDownOverlay = false;
      actor.faceMaterial.map = null;
      actor.faceSourceKey = "";
      actor.posVel.set(0, 0, 0);
    },
    disposeActor(actor) {
      actor.group.removeFromParent();
      actor.releaseFoil?.();
      actor.releaseFoil = undefined;
      actor.faceMaterial.dispose();
      activeMaterials -= 1;
    },
  });

  const acquire = (surfaceId: string, foil = false, overlay = false) =>
    pool.acquire(
      surfaceId,
      () => {
        activeMaterials += 1;
        const faceMaterial = new THREE.MeshStandardMaterial();
        const group = new THREE.Group();
        const actor: TestLiveCardActor = {
          surfaceId,
          group,
          actorInstanceId: ++nextActorId,
          materialInstanceId: ++nextMatId,
          faceMaterial,
          faceSourceKey: "card-front",
          hasFoilLease: false,
          hasFaceDownOverlay: overlay,
          posVel: new THREE.Vector3(),
        };
        if (foil) {
          activeFoilLeases += 1;
          actor.hasFoilLease = true;
          let released = false;
          actor.releaseFoil = () => {
            if (!released) {
              released = true;
              activeFoilLeases -= 1;
            }
          };
        }
        return actor;
      },
      (recycled) => {
        recycled.actorInstanceId = ++nextActorId;
        recycled.group.visible = true;
        recycled.faceSourceKey = "card-front";
        recycled.hasFaceDownOverlay = overlay;
        if (foil) {
          activeFoilLeases += 1;
          recycled.hasFoilLease = true;
          let released = false;
          recycled.releaseFoil = () => {
            if (!released) {
              released = true;
              activeFoilLeases -= 1;
            }
          };
        }
      },
    );

  return {
    pool,
    acquire,
    getActiveMaterials: () => activeMaterials,
    getActiveFoilLeases: () => activeFoilLeases,
  };
}

describe("physical-card production runtime — pooling, spring velocity continuity & unified drag grip", () => {
  it("reuses pooled CardActors cleanly by surfaceId, scrubs foil/overlay state, enforces bounded cap, and disposes deterministically", () => {
    const { pool, acquire, getActiveMaterials, getActiveFoilLeases } =
      createMockLivePool(4);
    const parent = new THREE.Group();

    // Acquire 3 actors on surface A (with foil + overlay) and release them.
    const batch1 = [
      acquire("surface-A", true, true),
      acquire("surface-A", true, false),
      acquire("surface-B", false, true),
    ];
    for (const actor of batch1) {
      parent.add(actor.group);
      actor.posVel.set(2, -1, 3);
    }
    expect(getActiveMaterials()).toBe(3);
    expect(getActiveFoilLeases()).toBe(2);

    const firstMatIds = new Set(batch1.map((a) => a.materialInstanceId));
    for (const actor of batch1) {
      expect(pool.release(actor)).toBe(true);
      // Duplicate release is ignored safely.
      expect(pool.release(actor)).toBe(false);
      expect(actor.group.parent).toBeNull();
      expect(actor.group.visible).toBe(false);
      expect(actor.hasFoilLease).toBe(false);
      expect(actor.hasFaceDownOverlay).toBe(false);
      expect(actor.faceSourceKey).toBe("");
      expect(actor.posVel.lengthSq()).toBe(0);
    }
    expect(getActiveFoilLeases()).toBe(0);
    expect(pool.pooledCount).toBe(3);

    // Re-acquire on surface-A and surface-B -> reuses existing THREE.Groups & materials!
    const reusedA = acquire("surface-A", false, false);
    const reusedB = acquire("surface-B", false, false);
    expect(firstMatIds.has(reusedA.materialInstanceId)).toBe(true);
    expect(firstMatIds.has(reusedB.materialInstanceId)).toBe(true);
    expect(getActiveMaterials()).toBe(3);
    expect(pool.getMetrics().poolReuses).toBe(2);
    expect(pool.getMetrics().actorsCreated).toBe(3);

    // Bounded LRU eviction when exceeding maxPoolSize = 4.
    const extras = [
      acquire("surface-C"),
      acquire("surface-C"),
      acquire("surface-C"),
      acquire("surface-C"),
    ];
    pool.release(reusedA);
    pool.release(reusedB);
    for (const extra of extras) pool.release(extra);
    expect(pool.pooledCount).toBe(4);
    expect(pool.getMetrics().evictions).toBeGreaterThanOrEqual(2);

    // Full teardown disposes every pooled actor with zero leaked GPU materials.
    pool.dispose();
    expect(pool.pooledCount).toBe(0);
    expect(getActiveMaterials()).toBe(0);
    expect(getActiveFoilLeases()).toBe(0);
  });

  it("survives a 50-cycle production actor pooling soak with flat material allocations and zero foil leaks", () => {
    const { pool, acquire, getActiveMaterials, getActiveFoilLeases } =
      createMockLivePool(24);
    const scene = new THREE.Scene();

    let warmupMaterials = 0;
    for (let cycle = 1; cycle <= 50; cycle += 1) {
      const live: TestLiveCardActor[] = [];
      for (let i = 0; i < 12; i += 1) {
        const surface = i % 2 === 0 ? "seat-0:matte" : "seat-1:gloss";
        const actor = acquire(surface, i % 3 === 0, i % 5 === 0);
        scene.add(actor.group);
        live.push(actor);
      }
      expect(live).toHaveLength(12);
      for (const actor of live) {
        pool.release(actor);
      }
      if (cycle === 3) {
        warmupMaterials = getActiveMaterials();
      }
    }

    const metrics = pool.getMetrics();
    expect(getActiveMaterials()).toBe(warmupMaterials);
    expect(getActiveFoilLeases()).toBe(0);
    expect(metrics.actorsCreated).toBe(12);
    expect(metrics.poolReuses).toBe(49 * 12);

    pool.dispose();
    expect(getActiveMaterials()).toBe(0);
    expect(pool.pooledCount).toBe(0);
  });

  it("preserves non-zero momentum across mid-lift inspection reversal without zeroing velocity", () => {
    const pos = new THREE.Vector3(0, -1.2, -3.2);
    const liftTarget = new THREE.Vector3(0, 0.4, -2.5);
    const vel = new THREE.Vector3();
    const enterOmega = springOmegaForProfile(CARD_MOTION_PROFILES.inspectEnter);
    const returnOmega = springOmegaForProfile(CARD_MOTION_PROFILES.inspectReturn);

    // Accelerate upward into inspection for 4 frames (~67ms).
    for (let i = 0; i < 4; i += 1) {
      const res = stepCriticallyDampedSpringVec3(pos, liftTarget, vel, enterOmega, 1 / 60);
      expect(res.settled).toBe(false);
    }
    const velocityBeforeInterrupt = vel.clone();
    expect(velocityBeforeInterrupt.y).toBeGreaterThan(2.0);
    expect(velocityBeforeInterrupt.z).toBeGreaterThan(0.5);

    // Mid-lift reversal back to resting hand target: velocity is NOT zeroed!
    const restTarget = new THREE.Vector3(0, -1.2, -3.2);
    const firstReverseStep = stepCriticallyDampedSpringVec3(
      pos,
      restTarget,
      vel,
      returnOmega,
      1 / 120,
    );
    expect(firstReverseStep.settled).toBe(false);
    // Momentum decelerates smoothly rather than snapping/teleporting backward instantaneously.
    expect(vel.y).toBeLessThan(velocityBeforeInterrupt.y);
    expect(vel.y).toBeGreaterThan(-velocityBeforeInterrupt.y);

    // Settles cleanly to rest within epsilon and zeros velocity ONLY once settled.
    let settled = false;
    for (let i = 0; i < 120; i += 1) {
      if (stepCriticallyDampedSpringVec3(pos, restTarget, vel, returnOmega, 1 / 60).settled) {
        settled = true;
        break;
      }
    }
    expect(settled).toBe(true);
    expect(pos.distanceTo(restTarget)).toBe(0);
    expect(vel.length()).toBe(0);
  });

  it("preserves non-zero linear velocity across coordinate-space reparenting (camera -> foreground -> world)", () => {
    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(40, 16 / 9, 0.1, 200);
    camera.position.set(0, 15, 11.5);
    camera.lookAt(0, 0, 0);
    scene.add(camera);
    const rig = createCardSpaceRig({ scene, camera, foregroundDistance: 5.0 });
    rig.updateMatrices();

    const group = new THREE.Group();
    group.position.set(-0.6, -1.1, -3.4);
    rig.camera.add(group);
    const vel = new THREE.Vector3();

    // Simulate active hand drag building real camera-space velocity.
    const dragTarget = new THREE.Vector3(0.4, 0.1, -3.0);
    const dragOmega = springOmegaForProfile(CARD_MOTION_PROFILES.dragFollow);
    for (let i = 0; i < 3; i += 1) {
      stepCriticallyDampedSpringVec3(group.position, dragTarget, vel, dragOmega, 1 / 60);
    }
    expect(vel.length()).toBeGreaterThan(1.0);

    // Reparent camera -> foreground on drag release -> Casting, preserving exact world pose & velocity.
    const beforeWorld = computeWorldMatrixForSpacePose(
      { position: group.position.clone(), quaternion: group.quaternion.clone(), scale: group.scale.clone() },
      "camera",
      rig,
    );
    const transferred = reparentCardPreservingWorldPose(
      group,
      "camera",
      "foreground",
      rig,
      { linear: vel.clone(), angular: new THREE.Vector3(), scale: new THREE.Vector3() },
    );
    const afterWorld = computeWorldMatrixForSpacePose(transferred.pose, "foreground", rig);
    expect(maxMatrixElementDelta(beforeWorld, afterWorld)).toBeLessThan(1e-5);
    expect(transferred.velocity.linear.length()).toBeGreaterThan(1.0);

    // Feed transferred velocity straight into releaseToCasting critically-damped spring!
    vel.copy(transferred.velocity.linear);
    const castingTarget = new THREE.Vector3(0.55, -0.15, 0.1);
    const castOmega = springOmegaForProfile(CARD_MOTION_PROFILES.releaseToCasting);
    const step1 = stepCriticallyDampedSpringVec3(group.position, castingTarget, vel, castOmega, 1 / 60);
    expect(step1.moved).toBe(true);
    expect(vel.length()).toBeGreaterThan(0.2);

    // Reduced-motion snap immediately reaches target and zeroes velocity.
    const snapResult = stepCriticallyDampedSpringVec3(
      group.position,
      castingTarget,
      vel,
      castOmega,
      1 / 60,
      { snap: true },
    );
    expect(snapResult.settled).toBe(true);
    expect(vel.length()).toBe(0);

    // Verify scalar spring has zero overshoot from rest even on coarse 50ms frame.
    const coarse = stepCriticallyDampedSpringScalar(0, 1, 0, 20, 0.05);
    expect(coarse.value).toBeGreaterThan(0);
    expect(coarse.value).toBeLessThanOrEqual(1);

    rig.dispose();
  });

  it("drives unified physical drag grip sway and enforces priority across mandatory decisions & table camera", () => {
    const controller = new CardInteractionController();
    controller.setMandatoryDecision(true);

    // Mandatory decision allows card drags inside opening/decision trays while blocking table camera.
    const down = controller.beginPointerDown({
      targetKind: "card",
      visualId: "scry-1",
      pointerId: 3,
      clientX: 300,
      clientY: 400,
      thresholdPx: 6,
      holdDelayMs: Number.POSITIVE_INFINITY,
    });
    expect(down.owner).toBe("mandatory-decision");
    expect(down.allowTableCamera).toBe(false);

    const moved = controller.handlePointerMove({
      pointerId: 3,
      clientX: 360,
      clientY: 380,
      dtSec: 1 / 60,
      cardHalfWidthPx: 72,
    });
    expect(moved?.held).toBe(true);
    expect(moved?.promotedToDrag).toBe(true);
    expect(Math.abs(moved?.yawRad ?? 0)).toBeGreaterThan(0.005);

    const release = controller.endPointer(3, false);
    expect(release?.wasHeld).toBe(true);
    expect(release?.suppressClick).toBe(true);

    // Standalone live-scene grip sway converges back to neutral when pointer stops moving.
    const grip = createCardDragGripState({
      visualId: "hand-1",
      pointerId: 0,
      clientX: 400,
      clientY: 600,
    });
    grip.held = true;
    const impulse = updateCardDragGrip(grip, 480, 560, 1 / 60, 72);
    expect(Math.abs(impulse.yawRad)).toBeGreaterThan(0.01);
    for (let i = 0; i < 90; i += 1) {
      updateCardDragGrip(grip, 480, 560, 1 / 60, 72);
    }
    expect(Math.abs(grip.yawRad)).toBeLessThan(0.01);
    expect(Math.abs(grip.pitchRad)).toBeLessThan(0.01);
  });
});
