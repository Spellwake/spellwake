import { describe, expect, it } from "bun:test";
import * as THREE from "three";
import {
  MovementLifecycleBus,
  computeBatchStaggerSec,
  computeCombatPostureOffset,
  planAuthoritativeJourneys,
  type LiveMovementFrame,
} from "./physical-zone-travel";
import {
  CARD_MOTION_PROFILES,
  CardActorPool,
  createCardSpaceRig,
  reparentCardPreservingWorldPose,
  springOmegaForProfile,
  stepCriticallyDampedSpringVec3,
  type MovementLifecycleEvent,
  type PoolableCardActor,
} from "./physical-card";

interface SoakTravelActor extends PoolableCardActor {
  actorInstanceId: number;
  readonly materialInstanceId: number;
  readonly material: THREE.MeshStandardMaterial;
  readonly posVel: THREE.Vector3;
}

function makeProductionTravelHarness() {
  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(24, 16 / 9, 0.1, 100);
  camera.position.set(0, 18, 22);
  camera.lookAt(0, 0, 0);
  scene.add(camera);
  camera.updateMatrixWorld(true);
  const spaces = createCardSpaceRig({ scene, camera });
  let nextActorId = 0;
  let nextMatId = 0;
  let materialsAlive = 0;
  const pool = new CardActorPool<SoakTravelActor>({
    maxPoolSize: 24,
    resetForPool(actor) {
      actor.group.removeFromParent();
      actor.group.visible = false;
      actor.posVel.set(0, 0, 0);
    },
    disposeActor(actor) {
      actor.group.removeFromParent();
      actor.material.dispose();
      materialsAlive -= 1;
    },
  });
  const acquire = () =>
    pool.acquire(
      "seat-1:default",
      () => {
        materialsAlive += 1;
        return {
          surfaceId: "seat-1:default",
          group: new THREE.Group(),
          actorInstanceId: ++nextActorId,
          materialInstanceId: ++nextMatId,
          material: new THREE.MeshStandardMaterial(),
          posVel: new THREE.Vector3(),
        };
      },
      (recycled) => {
        recycled.actorInstanceId = ++nextActorId;
        recycled.group.visible = true;
      },
    );
  return {
    spaces,
    pool,
    acquire,
    getMaterialsAlive: () => materialsAlive,
    dispose() {
      pool.dispose();
      spaces.dispose();
    },
  };
}

