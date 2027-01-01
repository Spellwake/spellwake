import { describe, expect, it } from "bun:test";
import * as THREE from "three";
import {
  PHYSICAL_PILE_WINDOW_HALF,
  clampPhysicalPileScroll,
  computePhysicalPileLayout,
  computePhysicalPileWindow,
  computePileEmergeStaggerSec,
  exposedPhysicalPileIndex,
  maxPhysicalPileScroll,
  sanitizePhysicalPileCard,
  type LivePhysicalPileCard,
} from "./physical-pile-fan";
import {
  CardActorPool,
  createCardSpaceRig,
  type PoolableCardActor,
} from "./physical-card";

describe("physical-pile-fan layout, privacy, windowing & 50-cycle resource soak", () => {
  it("keeps active 3D pile actors bounded to <= 19 even for 100-card libraries while preserving inspected cards", () => {
    const startWindow = computePhysicalPileWindow(100, 0);
    expect(startWindow.length).toBeLessThanOrEqual(PHYSICAL_PILE_WINDOW_HALF * 2 + 1);
    expect(startWindow[0]).toBe(0);

    const midWindow = computePhysicalPileWindow(100, 42.5);
    expect(midWindow.length).toBeLessThanOrEqual(PHYSICAL_PILE_WINDOW_HALF * 2 + 1);
    expect(midWindow).toContain(45);

    const withInspected = computePhysicalPileWindow(100, 60, 2);
    expect(withInspected).toContain(2);
    expect(withInspected.length).toBeLessThanOrEqual(PHYSICAL_PILE_WINDOW_HALF * 2 + 2);
  });

  it("supports continuous float scrubbing and clamps out-of-range or NaN offsets safely", () => {
    expect(maxPhysicalPileScroll(5)).toBe(0);
    expect(maxPhysicalPileScroll(60)).toBe(53);
    expect(clampPhysicalPileScroll(-4, 60)).toBe(0);
    expect(clampPhysicalPileScroll(999, 60)).toBe(53);
    expect(clampPhysicalPileScroll(Number.NaN, 60)).toBe(0);
    expect(clampPhysicalPileScroll(12.35, 60)).toBeCloseTo(12.35, 5);

    const layoutA = computePhysicalPileLayout({
      count: 60,
      scrollPosition: 10.0,
      viewportWidth: 1280,
      viewportHeight: 720,
      kind: "library",
    });
    const layoutB = computePhysicalPileLayout({
      count: 60,
      scrollPosition: 10.5,
      viewportWidth: 1280,
      viewportHeight: 720,
      kind: "library",
    });
    const slotA = layoutA.slotsByIndex.get(13)!;
    const slotB = layoutB.slotsByIndex.get(13)!;
    expect(slotB.stageCenterX).toBeLessThan(slotA.stageCenterX);
  });

  it("keeps depthZOffset strictly bounded for 60-, 100-, and 250-card piles so fan cards never clip inspected cards or camera near plane", () => {
    for (const deckSize of [12, 60, 100, 250]) {
      for (const scroll of [0, Math.floor(deckSize / 2), deckSize - 7]) {
        const layout = computePhysicalPileLayout({
          count: deckSize,
          scrollPosition: scroll,
          viewportWidth: 1280,
          viewportHeight: 720,
          kind: "library",
          hoveredIndex: scroll,
        });
        for (const slot of layout.slots) {
          if (slot.raised) {
            expect(slot.depthZOffset).toBe(0.16);
          } else {
            expect(slot.depthZOffset).toBeGreaterThanOrEqual(-0.11);
            expect(slot.depthZOffset).toBeLessThanOrEqual(0.08);
          }
          expect(slot.depthZOffset).toBeLessThan(0.3);
        }
      }
    }
  });

  it("enforces strict concealment privacy by stripping all identity/art/print/playable fields on face-down cards", () => {
    const rawConcealed: LivePhysicalPileCard = {
      key: "lib:s1:0",
      index: 0,
      faceDown: true,
      faceUrl: "https://cards.scryfall.io/normal/front/secret.jpg",
      backFaceUrl: "https://cards.scryfall.io/normal/back/secret.jpg",
      fallback: { name: "Black Lotus", typeLine: "Artifact" },
      print: { finish: "traditional" },
      playable: true,
    };
    const sanitized = sanitizePhysicalPileCard(rawConcealed);
    expect(sanitized.faceDown).toBe(true);
    expect(sanitized.faceUrl).toBeUndefined();
    expect(sanitized.backFaceUrl).toBeUndefined();
    expect(sanitized.fallback).toBeUndefined();
    expect(sanitized.print).toBeUndefined();
    expect(sanitized.playable).toBeUndefined();

    const revealedTop: LivePhysicalPileCard = {
      key: "obj-top-1",
      index: 0,
      faceDown: false,
      faceUrl: "https://cards.scryfall.io/normal/front/brainstorm.jpg",
      fallback: { name: "Brainstorm", typeLine: "Instant" },
      print: { finish: "traditional" },
      playable: true,
    };
    expect(sanitizePhysicalPileCard(revealedTop)).toBe(revealedTop);
  });

  it("reserves the inspected card slot in place while keeping every other fan card continuously visible and stationary", () => {
    const baseLayout = computePhysicalPileLayout({
      count: 5,
      scrollPosition: 0,
      viewportWidth: 1280,
      viewportHeight: 720,
      kind: "graveyard",
      hoveredIndex: null,
      inspectedIndex: null,
    });
    const inspectLayout = computePhysicalPileLayout({
      count: 5,
      scrollPosition: 0,
      viewportWidth: 1280,
      viewportHeight: 720,
      kind: "graveyard",
      hoveredIndex: null,
      inspectedIndex: 2,
    });

    expect(inspectLayout.slotsByIndex.get(2)?.reserved).toBe(true);
    for (const idx of [0, 1, 3, 4]) {
      const before = baseLayout.slotsByIndex.get(idx)!;
      const during = inspectLayout.slotsByIndex.get(idx)!;
      expect(during.reserved).toBe(false);
      expect(during.stageCenterX).toBeCloseTo(before.stageCenterX, 5);
      expect(during.stageCenterY).toBeCloseTo(before.stageCenterY, 5);
      expect(during.angleRad).toBeCloseTo(before.angleRad, 5);
    }

    const reservedSlot = inspectLayout.slotsByIndex.get(2)!;
    expect(
      exposedPhysicalPileIndex(
        inspectLayout,
        reservedSlot.stageCenterX,
        reservedSlot.stageCenterY,
      ),
    ).not.toBe(2);
  });

  it("lifts the visible top card first (0s stagger) and frames library slightly higher for the bottom scrub slider", () => {
    expect(computePileEmergeStaggerSec(0, 0)).toBe(0);
    expect(computePileEmergeStaggerSec(1, 0)).toBeGreaterThan(0);
    expect(computePileEmergeStaggerSec(5, 0)).toBeGreaterThan(
      computePileEmergeStaggerSec(1, 0),
    );
    expect(computePileEmergeStaggerSec(40, 0)).toBeLessThanOrEqual(0.088);

    const gy = computePhysicalPileLayout({
      count: 10,
      scrollPosition: 0,
      viewportWidth: 1280,
      viewportHeight: 720,
      kind: "graveyard",
    });
    const lib = computePhysicalPileLayout({
      count: 60,
      scrollPosition: 0,
      viewportWidth: 1280,
      viewportHeight: 720,
      kind: "library",
    });
    expect(lib.stageCenterY).toBeLessThan(gy.stageCenterY);
  });

  it("survives 50 pile open/inspect/close cycles via production CardActorPool with zero leaked actors, materials, or foil leases", () => {
    interface PileActor extends PoolableCardActor {
      readonly material: THREE.MeshStandardMaterial;
      inspected: boolean;
      releaseFoil?: (() => void) | undefined;
    }

    let materialsAlive = 0;
    let foilCreated = 0;
    let foilReleased = 0;

    const pool = new CardActorPool<PileActor>({
      maxPoolSize: 24,
      resetForPool(actor) {
        actor.group.removeFromParent();
        actor.group.visible = false;
        actor.inspected = false;
        actor.releaseFoil?.();
        actor.releaseFoil = undefined;
      },
      disposeActor(actor) {
        actor.group.removeFromParent();
        actor.releaseFoil?.();
        actor.releaseFoil = undefined;
        actor.material.dispose();
        materialsAlive -= 1;
      },
    });
    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(24, 16 / 9, 0.1, 200);
    const spaces = createCardSpaceRig({ scene, camera });

    let warmupMaterials = 0;
    for (let cycle = 1; cycle <= 50; cycle += 1) {
      const live: PileActor[] = [];
      for (let i = 0; i < 12; i += 1) {
        const actor = pool.acquire(
          "seat-1:gy",
          () => {
            materialsAlive += 1;
            return {
              surfaceId: "seat-1:gy",
              group: new THREE.Group(),
              material: new THREE.MeshStandardMaterial(),
              inspected: false,
            };
          },
          (recycled) => {
            recycled.group.visible = true;
          },
        );
        if (i % 2 === 0) {
          foilCreated += 1;
          let released = false;
          actor.releaseFoil = () => {
            if (!released) {
              released = true;
              foilReleased += 1;
            }
          };
        }
        spaces.foreground.add(actor.group);
        live.push(actor);
      }

      // Inspect card 0 in place while keeping all 12 fan cards mounted.
      live[0]!.inspected = true;
      expect(spaces.foreground.children.length).toBe(12);
      live[0]!.inspected = false;

      // Close pile: pool every pile actor cleanly.
      for (const actor of live) {
        pool.release(actor);
      }
      expect(spaces.foreground.children.length).toBe(0);

      if (cycle === 5) {
        warmupMaterials = materialsAlive;
      }
    }

    expect(foilCreated).toBe(50 * 6);
    expect(foilReleased).toBe(foilCreated);
    expect(materialsAlive).toBe(warmupMaterials);
    expect(pool.getMetrics().actorsCreated).toBe(12);
    expect(pool.getMetrics().poolReuses).toBe(49 * 12);

    pool.dispose();
    spaces.dispose();
    expect(materialsAlive).toBe(0);
    expect(pool.pooledCount).toBe(0);
  });
});
