import * as T from "three";
import { V, M, X, Y, Z, rot, shift, pivot, smooth, gate } from "./companion";
import { track } from "./pet-forms";
import { bump, ouroHoop, petActions, ring, slam } from "./pet-motion";

const { duration, beats } = petActions.ouro;
const TAU = Math.PI * 2;

/** The sculpt lies straight along z: its tail tip, the root of its skull, and the height of its axis. */
export const TAIL = -1.7772,
  SKULL = 1.02,
  AXIS = 0.0833;
export const NODES = 128;
/** The way he faces at rest, how far his belly turns from that, the way his head lies in the hoop, and how far back his chest arcs. */
const FACING = -0.74,
  TWIST = 0.42,
  BITTEN = 0.35,
  LEAN = 2.14;

/**
 * At rest, from the tip of his tail to the foot of his chest, laid out as the Shop sees him.
 * The tail hooks round on the right and runs in along the front. From there he goes once
 * round: left, across behind his own chest, and back in on the right, where he turns to
 * come up through the middle of the ring. Nothing of him lies on anything else.
 */
const coil = new T.CatmullRomCurve3(
  ([
    [0.28, 0.03, 1.34], [0.4, 0.035, 1.22], [0.68, 0.06, 1.12], [0.98, 0.09, 0.95], [1.1, 0.12, 0.64], [0.93, 0.17, 0.39], [0.54, 0.2, 0.41],
    [0.08, 0.18, 0.59], [-0.4, 0.18, 0.67], [-0.82, 0.185, 0.45], [-0.95, 0.19, 0], [-0.74, 0.19, -0.42], [-0.28, 0.19, -0.64],
    [0.28, 0.19, -0.7], [0.74, 0.19, -0.55], [0.89, 0.19, -0.2], [0.6, 0.19, -0.02], [0.18, 0.19, 0.03],
  ] as const).map(([x, y, z]) => V(x, y, z).applyAxisAngle(Y, 0.3)),
  false,
  "centripetal",
);
coil.arcLengthDivisions = 1200;
/** His chest stands on the end of it in one even arc, back past upright, where the hood takes over. */
const NECK = 0.98,
  COIL = coil.getLength(),
  LENGTH = COIL + NECK,
  STEP = LENGTH / (NODES - 1);
/** How far each link runs. The tail is worn a little short and the rest long, so the cuffs fall where they show. */
const pace = (() => {
  const way = Array.from({ length: NODES }, (_, i) => (i === 0 ? 0 : 0.78 + 0.34 * smooth(0.3, 0.6, (i - 0.5) / (NODES - 1)))), sum = way.reduce((a, b) => a + b);
  return way.map((w) => (w * (NODES - 1)) / sum);
})();
/** How much of him, in links, lies behind each node. */
const gone = pace.map(((sum) => (w: number) => (sum += w))(0));
/** Model units of the rig to one unit of the sculpt, across him and along him. He is worn longer than sculpted. */
export const SIZE = 2.68;
const LONG = LENGTH / (SKULL - TAIL);
/** Biting his tail, he holds this much of it in his head and throat. */
const HOOP = (LENGTH + 1.12) / TAU;
export const along = (z: number) => (z - TAIL) / (SKULL - TAIL);
/** His radius in the rig, from tail to neck. */
export const girth = track([0, 0.018], [0.025, 0.052], [0.1, 0.092], [0.2, 0.13], [0.36, 0.176], [0.55, 0.186], [0.8, 0.18], [1, 0.178]);

const rest = (() => {
  const swing = new Float32Array(NODES), pitch = new Float32Array(NODES);
  const climb = (t: number) => LEAN * (1 - (1 - Math.min(1, t / 0.9)) ** 1.25);
  const way = V();
  let last = 0;
  for (let i = 0; i < NODES; i++) {
    const run = gone[i]! * STEP, t = (run - COIL) / NECK;
    coil.getTangentAt(Math.min(1, run / COIL), way);
    let a = Math.atan2(way.x, way.z);
    a += TAU * Math.round((last - a) / TAU);
    last = a;
    swing[i] = a;
    pitch[i] = Math.asin(way.y);
    if (t > 0) {
      const face = FACING + TAU * Math.round((a - FACING) / TAU);
      swing[i] = a + (face - a) * smooth(0, 0.5, t);
      pitch[i] = climb(t);
    }
  }
  // Ease the join, and count the turns back from the way he faces.
  const turns = TAU * Math.round((swing[NODES - 1]! - FACING) / TAU);
  const ease = (from: Float32Array) => from.map((_, i) => [0.08, 0.24, 0.36, 0.24, 0.08].reduce((sum, w, k) => sum + w * from[Math.min(NODES - 1, Math.max(0, i + k - 2))]!, 0));
  return { swing: ease(swing).map((a) => a - turns), pitch: ease(pitch) };
})();

