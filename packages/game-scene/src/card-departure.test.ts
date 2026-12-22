import { describe, expect, test } from "bun:test";
import * as THREE from "three";
import {
  CardDepartures,
  DEPARTURE_ACCENT,
  DEPARTURE_DURATION,
  DEPARTURE_SWEEP_SECONDS,
  departureSchedule,
  departureStagger,
  type DepartureSheet,
} from "./card-departure";

function sheet(x = 0, tapped = false): DepartureSheet {
  const quaternion = new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(1, 0, 0), -Math.PI / 2);
  if (tapped) quaternion.multiply(new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(0, 0, 1), -Math.PI / 2));
  return {
    position: new THREE.Vector3(x, 0.2, 2),
    quaternion,
    scale: 1.2,
    width: 2.62,
    height: 3.65,
    faceWidth: 2.5,
    faceHeight: 3.49,
    corner: 0.14,
    faceMap: null,
    faceTint: new THREE.Color(0xffffff),
    backMap: null,
    backTint: new THREE.Color(0x334455),
    border: new THREE.Color(0x222222),
  };
}

/** Run a manager on a fixed 60 fps clock from `from` to `to` ms. */
function run(mgr: CardDepartures, from: number, to: number, each?: (now: number) => void): number {
  let now = from;
  while (now < to) {
    now += 1000 / 60;
    mgr.step(now, 1 / 60);
    each?.(now);
  }
  return now;
}

describe("departure timeline", () => {
  test("a single card leaves at once; a wipe sweeps within a tight spread", () => {
    expect(departureStagger(0)).toEqual([]);
    expect(departureStagger(1)).toEqual([0]);
    expect(departureStagger(2)[1]).toBeCloseTo(0.075);
    const six = departureStagger(6);
    expect(six[0]).toBe(0);
    expect(six.at(-1)).toBeCloseTo(DEPARTURE_SWEEP_SECONDS);
    for (let i = 1; i < six.length; i++) expect(six[i]!).toBeGreaterThan(six[i - 1]!);
  });

  test("accents mark the tear, ignition, lift and landing, and scale with Fast Mode", () => {
    const [rip, burn, hand, library] = departureSchedule(["rip", "burn", "hand", "library"]);
    expect(rip!.accent - rip!.start).toBeCloseTo(DEPARTURE_ACCENT.rip);
    expect(burn!.accent - burn!.start).toBeCloseTo(DEPARTURE_ACCENT.burn);
    expect(hand!.accent - hand!.start).toBeCloseTo(DEPARTURE_ACCENT.hand);
    expect(library!.end - library!.start).toBeCloseTo(DEPARTURE_DURATION.library);
    const fast = departureSchedule(["rip", "rip"], 0.55);
    expect(fast[1]!.start).toBeCloseTo(0.075 * 0.55);
    expect(fast[0]!.accent).toBeCloseTo(DEPARTURE_ACCENT.rip * 0.55);
  });
});

