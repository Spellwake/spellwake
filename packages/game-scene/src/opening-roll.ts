import * as THREE from "three";
import {
  buildDice3DAssembly,
  d20Height,
  d20Landing,
  resolveDice3DSpec,
  type BuiltDice3DAssembly,
} from "./cosmetic-dice-3d";
import { tablePoint, type TablePose } from "./table-camera";

export type OpeningDie = { diceId: string; faces: readonly number[] };

const rollMs = 1000;
const staggerMs = 40;
const tieHoldMs = 440;

type Die = {
  assembly: BuiltDice3DAssembly;
  contact: THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial>;
  landings: THREE.Quaternion[];
  axis: THREE.Vector3;
  offset: number;
  speed: number;
  lastPass: number;
  x: number;
  z: number;
};

// The study's shadow map spans the entire table. A small ambient contact
// patch keeps the bottom facets grounded even at low shadow resolutions.
function contactMap() {
  const size = 64;
  const data = new Uint8Array(size * size * 4);
  for (let i = 0; i < size * size; i++) {
    const x = ((i % size) + 0.5) * 2 / size - 1;
    const y = (Math.floor(i / size) + 0.5) * 2 / size - 1;
    data[4 * i + 3] = 255 * Math.max(0, 1 - x * x - y * y) ** 2.5;
  }
  const map = new THREE.DataTexture(data, size, size);
  map.magFilter = map.minFilter = THREE.LinearFilter;
  map.needsUpdate = true;
  return map;
}

// Each arc starts and ends at table contact. Losing about half the vertical
// speed at impact gives progressively shorter flights and lower bounces.
function lift(t: number): number {
  const arc = (start: number, end: number) =>
    25 * (t - start) * (end - t);
  if (t < 0.52) return arc(0, 0.52);
  if (t < 0.78) return arc(0.52, 0.78);
  if (t < 0.92) return arc(0.78, 0.92);
  return 0;
}

/** One set of meshes, both for shader preparation and the authoritative roll. */
export class OpeningRoll {
  readonly group = new THREE.Group();
  private readonly dice: Die[];
  private readonly rounds: number;
  private readonly contactMap = contactMap();
  private readonly patch = new THREE.PlaneGeometry(2.86, 2.86);
  private readonly spin = new THREE.Quaternion();
  private readonly stride: number;
  private farEdge = 0;
  private nearEdge = 0;
  private start: number | null = null;
  private callback: (() => void) | undefined;
  private landed = false;