/**
 * The head and hood are modelled straight, in units of their own, with z running on from
 * the root of the skull. A chain of joints bends them as one skin, so the crown runs
 * into the hood whichever way he holds it.
 */
export const HEAD = 3.8,
  BENDS = 12;
const ROOT = 0.03,
  CROWN = 0.425;
/** The joint that carries the skin this far along, counting parts of one. */
export const jointAt = (z: number) => T.MathUtils.clamp((z - ROOT) / (CROWN - ROOT), 0, 1) * BENDS;
const bends = (() => {
  // The bend is tightest behind the skull and dies away down the hood.
  const at = Array.from({ length: BENDS }, (_, k) => ROOT + ((k + 0.5) / BENDS) * (CROWN - ROOT));
  const weigh = (z: number) => gate(z, 0.2, 0.32, 0.37, 0.44), total = at.reduce((sum, z) => sum + weigh(z), 0);
  return at.map((z) => ({ at: V(0, 0, z), share: weigh(z) / total }));
})();
/** Where the jaw hangs from the skull. */
export const HINGE = V(0, -0.02, 0.445);

/** Bones are posed in the rig's own space, so their parents carry nothing. */
export type OuroBones = {
  /** Neck and tail, each with where it sits along him and its bind matrix. */
  readonly links: readonly { bone: T.Object3D; s: number; bind: T.Matrix4 }[];
  readonly hood: T.Object3D;
  readonly head: T.Object3D;
  readonly jaw: T.Object3D;
  /** What the modelled head hangs on: each joint from the hood to the skull, then the jaw and the tongue. */
  readonly neck: readonly T.Matrix4[];
  readonly chin: T.Matrix4;
  readonly tongue: T.Matrix4;
};
/** Points that can touch the table first, in the head's space, by the part that carries them. */
export type OuroContacts = Record<"hood" | "head" | "jaw", readonly T.Vector3[]> & { readonly neck?: readonly (readonly T.Vector3[])[] };

/** Sort the sculpt's skeleton into the parts the pose drives. */
export function ouroBones(bones: readonly T.Bone[], binds: readonly T.Matrix4[]): OuroBones {
  const named = (name: string) => {
    const bone = bones.find((b) => b.name === name);
    if (!bone) throw new Error(`Ouro has no ${name} bone`);
    return bone;
  };
  const links: { bone: T.Object3D; s: number; bind: T.Matrix4 }[] = [];
  const at = V();
  bones.forEach((bone, i) => {
    bone.matrixAutoUpdate = false;
    if (!/^(Neck1_|Tail)\d+$/.test(bone.name)) return;
    const s = along(at.setFromMatrixPosition(binds[i]!).z);
    // From his own axis at this point along him to the bone as it was bound.
    links.push({ bone, s, bind: shift(0, -AXIS, -at.z).multiply(binds[i]!) });
  });
  if (bones.length !== 43 || links.length !== 40) throw new Error("Invalid Ouro skeleton");
  return { links, hood: named("Body"), head: named("Head1"), jaw: named("Jaw1"), neck: Array.from({ length: BENDS + 1 }, M), chin: M(), tongue: M() };
}

