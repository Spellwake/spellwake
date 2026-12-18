import { expect, test } from "bun:test";
import { Group, Mesh, PerspectiveCamera, Vector3 } from "three";
import { createPlanarDie, tablePlanarDie, planarLanding, planarRollMs, type PlanarOutcome } from "./planar-die";

const faces: PlanarOutcome[] = ["blank", "blank", "blank", "blank", "planeswalk", "chaos"];

test("the two opposite inscriptions and four blank faces all land facing the player", () => {
  const seen = new Set<string>();
  for (const [i, result] of faces.entries()) {
    const local = new Vector3(0, 0, 1).applyQuaternion(planarLanding(result, i).invert());
    const axis = local.round();
    expect(axis.length()).toBe(1);
    if (result !== "blank") expect(axis.z).toBe(result === "planeswalk" ? 1 : -1);
    if (result === "blank") expect(Math.abs(axis.z)).toBe(0);
    seen.add(axis.toArray().join(","));
  }
  expect(seen.size).toBe(6);
});

test("every roll stays framed and agrees with an instant result, including repeats", () => {
  const die = createPlanarDie(null, 0);
  const camera = new PerspectiveCamera();
  die.configureCamera!(camera, 96, 96);
  camera.updateMatrixWorld();
  const pos = die.object.geometry.getAttribute("position");
  const v = new Vector3();
  let extent = 0;
  for (const [i, outcome] of [...faces, ...faces, "chaos" as const].entries()) {
    die.rollTo(outcome, i);
    for (let frame = 0; frame <= 180; frame++) {
      die.pose(frame / 180);
      die.object.updateMatrixWorld();
      for (let j = 0; j < pos.count; j++) {
        v.fromBufferAttribute(pos, j).applyMatrix4(die.object.matrixWorld).project(camera);
        extent = Math.max(extent, Math.abs(v.x), Math.abs(v.y));
      }
    }
    expect(die.object.quaternion.angleTo(planarLanding(outcome, i))).toBeLessThan(.000001);
    expect(die.object.material.uniforms.heat!.value).toBe(outcome === "chaos" ? 1 : 0);
    expect(die.object.material.uniforms.flare!.value).toBeCloseTo(0);
    expect(die.object.scale.x).toBe(1);
  }
  expect(extent).toBeLessThan(1);
  die.dispose();
});

test("the volume flows inside stationary glass and lags behind an orbit, then settles", () => {
  const die = createPlanarDie("blank", 1);
  const pivot = new Group().add(die.object);
  const pose = die.object.quaternion.clone();
  const { current, stir } = die.object.material.uniforms;
  die.advance(0, 0);
  const initial = current!.value.clone();
  die.advance(3, .016);
  expect(current!.value.equals(initial)).toBe(false);
  const resting = current!.value.clone();
  pivot.rotation.y = 1;
  die.advance(3, .016);
  expect(stir!.value).toBeGreaterThan(.7);
  expect(current!.value.equals(resting)).toBe(false);
  for (let i = 0; i < 120; i++) die.advance(3, 1/60);
  expect(stir!.value).toBeLessThan(.001);
  expect(die.object.quaternion.equals(pose)).toBe(true);
  die.dispose();
});

test("only special results draw a burst and interrupted implosions recover full size", () => {
  const die = createPlanarDie(null, 0);
  const burst = die.object.children[0] as Mesh;
  const { passage, eruption } = die.object.material.uniforms;
  expect(planarRollMs("blank")).toBeLessThan(planarRollMs("planeswalk"));
  die.rollTo("planeswalk", 0);
  die.pose(.82);
  expect(passage!.value).toBeGreaterThan(.9);
  expect(eruption!.value).toBe(0);
  expect(burst.visible).toBe(true);
  const scale = die.object.scale.x;
  expect(scale).toBeLessThan(.22);
  die.rollTo("chaos", 1);
  die.pose(0);
  expect(die.object.scale.x).toBeCloseTo(scale);
  die.pose(.55);
  expect(eruption!.value).toBe(1);
  expect(passage!.value).toBe(0);
  die.pose(1);
  expect(die.object.scale.x).toBe(1);
  expect(burst.visible).toBe(false);
  die.rollTo("blank", 2);
  die.pose(.65);
  expect(burst.visible).toBe(false);
  const released: string[] = [];
  burst.geometry.addEventListener("dispose", () => released.push("geometry"));
  if (!Array.isArray(burst.material)) burst.material.addEventListener("dispose", () => released.push("material"));
  die.dispose();
  expect(released).toEqual(["geometry", "material"]);
});

test("a new result can interrupt a roll without changing the server outcome", () => {
  const die = createPlanarDie(null, 0);
  die.rollTo("chaos", 1);
  die.pose(.4);
  const before = die.object.quaternion.clone();
  die.rollTo("blank", 2);
  die.pose(0);
  expect(die.object.quaternion.angleTo(before)).toBeLessThan(.000001);
  die.pose(1);
  expect(die.object.quaternion.angleTo(planarLanding("blank", 2))).toBeLessThan(.000001);
  const disposed: string[] = [];
  die.object.geometry.addEventListener("dispose", () => disposed.push("geometry"));
  die.object.material.addEventListener("dispose", () => disposed.push("material"));
  die.dispose();
  expect(disposed).toEqual(["geometry", "material"]);
});


test("only a special roll lights the inlay fully and a turn reset returns to idle", () => {
  const die = createPlanarDie(null, 0);
  const idle = die.object.quaternion.clone();
  const uniforms = die.object.material.uniforms;
  for (const [index, outcome] of faces.entries()) {
    die.rollTo(outcome, index);
    die.pose(.53);
    expect(uniforms.flare!.value).toBe(0);
    die.pose(.86);
    expect(uniforms.flare!.value).toBeCloseTo(outcome === "blank" ? .12 : 1);
    die.pose(1);
    expect(uniforms.flare!.value).toBe(0);
    expect(die.object.position.length()).toBeCloseTo(0);
  }
  die.rollTo(null, 0);
  die.pose(1);
  expect(die.object.position.length()).toBe(0);
  expect(die.object.quaternion.angleTo(idle)).toBeLessThan(.000001);
  expect(uniforms.heat!.value).toBe(0);
  die.dispose();
});

test("a single tabletop die animates new authoritative rolls, never reconnects or repeated snapshots", () => {
  const die = tablePlanarDie(() => {});
  const show = (key: string, reduced = false) => die.sync(2, 0, .8, key, "chaos", 1, false, reduced);
  show("initial");
  expect(die.step(0, .05)).toBe(false);
  const rest = die.pivot.position.clone();
  show("second");
  expect(die.step(.1, .1)).toBe(true);
  expect(die.pivot.position.y).toBeGreaterThan(rest.y);
  for (let frame = 0; frame < 70; frame++) {
    show("second");
    die.step(.1 + frame / 60, 1 / 60);
  }
  expect(die.step(2, .01)).toBe(false);
  expect(die.pivot.position.equals(rest)).toBe(true);
  const normal = new Vector3(0, 0, -1).applyQuaternion(die.pivot.children[0]!.quaternion)
    .applyQuaternion(die.pivot.quaternion);
  expect(normal.y).toBeCloseTo(1);
  show("third", true);
  expect(die.step(3, .01)).toBe(false);
  die.dispose();
});
