import * as T from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { clone } from "three/examples/jsm/utils/SkeletonUtils.js";
import { V, M, X, Y, Z, rot, shift, pivot, smooth, gate, companion } from "./companion";
import { body, finish, footing, forms, GLSL_NOISE, hue, track, type Skin } from "./pet-forms";
import { blotScript, blotScriptMotes, reached, strokes, writing } from "./blot-script";
import { arc, blotDrops, bump, petActions, ring } from "./pet-motion";
const { duration, beats } = petActions.blot;
const TAU = Math.PI * 2;

const MODEL = "/cosmetics/pets/blot/model.glb?v=af1c70022ba4";
type Sculpt = T.SkinnedMesh<T.BufferGeometry, T.MeshStandardMaterial>;

const WELL = 0, MANTLE = 1, QUILL = 2, JOINTS = 3;
const INK = 1, EYE = 3, BRASS = 4, VANE = 5, POOL = 6, NIB = 7, LID = 8;
/** The sculpt's own tentacles, in the order they are posed. Six rest, one writes and one idles. */
const LEGS = ["Leg1R", "Leg1L", "Leg2R", "Leg2L", "Leg3R", "Leg3L", "Leg0R", "Leg0L"] as const;
const ARMS = LEGS.length, PEN = 6, IDLER = 7;
const bearing = [-1.2, 1.22, -1.86, 1.9, -2.56, 2.6, -0.6, 0.6] as const;
/** Each tentacle is sculpted straight and worn on this many joints, closer together toward the tip. */
const LINKS = 18;
const linkAt = (i: number) => { const u = i / (LINKS - 1); return 1.25 * u - 0.25 * u * u; };
const linkOf = (s: number) => ((1.25 - Math.sqrt(1.5625 - Math.min(1, Math.max(0, s)))) / 0.5) * (LINKS - 1);

/** Model units of the rig to one unit of the sculpt, and where the sculpt stands in the well. */
const SIZE = 1.06;
const SEAT = V(0, 0.15, -0.075);
const LENGTH = 1.795;
/** The furthest his skin reaches from the middle of a tentacle, in sculpt units. */
const reach = track([0, 0.118], [0.2, 0.125], [0.4, 0.108], [0.68, 0.08], [0.9, 0.05], [1, 0.022]);
/** How far up the shaft he holds the pen. */
const GRIP = 0.4;
/** Height of the collar's upper edge on the sculpt. The head moves above it. */
const NECK = 0.76;
/** His head is worn a little larger than it was sculpted. */
const CROWN = 1.17;
/** About how far the pen arm turns along its length to lay its cups on the shaft. */
const ROLL = 0;
/** And how far the front one rolls to show its cups. */
const COIL = 1.5;

const EYE_YAW = 0.78;
const eyeAt = (s: number) => V(0.182 * s * CROWN, NECK + 0.177 * CROWN, 0.192 * CROWN).multiplyScalar(SIZE).add(SEAT);

/** The well, the quill and his eyes. */
function sculpt() {
  const f = forms();
  const brass: Skin = { color: hue(0xe3a64d), rough: 0.2, metal: 0.95, kind: BRASS };
  const lid: Skin = { color: hue(0x0b0b1c), rough: 0.16, kind: LID };
  const ink: Skin = { color: hue(0x0b0b1c), rough: 0.1, kind: INK };

  // The ink inside the crystal, and a brass lip wide enough for him to sit in and still dip a pen.
  f.lathe([[0.001, 0.105], [0.5, 0.11], [0.56, 0.16], [0.56, 0.345], [0.545, 0.44], [0.52, 0.5], [0.001, 0.5]],
    { color: hue(0x090818), rough: 0.12, kind: POOL }, { joint: WELL, sides: 12, facet: true });
  f.lathe([[0.53, 0.48], [0.585, 0.49], [0.606, 0.515], [0.594, 0.545], [0.565, 0.56], [0.54, 0.55], [0.525, 0.52]],
    brass, { joint: WELL, sides: 56, rings: 18 });
  for (let i = 0; i < 36; i++) {
    const a = (i / 36) * TAU;
    f.ball(V(0.602 * Math.sin(a), 0.518, 0.602 * Math.cos(a)), V(0.014, 0.017, 0.014), brass, { joint: WELL, sides: 8, rings: 5 });
  }
  // The surface rises where the ink clings to the brass.
  f.lathe([[0.546, 0.551], [0.5, 0.54], [0.44, 0.543], [0.36, 0.556], [0, 0.56]], ink, { joint: WELL, sides: 40, rings: 10 });

  // Polished pearls set into the sculpt's sockets, so he can look about and blink.
  for (const s of [-1, 1]) {
    const e = eyeAt(s);
    // The metal slot says which eye this is.
    f.ball(e, V(0.118, 0.1, 0.118), { color: hue(0xffffff), rough: 0.05, metal: s > 0 ? 1 : 0, kind: EYE },
      { joint: MANTLE, sides: 32, rings: 28, turn: new T.Euler(Math.PI / 2 - 0.06, EYE_YAW * s, 0, "YXZ") });
    // A fold of skin all round, heavier over the top.
    const socket = shift(e.x, e.y, e.z).multiply(rot(Y, EYE_YAW * s)).multiply(rot(X, -0.16));
    f.ringOf(0.112, 0.022, lid, { joint: MANTLE, place: socket.clone().multiply(shift(0, 0.004, 0.03)).scale(V(1, 0.88, 1)), steps: 36, sides: 10 });
    f.ringOf(0.118, 0.026, lid, { joint: MANTLE, place: socket.multiply(shift(0, 0.006, 0.004)).scale(V(1, 0.9, 1)), steps: 36, sides: 10 });
  }

  // The quill stands on its nib at the origin.
  const shaft = (t: number) => V(0.196 * t * t - 0.05 * t, t * 1.42, -0.05 * t * t);
  f.tube([0.1, 0.35, 0.6, 0.8, 1].map(shaft), (t) => 0.023 * (1 - 0.88 * t), { color: hue(0xf2e6d8), rough: 0.3 }, { joint: QUILL, sides: 12, steps: 36 });
  // Curved shoulders and a split point, socketed into a turned brass ferrule.
  const nibWidth = track([0, 0.002], [0.64, 0.048], [1, 0.026]);
  f.sheet((u, v, p) => {
    const x = 2 * u - 1;
    p.set(x * nibWidth(v), 0.174 * v, 0.024 * (1 - x * x) * v);
  }, 10, 14, { ...brass, kind: NIB }, { joint: QUILL });
  f.lathe([[0.025, 0.15], [0.036, 0.16], [0.036, 0.176], [0.026, 0.184], [0.023, 0.225], [0.03, 0.233], [0.018, 0.244]],
    brass, { joint: QUILL, sides: 14, rings: 14 });
  for (const side of [-1, 1])
    f.sheet((u, v, p) => {
      const c = shaft(0.342 + 0.658 * v);
      const notch = Math.max(0, Math.cos(37 * v + 2.8 * side + 2 * Math.sin(v * 18))) ** 18;
      const wide = (side > 0 ? 0.228 : 0.158) * Math.max(0, Math.sin(Math.PI * v)) ** 0.63 * (1 - 0.27 * v) * (1 - 0.23 * notch);
      // Barbs sweep up from the shaft, and the vane cups away from the light.
      p.set(c.x + side * u * wide, c.y + u * wide * 0.79, c.z - 0.34 * u * u * wide + 0.004 * Math.sin(v * 60) * u);
    }, 8, 80, { color: hue(0xffffff), rough: 0.55, kind: VANE }, { joint: QUILL, flip: side < 0 });
  return f.build([[0, 0.35, 0, 0.5]], 0.6);
}

