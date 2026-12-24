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
  CardActorRegistry,
  PhysicalCardResourceManager,
  createCardSpaceRig,
} from "./physical-card";

describe("physical-pile-fan layout, privacy, windowing & 50-cycle resource soak", () => {
  it("keeps active 3D pile actors bounded to <= 19 even for 100-card libraries while preserving inspected cards", () => {
    const startWindow = computePhysicalPileWindow(100, 0);
    expect(startWindow.length).toBeLessThanOrEqual(PHYSICAL_PILE_WINDOW_HALF * 2 + 1);
    expect(startWindow[0]).toBe(0);

    const midWindow = computePhysicalPileWindow(100, 42.5);
    expect(midWindow.length).toBeLessThanOrEqual(PHYSICAL_PILE_WINDOW_HALF * 2 + 1);
    expect(midWindow).toContain(45);

    // Even if scrolled far away, an inspected card stays materialized in the window.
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
          // Always strictly behind the Foreground inspection plane (+0.30).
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
      print: { finish: "foil" },
      playable: true,
    };
    const sanitized = sanitizePhysicalPileCard(rawConcealed);
    expect(sanitized.faceDown).toBe(true);
    expect(sanitized.faceUrl).toBeUndefined();
    expect(sanitized.backFaceUrl).toBeUndefined();
    expect(sanitized.fallback).toBeUndefined();
    expect(sanitized.print).toBeUndefined();
    expect(sanitized.playable).toBeUndefined();

    // Authorized revealed top-of-library card retains full printing data.
    const revealedTop: LivePhysicalPileCard = {
      key: "obj-top-1",
      index: 0,
      faceDown: false,
      faceUrl: "https://cards.scryfall.io/normal/front/brainstorm.jpg",
      fallback: { name: "Brainstorm", typeLine: "Instant" },
      print: { finish: "foil" },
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

    // Reserved inspected slot is skipped during fan hit-testing.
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

  it("survives 50 pile open/inspect/close cycles with zero leaked actors, geometries, materials, textures, or foil leases", async () => {
    let foilCreated = 0;
    let foilReleased = 0;
    const texCache = new Map<string, THREE.Texture>();
    const resources = new PhysicalCardResourceManager({
      loadTexture: async (url) => {
        let tex = texCache.get(url);
        if (!tex) {
          tex = new THREE.DataTexture(new Uint8Array([255, 255, 255, 255]), 1, 1);
          texCache.set(url, tex);
        }
        return tex;
      },
      bindFoil: () => {
        foilCreated += 1;
        return () => {
          foilReleased += 1;
        };
      },
    });
    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(24, 16 / 9, 0.1, 200);
    const spaces = createCardSpaceRig({ scene, camera });
    const registry = new CardActorRegistry({ resources, roots: spaces });

    let warmupDiag: ReturnType<PhysicalCardResourceManager["getDiagnosticsSnapshot"]> | null =
      null;

    for (let cycle = 1; cycle <= 50; cycle += 1) {
      const pileKeys: string[] = [];
      for (let i = 0; i < 12; i += 1) {
        const key = `gy-${cycle}-${i}`;
        const actor = registry.acquireActor({
          visualId: key,
          actionHandle: key,
          ownerSeatId: "seat-1",
          controllerSeatId: "seat-1",
          zone: "graveyard",
          visibility: "known",
          space: "foreground",
          appearance: {
            frontFaceUrl: `https://example.invalid/gy-${i % 6}.jpg`,
            finish: i % 2 === 0 ? "foil" : "nonfoil",
            foilParams: i % 2 === 0 ? { finish: "foil" } : null,
          },
        });
        pileKeys.push(actor.identity.visualId);
      }
      await new Promise((resolve) => setTimeout(resolve, 0));

      // Simulate inspecting card 0 inside the still-visible fan and returning it.
      const inspected = registry.getByVisualId(pileKeys[0]!)!;
      inspected.interaction.inspected = true;
      expect(registry.listActive().length).toBe(12);
      inspected.interaction.inspected = false;
      expect(registry.listActive().length).toBe(12);

      // Close pile: pool/release every pile actor cleanly.
      for (const visualId of pileKeys) {
        registry.poolActor(visualId);
      }
      expect(registry.listActive().length).toBe(0);

      if (cycle === 5) {
        warmupDiag = resources.getDiagnosticsSnapshot();
      }
    }

    const endDiag = resources.getDiagnosticsSnapshot();
    expect(registry.listActive().length).toBe(0);
    expect(foilCreated).toBeGreaterThan(0);
    expect(foilReleased).toBe(foilCreated);
    expect(endDiag.activeLeases.foil).toBe(0);
    expect(endDiag.counters.gpuReadbacks).toBe(0);
    expect(endDiag.ownedResources.materials).toBe(warmupDiag!.ownedResources.materials);
    expect(endDiag.ownedResources.geometries).toBe(warmupDiag!.ownedResources.geometries);
    expect(endDiag.ownedResources.textures).toBeLessThanOrEqual(
      warmupDiag!.ownedResources.textures,
    );

    registry.dispose();
    spaces.dispose();
    resources.dispose();
    for (const tex of texCache.values()) tex.dispose();
  });
});
