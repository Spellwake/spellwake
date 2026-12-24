import { describe, expect, test } from "bun:test";
import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import type {
  ReconciledMovementFrame,
  VisualCardId,
} from "./movement-reconciler";
import {
  createTrackedObjectInspectionState,
  resolveTrackedObjectInspection,
  type BrowsedPileView,
} from "./inspection-continuity";

function makeObject(
  handle: string,
  zoneHandle: string,
  name = "Wind Drake",
): PlayerObject {
  return {
    handle,
    zone: zoneHandle,
    ownerSeatId: "seat-1",
    controllerSeatId: "seat-1",
    identity: {
      kind: "known",
      characteristics: {
        name,
        types: ["creature"],
        subtypes: [],
        supertypes: [],
        colors: ["blue"],
        rulesText: "Flying",
      },
    },
    tapped: false,
    abilities: [],
    counters: [],
  } as unknown as PlayerObject;
}

function makeSnapshot(objects: PlayerObject[]): PlayerSnapshot {
  const bfHandles = objects
    .filter((o) => o.zone === "z-bf")
    .map((o) => o.handle);
  const gyHandles = objects
    .filter((o) => o.zone === "z-gy")
    .map((o) => o.handle);
  return {
    viewerSeatId: "seat-1",
    throughEventSequence: "1",
    visibleObjects: objects,
    zones: [
      {
        handle: "z-bf",
        zoneType: "battlefield",
        ownerSeatId: "seat-1",
        visibility: "visible",
        objects: bfHandles,
      },
      {
        handle: "z-gy",
        zoneType: "graveyard",
        ownerSeatId: "seat-1",
        visibility: "visible",
        objects: gyHandles,
      },
    ],
    stack: [],
    players: [],
  } as unknown as PlayerSnapshot;
}

function makeFrame(
  entries: readonly (readonly [string, VisualCardId])[],
): ReconciledMovementFrame {
  return {
    mode: "forward",
    events: [],
    objectVisualIds: new Map(entries),
    stackVisualIds: new Map(),
    reboundHandles: new Map(),
    droppedStale: false,
  } as unknown as ReconciledMovementFrame;
}

