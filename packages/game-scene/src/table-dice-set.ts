import * as THREE from "three";
import { buildDice3DAssembly, type CosmeticDice3DSpec } from "./cosmetic-dice-3d";
import { d6HalfSize, d20Radius, dieRadii, tablePieces } from "./table-dice-layout";

/** The exact same meshes travel from the opening roll into the seat's set. */
export function buildTableDice(spec: CosmeticDice3DSpec) {
  const set = buildDice3DAssembly(spec, {
    d20Radius,
    d6HalfSize,
    coinRadius: 0.39,
    polyhedralScale: 0.77 / 0.86,
    includePolyhedralSet: true,
    includeLights: false,
    fastTabletop: true,
  });
  // Metal corner bosses can extend past the underlying polyhedron. Fit
  // those ornaments inside the same swept radius as the solid versions.
  if (spec.cage) {
    const point = new THREE.Vector3();
    for (const key of tablePieces) {
      const group = set[key]!;
      group.updateMatrixWorld(true);
      let max = 0;
      group.traverse(node => {
        if (!(node instanceof THREE.Mesh)) return;
        const positions = node.geometry.getAttribute("position");
        for (let i = 0; i < positions.count; i++) {
          point.fromBufferAttribute(positions, i).applyMatrix4(node.matrixWorld);
          max = Math.max(max, point.lengthSq());
        }
      });
      if (max > dieRadii[key] ** 2) group.scale.setScalar(dieRadii[key] / Math.sqrt(max));
    }
  }
  return set;
}