/** A deep bevelled foot and a girdle of kite cuts, with alternating light and dark facets. */
function crystal() {
  const f = forms();
  const glass = { color: hue(0x17142b), rough: 0.07 };
  const sides = 12;
  const bevel = { sides, facet: true };
  f.lathe([[0, 0.005], [0.54, 0.005], [0.628, 0.028], [0.662, 0.065], [0.662, 0.097], [0.627, 0.122]], glass, bevel);
  f.lathe([[0.627, 0.382], [0.646, 0.404], [0.618, 0.432], [0.583, 0.475], [0.572, 0.5]], glass, bevel);
  const corner = (i: number, r: number, y: number) => V(r * Math.sin(i * TAU / sides), y, r * Math.cos(i * TAU / sides));
  for (let i = 0; i < sides; i++) {
    const lo = corner(i, 0.627, 0.122), hi = corner(i, 0.627, 0.382);
    const left = corner(i - 0.5, 0.67, 0.245), right = corner(i + 0.5, 0.67, 0.245);
    const cut = (a: T.Vector3, b: T.Vector3, c: T.Vector3, d: T.Vector3) =>
      f.sheet((u, v, p) => p.lerpVectors(v ? d : a, v ? c : b, u), 1, 1, glass, { facet: true });
    cut(lo, right, hi, left);
    cut(lo, corner(i + 1, 0.627, 0.122), right, right);
    cut(right, right, corner(i + 1, 0.627, 0.382), hi);
  }
  return f.build([], 0);
}

type Skinning = { index: number[]; weight: number[] };
/** Smooth weights over three neighbouring joints, so a tight curl shows no elbows. */
function weigh(x: number, first: number, out: Skinning) {
  const i = Math.round(x), f = x - i;
  const at = (k: number) => first + Math.min(LINKS - 1, Math.max(0, k));
  out.index.push(at(i - 1), at(i), at(i + 1), 0);
  out.weight.push(0.5 * (0.5 - f) ** 2, 0.75 - f * f, 0.5 * (0.5 + f) ** 2, 0);
}

/** Split every edge that runs too far along a tentacle, so flat stretches can bend. */
function divide(rows: number[][], index: number[]) {
  const middle = new Map<string, number>(), out: number[] = [];
  const split = (a: number, b: number) => {
    const p = rows[a]!, q = rows[b]!;
    if (Math.abs(p[1]! - q[1]!) < 0.065) return;
    const key = a < b ? `${a},${b}` : `${b},${a}`;
    let m = middle.get(key);
    if (m === undefined) {
      m = rows.push(p.map((v, k) => (v + q[k]!) / 2)) - 1;
      middle.set(key, m);
    }
    return m;
  };
  for (let t = 0; t < index.length; t += 3) {
    const loop: number[] = [];
    let first = 0, cuts = 0;
    for (let e = 0; e < 3; e++) {
      const a = index[t + e]!, m = split(a, index[t + ((e + 1) % 3)]!);
      loop.push(a);
      if (m !== undefined) {
        if (!cuts++) first = loop.length;
        loop.push(m);
      }
    }
    const n = loop.length;
    for (let k = 1; k < n - 1; k++) out.push(loop[first % n]!, loop[(first + k) % n]!, loop[(first + k + 1) % n]!);
  }
  return out;
}

/** Where each length of a leg was moved to hinge the sculpt, relative to the one above it. */
const moved = { "": V(), Shin: V(0.00819, 0.0555, -0.01803), Blade: V(0.00844, 0.0555, -0.00946) };
const hinge = { "": 0, Shin: 0.666, Blade: 1.258 };

/**
 * The sculpt arrives cut at the knees and stood up like a crab. Undo the hinges so
 * every tentacle is the one straight piece it was carved as, take out the caps that
 * closed the cuts, and hang it on joints fine enough to curl.
 */
