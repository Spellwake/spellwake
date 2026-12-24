import { useEffect, useRef, type RefObject } from "react";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import {
  departureSchedule,
  strikeSchedule,
  type LiveDepartureItem,
  type LiveMatchSceneHandle,
  type TablePoint,
} from "@spellwake/game-scene";
import {
  setMatchMusicIntensity,
  type MatchMusicIntensity,
} from "../../audio/audio-ducking";
import { deriveMatchMusicIntensity } from "../../audio/client-music";
import { createMatchAudioEngine, type MatchAudioEngine } from "../../match/match-audio";
import {
  diffMatchFeedback,
  type MatchEventCursor,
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
  /** Number of locally staged mana taps waiting to be committed. */
  stagedMana?: number | undefined;
  /** Whether visual animations should fire for live state transitions. */
  active?: boolean | undefined;
  /** Whether audio cues are currently audible (live & ready, not muted). */
  audible?: boolean | undefined;
  /** Combined effects volume in [0, 1] (`master * effects / 10000`). */
  volume: number;
  /** Spike Fast Mode shortens strike impact timings to stay aligned with card motion. */
  fastMode?: boolean | undefined;
  /** Terminal match outcome when the game finishes. */
  outcome?: "victory" | "defeat" | null | undefined;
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
 * Unified 3D animation + sound-design driver for Spellwake matches.
 *
 * Diffs consecutive `PlayerSnapshot` transitions via `diffMatchFeedback` and
 * synchronizes 3D tabletop VFX, combat lunges, board-wipe cascades, and Web
 * Audio cues on a single authoritative timeline.
 */
export function useMatchFeedback({
  snapshot,
  movementFrame,
  sceneRef,
  stagedMana = 0,
  active = true,
  audible = true,
  volume,
  fastMode = false,
  outcome = null,
}: MatchFeedbackOptions): void {
  const audioRef = useRef<MatchAudioEngine | null>(null);
  const cursorRef = useRef<MatchEventCursor | null>(null);
  const intensityRef = useRef<MatchMusicIntensity | null>(null);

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

    const hadPrevCursor = cursorRef.current !== null;
    const { cursor, events } = diffMatchFeedback(cursorRef.current, snapshot, {
      stagedMana,
      outcome,
      movementFrame,
    });
    cursorRef.current = cursor;
    // Replay-seek, reconnects, explicit server resets, and mid-game sequence-gap
    // snapshot-resets must NEVER trigger invented forward departures, combat
    // strikes, or audio cues!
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
      (hadPrevCursor &&
        reconciledMode === "snapshot-reset" &&
        snapshot.movements !== undefined)
    ) {
      return;
    }
    if (events.length === 0) return;

    const scene = sceneRef.current;
    const audio = audible && volume > 0 ? audioRef.current : null;
    const hasCombatStrikes = events.some((event) => event.kind === "combat-strikes");
    const strikeSpeedScale = fastMode ? 0.55 : 1;

    for (const event of events) {
      switch (event.kind) {
        case "shuffle": {
          audio?.play({ kind: "shuffle" });
          break;
        }

        case "draw": {
          const plays = Math.min(3, event.count);
          for (let i = 0; i < plays; i++) {
            audio?.play({ kind: "draw", delay: i * 0.095 });
          }
          break;
        }

        case "tap": {
          if (scene && event.isMana) {
            for (const handle of event.handles.slice(0, 3)) {
              const at = scene.getCardWorldPosition(handle);
              if (at) {
                scene.triggerEffect({
                  kind: "mana-tap",
                  at,
                  colorHex: event.colorHex,
                });
              }
            }
          }
          audio?.play({
            kind: "tap",
            isMana: event.isMana,
            quieter: !event.isViewer,
          });
          break;
        }

        case "card-enter": {
          if (scene) {
            const at = scene.getCardWorldPosition(event.handle);
            if (at) {
              scene.triggerEffect({
                kind: "card-play",
                at,
                colorHex: event.colorHex,
                impactTier: event.impactTier,
              });
            }
          }
          audio?.play({
            kind: "play",
            tier: event.impactTier,
            isLand: event.isLand,
          });
          break;
        }

        case "spell-cast": {
          if (scene && (!event.isAbility || event.target.kind !== "center")) {
            const from =
              (event.sourceHandle
                ? scene.getCardWorldPosition(event.sourceHandle)
                : null) ??
              scene.getSeatWorldPosition(event.controllerSeatId) ??
              scene.getTableCenter();
            const to = resolveTargetPoint(scene, event.target);
            scene.triggerEffect({
              kind: "spell-cast",
              from,
              to,
              colorHex: event.colorHex,
              impactTier: event.isAbility ? "subtle" : event.impactTier,
            });
          }
          audio?.play({
            kind: "spell-cast",
            isAbility: event.isAbility,
            colorHex: event.colorHex,
          });
          break;
        }

        case "stack-resolve": {
          if (scene) {
            scene.triggerEffect({
              kind: "stack-resolve",
              at: scene.getTableCenter(),
              colorHex: event.colorHex,
            });
          }
          audio?.play({ kind: "stack-resolve" });
          break;
        }

        case "counterspell": {
          if (scene) {
            scene.triggerEffect({
              kind: "counterspell",
              at: resolveTargetPoint(scene, event.target),
            });
          }
          audio?.play({ kind: "counterspell" });
          break;
        }

        case "attack-declare": {
          audio?.play({ kind: "attack-declare" });
          break;
        }

        case "combat-strikes": {
          // One shared schedule drives the 3D strike and the slap, so the
          // foley lands on the hit-stop frame rather than at launch.
          if (scene && event.strikes.length > 0) {
            scene.playAttacks(
              event.strikes.map(({ attacker, target, power }) => ({
                attacker,
                target,
                power,
              })),
            );
          }
          const schedule = strikeSchedule(
            event.strikes.map(({ power }) => power),
            strikeSpeedScale,
          );
          for (const [index, strike] of event.strikes.entries()) {
            if (index >= 6) break;
            audio?.play({
              kind: "combat-strike",
              power: strike.power,
              delay: schedule[index]!.contact,
              index,
              seat: !("card" in strike.target),
            });
          }
          break;
        }

        case "damage-hit": {
          // Combat damage is carried by the strike itself (impact light,
          // sparks, camera thump and slap); only non-combat damage flashes here.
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

        case "card-destroy":
        case "card-exile":
        case "card-bounce":
        case "card-tuck":
        case "board-wipe": {
          // Destroyed cards rip, exiled cards burn, returned cards glide home.
          // The scene's own timeline drives the foley so each tear, ignition,
          // lift and landing is heard on its frame.
          const items: LiveDepartureItem[] =
            event.kind === "card-destroy"
              ? event.handles.map((key) => ({ key, kind: "rip" }))
              : event.kind === "card-exile"
                ? event.handles.map((key) => ({ key, kind: "burn" }))
                : event.kind === "card-bounce"
                  ? event.items.map(({ handle, ownerSeatId }) => ({ key: handle, kind: "hand", seatId: ownerSeatId }))
                  : event.kind === "card-tuck"
                    ? event.items.map(({ handle, ownerSeatId }) => ({ key: handle, kind: "library", seatId: ownerSeatId }))
                    : event.items.map(({ handle, ownerSeatId, departure }) => ({
                        key: handle,
                        kind: departure,
                        seatId: ownerSeatId,
                      }));
          if (items.length === 0) break;
          const played = scene?.playDepartures(items) ?? [];
          const departures =
            played.length > 0 ? played : departureSchedule(items.map((item) => item.kind), strikeSpeedScale);
          if (event.kind === "board-wipe") {
            audio?.play({ kind: "board-wipe", variant: event.variant, departures });
          } else if (event.kind === "card-destroy") {
            audio?.play({ kind: "card-destroy", tier: event.impactTier, departures });
          } else if (event.kind === "card-exile") {
            audio?.play({ kind: "card-exile", tier: event.impactTier, departures });
          } else {
            audio?.play({ kind: event.kind, departures });
          }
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

        case "dice-roll": {
          audio?.play({ kind: "dice-roll" });
          break;
        }

        case "game-end": {
          audio?.play({ kind: "game-end", outcome: event.outcome });
          break;
        }
      }
    }
  }, [snapshot, movementFrame, sceneRef, stagedMana, active, audible, volume, fastMode, outcome]);
}
