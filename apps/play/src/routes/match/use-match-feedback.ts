import { useCallback, useEffect, useRef, type RefObject } from "react";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import type {
  LiveMatchSceneHandle,
  TablePoint,
} from "@spellwake/game-scene";
import {
  setMatchMusicIntensity,
  type MatchMusicIntensity,
} from "../../audio/audio-ducking";
import { deriveMatchMusicIntensity } from "../../audio/client-music";
import {
  createMatchAudioEngine,
  lifecycleCueToMatchSoundCue,
  type MatchAudioEngine,
  type MatchSoundCue,
} from "../../match/match-audio";
import {
  diffMatchFeedback,
  liveResultArrived,
  type MatchEventCursor,
  type MatchOutcomeSound,
  type MatchEventTarget,
} from "../../match/match-events";
import type { ReconciledMovementFrame } from "../../match/movement-reconciler";

export interface MatchFeedbackOptions {
  /** Authoritative game snapshot currently shown on the table. */
  snapshot: PlayerSnapshot;
  /** Authoritative Phase 1 movement continuity frame (used for replay-seek & reconnect safety). */
  movementFrame?: ReconciledMovementFrame | undefined;
  /** Live 3D tabletop scene handle ref. */
  sceneRef: RefObject<LiveMatchSceneHandle | null>;
  /** Mounted 3D scene handle instance for reactive lifecycle audio subscription. */
  scene?: LiveMatchSceneHandle | null | undefined;
  /** Whether visual animations should fire for live state transitions. */
  active?: boolean | undefined;
  /** Whether audio cues are currently audible (live & ready, not muted). */
  audible?: boolean | undefined;
  /** Combined effects volume in [0, 1] (`master * effects / 10000`). */
  volume: number;
  /** Terminal match outcome when the game finishes. */
  outcome?: MatchOutcomeSound | null | undefined;
}

function resolveTargetPoint(
  scene: LiveMatchSceneHandle,
  target: MatchEventTarget,
): TablePoint {
  if (target.kind === "card") {
    return scene.getCardWorldPosition(target.handle) ?? scene.getTableCenter();
  }
  if (target.kind === "seat") {
    return scene.getSeatWorldPosition(target.seatId) ?? scene.getTableCenter();
  }
  return scene.getTableCenter();
}

/**
 * Unified match audio bridge & non-movement state feedback driver.
 *
 * All card-movement VFX and foley (draw, land play, tap/untap, cast, stack,
 * resolve/counter/exile, combat declarations/strikes, destroy/sacrifice/board
 * wipes, shuffle, pile expand/collapse, and inspection) subscribe directly to
 * `LiveMatchSceneHandle.onLifecycleAudio` driven by `MovementLifecycleBus`.
 *
 * Only non-movement match state transitions (`turn-start`, `life-gain`,
 * non-combat `damage-hit`, `dice-roll`, `game-end`, and triggering physical
 * 3D `combat-strikes`) are derived from `diffMatchFeedback`.
 *
 * Returns a player for touches that never reach the game, such as a table die.
 * It shares this engine, so its volume, mute and cooldowns match everything else.
 */
