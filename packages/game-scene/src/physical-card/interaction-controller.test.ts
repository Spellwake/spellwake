import { describe, expect, it } from "bun:test";
import * as THREE from "three";
import {
  CardInteractionController,
  INPUT_PRIORITY_LEVELS,
  computePhysicalCardTilt,
  computePhysicalFlipPose,
  normalizeCardPointer,
  resolveCardCursor,
  resolveInputPriority,
} from "./interaction-controller";

describe("physical-card/interaction-controller", () => {
  it("enforces the exact 6-level input priority hierarchy", () => {
    expect(INPUT_PRIORITY_LEVELS).toEqual([
      "mandatory-decision",
      "active-drag",
      "targeting-combat",
      "inspection-expanded-pile",
      "ordinary-card",
      "table-camera",
    ]);

    const base = {
      hasMandatoryDecision: false,
      activeDragVisualId: null as string | null,
      capturedGestureOwner: null,
      targetingActive: false,
      combatSelectionActive: false,
      inspectedVisualId: null as string | null,
      expandedPileId: null as string | null,
      pointerDownStartedOnCard: false,
      pointerTargetKind: "table" as const,
      pointerTargetVisualId: null as string | null,
    };

    // 6. Bare table allows camera navigation.
    expect(resolveInputPriority("pointerdown", base).owner).toBe("table-camera");
    expect(resolveInputPriority("pointerdown", base).allowTableCamera).toBe(true);

    // 5. Ordinary card beats table camera.
    expect(
      resolveInputPriority("pointerdown", { ...base, pointerTargetKind: "card" }).owner,
    ).toBe("ordinary-card");

    // 4. Inspection / expanded pile beats ordinary card & table camera.
    const inspectDecision = resolveInputPriority("escape", {
      ...base,
      inspectedVisualId: "card-1",
    });
    expect(inspectDecision.owner).toBe("inspection-expanded-pile");
    expect(inspectDecision.dismissesOverlay).toBe(true);
    expect(inspectDecision.allowTableCamera).toBe(false);

    // 3. Targeting / combat beats inspection & ordinary cards.
    expect(
      resolveInputPriority("click", {
        ...base,
        targetingActive: true,
        inspectedVisualId: "card-1",
        pointerTargetKind: "card",
      }).owner,
    ).toBe("targeting-combat");

    // 2. Active drag beats targeting & inspection.
    expect(
      resolveInputPriority("pointermove", {
        ...base,
        activeDragVisualId: "card-2",
        targetingActive: true,
        inspectedVisualId: "card-1",
      }).owner,
    ).toBe("active-drag");

    // 1. Mandatory gameplay decision outranks everything.
    expect(
      resolveInputPriority("pointerdown", {
        ...base,
        hasMandatoryDecision: true,
        activeDragVisualId: "card-2",
        targetingActive: true,
        inspectedVisualId: "card-1",
      }).owner,
    ).toBe("mandatory-decision");
  });

  it("prevents table camera gestures started on a battlefield card from suppressing clicks", () => {
    const controller = new CardInteractionController();

    // Pointer down on a battlefield permanent.
    const down = controller.beginPointerDown({
      targetKind: "card",
      visualId: "perm-1",
      pointerId: 1,
      pointerType: "mouse",
      clientX: 400,
      clientY: 300,
      nowMs: 1000,
    });
    expect(down.owner).toBe("ordinary-card");
    expect(down.allowTableCamera).toBe(false);

    // Small hand jitter (3px, below 5px mouse threshold) drifts onto table background.
    const move = controller.handlePointerMove({
      pointerId: 1,
      clientX: 403,
      clientY: 301,
      dtSec: 1 / 60,
      cardHalfWidthPx: 90,
      nowMs: 1016,
    });
    expect(move?.held).toBe(false);

    // Even if pointer moves over bare table while pointerdown originated on a card,
    // table camera navigation MUST remain blocked.
    const moveArbitration = controller.arbitrate("pointermove", "table");
    expect(moveArbitration.owner).toBe("ordinary-card");
    expect(moveArbitration.allowTableCamera).toBe(false);

    // Pointer up -> NOT promoted to drag -> card click MUST be accepted!
    const release = controller.endPointer(1, false);
    expect(release?.wasHeld).toBe(false);
    expect(release?.suppressClick).toBe(false);
    expect(controller.shouldAcceptCardClick("perm-1")).toBe(true);
  });

  it("promotes real pointer drag, computes tactile sway lean, and suppresses synthetic click on release", () => {
    const controller = new CardInteractionController();

    controller.beginPointerDown({
      targetKind: "card",
      visualId: "hand-card-1",
      pointerId: 7,
      pointerType: "mouse",
      clientX: 200,
      clientY: 500,
      gripLocal: new THREE.Vector3(0.3, -0.2, 0),
      nowMs: 100,
    });

    // Move 40px right -> crosses 5px mouse threshold and promotes to active drag.
    const step1 = controller.handlePointerMove({
      pointerId: 7,
      clientX: 240,
      clientY: 485,
      dtSec: 1 / 60,
      cardHalfWidthPx: 80,
      nowMs: 116,
    });
    expect(step1?.promotedToDrag).toBe(true);
    expect(step1?.held).toBe(true);
    expect(controller.resolveCursor({ targetKind: "card" })).toBe("grabbing");
    expect(controller.arbitrate("pointermove", "table").owner).toBe("active-drag");

    // Continue dragging so spring builds non-zero sway lean & roll.
    const step2 = controller.handlePointerMove({
      pointerId: 7,
      clientX: 295,
      clientY: 470,
      dtSec: 1 / 60,
      cardHalfWidthPx: 80,
      nowMs: 132,
    });
    expect(Math.abs(step2?.yawRad ?? 0)).toBeGreaterThan(0.01);
    expect(Math.abs(step2?.rollRad ?? 0)).toBeGreaterThan(0.005);

    // Release suppresses the trailing synthetic pointer click, but never blocks keyboard clicks.
    const release = controller.endPointer(7, false);
    expect(release?.wasHeld).toBe(true);
    expect(release?.suppressClick).toBe(true);
    expect(controller.shouldAcceptCardClick("hand-card-1", false)).toBe(false);
    expect(controller.shouldAcceptCardClick("hand-card-1", true)).toBe(true);
  });

  it("resolves cursor policy deterministically across all interaction states", () => {
    expect(resolveCardCursor({ targetKind: "card" })).toBe("grab");
    expect(resolveCardCursor({ targetKind: "pile" })).toBe("grab");
    expect(resolveCardCursor({ targetKind: "card", held: true })).toBe("grabbing");
    expect(
      resolveCardCursor({
        targetKind: "card",
        targetingActive: true,
        targetable: true,
      }),
    ).toBe("crosshair");
    expect(resolveCardCursor({ targetKind: "ui-control" })).toBe("pointer");
    expect(resolveCardCursor({ targetKind: "table" })).toBe("default");
    expect(resolveCardCursor({ targetKind: "card", disabled: true })).toBe("default");
  });

  it("computes unified physical card tilt and DFC 180-degree physical flip math", () => {
    const pointer = normalizeCardPointer(
      { left: 100, top: 200, width: 200, height: 280 },
      300,
      200,
    );
    expect(pointer.x).toBeCloseTo(1, 5);
    expect(pointer.y).toBeCloseTo(-1, 5);

    const inspectTilt = computePhysicalCardTilt(pointer.x, pointer.y, {
      mode: "inspect",
    });
    expect(inspectTilt.yawRad).toBeGreaterThan(0);
    expect(inspectTilt.pitchRad).toBeGreaterThan(0);

    const reducedTilt = computePhysicalCardTilt(pointer.x, pointer.y, {
      mode: "inspect",
      reducedMotion: true,
    });
    expect(reducedTilt.pitchRad).toBe(0);
    expect(reducedTilt.yawRad).toBe(0);
    expect(reducedTilt.rollRad).toBe(0);

    // Physical DFC flip: 0 -> 0 rad (0 lift), 0.5 -> PI/2 rad (peak lift), 1 -> PI rad (0 lift).
    const flipStart = computePhysicalFlipPose("back", 0);
    const flipMid = computePhysicalFlipPose("back", 0.5);
    const flipEnd = computePhysicalFlipPose("back", 1);

    expect(flipStart.angleRad).toBeCloseTo(0, 6);
    expect(flipStart.liftZ).toBeCloseTo(0, 6);
    expect(flipMid.angleRad).toBeCloseTo(Math.PI / 2, 6);
    expect(flipMid.liftZ).toBeGreaterThan(0.3);
    expect(flipEnd.angleRad).toBeCloseTo(Math.PI, 6);
    expect(flipEnd.liftZ).toBeCloseTo(0, 6);

    // Flipping back to front returns smoothly from PI -> 0.
    const unflipEnd = computePhysicalFlipPose("front", 1);
    expect(unflipEnd.angleRad).toBeCloseTo(0, 6);
  });

  it("isolates concurrent secondary pointers from clobbering an active card press or drag", () => {
    const controller = new CardInteractionController();

    controller.beginPointerDown({
      targetKind: "card",
      visualId: "perm-1",
      pointerId: 1,
      clientX: 100,
      clientY: 100,
    });

    // Secondary pointer touching bare table must NOT clear pointerDownStartedOnCard or steal camera!
    controller.beginPointerDown({
      targetKind: "table",
      pointerId: 2,
      clientX: 500,
      clientY: 500,
    });
    controller.endPointer(2);

    // Primary pointer 1 is still active on card and blocks camera navigation.
    expect(controller.arbitrate("pointermove", "table").allowTableCamera).toBe(false);

    // First move with nowMs supplied when beginPointerDown omitted nowMs must NOT immediately promote to drag!
    const jitter = controller.handlePointerMove({
      pointerId: 1,
      clientX: 101,
      clientY: 101,
      dtSec: 1 / 60,
      cardHalfWidthPx: 80,
      nowMs: 50_000,
    });
    expect(jitter?.held).toBe(false);

    controller.endPointer(1);
    expect(controller.shouldAcceptCardClick("perm-1")).toBe(true);
  });
});
