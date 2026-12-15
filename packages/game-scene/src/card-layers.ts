import * as THREE from "three";

interface LayerBatch {
  mesh: THREE.InstancedMesh;
  parent: THREE.Object3D;
  cards: THREE.Group[];
  uncullable: boolean;
}

/**
 * Shared card, sleeve, printed-back and front-film layers share the actor's
 * exact local transform and batch into per-deck InstancedMeshes. Face artwork
 * and active highlights stay per-card. Separate parent groups preserve
 * camera-space hand coordinates.
 */
export class CardLayers {
  private readonly batches = new Map<string, LayerBatch>();
  private readonly uncullableParents: ReadonlySet<THREE.Object3D>;

  constructor(uncullableParents?: ReadonlySet<THREE.Object3D>) {
    this.uncullableParents = uncullableParents ?? new Set();
  }

  rebuild(actors: Iterable<{ group: THREE.Group; layers: THREE.Mesh[] }>) {
    for (const batch of this.batches.values()) batch.cards.length = 0;
    for (const { group, layers } of actors) {
      const parent = group.parent;
      if (!group.visible || !parent) continue;
      for (const layer of layers) {
        if (!layer.visible) continue;
        if (Array.isArray(layer.material)) throw new Error("Card layers require one material");
        const key = [
          parent.id,
          layer.geometry.id,
          layer.material.id,
          Number(layer.castShadow),
          Number(layer.receiveShadow),
          layer.renderOrder,
        ].join("/");
        let batch = this.batches.get(key);
        if (!batch) {
          const uncullable = this.uncullableParents.has(parent);
          const mesh = this.create(layer, 8, uncullable);
          parent.add(mesh);
          batch = { mesh, parent, cards: [], uncullable };
          this.batches.set(key, batch);
        }
        batch.cards.push(group);
      }
    }
    for (const [key, batch] of this.batches) {
      const { cards, mesh, uncullable } = batch;
      if (cards.length === 0) {
        this.batches.delete(key);
        mesh.removeFromParent();
        mesh.dispose();
      } else if (cards.length > mesh.instanceMatrix.count) {
        batch.mesh = this.create(
          mesh,
          THREE.MathUtils.ceilPowerOfTwo(cards.length),
          uncullable,
        );
        mesh.parent!.add(batch.mesh);
        mesh.removeFromParent();
        mesh.dispose();
      }
    }
  }

  private create(layer: THREE.Mesh, capacity: number, uncullable: boolean) {
    const mesh = new THREE.InstancedMesh(layer.geometry, layer.material, capacity);
    mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    mesh.count = 0;
    mesh.castShadow = layer.castShadow;
    mesh.receiveShadow = layer.receiveShadow;
    mesh.renderOrder = layer.renderOrder;
    if (uncullable) mesh.frustumCulled = false;
    return mesh;
  }

  /**
   * Called after scene matrix updates, before visibility and shadow tests.
   * When `onlyParent` is supplied, skips batches under other parents.
   */
  sync(onlyParent?: THREE.Object3D) {
    for (const { mesh, parent, cards, uncullable } of this.batches.values()) {
      if (onlyParent && parent !== onlyParent) continue;
      const data = mesh.instanceMatrix.array;
      let dirty = mesh.count !== cards.length;
      for (let i = 0; i < cards.length; i++) {
        const matrix = cards[i]!.matrix;
        const elements = matrix.elements;
        const base = 16 * i;
        for (let j = 0; j < 16; j++) {
          if (data[base + j] !== Math.fround(elements[j]!)) {
            mesh.setMatrixAt(i, matrix);
            dirty = true;
            break;
          }
        }
      }
      if (dirty) {
        mesh.count = cards.length;
        mesh.instanceMatrix.needsUpdate = true;
        if (!uncullable) mesh.computeBoundingSphere();
      }
    }
  }

  dispose() {
    for (const { mesh } of this.batches.values()) {
      mesh.removeFromParent();
      mesh.dispose();
    }
    this.batches.clear();
  }
}
