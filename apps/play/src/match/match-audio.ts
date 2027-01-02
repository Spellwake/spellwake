/** Match cues share the table's audio bus and the player's effects setting. */
import type { MatchOutcomeSound } from "./match-events";
import {
  departureSchedule,
  strikeTier,
  type BoardWipeVariant,
  type DepartureKind,
  type DepartureTiming,
  type LifecycleAudioCue,
  type VfxImpactTier,
} from "@spellwake/game-scene";
import { notifyMusicDuck } from "../audio/audio-ducking";
import burn1Url from "./audio/card-burn-1.wav";
import burn2Url from "./audio/card-burn-2.wav";
import rip1Url from "./audio/card-rip-1.wav";
import rip2Url from "./audio/card-rip-2.wav";
import tuckUrl from "./audio/card-tuck.wav";
import strikeHeavy1Url from "./audio/combat-strike-heavy-1.wav";
import strikeHeavy2Url from "./audio/combat-strike-heavy-2.wav";
import strikeLight1Url from "./audio/combat-strike-light-1.wav";
import strikeLight2Url from "./audio/combat-strike-light-2.wav";
import strikeMedium1Url from "./audio/combat-strike-medium-1.wav";
import strikeMedium2Url from "./audio/combat-strike-medium-2.wav";
import swishUrl from "./audio/combat-swish.wav";
import damageHitUrl from "./audio/damage-hit.wav";
import drawWavUrl from "./audio/draw.wav";
import shuffleWavUrl from "./audio/shuffle.wav";
import spellCastUrl from "./audio/spell-cast.wav";

export type MatchSoundCue =
  | (Extract<LifecycleAudioCue, { kind: "card-motion" }> & { delay?: number })
  | { kind: "shuffle"; delay?: number }
  | { kind: "draw"; delay?: number; quieter?: boolean; batchIndex?: number; batchSize?: number }
  | { kind: "draw-settle"; delay?: number; batchIndex?: number }
  | { kind: "play"; tier?: VfxImpactTier; isLand?: boolean; quieter?: boolean; batchIndex?: number; batchSize?: number; delay?: number }
  | { kind: "tap"; isMana?: boolean; quieter?: boolean; batchIndex?: number; batchSize?: number; delay?: number }
  | { kind: "untap"; quieter?: boolean; batchIndex?: number; batchSize?: number; delay?: number }
  | { kind: "cast-release"; quieter?: boolean; delay?: number }
  | { kind: "spell-cast"; isAbility?: boolean; colorHex?: number; delay?: number }
  | { kind: "stack-resolve"; delay?: number }
  | { kind: "counterspell"; delay?: number }
  | { kind: "attack-declare"; delay?: number }
  | { kind: "block-declare"; delay?: number }
  | { kind: "combat-swish"; power?: number; index?: number; delay?: number }
  | {
      kind: "combat-strike";
      power?: number;
      /** Seconds until contact (the hit-stop frame), not until launch. */
      delay?: number;
      /** Position in the attack wave; varies take, pitch and level. */
      index?: number;
      /** Unblocked strike into the defending player's seat. */
      seat?: boolean;
      /** When true, omits the pre-contact swish (already fired on `leave`). */
      impactOnly?: boolean;
    }
  | { kind: "combat-return"; delay?: number }
  | { kind: "pile-expand"; delay?: number }
  | { kind: "pile-collapse"; delay?: number }
  | { kind: "inspect-enter"; delay?: number }
  | { kind: "inspect-return"; delay?: number }
  | { kind: "damage-hit"; amount?: number; delay?: number }
  | { kind: "counter-change"; delay?: number }
  | { kind: "life-gain"; amount?: number; delay?: number }
  | ({ kind: "card-destroy"; tier?: VfxImpactTier; batchIndex?: number; batchSize?: number } & DepartureCueTiming)
  | ({ kind: "card-exile"; tier?: VfxImpactTier; batchIndex?: number; batchSize?: number } & DepartureCueTiming)
  | ({ kind: "card-bounce"; batchIndex?: number; batchSize?: number } & DepartureCueTiming)
  | ({ kind: "card-tuck"; batchIndex?: number; batchSize?: number } & DepartureCueTiming)
  | ({ kind: "board-wipe"; variant: BoardWipeVariant; departureKind?: DepartureKind; batchIndex?: number; batchSize?: number } & DepartureCueTiming)
  | { kind: "turn-start"; isViewer: boolean; delay?: number }
  | {
      kind: "dice-roll" | "coin-flip";
      delay?: number;
      /** Seconds after release, supplied by the animation when available. */
      contact?: number;
      settle?: number;
    }
  /** A tabletop pet stirring under a tap. */
  | { kind: "pet-react"; petId?: string; delay?: number }
  | { kind: "game-end"; outcome: MatchOutcomeSound; delay?: number };

