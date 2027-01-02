import { afterAll, expect, spyOn, test } from "bun:test";
import * as T from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { blotPose } from "./blot";
import { petActions } from "./pet-motion";
import { NODES, ouroBones, ouroPose } from "./ouro-pose";
import { petForId } from "./pets";

/** Sculpts come over the network. A plain drum stands in for each, so the real rig runs here without one. */
const sculpts: T.Mesh<T.BufferGeometry, T.MeshStandardMaterial>[] = [];
const loading = spyOn(GLTFLoader.prototype, "loadAsync").mockImplementation(async () => {
  const mesh = new T.Mesh(new T.CylinderGeometry(1, 1, 1.8), new T.MeshStandardMaterial({ map: new T.Texture(), normalMap: new T.Texture() }));
  sculpts.push(mesh);
  return { scene: new T.Group().add(mesh) } as never;
});
afterAll(() => loading.mockRestore());

/** The companions posed by joint matrices. */
const modelled = [
  ["tock", "e0000007-000a-4000-8000-000000000001"],
] as const;

async function mount(id: string) {
  const shared = await petForId(id)!.load("");
  const pet = shared.create();
  const uniforms: Record<string, T.IUniform> = {};
  pet.root.traverse((part) => {
    if (!(part instanceof T.Mesh) || !(part.material instanceof T.MeshStandardMaterial)) return;
    const shader = { uniforms: {}, vertexShader: "", fragmentShader: "" };
    part.material.onBeforeCompile(shader as never, undefined as never);
    for (const [key, value] of Object.entries(shader.uniforms)) uniforms[key] ??= value as T.IUniform;
  });
  /** Every number that poses him: joints, and the spine when he has one. */
  const pose = () => [
    ...(uniforms.pose!.value as T.Matrix4[]).flatMap((m) => m.elements.slice()),
    ...((uniforms.spine?.value as T.DataTexture | undefined)?.image.data ?? []),
  ];
  return { pet, shared, pose, spine: uniforms.spine?.value as T.DataTexture | undefined };
}

const START = 500;
test.each(modelled)("%s leaves and rejoins idle without a pop, and flares for the whole click", async (key, id) => {
  const { pet, shared, pose } = await mount(id);
  const { duration } = petActions[key];
  const at = (age: number, idle: number) => {
    pet.tick(START + age, false, idle - START - age);
    return pose();
  };
  const idles = [0, 2.3, 4.9, 7.7, 12.1];
  const rest = idles.map((idle) => at(-60, idle));
  expect(pet.isFlaring(START)).toBe(false);
  pet.flare(START);
  for (const [age, lit] of [[0, true], [duration - 0.001, true], [duration + 0.001, false]] as const)
    expect(pet.isFlaring(START + age)).toBe(lit);
  idles.forEach((idle, i) => {
    for (const age of [0, duration, duration + 9]) {
      const gap = Math.max(...at(age, idle).map((n, k) => Math.abs(n - rest[i]![k]!)));
      expect(gap).toBeLessThan(1e-3);
    }
    const moved = Math.max(...at(duration / 2, idle).map((n, k) => Math.abs(n - rest[i]![k]!)));
    expect(moved).toBeGreaterThan(0.1);
  });
  pet.dispose();
  shared.dispose();
});

test.each(modelled)("%s holds still for reduced motion between clicks", async (_key, id) => {
  const { pet, shared, pose } = await mount(id);
  expect(pet.tick(START, true, 0)).toBe(false);
  const still = pose();
  expect(pet.tick(START + 3, true, 0)).toBe(false);
  expect(pose()).toEqual(still);
  pet.dispose();
  shared.dispose();
});

test("nothing limp goes through the mat", async () => {
  for (const [key, id] of modelled) {
    const { pet, shared, spine } = await mount(id);
    if (spine) {
      const { data, width } = spine.image as { data: Float32Array; width: number };
      pet.flare(START);
      for (let age = 0; age <= petActions[key].duration; age += 0.05) {
        pet.tick(START + age, false, 0);
        for (let row = 0; row < spine.image.height; row += 2)
          for (let i = 0; i < width; i++) {
            const k = (row * width + i) * 4;
            expect(data[k + 1]! - data[k + 3]!).toBeGreaterThan(-1e-3);
          }
      }
    }
    pet.dispose();
    shared.dispose();
  }
});

const TOCK = modelled[0][1];
const named = (root: T.Object3D, name: string) => root.getObjectByName(name) as T.Mesh<T.BufferGeometry, T.MeshStandardMaterial>;

