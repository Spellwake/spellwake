import { describe, expect, it } from "bun:test";
import * as THREE from "three";
import {
  PHYSICAL_DECISION_DRAG_Z,
  PHYSICAL_DECISION_HOVER_Z,
  PHYSICAL_OPENING_DRAG_Z,
  PHYSICAL_OPENING_HOVER_Z,
  computeDecisionTrayLayout,
  computeOpeningHandLayout,
  resolveDecisionDropTarget,
  type LivePhysicalDecisionZone,
  type LivePhysicalOpeningHandCard,
} from "./physical-opening-decision";
import { createPhysicalCardRuntime } from "./physical-card";

describe("physical-opening-decision (Opening Hand, Mulligans, Scry/Surveil/Order 3D layouts)", () => {
  it("computes bounded desktop and portrait opening hand layouts with hover & drag Z elevation", () => {
    const cards: LivePhysicalOpeningHandCard[] = Array.from({ length: 7 }, (_, i) => ({
      key: `obj-hand-${i}`,
      visualId: `vc.open-${i}`,
      fallback: { name: `Card ${i + 1}` },
    }));

    const desktop = computeOpeningHandLayout({
      cards,
      viewportWidth: 1440,
      viewportHeight: 900,
      mode: "opening",
      hoveredKey: "obj-hand-3",
    });
    expect(desktop.portrait).toBe(false);
    expect(desktop.slots).toHaveLength(7);
    const hovered = desktop.slotsByKey.get("obj-hand-3")!;
    const neighbor = desktop.slotsByKey.get("obj-hand-2")!;
    expect(hovered.raised).toBe(true);
    expect(hovered.depthZOffset).toBe(PHYSICAL_OPENING_HOVER_Z);
    expect(hovered.depthZOffset).toBeGreaterThan(neighbor.depthZOffset);
    expect(desktop.slots[0]!.dealDelaySec).toBe(0);
    expect(desktop.slots[6]!.dealDelaySec).toBeGreaterThan(desktop.slots[0]!.dealDelaySec);

    const dragged = computeOpeningHandLayout({
      cards,
      viewportWidth: 1440,
      viewportHeight: 900,
      mode: "bottom",
      draggedCard: {
        key: "obj-hand-1",
        stageX: 700,
        stageY: 620,
        gripOffsetX: 10,
        gripOffsetY: -12,
      },
    });
    const dragSlot = dragged.slotsByKey.get("obj-hand-1")!;
    expect(dragSlot.dragged).toBe(true);
    expect(dragSlot.depthZOffset).toBe(PHYSICAL_OPENING_DRAG_Z);
    expect(dragSlot.stageCenterX).toBe(690);
    expect(dragSlot.stageCenterY).toBe(632);

    const portrait = computeOpeningHandLayout({
      cards,
      viewportWidth: 390,
      viewportHeight: 844,
      mode: "opening",
    });
    expect(portrait.portrait).toBe(true);
    expect(portrait.slots).toHaveLength(7);
    // 2 rows on portrait: card 0 sits above card 4
    expect(portrait.slots[0]!.stageCenterY).toBeLessThan(portrait.slots[4]!.stageCenterY);
  });

  it("preserves exact actorInstanceId & materialInstanceId from Opening Hand Keep -> ordinary Hand", () => {
    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(24, 16 / 9, 0.1, 100);
    camera.position.set(0, 18, 22);
    camera.lookAt(0, 0, 0);
    camera.updateMatrixWorld(true);
    const runtime = createPhysicalCardRuntime({ scene, camera });
    try {
      const openingCard = runtime.registry.acquireActor({
        visualId: "vc.opening-keep-1",
        actionHandle: "obj-open-1",
        ownerSeatId: "seat-1",
        zone: "opening",
        space: "foreground",
        pose: { position: [0, 0, 0.04] },
      });
      const openActorId = openingCard.rendering.actorInstanceId;
      const openMatId = openingCard.rendering.materialInstanceId;

      // Keep transitions the exact same 3D actor from Foreground -> Camera hand space.
      runtime.motion.moveActorTo({
        visualId: "vc.opening-keep-1",
        toSpace: "camera",
        toPose: { position: [-0.4, -0.5, -3.2] },
        profile: "zoneTravel",
        reason: "opening-keep",
      });
      for (let i = 0; i < 40; i += 1) {
        if (!runtime.step(1 / 60)) break;
      }

      const handCard = runtime.registry.getByVisualId("vc.opening-keep-1")!;
      expect(handCard.rendering.actorInstanceId).toBe(openActorId);
      expect(handCard.rendering.materialInstanceId).toBe(openMatId);
      expect(handCard.physical.space).toBe("camera");
    } finally {
      runtime.dispose();
    }
  });

  it("computes Scry/Surveil 2-zone physical decision tray layout, drag reorder preview, and drop target resolution", () => {
    const zones: LivePhysicalDecisionZone[] = [
      {
        id: "top",
        label: "Top of library",
        cards: [
          { key: "scry-1", fallback: { name: "Brainstorm" }, orderIndex: 1 },
          { key: "scry-2", fallback: { name: "Lightning Bolt" }, orderIndex: 2 },
          { key: "scry-3", fallback: { name: "Island" }, orderIndex: 3 },
        ],
      },
      {
        id: "other",
        label: "Bottom of library",
        cards: [{ key: "scry-4", fallback: { name: "Mountain" } }],
      },
    ];

    const resting = computeDecisionTrayLayout({
      zones,
      viewportWidth: 1280,
      viewportHeight: 800,
      hoveredKey: "scry-2",
    });
    expect(resting.zones).toHaveLength(2);
    expect(resting.slots).toHaveLength(4);
    expect(resting.slotsByKey.get("scry-2")!.depthZOffset).toBe(PHYSICAL_DECISION_HOVER_Z);
    expect(resting.slotsByKey.get("scry-1")!.stageCenterX).toBeLessThan(
      resting.slotsByKey.get("scry-3")!.stageCenterX,
    );

    // Drag scry-1 over scry-3 inside "top" -> scry-2 and scry-3 shift left cleanly.
    const slot3 = resting.slotsByKey.get("scry-3")!;
    const dragging = computeDecisionTrayLayout({
      zones,
      viewportWidth: 1280,
      viewportHeight: 800,
      draggedCard: {
        key: "scry-1",
        sourceZoneId: "top",
        stageX: slot3.stageCenterX + 20,
        stageY: slot3.stageCenterY,
        gripOffsetX: 0,
        gripOffsetY: 0,
        previewZoneId: "top",
        previewIndex: 2,
      },
    });
    expect(dragging.slotsByKey.get("scry-1")!.depthZOffset).toBe(PHYSICAL_DECISION_DRAG_Z);
    expect(dragging.slotsByKey.get("scry-2")!.stageCenterX).toBeLessThan(
      resting.slotsByKey.get("scry-2")!.stageCenterX,
    );

    // Dragging over the "other" zone resolves transfer drop target accurately.
    const otherZone = resting.zonesById.get("other")!;
    const drop = resolveDecisionDropTarget(
      resting,
      otherZone.left + otherZone.width * 0.5,
      otherZone.top + otherZone.height * 0.5,
      "scry-1",
    );
    expect(drop).not.toBeNull();
    expect(drop!.zoneId).toBe("other");
  });
});
