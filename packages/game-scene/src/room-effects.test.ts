import { expect, test } from "bun:test";
import { Group, Mesh, MeshBasicMaterial, ShaderMaterial } from "three";
import { mountRoomEffects } from "./room-effects";

function prop(kind: string) {
  const pivot = new Group();
  pivot.userData.spellwakeMotion = kind;
  pivot.add(new Mesh());
  return pivot;
}

test("the star and planets turn around a fixed pivot and return to their rest pose", async () => {
  const star = prop("star");
  const carriage = prop("orrery");
  const model = new Group().add(new Group().add(star, carriage));
  const effects = (await mountRoomEffects(model))!;
  effects.beginFrame(0);
  const material = (star.children[0] as Mesh).material as MeshBasicMaterial;
  const initial = material.color.clone();
  effects.beginFrame(18);
  expect(carriage.rotation.y).toBeCloseTo(-Math.PI / 2);
  expect(star.rotation.y).toBeGreaterThan(0);
  expect(material.color.equals(initial)).toBeFalse();
  effects.beginFrame(0);
  expect(material.color.equals(initial)).toBeTrue();
  expect(star.rotation.y).toBeCloseTo(0);
  expect(carriage.rotation.y).toBeCloseTo(0);
});

test("the droplet detaches, accelerates into the receiver, and leaves a fading wave", async () => {
  const drop = prop("drop");
  const model = new Group().add(new Group().add(drop));
  const effects = (await mountRoomEffects(model))!;
  const bead = drop.children[0]!;
  const surface = drop.getObjectByName("Receiver") as Mesh;
  const impact = (surface.material as ShaderMaterial).uniforms.impact!;
  effects.beginFrame(.85);
  const start = bead.position.y;
  effects.beginFrame(.93);
  const mid = bead.position.y;
  effects.beginFrame(1);
  expect(mid).toBeLessThan(start);
  expect(mid - bead.position.y).toBeGreaterThan(start - mid);
  expect(bead.visible).toBeTrue();
  expect(impact.value).toBe(1);
  effects.beginFrame(1.04);
  expect(bead.visible).toBeFalse();
  expect(impact.value).toBeLessThan(.1);
  effects.beginFrame(1.55);
  expect(impact.value).toBe(1);
  effects.beginFrame(2.78);
  expect(bead.visible).toBeTrue();
});

test("rooms without animation stay idle and malformed fixtures fail before loading gas", async () => {
  const room = new Group().add(new Group());
  expect(await mountRoomEffects(room)).toBeUndefined();
  room.children[0]!.add(prop("unknown"));
  await expect(mountRoomEffects(room)).rejects.toThrow("Unknown room motion");
});

test("warm and cool lights share one flow volume and release it with the room", async () => {
  const setting = new Group();
  setting.userData.spellwakeSpiritLamps = [[.55, .05, .1, .043]];
  setting.userData.spellwakeCandles = [[-.55, .05, .1, .034]];
  let loads = 0;
  const effects = (await mountRoomEffects(new Group().add(setting), async () => {
    loads++;
    return new Uint8Array(96 ** 3 * 4);
  }))!;
  expect(loads).toBe(1);
  const candle = setting.getObjectByName("Candle flame") as Mesh;
  const lamp = setting.getObjectByName("Spirit flame") as Mesh;
  const cold = lamp.material as ShaderMaterial;
  const warm = candle.material as ShaderMaterial;
  expect(cold.defines.SPIRIT).toBe(1);
  expect(warm.defines.SPIRIT).toBeUndefined();
  expect(cold.uniforms.gas!.value).toBe(warm.uniforms.gas!.value);
  effects.beginFrame(5);
  expect(cold.uniforms.clock!.value).toBe(5);
  let releases = 0;
  warm.uniforms.gas!.value.addEventListener("dispose", () => releases++);
  effects.dispose();
  expect(releases).toBe(1);
});

test("cabin fittings move around fixed anchors and the sand reverses", async () => {
  const compass = prop("compass");
  const lamp = prop("lantern");
  const top = prop("upper");
  const base = prop("lower");
  const grains = prop("sand");
  const glass = prop("glass");
  const setting = new Group().add(compass, lamp, top, base, grains, glass);
  const model = new Group().add(setting);
  const effects = (await mountRoomEffects(model))!;
  const center = lamp.position.clone();
  const material = (glass.children[0] as Mesh).material as ShaderMaterial;
  expect(material.transparent).toBeTrue();
  expect(material.depthWrite).toBeFalse();
  effects.beginFrame(0);
  const angle = compass.rotation.y;
  const upper = top.scale.y;
  const lower = base.scale.y;
  effects.beginFrame(9);
  expect(top.scale.y).toBeLessThan(upper);
  expect(base.scale.y).toBeGreaterThan(lower);
  expect(lamp.rotation.z).not.toBeCloseTo(0);
  expect(compass.rotation.y).not.toBeCloseTo(angle);
  expect(lamp.position.equals(center)).toBeTrue();
  expect(setting.rotation.y).toBe(0);
  effects.beginFrame((Math.PI / 2 + .55) / .085);
  expect(grains.scale.x).toBeCloseTo(0);
  effects.beginFrame(2 * Math.PI / .085);
  expect(top.scale.y).toBeCloseTo(upper);
  expect(base.scale.y).toBeCloseTo(lower);
  effects.beginFrame(0);
  expect(compass.rotation.y).toBeCloseTo(angle);
  effects.dispose();
});