test("Tock's seats share his sculpts but not their materials, and unloading frees both", async () => {
  sculpts.length = 0;
  const shared = await petForId(TOCK)!.load("https://play.test/");
  expect(loading.mock.calls.slice(-2).map(([url]) => String(url).replace(/[0-9a-f]{12}$/, ""))).toEqual([
    "https://play.test/cosmetics/pets/tock/head.glb?v=",
    "https://play.test/cosmetics/pets/tock/torso.glb?v=",
  ]);
  const [mine, yours] = [shared.create(), shared.create()];
  const freed: string[] = [];
  for (const [i, part] of (["head", "torso"] as const).entries()) {
    const [a, b] = [mine, yours].map((pet) => named(pet.root, `tock-${part}`));
    expect(a!.geometry).toBe(sculpts[i]!.geometry);
    expect(b!.geometry).toBe(a!.geometry);
    expect(b!.material).not.toBe(a!.material);
    a!.geometry.addEventListener("dispose", () => freed.push(`${part} shape`));
    sculpts[i]!.material.map!.addEventListener("dispose", () => freed.push(`${part} paint`));
  }
  mine.dispose();
  expect(freed).toEqual([]);
  yours.dispose();
  shared.dispose();
  expect(freed.sort()).toEqual(["head paint", "head shape", "torso paint", "torso shape"]);
});

test("Tock's head goes once round on his collar without leaving it or sinking in", async () => {
  const { pet, shared } = await mount(TOCK);
  const head = named(pet.root, "tock-head"), torso = named(pet.root, "tock-torso");
  const rim = Array.from({ length: 48 }, (_, i) => new T.Vector3(1.16 * Math.sin((i / 24) * Math.PI), 0, 1.16 * Math.cos((i / 24) * Math.PI)));
  const on = () => torso.matrix.clone().invert().multiply(head.matrix);
  pet.tick(START - 60, true, 0);
  const rest = on().elements[13]!;
  pet.flare(START);
  let turned = 0, before = 0;
  for (let i = 0; i <= 330; i++) {
    pet.tick(START + i / 100, false, -START - i / 100);
    const seat = on();
    const heights = rim.map((p) => p.clone().applyMatrix4(seat).y - rest);
    expect(Math.min(...heights)).toBeGreaterThan(-5e-3);
    expect(Math.max(...heights)).toBeLessThan(0.2);
    const yaw = Math.atan2(seat.elements[8]!, seat.elements[10]!);
    turned += Math.atan2(Math.sin(yaw - before), Math.cos(yaw - before));
    before = yaw;
  }
  expect(turned).toBeCloseTo(Math.PI * 2, 2);
  // Idle has its own glances and tilts.
  for (let t = 0; t < 9.4; t += 0.05) {
    pet.tick(START + 100 + t, false, -START - 100);
    expect(Math.min(...rim.map((p) => p.clone().applyMatrix4(on()).y - rest))).toBeGreaterThan(-5e-3);
  }
  pet.dispose();
  shared.dispose();
});

test("Tock stands on his talons and never goes through the mat", async () => {
  const { pet, shared, pose } = await mount(TOCK);
  let parts: T.BufferGeometry | undefined;
  pet.root.traverse((part) => {
    if (part instanceof T.Mesh && part.geometry.getAttribute("props")) parts = part.geometry;
  });
  const at = parts!.getAttribute("position"), props = parts!.getAttribute("props");
  const lowest = () => {
    const m = pose();
    let low = Infinity;
    for (let i = 0; i < at.count; i++) {
      const k = Math.round(props.getZ(i)) * 16;
      low = Math.min(low, m[k + 1]! * at.getX(i) + m[k + 5]! * at.getY(i) + m[k + 9]! * at.getZ(i) + m[k + 13]!);
    }
    return low;
  };
  pet.tick(START - 60, true, 0);
  expect(lowest()).toBeGreaterThanOrEqual(0);
  expect(lowest()).toBeLessThan(0.01);
  pet.flare(START);
  for (let age = 0; age <= petActions.tock.duration; age += 0.05) {
    pet.tick(START + age, false, -START - age);
    expect(lowest()).toBeGreaterThanOrEqual(-1e-6);
  }
  pet.dispose();
  shared.dispose();
});

/** Ouro is a sculpt, so his pose runs here on a skeleton laid out like the one he ships with. */
function ouroRig() {
  const bones: T.Bone[] = [], binds: T.Matrix4[] = [];
  const add = (name: string, bind: T.Matrix4) => {
    const bone = new T.Bone();
    bone.name = name;
    bones.push(bone);
    binds.push(bind);
  };
  const at = (z: number, y = 0.0833) => new T.Matrix4().makeTranslation(0, y, z);
  add("Body", new T.Matrix4());
  for (let i = 0; i < 12; i++) add(`Neck1_${i}`, at(i * 0.085));
  add("Head1", at(1.02));
  add("Jaw1", at(1.1557, 0.1115));
  for (let i = 0; i < 28; i++) add(`Tail${i}`, new T.Matrix4().makeRotationY(Math.PI).premultiply(at(-i * 0.0635)));
  const spine = new Float32Array(NODES * 4);
  const { draw } = ouroPose(ouroBones(bones, binds), { hood: [], head: [], jaw: [] }, spine);
  const pose = (time: number, age: number) => {
    draw(time, age);
    return bones.flatMap((bone) => bone.matrix.elements.slice());
  };
  return { bones, spine, pose };
}
const gap = (a: number[], b: number[]) => Math.max(...a.map((n, i) => Math.abs(n - b[i]!)));

