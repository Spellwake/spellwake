import { afterEach, describe, expect, it } from "bun:test";
import {
  getCardDiagnosticsSnapshot,
  getLibraryBackDiagnostics,
  recordLibraryBackCapture,
  registerLiveSceneDiagnostics,
  resetCardDiagnosticsCounters,
  setCardDiagnosticsEnabled,
  type LiveSceneDiagnosticsSnapshot,
} from "./card-diagnostics";

function mockSceneSnapshot(rebuilds: number): LiveSceneDiagnosticsSnapshot {
  return {
    actorsCreated: 12,
    actorsDisposed: 1,
    actorsPooled: 4,
    poolReuses: 7,
    activeActorCount: 11,
    leavingActorCount: 0,
    fullSceneRebuilds: rebuilds,
    hoverFastPathUpdates: 3,
    memory: { geometries: 14, textures: 9, materials: 16, programs: 4 },
    ownedResources: { geometries: 14, materials: 16, textures: 9 },
    actors: [
      {
        key: "obj-hand-0",
        actorInstanceId: 1,
        materialInstanceId: 1,
        zone: "hand",
        visible: true,
        raised: false,
        faceDown: false,
        visualIdentity: "id-0",
        faceSourceKey: "url|foil",
        surfaceId: "surface-1",
        hasFoilLease: true,
        hasFaceDownOverlayMaterial: false,
        position: { x: 0, y: 0, z: -3.2 },
        scale: 1,
      },
    ],
    actorsByKey: {
      "obj-hand-0": {
        key: "obj-hand-0",
        actorInstanceId: 1,
        materialInstanceId: 1,
        zone: "hand",
        visible: true,
        raised: false,
        faceDown: false,
        visualIdentity: "id-0",
        faceSourceKey: "url|foil",
        surfaceId: "surface-1",
        hasFoilLease: true,
        hasFaceDownOverlayMaterial: false,
        position: { x: 0, y: 0, z: -3.2 },
        scale: 1,
      },
    },
  };
}

afterEach(() => {
  setCardDiagnosticsEnabled(null);
  resetCardDiagnosticsCounters();
});

describe("card-diagnostics", () => {
  it("does not register scene provider or record readbacks when disabled", () => {
    setCardDiagnosticsEnabled(false);
    recordLibraryBackCapture(12.5, 4.2);
    const cleanup = registerLiveSceneDiagnostics({
      getSnapshot: () => mockSceneSnapshot(5),
      resetCounters: () => undefined,
    });

    const snap = getCardDiagnosticsSnapshot();
    expect(snap.sceneMounted).toBe(false);
    expect(snap.scene).toBeNull();
    expect(snap.libraryBack.gpuReadbackCount).toBe(0);
    expect(snap.libraryBack.dataUrlEncodeCount).toBe(0);

    cleanup();
  });

  it("aggregates scene, library-back, and foil-stage diagnostics and resets cleanly when enabled", () => {
    setCardDiagnosticsEnabled(true);
    let rebuilds = 7;
    const cleanup = registerLiveSceneDiagnostics({
      getSnapshot: () => mockSceneSnapshot(rebuilds),
      resetCounters: () => {
        rebuilds = 0;
      },
    });

    recordLibraryBackCapture(18.25, 3.75);

    const snap = getCardDiagnosticsSnapshot();
    expect(snap.sceneMounted).toBe(true);
    expect(snap.scene?.fullSceneRebuilds).toBe(7);
    expect(snap.scene?.actorsByKey["obj-hand-0"]?.actorInstanceId).toBe(1);
    expect(snap.libraryBack).toEqual({
      gpuReadbackCount: 1,
      gpuReadbackTotalMs: 18.25,
      dataUrlEncodeCount: 1,
      dataUrlEncodeTotalMs: 3.75,
      captureTotalMs: 22,
    });
    expect(snap.foilStages).toEqual({
      foilStageCreated: 0,
      foilStageDisposed: 0,
      foilStageActive: 0,
      foilStagePeakActive: 0,
    });

    resetCardDiagnosticsCounters();
    expect(getCardDiagnosticsSnapshot().scene?.fullSceneRebuilds).toBe(0);
    expect(getLibraryBackDiagnostics().gpuReadbackCount).toBe(0);

    cleanup();
    expect(getCardDiagnosticsSnapshot().sceneMounted).toBe(false);
  });
});