/**
 * Timing shared with the scene's departures. Pass the scene's own timeline
 * (`playDepartures`) when available; otherwise `count` cards follow the
 * standard sweep.
 */
export type DepartureCueTiming = {
  delay?: number;
  count?: number;
  departures?: readonly DepartureTiming[];
};

export interface MatchAudioEngine {
  setVolume(volume: number): void;
  play(cue: MatchSoundCue): void;
  close(): void;
}

export type MatchSampleId =
  | "draw"
  | "slide"
  | "untap"
  | "ability"
  | "play"
  | "tap"
  | "shuffle"
  | "strike-light-1"
  | "strike-light-2"
  | "strike-medium-1"
  | "strike-medium-2"
  | "strike-heavy-1"
  | "strike-heavy-2"
  | "swish"
  | "rip-1"
  | "rip-2"
  | "burn-1"
  | "burn-2"
  | "bounce"
  | "tuck"
  | "spell-cast"
  | "stack-resolve"
  | "counterspell"
  | "attack-declare"
  | "damage-hit"
  | "life-gain"
  | "turn-start"
  | `${"dice" | "coin"}-${"release" | "contact" | "settle"}`
  | "pet-wick"
  | "pet-cinder"
  | "pet-rattle"
  | "pet-gilt"
  | "pet-thistle"
  | "pet-hollow"
  | "pet-bracken"
  | "pet-opal"
  | "pet-vesper"
  | "pet-tock"
  | "pet-ouro"
  | "pet-blot"
  | "match-draw"
  | "no-result"
  | "victory"
  | "defeat";

const effectsRoot = (import.meta.env.BASE_URL ?? "/") + "effects/match/";

export const MATCH_SAMPLE_URLS: Record<MatchSampleId, string> = {
  "draw": effectsRoot + "card-draw.wav",
  "play": effectsRoot + "card-place.wav",
  "tap": effectsRoot + "tap.wav",
  "untap": effectsRoot + "untap.wav",
  "bounce": effectsRoot + "card-bounce.wav",
  "spell-cast": effectsRoot + "spell-cast.wav",
  "stack-resolve": effectsRoot + "stack-resolve.wav",
  "counterspell": effectsRoot + "counterspell.wav",
  "attack-declare": effectsRoot + "attack-declare.wav",
  "life-gain": effectsRoot + "life-gain.wav",
  "turn-start": effectsRoot + "turn-start.wav",
  "victory": effectsRoot + "victory.wav",
  "defeat": effectsRoot + "defeat.wav",
  "match-draw": effectsRoot + "draw.wav",
  "no-result": effectsRoot + "no-result.wav",
  "dice-release": effectsRoot + "dice-release.wav",
  "dice-contact": effectsRoot + "dice-contact.wav",
  "dice-settle": effectsRoot + "dice-settle.wav",
  "coin-release": effectsRoot + "coin-release.wav",
  "coin-contact": effectsRoot + "coin-contact.wav",
  "coin-settle": effectsRoot + "coin-settle.wav",
  "pet-wick": effectsRoot + "pet-wick.wav",
  "pet-cinder": effectsRoot + "pet-cinder.wav",
  "pet-rattle": effectsRoot + "pet-rattle.wav",
  "pet-gilt": effectsRoot + "pet-gilt.wav",
  "pet-thistle": effectsRoot + "pet-thistle.wav",
  "pet-hollow": effectsRoot + "pet-hollow.wav",
  "pet-bracken": effectsRoot + "pet-bracken.wav",
  "pet-opal": effectsRoot + "pet-opal.wav",
  "pet-vesper": effectsRoot + "pet-vesper.wav",
  "pet-tock": effectsRoot + "pet-tock.wav",
  "pet-ouro": effectsRoot + "pet-ouro.wav",
  "pet-blot": effectsRoot + "pet-blot.wav",
  slide: drawWavUrl,
  ability: spellCastUrl,
  shuffle: shuffleWavUrl,
  "strike-light-1": strikeLight1Url,
  "strike-light-2": strikeLight2Url,
  "strike-medium-1": strikeMedium1Url,
  "strike-medium-2": strikeMedium2Url,
  "strike-heavy-1": strikeHeavy1Url,
  "strike-heavy-2": strikeHeavy2Url,
  swish: swishUrl,
  "rip-1": rip1Url,
  "rip-2": rip2Url,
  "burn-1": burn1Url,
  "burn-2": burn2Url,
  tuck: tuckUrl,
  "damage-hit": damageHitUrl,
};

