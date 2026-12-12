import * as THREE from "three";

type Caster = {
  id: number;
  world: THREE.Matrix4;
  geometry: number;
  version: number;
  count: number;
  instances: number;
  material: number;
  materialVersion: number;
};

/**
 * The table has one fixed directional shadow camera. Hand animation, highlights
 * and glints don't change its depth map. Compare only the visible shadow
 * casters after Three updates world matrices and before its shadow pass.
 */
export function tableShadowUpdates(
  scene: THREE.Scene,
  skipRoots?: ReadonlySet<THREE.Object3D>,
) {
  const casters: Caster[] = [];
  let changed = true;
  let index = 0;
  function walk(node: THREE.Object3D) {
    if (!node.visible || skipRoots?.has(node)) return;
    if (node.castShadow && node instanceof THREE.Mesh) {
      const material = node.material;
      // Animated skins and custom depth shaders require fresh depth every frame.
      if (
        node instanceof THREE.SkinnedMesh ||
        node.morphTargetInfluences ||
        node.customDepthMaterial ||
        Array.isArray(material)
      ) {
        changed = true;
      } else if (material.visible) {
        const count = node instanceof THREE.InstancedMesh ? node.count : 1;
        const instances =
          node instanceof THREE.InstancedMesh ? node.instanceMatrix.version : 0;
        const version = node.geometry.attributes.position?.version ?? 0;
        const old = casters[index++];
        if (
          !old ||
          old.id !== node.id ||
          !old.world.equals(node.matrixWorld) ||
          old.geometry !== node.geometry.id ||
          old.version !== version ||
          old.count !== count ||
          old.instances !== instances ||
          old.material !== material.id ||
          old.materialVersion !== material.version
        ) {
          changed = true;
          casters[index - 1] = {
            id: node.id,
            world: (old?.world ?? new THREE.Matrix4()).copy(node.matrixWorld),
            geometry: node.geometry.id,
            version,
            count,
            instances,
            material: material.id,
            materialVersion: material.version,
          };
        }
      }
    }
    const children = node.children;
    for (let i = 0; i < children.length; i++) {
      walk(children[i]!);
    }
  }
  return () => {
    index = 0;
    walk(scene);
    const refresh = changed || index !== casters.length;
    casters.length = index;
    changed = false;
    return refresh;
  };
}
