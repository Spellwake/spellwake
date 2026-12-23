/**
 * Lightweight coordination channel between match SFX, live match state, and
 * the client-wide music engine. Keeps `AppShell` decoupled from match routes
 * while allowing smooth SFX ducking and adaptive match tension shifts.
 */

export type MatchMusicIntensity = "calm" | "standard" | "escalation";

export type DuckEvent = {
  /** Multiplier applied to music gain at the bottom of the duck (e.g. 0.72 = -2.8 dB). */
  factor: number;
  /** How long (ms) to hold the duck before releasing back to unity. */
  holdMs: number;
  /** Release time constant (seconds) back to unity. */
  releaseSeconds: number;
};

type DuckListener = (event: DuckEvent) => void;
type IntensityListener = (intensity: MatchMusicIntensity | null) => void;

const duckListeners = new Set<DuckListener>();
const intensityListeners = new Set<IntensityListener>();
let currentIntensity: MatchMusicIntensity | null = null;

/** Briefly soften background music so a high-impact SFX or end-of-game stinger cuts cleanly. */
export function notifyMusicDuck(
  factor: number,
  holdMs = 240,
  releaseSeconds = 0.42,
): void {
  const clamped = Math.min(1, Math.max(0.15, Number.isFinite(factor) ? factor : 1));
  if (clamped >= 0.99 || duckListeners.size === 0) return;
  const event: DuckEvent = {
    factor: clamped,
    holdMs: Math.max(40, Math.min(5000, holdMs)),
    releaseSeconds: Math.max(0.08, Math.min(2.5, releaseSeconds)),
  };
  for (const listener of duckListeners) listener(event);
}

export function subscribeMusicDuck(listener: DuckListener): () => void {
  duckListeners.add(listener);
  return () => {
    duckListeners.delete(listener);
  };
}

/** Publish the active match's adaptive music tier (or `null` when leaving a table). */
export function setMatchMusicIntensity(intensity: MatchMusicIntensity | null): void {
  if (currentIntensity === intensity) return;
  currentIntensity = intensity;
  for (const listener of intensityListeners) listener(currentIntensity);
}

export function getMatchMusicIntensity(): MatchMusicIntensity | null {
  return currentIntensity;
}

export function subscribeMatchMusicIntensity(listener: IntensityListener): () => void {
  intensityListeners.add(listener);
  return () => {
    intensityListeners.delete(listener);
  };
}