/** Poses the sculpt's own 43 bones. spine receives a centre and a radius for every node. */
export function ouroPose(bones: OuroBones, contacts: OuroContacts, spine: Float32Array) {
  const at = Array.from({ length: NODES }, () => V()), fwd = Array.from({ length: NODES }, () => V()), up = Array.from({ length: NODES }, () => V());
  const mean = V(), want = V(), side = V(), p = V(), q = V(), home = V(0.16, 0, 0.06);
  const turned = M(), { neck, chin: jaw } = bones, skull = neck[BENDS]!, stretch = V();
  const mood = { ember: 0 };
  /** Where he is at s, as a matrix looking along him. Thickness is worn across him only. */
  function place(s: number, out: T.Matrix4) {
    const x = Math.min(1, Math.max(0, s)) * (NODES - 1), i = Math.min(NODES - 2, Math.floor(x)), f = x - i;
    const along = p.lerpVectors(fwd[i]!, fwd[i + 1]!, f).normalize();
    const over = q.lerpVectors(up[i]!, up[i + 1]!, f).addScaledVector(along, -along.dot(q)).normalize();
    side.crossVectors(over, along);
    out.makeBasis(side, over, along);
    out.setPosition(p.lerpVectors(at[i]!, at[i + 1]!, f));
    return out.scale(stretch.set(SIZE, SIZE, LONG * pace[Math.max(1, Math.round(x))]!));
  }
  function put(bone: T.Object3D, m: T.Matrix4) {
    bone.matrix.copy(m);
    bone.matrixWorldNeedsUpdate = true;
  }

  /** Set the heading of every link, then walk the chain from tail to head. */
  function thread(hoop: number, sway: (s: number) => [number, number]) {
    // All of him opens at once, like a spring let go, so no turn of him meets another.
    // He stays up until the last.
    const k = smooth(0, 1, hoop), stay = 1 - k ** 5;
    mean.set(0, 0, 0);
    p.set(0, 0, 0);
    for (let i = 0; i < NODES; i++) {
      const s = i / (NODES - 1);
      const [turn, lift] = sway(s);
      const a = T.MathUtils.lerp(rest.swing[i]!, BITTEN + (LENGTH - gone[i]! * STEP) / HOOP, k) + turn * (1 - k);
      const e = (rest.pitch[i]! + lift) * stay;
      fwd[i]!.set(Math.cos(e) * Math.sin(a), Math.sin(e), Math.cos(e) * Math.cos(a));
      up[i]!.set(-Math.sin(e) * Math.sin(a), Math.cos(e), -Math.sin(e) * Math.cos(a)).applyAxisAngle(fwd[i]!, TWIST * (1 - k) * smooth(0.84, 0.97, s));
      // Centre the ring on the bisector of adjacent links, including the tight neck bend.
      if (i > 0) p.addScaledVector(side.addVectors(fwd[i - 1]!, fwd[i]!).normalize(), STEP * pace[i]!);
      at[i]!.copy(p);
      if (i < NODES * 0.72) mean.add(p);
    }
    mean.multiplyScalar(1 / Math.ceil(NODES * 0.72));
  }
  // The coil is centred at rest and the hoop is centred as a hoop.
  thread(1, () => [0, 0]);
  const centre = V();
  for (const c of at) centre.addScaledVector(c, 1 / NODES);
  const whole = mean.clone().sub(centre);

  function draw(time: number, age: number) {
    const calm = 1 - gate(age, 0, 0.1, 3.1, duration);
    const hoop = smooth(0.1, beats.bite, age) ** 1.5 - smooth(beats.release, beats.reared, age);
    const flinch = bump(age, 0, beats.flinch, 0.26);
    const rear = bump(age, 2.95, beats.reared, 3.6);
    const beat = time % 8.6;
    const look = gate(beat, 2.1, 2.5, 3.7, 4.2) * 0.34 - gate(beat, 4.3, 4.8, 5.7, 6.3) * 0.3;
    const twitch = gate(beat, 5.8, 6.3, 7.4, 8);
    thread(hoop, (s) => {
      const neck = smooth(0.85, 0.99, s), tail = 1 - smooth(0.02, 0.15, s);
      const bow = Math.sin(Math.PI * neck);
      return [
        neck * (0.11 * Math.sin(time * 1.13 - s * 4) + look * calm) + tail * (0.1 * Math.sin(time * 0.9) + 0.26 * twitch * Math.sin(time * 6.1)),
        neck * 0.055 * Math.sin(time * 1.61 + 1 - s * 3) + bow * (0.3 * flinch + 0.2 * rear),
      ];
    });
    const blend = Math.min(1, Math.max(0, hoop));
    want.copy(home).lerp(whole, blend).sub(mean);
    // His tail swings out in front as he opens, so he draws back to make room for it.
    const ahead = -0.4 * blend * (1 - blend) - 0.04 * blend;
    const { tilt, swing, roll, lift } = ouroHoop(age);
    // Tipped about the line the coin leans on, which travels round as it wobbles.
    turned.makeRotationY(-swing).multiply(rot(X, tilt)).multiply(rot(Y, roll));
    // Wide before the bite, held round the tail, then wide again to let go.
    const gape =
      0.95 * (smooth(0.24, 0.5, age) - slam(age, 0.53, beats.bite)) + 0.3 * gate(age, beats.bite - 0.01, beats.bite + 0.02, beats.release, 2.62) +
      0.45 * bump(age, beats.release, 2.58, 2.76) + 0.62 * bump(age, 3.02, beats.reared, 3.42) + 0.05 * Math.abs(ring(age, beats.bite, 40, 12)) +
      0.1 * flinch;
    let low = Infinity;
    for (let i = 0; i < NODES; i++) {
      const c = at[i]!.add(want);
      if (tilt > 0) {
        c.applyMatrix4(turned);
        fwd[i]!.applyMatrix4(turned);
        up[i]!.applyMatrix4(turned);
      }
      c.z += ahead;
      // His cuffs stand a little proud of him.
      low = Math.min(low, c.y - 1.085 * girth(i / (NODES - 1)) * Math.sqrt(Math.max(0, 1 - fwd[i]!.y ** 2)));
    }

    // The neck carries the hood, and the head levels itself on top of it. In the hoop
    // they lie along the ring.
    const nod = 0.05 * Math.sin(time * 1.61 + 0.4) * (1 - blend) - 0.16 * flinch - 0.2 * rear;
    const tip = 0.2 * gate(beat, 6.6, 6.9, 7.7, 8.1) * calm;
    // With his chin on the mat only the top of his head can open.
    const chin = 1 - blend;
    // He goes on looking where he is going until the neck comes down.
    const poise = 1 - smooth(0, 1, hoop) ** 5;
    const level = (LEAN - 0.01) * poise + nod - gape * (0.3 + 0.42 * blend);
    const aside = (look * 0.3 * calm - 0.48) * poise;
    place(1, neck[0]!).scale(stretch.set(HEAD / SIZE, HEAD / SIZE, HEAD / (LONG * pace[NODES - 1]!)));
    bends.forEach(({ at, share }, k) =>
      neck[k + 1]!.copy(neck[k]!).multiply(
        pivot(at, rot(X, level * share).multiply(rot(Y, aside * share - (blend * HEAD * (CROWN - ROOT)) / BENDS / HOOP)).multiply(rot(Z, tip * share))),
      ),
    );
    jaw.copy(skull).multiply(pivot(HINGE, rot(X, gape * (0.3 + 0.42 * blend + 0.72 * chin ** 2))));
    // Only the head needs exact contact. The rest of him is round.
    const reach = (m: T.Matrix4, list: readonly T.Vector3[]) => {
      const e = m.elements;
      for (const c of list) low = Math.min(low, e[1]! * c.x + e[5]! * c.y + e[9]! * c.z + e[13]!);
    };
    reach(neck[0]!, contacts.hood);
    reach(skull, contacts.head);
    reach(jaw, contacts.jaw);
    contacts.neck?.forEach((list, k) => reach(neck[k]!, list));
    const settle = 0.05 * Math.abs(ring(age, beats.edge, 21, 6));
    const rise = lift + settle - low + 0.002;
    for (const c of at) c.y += rise;
    for (const m of [...neck, jaw]) m.elements[13]! += rise;

    const flicks = (t: number) => bump(t, 0, 0.15, 0.48) * (0.78 + 0.22 * Math.sin(t * 30));
    const lick = (flicks(beat - 1.1) + flicks(beat - 1.6) + flicks(beat - 5.1) + flicks(beat - 7.3)) * calm + flicks(age - 3.1) + 0.8 * flicks(age - 3.25);
    bones.tongue.copy(skull).multiply(pivot(HINGE, rot(X, 0.1 * Math.sin(time * 23) * lick))).multiply(shift(0, 0, -0.085 * (1 - Math.min(1, lick))));
    put(bones.hood, neck[0]!);
    put(bones.head, turned.copy(skull).multiply(shift(HINGE.x, HINGE.y, HINGE.z)));
    put(bones.jaw, turned.copy(jaw).multiply(shift(HINGE.x, HINGE.y, HINGE.z)));
    for (const { bone, s, bind } of bones.links) {
      // A slow breath travels up him.
      const breath = 1 + 0.02 * Math.sin(time * 1.9 - s * 5) * smooth(0.2, 0.5, s) * (1 - smooth(0.8, 0.95, s));
      place(s, turned).scale(stretch.set(breath, breath, 1));
      put(bone, turned.multiply(bind));
    }
    for (let i = 0; i < NODES; i++) {
      const c = at[i]!;
      spine.set([c.x, c.y, c.z, girth(i / (NODES - 1))], i * 4);
    }
    mood.ember = 0.14 + 0.08 * Math.sin(time * 1.5) + 0.75 * gate(age, 0.5, beats.bite, 1.5, 2.5) + 0.5 * bump(age, beats.flat - 0.01, 2.38, 2.8) + 0.3 * rear;
  }
  return { draw, mood };
}
