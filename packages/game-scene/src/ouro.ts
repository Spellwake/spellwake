import * as T from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { clone } from "three/examples/jsm/utils/SkeletonUtils.js";
import { V, M, Y, smooth, gate, companion } from "./companion";
import { body, finish, footing, forms, hue, type Skin } from "./pet-forms";
import { AXIS, BENDS, NODES, SIZE, SKULL, TAIL, girth, jointAt, ouroBones, ouroPose, type OuroContacts } from "./ouro-pose";
import { petActions } from "./pet-motion";
const { duration } = petActions.ouro;
const TAU = Math.PI * 2;

const MODEL = "/cosmetics/pets/ouro/model.glb?v=98734638e2c9";
type Skinned = T.SkinnedMesh<T.BufferGeometry, T.MeshStandardMaterial>;

/** A smooth path through these points, as plain numbers. Unlike a track it does not pause at each. */
function flow(...stops: (readonly [at: number, value: number])[]) {
  const slope = stops.map(([x, y], i) => {
    const [a, p] = stops[i - 1] ?? [x, y], [b, q] = stops[i + 1] ?? [x, y];
    // Never past a peak, so a width cannot overshoot.
    return i === 0 || i === stops.length - 1 || (y - p) * (q - y) <= 0 ? 0 : (q - p) / (b - a);
  });
  return (t: number) => {
    let i = 1;
    while (i < stops.length - 1 && t > stops[i]![0]) i++;
    const [a, p] = stops[i - 1]!, [b, q] = stops[i]!, w = b - a, u = T.MathUtils.clamp((t - a) / w, 0, 1), v = 1 - u;
    return p * v * v * (1 + 2 * u) + q * u * u * (3 - 2 * u) + w * u * v * (slope[i - 1]! * v - slope[i]! * u);
  };
}

/** Where his cuffs sit along him, the last one over the root of the hood, and half their width. */
const CUFFS = [0.505, 0.635, 0.765, 0.9945], HALF = 0.0068;
/**
 * The sculpt's own body, drawn out longer. Its maps are worn at their true proportions:
 * plain scales run back and forth between the cuffs, and each cuff takes the engraved band.
 */
function resheath(chain: readonly { id: number; z: number }[]) {
  const SIDES = 28, BAND = [0.5611, 0.5838] as const, SCALES = [0.7, 0.86] as const;
  const at: number[] = [], normal: number[] = [], uv: number[] = [], index: number[] = [], skin: number[] = [], share: number[] = [];
  let rings = 0;
  const ring = (s: number, r: number, u: number, slope = 0) => {
    const z = TAIL + s * (SKULL - TAIL);
    // Spread each ring over several bones, so a tight coil stays round.
    const near = chain.map(({ id, z: to }) => [id, Math.max(0, 1 - ((z - to) / 0.125) ** 2) ** 2] as const).sort((a, b) => b[1] - a[1]).slice(0, 4);
    const total = near.reduce((sum, [, w]) => sum + w, 0);
    for (let i = 0; i <= SIDES; i++) {
      const a = (i / SIDES) * TAU + Math.PI, x = Math.sin(a), y = Math.cos(a), l = Math.hypot(1, slope);
      at.push((x * r) / SIZE, AXIS + (y * r) / SIZE, z);
      normal.push(x / l, y / l, -slope / l);
      uv.push(u, i / SIDES);
      skin.push(...near.map(([id]) => id));
      share.push(...near.map(([, w]) => w / total));
    }
    // A mirrored sweep: the maps turn the other way round him.
    for (let i = 0, k = (rings++) * (SIDES + 1); rings > 1 && i < SIDES; i++, k++) index.push(k, k + 1, k - SIDES - 1, k + 1, k - SIDES, k - SIDES - 1);
  };
  let u = 0.97, way = -1, s = 0;
  const skinTo = (end: number) => {
    const from = s, steps = Math.max(2, Math.round((end - from) * 190));
    for (let i = 0; i <= steps; i++) {
      const next = from + ((end - from) * i) / steps;
      u += (way * (next - s) * 0.153) / Math.max(0.05, girth(next));
      if (u < SCALES[0]) way = 1;
      else if (u > SCALES[1] && way > 0) way = -1;
      s = next;
      ring(s, girth(s), u);
    }
  };
  for (const cuff of CUFFS) {
    skinTo(cuff - HALF);
    // A raised rim either side of the engraving.
    for (const [t, lift, slope] of [[0, 1, 0], [0, 1.075, -0.4], [0.06, 1.085, 0], [0.2, 1.08, 0.3], [0.24, 1.055, 0], [0.76, 1.055, 0], [0.8, 1.08, -0.3], [0.94, 1.085, 0], [1, 1.075, 0.4], [1, 1, 0], [1, 0.9, 1]] as const)
      ring(cuff - HALF + 2 * HALF * t, girth(cuff) * lift, BAND[0] + (BAND[1] - BAND[0]) * t, slope);
    s = cuff + HALF;
  }
  const geo = new T.BufferGeometry();
  for (const [key, list, size] of [["position", at, 3], ["normal", normal, 3], ["uv", uv, 2], ["skinWeight", share, 4]] as const)
    geo.setAttribute(key, new T.Float32BufferAttribute(list, size));
  geo.setAttribute("skinIndex", new T.Uint16BufferAttribute(skin, 4));
  geo.setIndex(index);
  geo.userData.sharedPetBake = true;
  return geo;
}