// The match WAVs are pre-mixed. Only the legacy foley and tuned replacements need per-sample trim.
const SAMPLE_GAIN: Partial<Record<MatchSampleId, number>> = {
  "stack-resolve": 0.118,
  "pet-wick": 0.176,
  "pet-cinder": 0.141,
  "pet-rattle": 0.342,
  "pet-gilt": 0.358,
  "pet-thistle": 0.268,
  "pet-hollow": 0.156,
  "pet-bracken": 0.2,
  "pet-opal": 0.193,
  "pet-vesper": 0.157,
  "pet-tock": 0.18,
  "pet-ouro": 0.417,
  "pet-blot": 0.205,
  slide: 0.6,
  ability: 0.52,
  shuffle: 0.56,
  "strike-light-1": 0.58,
  "strike-light-2": 0.58,
  "strike-medium-1": 0.62,
  "strike-medium-2": 0.62,
  "strike-heavy-1": 0.66,
  "strike-heavy-2": 0.66,
  swish: 0.36,
  "rip-1": 0.54,
  "rip-2": 0.54,
  "burn-1": 0.52,
  "burn-2": 0.52,
  tuck: 0.54,
  "damage-hit": 0.6,
};

const PET_SAMPLE_BY_ID: Readonly<Record<string, MatchSampleId>> = {
  "e0000007-0001-4000-8000-000000000001": "pet-wick",
  "e0000007-0002-4000-8000-000000000001": "pet-cinder",
  "e0000007-0003-4000-8000-000000000001": "pet-rattle",
  "e0000007-0004-4000-8000-000000000001": "pet-gilt",
  "e0000007-0005-4000-8000-000000000001": "pet-thistle",
  "e0000007-0006-4000-8000-000000000001": "pet-hollow",
  "e0000007-0007-4000-8000-000000000001": "pet-bracken",
  "e0000007-0008-4000-8000-000000000001": "pet-opal",
  "e0000007-0009-4000-8000-000000000001": "pet-vesper",
  "e0000007-000a-4000-8000-000000000001": "pet-tock",
  "e0000007-000b-4000-8000-000000000001": "pet-ouro",
  "e0000007-000c-4000-8000-000000000001": "pet-blot",
  wick: "pet-wick",
  cinder: "pet-cinder",
  rattle: "pet-rattle",
  gilt: "pet-gilt",
  thistle: "pet-thistle",
  hollow: "pet-hollow",
  bracken: "pet-bracken",
  opal: "pet-opal",
  vesper: "pet-vesper",
  tock: "pet-tock",
  ouro: "pet-ouro",
  blot: "pet-blot",
};

/** The swish file peaks this long after it starts, so it rushes into contact. */
export const SWISH_LEAD_SECONDS = 0.141;
/** The rip files open on the tear's first bite; the main rip peaks mid-zip. */
export const RIP_LEAD_SECONDS = 0;
/** The burn files open on the ignition flare. */
export const BURN_LEAD_SECONDS = 0.003;
/** The bounce file opens on the card leaving the felt. */
export const BOUNCE_LEAD_SECONDS = 0.004;
/** The tuck file flicks over, then sets down on the deck this far in. */
export const TUCK_LAND_SECONDS = 0.3;

const DEPARTURE_LEAD: Record<DepartureKind, number> = {
  rip: RIP_LEAD_SECONDS,
  burn: BURN_LEAD_SECONDS,
  hand: BOUNCE_LEAD_SECONDS,
  library: TUCK_LAND_SECONDS,
};
const MAX_DEPARTURE_VOICES = 6;

/** One scheduled sample playback. */
export type MatchVoice = {
  sample: MatchSampleId;
  /** Seconds from the cue until the sample starts. */
  delay: number;
  gain: number;
  rate: number;
};

const COOLDOWN_MS: Partial<Record<MatchSoundCue["kind"], number>> = {
  shuffle: 460,
  draw: 55,
  play: 55,
  tap: 18,
  untap: 18,
  "spell-cast": 95,
  "stack-resolve": 100,
  "damage-hit": 95,
  "life-gain": 140,
  "turn-start": 260,
  "attack-declare": 150,
  "block-declare": 150,
  "combat-return": 160,
  "pile-expand": 160,
  "pile-collapse": 160,
  "inspect-enter": 130,
  "inspect-return": 130,
  "dice-roll": 220,
  "coin-flip": 180,
  "pet-react": 320,
};

/**
 * Translate a `LifecycleAudioCue` emitted by `MovementLifecycleFxCoordinator`
 * directly into a `MatchSoundCue` for `MatchAudioEngine`.
 */
