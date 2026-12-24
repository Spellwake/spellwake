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
  createPhysicalCardRuntime,
  type MovementLifecycleEvent,
  type MovementTransitionEvent,
  type MovementTransitionResolver,
} from "./physical-card";

function makeRuntime() {
  const scene = new THREE.Scene();
  const camera = new THREE.PerspectiveCamera(24, 16 / 9, 0.1, 100);
  camera.position.set(0, 18, 22);
  camera.lookAt(0, 0, 0);
  camera.updateMatrixWorld(true);
  const runtime = createPhysicalCardRuntime({ scene, camera });
  return { scene, camera, runtime };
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
    const { runtime } = makeRuntime();
    try {
      const island1 = runtime.registry.acquireActor({
        visualId: "vc.island-1",
        actionHandle: "obj-island-a",
        ownerSeatId: "seat-1",
        zone: "battlefield",
        space: "world",
        pose: { position: [-2, 0.05, 0] },
        appearance: { printingId: "island-m10", frontFaceUrl: "https://art/island.png" },
      });
      const island2 = runtime.registry.acquireActor({
        visualId: "vc.island-2",
        actionHandle: "obj-island-b",
        ownerSeatId: "seat-1",
        zone: "battlefield",
        space: "world",
        pose: { position: [2, 0.05, 0] },
        appearance: { printingId: "island-m10", frontFaceUrl: "https://art/island.png" },
      });
      const id1 = island1.rendering.actorInstanceId;
      const id2 = island2.rendering.actorInstanceId;

      // Destroy Island 1 while Island 2 rotates its server handle (obj-island-b -> obj-island-b2).
      runtime.registry.rebindActionHandle("vc.island-2", "obj-island-b2");
      runtime.registry.retireActor("vc.island-1");

      expect(runtime.registry.getByVisualId("vc.island-1")).toBeUndefined();
      const survivor = runtime.registry.getByActionHandle("obj-island-b2");
      expect(survivor).toBeDefined();
      expect(survivor!.identity.visualId).toBe("vc.island-2");
      expect(survivor!.rendering.actorInstanceId).toBe(id2);
      expect(survivor!.rendering.actorInstanceId).not.toBe(id1);
    } finally {
      runtime.dispose();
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

  it("passes a 50-cycle multi-zone travel soak (draw -> hand -> cast -> stack -> resolve -> combat -> destroy -> reanimate -> tuck) with 0 resource leaks", () => {
    const { runtime } = makeRuntime();
    try {
      const lifecyclePhases: string[] = [];
      runtime.motion.onLifecycle((e) => lifecyclePhases.push(`${e.reason}:${e.phase}`));

      const runCycle = (cycle: number) => {
        const vid = `vc.soak-${cycle}`;
        const actor = runtime.registry.acquireActor({
          visualId: vid,
          actionHandle: `h-hand-${cycle}`,
          ownerSeatId: "seat-1",
          zone: "hand",
          space: "camera",
          pose: { position: [0, -0.5, -3.2] },
        });
        const initialActorId = actor.rendering.actorInstanceId;
        const initialMatId = actor.rendering.materialInstanceId;

        const resolver: MovementTransitionResolver = {
          resolveDestination(ep) {
            if (ep.zone === "stack") {
              return { space: "foreground", pose: { position: [0.5, 0.2, 0.04] }, profile: "castingToStack" };
            }
            if (ep.zone === "battlefield") {
              return { space: "world", pose: { position: [0, 0.05, 1] }, profile: "stackToDestination" };
            }
            if (ep.zone === "graveyard") {
              return { space: "world", pose: { position: [4, 0.05, 2] }, profile: "zoneTravel" };
            }
            return {
              space: "world",
              pose: { position: [-4, 0.05, 2] },
              profile: "zoneTravel",
              retireOnSettle: true,
            };
          },
        };

        const steps: MovementTransitionEvent[] = [
          {
            batchId: `b-${cycle}-cast`,
            category: "stack",
            reason: "cast-commit",
            continuityMode: "continuous",
            breaksContinuity: false,
            sources: [{ visualId: vid, actionHandle: `h-hand-${cycle}`, zone: "hand" }],
            destinations: [{ visualId: vid, actionHandle: `h-stack-${cycle}`, zone: "stack" }],
          },
          {
            batchId: `b-${cycle}-resolve`,
            category: "zone",
            reason: "resolve-permanent",
            continuityMode: "continuous",
            breaksContinuity: false,
            sources: [{ visualId: vid, actionHandle: `h-stack-${cycle}`, zone: "stack" }],
            destinations: [{ visualId: vid, actionHandle: `h-bf-${cycle}`, zone: "battlefield" }],
          },
          {
            batchId: `b-${cycle}-destroy`,
            category: "zone",
            reason: "destroy",
            continuityMode: "continuous",
            breaksContinuity: false,
            sources: [{ visualId: vid, actionHandle: `h-bf-${cycle}`, zone: "battlefield" }],
            destinations: [{ visualId: vid, actionHandle: `h-gy-${cycle}`, zone: "graveyard" }],
          },
          {
            batchId: `b-${cycle}-tuck`,
            category: "zone",
            reason: "put-bottom",
            continuityMode: "anonymous",
            breaksContinuity: true,
            sources: [{ visualId: vid, actionHandle: `h-gy-${cycle}`, zone: "graveyard" }],
            destinations: [{ visualId: null, zone: "library" }],
          },
        ];

        for (let s = 0; s < steps.length; s += 1) {
          runtime.motion.applyMovementTransition(steps[s]!, resolver);
          for (let f = 0; f < 40; f += 1) {
            if (!runtime.step(1 / 60)) break;
          }
          if (s < 3) {
            const live = runtime.registry.getByVisualId(vid);
            expect(live).toBeDefined();
            expect(live!.rendering.actorInstanceId).toBe(initialActorId);
            expect(live!.rendering.materialInstanceId).toBe(initialMatId);
          }
        }
        // After breaksContinuity tuck into library, actor is strictly retired.
        expect(runtime.registry.getByVisualId(vid)).toBeUndefined();
      };

      // Warm up 5 cycles then measure 50 cycles for zero resource growth.
      for (let w = 0; w < 5; w += 1) runCycle(w);
      const afterWarmup = runtime.resources.getDiagnosticsSnapshot();
      for (let c = 5; c < 55; c += 1) runCycle(c);
      const afterSoak = runtime.resources.getDiagnosticsSnapshot();

      expect(runtime.registry.getMetrics().activeCount).toBe(0);
      expect(afterSoak.activeLeases.foil).toBe(0);
      expect(afterSoak.activeLeases.faceDownOverlays).toBe(0);
      expect(afterSoak.ownedResources.geometries - afterWarmup.ownedResources.geometries).toBe(0);
      expect(afterSoak.ownedResources.materials - afterWarmup.ownedResources.materials).toBe(0);
      expect(afterSoak.ownedResources.textures - afterWarmup.ownedResources.textures).toBe(0);
      expect(lifecyclePhases).toContain("resolve-permanent:pickup");
      expect(lifecyclePhases).toContain("resolve-permanent:impact");
      expect(lifecyclePhases).toContain("resolve-permanent:settle");
    } finally {
      runtime.dispose();
    }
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