/** The modelled head and hood run from the cuff to the nose. */
const BASE = -0.018, BROW = 0.4, NOSE = 0.604;
/** Half his width; how high the top of him stands and how deep the underside hangs from his axis. */
const wide = flow([BASE, 0.043], [0, 0.048], [0.05, 0.068], [0.11, 0.108], [0.17, 0.145], [0.23, 0.167], [0.285, 0.166], [0.33, 0.142], [0.365, 0.1], [0.395, 0.0755], [0.425, 0.0685], [0.46, 0.068], [0.5, 0.0625], [0.545, 0.053], [0.585, 0.0455], [NOSE, 0.041]);
const crown = flow([BASE, 0.042], [0.005, 0.047], [0.15, 0.047], [0.33, 0.046], [0.4, 0.0525], [0.45, 0.056], [0.495, 0.0515], [0.545, 0.0395], [0.585, 0.0315], [NOSE, 0.028]);
const sole = flow([BASE, 0.042], [0.005, 0.0475], [0.2, 0.048], [0.34, 0.046], [0.42, 0.05], [0.47, 0.021], [0.52, 0.0185], [0.57, 0.02], [NOSE, 0.021]);
/** How much of him is hood at this height, and how far his nose dips. */
const flare = (z: number) => gate(z, 0, 0.1, 0.355, 0.43);
const dip = (z: number) => 0.019 * smooth(0.46, 0.61, z) + 0.004 * smooth(0.58, 0.612, z);
const blunt = (z: number, from = 0.57, to = NOSE) => Math.sqrt(Math.max(0, 1 - Math.max(0, (z - from) / (to - from)) ** 2.6));
const dent = (x: number) => Math.exp(-x * x);
const EYE = { a: 1.2, z: 0.522 } as const, NOSTRIL = { a: 1.16, z: 0.584 } as const;

/** His skin at an angle round from the top of his back, and so far along. */
function hide(a: number, z: number, out: T.Vector3) {
  const s = Math.sin(a), c = Math.cos(a), w = flare(z), end = blunt(z), W = wide(z) * end;
  const box = T.MathUtils.lerp(1, 0.86, smooth(0.38, 0.46, z));
  const x = Math.sign(s) * W * Math.abs(s) ** box;
  // Past the hinge the underside is the roof of his mouth, flat from lip to lip.
  let y = (c > 0 ? crown(z) * c ** box : -sole(z) * Math.abs(c) ** T.MathUtils.lerp(box, 0.28, smooth(0.445, 0.475, z))) * end;
  if (w > 0) {
    const q = Math.min(1, Math.abs(x) / 0.055), spine = (1 - q * q) ** 1.5, edge = Math.abs(c) ** 0.6, t = Math.abs(x) / W;
    // Two cupped wings with a column of belly plates standing proud between them.
    const wing = 0.014 - 0.046 * t ** 2.3;
    y = T.MathUtils.lerp(y, wing + (c > 0 ? 0.013 * edge + 0.026 * spine : -0.009 * edge - 0.048 * spine), w);
  }
  out.set(x, y - dip(z), z);
  const r = Math.abs(a > Math.PI ? TAU - a : a);
  if (z > 0.44) {
    const brow = 0.0095 * dent((z - EYE.z + 0.004) / 0.027) * dent((r - 0.84) / 0.19);
    const cheek = 0.004 * dent((z - 0.462) / 0.03) * dent((r - 1.5) / 0.5);
    const socket = -0.0055 * dent(Math.hypot((z - EYE.z) / 0.0165, (r - EYE.a) / 0.3));
    const nostril = -0.006 * dent(Math.hypot((z - NOSTRIL.z) / 0.0045, (r - NOSTRIL.a) / 0.13));
    const swell = brow + cheek + socket + nostril, l = Math.hypot(s / 1.1, c) || 1;
    out.x += (swell * s) / 1.1 / l;
    out.y += (swell * c) / l;
  }
  return out;
}
/** Rows of the skin run closer together over the head. */
const rowAt = (v: number) => (v < 0.5 ? BASE + (BROW - BASE) * 2 * v : BROW + (NOSE - BROW) * (2 * v - 1));
/** The front of the hood above a point, a little way off it. */
function onHood(x: number, z: number, lift: number) {
  const a = Math.PI - Math.asin(T.MathUtils.clamp(x / wide(z), -1, 1)), e = 1e-3;
  const p = hide(a, z, V()), n = hide(a + e, z, V()).sub(hide(a - e, z, V())).cross(hide(a, z + e, V()).sub(hide(a, z - e, V()))).normalize();
  if (n.y > 0) n.negate();
  return { at: p.addScaledVector(n, lift), normal: n };
}