function unroll(meshes: readonly Sculpt[]) {
  const rows: number[][] = [];
  let index: number[] = [];
  const p = V(), n = V(), turn = new T.Matrix3();
  for (const mesh of meshes) {
    const { position, normal, uv, skinIndex, skinWeight } = mesh.geometry.attributes as Record<string, T.BufferAttribute>;
    const base = rows.length, { bones, boneInverses } = mesh.skeleton;
    for (let i = 0; i < position!.count; i++) {
      let c = 0;
      for (let k = 1; k < 4; k++) if (skinWeight!.getComponent(i, k) > skinWeight!.getComponent(i, c)) c = k;
      const b = skinIndex!.getComponent(i, c);
      const [, leg, part] = /^(Leg\d[LR])(Shin|Blade)?$/.exec(bones[b]!.name) ?? [];
      const row = LEGS.indexOf(leg as (typeof LEGS)[number]);
      if (row < 0) throw new Error(`Blot has skin on ${bones[b]!.name}`);
      const key = (part ?? "") as keyof typeof moved;
      p.fromBufferAttribute(position!, i).applyMatrix4(boneInverses[b]!);
      n.fromBufferAttribute(normal!, i).applyMatrix3(turn.setFromMatrix4(boneInverses[b]!));
      const back = moved[key];
      rows.push([
        p.x + back.x * (leg!.endsWith("L") ? 1 : -1), -p.y + hinge[key] - back.y, p.z - back.z,
        n.x, n.y, n.z, uv!.getX(i), uv!.getY(i), row,
      ]);
    }
    const faces = mesh.geometry.getIndex()!;
    for (let t = 0; t < faces.count; t += 3) {
      const [a, b, c] = [0, 1, 2].map((k) => base + faces.getX(t + k)) as [number, number, number];
      const [A, B, C] = [rows[a]!, rows[b]!, rows[c]!];
      // The caps have no room of their own in the atlas.
      if (Math.abs((B[6]! - A[6]!) * (C[7]! - A[7]!) - (B[7]! - A[7]!) * (C[6]! - A[6]!)) < 1e-9) continue;
      index.push(a, b, c);
    }
  }
  for (let pass = 0; pass < 2; pass++) index = divide(rows, index);
  // The carving ends in a ragged stub. Draw it to a point.
  const TIP = 0.93;
  for (const r of rows) {
    const t = Math.min(1, Math.max(0, (r[1]! / LENGTH - TIP) / (1 - TIP)));
    const fine = Math.sqrt(1 - 0.97 * t * t);
    r[0] = r[0]! * fine;
    r[2] = (r[2]! + 0.01) * fine - 0.01;
  }
  const skin: Skinning = { index: [], weight: [] };
  for (const r of rows) weigh(linkOf(r[1]! / LENGTH), r[8]! * LINKS, skin);
  const geometry = new T.BufferGeometry();
  const put = (name: string, size: number, of: (r: number[]) => number[]) => geometry.setAttribute(name, new T.Float32BufferAttribute(rows.flatMap(of), size));
  put("position", 3, (r) => [r[0]!, -r[1]!, r[2]!]);
  put("normal", 3, (r) => r.slice(3, 6));
  put("uv", 2, (r) => r.slice(6, 8));
  geometry.setAttribute("skinIndex", new T.Uint16BufferAttribute(skin.index, 4));
  geometry.setAttribute("skinWeight", new T.Float32BufferAttribute(skin.weight, 4));
  geometry.setIndex(index);
  return geometry;
}

/** The head moves on its own above the collar. Everything from the collar down sits in the well. */
function bust(meshes: readonly Sculpt[]) {
  const geometry = mergeGeometries(meshes.map((m) => m.geometry));
  const { position, skinIndex, skinWeight } = geometry.attributes as Record<string, T.BufferAttribute>;
  for (let i = 0; i < position!.count; i++) {
    const y = position!.getY(i), head = smooth(NECK - 0.02, NECK + 0.1, y), grown = 1 + (CROWN - 1) * head;
    position!.setXYZ(i, position!.getX(i) * grown, NECK + (y - NECK) * grown, position!.getZ(i) * grown);
    skinIndex!.setXYZW(i, 0, 1, 0, 0);
    skinWeight!.setXYZW(i, 1 - head, head, 0, 0);
  }
  return geometry;
}

/** The loaded sculpt as a template every seat clones: two skinned meshes that share its maps. */
function template(scene: T.Object3D) {
  const found = new Map<string, Sculpt>();
  scene.traverse((part) => {
    if (part instanceof T.SkinnedMesh) found.set(part.name, part as Sculpt);
  });
  const piece = (name: string) => {
    const mesh = found.get(name);
    if (!mesh) throw new Error(`Blot has no ${name}`);
    return mesh;
  };
  const root = new T.Group();
  const geometries: T.BufferGeometry[] = [], maps = new Set<T.Texture>();
  const wear = (name: string, source: Sculpt, geometry: T.BufferGeometry, names: string[], binds: T.Matrix4[]) => {
    const mesh = new T.SkinnedMesh(geometry, source.material);
    const bones = names.map((n) => Object.assign(new T.Bone(), { name: n, matrixAutoUpdate: false }));
    root.add(...bones, mesh);
    mesh.name = name;
    mesh.frustumCulled = false;
    mesh.bind(new T.Skeleton(bones, binds), M());
    geometry.userData.sharedPetBake = true;
    geometries.push(geometry);
    for (const value of Object.values(source.material)) if (value instanceof T.Texture) maps.add(value);
  };
  wear("Mantle", piece("segments"), bust([piece("segments"), piece("segments-skin")]), ["Segment0", "Mantle"], [M(), M()]);
  wear("Tentacles", piece("legs"), unroll([piece("legs"), piece("legs-skin")]),
    LEGS.flatMap((leg) => Array.from({ length: LINKS }, (_, i) => `${leg}_${i}`)),
    LEGS.flatMap(() => Array.from({ length: LINKS }, (_, i) => shift(0, linkAt(i) * LENGTH, 0))));
  for (const map of maps) map.anisotropy = 4;
  for (const mesh of found.values()) {
    mesh.geometry.dispose();
    mesh.skeleton.dispose();
  }
  return {
    root,
    dispose() {
      for (const g of geometries) g.dispose();
      for (const map of maps) map.dispose();
      for (const mesh of found.values()) mesh.material.dispose();
    },
  };
}

/** Profiles of a resting tentacle as distance from the well's middle and height. */
const draped = [[0.17, 0.69], [0.42, 0.735], [0.64, 0.665], [0.79, 0.43], [0.865, 0.2], [1.0, 0.095], [1.17, 0.1], [1.29, 0.2], [1.28, 0.33], [1.17, 0.375], [1.095, 0.3]] as const;
const raised = [[0.17, 0.69], [0.43, 0.72], [0.68, 0.655], [0.88, 0.6], [1.06, 0.665], [1.15, 0.85], [1.115, 1.05], [1.15, 1.2], [1.28, 1.24], [1.35, 1.14], [1.275, 1.07]] as const;

