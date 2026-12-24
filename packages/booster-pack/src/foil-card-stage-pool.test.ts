import { afterEach, beforeEach, describe, expect, it } from "bun:test";
import * as THREE from "three";
import {
  getMenuCardStagePoolStats,
  mountFoilCardStage,
  mountPhysicalMenuCardStage,
  resetMenuCardStagePoolForTests,
  type MenuCardStageStudioLike,
} from "./foil-card-stage";
import {
  getFoilStageDiagnostics,
  resetFoilStageDiagnostics,
  setCardDiagnosticsEnabled,
} from "./foil-stage-diagnostics";
import type { BakedCardMaps, FoilMaps } from "./table-foil-print";

type MockCanvasContext2D = {
  clearCalls: number;
  clearRect: (x: number, y: number, w: number, h: number) => void;
};

type MockCanvasElement = {
  width: number;
  height: number;
  className: string;
  style: Record<string, string>;
  parent: MockHostElement | null;
  ctx2d: MockCanvasContext2D;
  getContext: (kind: string) => MockCanvasContext2D | null;
  remove: () => void;
};

type MockHostElement = {
  clientWidth: number;
  clientHeight: number;
  children: MockCanvasElement[];
  appendChild: (child: MockCanvasElement) => MockCanvasElement;
};

function createMockCanvas(): MockCanvasElement {
  const ctx2d: MockCanvasContext2D = {
    clearCalls: 0,
    clearRect: () => {
      ctx2d.clearCalls += 1;
    },
  };
  const canvas: MockCanvasElement = {
    width: 320,
    height: 448,
    className: "",
    style: {},
    parent: null,
    ctx2d,
    getContext: (kind: string) => (kind === "2d" ? ctx2d : null),
    remove: () => {
      if (!canvas.parent) return;
      const idx = canvas.parent.children.indexOf(canvas);
      if (idx !== -1) canvas.parent.children.splice(idx, 1);
      canvas.parent = null;
    },
  };
  return canvas;
}

function createMockHost(width = 320, height = 448): MockHostElement {
  const host: MockHostElement = {
    clientWidth: width,
    clientHeight: height,
    children: [],
    appendChild: (child: MockCanvasElement) => {
      child.remove();
      child.parent = host;
      host.children.push(child);
      return child;
    },
  };
  return host;
}

function createFakeBakedMaps(label: string): {
  baked: BakedCardMaps;
  disposedCount: () => number;
} {
  let disposed = 0;
  const cardTex = new THREE.DataTexture(new Uint8Array(4), 1, 1);
  const maskTex = new THREE.DataTexture(new Uint8Array(4), 1, 1);
  const normalTex = new THREE.DataTexture(new Uint8Array(4), 1, 1);
  cardTex.name = `card:${label}`;
  maskTex.name = `mask:${label}`;
  normalTex.name = `normal:${label}`;
  cardTex.addEventListener("dispose", () => {
    disposed += 1;
  });
  maskTex.addEventListener("dispose", () => {
    disposed += 1;
  });
  normalTex.addEventListener("dispose", () => {
    disposed += 1;
  });
  return {
    baked: {
      cardTex: cardTex as unknown as THREE.CanvasTexture,
      maskTex,
      normalTex,
      frameConfidence: new THREE.Vector2(1, 0),
      focalPoint: new THREE.Vector2(0.5, 0.25),
    },
    disposedCount: () => disposed,
  };
}