/** The large shields of his crown, face and lips, by angle and distance along. The rest is laid in rows. */
const SHIELDS: readonly (readonly [a: number, z: number])[] = [
  [Math.PI, 0.602], [0, 0.5985], [0.62, 0.591], [1.15, 0.5985], [0.45, 0.574], [0.62, 0.553], [0, 0.528], [0.84, 0.52], [0.46, 0.482], [0.95, 0.485], [0.98, 0.558], [1.16, 0.584], [1.25, 0.5575], [1.2, 0.5345], [1.2, 0.517], [1.4, 0.492], [1.24, 0.47],
  [1.66, 0.586], [1.68, 0.571], [1.68, 0.554], [1.69, 0.536], [1.69, 0.517], [1.7, 0.497], [1.7, 0.477], [1.66, 0.457], [0, 0.452], [0.55, 0.448], [1.02, 0.45], [1.4, 0.447],
];
/** Draws his scales: how high each stands, its own shade, and how near its edge it is. */
async function scaleMap() {
  const W = 352, H = 1088, BLOCK = 8;
  const seeds: { at: T.Vector3; shade: number }[] = [];
  const seed = (at: T.Vector3) => void seeds.push({ at, shade: (Math.sin(seeds.length * 91.7) * 4375.5) % 1 });
  for (const [a, z] of SHIELDS) {
    const at = hide(a, z, V());
    seed(at);
    if (at.x > 1e-3) seed(at.clone().setX(-at.x));
  }
  const p = V(), q = V();
  for (let row = 0, z = BASE; z < 0.436; row++) {
    const size = 0.0165 - 0.002 * smooth(0.3, 0.42, z);
    let run = 0, next = row % 2 ? size / 2 : 0;
    hide(0, z, p);
    for (let i = 1; i <= 400; i++) {
      const a = (i / 400) * Math.PI;
      if (next === 0) {
        seed(p.clone());
        next = size;
      }
      hide(a, z, q);
      run += q.distanceTo(p);
      p.copy(q);
      if (run >= next) {
        seed(q.clone());
        if (q.x > 1e-3) seed(q.clone().setX(-q.x));
        next += size;
      }
    }
    z += size * 0.92;
  }
  const data = new Uint8Array(W * H * 4);
  const corners = [V(), V(), V(), V()] as const, left = V(), right = V(), middle = V();
  for (let y = 0; y < H; y += BLOCK) {
    // Let a frame through now and then. All of it at once would be felt.
    if (y % (BLOCK * 14) === 0) await new Promise((resume) => setTimeout(resume));
    for (let x = 0; x < W; x += BLOCK) {
      // The skin hardly bends within a block, so place its corners and share out the rest.
      corners.forEach((corner, k) => hide(((x + (k % 2) * BLOCK) / W) * Math.PI, rowAt((y + (k >> 1) * BLOCK) / H), corner));
      middle.addVectors(corners[0], corners[3]).multiplyScalar(0.5);
      const reach = Math.max(corners[0].distanceTo(corners[3]), corners[1].distanceTo(corners[2])) / 2;
      const far = seeds.map(({ at }) => at.distanceTo(middle)), limit = Math.min(...far) + 2 * reach + 0.02;
      const near = seeds.filter((_, i) => far[i]! < limit);
      for (let j = y; j < y + BLOCK; j++) {
        const v = (j + 0.5 - y) / BLOCK, z = rowAt((j + 0.5) / H), column = 0.0435 * Math.min(1, wide(z) / 0.056), hood = flare(z), rim = wide(z) * 0.93;
        left.lerpVectors(corners[0], corners[2], v);
        right.lerpVectors(corners[1], corners[3], v);
        for (let i = x; i < x + BLOCK; i++) {
          p.lerpVectors(left, right, (i + 0.5 - x) / BLOCK);
          const front = i >= W / 2, side = p.x / column;
          let high: number, shade: number, edge: number;
          if (front && side < 1 && z < 0.44) {
            // Broad plates down the belly, each lapping over the one behind it.
            const t = z / 0.0205 + 0.16 * side * side, f = t - Math.floor(t);
            edge = smooth(0.0001, 0.0019, Math.min(f * 0.0205, (1 - f) * 0.041, (1 - side) * column));
            high = (0.55 + 0.45 * (1 - f)) * edge;
            shade = (Math.sin(Math.floor(t) * 12.99) * 437.5) % 1;
          } else if (front && hood > 0.3 && p.x < rim) {
            // Smooth ground for the garnets to lie on.
            edge = smooth(1, 1.03, side) * smooth(0.3, 0.4, hood);
            high = 0.4 * edge;
            shade = -2;
          } else {
            let one = Infinity, own = near[0]!, off = 0.01;
            for (const seed of near) {
              const d = seed.at.distanceToSquared(p);
              if (d >= one) continue;
              one = d;
              own = seed;
            }
            // How far it is to the nearest border, whichever neighbour that is with.
            for (const seed of near)
              if (seed !== own) off = Math.min(off, (seed.at.distanceToSquared(p) - one) / (2 * own.at.distanceTo(seed.at)));
            edge = smooth(0.0001, 0.0021, off);
            high = edge * (0.62 + 0.38 * Math.sin(Math.min(1, off / 0.0085) * Math.PI * 0.5));
            shade = own.shade;
          }
          const k = (j * W + i) * 4;
          data[k] = 255 * high;
          data[k + 1] = 255 * (shade < -1 ? 0 : 0.55 + 0.45 * shade);
          data[k + 2] = 255 * edge;
          data[k + 3] = 255;
        }
      }
    }
  }
  const map = new T.DataTexture(data, W, H, T.RGBAFormat);
  map.minFilter = T.LinearMipmapLinearFilter;
  map.magFilter = T.LinearFilter;
  map.generateMipmaps = true;
  map.anisotropy = 8;
  map.needsUpdate = true;
  return map;
}

