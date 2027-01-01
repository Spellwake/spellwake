import { describe, expect, it } from "bun:test";
import * as THREE from "three";
import {
  PHYSICAL_DECISION_DRAG_Z,
  PHYSICAL_DECISION_HOVER_Z,
  PHYSICAL_OPENING_DRAG_Z,
  PHYSICAL_OPENING_HOVER_Z,
  computeDecisionTrayLayout,
  decisionTrayMotion,
  computeOpeningHandLayout,
  resolveDecisionDropTarget,
  type LivePhysicalDecisionZone,
  type LivePhysicalOpeningHandCard,
} from "./physical-opening-decision";
import {
  CARD_MOTION_PROFILES,
  createCardSpaceRig,
  reparentCardPreservingWorldPose,
  springOmegaForProfile,
  stepCriticallyDampedSpringVec3,
} from "./physical-card";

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
    expect(portrait.slots[0]!.stageCenterY).toBeLessThan(portrait.slots[4]!.stageCenterY);
  });

  it("preserves exact 3D group & world pose continuity from Opening Hand Keep -> ordinary Hand via space reparenting + spring", () => {
    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(24, 16 / 9, 0.1, 100);
    camera.position.set(0, 18, 22);
    camera.lookAt(0, 0, 0);
    scene.add(camera);
    const spaces = createCardSpaceRig({ scene, camera });
    try {
      spaces.updateMatrices();
      const cardGroup = new THREE.Group();
      cardGroup.position.set(0, 0, 0.04);
      spaces.foreground.add(cardGroup);
      const posVel = new THREE.Vector3();

      // Keep reparents the EXACT same 3D group from Foreground -> Camera hand space.
      const transferred = reparentCardPreservingWorldPose(
        cardGroup,
        "foreground",
        "camera",
        spaces,
        { linear: posVel.clone(), angular: new THREE.Vector3(), scale: new THREE.Vector3() },
      );
      posVel.copy(transferred.velocity.linear);
      expect(cardGroup.parent).toBe(spaces.camera);

      const handTarget = new THREE.Vector3(-0.4, -0.5, -3.2);
      const omega = springOmegaForProfile(CARD_MOTION_PROFILES.zoneTravel);
      for (let i = 0; i < 60; i += 1) {
        if (stepCriticallyDampedSpringVec3(cardGroup.position, handTarget, posVel, omega, 1 / 60).settled) {
          break;
        }
      }
      expect(cardGroup.position.distanceTo(handTarget)).toBeLessThan(0.01);
      expect(cardGroup.parent).toBe(spaces.camera);
    } finally {
      spaces.dispose();
    }
  });

  it("sounds a tray opening and committed moves, ignoring previews and filtering", () => {
    const tray = (...keys: string[]) => ({
      decisionId: "scry",
      peeking: false,
      hoveredKey: null,
      zones: [{ id: "top", label: "Top", cards: keys.map(key => ({ key })) }],
    });
    const original = tray("a", "b");
    const moved = tray("b", "a");
    expect(decisionTrayMotion(null, original)).toBe("pile-expand");
    expect(decisionTrayMotion(original, moved)).toBe("reorder");
    expect(decisionTrayMotion(original, { ...tray("a", "b"), hoveredKey: "b" })).toBeNull();
    expect(decisionTrayMotion(original, tray("a"))).toBeNull();
    expect(decisionTrayMotion(original, { ...moved, peeking: true })).toBeNull();
    expect(decisionTrayMotion(original, {
      ...moved,
      draggedCard: { key: "b", sourceZoneId: "top", stageX: 0, stageY: 0, gripOffsetX: 0, gripOffsetY: 0 },
    })).toBeNull();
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
