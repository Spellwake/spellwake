import { describe, expect, it } from "bun:test";
import * as THREE from "three";
import type { TablePrint } from "@spellwake/booster-pack/table-foil";
import { PhysicalCardResourceManager } from "./resource-manager";

function makeMockTexture(label: string): THREE.Texture {
  const tex = new THREE.Texture();
  tex.name = label;
  return tex;
}

const FOIL_PRINT: TablePrint = {
  finish: "foil",
  edition: "modern",
  set: "dmu",
  rarity: "rare",
  art: "full",
  frame: "2015",
};

describe("physical-card/resource-manager", () => {
  it("shares card geometry and resident sleeve materials across actors with zero GPU readbacks", () => {
    const manager = new PhysicalCardResourceManager({
      loadTexture: async (url) => makeMockTexture(url),
    });

    const bundles = Array.from({ length: 12 }, () =>
      manager.allocateActorResources({
        detail: "table",
        sleeve: { sleeveId: "obsidian", sleeveFinish: "matte", pigmentHex: 0x181c26 },
      }),
    );

    const first = bundles[0]!;
    for (const bundle of bundles) {
      expect(bundle.geometries).toBe(first.geometries);
      expect(bundle.sleeveMaterials).toBe(first.sleeveMaterials);
      expect(bundle.sleeveMaterials.sleeveBack).toBe(first.sleeveMaterials.sleeveBack);
    }

    const snap = manager.getDiagnosticsSnapshot();
    expect(snap.activeLeases.geometrySets).toBe(1);
    expect(snap.activeLeases.sleeveSets).toBe(1);
    expect(snap.counters.gpuReadbacks).toBe(0);

    for (const bundle of bundles) {
      manager.disposeActorResources(bundle);
    }

    const afterDispose = manager.getDiagnosticsSnapshot();
    expect(afterDispose.ownedResources.geometries).toBe(0);
    expect(afterDispose.ownedResources.materials).toBe(0);
    expect(afterDispose.ownedResources.textures).toBe(0);
    expect(afterDispose.activeLeases.geometrySets).toBe(0);
    expect(afterDispose.activeLeases.sleeveSets).toBe(0);

    manager.dispose();
  });

  it("prevents stale faces when a printing swap fails to load", async () => {
    let foilReleaseCalls = 0;
    const manager = new PhysicalCardResourceManager({
      loadTexture: async (url) => {
        if (url === "https://cards.test/broken.webp") return null;
        return makeMockTexture(url);
      },
      bindFoil: () => () => {
        foilReleaseCalls += 1;
      },
    });

    const bundle = manager.allocateActorResources();
    const first = await manager.swapActorFace(bundle, {
      faceKey: "card-a|foil",
      url: "https://cards.test/wind-drake.webp",
      print: FOIL_PRINT,
    });
    expect(first.applied).toBe(true);
    expect(bundle.faceMaterial.map?.name).toBe("https://cards.test/wind-drake.webp");
    expect(bundle.hasFoilLease).toBe(true);

    // Swap to Card B whose texture fails to load: Card A's texture & foil MUST NOT remain!
    const failed = await manager.swapActorFace(bundle, {
      faceKey: "card-b|nonfoil",
      url: "https://cards.test/broken.webp",
      print: null,
    });
    expect(failed.applied).toBe(false);
    expect(failed.failed).toBe(true);
    expect(failed.staleFaceCleared).toBe(true);
    expect(bundle.faceMaterial.map).toBeNull();
    expect(bundle.hasFoilLease).toBe(false);
    expect(foilReleaseCalls).toBe(1);

    const snap = manager.getDiagnosticsSnapshot();
    expect(snap.counters.staleFacesPrevented).toBeGreaterThanOrEqual(1);
    expect(snap.counters.textureLoadFailures).toBe(1);
    expect(snap.activeLeases.foil).toBe(0);

    manager.disposeActorResources(bundle);
    manager.dispose();
    const finalSnap = manager.getDiagnosticsSnapshot();
    expect(finalSnap.ownedResources).toEqual({ geometries: 0, materials: 0, textures: 0 });
  });

  it("ignores out-of-order stale async face loads without leaking texture leases", async () => {
    const resolvers = new Map<string, (tex: THREE.Texture | null) => void>();
    const manager = new PhysicalCardResourceManager({
      maxIdleTextures: 0,
      loadTexture: (url) =>
        new Promise<THREE.Texture | null>((resolve) => {
          resolvers.set(url, resolve);
        }),
    });

    const bundle = manager.allocateActorResources();
    const slowA = manager.swapActorFace(bundle, {
      faceKey: "card-a",
      url: "https://cards.test/slow-a.webp",
    });
    const fastB = manager.swapActorFace(bundle, {
      faceKey: "card-b",
      url: "https://cards.test/fast-b.webp",
    });

    // Resolve B first, then A late.
    resolvers.get("https://cards.test/fast-b.webp")!(makeMockTexture("fast-b"));
    const resB = await fastB;
    expect(resB.applied).toBe(true);
    expect(bundle.faceMaterial.map?.name).toBe("fast-b");

    resolvers.get("https://cards.test/slow-a.webp")!(makeMockTexture("slow-a"));
    const resA = await slowA;
    expect(resA.stale).toBe(true);
    expect(resA.applied).toBe(false);
    expect(bundle.faceMaterial.map?.name).toBe("fast-b");

    manager.disposeActorResources(bundle);
    expect(manager.getDiagnosticsSnapshot().activeLeases.textures).toBe(0);
    expect(manager.getDiagnosticsSnapshot().ownedResources.textures).toBe(0);
    manager.dispose();
  });

  it("disposes per-actor face-down overlay materials on clear and actor disposal (zero leak)", async () => {
    const manager = new PhysicalCardResourceManager({
      maxIdleTextures: 0,
      loadTexture: async (url) => makeMockTexture(url),
    });

    const actor1 = manager.allocateActorResources();
    const overlayMat1 = await manager.setActorFaceDownOverlay(
      actor1,
      "https://cards.test/morph-overlay.webp",
    );
    expect(overlayMat1).not.toBeNull();
    expect(manager.getDiagnosticsSnapshot().activeLeases.faceDownOverlays).toBe(1);

    // Explicit clear disposes overlay material immediately.
    await manager.setActorFaceDownOverlay(actor1, null);
    expect(actor1.faceDownOverlayMaterial).toBeNull();
    expect(manager.getDiagnosticsSnapshot().activeLeases.faceDownOverlays).toBe(0);
    expect(manager.getDiagnosticsSnapshot().counters.faceDownOverlaysDisposed).toBe(1);

    // Disposal while overlay is still active MUST also dispose the overlay material.
    const actor2 = manager.allocateActorResources();
    await manager.setActorFaceDownOverlay(
      actor2,
      "https://cards.test/disguise-overlay.webp",
    );
    expect(manager.getDiagnosticsSnapshot().activeLeases.faceDownOverlays).toBe(1);

    manager.disposeActorResources(actor1);
    manager.disposeActorResources(actor2);

    const snap = manager.getDiagnosticsSnapshot();
    expect(snap.activeLeases.faceDownOverlays).toBe(0);
    expect(snap.activeLeases.textures).toBe(0);
    expect(snap.ownedResources).toEqual({ geometries: 0, materials: 0, textures: 0 });
    expect(snap.counters.faceDownOverlaysCreated).toBe(2);
    expect(snap.counters.faceDownOverlaysDisposed).toBe(2);

    manager.dispose();
  });

  it("passes a 50-cycle face/foil/overlay/pool/dispose soak with 0 leaked resources", async () => {
    let foilActive = 0;
    const manager = new PhysicalCardResourceManager({
      maxIdleTextures: 0,
      loadTexture: async (url) =>
        url.includes("fail") ? null : makeMockTexture(url),
      bindFoil: () => {
        foilActive += 1;
        let released = false;
        return () => {
          if (!released) {
            released = true;
            foilActive -= 1;
          }
        };
      },
    });

    for (let cycle = 0; cycle < 50; cycle++) {
      const bundle = manager.allocateActorResources({
        detail: cycle % 2 === 0 ? "table" : "high",
        sleeve: {
          sleeveId: cycle % 3 === 0 ? "midnight" : "obsidian",
          sleeveFinish: cycle % 2 === 0 ? "matte" : "smooth",
        },
        hasCardWear: cycle % 4 === 0,
      });

      await manager.swapActorFace(bundle, {
        faceKey: `cycle-${cycle}-front`,
        url: `https://cards.test/card-${cycle % 10}.webp`,
        print: cycle % 2 === 0 ? FOIL_PRINT : null,
      });

      if (cycle % 5 === 0) {
        await manager.swapActorFace(bundle, {
          faceKey: `cycle-${cycle}-fail`,
          url: `https://cards.test/fail-${cycle}.webp`,
        });
        expect(bundle.faceMaterial.map).toBeNull();
      }

      if (cycle % 3 === 0) {
        await manager.setActorFaceDownOverlay(
          bundle,
          `https://cards.test/overlay-${cycle % 4}.webp`,
        );
      }

      if (cycle % 2 === 0) {
        manager.resetActorForPool(bundle);
        expect(bundle.faceMaterial.map).toBeNull();
        expect(bundle.hasFoilLease).toBe(false);
        expect(bundle.faceDownOverlayMaterial).toBeNull();
      }

      manager.disposeActorResources(bundle);
    }

    const snap = manager.getDiagnosticsSnapshot();
    expect(foilActive).toBe(0);
    expect(snap.ownedResources.geometries).toBe(0);
    expect(snap.ownedResources.materials).toBe(0);
    expect(snap.ownedResources.textures).toBe(0);
    expect(snap.activeLeases).toEqual({
      geometrySets: 0,
      sleeveSets: 0,
      textures: 0,
      foil: 0,
      faceDownOverlays: 0,
    });
    expect(snap.counters.foilLeasesAcquired).toBe(snap.counters.foilLeasesReleased);
    expect(snap.counters.faceDownOverlaysCreated).toBe(
      snap.counters.faceDownOverlaysDisposed,
    );
    expect(snap.counters.gpuReadbacks).toBe(0);

    manager.dispose();
  });

  it("protects a shared pending texture from eviction when one waiter aborts under maxIdleTextures=0", async () => {
    let resolveShared: ((tex: THREE.Texture | null) => void) | null = null;
    const manager = new PhysicalCardResourceManager({
      maxIdleTextures: 0,
      loadTexture: () =>
        new Promise<THREE.Texture | null>((resolve) => {
          resolveShared = resolve;
        }),
    });

    const actorA = manager.allocateActorResources();
    const actorB = manager.allocateActorResources();

    const pA = manager.swapActorFace(actorA, {
      faceKey: "shared-face",
      url: "https://cards.test/shared.webp",
    });
    const pB = manager.swapActorFace(actorB, {
      faceKey: "shared-face",
      url: "https://cards.test/shared.webp",
    });

    // Abort actorA before the shared texture finishes loading.
    const cancelA = manager.swapActorFace(actorA, {
      faceKey: "cleared",
      url: null,
    });

    resolveShared!(makeMockTexture("shared"));
    await Promise.all([pA, cancelA, pB]);

    // actorB MUST receive the live shared texture with 1 active lease (never prematurely evicted!).
    expect(actorB.faceMaterial.map?.name).toBe("shared");
    expect(manager.getDiagnosticsSnapshot().activeLeases.textures).toBe(1);

    manager.disposeActorResources(actorA);
    manager.disposeActorResources(actorB);
    expect(manager.getDiagnosticsSnapshot().ownedResources).toEqual({
      geometries: 0,
      materials: 0,
      textures: 0,
    });
    manager.dispose();
  });

  it("releases leases cleanly on url:null clear with unchanged faceKey and aborts pending back-face clears", async () => {
    let resolveBack: ((tex: THREE.Texture | null) => void) | null = null;
    const manager = new PhysicalCardResourceManager({
      maxIdleTextures: 0,
      loadTexture: (url) => {
        if (url.includes("back")) {
          return new Promise<THREE.Texture | null>((resolve) => {
            resolveBack = resolve;
          });
        }
        return Promise.resolve(makeMockTexture(url));
      },
      bindFoil: () => () => undefined,
    });

    const bundle = manager.allocateActorResources();
    await manager.swapActorFace(bundle, {
      faceKey: "same-key",
      url: "https://cards.test/front.webp",
      print: FOIL_PRINT,
    });
    expect(bundle.hasFoilLease).toBe(true);
    expect(manager.getDiagnosticsSnapshot().activeLeases.textures).toBe(1);

    // Clear with url: null under the same faceKey -> MUST release texture & foil!
    await manager.swapActorFace(bundle, {
      faceKey: "same-key",
      url: null,
    });
    expect(bundle.faceMaterial.map).toBeNull();
    expect(bundle.hasFoilLease).toBe(false);
    expect(manager.getDiagnosticsSnapshot().activeLeases.textures).toBe(0);
    expect(manager.getDiagnosticsSnapshot().activeLeases.foil).toBe(0);

    // Start pending back-face load, then clear back-face to null before it resolves.
    const pendingBack = manager.swapActorBackFace(bundle, "https://cards.test/back.webp");
    const clearBack = manager.swapActorBackFace(bundle, null);
    resolveBack!(makeMockTexture("back"));
    await Promise.all([pendingBack, clearBack]);
    expect(bundle.backFaceMaterial.map).toBeNull();
    expect(manager.getDiagnosticsSnapshot().activeLeases.textures).toBe(0);

    // registerTexture must not immediately dispose when maxIdleTextures === 0.
    const reg = manager.registerTexture("fallback-1", makeMockTexture("fallback-1"));
    expect(reg.name).toBe("fallback-1");
    expect(manager.getDiagnosticsSnapshot().ownedResources.textures).toBe(1);

    manager.disposeActorResources(bundle);
    manager.dispose();
  });
});