const HIDE = 1, GARNET = 2, GOLD = 3, IVORY = 4, FLESH = 5, CHIN = 6, MOUTH = 7;
/** One wing's garnets: middle, half length, half width and lean. */
const STONES: readonly (readonly [x: number, z: number, l: number, w: number, lean: number])[] = [
  [0.0765, 0.275, 0.022, 0.0135, -0.6],
  [0.1265, 0.228, 0.0285, 0.0155, 0.1],
  [0.0785, 0.184, 0.033, 0.018, 0.24],
  [0.0955, 0.117, 0.0175, 0.0108, -0.4],
  [0.0655, 0.0965, 0.0165, 0.01, 0.22],
];
/** Scrolls of gold wire: a start, a heading, a length, and how tightly and which way it curls. */
const SCROLLS: readonly (readonly [x: number, z: number, way: number, length: number, curl: number])[] = [
  [0.054, 0.045, 0.5, 0.068, -5.6], [0.057, 0.055, 0.2, 0.09, 2.3], [0.078, 0.08, 0.9, 0.046, 5.2], [0.0765, 0.122, -0.45, 0.05, -5.8],
  [0.0765, 0.122, 0.58, 0.095, -2], [0.099, 0.15, 0.75, 0.06, 5.4], [0.107, 0.185, 0.1, 0.066, -5.2], [0.104, 0.196, -0.3, 0.08, 2.4],
  [0.099, 0.25, 0.45, 0.064, 5], [0.0985, 0.25, -0.1, 0.06, -4.6], [0.088, 0.256, 3.75, 0.058, 4.6], [0.054, 0.045, 2.8, 0.044, 5.6],
  [0.1235, 0.198, 2.85, 0.05, -5], [0.071, 0.151, 3.7, 0.046, 5], [0.101, 0.1, 2.5, 0.04, -4.8], [0.141, 0.252, 0.35, 0.036, 4.6],
];
const BEADS: readonly (readonly [x: number, z: number])[] = [[0.0665, 0.134], [0.1045, 0.138], [0.0565, 0.232], [0.1365, 0.187], [0.078, 0.068], [0.057, 0.116], [0.1485, 0.222], [0.104, 0.196], [0.0985, 0.25], [0.0765, 0.122], [0.099, 0.15]];