/** The front one thrown up in triumph. It curls the same way as at rest, so nothing turns inside out on the way. */
const thrown = [[0.17, 0.69], [0.43, 0.73], [0.68, 0.69], [0.88, 0.7], [1.01, 0.8], [1.07, 0.97], [1.06, 1.15], [0.98, 1.27], [0.86, 1.28], [0.8, 1.18], [0.86, 1.11]] as const;
/** How far the front one and the rear pair turn along the edge of the crystal as they reach the mat. */
const aside = [0, 0, 0, 0.01, 0.05, 0.15, 0.29, 0.39, 0.36, 0.25, 0.2] as const;

/**
 * Everything that moves, with no sculpt and no renderer. joints pose the tentacles,
 * spine holds a centre and a radius for each of them, and the rest follows suit.
 */
export function blotPose() {
  const base = shift(SEAT.x, SEAT.y, SEAT.z).scale(V(SIZE, SIZE, SIZE));
  const joints = Array.from({ length: ARMS * LINKS }, M);
  const shoulders = M(), mantle = M(), head = M(), quill = M();
  const spine = new Float32Array(joints.length * 4);
  const mood = { quake: 0, lit: 0, dipped: 0, pupil: 0, lids: new T.Vector2(), gaze: new T.Vector2() };

  const at = Array.from({ length: ARMS }, (_, i) => Array.from({ length: i === PEN ? 10 : draped.length }, () => V()));
  const curves = at.map((points) => new T.CatmullRomCurve3(points, false, "centripetal"));
  const SAMPLES = 64;
  const walk = Array.from({ length: SAMPLES + 1 }, () => V()), run = new Float32Array(SAMPLES + 1);
  const centre = Array.from({ length: LINKS }, () => V()), ahead = Array.from({ length: LINKS }, () => V()), side = Array.from({ length: LINKS }, () => V());
  const p = V(), q = V(), nib = V(), stem = V(), grip = V(), lag = V(), across = V(), out = V(), idle = V(), elbow = V(), back = V(), size = V();
  const restNib = V(-0.74, 0.86, 0.46), well = V(-0.05, 0.545, 0.49), over = V(-0.24, 0.95, 0.6);

  /** The pen's whole journey: rest, dip, four strokes, and home. */
  function follow(age: number, time: number, to: T.Vector3) {
    idle.set(0.02 * Math.sin(time * 1.3), 0.035 * Math.sin(time * 1.7) + 0.05 * Math.max(0, Math.sin(time * 0.9)) ** 8, 0.015 * Math.cos(time * 1.1));
    to.copy(restNib).add(idle);
    if (age < 0 || age > duration) return;
    to.lerp(over, smooth(0.06, 0.3, age));
    // Down, a touch on the ink, and up again with a bead of it.
    to.lerp(well, smooth(0.28, beats.dip, age) - smooth(beats.dip + 0.05, 0.62, age));
    strokes.forEach(([down, lift, curve], i) => {
      const before = i ? strokes[i - 1]![1] : beats.dip + 0.08;
      if (age <= before) return;
      curve.getPointAt(reached(Math.min(1, Math.max(0, (age - down) / (lift - down)))), p);
      // Between strokes the nib comes off the page toward the player.
      p.z += 0.09 * arc(age, before, down);
      to.lerp(p, smooth(before, down, age));
    });
    // A flick of the wrist off the last stroke, then home.
    p.copy(to).add(q.set(0.3, 0.16, 0.16));
    to.lerp(p, smooth(strokes[3]![1], 2.2, age));
    to.lerp(p.copy(restNib).add(idle), smooth(2.36, 3.05, age));
  }

  /** Hang one tentacle on its curve. roll turns it about itself on the way down; without one it lays its cups on the shaft. */
  function thread(arm: number, time: number, thick: number, roll?: number) {
    const curve = curves[arm]!;
    for (let k = 0; k <= SAMPLES; k++) {
      curve.getPoint(k / SAMPLES, walk[k]!);
      run[k] = k ? run[k - 1]! + walk[k]!.distanceTo(walk[k - 1]!) : 0;
    }
    const total = run[SAMPLES]!, stretch = total / (LENGTH * SIZE);
    for (let i = 0, k = 0; i < LINKS; i++) {
      const want = linkAt(i) * total;
      while (k < SAMPLES - 1 && run[k + 1]! < want) k++;
      centre[i]!.lerpVectors(walk[k]!, walk[k + 1]!, (want - run[k]!) / (run[k + 1]! - run[k]!));
    }
    for (let i = 0; i < LINKS; i++)
      ahead[i]!.subVectors(centre[Math.min(LINKS - 1, i + 1)]!, centre[Math.max(0, i - 1)]!).normalize();
    // Carry the side along without twist, so the cups keep facing the same way.
    const a = bearing[arm]!;
    side[0]!.set(Math.cos(a), 0, -Math.sin(a));
    for (let i = 0; i < LINKS; i++) {
      if (i) side[i]!.copy(side[i - 1]!);
      side[i]!.addScaledVector(ahead[i]!, -side[i]!.dot(ahead[i]!)).normalize();
    }
    if (roll === undefined) {
      const i = LINKS - 3;
      // Away from the shaft, and what the twist-free carry made of it.
      p.subVectors(centre[i]!, grip);
      p.addScaledVector(stem, -p.dot(stem)).addScaledVector(ahead[i]!, -p.dot(ahead[i]!)).normalize();
      back.crossVectors(ahead[i]!, side[i]!);
      roll = Math.atan2(-p.dot(side[i]!), p.dot(back));
      if (roll < ROLL - Math.PI) roll += TAU;
      if (roll > ROLL + Math.PI) roll -= TAU;
    }
    for (let i = 0; i < LINKS; i++) {
      const s = linkAt(i), c = centre[i]!, f = ahead[i]!, x = side[i]!;
      back.crossVectors(f, x);
      if (roll) {
        const turn = roll * smooth(0.25, 0.8, s);
        p.copy(x).multiplyScalar(Math.cos(turn)).addScaledVector(back, Math.sin(turn));
        x.copy(p);
        back.crossVectors(f, x);
      }
      const wide = SIZE * thick * (1 + 0.03 * Math.sin(time * 2 - s * 8 + arm)) / Math.sqrt(stretch);
      const r = reach(s) * wide;
      // Nothing of him goes through the mat.
      c.y = Math.max(r, c.y);
      const k = arm * LINKS + i;
      joints[k]!.makeBasis(x, p.copy(f).negate(), back).scale(size.set(wide, SIZE * stretch, wide)).setPosition(c);
      spine.set([c.x, c.y, c.z, r], k * 4);
    }
  }

  function draw(time: number, age: number) {
    const calm = 1 - gate(age, 0, 0.1, 3.2, duration);
    const beat = time % 7.8;
    const busy = gate(age, 0.56, beats.moon, 2.06, 2.3);
    const proud = bump(age, 1.98, 2.2, 2.62);
    const squish = bump(age, 0, beats.squish, 0.3);
    const ducked = gate(age, 0.24, beats.dip, 0.5, 0.72);
    let drops = 0, blink = 0;
    for (const land of blotDrops) {
      drops += bump(age, land - 0.012, land + 0.05, land + 0.17);
      blink += bump(age, land - 0.02, land + 0.03, land + 0.15);
    }
    follow(age, time, nib);
    follow(age - 0.045, time - 0.045, lag);
    lag.sub(nib);

    // He leans after the pen and looks at what it is doing.
    const jolt = -0.17 * squish + 0.075 * ring(age, 0.1, 21, 6.5) * (1 - smooth(1, 1.6, age));
    const jiggle = blotDrops.reduce((sum, land) => sum + ring(age, land + 0.05, 27, 9), 0) * (1 - smooth(3.4, duration, age));
    const stretch = jolt - 0.1 * ducked + 0.08 * proud - 0.1 * drops + 0.045 * jiggle + 0.016 * Math.sin(time * 1.55) * (0.4 + 0.6 * calm) + 0.03 * busy;
    const look = gate(beat, 1.9, 2.2, 3.6, 3.9) - 0.9 * gate(beat, 4.4, 4.7, 5.9, 6.3);
    const lean = 0.16 * busy * (0.7 - 0.5 * nib.x) + 0.05 * Math.sin(time * 0.83) * calm - 0.05 * proud + 0.03 * look * calm;
    const breath = 0.012 * Math.sin(time * 1.55 - 0.5) + 0.25 * stretch;
    shoulders.copy(pivot(V(0, 0.55, SEAT.z), M().makeScale(1 - breath * 0.5, 1 + breath, 1 - breath * 0.5)));
    head.copy(shoulders).multiply(
      pivot(V(0, NECK, 0).multiplyScalar(SIZE).add(SEAT),
        rot(Z, lean)
          .multiply(rot(X, 0.03 * Math.sin(time * 1.1) - 0.08 * proud + 0.1 * ducked + 0.05 * drops))
          .multiply(rot(Y, -0.2 * busy + 0.16 * look * calm))
          .multiply(M().makeScale(1 - stretch * 0.55, 1 + stretch, 1 - stretch * 0.55))));
    mantle.copy(head).multiply(base);
    shoulders.multiply(base);
    mood.quake = 1.2 * squish + 0.5 * Math.abs(ring(age, 0.1, 21, 4)) * (1 - smooth(1, 1.5, age)) + 0.9 * drops;

    // The feather trails the nib a little, as anything that long must.
    stem.set(0.3 - 0.2 * calm + lag.x * 1.5, 0.92, 0.2 - 0.35 * calm + lag.z * 1.2);
    stem.y += lag.y * 0.6;
    stem.x += 0.05 * Math.sin(time * 1.3) * calm - 0.2 * ducked;
    stem.z += 0.3 * ducked;
    stem.normalize();
    // Keep the flat of the feather turned to the player.
    across.crossVectors(stem, Z).normalize();
    out.crossVectors(across, stem);
    quill.makeBasis(across, stem, out).setPosition(nib);
    grip.copy(nib).addScaledVector(stem, GRIP);

    // Four tentacles drape over the crystal to the mat and two are held up behind. All of them idle.
    for (let i = 0; i < ARMS; i++) {
      if (i === PEN) continue;
      const a = bearing[i]!, held = i === 2 || i === 3, spare = i === IDLER, rear = i === 4 || i === 5;
      const sway = Math.sin(time * (0.9 + 0.07 * i) + i * 2.1), creep = Math.sin(time * 0.6 + i * 1.3);
      const clutch = squish + 0.55 * ducked + 0.5 * drops;
      // The spare one taps the mat while he thinks, and is thrown up when the rune lights.
      const tap = spare ? Math.max(0, Math.sin(time * 5)) * gate(beat, 5.2, 5.5, 6.8, 7.1) * calm : 0;
      const up = held ? 1 - 0.3 * clutch : spare ? proud : 0.1 * proud;
      const far = (rear ? 0.14 : spare ? 0.3 : i === 1 ? 0.92 : 1) * (1 + 0.05 * creep) * (1 - 0.3 * clutch);
      const tall = i === 2 ? 0.72 : 0.94;
      const swirl = (i % 2 ? 1 : -1) * (spare ? -1 : 1);
      draped.forEach(([r0, y0], k) => {
        const [r1, y1] = (spare ? thrown : raised)[k]!;
        const loose = smooth(2, 10, k), tip = smooth(5, 10, k);
        const r = T.MathUtils.lerp(0.88 + (r0 - 0.88) * (r0 > 0.88 ? far : 1), r1, up) + (held ? 0.03 : 0.012) * sway * loose;
        const y = T.MathUtils.lerp(y0 + tip * (0.05 * Math.max(0, sway) ** 3 + 0.12 * tap), 0.66 + (y1 - 0.66) * tall, up) + 0.03 * clutch * (1 - loose) + 0.02 * creep * tip + (rear ? 0.03 * smooth(3, 5, k) : 0);
        const turn = a + (spare ? 0.3 * proud * loose : 0) + (spare || rear ? (-Math.sign(a) * 1.15 * aside[k]! * (spare ? 1 - proud : 1)) / r : swirl * tip * (held ? 0.1 : 0.16)) + (0.02 + 0.05 * tip) * sway * loose - swirl * 0.05 * clutch * loose;
        at[i]![k]!.set(r * Math.sin(turn), y, r * Math.cos(turn));
      });
      thread(i, time, 1, spare ? COIL * (1 - proud) : 0);
    }

    // The pen arm hangs in a slack loop and climbs to take a turn round the shaft.
    const pen = at[PEN]!, a = bearing[PEN];
    pen[0]!.set(0.17 * Math.sin(a), 0.69, 0.17 * Math.cos(a));
    pen[1]!.set(0.43 * Math.sin(a), 0.735, 0.43 * Math.cos(a));
    for (let k = 0; k < 6; k++) {
      const b = 3.3 - k * 1.15, coil = 0.072 - 0.0055 * k;
      pen[4 + k]!.copy(grip).addScaledVector(stem, -0.1 + 0.035 * k).addScaledVector(across, coil * Math.cos(b)).addScaledVector(out, coil * Math.sin(b));
    }
    const spare = 0.98 - pen[1]!.distanceTo(grip);
    const slack = Math.log1p(Math.exp(spare * 6)) / 6;
    elbow.lerpVectors(pen[1]!, grip, 0.42).add(p.set(-0.55, -0.72, 0.3).multiplyScalar(slack));
    // Out past the brass, and past the widest of the crystal if it hangs that low.
    const clear = 0.68 + 0.23 * (1 - smooth(0.5, 0.78, elbow.y)), flat = Math.hypot(elbow.x, elbow.z);
    const push = 1 + Math.log1p(Math.exp((clear - flat) * 24)) / 24 / flat;
    elbow.x *= push;
    elbow.z *= push;
    pen[2]!.copy(elbow).lerp(pen[1]!, 0.35).add(p.set(-0.03, -0.1, 0.05).multiplyScalar(slack * 2));
    pen[3]!.copy(elbow).lerp(pen[4]!, 0.35).add(p.set(-0.12, -0.02, 0).multiplyScalar(slack * 2));
    thread(PEN, time, 0.84);

    const idleBlink = (bump(beat, 1.72, 1.8, 1.98) + bump(beat, 4.2, 4.28, 4.45) + bump(beat, 7.1, 7.2, 7.42)) * calm;
    const happy = 0.5 * gate(age, 2.14, 2.24, 2.44, 2.56);
    const shut = Math.min(1, idleBlink + squish * 0.95 + blink + 0.42 * ducked + happy + 0.03);
    // He squints with one eye, the way anyone does over fine work.
    mood.lids.set(shut + 0.12 * busy * (1 - happy), shut + 0.3 * busy * (1 - happy));
    const toPen = busy + gate(age, 0.2, 0.36, 0.56, 0.7);
    const rising = gate(age, beats.melt, 2.66, 3.06, 3.3);
    mood.gaze.set(
      T.MathUtils.clamp((nib.x + 0.1) * 0.42, -0.3, 0.1) * toPen + 0.2 * look * calm + 0.03 * Math.sin(time * 0.7),
      T.MathUtils.clamp((nib.y - 1.15) * 0.34, -0.2, 0.24) * toPen + 0.27 * rising + 0.04 * Math.sin(time * 0.9));
    mood.pupil = 0.25 + 0.1 * Math.sin(time * 0.6) + 0.55 * proud + 0.5 * rising;
    mood.lit = 0.16 * busy + 0.85 * bump(age, beats.lit - 0.03, 2.12, 2.62);
    mood.dipped = smooth(beats.dip - 0.01, beats.dip + 0.01, age) * (1 - smooth(1.9, 2.02, age));
  }
  return { joints, shoulders, mantle, head, quill, spine, mood, draw };
}

