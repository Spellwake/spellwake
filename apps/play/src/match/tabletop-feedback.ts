/**
 * Tactile tabletop audio/VFX scaling, Spike Fast Mode, and Reduced Motion support.
 * Honors Spellwake frontend craft:
 * - Scaled audio and VFX intensity by gameplay impact (subtle -> standard -> heavy -> epic)
 * - Independent volume sliders (master, sfx, ambience)
 * - Spike Fast Mode and prefers-reduced-motion compliance
 * - Strictly finite Web Audio synthesis (<= 1.2s, zero stuck loops, no suspended leaks)
 */

export type ImpactTier = "subtle" | "standard" | "heavy" | "epic";

export type TabletopEventKind =
  | "card_draw"
  | "card_tap"
  | "land_play"
  | "spell_cast"
  | "counterspell"
  | "damage"
  | "board_wipe"
  | "mythic_enter"
  | "lethal_hit"
  | "turn_pass";

export interface TabletopAudioSettings {
  readonly masterVolume: number;
  readonly sfxVolume: number;
  readonly ambienceVolume: number;
  readonly muted: boolean;
  readonly spikeFastMode: boolean;
  readonly reducedMotion: boolean;
}

export const DEFAULT_TABLETOP_AUDIO_SETTINGS: TabletopAudioSettings = {
  masterVolume: 0.8,
  sfxVolume: 0.85,
  ambienceVolume: 0.4,
  muted: false,
  spikeFastMode: false,
  reducedMotion: false,
};

export function clampUnit(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(1, value));
}

export function normalizeAudioSettings(
  input: Partial<TabletopAudioSettings>,
  prefersReducedMotion = false,
): TabletopAudioSettings {
  return {
    masterVolume: clampUnit(
      input.masterVolume ?? DEFAULT_TABLETOP_AUDIO_SETTINGS.masterVolume,
    ),
    sfxVolume: clampUnit(
      input.sfxVolume ?? DEFAULT_TABLETOP_AUDIO_SETTINGS.sfxVolume,
    ),
    ambienceVolume: clampUnit(
      input.ambienceVolume ?? DEFAULT_TABLETOP_AUDIO_SETTINGS.ambienceVolume,
    ),
    muted: Boolean(input.muted),
    spikeFastMode: Boolean(input.spikeFastMode),
    reducedMotion:
      input.reducedMotion !== undefined
        ? Boolean(input.reducedMotion)
        : prefersReducedMotion,
  };
}

export function classifyImpactTier(
  kind: TabletopEventKind,
  magnitude = 1,
): ImpactTier {
  switch (kind) {
    case "card_draw":
    case "card_tap":
    case "turn_pass":
      return "subtle";
    case "land_play":
    case "spell_cast":
      return magnitude >= 6 ? "heavy" : "standard";
    case "counterspell":
      return "heavy";
    case "damage":
      if (magnitude >= 8) return "epic";
      if (magnitude >= 4) return "heavy";
      if (magnitude >= 1) return "standard";
      return "subtle";
    case "board_wipe":
    case "mythic_enter":
    case "lethal_hit":
      return "epic";
  }
}

export interface FeedbackPlan {
  readonly tier: ImpactTier;
  readonly durationMs: number;
  readonly gain: number;
  readonly frequencyHz: number;
  readonly endFrequencyHz: number;
  readonly cameraShakePx: number;
  readonly particleBudget: number;
}

/** Max animation pacing budget on the client so it never approaches the 4s server grace cap. */
export const MAX_CLIENT_VFX_MS = 1200;

export function buildFeedbackPlan(
  kind: TabletopEventKind,
  settings: TabletopAudioSettings,
  magnitude = 1,
): FeedbackPlan {
  const tier = classifyImpactTier(kind, magnitude);
  const effectiveGain = settings.muted
    ? 0
    : clampUnit(settings.masterVolume) * clampUnit(settings.sfxVolume);

  const baseByTier: Record<
    ImpactTier,
    {
      durationMs: number;
      freq: number;
      endFreq: number;
      gainScale: number;
      shake: number;
      particles: number;
    }
  > = {
    subtle: { durationMs: 90, freq: 520, endFreq: 420, gainScale: 0.25, shake: 0, particles: 0 },
    standard: { durationMs: 180, freq: 340, endFreq: 210, gainScale: 0.45, shake: 2, particles: 8 },
    heavy: { durationMs: 360, freq: 210, endFreq: 95, gainScale: 0.75, shake: 6, particles: 20 },
    epic: { durationMs: 650, freq: 150, endFreq: 55, gainScale: 1.0, shake: 12, particles: 36 },
  };

  const base = baseByTier[tier];
  const speedScale = settings.reducedMotion
    ? 0
    : settings.spikeFastMode
      ? 0.35
      : 1;

  return {
    tier,
    durationMs: Math.min(MAX_CLIENT_VFX_MS, Math.round(base.durationMs * speedScale)),
    gain: Number((effectiveGain * base.gainScale).toFixed(4)),
    frequencyHz: base.freq,
    endFrequencyHz: base.endFreq,
    cameraShakePx: settings.reducedMotion
      ? 0
      : settings.spikeFastMode
        ? Math.round(base.shake * 0.4)
        : base.shake,
    particleBudget: settings.reducedMotion
      ? 0
      : settings.spikeFastMode
        ? Math.round(base.particles * 0.5)
        : base.particles,
  };
}

/**
 * Plays a short, bounded Web Audio synthesized cue. Only schedules on a running
 * AudioContext and disconnects cleanly within <= 1.2s so oscillators never leak
 * or produce stuck audio loops.
 */
export function playTabletopAudioCue(
  audioContext: AudioContext | null,
  plan: FeedbackPlan,
): boolean {
  if (!audioContext || audioContext.state !== "running") return false;
  if (!Number.isFinite(plan.gain) || plan.gain <= 0) return false;
  const safeGain = Math.min(1, plan.gain);
  const startFreq =
    Number.isFinite(plan.frequencyHz) && plan.frequencyHz > 0
      ? Math.max(20, plan.frequencyHz)
      : 220;
  const endFreq =
    Number.isFinite(plan.endFrequencyHz) && plan.endFrequencyHz > 0
      ? Math.max(20, plan.endFrequencyHz)
      : startFreq;

  const rawDurationMs =
    Number.isFinite(plan.durationMs) && plan.durationMs > 0
      ? plan.durationMs
      : 80;
  const durationSec = Math.max(0.05, Math.min(1.2, rawDurationMs / 1000));
  const now = audioContext.currentTime;
  const attackEnd = now + Math.min(0.012, durationSec * 0.25);

  const osc = audioContext.createOscillator();
  const amp = audioContext.createGain();
  const cleanup = (): void => {
    osc.onended = null;
    try {
      osc.disconnect();
    } catch {
      // Ignore already disconnected node.
    }
    try {
      amp.disconnect();
    } catch {
      // Ignore already disconnected node.
    }
  };

  try {
    osc.type = plan.tier === "epic" || plan.tier === "heavy" ? "triangle" : "sine";
    osc.frequency.setValueAtTime(startFreq, now);
    osc.frequency.exponentialRampToValueAtTime(endFreq, now + durationSec);

    amp.gain.setValueAtTime(0.0001, now);
    amp.gain.linearRampToValueAtTime(safeGain, attackEnd);
    amp.gain.exponentialRampToValueAtTime(0.0001, now + durationSec);

    osc.connect(amp);
    amp.connect(audioContext.destination);
    osc.onended = cleanup;
    osc.start(now);
    osc.stop(now + durationSec);
    return true;
  } catch {
    cleanup();
    return false;
  }
}
