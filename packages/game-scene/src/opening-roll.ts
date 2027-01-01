import * as THREE from "three";
import {
  d20Height,
  d20Landing,
  resolveDice3DSpec,
  type BuiltDice3DAssembly,
} from "./cosmetic-dice-3d";
import { buildTableDice } from "./table-dice-set";
import { d20Radius } from "./table-dice-layout";
import { flightMs, openingFlight, sampleFlight } from "./opening-flight";
import { tablePoint, type TablePose } from "./table-camera";

export type OpeningDie = { seat?: { seatId: string }; diceId: string; faces: readonly number[] };
/** Position in fractions of the stage, velocity in stage heights per second. */
export type OpeningGesture =
  | { kind: "drag"; x: number; y: number }
  | { kind: "cancel" }
  | { kind: "peer"; index: number }
  | { kind: "throw"; vx?: number; vy?: number };

export type OpeningGrip = { offset: number; y: number };

const rollMs = 1000;
const staggerMs = 40;
const tieHoldMs = 440;
// The room is already drawn under the fading loader when this clock starts.
const approachMs = 1050;
const gripHeight = 3.2;

type Die = {
  assembly: BuiltDice3DAssembly;
  transferred?: boolean;
  contact: THREE.Mesh<THREE.PlaneGeometry, THREE.MeshBasicMaterial>;
  landings: THREE.Quaternion[];
  axis: THREE.Vector3;
  offset: number;
  speed: number;
  lastPass: number;
  x: number;
  z: number;
  origin: THREE.Vector2;
  direction: THREE.Vector2;
  flight?: ReturnType<typeof openingFlight>;
  ready: boolean;
  launch: number | null;
  rest: THREE.Quaternion;
};