export function lifecycleCueToMatchSoundCue(cue: LifecycleAudioCue): MatchSoundCue {
  switch (cue.kind) {
    case "card-motion":
      return cue;
    case "dice-roll":
    case "coin-flip":
      return cue;
    case "draw":
      return {
        kind: "draw",
        quieter: !cue.isViewer,
        batchIndex: cue.batchIndex,
        batchSize: cue.batchSize,
        delay: cue.delaySec,
      };
    case "draw-settle":
      return {
        kind: "draw-settle",
        batchIndex: cue.batchIndex,
        delay: cue.delaySec,
      };
    case "play":
      return {
        kind: "play",
        isLand: cue.isLand,
        tier: cue.tier,
        quieter: !cue.isViewer,
        batchIndex: cue.batchIndex,
        batchSize: cue.batchSize,
      };
    case "tap":
      return {
        kind: "tap",
        isMana: cue.isMana,
        quieter: cue.quieter,
        batchIndex: cue.batchIndex,
        batchSize: cue.batchSize,
        delay: cue.delaySec,
      };
    case "untap":
      return {
        kind: "untap",
        quieter: cue.quieter,
        batchIndex: cue.batchIndex,
        batchSize: cue.batchSize,
        delay: cue.delaySec,
      };
    case "cast-release":
      return { kind: "cast-release", quieter: !cue.isViewer };
    case "spell-cast":
      return {
        kind: "spell-cast",
        isAbility: cue.isAbility,
        ...(cue.colorHex !== undefined ? { colorHex: cue.colorHex } : {}),
      };
    case "stack-resolve":
      return { kind: "stack-resolve" };
    case "counterspell":
      return { kind: "counterspell" };
    case "attack-declare":
      return { kind: "attack-declare" };
    case "block-declare":
      return { kind: "block-declare" };
    case "combat-swish":
      return {
        kind: "combat-swish",
        power: cue.power,
        index: cue.index,
        delay: cue.delaySec,
      };
    case "combat-strike":
      return {
        kind: "combat-strike",
        power: cue.power,
        index: cue.index,
        seat: cue.seat,
        delay: cue.delaySec,
        impactOnly: true,
      };
    case "combat-return":
      return { kind: "combat-return" };
    case "shuffle":
      return { kind: "shuffle", delay: cue.delaySec };
    case "pile-expand":
      return { kind: "pile-expand" };
    case "pile-collapse":
      return { kind: "pile-collapse" };
    case "inspect-enter":
      return { kind: "inspect-enter" };
    case "inspect-return":
      return { kind: "inspect-return" };
    case "departure": {
      const accent = Math.max(0, cue.accentDelaySec);
      const timing: DepartureTiming = {
        kind: cue.departureKind,
        start: 0,
        accent,
        end: accent + 0.5,
      };
      if (cue.isBoardWipe) {
        return {
          kind: "board-wipe",
          variant: cue.variant,
          departureKind: cue.departureKind,
          batchIndex: cue.batchIndex,
          batchSize: cue.batchSize,
          departures: [timing],
        };
      }
      if (cue.departureKind === "burn") {
        return {
          kind: "card-exile",
          tier: cue.tier,
          batchIndex: cue.batchIndex,
          batchSize: cue.batchSize,
          departures: [timing],
        };
      }
      if (cue.departureKind === "hand") {
        return {
          kind: "card-bounce",
          batchIndex: cue.batchIndex,
          batchSize: cue.batchSize,
          departures: [timing],
        };
      }
      if (cue.departureKind === "library") {
        return {
          kind: "card-tuck",
          batchIndex: cue.batchIndex,
          batchSize: cue.batchSize,
          departures: [timing],
        };
      }
      return {
        kind: "card-destroy",
        tier: cue.tier,
        batchIndex: cue.batchIndex,
        batchSize: cue.batchSize,
        departures: [timing],
      };
    }
  }
}

// Fixed detune ladder so simultaneous strikes in a wave never phase.
const WAVE_DETUNE = [1, 0.962, 1.036, 0.978, 1.02, 0.95];

function departureKindFor(cue: MatchSoundCue): DepartureKind {
  switch (cue.kind) {
    case "card-exile":
      return "burn";
    case "card-bounce":
      return "hand";
    case "card-tuck":
      return "library";
    case "board-wipe":
      return cue.variant === "exile" ? "burn" : cue.variant === "bounce" ? "hand" : "rip";
    default:
      return "rip";
  }
}

function clampVolume(volume: number): number {
  if (!Number.isFinite(volume)) return 0;
  return Math.min(1, Math.max(0, volume));
}

/**
 * Pure cue-to-voice mapping. The engine plays exactly these voices; offline
 * renders can mix the same list to stay frame-accurate with the scene.
 */
