import { BatchedMesh, Box3, Mesh, type Material, type Object3D } from "three";
import type { RoomManifest } from "./room-manifest";
import { MAT_CENTER, MAT_DEPTH, ROOM_SCALE, TABLE_DEPTH, TABLE_LENGTH, THREE_SEAT_GAP } from "./table-dimensions";

export { ROOM_SCALE, TABLE_DEPTH } from "./table-dimensions";

/** Native rooms have their chairs along local X and their table mesh turned
 * a quarter turn. Fit before parenting the model to the rotated world root. */
export function fitRoomTable(model: Object3D, manifest: RoomManifest) {
  const { tableObject, tableDimensionsMeters, tableCenterThree, worldScale } = manifest;
  if (!tableObject || !tableDimensionsMeters || manifest.tableMode !== "native") return;
  const key = (name: string) => name.toLowerCase().replace(/[^a-z0-9]/g, "");
  const table = model.children.find(node => key(node.name) === key(tableObject));
  const [depth, , length] = tableDimensionsMeters;
  if (!table || depth <= 0 || length <= 0 || worldScale <= 0) return;
  const half = TABLE_DEPTH / (2 * ROOM_SCALE * worldScale);
  const center = tableCenterThree[0];
  const lip = half - (MAT_CENTER + MAT_DEPTH / 2) / (ROOM_SCALE * worldScale);
  const chair = key(manifest.hero?.chairNodePattern ?? "dinnerchair");
  table.scale.x *= TABLE_LENGTH / (length * ROOM_SCALE * worldScale);
  table.scale.z *= (2 * half) / depth;
  const bounds = new Box3();
  for (const node of model.children) {
    if (chair && key(node.name).includes(chair)) {
      node.position.x += Math.sign(node.position.x - center) * (half - depth / 2);
      // Jade Tea House attaches a cup and its contact shadow to each seat.
      // Local -Z points toward the table, even after swapping chair rows.
      for (const setting of node.children) {
        if (!/^guest[0-9]+$/.test(key(setting.name))) continue;
        node.updateWorldMatrix(true, false);
        bounds.setFromObject(setting, true);
        const span = bounds.max.x - bounds.min.x;
        if (span <= 0) continue;
        const fit = Math.min(1, (lip * 0.9) / span);
        const side = Math.sign(node.position.x - center);
        const inset = side * ((bounds.min.x + bounds.max.x) / 2 - node.position.x);
        const offset = inset - setting.position.z;
        setting.scale.multiplyScalar(fit);
        setting.position.z = half - lip / 2 - Math.abs(node.position.x - center) - offset * fit;
      }
    } else if (typeof node.userData.spellwakeTableEdge === "number") {
      bounds.setFromObject(node, true);
      // The three-seat row needs a little more travel than older rooms
      // allowed. Only extend the inner setting when it fits inside the rail.
      if (node.userData.spellwakeEdgeLimit === undefined) {
        const direction = Math.sign(node.userData.spellwakeTableEdge);
        const pitch = (MAT_DEPTH * 24 / 14 + THREE_SEAT_GAP) / (ROOM_SCALE * worldScale);
        const outer = direction < 0 ? tableCenterThree[2] - bounds.min.z : bounds.max.z - tableCenterThree[2];
        const available = TABLE_LENGTH / (2 * ROOM_SCALE * worldScale) - outer - 0.012;
        if (available >= pitch && Math.abs(node.userData.spellwakeTableEdge) < pitch) {
          node.userData.spellwakeTableEdge = direction * pitch;
        }
      }
      const edge = half - 0.012;
      node.position.x += Math.max(0, center - edge - bounds.min.x)
        - Math.max(0, bounds.max.x - center - edge);
    }
  }
}

/** Each opaque prop keeps a bounding sphere inside its material batch. Three
 * tests those spheres against the current camera on every draw, including
 * orbit, zoom and reverse views. Only authored static props opt in. */
export function batchTableProps(model: Object3D) {
  for (const setting of model.children) {
    if (setting.userData.spellwakeBatchProps !== true) continue;
    const groups = new Map<Material, Mesh[]>();
    for (const part of setting.children) {
      if (!(part instanceof Mesh) || !part.geometry.index ||
          Array.isArray(part.material) || part.material.transparent) continue;
      const group = groups.get(part.material) ?? [];
      group.push(part);
      groups.set(part.material, group);
    }
    for (const [material, meshes] of groups) {
      if (meshes.length < 2) continue;
      const vertices = meshes.reduce((n, m) => n + m.geometry.getAttribute("position").count, 0);
      const indices = meshes.reduce((n, m) => n + m.geometry.index!.count, 0);
      const batch = new BatchedMesh(meshes.length, vertices, indices, material);
      batch.name = setting.name + "-" + material.name;
      batch.sortObjects = false;
      batch.perObjectFrustumCulled = true;
      for (const mesh of meshes) {
        mesh.updateMatrix();
        const id = batch.addInstance(batch.addGeometry(mesh.geometry));
        batch.setMatrixAt(id, mesh.matrix);
        mesh.removeFromParent();
        mesh.geometry.dispose();
      }
      setting.add(batch);
    }
  }
}
