/** Easing shared by the companions, and the one timeline each click action follows. */
const clamp = (x: number) => Math.min(1, Math.max(0, x));
const ease = (a: number, b: number, t: number) => {
  const u = clamp((t - a) / (b - a));
  return u * u * (3 - 2 * u);
};

/** Out and back with no residue, so an action leaves and rejoins idle without a pop. */
export const bump = (t: number, from: number, top: number, to: number) =>
  ease(from, top, t) - ease(top, to, t);
/** Gathers speed all the way into contact. Anything that strikes should use this. */
export const slam = (t: number, from: number, contact: number) =>
  clamp((t - from) / (contact - from)) ** 2.6;
/** A thrown or hopping body: leaves and lands on the table at the given times. */
export const arc = (t: number, from: number, to: number) => {
  const u = clamp((t - from) / (to - from));
  return 4 * u * (1 - u);
};
/** The ring of a body that was struck at a moment, silent before it. */
export const ring = (t: number, at: number, rate: number, damping: number) =>
  t <= at ? 0 : Math.sin((t - at) * rate) * Math.exp(-(t - at) * damping);

/**
 * Seconds after the click. The rigs are keyed to these beats and sound is cut
 * to them, so retime a beat here and both stay together.
 */
export const petActions = {
  wick: {
    duration: 2.5,
    beats: { duck: 0.085, catch: 0.2, crest: 0.36, fade: 1.02, gutter: 2.08 },
  },
  cinder: {
    duration: 3.09,
    beats: { crouch: 0.16, inhale: 0.24, reared: 0.62, fire: 0.754, cutoff: 1.7, hiccup: 2.32 },
  },
  rattle: {
    duration: 3.35,
    beats: {
      wince: 0.12, letGo: 0.242, skullDrop: 0.774, skullHop: 1.038, skullRest: 1.178,
      teeter: 1.84, gather: 2.03, spark: 2.3, skullSeat: 2.86,
    },
  },
  gilt: {
    duration: 2.75,
    beats: { crouch: 0.105, lid: 0.15, gape: 0.39, lick: 0.546, chomp: 1.011, coin: 1.64, coinHop: 1.79, coinRest: 2.12 },
  },
  thistle: {
    duration: 4.25,
    beats: { lift: 0.126, poised: 0.375, stomp: 0.515, bloom: 0.824, fullRing: 1.5, wilt: 2.95, bare: 3.62 },
  },
  hollow: {
    duration: 3.4,
    beats: { swell: 0.22, fall: 0.3, gulp: 1.32, wave: 1.36, calm: 2.9 },
  },
  bracken: {
    duration: 3.6,
    beats: { gather: 0.06, charged: 0.66, flick: 0.91, burst: 1.85, crackle: 2.24 },
  },
  opal: {
    duration: 2.7,
    beats: { poke: 0, squash: 0.113, leap: 0.234, land: 0.469, squashAgain: 0.572 },
  },
  vesper: {
    duration: 3.7,
    beats: { beat: 0.13, beatAgain: 0.37, scatter: 0.52, adrift: 1.2, gather: 2, shake: 3.05 },
  },
  tock: {
    duration: 3.3,
    beats: {
      blink: 0.07, wind: 0.2, windAgain: 0.54, windLast: 0.88, coiled: 1.3,
      ring: 1.44, ringAgain: 1.74, land: 1.98, fold: 2.42, lock: 2.78,
    },
  },
  ouro: {
    duration: 3.75,
    beats: {
      flinch: 0.07, bite: 0.6, kick: 0.76, edge: 1.06, tip: 1.6, flat: 2.34, release: 2.5, reared: 3.16,
    },
  },
  blot: {
    duration: 3.75,
    beats: {
      squish: 0.09, dip: 0.44, moon: 0.74, staff: 1.2, star: 1.5, flourish: 1.78,
      lit: 2.06, melt: 2.5, plip: 2.8, plop: 2.94, plink: 3.1,
    },
  },
} as const;

/** Tock's head turns a tooth at a time, twelve to the full circle. Each tooth lands on a click. */
export const tockTeeth: readonly number[] = [
  petActions.tock.beats.wind,
  petActions.tock.beats.windAgain,
  petActions.tock.beats.windLast,
].flatMap((at) => [0, 1, 2, 3].map((tooth) => at + tooth * 0.06));

/**
 * Ouro bitten into a hoop, as a coin on the table: how far it has tipped up, how
 * far it has swung round, and how much of that it has rolled back. As a coin runs
 * down, the swing turns into a wobble that quickens until it claps flat.
 */
const SPINS = 2,
  WOBBLES = 3.5;
export function ouroHoop(t: number) {
  const { kick, edge, tip, flat } = petActions.ouro.beats;
  const up = ease(kick, edge, t),
    u = clamp((t - tip) / (flat - tip));
  const wobble = 0.5 * u + 0.5 * u ** 2.4;
  return {
    tilt: (Math.PI / 2) * up * (1 - u ** 1.45) ** 0.62,
    swing: Math.PI * 2 * (SPINS * clamp((t - kick) / (tip - kick)) + WOBBLES * wobble),
    // He goes on spinning for a moment before the wobble takes over.
    roll: Math.PI * 2 * WOBBLES * (wobble - 0.5 * u * (1 - u) ** 2),
    lift: 0.62 * arc(t, kick, edge),
  };
}
/** The moments the running-down hoop touches the table, one to each half turn of the wobble. */
export const ouroTaps: readonly number[] = (() => {
  const { tip, flat } = petActions.ouro.beats;
  const taps: number[] = [];
  const from = ouroHoop(tip).swing;
  let next = 1;
  for (let i = 0; i <= 4000; i++) {
    const t = tip + ((flat - tip) * i) / 4000;
    if ((ouroHoop(t).swing - from) / Math.PI >= next - 1e-9) {
      taps.push(t);
      next++;
    }
  }
  return taps;
})();

/** Blot's four pen strokes, each from nib down to nib up. */
export const blotStrokes = [
  [petActions.blot.beats.moon, 1.11],
  [petActions.blot.beats.staff, 1.42],
  [petActions.blot.beats.star, 1.67],
  [petActions.blot.beats.flourish, 2.02],
] as const;
/** The three drops of the melted rune that land on his head. */
export const blotDrops = [
  petActions.blot.beats.plip,
  petActions.blot.beats.plop,
  petActions.blot.beats.plink,
] as const;