describe("physical-zone-travel (Phase 6 authoritative resolution, zone travel, combat & soak)", () => {
  it("plans creature resolution (stack -> battlefield) with preserved actor continuity", () => {
    const frame: LiveMovementFrame = {
      continuityMode: "forward",
      fromEventSequence: "15",
      toEventSequence: "16",
      events: [
        {
          eventSequence: "16",
          batchId: "batch-resolve-creature",
          category: "zone",
          reason: "resolve-permanent",
          breaksContinuity: false,
          sources: [
            {
              handle: "obj-stack-1",
              stackHandle: "stack-1",
              visualId: "vc.42",
              zone: "stack",
              ownerSeatId: "seat-1",
              controllerSeatId: "seat-1",
              visibility: "known",
            },
          ],
          destinations: [
            {
              handle: "obj-bf-1",
              visualId: "vc.42",
              zone: "battlefield",
              ownerSeatId: "seat-1",
              controllerSeatId: "seat-1",
              visibility: "known",
            },
          ],
        },
      ],
    };

    const planned = planAuthoritativeJourneys(frame);
    expect(planned.resetImmediate).toBe(false);
    expect(planned.journeys).toHaveLength(1);
    expect(planned.journeys[0]!.kind).toBe("actor-transfer");
    expect(planned.journeys[0]!.preserveActor).toBe(true);
    expect(planned.journeys[0]!.destination?.zone).toBe("battlefield");
  });

  it("plans instant/sorcery resolution (stack -> graveyard) and countered/exiled/bounced replacement effects strictly by authoritative destination", () => {
    const frame: LiveMovementFrame = {
      continuityMode: "forward",
      fromEventSequence: "20",
      toEventSequence: "24",
      events: [
        {
          eventSequence: "21",
          batchId: "b-instant",
          category: "zone",
          reason: "resolve-spell",
          breaksContinuity: false,
          sources: [
            {
              handle: "obj-stack-bolt",
              stackHandle: "stack-bolt",
              visualId: "vc.10",
              zone: "stack",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
          ],
          destinations: [
            {
              handle: "obj-gy-bolt",
              visualId: "vc.10",
              zone: "graveyard",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
          ],
        },
        {
          // Replacement effect: Rest in Peace redirects countered spell -> exile!
          eventSequence: "22",
          batchId: "b-counter-rip",
          category: "stack",
          reason: "counter",
          breaksContinuity: false,
          sources: [
            {
              handle: "obj-stack-countered",
              stackHandle: "stack-countered",
              visualId: "vc.11",
              zone: "stack",
              ownerSeatId: "seat-2",
              visibility: "known",
            },
          ],
          destinations: [
            {
              handle: "obj-exile-countered",
              visualId: "vc.11",
              zone: "exile",
              ownerSeatId: "seat-2",
              visibility: "known",
            },
          ],
        },
        {
          // Remand bounces spell on stack -> owner's hand (actor preserved!)
          eventSequence: "23",
          batchId: "b-remand",
          category: "zone",
          reason: "return-to-hand",
          breaksContinuity: false,
          sources: [
            {
              handle: "obj-stack-remanded",
              stackHandle: "stack-remanded",
              visualId: "vc.12",
              zone: "stack",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
          ],
          destinations: [
            {
              handle: "obj-hand-remanded",
              visualId: "vc.12",
              zone: "hand",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
          ],
        },
        {
          // Spell copy ceases to exist -> clean visual retirement
          eventSequence: "24",
          batchId: "b-copy-cease",
          category: "creation",
          reason: "copy-ceased",
          breaksContinuity: true,
          sources: [
            {
              stackHandle: "stack-copy-1",
              visualId: "vc.99",
              zone: "stack",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
          ],
          destinations: [],
        },
      ],
    };

    const planned = planAuthoritativeJourneys(frame);
    expect(planned.journeys.map((j) => [j.reason, j.kind, j.destination?.zone ?? null, j.preserveActor])).toEqual([
      ["resolve-spell", "pile-departure", "graveyard", false],
      ["counter", "pile-departure", "exile", false],
      ["return-to-hand", "actor-transfer", "hand", true],
      ["copy-ceased", "copy-cease", null, false],
    ]);
  });

  it("coordinates simultaneous board wipe events sharing batchId with deterministic stagger", () => {
    const frame: LiveMovementFrame = {
      continuityMode: "forward",
      fromEventSequence: "30",
      toEventSequence: "33",
      events: [0, 1, 2, 3].map((i) => ({
        eventSequence: String(30 + i),
        batchId: "batch-wrath-of-god",
        category: "zone",
        reason: "destroy",
        breaksContinuity: false,
        sources: [
          {
            handle: `obj-bf-creature-${i}`,
            visualId: `vc.${100 + i}`,
            zone: "battlefield",
            ownerSeatId: i < 2 ? "seat-1" : "seat-2",
            visibility: "known",
          },
        ],
        destinations: [
          {
            handle: `obj-gy-creature-${i}`,
            visualId: `vc.${100 + i}`,
            zone: "graveyard",
            ownerSeatId: i < 2 ? "seat-1" : "seat-2",
            visibility: "known",
          },
        ],
      })),
    };

    const planned = planAuthoritativeJourneys(frame);
    expect(planned.journeys).toHaveLength(4);
    expect(planned.journeys[0]!.delaySec).toBe(0);
    for (let i = 1; i < planned.journeys.length; i += 1) {
      expect(planned.journeys[i]!.delaySec).toBeGreaterThan(planned.journeys[i - 1]!.delaySec);
      expect(planned.journeys[i]!.batchId).toBe("batch-wrath-of-god");
      expect(planned.journeys[i]!.batchSize).toBe(4);
    }
    expect(computeBatchStaggerSec(3, 4, "destroy")).toBeLessThanOrEqual(0.28);
  });

  it("handles Mutate/Meld 1:many separate splits and many:1 merges cleanly", () => {
    const splitFrame: LiveMovementFrame = {
      continuityMode: "forward",
      fromEventSequence: "40",
      toEventSequence: "41",
      events: [
        {
          eventSequence: "41",
          batchId: "batch-mutate-split",
          category: "relationship",
          reason: "separate",
          breaksContinuity: false,
          sources: [
            {
              handle: "obj-merged-1",
              visualId: "vc.50",
              zone: "battlefield",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
          ],
          destinations: [
            {
              handle: "obj-part-a",
              visualId: "vc.50",
              zone: "battlefield",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
            {
              handle: "obj-part-b",
              visualId: "vc.51",
              zone: "battlefield",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
          ],
        },
      ],
    };

    const splitPlan = planAuthoritativeJourneys(splitFrame);
    expect(splitPlan.journeys).toHaveLength(2);
    expect(splitPlan.journeys[0]!.kind).toBe("actor-transfer");
    expect(splitPlan.journeys[0]!.preserveActor).toBe(true);
    expect(splitPlan.journeys[1]!.kind).toBe("split-spawn");
    expect(splitPlan.journeys[1]!.preserveActor).toBe(false);

    const mergeFrame: LiveMovementFrame = {
      continuityMode: "forward",
      fromEventSequence: "41",
      toEventSequence: "42",
      events: [
        {
          eventSequence: "42",
          batchId: "batch-mutate-merge",
          category: "relationship",
          reason: "merge",
          breaksContinuity: false,
          sources: [
            {
              handle: "obj-stack-mutator",
              stackHandle: "stack-mutator",
              visualId: "vc.60",
              zone: "stack",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
            {
              handle: "obj-bf-host",
              visualId: "vc.61",
              zone: "battlefield",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
          ],
          destinations: [
            {
              handle: "obj-bf-merged",
              visualId: "vc.61",
              zone: "battlefield",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
          ],
        },
      ],
    };

    const mergePlan = planAuthoritativeJourneys(mergeFrame);
    expect(mergePlan.journeys).toHaveLength(2);
    expect(mergePlan.journeys[0]!.kind).toBe("merge-consume");
    expect(mergePlan.journeys[0]!.preserveActor).toBe(false);
    expect(mergePlan.journeys[1]!.kind).toBe("actor-transfer");
    expect(mergePlan.journeys[1]!.preserveActor).toBe(true);
  });

  it("enforces strict privacy & anonymous teardown on put-top/put-bottom with breaksContinuity=true", () => {
    const frame: LiveMovementFrame = {
      continuityMode: "forward",
      fromEventSequence: "50",
      toEventSequence: "52",
      events: [
        {
          eventSequence: "51",
          batchId: "batch-tuck",
          category: "zone",
          reason: "put-bottom",
          breaksContinuity: true,
          sources: [
            {
              handle: "obj-bf-tucked",
              visualId: "vc.77",
              zone: "battlefield",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
          ],
          destinations: [
            {
              visualId: null,
              zone: "library",
              ownerSeatId: "seat-1",
              visibility: "anonymous",
              positionHint: "bottom",
            },
          ],
        },
        {
          eventSequence: "52",
          batchId: "batch-draw",
          category: "zone",
          reason: "draw",
          breaksContinuity: false,
          sources: [
            {
              visualId: null,
              zone: "library",
              ownerSeatId: "seat-1",
              visibility: "anonymous",
              positionHint: "top",
            },
          ],
          destinations: [
            {
              handle: "obj-hand-drawn",
              visualId: "vc.78",
              zone: "hand",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
          ],
        },
      ],
    };

    const planned = planAuthoritativeJourneys(frame);
    expect(planned.journeys[0]!.preserveActor).toBe(false);
    expect(planned.journeys[0]!.flipFaceDown).toBe(true);
    expect(planned.journeys[0]!.breaksContinuity).toBe(true);
    expect(planned.journeys[1]!.kind).toBe("pile-arrival");
    expect(planned.journeys[1]!.flipFaceUp).toBe(true);
  });

  it("emits zero invented forward journeys on replay backward seek and disconnect/reconnect snapshot-reset", () => {
    const replaySeek: LiveMovementFrame = {
      continuityMode: "replay-seek",
      fromEventSequence: "100",
      toEventSequence: "42",
      events: [
        // Even if a buggy caller passed stale events, replay-seek MUST drop them.
        {
          eventSequence: "42",
          batchId: "stale",
          category: "zone",
          reason: "destroy",
          breaksContinuity: false,
          sources: [],
          destinations: [],
        },
      ],
    };
    const seekPlan = planAuthoritativeJourneys(replaySeek);
    expect(seekPlan.resetImmediate).toBe(true);
    expect(seekPlan.journeys).toHaveLength(0);

    const reconnect: LiveMovementFrame = {
      continuityMode: "snapshot-reset",
      fromEventSequence: "88",
      toEventSequence: "88",
      events: [],
    };
    const reconnectPlan = planAuthoritativeJourneys(reconnect);
    expect(reconnectPlan.resetImmediate).toBe(true);
    expect(reconnectPlan.journeys).toHaveLength(0);
  });

  it("destroys one of two identical duplicate permanents without swapping the surviving actor's identity", () => {
    const harness = makeProductionTravelHarness();
    try {
      const activeByVisual = new Map<string, SoakTravelActor>();
      const island1 = harness.acquire();
      island1.group.position.set(-2, 0.05, 0);
      harness.spaces.world.add(island1.group);
      activeByVisual.set("vc.island-1", island1);

      const island2 = harness.acquire();
      island2.group.position.set(2, 0.05, 0);
      harness.spaces.world.add(island2.group);
      activeByVisual.set("vc.island-2", island2);

      const id1 = island1.actorInstanceId;
      const id2 = island2.actorInstanceId;

      // Destroy Island 1 and pool it while Island 2 survives untouched.
      activeByVisual.delete("vc.island-1");
      harness.pool.release(island1);

      expect(activeByVisual.get("vc.island-1")).toBeUndefined();
      const survivor = activeByVisual.get("vc.island-2");
      expect(survivor).toBeDefined();
      expect(survivor!.actorInstanceId).toBe(id2);
      expect(survivor!.actorInstanceId).not.toBe(id1);
      expect(survivor!.group.parent).toBe(harness.spaces.world);
      expect(harness.pool.pooledCount).toBe(1);

      harness.pool.release(island2);
    } finally {
      harness.dispose();
    }
  });

  it("computes combat attacker advance & blocker approach posture and emits typed lifecycle hooks", () => {
    const attackerPosture = computeCombatPostureOffset({
      cardX: 400,
      cardY: 500,
      cardWidth: 100,
      stageHeight: 600,
      isAttacking: true,
    });
    expect(attackerPosture.dy).toBeLessThan(0); // advances toward center
    expect(attackerPosture.liftUnits).toBeGreaterThan(0);

    const blockerPosture = computeCombatPostureOffset({
      cardX: 300,
      cardY: 200,
      cardWidth: 100,
      stageHeight: 600,
      isAttacking: false,
      blockedAttackerPos: { x: 400, y: 450 },
    });
    expect(blockerPosture.dx).toBeGreaterThan(0);
    expect(blockerPosture.dy).toBeGreaterThan(0);

    const bus = new MovementLifecycleBus();
    const seen: MovementLifecycleEvent[] = [];
    const unsub = bus.onLifecycle((ev) => seen.push(ev));
    bus.emitQuick({
      phase: "pickup",
      visualId: "vc.att-1",
      actorInstanceId: 7,
      reason: "declare-attacker",
      fromSpace: "world",
      toSpace: "world",
      progress: 0,
      category: "combat",
    });
    bus.emitQuick({
      phase: "impact",
      visualId: "vc.att-1",
      actorInstanceId: 7,
      reason: "combat-damage",
      fromSpace: "world",
      toSpace: "world",
      progress: 0.9,
      category: "combat",
    });
    bus.emitQuick({
      phase: "settle",
      visualId: "vc.att-1",
      actorInstanceId: 7,
      reason: "combat-strike",
      fromSpace: "world",
      toSpace: "world",
      progress: 1,
      category: "combat",
    });
    unsub();
    expect(seen.map((e) => [e.phase, e.reason, e.category])).toEqual([
      ["pickup", "declare-attacker", "combat"],
      ["impact", "combat-damage", "combat"],
      ["settle", "combat-strike", "combat"],
    ]);
  });

  it("passes a 50-cycle multi-zone travel soak (hand -> stack -> battlefield -> graveyard -> tuck) using production CardActorPool + spring integrator with 0 resource leaks", () => {
    const harness = makeProductionTravelHarness();
    const bus = new MovementLifecycleBus();
    try {
      const lifecyclePhases: string[] = [];
      bus.onLifecycle((e) => lifecyclePhases.push(`${e.reason}:${e.phase}`));

      const castOmega = springOmegaForProfile(CARD_MOTION_PROFILES.castingToStack);
      const resolveOmega = springOmegaForProfile(CARD_MOTION_PROFILES.stackToDestination);
      const travelOmega = springOmegaForProfile(CARD_MOTION_PROFILES.zoneTravel);

      const stepTo = (actor: SoakTravelActor, target: THREE.Vector3, omega: number) => {
        for (let f = 0; f < 50; f += 1) {
          if (stepCriticallyDampedSpringVec3(actor.group.position, target, actor.posVel, omega, 1 / 60).settled) {
            break;
          }
        }
      };

      const runCycle = (cycle: number) => {
        const vid = `vc.soak-${cycle}`;
        const actor = harness.acquire();
        actor.group.position.set(0, -0.5, -3.2);
        harness.spaces.camera.add(actor.group);
        const initialActorId = actor.actorInstanceId;
        const initialMatId = actor.materialInstanceId;

        harness.spaces.updateMatrices();
        // Hand (camera) -> Stack (foreground)
        const toStack = reparentCardPreservingWorldPose(actor.group, "camera", "foreground", harness.spaces);
        actor.posVel.copy(toStack.velocity.linear);
        stepTo(actor, new THREE.Vector3(0.5, 0.2, 0.04), castOmega);
        expect(actor.actorInstanceId).toBe(initialActorId);
        expect(actor.materialInstanceId).toBe(initialMatId);

        // Stack (foreground) -> Battlefield (world)
        bus.emitQuick({
          phase: "pickup",
          visualId: vid,
          actorInstanceId: actor.actorInstanceId,
          reason: "resolve-permanent",
          fromSpace: "foreground",
          toSpace: "world",
          progress: 0,
          category: "zone",
        });
        const toBoard = reparentCardPreservingWorldPose(actor.group, "foreground", "world", harness.spaces);
        actor.posVel.copy(toBoard.velocity.linear);
        stepTo(actor, new THREE.Vector3(0, 0.05, 1), resolveOmega);
        bus.emitQuick({
          phase: "impact",
          visualId: vid,
          actorInstanceId: actor.actorInstanceId,
          reason: "resolve-permanent",
          fromSpace: "foreground",
          toSpace: "world",
          progress: 0.9,
          category: "zone",
        });
        bus.emitQuick({
          phase: "settle",
          visualId: vid,
          actorInstanceId: actor.actorInstanceId,
          reason: "resolve-permanent",
          fromSpace: "foreground",
          toSpace: "world",
          progress: 1,
          category: "zone",
        });
        expect(actor.actorInstanceId).toBe(initialActorId);

        // Battlefield -> Graveyard -> Library tuck (pooled cleanly on breaksContinuity retire)
        stepTo(actor, new THREE.Vector3(4, 0.05, 2), travelOmega);
        stepTo(actor, new THREE.Vector3(-4, 0.05, 2), travelOmega);
        harness.pool.release(actor);
        expect(actor.group.parent).toBeNull();
      };

      for (let w = 0; w < 5; w += 1) runCycle(w);
      const afterWarmup = harness.getMaterialsAlive();
      for (let c = 5; c < 55; c += 1) runCycle(c);
      const afterSoak = harness.getMaterialsAlive();

      expect(afterSoak - afterWarmup).toBe(0);
      expect(harness.pool.getMetrics().actorsCreated).toBe(1);
      expect(harness.pool.getMetrics().poolReuses).toBe(54);
      expect(lifecyclePhases).toContain("resolve-permanent:pickup");
      expect(lifecyclePhases).toContain("resolve-permanent:impact");
      expect(lifecyclePhases).toContain("resolve-permanent:settle");
    } finally {
      bus.clear();
      harness.dispose();
    }
    expect(harness.getMaterialsAlive()).toBe(0);
  });

  it("handles stack -> anonymous hand bounce, stack ability completion, coalesced anonymous batches, and attacker target bias", () => {
    const frame: LiveMovementFrame = {
      continuityMode: "forward",
      fromEventSequence: "70",
      toEventSequence: "73",
      events: [
        {
          eventSequence: "71",
          batchId: "batch-remand",
          category: "zone",
          reason: "return-to-hand",
          breaksContinuity: true,
          sources: [
            {
              stackHandle: "stk-opp-spell",
              visualId: "vc.opp-spell",
              zone: "stack",
              ownerSeatId: "seat-2",
              visibility: "known",
            },
          ],
          destinations: [
            {
              visualId: null,
              zone: "hand",
              ownerSeatId: "seat-2",
              visibility: "anonymous",
            },
          ],
        },
        {
          eventSequence: "72",
          batchId: "batch-ability-done",
          category: "stack",
          reason: "resolve-ability",
          breaksContinuity: false,
          sources: [
            {
              stackHandle: "stk-trig-1",
              visualId: "vc.trig-1",
              zone: "stack",
              ownerSeatId: "seat-1",
              visibility: "known",
            },
          ],
          destinations: [],
        },
        {
          eventSequence: "73",
          batchId: "batch-mill4",
          category: "zone",
          reason: "mill",
          breaksContinuity: false,
          sources: [
            {
              visualId: null,
              zone: "library",
              ownerSeatId: "seat-2",
              visibility: "anonymous",
              count: 4,
            },
          ],
          destinations: [
            {
              visualId: null,
              zone: "graveyard",
              ownerSeatId: "seat-2",
              visibility: "anonymous",
              count: 4,
            },
          ],
        },
      ],
    };

    const planned = planAuthoritativeJourneys(frame);
    expect(planned.journeys).toHaveLength(6); // 1 bounce + 1 ability cease + 4 expanded mills
    expect(planned.journeys[0]!.kind).toBe("pile-departure");
    expect(planned.journeys[0]!.flipFaceDown).toBe(true);
    expect(planned.journeys[1]!.kind).toBe("copy-cease");
    const mills = planned.journeys.slice(2);
    expect(mills.every((j) => j.kind === "transient-travel")).toBe(true);
    expect(mills.map((j) => j.batchIndex)).toEqual([0, 1, 2, 3]);
    expect(mills.every((j) => j.batchSize === 4)).toBe(true);
    expect(mills[3]!.delaySec).toBeGreaterThan(mills[0]!.delaySec);

    const biased = computeCombatPostureOffset({
      cardX: 300,
      cardY: 500,
      cardWidth: 100,
      stageHeight: 600,
      isAttacking: true,
      attackerTargetPos: { x: 600, y: 120 },
    });
    expect(biased.dx).toBeGreaterThan(0);
    expect(biased.dy).toBeLessThan(0);
  });
});
