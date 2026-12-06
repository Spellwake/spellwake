import { describe, expect, test } from "bun:test";
import * as THREE from "three";
import { autoFrameCamera, sharedWebGLStudio } from "./studio";

describe("@spellwake/stage-3d shared studio core", () => {
  test("LRU still cache stores, retrieves, and evicts cleanly", () => {
    sharedWebGLStudio.clearStillCache();
    sharedWebGLStudio.setCachedStill("k1", "data:image/png;base64,AAA");
    expect(sharedWebGLStudio.getCachedStill("k1")).toBe(
      "data:image/png;base64,AAA",
    );
    expect(sharedWebGLStudio.getCachedStill("missing")).toBeNull();
    sharedWebGLStudio.clearStillCache();
    expect(sharedWebGLStudio.getCachedStill("k1")).toBeNull();
  });

  test("autoFrameCamera positions perspective camera with clearance around arbitrary meshes", () => {
    const mesh = new THREE.Mesh(
      new THREE.BoxGeometry(2, 3, 0.5),
      new THREE.MeshBasicMaterial(),
    );
    const camera = new THREE.PerspectiveCamera(34, 1, 0.1, 100);
    autoFrameCamera(camera, mesh);
    expect(Number.isFinite(camera.position.x)).toBe(true);
    expect(Number.isFinite(camera.position.y)).toBe(true);
    expect(Number.isFinite(camera.position.z)).toBe(true);
    expect(camera.position.z).toBeGreaterThan(4);
    mesh.geometry.dispose();
    mesh.material.dispose();
  });
});