/** His head and hood as one skin, with the jaw, garnets, gold, fangs and tongue set into it. */
function modelHead() {
  const f = forms(), p = V();
  const obsidian: Skin = { color: hue(0x17151a), rough: 0.2, kind: HIDE };
  const under: Skin = { ...obsidian, kind: CHIN };
  const garnet: Skin = { color: hue(0x36020b), rough: 0.06, metal: 0.1, kind: GARNET };
  const gold: Skin = { color: hue(0xa07a3c), rough: 0.3, metal: 0.95, kind: GOLD };
  const ivory: Skin = { color: hue(0xe4d6b8), rough: 0.25, kind: IVORY };
  const flesh: Skin = { color: hue(0x8c1020), rough: 0.35, kind: FLESH };
  const pit: Skin = { ...obsidian, color: hue(0x0d0305), rough: 0.5 };
  const mouth: Skin = { color: hue(0x1c0306), rough: 0.7, kind: MOUTH };
  f.sheet((u, v, out) => void hide(u * TAU, rowAt(Math.min(1, Math.max(0, v))), out), 88, 96,
    (at, u) => (at.z > 0.474 && at.z < NOSE - 0.014 && Math.cos(u * TAU) < -0.6 ? mouth : Math.hypot((at.z - NOSTRIL.z) / 0.0042, (Math.min(u, 1 - u) * TAU - NOSTRIL.a) / 0.12) < 1 ? pit : obsidian), { flip: true });

  // The jaw is its own piece, closed under the lip.
  const depth = flow([0.425, 0.026], [0.455, 0.0295], [0.5, 0.028], [0.56, 0.02], [0.603, 0.0135]);
  f.sheet((u, v, out) => {
    const a = u * TAU, z = T.MathUtils.lerp(0.425, NOSE - 0.005, Math.min(1, Math.max(0, v))), end = blunt(z, 0.56, NOSE - 0.0045), c = Math.cos(a), s = Math.sin(a);
    out.set(Math.sign(s) * Math.abs(s) ** 0.86 * (wide(z) - 0.0045) * end, -0.0185 - dip(z) - (c < 0 ? depth(z) * end * Math.abs(c) ** 0.8 : -0.002), z);
  }, 36, 20, (_, u) => (Math.cos(u * TAU) > 0.05 ? mouth : under), { joint: BENDS + 1, flip: true });

  for (const s of [-1, 1]) {
    // A garnet sunk under each brow.
    hide(s > 0 ? EYE.a : TAU - EYE.a, EYE.z, p);
    const out = V(s, 0.34, 0.3).normalize(), sit = M().makeRotationFromQuaternion(new T.Quaternion().setFromUnitVectors(Y, out)).setPosition(p.addScaledVector(out, -0.0008));
    f.lathe([[0.0148, -0.005], [0.0158, 0.0008], [0.0146, 0.0024], [0.0126, 0.0012]], { ...obsidian, rough: 0.16, kind: 0 }, { place: sit, sides: 28 });
    f.lathe([[0.0136, 0], [0.013, 0.0032], [0.0088, 0.0072], [0, 0.0078]], garnet, { place: sit, sides: 9, facet: true });
    f.tube([V(0.0285 * s, -0.034, 0.5775), V(0.0296 * s, -0.045, 0.5795), V(0.028 * s, -0.0595, 0.574)], (t) => 0.0032 * (1 - t) ** 0.75 + 0.0002, ivory, { joint: BENDS, sides: 10, steps: 12 });
    f.tube([V(0, -0.02, 0.45), V(0, -0.033, 0.6), V(0.001 * s, -0.036, 0.632), V(0.009 * s, -0.032, 0.657)], (t) => 0.0026 * (1 - 0.7 * t), flesh, { joint: BENDS + 2, sides: 8, steps: 20 });

    const wire = (points: readonly (readonly [number, number])[], thick: (t: number) => number, steps: number, closed = false) =>
      f.tube(points.map(([x, z]) => onHood(x * s, z, 0.0017).at), thick, gold, { sides: 5, steps, closed });
    for (const [x, z, l, w, lean] of STONES) {
      const rim = (a: number, grow = 1): [number, number] => {
        const e = l * grow * Math.cos(a), o = w * grow * Math.sin(a) * Math.abs(Math.sin(a)) ** 0.45;
        return [x + o * Math.cos(lean) + e * Math.sin(lean), z + e * Math.cos(lean) - o * Math.sin(lean)];
      };
      const middle = onHood(x * s, z, 0);
      f.sheet((u, v, to) => {
        const [grow, high] = ([[1, 0], [0.95, 0.0026], [0.56, 0.0062], [0, 0.0066]] as const)[Math.round(v * 3)]!;
        const [gx, gz] = rim(u * TAU, grow);
        to.copy(onHood(gx * s, gz, 0).at).addScaledVector(middle.normal, high);
      }, 12, 3, garnet, { facet: true, flip: s > 0 });
      wire(Array.from({ length: 20 }, (_, i) => rim((i / 20) * TAU, 1.07)), () => 0.0023, 28, true);
    }
    for (const [x0, z0, way, length, curl] of SCROLLS) {
      const points: [number, number][] = [[x0, z0]];
      for (let i = 0, x = x0, z = z0; i < 16; i++) {
        const t = (i + 0.5) / 16, a = way + curl * t ** 1.9, step = (length / 16) * (1.45 - 0.9 * t);
        x += step * Math.sin(a);
        z += step * Math.cos(a);
        points.push([x, z]);
      }
      wire(points, (t) => (0.0025 - 0.0008 * t) * (0.25 + 0.75 * smooth(0, 0.16, t)), 18);
      const [x, z] = points[16]!;
      f.ball(onHood(x * s, z, 0.0012).at, V(0.0029, 0.0029, 0.0029), gold, { sides: 6, rings: 4 });
    }
    for (const [x, z] of BEADS) f.ball(onHood(x * s, z, 0.001).at, V(0.0033, 0.0033, 0.0033), gold, { sides: 7, rings: 5 });
  }
  const geo = f.build([], 0);
  // Everything but the jaw and tongue bends with the skin under it.
  const at = geo.getAttribute("position"), props = geo.getAttribute("props"), baked = geo.getAttribute("baked");
  const reach: T.Vector3[][] = Array.from({ length: BENDS + 2 }, () => []);
  for (let i = 0; i < at.count; i++) {
    p.fromBufferAttribute(at, i);
    if (props.getZ(i) === 0) props.setZ(i, jointAt(p.z));
    // The head shades the throat, and the wings shade the hollow between them and the belly.
    const front = smooth(0.01, -0.02, p.y);
    if (p.z < 0.45) baked.setX(i, 1 - 0.75 * front * smooth(0.24, 0.37, p.z) - 0.2 * front * gate(p.z, 0.08, 0.16, 0.24, 0.3));
    const joint = Math.round(props.getZ(i));
    if (joint <= BENDS + 1) reach[joint]!.push(p.clone());
  }
  return { geo, contacts: { hood: [], head: [], jaw: extremes(reach[BENDS + 1]!), neck: reach.slice(0, BENDS + 1).map(extremes) } satisfies OuroContacts };
}
/** The few of these that can be lowest whichever way he lies. */
function extremes(points: readonly T.Vector3[]) {
  const kept = new Set<T.Vector3>(), way = V();
  for (let k = 0; points.length && k < 140; k++) {
    const y = 1 - (2 * k + 1) / 140, r = Math.sqrt(1 - y * y), a = k * 2.39996;
    way.set(r * Math.cos(a), y, r * Math.sin(a));
    let best = points[0]!;
    for (const p of points) if (p.dot(way) > best.dot(way)) best = p;
    kept.add(best);
  }
  return [...kept];
}

