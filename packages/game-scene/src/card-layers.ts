import * as THREE from "three";

interface LayerBatch {
  mesh: THREE.InstancedMesh;
  cards: THREE.Group[];
}

/**
 * Opaque cardstock and pressed sleeve edges share the actor's exact local
 * transform. Keep face artwork, transparent film and highlights individually
 * sorted. Separate parent groups preserve camera-space hand coordinates.
 */
export class CardLayers {
  private readonly batches = new Map<string, LayerBatch>();

  rebuild(actors: Iterable<{ group: THREE.Group; layers: THREE.Mesh[] }>) {
    for (const batch of this.batches.values()) batch.cards.length = 0;
    for (const { group, layers } of actors) {
      const parent = group.parent;
      if (!group.visible || !parent) continue;
      for (const layer of layers) {
        if (Array.isArray(layer.material)) throw new Error("Card layers require one material");
        const key = [parent.id, layer.geometry.id, layer.material.id,
          Number(layer.castShadow), Number(layer.receiveShadow)].join("/");
        let batch = this.batches.get(key);
        if (!batch) {
          const mesh = this.create(layer, 8);
          parent.add(mesh);
          batch = { mesh, cards: [] };
          this.batches.set(key, batch);
        }
        batch.cards.push(group);
      }
    }
    for (const [key, batch] of this.batches) {
      const { cards, mesh } = batch;
      if (cards.length === 0) {
        this.batches.delete(key);
        mesh.removeFromParent();
        mesh.dispose();
      } else if (cards.length > mesh.instanceMatrix.count) {
        batch.mesh = this.create(mesh, THREE.MathUtils.ceilPowerOfTwo(cards.length));
        mesh.parent!.add(batch.mesh);
        mesh.removeFromParent();
        mesh.dispose();
      }
    }
  }

  private create(layer: THREE.Mesh, capacity: number) {
    const mesh = new THREE.InstancedMesh(layer.geometry, layer.material, capacity);
    mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    mesh.count = 0;
    mesh.castShadow = layer.castShadow;
    mesh.receiveShadow = layer.receiveShadow;
    return mesh;
  }

  /** Called after scene matrix updates, before visibility and shadow tests. */
  sync() {
    for (const { mesh, cards } of this.batches.values()) {
      const data = mesh.instanceMatrix.array;
      let dirty = mesh.count !== cards.length;
      for (let i = 0; i < cards.length; i++) {
        const matrix = cards[i]!.matrix;
        for (let j = 0; j < 16; j++) {
          if (data[16 * i + j] !== Math.fround(matrix.elements[j]!)) {
            mesh.setMatrixAt(i, matrix);
            dirty = true;
            break;
          }
        }
      }
      if (dirty) {
        mesh.count = cards.length;
        mesh.instanceMatrix.needsUpdate = true;
        mesh.computeBoundingSphere();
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