export function matchCueVoices(cue: MatchSoundCue, rand: () => number = Math.random): MatchVoice[] {
  const delay = Math.max(0, cue.delay ?? 0);
  const jitter = (span: number) => 1 + (rand() * 2 - 1) * span;
  const voice = (sample: MatchSampleId, gain = 1, rate = 1, at = delay): MatchVoice => ({
    sample,
    delay: Math.max(0, at),
    gain: (SAMPLE_GAIN[sample] ?? 1) * gain,
    rate,
  });

  switch (cue.kind) {
    case "card-motion": {
      switch (cue.action) {
        case "flip":
          return [voice("slide", 0.46, 1.16), voice("play", 0.2, 1.08, delay + 0.09)];
        case "attach":
          return [voice("tap", 0.56, 0.93)];
        case "detach":
          return [voice("untap", 0.56, 1.06)];
        case "control-change":
          return [voice("bounce", 0.64, 0.9)];
        case "merge":
          return [voice("stack-resolve", 0.58, 0.94)];
        case "separate":
          return [voice("untap", 0.62, 0.92)];
        case "reorder":
          return [voice("slide", 0.42, 1.07)];
        case "discard":
          return [voice("tuck", 0.6, 0.94)];
        case "withdraw":
          return [voice("slide", 0.52, 0.95)];
        case "copy-ceased":
          return [voice("ability", 0.38, 0.88)];
        case "reanimate":
          return [voice("ability", 0.5, 0.84)];
        case "target":
          return [voice("tap", 0.42, 1.12)];
      }
    }
    case "shuffle":
      return [voice("shuffle", 0.92, jitter(0.015))];
    // The draw contains the landing. Casting only sounds on commit.
    case "draw-settle":
    case "cast-release":
      return [];
    case "draw":
    case "play":
    case "tap":
    case "untap": {
      const idx = Math.max(0, Math.floor(cue.batchIndex ?? 0));
      const size = Math.max(1, Math.floor(cue.batchSize ?? 1));
      const group = Math.min(1, 1.15 / Math.sqrt(size));
      const gain = (cue.quieter ? 0.6 : 1) * group * (1 - 0.06 * Math.min(idx, 3));
      const rate = size > 1 ? WAVE_DETUNE[idx % WAVE_DETUNE.length]! * jitter(0.015) : 1;
      return [voice(cue.kind, gain, rate)];
    }
    case "combat-swish": {
      const power = Math.max(1, Number.isFinite(cue.power) ? cue.power! : 2);
      const index = Math.max(0, Math.floor(cue.index ?? 0));
      const tier = strikeTier(power);
      const base = tier === "heavy" ? 5 : tier === "medium" ? 3 : 1;
      const weight = Math.max(0.93, 1 - 0.012 * (power - base));
      const rate = WAVE_DETUNE[index % WAVE_DETUNE.length]! * weight * jitter(0.02);
      const whip = tier === "heavy" ? 0.92 : tier === "medium" ? 0.76 : 0.58;
      const level = (whip / (1 + 0.07 * Math.min(index, 4))) * jitter(0.04);
      return [voice("swish", level, rate)];
    }
    case "combat-strike": {
      const power = Math.max(1, Number.isFinite(cue.power) ? cue.power! : 2);
      const index = Math.max(0, Math.floor(cue.index ?? 0));
      const tier = strikeTier(power);
      const take = (index % 2) + 1;
      const base = tier === "heavy" ? 5 : tier === "medium" ? 3 : 1;
      // Within a tier, a bigger body drops the pitch a touch.
      const weight = Math.max(0.93, 1 - 0.012 * (power - base));
      const rate = WAVE_DETUNE[index % WAVE_DETUNE.length]! * weight * jitter(0.012);
      const level = (cue.seat ? 1.06 : 0.96) * jitter(0.05) / (1 + 0.07 * Math.min(index, 4));
      const strike = voice(`strike-${tier}-${take}` as MatchSampleId, level, rate);
      if (cue.impactOnly) return [strike];
      const lead = delay - SWISH_LEAD_SECONDS;
      if (lead < 0) return [strike];
      const whip = tier === "heavy" ? 0.95 : tier === "medium" ? 0.78 : 0.58;
      return [voice("swish", whip * level, rate * jitter(0.02), lead), strike];
    }
    case "counter-change":
      return [voice("play", 0.34, 1.14)];
    case "block-declare":
      return [voice("tap", 0.62, 0.92 * jitter(0.03))];
    case "combat-return":
      return [voice("play", 0.28, 1.06 * jitter(0.025))];
    case "pile-expand":
      // Gentle tactile card-fan rustle when expanding graveyard/exile/library.
      return [voice("slide", 0.42, 0.88 * jitter(0.02))];
    case "pile-collapse":
      return [voice("slide", 0.34, 0.98 * jitter(0.02))];
    case "inspect-enter":
      // Whisper-soft tactile card lift when opening physical inspection.
      return [voice("slide", 0.24, 1.14 * jitter(0.02))];
    case "inspect-return":
      // Whisper-soft tactile return tap when closing physical inspection.
      return [voice("play", 0.22, 1.12 * jitter(0.02))];
    case "spell-cast":
      return [cue.isAbility ? voice("ability", 0.68, jitter(0.03)) : voice("spell-cast")];
    case "stack-resolve":
    case "counterspell":
    case "attack-declare":
      return [voice(cue.kind)];
    case "damage-hit": {
      const amount = Math.max(1, Number.isFinite(cue.amount) ? cue.amount! : 2);
      const scale = Math.min(1.14, 0.84 + Math.min(amount, 8) * 0.036);
      const pitch = Math.max(0.9, 1.03 - Math.min(amount, 8) * 0.015) * jitter(0.02);
      return [voice("damage-hit", scale, pitch)];
    }
    case "life-gain":
      return [voice("life-gain")];
    case "turn-start":
      return [voice("turn-start", cue.isViewer ? 1 : 0.6)];
    case "dice-roll":
    case "coin-flip": {
      const piece = cue.kind === "coin-flip" ? "coin" : "dice";
      const settle = cue.settle ?? (piece === "coin" ? 0.9 : 0.84);
      const contact = cue.contact ?? settle * 0.72;
      return [
        voice(`${piece}-release`),
        voice(`${piece}-contact`, 1, 1, delay + contact),
        voice(`${piece}-settle`, 1, 1, delay + settle),
      ];
    }
    case "pet-react": {
      const petSample = cue.petId ? PET_SAMPLE_BY_ID[cue.petId] : undefined;
      if (petSample) {
        // Play at exact 1.0 rate so multi-second beats stay locked to pet-motion.ts.
        return [voice(petSample, 1, 1)];
      }
      // Fallback for unknown pets: a light touch, then a small bright stir.
      return [voice("tap", 0.3, 1.24), voice("ability", 0.5, 1.24 * jitter(0.05), delay + 0.05)];
    }
    case "game-end":
      return [voice(cue.outcome === "draw" ? "match-draw" : cue.outcome)];
    case "card-destroy":
    case "card-exile":
    case "card-bounce":
    case "card-tuck":
    case "board-wipe": {
      // One real take per card on its own tear, ignition, lift or landing.
      const timeline =
        cue.departures ??
        departureSchedule(
          Array.from({ length: Math.max(1, Math.floor(cue.count ?? 1)) }, () => departureKindFor(cue)),
        );
      const voices: MatchVoice[] = [];
      const total = Math.max(timeline.length, Math.floor(cue.batchSize ?? timeline.length));
      if (timeline.length === 0) return voices;
      // Stacked takes sit together through the bus compressor, not on top of it.
      const group = total > 1 ? Math.min(1, 1.35 / Math.sqrt(Math.min(total, MAX_DEPARTURE_VOICES))) : 1;
      const baseIndex = Math.max(0, Math.floor(cue.batchIndex ?? 0));
      const first = rand() < 0.5 ? 0 : 1;
      for (let i = 0; i < Math.min(timeline.length, MAX_DEPARTURE_VOICES); i++) {
        const entry = timeline[i]!;
        const idx = baseIndex + i;
        if (idx >= MAX_DEPARTURE_VOICES) break;
        const take = (((idx + first) % 2) + 1) as 1 | 2;
        const rate = WAVE_DETUNE[idx % WAVE_DETUNE.length]! * jitter(0.015);
        const level = group * (1 - 0.04 * idx) * jitter(0.05);
        const at = delay + entry.accent - DEPARTURE_LEAD[entry.kind];
        const sample: MatchSampleId =
          entry.kind === "rip"
            ? (`rip-${take}` as const)
            : entry.kind === "burn"
              ? (`burn-${take}` as const)
              : entry.kind === "hand"
                ? "bounce"
                : "tuck";
        voices.push(entry.kind === "hand" && total === 1 ? voice(sample, 1, 1, at) : voice(sample, level, rate, at));
        // Single-card multi-piece rip adds a subtle secondary tear as the cross-seam zips.
        if (total === 1 && entry.kind === "rip") {
          const secondTake = (take === 1 ? 2 : 1) as 1 | 2;
          voices.push(voice(`rip-${secondTake}` as const, level * 0.48, rate * 1.08 * jitter(0.02), at + 0.15));
        }
      }
      return voices;
    }
  }
}

