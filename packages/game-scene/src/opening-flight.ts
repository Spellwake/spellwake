import { MathUtils, Quaternion, Vector3 } from "three";

import { d20Radius } from "./table-dice-layout";

const hz = 120;
export const flightMs = 1250;
const steps = flightMs * hz / 1000;
const gravity = 44;
const restitution = 0.69;
const radius = d20Radius + 0.01;

type Point = { x: number; z: number };
type Sample = { x: number; z: number; lift: number; rotation: Quaternion };

/** Precompute a short, fixed-step flight once on release. Playback rate and
 * frame drops cannot change the path. Only the last face is prescribed. */
export function openingFlight(
  from: Point, lift: number, initial: Quaternion, landing: Quaternion,
  vx: number, vz: number, railX: number, railZ: number, obstacles: readonly Point[],
) {
  let { x, z } = from;
  const speed = Math.hypot(vx, vz);
  let vy = (lift > 0 ? 1.5 : 8) + Math.min(1, speed / 46) * 6.5;
  const axis = new Vector3();
  const turn = new Quaternion();
  const rotation = initial.clone();
  const samples: Sample[] = [{ x, z, lift, rotation: rotation.clone() }];
  for (let tick = 1; tick <= steps; tick++) {
    // A bounced d20 loses some horizontal momentum with each table hit.
    if (lift > 0 || vy > 0) {
      vy -= gravity / hz;
      lift += vy / hz;
      if (lift <= 0) {
        lift = 0;
        vy = vy < -2 ? -vy * 0.43 : 0;
        vx *= 0.67;
        vz *= 0.67;
      }
    }
    const velocity = Math.hypot(vx, vz);
    const drag = lift > 0 ? 0.998 : Math.max(0, 1 - 18 / (hz * Math.max(velocity, 0.001)));
    vx *= drag;
    vz *= drag;
    x += vx / hz;
    z += vz / hz;
    if (Math.abs(x) > railX) {
      x = Math.sign(x) * (railX - (Math.abs(x) - railX) * restitution);
      vx *= -restitution;
    }
    if (Math.abs(z) > railZ) {
      z = Math.sign(z) * (railZ - (Math.abs(z) - railZ) * restitution);
      vz *= -restitution;
    }
    // A resting die stays put, including a player who hasn't thrown yet.
    for (const other of obstacles) {
      const dx = x - other.x, dz = z - other.z;
      const distance = Math.hypot(dx, dz);
      const clearance = Math.sqrt(Math.max(0, (2 * radius) ** 2 - lift ** 2));
      if (distance >= clearance) continue;
      const nx = distance ? dx / distance : 1, nz = distance ? dz / distance : 0;
      x = MathUtils.clamp(other.x + nx * clearance, -railX, railX);
      z = MathUtils.clamp(other.z + nz * clearance, -railZ, railZ);
      const impact = Math.min(0, vx * nx + vz * nz) * (1 + restitution);
      vx -= impact * nx;
      vz -= impact * nz;
    }
    // Preserve angular momentum in flight and change the tumbling axis
    // on rebound. Ease onto the committed face over the last small bounces.
    axis.set(vz, 0.14 * velocity, -vx).normalize();
    if (velocity > 0.001) {
      turn.setFromAxisAngle(axis, (velocity + Math.abs(vy) * 0.55) / (hz * d20Radius));
      rotation.premultiply(turn);
    }
    const stop = MathUtils.smoothstep(tick / hz, 0.62 + Math.min(0.30, speed / 150), flightMs / 1000);
    samples.push({ x, z, lift, rotation: rotation.clone().slerp(landing, stop) });
  }
  return samples;
}

export function sampleFlight(samples: readonly Sample[], elapsedMs: number, mesh: {
  position: Vector3; quaternion: Quaternion;
}) {
  const frame = MathUtils.clamp(elapsedMs * hz / 1000, 0, steps);
  const index = Math.min(Math.floor(frame), steps - 1);
  const a = samples[index]!, b = samples[index + 1]!, t = frame - index;
  mesh.position.set(MathUtils.lerp(a.x, b.x, t), 0, MathUtils.lerp(a.z, b.z, t));
  mesh.quaternion.slerpQuaternions(a.rotation, b.rotation, t);
  return MathUtils.lerp(a.lift, b.lift, t);
}