describe("resolveTrackedObjectInspection", () => {
  test("preserves tabletop inspection across opaque server handle rotations and is pure under StrictMode double-render", () => {
    let state = createTrackedObjectInspectionState();
    const vc = "vc.42" as VisualCardId;

    const obj1 = makeObject("n1.handle-a", "z-bf");
    const snap1 = makeSnapshot([obj1]);
    const frame1 = makeFrame([["n1.handle-a", vc]]);

    const r1 = resolveTrackedObjectInspection({
      snapshot: snap1,
      objectByHandle: new Map([[obj1.handle, obj1]]),
      inspectedHandle: "n1.handle-a",
      source: "table",
      pileView: null,
      movementFrame: frame1,
      state,
    });
    expect(r1.object?.handle).toBe("n1.handle-a");
    expect(r1.reboundHandle).toBeNull();
    expect(r1.shouldDismiss).toBe(false);
    // Commit effect after initial render.
    state = r1.nextState;

    // Server rotates opaque handle n1.handle-a -> n1.handle-b while permanent stays on battlefield.
    // Simulate React StrictMode double-render BEFORE effect commits state or setInspection.
    const obj2 = makeObject("n1.handle-b", "z-bf");
    const snap2 = makeSnapshot([obj2]);
    const frame2 = makeFrame([["n1.handle-b", vc]]);
    const args2 = {
      snapshot: snap2,
      objectByHandle: new Map([[obj2.handle, obj2]]),
      inspectedHandle: "n1.handle-a",
      source: "table" as const,
      pileView: null,
      movementFrame: frame2,
      state,
    };

    const r2Pass1 = resolveTrackedObjectInspection(args2);
    const r2Pass2 = resolveTrackedObjectInspection(args2);
    for (const r of [r2Pass1, r2Pass2]) {
      expect(r.object?.handle).toBe("n1.handle-b");
      expect(r.reboundHandle).toBe("n1.handle-b");
      expect(r.shouldDismiss).toBe(false);
    }
  });

  test("dismisses inspection cleanly on rotated-handle and same-handle zone changes even under StrictMode double-render", () => {
    let state = createTrackedObjectInspectionState();
    const vc = "vc.42" as VisualCardId;

    const bfObj = makeObject("n1.bf-1", "z-bf");
    const r1 = resolveTrackedObjectInspection({
      snapshot: makeSnapshot([bfObj]),
      objectByHandle: new Map([[bfObj.handle, bfObj]]),
      inspectedHandle: "n1.bf-1",
      source: "table",
      pileView: null,
      movementFrame: makeFrame([["n1.bf-1", vc]]),
      state,
    });
    state = r1.nextState;

    // Case 1: Permanent moves to graveyard with rotated handle.
    const gyRotated = makeObject("n1.gy-2", "z-gy");
    const rRotated = resolveTrackedObjectInspection({
      snapshot: makeSnapshot([gyRotated]),
      objectByHandle: new Map([[gyRotated.handle, gyRotated]]),
      inspectedHandle: "n1.bf-1",
      source: "table",
      pileView: null,
      movementFrame: makeFrame([["n1.gy-2", vc]]),
      state,
    });
    expect(rRotated.object).toBeNull();
    expect(rRotated.shouldDismiss).toBe(true);

    // Case 2: Same handle moves to graveyard; verify StrictMode double-render stays dismissed.
    const gySameHandle = makeObject("n1.bf-1", "z-gy");
    const sameHandleArgs = {
      snapshot: makeSnapshot([gySameHandle]),
      objectByHandle: new Map([[gySameHandle.handle, gySameHandle]]),
      inspectedHandle: "n1.bf-1",
      source: "table" as const,
      pileView: null,
      movementFrame: makeFrame([["n1.bf-1", vc]]),
      state,
    };
    const rSame1 = resolveTrackedObjectInspection(sameHandleArgs);
    const rSame2 = resolveTrackedObjectInspection(sameHandleArgs);
    expect(rSame1.shouldDismiss).toBe(true);
    expect(rSame2.shouldDismiss).toBe(true);
    expect(rSame2.object).toBeNull();
  });

  test("preserves graveyard pile-fan inspection across handle rotation and dismisses if card leaves pile", () => {
    let state = createTrackedObjectInspectionState();
    const vc = "vc.99" as VisualCardId;

    const gy1 = makeObject("n1.gy-a", "z-gy");
    const pile1: BrowsedPileView = {
      title: "Your Graveyard",
      cards: [{ id: gy1.handle, object: gy1, faceUp: true, playable: false }],
    };

    const r1 = resolveTrackedObjectInspection({
      snapshot: makeSnapshot([gy1]),
      objectByHandle: new Map([[gy1.handle, gy1]]),
      inspectedHandle: "n1.gy-a",
      source: "pile",
      pileView: pile1,
      movementFrame: makeFrame([["n1.gy-a", vc]]),
      state,
    });
    expect(r1.object?.handle).toBe("n1.gy-a");
    expect(r1.shouldDismiss).toBe(false);
    state = r1.nextState;

    // Handle rotates while card remains face-up in graveyard fan.
    const gy2 = makeObject("n1.gy-b", "z-gy");
    const pile2: BrowsedPileView = {
      title: "Your Graveyard",
      cards: [{ id: gy2.handle, object: gy2, faceUp: true, playable: false }],
    };

    const r2 = resolveTrackedObjectInspection({
      snapshot: makeSnapshot([gy2]),
      objectByHandle: new Map([[gy2.handle, gy2]]),
      inspectedHandle: "n1.gy-a",
      source: "pile",
      pileView: pile2,
      movementFrame: makeFrame([["n1.gy-b", vc]]),
      state,
    });
    expect(r2.object?.handle).toBe("n1.gy-b");
    expect(r2.reboundHandle).toBe("n1.gy-b");
    expect(r2.shouldDismiss).toBe(false);
    state = r2.nextState;

    // Card is reanimated onto the battlefield and leaves the graveyard fan.
    const bf3 = makeObject("n1.bf-c", "z-bf");
    const pile3: BrowsedPileView = {
      title: "Your Graveyard",
      cards: [],
    };

    const r3 = resolveTrackedObjectInspection({
      snapshot: makeSnapshot([bf3]),
      objectByHandle: new Map([[bf3.handle, bf3]]),
      inspectedHandle: "n1.gy-b",
      source: "pile",
      pileView: pile3,
      movementFrame: makeFrame([["n1.bf-c", vc]]),
      state,
    });
    expect(r3.object).toBeNull();
    expect(r3.shouldDismiss).toBe(true);
  });
});