export function useMatchFeedback({
  snapshot,
  movementFrame,
  sceneRef,
  scene: mountedScene,
  active = true,
  audible = true,
  volume,
  outcome = null,
}: MatchFeedbackOptions): (cue: MatchSoundCue) => void {
  const audioRef = useRef<MatchAudioEngine | null>(null);
  const cursorRef = useRef<MatchEventCursor | null>(null);
  const intensityRef = useRef<MatchMusicIntensity | null>(null);
  const activeRef = useRef(active);
  const audibleRef = useRef(audible);
  const volumeRef = useRef(volume);
  activeRef.current = active;
  audibleRef.current = audible;
  volumeRef.current = volume;

  useEffect(() => {
    const engine = createMatchAudioEngine();
    audioRef.current = engine;
    return () => {
      engine.close();
      if (audioRef.current === engine) audioRef.current = null;
      intensityRef.current = null;
      setMatchMusicIntensity(null);
    };
  }, []);

  useEffect(() => {
    audioRef.current?.setVolume(audible ? volume : 0);
  }, [audible, volume]);

  // Subscribe directly to authoritative movement lifecycle audio cues emitted by
  // the 3D scene's `MovementLifecycleFxCoordinator`.
  useEffect(() => {
    const targetScene = mountedScene ?? sceneRef.current;
    if (!targetScene) return;
    return targetScene.onLifecycleAudio((cue) => {
      if (!activeRef.current || !audibleRef.current || volumeRef.current <= 0) {
        return;
      }
      audioRef.current?.play(lifecycleCueToMatchSoundCue(cue));
    });
  }, [mountedScene, sceneRef]);

  useEffect(() => {
    if (!active) {
      // Keep the last published music intensity across brief reconnect blips; only clear on unmount.
      cursorRef.current = null;
      return;
    }

    if (!outcome) {
      const nextIntensity = deriveMatchMusicIntensity(snapshot, intensityRef.current);
      intensityRef.current = nextIntensity;
      setMatchMusicIntensity(nextIntensity);
    }

    const previous = cursorRef.current;
    const { cursor, events } = diffMatchFeedback(cursorRef.current, snapshot, {
      outcome,
      movementFrame,
    });
    cursorRef.current = cursor;
    if (outcome && audible && volume > 0 && liveResultArrived(previous, cursor, snapshot, movementFrame)) {
      audioRef.current?.play({ kind: "game-end", outcome });
    }

    // Replay-seek, reconnects, explicit server resets, and mid-game sequence-gap
    // snapshot-resets must NEVER trigger invented forward combat strikes or audio cues!
    const frameMatchesSnapshot =
      movementFrame?.toEventSequence === snapshot.throughEventSequence;
    const rawMode = snapshot.movements?.continuityMode;
    const reconciledMode = frameMatchesSnapshot
      ? movementFrame?.continuityMode
      : undefined;
    if (
      rawMode === "replay-seek" ||
      rawMode === "snapshot-reset" ||
      reconciledMode === "replay-seek" ||
      (frameMatchesSnapshot && movementFrame?.delivery === "reconnect") ||
      (previous &&
        reconciledMode === "snapshot-reset" &&
        snapshot.movements !== undefined)
    ) {
      return;
    }
    if (events.length === 0) return;

    const scene = mountedScene ?? sceneRef.current;
    const audio = audible && volume > 0 ? audioRef.current : null;
    const hasCombatStrikes = events.some((event) => event.kind === "combat-strikes");

    for (const event of events) {
      switch (event.kind) {
        case "combat-strikes": {
          // Physical strike lunge drives `combat-strike` lifecycle events
          // (`leave -> impact -> settle`) for synchronized VFX and contact foley.
          // Include additional multi-blockers from `blockerCounterStrikes` that
          // were not already targeted by a primary attacker strike.
          if (scene) {
            const targetedCards = new Set(
              event.strikes
                .map((s) => ("card" in s.target ? s.target.card : null))
                .filter((k): k is string => k !== null),
            );
            const seenStrikers = new Set(event.strikes.map((s) => s.attacker));
            const allStrikes: {
              attacker: string;
              target: { seat: string } | { card: string };
              power: number;
            }[] = [
              ...event.strikes.map(({ attacker, target, power }) => ({
                attacker,
                target,
                power,
              })),
            ];
            for (const { from, to, power } of event.blockerCounterStrikes) {
              if (targetedCards.has(from) || seenStrikers.has(from)) continue;
              seenStrikers.add(from);
              allStrikes.push({
                attacker: from,
                target: { card: to },
                power,
              });
            }
            if (allStrikes.length > 0) {
              scene.playAttacks(allStrikes);
            }
          }
          break;
        }

        case "counter-change":
          audio?.play({ kind: "counter-change" });
          break;
        case "damage-hit": {
          // Combat damage is carried by the strike itself (impact light,
          // sparks, camera thump and slap); only non-combat damage fires here.
          if (scene && !(event.fromCombat && hasCombatStrikes)) {
            scene.triggerEffect({
              kind: "damage-hit",
              at: resolveTargetPoint(scene, event.target),
              amount: event.amount,
              impactTier: event.impactTier,
            });
          }
          if (!event.fromCombat || !hasCombatStrikes) {
            audio?.play({ kind: "damage-hit", amount: event.amount });
          }
          break;
        }

        case "life-gain": {
          if (scene) {
            const at =
              scene.getSeatWorldPosition(event.seatId) ?? scene.getTableCenter();
            scene.triggerEffect({
              kind: "life-gain",
              at,
              amount: event.amount,
            });
          }
          audio?.play({ kind: "life-gain", amount: event.amount });
          break;
        }

        case "turn-start": {
          if (scene) {
            const at =
              scene.getSeatWorldPosition(event.seatId) ?? scene.getTableCenter();
            scene.triggerEffect({
              kind: "turn-start",
              at,
              colorHex: event.colorHex,
            });
          }
          audio?.play({ kind: "turn-start", isViewer: event.isViewer });
          break;
        }

        case "coin-flip":
        case "dice-roll": {
          const coin = event.kind === "coin-flip";
          audio?.play({ kind: event.kind, settle: coin ? 0.9 : 0.84 });
          break;
        }

        case "game-end":
          // The independently delivered live result was handled above.
          break;
      }
    }
  }, [snapshot, movementFrame, mountedScene, sceneRef, active, audible, volume, outcome]);

  return useCallback((cue: MatchSoundCue) => {
    if (audibleRef.current && volumeRef.current > 0) audioRef.current?.play(cue);
  }, []);
}