/** The sculpt's own maps, worn wet: studio highlights painted into the skin come out, and live ones go in. */
function glaze(source: T.MeshStandardMaterial, limb: boolean, uniforms: Record<string, T.IUniform>) {
  const mat = source.clone();
  mat.envMapIntensity = 1.1;
  mat.aoMapIntensity = 0.85;
  mat.emissiveMap = null;
  mat.emissive.set(0);
  mat.onBeforeCompile = (s) => {
    Object.assign(s.uniforms, uniforms);
    s.vertexShader = `uniform float time,quake;varying float vShade;varying vec3 vP;
` + s.vertexShader
      .replace("#include <begin_vertex>", `#include <begin_vertex>
 vP=position;` + (limb ? "" : `
 {// He is liquid, so he never quite holds still.
 float soft=smoothstep(.8,1.05,position.y),swell=sin(position.y*7.-time*2.1+position.x*3.)*.005+sin(position.x*9.+time*1.7+position.z*6.)*.0035;
 transformed+=normal*soft*(swell*(1.+1.4*quake)+quake*.02*sin(position.y*13.-time*31.));}`))
      .replace("#include <skinning_vertex>", `#include <skinning_vertex>
 {vec3 n=normalize(objectNormal);
 vShade=(1.-.7*(.5-.5*n.y)*exp(-max(0.,transformed.y)*2.4))*${limb
   ? "mix(.3,1.,smoothstep(.0,.42,-position.y))"
   : "mix(.35,1.,smoothstep(.40,.60,position.y))"};}`);
    s.fragmentShader = `varying float vShade;varying vec3 vP;uniform float time,lit;float brass,pale,star;
${GLSL_NOISE}` + s.fragmentShader
      .replace("#include <metalnessmap_fragment>", `#include <metalnessmap_fragment>
 {vec3 c=diffuseColor.rgb;float lum=dot(c,vec3(.3,.59,.11));
 brass=${limb ? "0." : "smoothstep(1.25,1.7,c.r/(c.b+.002))*smoothstep(.085,.07,abs(vP.y-.685))"};
 pale=${limb ? "smoothstep(1.16,1.42,c.r/(c.g+.002))*smoothstep(.05,.13,lum)*smoothstep(1.77,1.66,-vP.y)" : "0."};
 float cloud=noise3(vP*5.5),drift=noise3(vP*3.1+9.);
 vec3 tint=mix(vec3(1.),c/(lum+.004),.6);
 // A night sky in a puddle: indigo, with violet and teal adrift in it.
 vec3 night=mix(vec3(.0045,.004,.015),vec3(.022,.007,.040),smoothstep(.4,.85,cloud));
 night=mix(night,vec3(.003,.018,.030),smoothstep(.55,.9,drift));
 vec3 skin=night*tint*(.55+1.3*lum/(lum+.12));
 vec3 cell=floor(vP*34.),at=fract(vP*34.)-.5;float seed=hash3(cell);
 star=smoothstep(.20,.05,length(at-.55*(vec3(hash3(cell+3.),hash3(cell+7.),hash3(cell+11.))-.5)))*step(.72,seed)*(.35+.65*hash3(cell+5.));
 skin+=star*mix(vec3(.30,.42,.62),vec3(.55,.38,.60),hash3(cell+13.))*.8;
 star*=.3+.3*sin(time*2.+seed*40.)+2.2*lit;
 vec3 cup=mix(vec3(lum),c,1.35)*vec3(1.02,.86,1.08)*1.15;
 vec3 gold=c*vec3(1.55,1.22,.78)*mix(.16,2.1,smoothstep(.05,.34,lum));
 diffuseColor.rgb=mix(mix(skin,cup,pale),gold,brass);
 metalnessFactor=.92*brass;
 roughnessFactor=mix(mix(.13+.05*roughnessFactor,.36,pale),.24+.2*roughnessFactor,brass);}`)
      // The relief traced the edges of the painted highlights. Keep it for the collar and the cups.
      .replace("#include <normal_fragment_maps>", T.ShaderChunk.normal_fragment_maps.replace("mapN.xy *= normalScale;", `mapN.xy*=${limb ? "mix(.6,1.1,pale)" : "mix(.3,1.5,brass)"};`))
      .replace("#include <opaque_fragment>", `
 {float rim=1.-abs(dot(normal,normalize(vViewPosition))),wet=(1.-brass)*(1.-.7*pale);
 outgoingLight*=mix(.14,1.06,vShade);
 vec3 oil=mix(vec3(.17,.05,.20),vec3(.03,.13,.25),.5+.5*sin(vP.y*7.+rim*6.));
 outgoingLight+=(oil*(.02+.8*pow(rim,2.8))+vec3(.9,.22,.42)*lit*pow(rim,2.)*.3)*vShade*wet;
 outgoingLight+=star*vec3(.42,.46,.68)*wet*vShade+brass*vec3(.20,.105,.03)*(.35+pow(rim,2.))*vShade;
 outgoingLight+=pale*diffuseColor.rgb*(.12+.25*pow(rim,2.))*vShade;}
 #include <opaque_fragment>`);
  };
  mat.customProgramCacheKey = () => `blot-glaze:${limb}`;
  return mat;
}