// The study's shadow map spans the entire table. A small ambient contact
// patch keeps the bottom facets grounded even at low shadow resolutions.
export function contactMap() {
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
  private elapsed: number | null = null;
  private panScale = 1;
  private stage = { width: 1, height: 1 };
  private fov = 24;
  private result?: TablePose;
  private readonly grip = { offset: (Math.random() - 0.5) * 0.19, y: 0.55 + Math.random() * 0.065 };
  private invite: ((grip: OpeningGrip) => void) | undefined;
  private waiting = false;
  private manual = false;
  private thrownAt: number | null = null;
  private held: { x: number; z: number } | null = null;
  private readonly flick = new THREE.Vector2();
  private railX = 0;
  private railZ = 0;
  private readonly gripRotation = new THREE.Quaternion();
  private onToss: ((contact: number, settle: number) => void) | undefined;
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
      const assembly = buildTableDice(spec);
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
      const angle = Math.random() * Math.PI * 2;
      const direction = new THREE.Vector2(Math.cos(angle), Math.sin(angle));
      const rest = d20Landing(1 + Math.floor(Math.random() * 20));
      rest.premultiply(new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(0, 1, 0), angle));
      return {
        assembly, contact, landings, axis, offset, speed, x: 0, z: 0, rest,
        origin: new THREE.Vector2((Math.random() - 0.5) * 1.8, Math.random() - 0.5),
        direction, lastPass: -1, ready: false, launch: null,
      };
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
    // Leave room for the outer dice of a two-row pod on tall screens.
    this.panScale = Math.min(1, aspect);
    const count = this.dice.length;
    const columns = count > 2 && aspect < count * 0.23 ? Math.ceil(count / 2) : count;
    const rows = Math.ceil(count / columns);
    // Duels have room for a closer read of the two top faces.
    const span = Math.max(rows > 1 ? 14.4 : count === 2 ? 9.8 : 12.2, (columns * 3.4 + 1.2) / aspect);
    const separation = Math.min(4.1, (span * aspect - 1.2) / columns);
    // A wide lens on a tall phone would otherwise see past the far edge.
    const pitch = THREE.MathUtils.degToRad(aspect < 1 && fov > 45 ? 10 : 20);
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
    this.stage = stage;
    this.fov = fov;
    this.result = pose;
    // Inset the throw rails by one projected sphere at the highest bounce.
    // The near rail also reduces available width on an oblique camera.
    const eye = distance * (count === 2 ? 1.68 : 1.38);
    const sin = Math.sin(pitch + 0.055), cos = Math.cos(pitch + 0.055);
    const apex = 4.5;
    const upper = (eye - apex * (cos + focal * sin) - Math.hypot(focal, 1)) /
      (focal * cos - sin) - z;
    const lower = (eye - Math.max(0, apex * (cos - focal * sin)) - Math.hypot(focal, 1)) /
      (focal * cos + sin) + z;
    this.railZ = Math.max(1, Math.min(4.9, upper, lower));
    const depth = eye - apex * cos - (this.railZ - z) * sin;
    this.railX = Math.max(1, Math.min(9.4, (depth - Math.hypot(across, 1)) / across));
    this.farEdge = tablePoint(pose, stage, fov, width / 2, 0).z;
    this.nearEdge = tablePoint(pose, stage, fov, width / 2, height).z;
    return pose;
  }

  get settled() {
    return this.landed;
  }

  // Fit the stopped dice above the play/draw controls. A hard bank and a
  // short drop can finish on opposite sides of the table.
  private landingView(result: TablePose, fov: number): TablePose {
    let left = Infinity, right = -Infinity, far = Infinity, near = -Infinity;
    for (const die of this.dice) {
      const p = die.flight?.at(-1);
      if (!p) return result;
      left = Math.min(left, p.x);
      right = Math.max(right, p.x);
      far = Math.min(far, p.z);
      near = Math.max(near, p.z);
    }
    const vertical = 1 / Math.tan(THREE.MathUtils.degToRad(fov / 2));
    const across = vertical * this.stage.height / this.stage.width;
    const halfDepth = (near - far) / 2;
    const pitch = result.pitch;
    const range = Math.max(result.distance,
      2 + halfDepth * Math.sin(pitch) + (right - left) * across / 2 + Math.hypot(across, 1),
      2 + (halfDepth + 1.6) * vertical * 1.55);
    return {
      ...result, x: (left + right) / 2, z: (far + near) / 2 + range * 0.23 / vertical,
      distance: range,
    };
  }

  /** Pull the eye from the far side of the room to the throw, then follow
   * the last bounce into the fitted result. Keep the actual lens fixed. */
  camera(result: TablePose, fov: number, time = this.elapsed): TablePose {
    if (this.elapsed === null || time === null) return result;
    const finalThrow = time - (this.rounds - 1) * this.stride;
    const approach = (1 - THREE.MathUtils.clamp(1 + time / approachMs, 0, 1)) ** 2;
    const follow = this.manual
      ? 1 - THREE.MathUtils.smoothstep(finalThrow, 780, flightMs)
      : 1 - THREE.MathUtils.smoothstep(finalThrow, 380, 990);
    const end = this.manual && follow < 1 ? this.landingView(result, fov) : result;
    if (!follow) return end;
    const throwDistance = THREE.MathUtils.lerp(end.distance,
      result.distance * (this.dice.length === 2 ? 1.68 : 1.38), follow);
    // Frame roughly 40 world units vertically in the establishing shot.
    // A tall viewport may already need that much space to fit all seats.
    const wide = Math.max(throwDistance, 20 / Math.tan(THREE.MathUtils.degToRad(fov / 2)));
    return {
      ...result,
      x: THREE.MathUtils.lerp(end.x, result.x, follow) - 5 * this.panScale * approach,
      z: THREE.MathUtils.lerp(end.z, result.z, follow) - 5.5 * this.panScale * approach,
      pitch: result.pitch + 0.23 * approach + 0.055 * follow,
      distance: throwDistance * (wide / throwDistance) ** approach,
    };
  }

  play(onSettled: () => void, invite?: (grip: OpeningGrip) => void, onToss?: (contact: number, settle: number) => void) {
    if (this.landed || this.callback) return;
    this.callback = onSettled;
    this.invite = invite;
    this.onToss = onToss;
    this.manual = !!invite;
  }

  // Intersect the pointer ray with the plane through the lifted die's center.
  private point(x: number, y: number, height: number) {
    const { width, height: h } = this.stage;
    const eye = this.camera(this.result!, this.fov, 0);
    const surface = tablePoint(eye, this.stage, this.fov, x * width, y * h);
    const ratio = height / (eye.distance * Math.cos(eye.pitch));
    return {
      x: THREE.MathUtils.lerp(surface.x, eye.x, ratio),
      z: THREE.MathUtils.lerp(surface.z, eye.z + eye.distance * Math.sin(eye.pitch), ratio),
    };
  }

  private origin(die: Die, index: number) {
    if (index === 0) {
      const { width, height } = this.stage;
      return this.held ?? this.point(0.5 + this.grip.offset * Math.min(1, height / width),
        this.grip.y, d20Height(die.rest) * d20Radius + 0.018);
    }
    const angle = (index - 1) / Math.max(1, this.dice.length - 2) * 3.8 - 1.9;
    return {
      x: this.dice.length === 2 ? die.origin.x * 2.3 : 3.9 * Math.sin(angle) + die.origin.x * 0.25,
      z: this.dice.length === 2 ? -1.8 + die.origin.y : -3.4 * Math.cos(angle) + die.origin.y * 0.35,
    };
  }

  input(gesture: OpeningGesture): boolean {
    if (gesture.kind === "peer") {
      const peer = this.dice[gesture.index];
      if (!this.manual || gesture.index <= 0 || !peer || peer.ready || this.landed) return false;
      peer.ready = true;
      return true;
    }
    if (!this.waiting || !this.result) return false;
    if (gesture.kind === "cancel") {
      this.held = null;
    } else if (gesture.kind === "drag") {
      const x = THREE.MathUtils.clamp(gesture.x, 0.15, 0.85);
      const y = THREE.MathUtils.clamp(gesture.y, 0.2, 0.74);
      const p = this.point(x, y, gripHeight);
      this.held = {
        x: THREE.MathUtils.clamp(p.x, -this.railX, this.railX),
        z: THREE.MathUtils.clamp(p.z, -this.railZ, this.railZ),
      };
      this.gripRotation.setFromEuler(new THREE.Euler(
        (y - this.grip.y) * 1.6 - 0.18, (x - 0.5) * 1.3, (0.5 - x) * 2.4,
      )).multiply(this.dice[0]!.rest);
    } else {
      this.waiting = false;
      this.dice[0]!.ready = true;
      this.flick.set(gesture.vx ?? 0, gesture.vy ?? 0).clampLength(0, 3.25);
      if (this.flick.length() > 0) this.dice[0]!.direction.copy(this.flick).normalize();
    }
    return true;
  }

  /** Time begins on the first visible draw, after room and shader preparation. */
  update(now: number, reducedMotion: boolean, fastMode: boolean): boolean {
    // All players must see the first bounce, even on a cold texture cache.
    if (!this.result || this.dice.some(die => die.assembly.loading)) {
      this.group.visible = false;
      this.elapsed = fastMode || reducedMotion ? null : -approachMs;
      return true;
    }
    this.group.visible = true;
    if (this.callback) this.start ??= now;
    const age = this.start === null ? 0 : now - this.start;
    const approach = fastMode || reducedMotion ? 0 : approachMs;
    if (this.invite && age >= approach) this.waiting = true;
    // Each seat owns its first toss. The last release starts the shared
    // camera follow and tie clock, even if another die has long since landed.
    if (this.manual && age >= approach) {
      for (const die of this.dice) if (die.ready) die.launch ??= now;
      if (this.dice.every(die => die.launch !== null)) this.thrownAt ??= now;
    }
    const time = !this.manual || age < approach ? age - approach :
      this.thrownAt === null ? 0 : now - this.thrownAt;
    this.elapsed = fastMode || reducedMotion ? null : time;
    const elapsed = Math.max(0, time) / (fastMode ? 0.65 : 1);
    const round = Math.min(this.rounds - 1, Math.floor(elapsed / this.stride));
    const complete = !this.manual || this.thrownAt !== null;
    let rolling = complete && !reducedMotion &&
      (round < this.rounds - 1 || (this.manual && elapsed - round * this.stride < flightMs));
    for (const [i, die] of this.dice.entries()) {
      const { assembly, landings, axis, x, z } = die;
      const mesh = assembly.d20;
      const last = landings.length - 1;
      const launched = !this.manual || die.launch !== null;
      const skip = reducedMotion && !!this.callback && complete;
      const pass = skip || this.landed ? last : Math.min(round, last);
      const manual = this.manual && !fastMode && !reducedMotion;
      const useFlight = manual && pass === 0 && this.result;
      const local = this.manual && round === 0
        ? (now - (die.launch ?? now)) / (fastMode ? 0.65 : 1)
        : elapsed - pass * this.stride - i * staggerMs;
      const t = skip || this.landed || round > last || (launched && reducedMotion && !!this.callback) ? 1 :
        THREE.MathUtils.clamp(useFlight ? local / flightMs : local * die.speed / rollMs, 0, 1);
      rolling ||= launched && t < 1;
      const target = landings[pass]!;
      let bounce: number;
      if (useFlight || (this.manual && !launched)) {
        const held = i === 0 && this.held;
        const initial = held ? this.gripRotation : die.rest;
        const liftOff = held ? gripHeight - d20Height(initial) * d20Radius - 0.018 : 0;
        if (launched && !die.flight) {
          // Clicks get a lively random toss. A held die uses the measured
          // release velocity, including a nearly stationary drop.
          const strength = held ? Math.min(52, this.flick.length() * 16) : 19 + Math.random() * 10;
          const obstacles = this.dice.filter(peer => peer !== die)
            .map(peer => peer.flight?.at(-1) ?? peer.assembly.d20.position);
          die.flight = openingFlight(
            this.origin(die, i), liftOff, initial, target,
            die.direction.x * strength, die.direction.y * strength,
            this.railX, this.railZ, obstacles,
          );
        }
        if (die.flight) {
          bounce = sampleFlight(die.flight, t * flightMs, mesh);
        } else {
          const from = this.origin(die, i);
          mesh.position.set(from.x, 0, from.z);
          mesh.quaternion.copy(initial);
          bounce = liftOff;
        }
      } else {
        // Automatic play, accessibility modes and tied rerolls keep the
        // original timing. Rerolls start where the physical toss stopped.
        const remaining = (1 - t) ** 2;
        const rest = die.flight?.at(-1);
        mesh.quaternion.copy(landings[pass - 1] ?? die.rest).slerp(target, 1 - remaining);
        this.spin.setFromAxisAngle(axis, remaining * Math.PI * (pass ? 2 : 4));
        mesh.quaternion.premultiply(this.spin);
        bounce = lift(t) / (die.speed * die.speed);
        mesh.position.set(
          (rest?.x ?? x) + axis.z * (pass ? Math.sin(Math.PI * t) : 1) * remaining,
          0, (rest?.z ?? z) - (pass ? 0 : 1.6 * remaining),
        );
      }
      mesh.position.y = d20Height(mesh.quaternion) * d20Radius + bounce + 0.018;
      die.contact.position.set(mesh.position.x, 0.017, mesh.position.z);
      die.contact.scale.setScalar(d20Radius * (1 + bounce * 0.32));
      die.contact.material.opacity = 0.82 / (1 + 4.8 * bounce);
      if (this.callback && launched && (reducedMotion || (time >= 0 && local >= 0)) && die.lastPass !== pass) {
        die.lastPass = pass;
        if (!reducedMotion) assembly.shake(20);
        if (reducedMotion) {
          this.onToss?.(0.1, 0.18);
        } else if (useFlight && die.flight) {
          // Manual throws vary with release velocity. Read the actual first bounce.
          const contact = die.flight.findIndex((point, index) => index > 0 && point.lift <= 0);
          const seconds = flightMs / 1000;
          this.onToss?.(contact < 0 ? seconds : seconds * contact / (die.flight.length - 1), seconds);
        } else {
          const seconds = rollMs * (fastMode ? 0.65 : 1) / (1000 * die.speed);
          this.onToss?.(seconds * 0.52, seconds * 0.92);
        }
      }
      assembly.animate(reducedMotion ? 0 : elapsed / 1000, mesh.quaternion);
    }
    if (!this.callback) return false;
    if (!complete) return age < approach || rolling;
    this.landed = reducedMotion || !rolling;
    return !this.landed;
  }

  afterDraw() {
    if (this.waiting && this.invite) {
      const invite = this.invite;
      this.invite = undefined;
      invite(this.grip);
    }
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

  /** Transfer ownership once, keyed by seat even when the local viewer
   * was moved to the first position for the throw. */
  takeSet(seatId: string): BuiltDice3DAssembly | undefined {
    const die = this.dice[this.scores.findIndex(score => score.seat?.seatId === seatId)];
    if (!die || die.transferred) return;
    die.transferred = true;
    die.contact.visible = false;
    return die.assembly;
  }

  dispose() {
    this.invite = undefined;
    this.waiting = false;
    this.callback = undefined;
    this.group.removeFromParent();
    for (const die of this.dice) {
      if (!die.transferred) die.assembly.dispose();
      die.contact.material.dispose();
    }
    this.patch.dispose();
    this.contactMap.dispose();
  }
}