/** Skin between two joints lies between where each would put it. */
const headVertex = `{int j=min(int(props.z),${BENDS + 2});float f=props.z-float(j);
 mat4 bent=pose[j]*(1.-f)+pose[min(j+1,${BENDS + 2})]*f;
 transformed=(bent*vec4(position,1.)).xyz;objectNormal=mat3(bent)*vec3(normal);}`;
const headSurface = `
 relief=vec2(0.);dim=1.;
 if(kind==${MOUTH})dim=.16;
 if(kind==${HIDE}||kind==${CHIN}){
  vec2 at=vec2(1.-abs(2.*S.x-1.),S.y);if(kind==${CHIN})at=vec2(.12+.3*at.x,.18+.3*at.y);
  vec4 t=texture2D(scales,at);
  // Read the relief a pixel over each way. Differences between pixels would show as steps.
  relief=.0125*(vec2(texture2D(scales,at+dFdx(at)).r,texture2D(scales,at+dFdy(at)).r)-t.r);
  // Black glass with a breath of plum in it, and the edges of each scale worn pale.
  diffuseColor.rgb*=mix(vec3(.5,.42,.46),vec3(.72,.7,.78)+.5*t.g*vec3(1.,.86,.94),t.b);
  diffuseColor.rgb+=vec3(.05,.032,.03)*t.b*(1.-t.b)*2.;
  float ground=(1.-smoothstep(.02,.08,t.g))*t.b;
  roughnessFactor=mix(mix(.6,.15+.12*t.g,t.b),.55,ground);dim=1.-.76*ground;ao*=mix(.45,1.,t.b);
 }
 if(kind==${GARNET}){
  // Each facet looks a different way into the stone.
  float cut=fract(sin(floor(S.x*12.+.001)*12.9+floor(S.y*3.+.001)*78.2)*437.5);
  diffuseColor.rgb*=.35+1.1*cut;glow=(.15+.9*cut)*(.25+2.2*ember)+1.5*smoothstep(.86,1.,cut);}
 if(kind==${GOLD}){float wear=noise3(P*420.);diffuseColor.rgb*=.7+.5*wear;roughnessFactor+=.18*(wear-.5);}
`;
const headLight = `outgoingLight*=dim;
 if(kind==${GARNET})outgoingLight+=vec3(.1,.002,.007)*pow(1.-rim,3.)*.3;
 if(kind==${HIDE}||kind==${CHIN})outgoingLight+=(vec3(.05,.045,.1)*pow(rim,2.4)*.5+vec3(.12,.17,.25)*pow(rim,6.)*.4)*ao;`;