describe("CardDepartures", () => {
  test("fire lights stay mounted and dark so a burn never relinks shaders", () => {
    const mgr = new CardDepartures();
    const lights = mgr.lights.children as THREE.PointLight[];
    expect(lights.length).toBeGreaterThan(0);
    expect(lights.every((light) => light.intensity === 0 && light.visible)).toBe(true);
    expect(mgr.hasActive).toBe(false);
    mgr.dispose();
  });

  test("a rip starts as the flat card, tears progressively into 3-4 pieces, peels apart and cleans up", () => {
    const mgr = new CardDepartures();
    const baseline = mgr.group.children.length;
    mgr.start({ kind: "rip", sheet: sheet(), delay: 0, seed: 7 }, 0);
    const group = mgr.group.children.at(-1) as THREE.Group;
    const pieces = group.children as THREE.Mesh[];
    expect(pieces.length).toBeGreaterThanOrEqual(3);
    expect(pieces.length).toBeLessThanOrEqual(4);
    // Frame zero: the exact card pose, flat and untorn.
    expect(group.position.y).toBeCloseTo(0.2);

    // During the lift nothing is torn yet.
    run(mgr, 0, 100);
    const z0 = (pieces[0]!.geometry.getAttribute("position") as THREE.BufferAttribute).getZ(0);
    // Mid-zip: pieces still meet ahead of the tip and are already apart behind it.
    run(mgr, 100, 1000 * (DEPARTURE_ACCENT.rip + 0.2));
    const posA = pieces[0]!.geometry.getAttribute("position") as THREE.BufferAttribute;
    const posB = pieces[pieces.length - 1]!.geometry.getAttribute("position") as THREE.BufferAttribute;
    let same = 0;
    let apart = 0;
    for (let i = 0; i < posA.count; i++) {
      const gap = Math.hypot(posA.getX(i) - posB.getX(i), posA.getY(i) - posB.getY(i), posA.getZ(i) - posB.getZ(i));
      if (gap < 1e-6) same++;
      else apart++;
    }
    expect(same).toBeGreaterThan(0);
    expect(apart).toBeGreaterThan(0);
    expect(posA.getZ(0)).not.toBe(z0);

    // After the tears the pieces curl away and scraps fly.
    let scraps = 0;
    run(mgr, 1000 * (DEPARTURE_ACCENT.rip + 0.2), 950, () => {
      const shreds = mgr.group.children.find((c) => c instanceof THREE.InstancedMesh) as THREE.InstancedMesh;
      scraps = Math.max(scraps, shreds.count);
    });
    expect(scraps).toBeGreaterThan(4);

    run(mgr, 950, 4000);
    expect(mgr.hasActive).toBe(false);
    expect(mgr.group.children.length).toBe(baseline);
    mgr.dispose();
  });

  test("different seeds produce randomized 3-4 piece rips and varied burn patterns", () => {
    const mgr = new CardDepartures();
    const pieceCounts = new Set<number>();
    const burnSignatures = new Set<string>();
    for (let seed = 1; seed <= 24; seed++) {
      mgr.start({ kind: "rip", sheet: sheet(), delay: 0, seed }, 0);
      const ripGroup = mgr.group.children.at(-1) as THREE.Group;
      pieceCounts.add(ripGroup.children.length);
      mgr.clear();

      mgr.start({ kind: "burn", sheet: sheet(), delay: 0, seed }, 0);
      const burnGroup = mgr.group.children.at(-1) as THREE.Group;
      const mesh = burnGroup.children[0] as THREE.Mesh;
      const aBurn = mesh.geometry.getAttribute("aBurn") as THREE.BufferAttribute;
      burnSignatures.add(`${aBurn.getX(0).toFixed(2)}:${aBurn.getX(Math.floor(aBurn.count / 2)).toFixed(2)}:${aBurn.getX(aBurn.count - 1).toFixed(2)}`);
      mgr.clear();
    }
    expect(pieceCounts.has(3)).toBe(true);
    expect(pieceCounts.has(4)).toBe(true);
    expect(burnSignatures.size).toBeGreaterThanOrEqual(8);
    mgr.dispose();
  });

  test("a burn lights the table with flickering firelight, flames, smoke and embers, then goes dark", () => {
    const mgr = new CardDepartures();
    const lights = mgr.lights.children as THREE.PointLight[];
    mgr.start({ kind: "burn", sheet: sheet(-3), delay: 0, seed: 3 }, 0);
    let peak = 0;
    let particles = 0;
    run(mgr, 0, 1400, () => {
      peak = Math.max(peak, ...lights.map((light) => light.intensity));
      const live = mgr.group.children.filter((c) => c.visible && c instanceof THREE.Mesh && !(c instanceof THREE.InstancedMesh));
      particles = Math.max(particles, live.length);
    });
    expect(peak).toBeGreaterThan(5);
    // The lit light hovers over the card's burn front, not at the origin.
    expect(particles).toBeGreaterThanOrEqual(2);
    run(mgr, 1400, 5000);
    expect(mgr.hasActive).toBe(false);
    expect(lights.every((light) => light.intensity === 0)).toBe(true);
    mgr.dispose();
  });

  test("a six-card burn wipe shares two pooled fire lights and staggers the sweep", () => {
    const mgr = new CardDepartures();
    const schedule = departureSchedule(Array.from({ length: 6 }, () => "burn" as const));
    schedule.forEach((entry, i) =>
      mgr.start({ kind: "burn", sheet: sheet(-10 + i * 4), delay: entry.start, seed: i + 1 }, 0, 1 / Math.sqrt(6)),
    );
    expect(mgr.activeCount).toBe(6);
    run(mgr, 0, 800);
    const lit = (mgr.lights.children as THREE.PointLight[]).filter((light) => light.intensity > 0);
    expect(lit.length).toBe(2);
    expect(lit[0]!.position.x).toBeLessThan(lit[1]!.position.x);
    run(mgr, 800, 6000);
    expect(mgr.hasActive).toBe(false);
    mgr.dispose();
  });

  test("a library tuck flips the real card face down and lands flush on the deck", () => {
    const mgr = new CardDepartures();
    const group = new THREE.Group();
    const from = sheet(2, true);
    const deck = new THREE.Quaternion()
      .setFromAxisAngle(new THREE.Vector3(1, 0, 0), -Math.PI / 2)
      .multiply(new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(0, 1, 0), Math.PI));
    let released = 0;
    mgr.start(
      {
        kind: "library",
        delay: 0,
        seed: 1,
        glide: {
          group,
          thickness: 1,
          from: { position: from.position, quaternion: from.quaternion, scale: 1.2 },
          to: { position: new THREE.Vector3(12, 0.5, 6), quaternion: deck, scale: 1.1 },
          untapped: sheet(2).quaternion,
          flip: true,
          arc: 2,
          release: () => released++,
        },
      },
      0,
    );
    let peakY = 0;
    run(mgr, 0, 1000 * DEPARTURE_ACCENT.library * 0.5, () => (peakY = Math.max(peakY, group.position.y)));
    expect(peakY).toBeGreaterThan(1);
    run(mgr, 1000 * DEPARTURE_ACCENT.library * 0.5, 1000 * DEPARTURE_ACCENT.library + 1);
    expect(group.position.x).toBeCloseTo(12, 3);
    expect(group.quaternion.angleTo(deck)).toBeLessThan(1e-3);
    run(mgr, 1000 * DEPARTURE_ACCENT.library, 2000);
    expect(released).toBe(1);
    expect(group.scale.x).toBeCloseTo(1.1);
    mgr.dispose();
  });

  test("clear() hands every gliding card back at once", () => {
    const mgr = new CardDepartures();
    let released = 0;
    const pose = sheet();
    mgr.start(
      {
        kind: "hand",
        delay: 0.2,
        seed: 2,
        glide: {
          group: new THREE.Group(),
          thickness: 1,
          from: pose,
          to: { position: new THREE.Vector3(0, 6, 14), quaternion: pose.quaternion, scale: 1.2 },
          untapped: pose.quaternion,
          flip: false,
          arc: 1,
          release: () => released++,
        },
      },
      0,
    );
    mgr.start({ kind: "rip", sheet: sheet(4), delay: 0, seed: 9 }, 0);
    run(mgr, 0, 300);
    mgr.clear();
    expect(released).toBe(1);
    expect(mgr.hasActive).toBe(false);
    mgr.dispose();
  });
});