  constructor(private readonly scores: readonly OpeningDie[]) {
    const resolved = scores.map(({ diceId, faces }) => {
      const spec = resolveDice3DSpec(diceId);
      if (!spec || !faces.length) throw new Error("Invalid opening die or missing roll");
      const landings = faces.map((face, round) => {
        const yaw = Math.sin(face * 17 + round) * 0.1;
        return d20Landing(face).premultiply(
          new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(0, 1, 0), yaw),
        );
      });
      return { spec, landings };
    });
    this.group.name = "spellwake-opening-roll";
    this.rounds = Math.max(...scores.map(({ faces }) => faces.length));
    this.stride = rollMs + staggerMs * (scores.length - 1) + tieHoldMs;
    this.dice = resolved.map(({ spec, landings }, index) => {
      const assembly = buildDice3DAssembly(spec, {
        d20Radius: 1,
        includeD6: false,
        includeCoin: false,
        includeLights: false,
        fastTabletop: true,
      });
      const contact = new THREE.Mesh(this.patch, new THREE.MeshBasicMaterial({
        map: this.contactMap,
        transparent: true,
        depthWrite: false,
      }));
      contact.rotation.x = -Math.PI / 2;
      this.group.add(assembly.d20, contact);
      const side = index % 2 ? 1 : -1;
      const axis = new THREE.Vector3(1, side * 0.38, side * (0.21 + index * 0.05)).normalize();
      const offset = Math.sin(index * 5.2 + scores[index]!.faces[0]! * 0.7);
      const speed = 1.06 + offset * 0.06;
      return { assembly, contact, landings, axis, offset, speed, x: 0, z: 0, lastPass: -1 };
    });
  }

  matches(scores: readonly OpeningDie[]) {
    return scores.length === this.scores.length && scores.every(({ diceId, faces }, i) => {
      const previous = this.scores[i]!;
      return diceId === previous.diceId && faces.length === previous.faces.length &&
        faces.every((face, j) => face === previous.faces[j]);
    });
  }

  /** Fit the whole throw, leaving the lower third free for names and actions. */
  frame(width: number, height: number, fov: number): TablePose {
    const aspect = width / height;
    const count = this.dice.length;
    const columns = count > 2 && aspect < count * 0.23 ? Math.ceil(count / 2) : count;
    const rows = Math.ceil(count / columns);
    // Show the surrounding walnut and keep the first perspective close
    // enough to the gameplay view for a single, smooth pullback.
    const span = Math.max(rows === 1 ? 12.2 : 14.4, (columns * 3.4 + 1.2) / aspect);
    const separation = Math.min(4.1, (span * aspect - 1.2) / columns);
    const pitch = THREE.MathUtils.degToRad(20);
    const z = span * 0.055;
    const focal = 1 / Math.tan(THREE.MathUtils.degToRad(fov / 2));
    const across = focal / aspect;
    let distance = 1 + span * focal / 2;
    this.dice.forEach((die, i) => {
      const row = Math.floor(i / columns);
      const rowSize = Math.min(columns, count - row * columns);
      die.x = (i % columns - (rowSize - 1) / 2) * separation + die.offset * 0.12;
      die.z = (row - (rows - 1) / 2) * 3.55 +
        (rows > 1 ? 0.18 : 0.44) * Math.sin(i * 2.6 + 0.95) + 0.12 * die.offset;
      // Fit the complete unit sphere against the side planes even at the
      // apex of a throw on a wide-angle lens, with a little edge clearance.
      const depth = (1 + lift(0.26)) * Math.cos(pitch) +
        (die.z + 1.36 - z) * Math.sin(pitch);
      const reach = Math.abs(die.x) + Math.abs(die.axis.z);
      distance = Math.max(distance, depth + across * reach + Math.hypot(across, 1) + 0.3);
    });
    const pose = {
      x: 0,
      z,
      pitch,
      distance,
      overview: true,
    };
    const stage = { width, height };
    this.farEdge = tablePoint(pose, stage, fov, width / 2, 0).z;
    this.nearEdge = tablePoint(pose, stage, fov, width / 2, height).z;
    return pose;
  }

  get settled() {
    return this.landed;
  }

  play(onSettled: () => void) {
    if (!this.landed) this.callback = onSettled;
  }

  /** Time begins on the first visible draw, after room and shader preparation. */
  update(now: number, reducedMotion: boolean, fastMode: boolean): boolean {
    // All players must see the first bounce, even on a cold texture cache.
    if (this.dice.some(die => die.assembly.loading)) {
      this.group.visible = false;
      return true;
    }
    this.group.visible = true;
    if (this.callback) this.start ??= now;
    const elapsed = this.start === null ? 0 : (now - this.start) / (fastMode ? 0.65 : 1);
    const round = Math.min(this.rounds - 1, Math.floor(elapsed / this.stride));
    let rolling = round < this.rounds - 1;
    for (const [i, die] of this.dice.entries()) {
      const { assembly, landings, axis, x, z } = die;
      const mesh = assembly.d20;
      const last = landings.length - 1;
      const pass = reducedMotion || this.landed ? last : Math.min(round, last);
      const t = reducedMotion || this.landed || round > last ? 1 :
        THREE.MathUtils.clamp((elapsed - pass * this.stride - i * staggerMs) * die.speed / rollMs, 0, 1);
      rolling ||= t < 1;
      const remaining = (1 - t) ** 2;
      const target = landings[pass]!;
      // A tied die leaves its own previous resting face. Non-contenders
      // never change position or orientation again.
      mesh.quaternion.copy(landings[pass - 1] ?? target).slerp(target, 1 - remaining);
      this.spin.setFromAxisAngle(axis, remaining * Math.PI * (pass ? 2 : 3.4 + i * 0.1));
      mesh.quaternion.premultiply(this.spin);
      const bounce = lift(t) / (die.speed * die.speed);
      mesh.position.set(
        x + axis.z * remaining * (pass ? Math.sin(Math.PI * t) : 1),
        d20Height(mesh.quaternion) + bounce + 0.01,
        z + (pass ? 0 : (1.13 + 0.23 * die.offset) * remaining),
      );
      die.contact.position.set(mesh.position.x, 0.008, mesh.position.z);
      die.contact.scale.setScalar(1 + bounce * 0.32);
      die.contact.material.opacity = 0.82 / (1 + 4.8 * bounce);
      if (this.callback && !reducedMotion && die.lastPass !== pass) {
        die.lastPass = pass;
        assembly.shake();
      }
      assembly.animate(reducedMotion ? 0 : elapsed / 1000, mesh.quaternion);
    }
    if (!this.callback) return false;
    this.landed = reducedMotion || !rolling;
    return !this.landed;
  }

  afterDraw() {
    if (!this.landed || !this.callback) return;
    const notify = this.callback;
    this.callback = undefined;
    notify();
  }

  /** Uncover the mats from their own table edge during the camera pullback.
   * No seat's inner border can pop into the original close-up. */
  matZ(center: number, height: number, progress: number) {
    const reach = height / 2 + 0.25;
    const from = center < 0
      ? Math.min(center, this.farEdge - reach)
      : Math.max(center, this.nearEdge + reach);
    return THREE.MathUtils.lerp(from, center, THREE.MathUtils.smoothstep(progress, 0, 0.58));
  }

  recede(progress: number) {
    const scale = 1 - THREE.MathUtils.smoothstep(progress, 0.08, 0.66);
    this.group.visible = scale > 0;
    // Keep each die on its own landing point. Allow for the 0.076-high
    // neoprene backing passing under it as the seat mats arrive.
    const floor = 0.081 * THREE.MathUtils.smoothstep(progress, 0.18, 0.34);
    for (const { assembly: { d20 }, contact } of this.dice) {
      d20.scale.setScalar(scale);
      d20.position.y = floor + d20Height(d20.quaternion) * scale + 0.01;
      contact.scale.setScalar(scale);
      contact.position.y = floor + 0.008;
    }
  }

  dispose() {
    this.callback = undefined;
    this.group.removeFromParent();
    for (const die of this.dice) {
      die.assembly.dispose();
      die.contact.material.dispose();
    }
    this.patch.dispose();
    this.contactMap.dispose();
  }
}
