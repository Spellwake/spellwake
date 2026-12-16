import { expect, test } from "bun:test";
import { BatchedMesh, Box3, BoxGeometry, Group, Mesh, MeshBasicMaterial, Vector3 } from "three";
import { RoomManifestSchema } from "./room-manifest";
import { batchTableProps, fitRoomTable } from "./room-table";
import { MAT_CENTER, MAT_DEPTH, ROOM_SCALE, TABLE_DEPTH, TABLE_LENGTH, THREE_SEAT_GAP } from "./table-dimensions";

test.each([2.816, 3])("fit both axes of a %dm table and preserve chair setback and prop scale", (length) => {
  const room = new Group();
  const table = new Mesh(new BoxGeometry(length, 0.06, 1.214));
  table.name = "Long_table";
  table.rotation.y = -Math.PI / 2;
  const chair = new Group();
  chair.name = "DinnerChair1";
  chair.position.set(-0.8, 0, 0.637);
  const cup = new Mesh(new BoxGeometry(0.1, 0.1, 0.1));
  cup.position.set(0.51, 0.05, 0.4);
  cup.userData.spellwakeTableEdge = 0.63;
  room.add(table, chair, cup);
  const manifest = RoomManifestSchema.parse({
    glbFile: "table.glb", probeFile: "room.hdr", tableObject: "Long table",
    tableDimensionsMeters: [1.214, 0.735, length], tableCenterThree: [0, 0.735, 0],
    atlases: {}, meshToAtlas: {}, specularLights: [],
  });
  fitRoomTable(room, manifest);
  const size = new Box3().setFromObject(table).getSize(new Vector3());
  expect(size.x * manifest.worldScale * ROOM_SCALE).toBeCloseTo(TABLE_DEPTH);
  expect(size.z * manifest.worldScale * ROOM_SCALE).toBeCloseTo(TABLE_LENGTH);
  expect(-chair.position.x - size.x / 2).toBeCloseTo(0.8 - 0.607);
  expect(chair.position.z).toBe(0.637);
  expect(cup.position.x + 0.05).toBeLessThan(size.x / 2);
  expect(cup.scale.toArray()).toEqual([1, 1, 1]);
  expect(cup.userData.spellwakeTableEdge * manifest.worldScale * ROOM_SCALE)
    .toBeCloseTo(MAT_DEPTH * 24 / 14 + THREE_SEAT_GAP);
});

test.each([-1, 1])("guest cups sit on the lip on chair side %i", (side) => {
  const room = new Group();
  const table = new Mesh(new BoxGeometry(2.816, 0.06, 1.214));
  table.name = "Framed elm";
  table.rotation.y = -Math.PI / 2;
  const chair = new Group();
  chair.name = "DinnerChair1";
  chair.position.x = side * 0.873;
  chair.rotation.y = side * Math.PI / 2;
  const cup = new Mesh(new BoxGeometry(0.12, 0.05, 0.12).translate(0, 0, 0.01));
  cup.name = "Guest_1";
  cup.position.set(0.326, 0.37, -0.432);
  chair.add(cup);
  room.add(table, chair);
  const manifest = RoomManifestSchema.parse({
    glbFile: "table.glb", probeFile: "room.hdr", tableObject: table.name,
    tableDimensionsMeters: [1.214, 0.37, 2.816], tableCenterThree: [0, 0.37, 0],
    atlases: {}, meshToAtlas: {}, specularLights: [],
  });
  fitRoomTable(room, manifest);
  const bounds = new Box3().setFromObject(cup);
  for (const x of [bounds.min.x, bounds.max.x]) {
    const depth = side * x * manifest.worldScale * ROOM_SCALE;
    expect(depth).toBeGreaterThan(MAT_CENTER + MAT_DEPTH / 2);
    expect(depth).toBeLessThan(TABLE_DEPTH / 2);
  }
  expect(cup.position.y).toBe(0.37);
});

test("each static object keeps its own culling bounds inside a shared material batch", () => {
  const room = new Group();
  const setting = new Group();
  setting.userData.spellwakeBatchProps = true;
  room.add(setting);
  const mat = new MeshBasicMaterial();
  for (const x of [-10, 10]) {
    const item = new Mesh(new BoxGeometry(), mat);
    item.position.x = x;
    setting.add(item);
  }
  batchTableProps(room);
  expect(setting.children).toHaveLength(1);
  const batch = setting.children[0] as BatchedMesh;
  expect(batch).toBeInstanceOf(BatchedMesh);
  expect(batch.perObjectFrustumCulled).toBeTrue();
  expect(batch.instanceCount).toBe(2);
  batch.computeBoundingBox();
  expect(batch.boundingBox!.min.x).toBeCloseTo(-10.5);
  expect(batch.boundingBox!.max.x).toBeCloseTo(10.5);
  batch.dispose();
  mat.dispose();
});