const shadeHead = `
 uniform sampler2D spine;
 varying float vShade,vAlong;
 /** What the rest of him and the table take from the light here. */
 float shade(vec3 p,vec3 n,float s){
  float open=1.-.72*(.5-.5*n.y)*exp(-max(0.,p.y)*2.6);
  for(int i=0;i<32;i++){
   float at=(float(i)+.5)/32.;
   if(abs(at-s)<.085)continue;
   vec4 c=texelFetch(spine,ivec2(int(at*${NODES - 1}.),0),0);vec3 d=c.xyz-p;float l=dot(d,d);
   open*=1.-min(.8,1.5*max(0.,dot(d,n))*c.w*c.w/(l*sqrt(l)+1e-4));
  }
  return max(.06,open);
 }
`;
/** The sculpt's own maps, graded for a dark table: deeper glass and warmer gold. */
function glaze(source: T.MeshStandardMaterial, uniforms: Record<string, T.IUniform>) {
  const mat = source.clone();
  mat.envMapIntensity = 1.15;
  mat.aoMapIntensity = 0.8;
  mat.onBeforeCompile = (s) => {
    Object.assign(s.uniforms, uniforms);
    s.vertexShader = shadeHead + s.vertexShader.replace("#include <skinning_vertex>", `#include <skinning_vertex>
 vAlong=(position.z-(${TAIL}))/${(SKULL - TAIL).toFixed(4)};
 vShade=shade(transformed,normalize(objectNormal),min(1.,vAlong));`);
    s.fragmentShader = "varying float vShade,vAlong;\n" + s.fragmentShader
      .replace("#include <metalnessmap_fragment>", `#include <metalnessmap_fragment>
 {vec3 c=diffuseColor.rgb;float lum=dot(c,vec3(.3,.59,.11));
 // Highlights painted into the scales fight the real ones. Hold them down.
 vec3 jet=mix(vec3(lum),c,.5)*vec3(.92,.9,1.06)*.36/(1.+5.*lum);
 diffuseColor.rgb=mix(jet,c*vec3(1.5,1.24,.86),metalnessFactor);
 roughnessFactor*=mix(.45,.8,metalnessFactor);}`)
      .replace("#include <opaque_fragment>", `
 float rim=1.-abs(dot(normal,normalize(vViewPosition)));
 outgoingLight*=mix(.16,1.06,vShade);
 // Volcanic glass: a cold sheen on the turn.
 vec3 sheen=mix(vec3(.045,.04,.11),vec3(.02,.085,.115),.5+.5*sin(vAlong*23.+rim*7.));
 outgoingLight+=(sheen*pow(rim,2.4)*.8+vec3(.12,.18,.27)*pow(rim,6.)*.7)*vShade*(1.-metalnessFactor);
 #include <opaque_fragment>`);
  };
  mat.customProgramCacheKey = () => "ouro-glaze";
  return mat;
}