const head = `uniform float lit,dipped,time,pupil;uniform vec2 lids,gaze;`;
const surface = `
 float cloud=noise3(P*5.),speck=noise3(P*37.);
 if(kind==${INK}){
  metalnessFactor=0.;
  diffuseColor.rgb=mix(vec3(.004,.004,.013),vec3(.018,.010,.040),cloud);
  // Slow rings spread from where he sits.
  h=.0016*sin(length(P.xz)*58.-time*2.6);
  roughnessFactor=.06+.06*speck;
 }
 if(kind==${LID})diffuseColor.rgb=mix(vec3(.004,.0035,.013),vec3(.018,.007,.034),cloud);
 if(kind==${EYE}){
  float a=S.x*6.2832,r=(1.-S.y)*2.75;
  vec2 e=vec2(sin(a),-cos(a))*r,look=e-gaze;
  float l=length(look);
  // A level bar of a pupil, soft at the corners.
  vec2 wave=look+vec2(0.,.34*look.x*look.x-.02);
  float bar=length(max(abs(wave)-vec2(.27+.03*pupil,.10*pupil),0.))-.125-.05*pupil;
  float iris=1.-smoothstep(.74,.80,l);
  float thread=noise3(vec3(normalize(look+1e-4)*8.,l*3.));
  // Pearl at the heart, gold toward the rim.
  vec3 moon=mix(vec3(.92,.74,.42),vec3(.56,.24,.035),smoothstep(.22,.76,l))*(.66+.5*thread);
  vec3 c=mix(vec3(.74,.50,.22)*(1.-.6*smoothstep(.8,1.2,l)),moon,iris);
  c=mix(c,vec3(.16,.06,.012),.85*(1.-smoothstep(.015,.055,abs(l-.77))));
  c=mix(vec3(.004,.003,.012),c,smoothstep(-.012,.012,bar));
  float glint=1.-smoothstep(.052,.083,length(look-vec2(-.122,.093)));
  c+=vec3(1.35,1.25,1.48)*glint;
  float shut=K.y>.5?lids.y:lids.x;
  // The lid comes down in a shallow curve, and a little comes up to meet it.
  float lid=smoothstep(-.015,.015,e.y-(1.12-2.*shut)+.16*e.x*e.x);
  lid=max(lid,smoothstep(-.015,.015,-e.y-(1.12-.42*shut)+.1*e.x*e.x));
  diffuseColor.rgb=mix(c,vec3(.014,.010,.034),lid);
  metalnessFactor=0.;glow=(1.-lid)*(.35+.65*lit);ao=max(ao,.78-.3*smoothstep(.2,1.,e.y));
  roughnessFactor=mix(.04,.14,lid);
 }
 if(kind==${BRASS}||kind==${NIB}){
  float wear=noise3(P*21.)*.6+noise3(P*67.)*.4;
  diffuseColor.rgb*=.78+.4*wear;roughnessFactor+=.2*(wear-.45);
  diffuseColor.rgb=mix(diffuseColor.rgb,vec3(.03,.026,.05),.6*smoothstep(.62,.25,ao));
  if(kind==${NIB}){
   float slit=max(inkline(P.x,.002)*(1.-step(.09,P.y)),1.-smoothstep(.008,.011,length(P.xy-vec2(0.,.09))));
   diffuseColor.rgb*=1.-.96*slit;
   float wet=dipped*(1.-smoothstep(.055,.10,P.y));
   diffuseColor.rgb=mix(diffuseColor.rgb,vec3(1.,.30,.52),wet);glow=wet*1.2;metalnessFactor*=1.-wet;
  }
 }
 if(kind==${VANE}){
  float barb=.5+.5*sin(S.y*330.+S.x*9.)*clamp(1.4-fwidth(S.y)*130.,0.,1.);
  float split=smoothstep(.93,.99,sin(S.y*31.+2.*sin(S.y*17.)))*smoothstep(.55,1.,S.x);
  if(split>.5)discard;
  vec3 rose=mix(vec3(.32,.006,.047),vec3(1.,.235,.39),smoothstep(.05,1.,S.x));
  rose=mix(rose,vec3(.045,.018,.075),smoothstep(.70,.96,S.y+.07*sin(S.x*5.)));
  diffuseColor.rgb=rose*(.68+.42*barb);h=.003*barb;
  float eyelet=length(vec2(S.x*.62,(S.y-.63)*2.6));
  diffuseColor.rgb=mix(diffuseColor.rgb,vec3(.05,.02,.09),1.-smoothstep(.27,.30,eyelet));
  diffuseColor.rgb=mix(diffuseColor.rgb,vec3(.97,.55,.18)*(.7+.4*barb),1.-smoothstep(.17,.20,eyelet));
  ao=1.;
 }
`;
const light = `
 if(kind==${INK}||kind==${LID}){
  vec3 oil=mix(vec3(.17,.045,.17),vec3(.03,.10,.24),.5+.5*sin(P.y*6.+rim*6.));
  outgoingLight+=oil*(.03+.85*pow(rim,2.8))*ao+vec3(.9,.22,.42)*lit*pow(rim,2.)*.5*ao;
 }
 if(kind==${POOL})outgoingLight=vec3(.006,.004,.020)+outgoingLight*.55+vec3(.085,.022,.10)*pow(rim,2.);
 if(kind==${BRASS}||kind==${NIB})outgoingLight+=vec3(.23,.12,.035)*(.55+pow(rim,2.))*ao;
 if(kind==${VANE})outgoingLight+=diffuseColor.rgb*.33;
`;
const glassLight = `
 // Reflections stay opaque however clear the glass is.
 float shine=max(outgoingLight.r,max(outgoingLight.g,outgoingLight.b));
 float girdle=step(.121,P.y)*step(P.y,.383);
 float angle=atan(P.x,P.z)*1.909859;
 float edge=abs(fract(angle+.5)-.5);
 float cut=abs(edge+.5*abs((P.y-.25)/.13)-.5);
 float seam=mix(inkline(edge,.018),inkline(cut,.016),girdle);
 float bevel=inkline(P.y-.097,.004)+inkline(P.y-.404,.004)+inkline(P.y-.03,.004);
 float prism=pow(abs(dot(normal,normalize(vec3(-.48,.75,.44)))),5.);
 vec3 ice=mix(vec3(.20,.31,.57),vec3(.74,.49,.78),.5+.5*sin(angle*2.6+normal.y*7.));
 outgoingLight=outgoingLight*2.7+ice*(.105+.44*rim+prism)+vec3(.66,.79,1.)*(.37*seam+.30*bevel);
 diffuseColor.a=clamp(.16+.41*pow(rim,1.8)+shine*2.1+.34*seam+.33*bevel+prism,.11,.94);
`;

