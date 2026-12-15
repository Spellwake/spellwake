import * as THREE from "three";
import {
  buildDice3DAssembly,
  resolveDice3DSpec,
  type BuiltDice3DAssembly,
} from "@spellwake/game-scene/dice";

export interface AttachedCosmeticD20 {
  /** Pivot group mounted in the placeholder's parent at its exact center. */
  readonly node: THREE.Group;
  readonly ready: Promise<void>;
  /** Local base position of the pivot inside its parent (for opening lift/spin). */
  readonly basePos: THREE.Vector3;
  /** Dispose all GPU resources owned by the cosmetic D20 assembly. */
  dispose(): void;
}

/**
 * Replace a baked placeholder D20 mesh/group inside a sealed product GLB with
 * the player's actual equipped/default Spellwake 3D cosmetic D20 (beveled faces,
 * engraved numerals, Spellwake face-20 emblem, and active dice material).
 */
export function replaceWithCosmeticD20(
  placeholderNode: THREE.Object3D,
  diceId?: string | null,
  fallbackRadius = 0.013,
): AttachedCosmeticD20 | null {
  const spec = resolveDice3DSpec(diceId) ?? resolveDice3DSpec("default-dice-classic-cream");
  if (!spec) return null;

  const parent = placeholderNode.parent;
  placeholderNode.updateMatrixWorld(true);

  // Measure the placeholder's bounding box in its parent's local coordinate space
  // so this works whether the Blender mesh origin is at its center or at (0,0,0).
  const box = new THREE.Box3();
  const invParentMatrix = new THREE.Matrix4();
  if (parent) {
    parent.updateMatrixWorld(true);
    invParentMatrix.copy(parent.matrixWorld).invert();
  }

  let hasGeometry = false;
  placeholderNode.traverse((child) => {
    if (child instanceof THREE.Mesh && child.geometry) {
      child.geometry.computeBoundingBox();
      const geomBox = child.geometry.boundingBox;
      if (geomBox) {
        const localBox = geomBox.clone();
        const toParent = new THREE.Matrix4().multiplyMatrices(
          invParentMatrix,
          child.matrixWorld,
        );
        localBox.applyMatrix4(toParent);
        box.union(localBox);
        hasGeometry = true;
      }
    }
  });

  const center = new THREE.Vector3();
  let radius = fallbackRadius;
  if (hasGeometry && !box.isEmpty()) {
    box.getCenter(center);
    const size = new THREE.Vector3();
    box.getSize(size);
    const maxDim = Math.max(size.x, size.y, size.z);
    if (Number.isFinite(maxDim) && maxDim > 1e-5) {
      radius = maxDim * 0.5;
    }
  } else {
    center.copy(placeholderNode.position);
  }

  // Hide the baked placeholder geometry completely so it never pokes through.
  placeholderNode.visible = false;
  placeholderNode.traverse((child) => {
    if (child instanceof THREE.Mesh) {
      child.visible = false;
    }
  });

  const assembly: BuiltDice3DAssembly = buildDice3DAssembly(spec, {
    includeD6: false,
    includeCoin: false,
    includePolyhedralSet: false,
    d20Radius: radius,
    includeLights: false,
  });

  // Orient the D20 so the iconic face-20 emblem faces the viewer gracefully.
  assembly.d20.quaternion.copy(assembly.heroD20Quat);

  const pivot = new THREE.Group();
  pivot.name = `${placeholderNode.name || "SpindownD20"}_CosmeticD20`;
  pivot.position.copy(center);
  pivot.add(assembly.d20);

  if (parent) {
    parent.add(pivot);
  }

  return {
    node: pivot,
    ready: assembly.ready,
    basePos: center.clone(),
    dispose() {
      assembly.dispose();
    },
  };
}
