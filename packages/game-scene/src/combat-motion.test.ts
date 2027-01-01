import { expect, test } from "bun:test";
import {
  contactLift,
  recoilPose,
  springImpulse,
  strikeContactSeconds,
  strikeDelay,
  strikePose,
  strikeProfile,
  strikeSchedule,
  strikeTier,
  strikeVoices,
  strikeTotalSeconds,
  thumpOffset,
} from "./combat-motion";

const geometry = { distance: 3.2, halfAlong: 0.7 };

test("a strike lifts and coils back, swings into contact, holds, rebounds and lands home", () => {
  const profile = strikeProfile(3);
  const contact = strikeContactSeconds(profile);
  expect(strikePose(-0.1, profile, geometry)).toEqual({ along: 0, lift: 0, pitch: 0, done: false });

  const coiled = strikePose(profile.rise, profile, geometry);
  expect(coiled.along).toBeLessThan(0);
  expect(coiled.lift).toBeGreaterThan(profile.lift * 0.95);
  expect(coiled.pitch).toBeLessThan(0);

  // Mid-swing it has not yet arrived: the acceleration is back-loaded.
  const mid = strikePose(contact - profile.strike / 2, profile, geometry);
  expect(mid.along).toBeLessThan(geometry.distance * 0.4);

  const hit = strikePose(contact, profile, geometry);
  expect(hit.along).toBeCloseTo(geometry.distance);
  expect(hit.pitch).toBeCloseTo(profile.strikePitch);
  expect(hit.lift).toBeCloseTo(contactLift(profile, geometry.halfAlong));

  // Hit-stop: frozen on the contact pose.
  expect(strikePose(contact + profile.hitstop * 0.9, profile, geometry)).toEqual(hit);

  const rebound = strikePose(contact + profile.hitstop + profile.rebound, profile, geometry);
  expect(rebound.along).toBeLessThan(geometry.distance);
  expect(rebound.lift).toBeGreaterThan(hit.lift);

  const total = strikeTotalSeconds(profile);
  const landing = strikePose(total - profile.landing * 0.5, profile, geometry);
  expect(landing.along).toBe(0);
  expect(Math.abs(landing.pitch)).toBeLessThan(0.02);
  expect(strikePose(total + 0.001, profile, geometry)).toEqual({ along: 0, lift: 0, pitch: 0, done: true });
});

test("the attacker never dips through the mat", () => {
  for (const power of [1, 4, 9]) {
    const profile = strikeProfile(power);
    const total = strikeTotalSeconds(profile);
    for (let t = 0; t <= total; t += 1 / 240) {
      const pose = strikePose(t, profile, geometry);
      expect(pose.lift).toBeGreaterThanOrEqual(-1e-9);
    }
  }
});

test("bigger creatures wind up longer, hit harder and shove the defender further", () => {
  const light = strikeProfile(2);
  const medium = strikeProfile(4);
  const heavy = strikeProfile(7);
  expect([strikeTier(1), strikeTier(2), strikeTier(3), strikeTier(4), strikeTier(5), strikeTier(12)]).toEqual([
    "light", "light", "medium", "medium", "heavy", "heavy",
  ]);
  expect(strikeContactSeconds(heavy)).toBeGreaterThan(strikeContactSeconds(medium));
  expect(strikeContactSeconds(medium)).toBeGreaterThan(strikeContactSeconds(light));
  expect(heavy.lift).toBeGreaterThan(light.lift * 1.5);
  expect(heavy.hold).toBeGreaterThan(light.hold * 3);
  expect(light.hitstop).toBeGreaterThanOrEqual(0.028);
  expect(light.hitstop).toBeLessThanOrEqual(0.04);
  expect(heavy.hitstop).toBeGreaterThanOrEqual(0.055);
  expect(heavy.hitstop).toBeLessThanOrEqual(0.07);
  expect(heavy.recoilPush).toBeGreaterThan(light.recoilPush * 2.2);
  // Small hits barely nudge the camera; heavy ones land a real thump.
  expect(light.camera).toBeLessThan(0.05);
  expect(heavy.camera).toBeGreaterThan(0.25);
  // Huge creatures keep a little extra heft without running away.
  expect(strikeProfile(20).lift).toBeLessThan(heavy.lift * 1.2);
  expect(strikeProfile(Number.NaN).tier).toBe("light");
});

test("the defender jolts away, kicks its far edge up and settles exactly in its slot", () => {
  const profile = strikeProfile(6);
  expect(recoilPose(0, profile, 0.7)).toEqual({ push: 0, lift: 0, pitch: 0, done: false });
  const jolt = recoilPose(0.055, profile, 0.7);
  expect(jolt.push).toBeCloseTo(profile.recoilPush, 2);
  expect(jolt.pitch).toBeLessThan(0);
  expect(jolt.lift).toBeGreaterThan(0);
  expect(recoilPose(profile.recoilSettle, profile, 0.7)).toEqual({ push: 0, lift: 0, pitch: 0, done: true });
  const late = recoilPose(profile.recoilSettle * 0.95, profile, 0.7);
  expect(Math.abs(late.push)).toBeLessThan(profile.recoilPush * 0.05);
});

test("spring impulse peaks at its peak time and decays", () => {
  expect(springImpulse(0, 0.05, 0.5)).toBe(0);
  expect(springImpulse(0.05, 0.05, 0.5)).toBeCloseTo(1);
  expect(springImpulse(0.04, 0.05, 0.5)).toBeLessThan(1);
  expect(Math.abs(springImpulse(0.4, 0.05, 0.5))).toBeLessThan(0.05);
  expect(thumpOffset(0.032, 0.3)).toBeCloseTo(0.3);
  expect(thumpOffset(0.5, 0.3)).toBe(0);
});

test("a wave staggers attackers with a bounded delay and shares one contact clock", () => {
  expect(strikeDelay(0, 1)).toBe(0);
  expect(strikeDelay(1, 3)).toBeCloseTo(0.16);
  expect(strikeDelay(99, 100)).toBeCloseTo(0.42);

  const wave = strikeSchedule([2, 7, 3]);
  expect(wave.map((entry) => entry.launch)).toEqual([0, strikeDelay(1, 3), strikeDelay(2, 3)]);
  for (const entry of wave) {
    expect(entry.contact).toBeCloseTo(entry.launch + strikeContactSeconds(entry.profile));
    expect(entry.release).toBeCloseTo(entry.contact + entry.profile.hitstop);
  }
  // Fast mode compresses the whole timeline together.
  const fast = strikeSchedule([2, 7, 3], 0.55);
  expect(fast[1]!.contact).toBeCloseTo(wave[1]!.contact * 0.55);
});

test("dense strikes span the wave and keep the heaviest contacts", () => {
  expect(strikeVoices([], false)).toEqual([]);
  expect(strikeVoices([1, 3, 2], false)).toEqual([0, 1, 2]);
  expect(strikeVoices(Array(8).fill(1), false)).toEqual([0, null, null, 1, null, null, null, 2]);
  expect(strikeVoices([1, 8, 2, 5, 3, 7, 1, 1], false)).toEqual([null, 0, null, 1, null, 2, null, null]);
  expect(strikeVoices(Array(8).fill(1), true)).toEqual([0, null, null, null, null, null, null, 1]);
});