function createFakeStudio() {
  const renderedFrames: Array<{
    scene: THREE.Scene;
    camera: THREE.PerspectiveCamera;
    frontCardTexName: string | null;
    backCardTexName: string | null;
    finish: number;
    flipY: number;
    liftZ: number;
    tiltX: number;
    tiltY: number;
  }> = [];

  const liveEntries = new Map<string, { isActive: () => boolean }>();
  let wakeCount = 0;
  let rendererAvailable = true;

  const fakeRenderer = {
    capabilities: { getMaxAnisotropy: () => 4 },
  } as unknown as THREE.WebGLRenderer;

  const studio: MenuCardStageStudioLike = {
    getRenderer: () => (rendererAvailable ? fakeRenderer : null),
    registerLive: (entry) => {
      liveEntries.set(entry.id, entry);
      return () => {
        liveEntries.delete(entry.id);
      };
    },
    renderAndBlit: (scene, camera) => {
      const tiltGroup = scene.children.find(
        (child): child is THREE.Group => child instanceof THREE.Group,
      );
      const flipGroup = tiltGroup?.children[0] as THREE.Group | undefined;
      const activeRig = flipGroup?.children.find((child) => child.visible) as
        | THREE.Group
        | undefined;
      const frontMesh = activeRig?.children[1] as THREE.Mesh | undefined;
      const backMesh = activeRig?.children[2] as THREE.Mesh | undefined;
      const frontMat = frontMesh?.material as THREE.ShaderMaterial | undefined;
      const backMat = backMesh?.material as THREE.ShaderMaterial | undefined;
      const frontTex = frontMat?.uniforms?.uCardTex?.value as
        | THREE.Texture
        | null
        | undefined;
      const backTex = backMat?.uniforms?.uCardTex?.value as
        | THREE.Texture
        | null
        | undefined;
      const finishVal = Number(frontMat?.uniforms?.uFinish?.value ?? 0);

      renderedFrames.push({
        scene,
        camera,
        frontCardTexName: frontTex?.name ?? null,
        backCardTexName: backTex?.name ?? null,
        finish: finishVal,
        flipY: flipGroup?.rotation.y ?? 0,
        liftZ: tiltGroup?.position.z ?? 0,
        tiltX: tiltGroup?.rotation.x ?? 0,
        tiltY: tiltGroup?.rotation.y ?? 0,
      });
      return true;
    },
    wake: () => {
      wakeCount += 1;
    },
  };

  return {
    studio,
    renderedFrames,
    liveEntries,
    getWakeCount: () => wakeCount,
    setRendererAvailable: (available: boolean) => {
      rendererAvailable = available;
    },
  };
}

let prevDocument: unknown;
let prevWindow: unknown;

beforeEach(() => {
  prevDocument = (globalThis as Record<string, unknown>).document;
  prevWindow = (globalThis as Record<string, unknown>).window;
  (globalThis as Record<string, unknown>).document = {
    createElement: (tag: string) => {
      if (tag === "canvas") return createMockCanvas();
      throw new Error(`Unexpected createElement(${tag})`);
    },
  };
  (globalThis as Record<string, unknown>).window = {
    devicePixelRatio: 2,
    matchMedia: () => ({ matches: false }),
  };
  resetMenuCardStagePoolForTests();
  resetFoilStageDiagnostics();
  setCardDiagnosticsEnabled(true);
});

afterEach(() => {
  resetMenuCardStagePoolForTests();
  resetFoilStageDiagnostics();
  setCardDiagnosticsEnabled(null);
  if (prevDocument === undefined) {
    delete (globalThis as Record<string, unknown>).document;
  } else {
    (globalThis as Record<string, unknown>).document = prevDocument;
  }
  if (prevWindow === undefined) {
    delete (globalThis as Record<string, unknown>).window;
  } else {
    (globalThis as Record<string, unknown>).window = prevWindow;
  }
});