test("Ouro moves all 43 bones through the click and rejoins idle without a pop", () => {
  const { bones, pose } = ouroRig();
  const { duration } = petActions.ouro;
  for (const idle of [0, 2.3, 4.9, 7.7, 12.1]) {
    const rest = pose(idle, -60);
    expect(rest.every(Number.isFinite)).toBe(true);
    for (const age of [0, duration, duration + 9]) expect(gap(pose(idle, age), rest)).toBeLessThan(1e-3);
    const spun = pose(idle, duration / 2);
    bones.forEach((_, i) => expect(gap(spun.slice(i * 16, i * 16 + 16), rest.slice(i * 16, i * 16 + 16))).toBeGreaterThan(0.1));
  }
});

test("Ouro keeps his length, stays on the mat and never passes through himself", () => {
  const { spine, pose } = ouroRig();
  const apart = (i: number, j: number) => Math.hypot(...[0, 1, 2].map((c) => spine[i * 4 + c]! - spine[j * 4 + c]!));
  let length = 0;
  for (const age of [-60, ...Array.from({ length: 76 }, (_, i) => i * 0.05)]) {
    pose(0.3, age);
    let along = 0, lowest = Infinity, clear = Infinity;
    for (let i = 0; i < NODES; i++) {
      if (i > 0) along += apart(i, i - 1);
      // His belly is flatter than he is round.
      lowest = Math.min(lowest, spine[i * 4 + 1]! - spine[i * 4 + 3]! * 0.92);
      for (let j = i + 14; j < NODES; j++) {
        // Held in his mouth, the tail is meant to meet the head.
        if (i < 14 && j > NODES - 14) continue;
        clear = Math.min(clear, apart(i, j) - spine[i * 4 + 3]! - spine[j * 4 + 3]!);
      }
    }
    expect(lowest).toBeGreaterThan(-1e-3);
    expect(clear).toBeGreaterThan(0);
    length ||= along;
    expect(along).toBeCloseTo(length, 3);
  }
});

test("Ouro rears his head over a coil that rests flat", () => {
  const { bones, pose } = ouroRig();
  pose(0.3, -60);
  const height = (name: string) => bones.find((bone) => bone.name === name)!.matrix.elements[13]!;
  for (let i = 0; i < 28; i++) expect(height(`Tail${i}`)).toBeLessThan(0.3);
  expect(height("Head1")).toBeGreaterThan(1.5);
});

test("a skeleton that is not Ouro's is refused", () => {
  const bone = new T.Bone();
  bone.name = "Tail0";
  expect(() => ouroBones([bone], [new T.Matrix4()])).toThrow();
});

/** Blot is a sculpt too. His pose needs neither the sculpt nor a renderer. */
test("Blot moves every tentacle through the click and rejoins idle without a pop", () => {
  const rig = blotPose();
  const { duration } = petActions.blot;
  const pose = (time: number, age: number) => {
    rig.draw(time, age);
    return [...rig.joints, rig.shoulders, rig.mantle, rig.quill].flatMap((m) => m.elements.slice());
  };
  for (const idle of [0, 2.3, 4.9, 7.7, 12.1]) {
    const rest = pose(idle, -60);
    expect(rest.every(Number.isFinite)).toBe(true);
    for (const age of [0, duration, duration + 9]) expect(gap(pose(idle, age), rest)).toBeLessThan(1e-3);
    expect(gap(pose(idle, duration / 2), rest)).toBeGreaterThan(0.1);
  }
});

test("Blot holds the quill in a tentacle all the way through, and nothing of him goes through the mat", () => {
  const rig = blotPose();
  const LINKS = rig.joints.length / 8, PEN = 6;
  for (const age of [-60, ...Array.from({ length: 76 }, (_, i) => i * 0.05)]) {
    rig.draw(0.3 + Math.max(0, age), age);
    for (let k = 0; k < rig.spine.length; k += 4) expect(rig.spine[k + 1]! - rig.spine[k + 3]!).toBeGreaterThan(-1e-3);
    // Four tenths up the shaft, where he grips it.
    const grip = new T.Vector3(0, 0.4, 0).applyMatrix4(rig.quill);
    const reach = Math.min(...rig.joints.slice(PEN * LINKS, (PEN + 1) * LINKS).map((m) => new T.Vector3().setFromMatrixPosition(m).distanceTo(grip)));
    expect(reach).toBeLessThan(0.12);
  }
});