export const blot = companion({
  name: "Blot",
  azimuth: 0.26,
  elevation: 0.24,
  scale: 0.94,
  pick: [0.95, 0.92, 1.02, 0.9],
  async load(base) {
    const gltf = await new GLTFLoader().loadAsync(base.replace(/\/$/, "") + MODEL);
    const octopus = template(gltf.scene);
    const geometry = sculpt(), glass = crystal(), script = blotScript(), motes = blotScriptMotes();
    return {
      dispose() {
        octopus.dispose();
        for (const g of [geometry, glass, script, motes]) g.dispose();
      },
      create() {
        const scene = new T.Group();
        const rig = blotPose();
        const spine = new T.DataTexture(rig.spine, LINKS, ARMS, T.RGBAFormat, T.FloatType);
        const u = {
          time: { value: 0 }, quake: { value: 0 }, lit: { value: 0 }, dipped: { value: 0 },
          lids: { value: rig.mood.lids }, gaze: { value: rig.mood.gaze }, pupil: { value: 0 },
          age: { value: -1 }, pixels: { value: 500 }, spine: { value: spine },
        };
        const { mat, pose } = finish({ joints: JOINTS, uniforms: u, head, surface, light, settings: { side: T.DoubleSide } });
        body(scene, geometry, mat);

        // This seat's own octopus: its own bones and materials over the shared sculpt.
        const figure = clone(octopus.root);
        const bones: T.Bone[] = [], skeletons: T.Skeleton[] = [];
        figure.traverse((part) => {
          if (!(part instanceof T.SkinnedMesh)) return;
          const limb = part.name === "Tentacles";
          part.material = glaze(part.material, limb, u);
          skeletons.push(part.skeleton);
          const poses = limb ? rig.joints : [rig.shoulders, rig.mantle];
          part.skeleton.bones.forEach((bone, i) => {
            bone.matrixAutoUpdate = false;
            bone.matrix = poses[i]!;
            bones.push(bone);
          });
        });
        scene.add(figure);

        footing(scene, spine, 48, `ivec2(2+(i%6)*3,i/6)`, "open*=1.-.9*exp(-pow(length(q)/.80,6.));");
        for (const side of [T.BackSide, T.FrontSide]) {
          const pane = finish({ joints: 1, light: glassLight, settings: { side, transparent: true, depthWrite: false } });
          body(scene, glass, pane.mat).renderOrder = side === T.BackSide ? 1 : 2;
        }
        const words = writing(scene, script, motes, u);
        return {
          scene,
          duration,
          dispose() {
            spine.dispose();
            for (const s of skeletons) s.dispose();
          },
          framing: (age) => {
            const wide = gate(age, 0.23, 0.69, 1.57, 2.65);
            return [3.3 + 0.95 * wide, 1.0 + 0.74 * wide];
          },
          draw(time, age) {
            rig.draw(time, age);
            for (const bone of bones) bone.matrixWorldNeedsUpdate = true;
            pose[MANTLE]!.copy(rig.head);
            pose[QUILL]!.copy(rig.quill);
            spine.needsUpdate = true;
            u.quake.value = rig.mood.quake;
            u.lit.value = rig.mood.lit;
            u.dipped.value = rig.mood.dipped;
            u.pupil.value = rig.mood.pupil;
            u.time.value = time;
            u.age.value = age > duration ? -1 : age;
            words.visible = u.age.value >= 0;
          },
        };
      },
    };
  },
});
