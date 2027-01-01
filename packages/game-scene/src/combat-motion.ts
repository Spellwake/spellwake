/**
 * Physical tabletop combat choreography.
 *
 * One source of truth for the strike timeline so the 3D card motion, the
 * impact light and sparks, the camera thump and the foley all land on the
 * same frame. Distances are in card widths, so the same strike reads the
 * same on a crowded or a spacious battlefield.
 */

export type StrikeTier = "light" | "medium" | "heavy";

export type StrikeProfile = {
  tier: StrikeTier;
  power: number;
  /** Lift off the mat and coil back. */
  rise: number;
  /** Coiled hang before release. Heavier creatures hold a beat longer. */
  hold: number;
  /** Accelerating swing into contact. */
  strike: number;
  /** Frozen contact so the eye registers the collision. */
  hitstop: number;
  /** Bounce off the defender. */
  rebound: number;
  /** Glide back to the slot and set down. */
  settle: number;
  /** Air-cushion flutter after landing. */
  landing: number;
  /** Peak lift, card widths. */
  lift: number;
  /** Pull back away from the target, card widths. */
  pullback: number;
  /** Nose-up coil angle, radians. */
  coilPitch: number;
  /** Nose-down angle at contact, radians. */
  strikePitch: number;
  /** Distance bounced back off the defender, card widths. */
  bounceBack: number;
  /** Height of the rebound hop, card widths. */
  bounceLift: number;
  /** Defender shove along the strike, card widths. */
  recoilPush: number;
  /** Defender tip (far edge kicks up), radians. */
  recoilPitch: number;
  /** Defender hop, card widths. */
  recoilLift: number;
  /** Seconds until the defender is back at rest. */
  recoilSettle: number;
  /** Camera thump, world units. Barely there on small hits. */
  camera: number;
  /** Impact light strength in [0, 1]. */
  flash: number;
  /** Kinetic spark count. */
  sparks: number;
};

function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

function clamp01(t: number): number {
  return t <= 0 ? 0 : t >= 1 ? 1 : t;
}

function smoothstep(edge0: number, edge1: number, x: number): number {
  const t = clamp01((x - edge0) / (edge1 - edge0));
  return t * t * (3 - 2 * t);
}

const easeOutCubic = (u: number) => 1 - (1 - u) ** 3;
const easeInOutCubic = (u: number) =>
  u < 0.5 ? 4 * u * u * u : 1 - (-2 * u + 2) ** 3 / 2;

export function strikeTier(power: number): StrikeTier {
  const p = Number.isFinite(power) ? power : 1;
  if (p >= 5) return "heavy";
  if (p >= 3) return "medium";
  return "light";
}

/**
 * Continuous weight curve. Power 1 is a brisk tap and power 7 a full slam;
 * larger creatures keep a little extra heft without growing without bound.
 */
export function strikeProfile(power: number): StrikeProfile {
  const p = Math.max(1, Number.isFinite(power) ? power : 1);
  const w = clamp01((p - 1) / 6);
  const extra = clamp01((p - 7) / 6) * 0.12;
  const heft = w + extra;
  return {
    tier: strikeTier(p),
    power: p,
    rise: lerp(0.15, 0.24, w),
    hold: lerp(0.015, 0.1, w ** 1.5) + extra * 0.25,
    strike: lerp(0.085, 0.11, w),
    hitstop: lerp(0.03, 0.068, w),
    rebound: lerp(0.11, 0.15, w),
    settle: lerp(0.27, 0.34, w),
    landing: 0.14,
    lift: lerp(0.32, 0.62, heft),
    pullback: lerp(0.1, 0.24, heft),
    coilPitch: lerp(0.2, 0.36, w),
    strikePitch: lerp(0.2, 0.3, w),
    bounceBack: lerp(0.32, 0.52, w),
    bounceLift: lerp(0.14, 0.28, w),
    recoilPush: lerp(0.07, 0.24, heft),
    recoilPitch: lerp(0.07, 0.2, heft),
    recoilLift: lerp(0.02, 0.07, heft),
    recoilSettle: lerp(0.42, 0.58, w),
    camera: lerp(0.012, 0.3, w ** 1.6) * (1 + extra),
    flash: lerp(0.35, 1, heft),
    sparks: Math.round(lerp(6, 18, w)),
  };
}

/** Seconds from launch until the attacker touches the defender. */
export function strikeContactSeconds(profile: StrikeProfile): number {
  return profile.rise + profile.hold + profile.strike;
}

