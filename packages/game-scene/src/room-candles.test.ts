import { expect, test } from "bun:test";
import { BufferGeometry, Group, Mesh, ShaderMaterial, Vector3 } from "three";
import { mountRoomCandles } from "./room-candles";

test("rooms without sockets never request the flame volume", async () => {
  const room = new Group();
  room.add(new Group());
  expect(await mountRoomCandles(room, async () => {
    throw new Error("Unexpected volume request");
  })).toBeUndefined();
});

test("flames follow their setting and share one flow texture", async () => {
  const room = new Group();
  const setting = new Group();
  setting.userData.spellwakeCandles = [[0, 0.1, 0, 0.04], [0.1, 0.2, 0, 0.03]];
  room.add(setting);
  let requests = 0;
  const candles = await mountRoomCandles(room, async () => {
    requests++;
    return new Uint8Array(96 ** 3 * 4);
  });
  expect(requests).toBe(1);
  const [first, second] = setting.children as Mesh<BufferGeometry, ShaderMaterial>[];
  expect(first!.material).toBe(second!.material);
  setting.position.z = 0.6;
  const position = first!.getWorldPosition(new Vector3());
  expect(position.z).toBeCloseTo(0.6);
  expect(position.y).toBeCloseTo(0.12);
  candles!.beginFrame(7);
  expect(first!.material.uniforms.clock!.value).toBe(7);
  candles!.beginFrame(0);
  expect(first!.material.uniforms.clock!.value).toBe(0);
  expect(candles!.drawn).toBeFalse();
  let released = false;
  first!.material.uniforms.gas!.value.addEventListener("dispose", () => { released = true; });
  candles!.dispose();
  first!.geometry.dispose();
  first!.material.dispose();
  expect(released).toBeTrue();
});

test("reject invalid candle dimensions before allocating anything", async () => {
  const room = new Group();
  const setting = new Group();
  room.add(setting);
  for (const point of [[1, 2, 3], [0, 0, 0, -1], [NaN, 0, 0, 0.03]]) {
    setting.userData.spellwakeCandles = [point];
    await expect(mountRoomCandles(room)).rejects.toThrow("Invalid candle socket");
  }
});
