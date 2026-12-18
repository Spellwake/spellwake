import { expect, test } from "bun:test";
import { BufferGeometry, DataTexture, Float32BufferAttribute, Group, Mesh, MeshBasicMaterial, Texture } from "three";
import { lightRoomPerimeter } from "./room-perimeter";

function mesh(name: string, material: string) {
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new Float32BufferAttribute([.14, .003, .91, .14, .73, .41], 3));
  geometry.setAttribute("normal", new Float32BufferAttribute([0, 1, 0, 0, 1, 0], 3));
  geometry.setAttribute("color", new Float32BufferAttribute([.6, .4, .3, .5, .6, .4, .3, .5], 4));
  const part = new Mesh(geometry, new MeshBasicMaterial({ name: material, vertexColors: true }));
  part.name = name;
  return part;
}

test("the floor bake is scoped to the room and leaves the albedo and table alone", () => {
  const floor = mesh("Library", "Moonlit ash");
  const table = mesh("Long_table", "Archive walnut");
  const room = new Group().add(table, new Group().add(floor));
  const albedo = floor.material.map = new Texture();
  lightRoomPerimeter(room, "arcane-sanctum");
  expect(floor.material.lightMap).toBeNull();
  lightRoomPerimeter(room, "alchemist-workshop");
  const map = floor.material.lightMap;
  if (!(map instanceof DataTexture)) throw new Error("Missing floor bake");
  expect(map.image.width).toBe(256);
  expect(map.flipY).toBe(false);
  const pixels = map.image.data;
  if (!(pixels instanceof Uint8Array)) throw new Error("Expected byte lighting data");
  expect(pixels.some((value, i) => i % 4 === 0 && value > 64)).toBe(true);
  expect(floor.material.map).toBe(albedo);
  expect(table.material.lightMap).toBeNull();
  lightRoomPerimeter(room, "alchemist-workshop");
  expect(floor.material.lightMap).toBe(map);
  map.dispose();
});

test("six chairs sharing a mesh receive one bake, with their alpha unchanged", () => {
  const one = mesh("DinnerChair1", "Honey cane");
  const six = mesh("DinnerChair1", "Honey cane");
  const room = new Group().add(six);
  for (let i = 2; i <= 6; i++) {
    const copy = six.clone();
    copy.name = "DinnerChair" + i;
    room.add(copy);
  }
  lightRoomPerimeter(new Group().add(one), "the-glasshouse");
  lightRoomPerimeter(room, "the-glasshouse");
  const colors = six.geometry.getAttribute("color");
  expect(colors.array).toEqual(one.geometry.getAttribute("color").array);
  expect(colors.getW(1)).toBe(.5);
  expect(colors.getX(0)).toBeLessThan(colors.getX(1));
});

test("only static edge props receive the metal highlight", () => {
  const bronze = mesh("Clock", "Chased bronze");
  const animated = mesh("Escapement", "Chased bronze");
  const setting = new Group().add(bronze);
  setting.userData.spellwakeBatchProps = true;
  const original = animated.geometry.getAttribute("color").getX(1);
  lightRoomPerimeter(new Group().add(setting, animated), "clockmakers-loft");
  expect(bronze.geometry.getAttribute("color").getX(1)).not.toBe(original);
  expect(animated.geometry.getAttribute("color").getX(1)).toBe(original);
});

test("cooling Deepforge's banks preserves the inlay and does not light the Hollow floor", () => {
  const lava = mesh("Molten_rock", "Magma");
  const floor = mesh("Clearing", "Underfoot");
  const color = lava.geometry.getAttribute("color");
  const initial = color.getX(1);
  lightRoomPerimeter(new Group().add(lava, floor), "deepforge");
  expect(color.getX(0)).toBeLessThan(initial);
  expect(color.getX(1)).toBe(initial);
  expect(floor.material.lightMap).toBeNull();
});