describe("foil-card-stage shared 3D pool", () => {
  it("reuses pooled Scene, Camera, CardGeometry, and Materials across 50 mount/unmount cycles with 0 leaks", () => {
    const { studio, renderedFrames, liveEntries } = createFakeStudio();
    const plate = new THREE.DataTexture(new Uint8Array(4), 1, 1);
    const lut = new THREE.DataTexture(new Uint8Array(4), 1, 1);
    let activeFoilLeases = 0;

    const loadFinishFn = (finish: string): FoilMaps | null => {
      if (finish === "nonfoil") return null;
      activeFoilLeases += 1;
      return {
        plate,
        lut,
        tile: undefined,
        release: () => {
          activeFoilLeases -= 1;
        },
      };
    };

    const disposedTrackers: Array<() => number> = [];
    const loadFaceBakedFn = (url: string): BakedCardMaps => {
      const created = createFakeBakedMaps(url);
      disposedTrackers.push(created.disposedCount);
      return created.baked;
    };

    const host = createMockHost();
    let warmupStats: ReturnType<typeof getMenuCardStagePoolStats> | null = null;
    let firstScene: THREE.Scene | null = null;
    let firstCamera: THREE.PerspectiveCamera | null = null;

    for (let cycle = 0; cycle < 50; cycle += 1) {
      let readyCount = 0;
      const isFoil = cycle % 2 === 0;
      const isDfc = cycle % 3 === 0;
      const handle = mountPhysicalMenuCardStage(
        host as unknown as HTMLElement,
        {
          url: `https://cards.example/front-${cycle}.jpg`,
          backUrl: isDfc ? `https://cards.example/back-${cycle}.jpg` : null,
          finish: isFoil ? "traditional" : "nonfoil",
          borderColor: cycle % 5 === 0 ? "gold" : "black",
          squareCorners: cycle % 7 === 0,
          wearTier: cycle % 4 === 0 ? "mp" : "nm",
          onReady: () => {
            readyCount += 1;
          },
        },
        {
          studio,
          loadFinishFn,
          loadFaceBakedFn,
          now: () => 1000 + cycle * 50,
        },
      );

      expect(handle).not.toBeNull();
      expect(readyCount).toBe(1);
      expect(host.children.length).toBe(1);

      const frame = renderedFrames[renderedFrames.length - 1]!;
      if (cycle === 0) {
        firstScene = frame.scene;
        firstCamera = frame.camera;
      } else {
        // Exact same Three.js Scene and PerspectiveCamera reused from the pool.
        expect(frame.scene).toBe(firstScene);
        expect(frame.camera).toBe(firstCamera);
      }
      expect(frame.frontCardTexName).toBe(
        `card:https://cards.example/front-${cycle}.jpg`,
      );
      expect(frame.finish).toBe(isFoil ? 1 : 0);

      if (isDfc) {
        handle!.setFlipPose(Math.PI, 0.2);
        const flippedFrame = renderedFrames[renderedFrames.length - 1]!;
        expect(flippedFrame.flipY).toBeCloseTo(Math.PI, 5);
        expect(flippedFrame.liftZ).toBeCloseTo(0.2, 5);
        expect(flippedFrame.backCardTexName).toBe(
          `card:https://cards.example/back-${cycle}.jpg`,
        );
      }

      handle!.dispose();
      expect(host.children.length).toBe(0);

      if (cycle === 0) {
        warmupStats = getMenuCardStagePoolStats();
      }
    }

    const endStats = getMenuCardStagePoolStats();
    const diag = getFoilStageDiagnostics();

    // After warmup (cycle 0), cycles 1..49 allocate ZERO new scenes, cameras,
    // geometries, materials, or slots.
    expect(warmupStats!.scenesCreated).toBe(1);
    expect(warmupStats!.camerasCreated).toBe(1);
    expect(warmupStats!.geometriesCreated).toBe(4);
    expect(warmupStats!.materialsCreated).toBe(3);
    expect(warmupStats!.slotsCreated).toBe(1);

    expect(endStats.scenesCreated - warmupStats!.scenesCreated).toBe(0);
    expect(endStats.camerasCreated - warmupStats!.camerasCreated).toBe(0);
    expect(endStats.geometriesCreated - warmupStats!.geometriesCreated).toBe(0);
    expect(endStats.materialsCreated - warmupStats!.materialsCreated).toBe(0);
    expect(endStats.slotsCreated - warmupStats!.slotsCreated).toBe(0);

    expect(endStats.poolReuses).toBe(49);
    expect(endStats.activeSlots).toBe(0);
    expect(endStats.slotsInPool).toBe(1);
    expect(endStats.activeCardTextures).toBe(0);
    expect(endStats.texturesCreated).toBe(endStats.texturesDisposed);
    expect(activeFoilLeases).toBe(0);
    expect(liveEntries.size).toBe(0);

    // Every single per-card GPU texture created across all 50 cycles was disposed.
    for (const getDisposed of disposedTrackers) {
      expect(getDisposed()).toBe(3);
    }

    // Diagnostics remain 100% accurate and track pool reuse cleanly.
    expect(diag).toEqual({
      foilStageCreated: 1,
      foilStageDisposed: 50,
      foilStageActive: 0,
      foilStagePeakActive: 1,
      foilStagePoolReuses: 49,
    });

    plate.dispose();
    lut.dispose();
  });

  it("clears textures, uniforms, pose, and display canvas on release so Card A can never bleed onto Card B", async () => {
    const { studio, renderedFrames } = createFakeStudio();
    const host = createMockHost();

    let resolveCardB!: (baked: BakedCardMaps) => void;
    let rejectCardC!: (err: Error) => void;
    const cardABaked = createFakeBakedMaps("card-A-front");
    const cardABackBaked = createFakeBakedMaps("card-A-back");
    const cardBBaked = createFakeBakedMaps("card-B-front");

    const loadFaceBakedFn = (
      url: string,
    ): BakedCardMaps | Promise<BakedCardMaps> => {
      if (url === "card-A-front") return cardABaked.baked;
      if (url === "card-A-back") return cardABackBaked.baked;
      if (url === "card-B-front") {
        return new Promise<BakedCardMaps>((resolve) => {
          resolveCardB = resolve;
        });
      }
      return new Promise<BakedCardMaps>((_resolve, reject) => {
        rejectCardC = reject;
      });
    };

    // 1. Mount Card A (DFC, flipped, tilted).
    const handleA = mountPhysicalMenuCardStage(
      host as unknown as HTMLElement,
      {
        url: "card-A-front",
        backUrl: "card-A-back",
        finish: "nonfoil",
        flipped: true,
      },
      { studio, loadFinishFn: () => null, loadFaceBakedFn },
    );
    expect(handleA).not.toBeNull();
    handleA!.setPointer(0.8, -0.6, true);
    handleA!.setFlipPose(Math.PI, 0.15);

    const pooledCanvas = host.children[0]!;
    const pooledScene = renderedFrames[renderedFrames.length - 1]!.scene;
    const tiltGroup = pooledScene.children.find(
      (c): c is THREE.Group => c instanceof THREE.Group,
    )!;
    const flipGroup = tiltGroup.children[0] as THREE.Group;
    const roundRig = flipGroup.children[0] as THREE.Group;
    const frontMat = (roundRig.children[1] as THREE.Mesh)
      .material as THREE.ShaderMaterial;
    const backMat = (roundRig.children[2] as THREE.Mesh)
      .material as THREE.ShaderMaterial;

    expect(frontMat.uniforms.uCardTex.value).toBe(cardABaked.baked.cardTex);
    expect(backMat.uniforms.uCardTex.value).toBe(cardABackBaked.baked.cardTex);

    // 2. Release Card A back to the pool.
    const clearsBeforeDispose = pooledCanvas.ctx2d.clearCalls;
    handleA!.dispose();

    // Verify all textures, uniforms, pose, visibility, and canvas were wiped.
    expect(cardABaked.disposedCount()).toBe(3);
    expect(cardABackBaked.disposedCount()).toBe(3);
    expect(frontMat.uniforms.uCardTex.value).toBeNull();
    expect(frontMat.uniforms.uMaskTex.value).toBeNull();
    expect(frontMat.uniforms.uNormalTex.value).toBeNull();
    expect(backMat.uniforms.uCardTex.value).toBeNull();
    expect(tiltGroup.rotation.x).toBe(0);
    expect(tiltGroup.rotation.y).toBe(0);
    expect(tiltGroup.position.z).toBe(0);
    expect(flipGroup.rotation.y).toBe(0);
    expect(pooledCanvas.ctx2d.clearCalls).toBeGreaterThan(clearsBeforeDispose);

    // 3. Mount Card B while its image is still pending: ZERO frames rendered with Card A.
    const framesBeforeB = renderedFrames.length;
    let cardBReady = false;
    const handleB = mountPhysicalMenuCardStage(
      host as unknown as HTMLElement,
      {
        url: "card-B-front",
        finish: "nonfoil",
        onReady: () => {
          cardBReady = true;
        },
      },
      { studio, loadFinishFn: () => null, loadFaceBakedFn },
    );
    expect(handleB).not.toBeNull();
    expect(cardBReady).toBe(false);
    expect(renderedFrames.length).toBe(framesBeforeB);
    expect(frontMat.uniforms.uCardTex.value).toBeNull();

    // Resolve Card B and confirm it renders cleanly on the same pooled scene/canvas.
    resolveCardB(cardBBaked.baked);
    await Promise.resolve();
    expect(cardBReady).toBe(true);
    expect(renderedFrames.length).toBe(framesBeforeB + 1);
    expect(renderedFrames[renderedFrames.length - 1]!.frontCardTexName).toBe(
      "card:card-B-front",
    );
    expect(renderedFrames[renderedFrames.length - 1]!.flipY).toBe(0);
    handleB!.dispose();

    // 4. Mount Card C whose image fails to load: fires onError, never draws Card B.
    const framesBeforeC = renderedFrames.length;
    let cardCErrors = 0;
    const handleC = mountPhysicalMenuCardStage(
      host as unknown as HTMLElement,
      {
        url: "card-C-broken",
        finish: "nonfoil",
        onError: () => {
          cardCErrors += 1;
        },
      },
      { studio, loadFinishFn: () => null, loadFaceBakedFn },
    );
    rejectCardC(new Error("404"));
    await Promise.resolve();
    await Promise.resolve();
    expect(cardCErrors).toBe(1);
    expect(renderedFrames.length).toBe(framesBeforeC);
    expect(frontMat.uniforms.uCardTex.value).toBeNull();
    handleC!.dispose();
  });

  it("shares immutable card geometries across concurrent mounts and degrades cleanly when WebGL2 is unavailable", () => {
    const { studio, setRendererAvailable } = createFakeStudio();
    const hostA = createMockHost();
    const hostB = createMockHost();
    const loadFaceBakedFn = (url: string) => createFakeBakedMaps(url).baked;

    const a = mountFoilCardStage(
      hostA as unknown as HTMLElement,
      { url: "concurrent-a", finish: "nonfoil" },
      { studio, loadFinishFn: () => null, loadFaceBakedFn },
    );
    const b = mountFoilCardStage(
      hostB as unknown as HTMLElement,
      { url: "concurrent-b", finish: "nonfoil", squareCorners: true },
      { studio, loadFinishFn: () => null, loadFaceBakedFn },
    );

    const statsDuring = getMenuCardStagePoolStats();
    expect(statsDuring.activeSlots).toBe(2);
    expect(statsDuring.slotsCreated).toBe(2);
    // Both concurrent slots share the exact same 4 immutable geometries.
    expect(statsDuring.geometriesCreated).toBe(4);

    a!.dispose();
    b!.dispose();
    expect(getMenuCardStagePoolStats().slotsInPool).toBe(2);

    // When WebGL2 renderer is unavailable, returns null with zero allocations.
    setRendererAvailable(false);
    const beforeUnavailable = getMenuCardStagePoolStats();
    const unavailable = mountPhysicalMenuCardStage(
      hostA as unknown as HTMLElement,
      { url: "no-webgl", finish: "nonfoil" },
      { studio, loadFinishFn: () => null, loadFaceBakedFn },
    );
    expect(unavailable).toBeNull();
    expect(getMenuCardStagePoolStats()).toEqual(beforeUnavailable);
  });

  it("respects reducedMotion by suppressing tilt and clearance lift while snapping flips cleanly", () => {
    const { studio, renderedFrames } = createFakeStudio();
    const host = createMockHost();
    const loadFaceBakedFn = (url: string) => createFakeBakedMaps(url).baked;

    const handle = mountPhysicalMenuCardStage(
      host as unknown as HTMLElement,
      {
        url: "rm-front",
        backUrl: "rm-back",
        finish: "nonfoil",
        reducedMotion: true,
      },
      { studio, loadFinishFn: () => null, loadFaceBakedFn },
    );
    expect(handle).not.toBeNull();

    handle!.setPointer(0.9, -0.8, true);
    handle!.setFlipPose(Math.PI, 0.35);

    const latest = renderedFrames[renderedFrames.length - 1]!;
    expect(latest.tiltX).toBe(0);
    expect(latest.tiltY).toBe(0);
    expect(latest.flipY).toBeCloseTo(Math.PI, 5);
    expect(latest.liftZ).toBe(0);

    handle!.dispose();
  });

  it("skips redundant renders on unchanged setters and fires onError cleanly on failed finish or DFC back-face load", async () => {
    const { studio, renderedFrames } = createFakeStudio();
    const host = createMockHost();

    let rejectBack!: (err: Error) => void;
    const loadFaceBakedFn = (
      url: string,
    ): BakedCardMaps | Promise<BakedCardMaps> => {
      if (url === "dfc-back-fail") {
        return new Promise<BakedCardMaps>((_resolve, reject) => {
          rejectBack = reject;
        });
      }
      return createFakeBakedMaps(url).baked;
    };

    let errorCount = 0;
    const handle = mountPhysicalMenuCardStage(
      host as unknown as HTMLElement,
      {
        url: "dfc-front-ok",
        backUrl: "dfc-back-fail",
        finish: "nonfoil",
        wearTier: "nm",
        wearSeed: 0,
        onError: () => {
          errorCount += 1;
        },
      },
      { studio, loadFinishFn: () => null, loadFaceBakedFn },
    );
    expect(handle).not.toBeNull();
    const framesAfterMount = renderedFrames.length;
    expect(framesAfterMount).toBe(1);

    // Calling setters with unchanged values must be a 0-render no-op.
    handle!.setFinish("nonfoil", {
      neonColor: "pink",
      patternKind: "mana_foil",
    });
    handle!.setWear("nm", 0);
    handle!.setFlipPose(0, 0);
    handle!.setReducedMotion(false);
    expect(renderedFrames.length).toBe(framesAfterMount);

    // Flipping past 90° while back face is still pending must clear displayCanvas
    // immediately so front-face pixels never bleed as a stale back face.
    const canvas = host.children[0]!;
    const clearsBeforeFlip = canvas.ctx2d.clearCalls;
    handle!.setFlipPose(Math.PI, 0);
    expect(canvas.ctx2d.clearCalls).toBeGreaterThan(clearsBeforeFlip);
    expect(renderedFrames.length).toBe(framesAfterMount);

    // When the back face load fails while viewing the back, onError fires cleanly.
    rejectBack(new Error("back 404"));
    await Promise.resolve();
    await Promise.resolve();
    expect(errorCount).toBe(1);
    handle!.dispose();

    // Failed foil finish load also clears canvas and fires onError so CardFace falls back.
    let finishErrorCount = 0;
    const handleFinishFail = mountPhysicalMenuCardStage(
      host as unknown as HTMLElement,
      {
        url: "foil-card-ok",
        finish: "traditional",
        onError: () => {
          finishErrorCount += 1;
        },
      },
      {
        studio,
        loadFinishFn: () => Promise.reject(new Error("foil asset unavailable")),
        loadFaceBakedFn: (url) => createFakeBakedMaps(url).baked,
      },
    );
    expect(handleFinishFail).not.toBeNull();
    await Promise.resolve();
    await Promise.resolve();
    expect(finishErrorCount).toBe(1);
    handleFinishFail!.dispose();
  });
});