/** Seconds from launch until the attacker is at rest again. */
export function strikeTotalSeconds(profile: StrikeProfile): number {
  return (
    strikeContactSeconds(profile) +
    profile.hitstop +
    profile.rebound +
    profile.settle +
    profile.landing
  );
}

/** Stagger a wave of attackers, but bound the total wait on a crowded board. */
export function strikeDelay(index: number, count: number): number {
  return index * Math.min(0.16, 0.42 / Math.max(1, count - 1));
}

/**
 * Group tightly spaced contacts across the full wave. Give each group one
 * swish and one hit on its strongest creature's actual contact frame. In a
 * tie, keep the contacts nearest the start, middle and end of the sweep.
 */
export function strikeVoices(powers: readonly number[], fastMode: boolean): (number | null)[] {
  const slots = Math.min(powers.length, fastMode ? 2 : 3);
  const voices = powers.map((): number | null => null);
  for (let slot = 0; slot < slots; slot++) {
    const first = Math.floor(slot * powers.length / slots);
    const end = Math.floor((slot + 1) * powers.length / slots);
    const center = slot * (powers.length - 1) / Math.max(1, slots - 1);
    let chosen = first;
    for (let i = first + 1; i < end; i++) {
      if (powers[i]! > powers[chosen]! ||
          (powers[i] === powers[chosen] && Math.abs(i - center) < Math.abs(chosen - center))) {
        chosen = i;
      }
    }
    voices[chosen] = slot;
  }
  return voices;
}

export type StrikeScheduleEntry = {
  index: number;
  profile: StrikeProfile;
  /** Seconds from now until launch. */
  launch: number;
  /** Seconds from now until contact; impact audio and VFX fire here. */
  contact: number;
  /** Seconds from now until the hit-stop releases and the defender reacts. */
  release: number;
};

/**
 * Launch and contact times for a wave of attackers. Both the scene and the
 * audio engine read this, so the slap is heard on the frame the card lands.
 */
export function strikeSchedule(
  powers: readonly number[],
  speedScale = 1,
): StrikeScheduleEntry[] {
  return powers.map((power, index) => {
    const profile = strikeProfile(power);
    const launch = speedScale * strikeDelay(index, powers.length);
    const contact = launch + speedScale * strikeContactSeconds(profile);
    return {
      index,
      profile,
      launch,
      contact,
      release: contact + speedScale * profile.hitstop,
    };
  });
}

export type StrikeGeometry = {
  /** Distance from the attacker's slot to its contact pose, card widths. */
  distance: number;
  /** Half of the attacker's length along the strike, card widths. */
  halfAlong: number;
};

export type StrikePose = {
  /** Travel from the slot toward the target, card widths (negative = pulled back). */
  along: number;
  /** Height above the slot, card widths. */
  lift: number;
  /** Positive dips the leading edge toward the target; negative coils it up. */
  pitch: number;
  /** Whether the strike has finished and the card is home. */
  done: boolean;
};

/** Height that keeps a tilted card's low edge on (not through) the mat. */
export function edgeClearance(halfAlong: number, pitch: number): number {
  return halfAlong * Math.abs(Math.sin(pitch));
}

/** Contact height: the leading edge comes down onto the defender's edge. */
export function contactLift(profile: StrikeProfile, halfAlong: number): number {
  return halfAlong * Math.sin(profile.strikePitch) + 0.02;
}