// Module-level shared raw fetch cache so rematches never re-fetch WAVs; evicts transient errors.
const rawAudioBytesCache = new Map<MatchSampleId, Promise<ArrayBuffer | null>>();

function fetchSampleBytes(id: MatchSampleId): Promise<ArrayBuffer | null> {
  const cached = rawAudioBytesCache.get(id);
  if (cached) return cached;
  if (typeof fetch === "undefined") return Promise.resolve(null);
  const promise = fetch(MATCH_SAMPLE_URLS[id])
    .then((res) => (res.ok ? res.arrayBuffer() : null))
    .catch(() => null)
    .then((data) => {
      if (!data) rawAudioBytesCache.delete(id);
      return data;
    });
  rawAudioBytesCache.set(id, promise);
  return promise;
}

export function createMatchAudioEngine(): MatchAudioEngine {
  if (typeof window === "undefined" || typeof AudioContext === "undefined") {
    return {
      setVolume() {},
      play() {},
      close() {},
    };
  }

  let ctx: AudioContext | null = null;
  let master: GainNode | null = null;
  let bus: AudioNode | null = null;
  const buffers: Partial<Record<MatchSampleId, AudioBuffer | null>> = {};
  const inflight: Partial<Record<MatchSampleId, Promise<AudioBuffer | null>>> = {};
  let preloaded = false;
  let disposed = false;
  let currentVolume = 0;
  const lastScheduled = new Map<string, number>();
  const pendingDuckTimers = new Set<number>();

  function loadSample(audioCtx: AudioContext, id: MatchSampleId): Promise<AudioBuffer | null> {
    if (buffers[id] !== undefined) return Promise.resolve(buffers[id] ?? null);
    const existing = inflight[id];
    if (existing) return existing;
    const promise = fetchSampleBytes(id)
      .then((data) => {
        if (!data || disposed) {
          // Transient fetch failure: leave uncached so a later cue can retry cleanly.
          delete inflight[id];
          return null;
        }
        return audioCtx
          .decodeAudioData(data.slice(0))
          .then((decoded) => {
            buffers[id] = decoded;
            delete inflight[id];
            return decoded;
          })
          .catch(() => {
            buffers[id] = null;
            delete inflight[id];
            return null;
          });
      })
      .catch(() => {
        delete inflight[id];
        return null;
      });
    inflight[id] = promise;
    return promise;
  }

  function ensureContext(): AudioContext | null {
    if (disposed) return null;
    if (ctx && ctx.state !== "closed") return ctx;
    try {
      ctx = new AudioContext({ latencyHint: "interactive" });
      const gain = ctx.createGain();
      gain.gain.value = document.hidden ? 0 : currentVolume;
      if (typeof ctx.createDynamicsCompressor === "function") {
        // Glue for stacked strikes in a wave; transparent for single cues.
        const comp = ctx.createDynamicsCompressor();
        comp.threshold.value = -12;
        comp.knee.value = 10;
        comp.ratio.value = 4;
        comp.attack.value = 0.004;
        comp.release.value = 0.14;
        comp.connect(gain);
        bus = comp;
      } else {
        bus = gain;
      }
      gain.connect(ctx.destination);
      master = gain;
      if (!preloaded) {
        preloaded = true;
        for (const id of Object.keys(MATCH_SAMPLE_URLS) as MatchSampleId[]) {
          void loadSample(ctx, id);
        }
      }
      return ctx;
    } catch {
      return null;
    }
  }

  const unlock = () => {
    if (disposed || currentVolume <= 0) return;
    const audioCtx = ensureContext();
    if (audioCtx && audioCtx.state === "suspended") {
      void audioCtx.resume().catch(() => {});
    }
  };

  const onVisibility = () => {
    if (!ctx || !master) return;
    master.gain.setTargetAtTime(document.hidden ? 0 : currentVolume, ctx.currentTime, 0.015);
  };

  const unlockEvents = ["pointerdown", "keydown", "touchend"] as const;
  for (const event of unlockEvents) {
    window.addEventListener(event, unlock, true);
  }
  document.addEventListener("visibilitychange", onVisibility);

  function schedule(
    audioCtx: AudioContext,
    dest: AudioNode,
    voice: MatchVoice,
    maxLateSeconds = 0.05,
  ): void {
    const requestedAt = performance.now();
    const fire = (buffer: AudioBuffer | null) => {
      if (!buffer || disposed || document.hidden || audioCtx.state !== "running") return;
      // A late decode keeps the original timeline; it never drifts off the hit.
      const late = (performance.now() - requestedAt) / 1000;
      if (late > voice.delay + maxLateSeconds) return;
      const src = audioCtx.createBufferSource();
      const level = audioCtx.createGain();
      src.buffer = buffer;
      src.playbackRate.value = voice.rate;
      level.gain.value = voice.gain;
      src.connect(level).connect(dest);
      src.start(audioCtx.currentTime + Math.max(0, voice.delay - late));
    };

    const cached = buffers[voice.sample];
    if (cached !== undefined) {
      fire(cached);
    } else {
      void loadSample(audioCtx, voice.sample).then(fire);
    }
  }

  return {
    setVolume(volume: number) {
      currentVolume = clampVolume(volume);
      if (currentVolume > 0 && !ctx) {
        ensureContext();
      }
      if (ctx && master && !document.hidden) {
        master.gain.setTargetAtTime(currentVolume, ctx.currentTime, 0.012);
      }
    },
    play(cue: MatchSoundCue) {
      if (disposed || currentVolume <= 0 || document.hidden) return;
      const voices = matchCueVoices(cue);
      if (voices.length === 0) return;
      const audioCtx = ensureContext();
      if (!audioCtx || !bus) return;
      const dispatch = () => {
        if (disposed || document.hidden || !bus || audioCtx.state !== "running") return;
        const cooldown = COOLDOWN_MS[cue.kind];
        if (cooldown) {
          // Key cooldown against scheduled play time so staggered batch cues (e.g. draw x3) all fire.
          const scheduledAt = performance.now() + Math.max(0, cue.delay ?? 0) * 1000;
          const prev = lastScheduled.get(cue.kind) ?? -Infinity;
          if (scheduledAt - prev < cooldown) return;
          lastScheduled.set(cue.kind, scheduledAt);
        }
        // Give uncached first-time one-shots (e.g. Audio slider tick, opening roll) enough time to decode.
        const maxLate = cue.kind === "tap" || cue.kind === "dice-roll" || cue.kind === "coin-flip" || cue.kind === "pet-react" || cue.kind === "game-end" ? 0.45 : 0.05;
        for (const voice of voices) schedule(audioCtx, bus, voice, maxLate);

        const triggerDuck = (factor: number, holdMs: number, releaseSec: number, delaySec = 0) => {
          if (delaySec <= 0.015) {
            notifyMusicDuck(factor, holdMs, releaseSec);
            return;
          }
          const timer = window.setTimeout(() => {
            pendingDuckTimers.delete(timer);
            if (!disposed) notifyMusicDuck(factor, holdMs, releaseSec);
          }, Math.round(delaySec * 1000));
          pendingDuckTimers.add(timer);
        };

        // Gently duck background music beneath impactful cues at contact/accent time.
        switch (cue.kind) {
          case "game-end":
            if (cue.outcome === "no-result") triggerDuck(0.34, 1790, 0.85);
            else triggerDuck(0.31, cue.outcome === "draw" ? 1730 : 2250, 0.7);
            break;
          case "board-wipe":
            triggerDuck(0.64, 720, 0.55);
            break;
          case "combat-strike": {
            const contactDelay = Math.max(0, (cue.delay ?? 0) - 0.045);
            triggerDuck((cue.power ?? 2) >= 5 ? 0.68 : 0.8, 280, 0.38, contactDelay);
            break;
          }
          case "counterspell":
          case "card-destroy":
          case "card-exile":
            triggerDuck(0.74, 340, 0.42);
            break;
          case "damage-hit":
            triggerDuck(0.8, 220, 0.34);
            break;
          default:
            break;
        }
      };

      if (audioCtx.state === "running") {
        dispatch();
      } else if (audioCtx.state === "suspended") {
        // Attempt immediate resume inside the triggering user gesture (slider drag, die throw).
        void audioCtx.resume().then(dispatch).catch(() => {});
      }
    },
    close() {
      if (disposed) return;
      disposed = true;
      for (const timer of pendingDuckTimers) window.clearTimeout(timer);
      pendingDuckTimers.clear();
      for (const event of unlockEvents) {
        window.removeEventListener(event, unlock, true);
      }
      document.removeEventListener("visibilitychange", onVisibility);
      if (ctx && ctx.state !== "closed") {
        void ctx.close().catch(() => {});
      }
      ctx = null;
      master = null;
      bus = null;
    },
  };
}

