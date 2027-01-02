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
} as const;