/** His 43 bones and the maps of his hide are the sculpt's. Its own hood was a thin strap, so the head is modelled here. */
async function load(base: string) {
  const gltf = await new GLTFLoader().loadAsync(base.replace(/\/$/, "") + MODEL);
  const pieces: Skinned[] = [];
  gltf.scene.traverse((part) => {
    if (part instanceof T.SkinnedMesh) pieces.push(part as Skinned);
  });
  const sculpt = pieces.find(({ name }) => name === "Hide");
  if (!sculpt) throw new Error("Ouro has no Hide");
  const { skeleton, material } = sculpt;
  const chain = skeleton.bones.flatMap(({ name }, id) =>
    /^(Neck1_|Tail)\d+$/.test(name) ? [{ id, z: V().setFromMatrixPosition(skeleton.boneInverses[id]!.clone().invert()).z }] : [],
  );
  const root = skeleton.bones.find(({ name }) => name === "Body");
  if (!root) throw new Error("Ouro has no Body bone");
  const sheath = new T.SkinnedMesh(resheath(chain), material) as Skinned;
  const model = new T.Group();
  model.add(root, sheath);
  sheath.bind(skeleton, M());
  const textures = new Set<T.Texture>();
  for (const { material } of pieces)
    for (const value of Object.values(material)) if (value instanceof T.Texture) textures.add(value);
  for (const map of [material.map, material.normalMap, material.roughnessMap]) if (map) map.anisotropy = 8;
  const scales = await scaleMap(), { geo: head, contacts } = modelHead();
  return {
    create() {
      const scene = new T.Group();
      const him = clone(model);
      const skins = him.children.filter((part): part is Skinned => part instanceof T.SkinnedMesh);
      const own = skins[0]!.skeleton;
      const binds = own.boneInverses.map((inverse) => inverse.clone().invert());
      // Each bone is posed in the rig's own space, so none of them hangs from another.
      scene.add(...own.bones, ...skins);
      const data = new Float32Array(NODES * 4);
      const spine = new T.DataTexture(data, NODES, 1, T.RGBAFormat, T.FloatType);
      const ember = { value: 0 };
      for (const skin of skins) {
        skin.bind(own, M());
        skin.material = glaze(skin.material, { spine: { value: spine } });
        skin.frustumCulled = false;
      }
      const { mat, pose } = finish({ joints: BENDS + 3, uniforms: { ember, scales: { value: scales } }, head: "uniform float ember;uniform sampler2D scales;vec2 relief;float dim;", vertex: headVertex, surface: headSurface, light: headLight, settings: { envMapIntensity: 1.15 } });
      const compile = mat.onBeforeCompile;
      mat.onBeforeCompile = (shader, renderer) => {
        compile.call(mat, shader, renderer);
        shader.fragmentShader = shader.fragmentShader.replace("dFdx(h)*u+dFdy(h)*v", "relief.x*u+relief.y*v");
      };
      body(scene, head, mat);
      footing(scene, spine, 40, `ivec2(i*${NODES - 1}/39,0)`);
      const bones = ouroBones(own.bones, binds);
      const rig = ouroPose(bones, contacts, data);
      return {
        scene,
        duration,
        dispose() {
          spine.dispose();
          own.dispose();
        },
        framing: (age: number): [number, number] => {
          const wide = gate(age, 0.08, 0.4, 2.68, 3.3);
          return [3.55 + 1.5 * wide, 1.27 + 0.48 * wide];
        },
        draw(time: number, age: number) {
          rig.draw(time, age);
          ember.value = rig.mood.ember;
          [...bones.neck, bones.chin, bones.tongue].forEach((m, i) => pose[i]!.copy(m));
          spine.needsUpdate = true;
        },
      };
    },
    dispose() {
      sheath.geometry.dispose();
      head.dispose();
      scales.dispose();
      for (const piece of pieces) piece.geometry.dispose();
      for (const texture of textures) {
        texture.dispose();
        // The loader decodes into bitmaps, which hold their memory until closed.
        if (typeof ImageBitmap !== "undefined" && texture.image instanceof ImageBitmap) texture.image.close();
      }
    },
  };
}

export const ouro = companion({
  name: "Ouro",
  azimuth: 0.3,
  elevation: 0.3,
  scale: 0.84,
  pick: [1.1, 0.9, 1.24, 0.86],
  load,
});