let sharedOneShotEngine: MatchAudioEngine | null = null;

/** Prefetch raw WAV bytes for out-of-match previews (e.g. Cosmetics dice) so the first click plays without fetch latency. */
export function preloadMatchSamples(ids: readonly MatchSampleId[]): void {
  if (typeof window === "undefined") return;
  for (const id of ids) {
    void fetchSampleBytes(id);
  }
}

/**
 * Unlock and pre-warm the shared one-shot AudioContext inside a direct user
 * gesture (e.g. pointerdown on a 3D die) so the RAF-triggered roll plays with
 * zero resume/decode jitter on the first click.
 */
export function warmMatchOneShot(volume: number): void {
  if (typeof window === "undefined" || volume <= 0) return;
  if (!sharedOneShotEngine) {
    sharedOneShotEngine = createMatchAudioEngine();
  }
  sharedOneShotEngine.setVolume(volume);
}

/** Lightweight shared SFX trigger for out-of-match previews (Audio settings) and opening dice rolls. */
export function playMatchOneShot(cue: MatchSoundCue, volume: number): void {
  if (typeof window === "undefined" || volume <= 0) return;
  if (!sharedOneShotEngine) {
    sharedOneShotEngine = createMatchAudioEngine();
  }
  sharedOneShotEngine.setVolume(volume);
  sharedOneShotEngine.play(cue);
}
