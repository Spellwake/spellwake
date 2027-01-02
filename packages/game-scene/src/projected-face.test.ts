import { expect, test } from "bun:test";
import * as THREE from "three";
import { projectedFacePoint, type ProjectedCorners } from "./projected-face";

test("a printed mark stays locked to the card through hover, tap and tilt", () => {
  const camera = new THREE.PerspectiveCamera(24, 16 / 9, 1, 500);
  camera.position.set(0, 40, 30);
  camera.lookAt(0, 0, 0);
  camera.updateMatrixWorld(true);
  const stage = (p: THREE.Vector3) => {
    p.project(camera);
    return [(p.x * 0.5 + 0.5) * 1600, (0.5 - p.y * 0.5) * 900] as const;
  };
  for (const [tap, tilt, scale, x] of [
    [0, 0, 1, -9], [0, 0.09, 1.07, 9], [-Math.PI / 2, 0.09, 1.07, -9], [-Math.PI / 2, 0.6, 1.4, 12],
  ] as const) {
    const card = new THREE.Group();
    card.position.set(x, 0.4, 5);
    card.rotation.set(-Math.PI / 2 + tilt, 0, tap);
    card.scale.setScalar(scale);
    card.updateMatrixWorld(true);
    const at = (u: number, v: number) =>
      stage(new THREE.Vector3((u - 0.5) * 2.62, (v - 0.5) * 3.65, 0.01).applyMatrix4(card.matrixWorld));
    const corners = [at(0, 0), at(1, 0), at(1, 1), at(0, 1)].flat() as unknown as ProjectedCorners;
    for (const [u, v] of [[0, 0], [1, 1], [0.9, 0.06], [0.93, 0.92]] as const) {
      const pinned = projectedFacePoint(corners, u, v);
      const [px, py] = at(u, v);
      expect(pinned.x).toBeCloseTo(px, 6);
      expect(pinned.y).toBeCloseTo(py, 6);
    }
  }
});