/** Attacker pose `seconds` after launch. */
export function strikePose(
  seconds: number,
  profile: StrikeProfile,
  geometry: StrikeGeometry,
): StrikePose {
  const { distance, halfAlong } = geometry;
  const rest: StrikePose = { along: 0, lift: 0, pitch: 0, done: seconds > 0 };
  if (seconds <= 0) return { ...rest, done: false };

  const coilBack = profile.pullback * 1.08;
  const coilLift = profile.lift * 1.04;
  const coilPitch = profile.coilPitch * 1.1;
  const hit = contactLift(profile, halfAlong);
  const hop = hit + profile.bounceLift;
  const bounced = Math.max(0, distance - profile.bounceBack);

  let t = seconds;
  // Wind-up: a decisive lift that decelerates into the coil.
  if (t < profile.rise) {
    const u = t / profile.rise;
    const e = easeOutCubic(u);
    return {
      along: -profile.pullback * e,
      lift: profile.lift * e,
      pitch: -profile.coilPitch * (1 - (1 - u) ** 2),
      done: false,
    };
  }
  t -= profile.rise;
  // Hang: the coil tightens a touch, storing the swing.
  if (t < profile.hold) {
    const h = smoothstep(0, 1, t / profile.hold);
    return {
      along: -lerp(profile.pullback, coilBack, h),
      lift: lerp(profile.lift, coilLift, h),
      pitch: -lerp(profile.coilPitch, coilPitch, h),
      done: false,
    };
  }
  t -= profile.hold;
  // Swing: accelerate along a falling arc and pitch the nose down into the hit.
  if (t < profile.strike) {
    const u = t / profile.strike;
    const e = u ** 2.4;
    return {
      along: lerp(-coilBack, distance, e),
      lift: lerp(coilLift, hit, u ** 2.2) + 0.12 * coilLift * Math.sin(Math.PI * u) * (1 - u),
      pitch: lerp(-coilPitch, profile.strikePitch, smoothstep(0.12, 1, u)),
      done: false,
    };
  }
  t -= profile.strike;
  // Hit-stop: frozen in contact.
  if (t < profile.hitstop) {
    return { along: distance, lift: hit, pitch: profile.strikePitch, done: false };
  }
  t -= profile.hitstop;
  // Rebound: kick back and up off the defender, nose flipping up.
  if (t < profile.rebound) {
    const e = easeOutCubic(t / profile.rebound);
    return {
      along: lerp(distance, bounced, e),
      lift: lerp(hit, hop, Math.sin((Math.PI / 2) * e)),
      pitch: lerp(profile.strikePitch, -0.1, e),
      done: false,
    };
  }
  t -= profile.rebound;
  // Return: glide home slightly airborne, then set down flat.
  if (t < profile.settle) {
    const u = t / profile.settle;
    const pitch = lerp(-0.1, 0, easeInOutCubic(u));
    return {
      along: lerp(bounced, 0, easeInOutCubic(u)),
      lift: Math.max(hop * (1 - smoothstep(0.3, 1, u)), edgeClearance(halfAlong, pitch)),
      pitch,
      done: false,
    };
  }
  t -= profile.settle;
  // Landing: a short damped flutter as the air under the card escapes.
  if (t < profile.landing) {
    const pitch = 0.035 * Math.exp(-t / 0.04) * Math.sin((2 * Math.PI * t) / 0.075);
    return { along: 0, lift: edgeClearance(halfAlong, pitch), pitch, done: false };
  }
  return rest;
}

/**
 * Normalised impulse response of a damped spring: 0 at t = 0, peaks at 1 at
 * `peak` seconds, then rings down according to `zeta`.
 */
export function springImpulse(t: number, peak: number, zeta: number): number {
  if (t <= 0) return 0;
  const z = Math.min(0.95, Math.max(0.05, zeta));
  const root = Math.sqrt(1 - z * z);
  const wd = Math.atan2(root, z) / peak;
  const decay = (z * wd) / root;
  const top = Math.exp(-decay * peak) * Math.sin(wd * peak);
  return (Math.exp(-decay * t) * Math.sin(wd * t)) / top;
}

export type RecoilPose = {
  /** Shove along the strike direction, card widths. */
  push: number;
  /** Height above the slot, card widths. */
  lift: number;
  /** Negative kicks the far edge up, away from the attacker. */
  pitch: number;
  done: boolean;
};

/** Defender reaction `seconds` after the hit-stop releases. */
export function recoilPose(
  seconds: number,
  profile: StrikeProfile,
  halfAlong: number,
): RecoilPose {
  if (seconds <= 0) return { push: 0, lift: 0, pitch: 0, done: false };
  if (seconds >= profile.recoilSettle) return { push: 0, lift: 0, pitch: 0, done: true };
  // Fade the residual ring so the card lands exactly in its slot.
  const fade = 1 - smoothstep(profile.recoilSettle * 0.7, profile.recoilSettle, seconds);
  const push = profile.recoilPush * springImpulse(seconds, 0.055, 0.62) * fade;
  const pitch = -profile.recoilPitch * springImpulse(seconds, 0.045, 0.36) * fade;
  const hop = profile.recoilLift * Math.max(0, springImpulse(seconds, 0.06, 0.7)) * fade;
  // Pivot on the struck edge: it stays on the mat while the far edge kicks up.
  return { push, lift: hop + edgeClearance(halfAlong, pitch), pitch, done: false };
}

/** Camera thump offset (world units) `seconds` after contact. */
export function thumpOffset(seconds: number, strength: number): number {
  if (seconds <= 0 || seconds >= 0.42) return 0;
  return strength * springImpulse(seconds, 0.032, 0.42) * (1 - smoothstep(0.3, 0.42, seconds));
}
