/**
 * ============================================================================
 * DEMO_DATA_MUST_DELETE — TEMPORARY 3D TABLETOP ENGINE DEV HARNESS ONLY
 * ============================================================================
 * Synthetic 3D match scenarios used solely by DEV-only `demo-match.ts` and
 * `MatchDevDirector.tsx`. Tree-shaken out of production builds.
 * DELETE once live match engine wiring replaces local 3D tabletop testing.
 * ============================================================================
 */
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import type { GameResult } from "./match-sources";
import {
  PREVIEW_SEATS,
  PREVIEW_VIEWER,
  previewScene,
  previewSnapshot,
} from "./preview-table";

export type DevPodSize = 2 | 4 | 6;

export type DevScenarioId =
  | "opening-main"
  | "mulligan-hand"
  | "stack-duel"
  | "stack-deep"
  | "combat-attack"
  | "combat-block"
  | "combat-damage"
  | "modal-decision"
  | "victory"
  | "defeat";

export type DevScenarioSpec = {
  readonly id: DevScenarioId;
  readonly label: string;
  readonly group: "Core" | "Stack & Spells" | "Combat" | "Endgame";
  readonly description: string;
};

export const DEV_MATCH_SCENARIOS: readonly DevScenarioSpec[] = [
  {
    id: "opening-main",
    label: "Main Phase",
    group: "Core",
    description: "Precombat main with playable hand, land drop, and cast offers.",
  },
  {
    id: "mulligan-hand",
    label: "Mulligan",
    group: "Core",
    description: "Opening 7-card keep/mulligan decision framing the hand and playmat.",
  },
  {
    id: "stack-duel",
    label: "Stack Duel",
    group: "Stack & Spells",
    description: "Opponent burn spell on stack with priority passed to you.",
  },
  {
    id: "stack-deep",
    label: "6-Item Stack",
    group: "Stack & Spells",
    description: "Deep multi-seat spell war with triggered ability on top.",
  },
  {
    id: "modal-decision",
    label: "Modal Choice",
    group: "Stack & Spells",
    description: "Modal decision prompt anchored cleanly over the live board.",
  },
  {
    id: "combat-attack",
    label: "Attackers",
    group: "Combat",
    description: "Declare attackers step with combat camera framing and attack arrows.",
  },
  {
    id: "combat-block",
    label: "Blockers",
    group: "Combat",
    description: "Opponent attacking into your board; declare blockers step.",
  },
  {
    id: "combat-damage",
    label: "Combat Damage",
    group: "Combat",
    description: "Trample/multi-blocker damage assignment with floating damage pills.",
  },
  {
    id: "victory",
    label: "Victory",
    group: "Endgame",
    description: "Settled victory camera pull-back with GameEndBand overlay.",
  },
  {
    id: "defeat",
    label: "Defeat",
    group: "Endgame",
    description: "Defeat end-of-game camera pull-back and summary overlay.",
  },
];

export type DevMatchControls = {
  readonly activeScenario: DevScenarioId;
  readonly podSize: DevPodSize;
  loadScenario: (id: DevScenarioId, podSize?: DevPodSize) => void;
  setPodSize: (seats: DevPodSize) => void;
  triggerOpponentCast: () => void;
  resolveTopStack: () => void;
  fastForwardTurn: () => void;
  resetTable: () => void;
};

/** Slice a 6-seat preview snapshot cleanly to 2P, 4P, or 6P without breaking zone invariants. */
export function sliceSnapshotToPod(
  snapshot: PlayerSnapshot,
  podSize: DevPodSize,
): PlayerSnapshot {
  if (podSize >= snapshot.players.length) return snapshot;
  const keepSeats = new Set(
    snapshot.players.slice(0, podSize).map((p) => p.seatId),
  );
  const keptObjects = snapshot.visibleObjects.filter((o) =>
    keepSeats.has(o.ownerSeatId),
  );
  const keptHandles = new Set(keptObjects.map((o) => o.handle));
  const keptZones = snapshot.zones
    .filter((z) => z.ownerSeatId === null || keepSeats.has(z.ownerSeatId))
    .map((z) =>
      z.visibility === "visible"
        ? { ...z, objects: z.objects.filter((h) => keptHandles.has(h)) }
        : z,
    );
  const keptStack = snapshot.stack.filter((entry) =>
    keepSeats.has(entry.controllerSeatId),
  );
  const fallbackSeat = snapshot.viewerSeatId;
  const turn = snapshot.turn
    ? {
        ...snapshot.turn,
        activeSeatIds: snapshot.turn.activeSeatIds.filter((s) =>
          keepSeats.has(s),
        ),
        prioritySeatIds: snapshot.turn.prioritySeatIds.filter((s) =>
          keepSeats.has(s),
        ),
      }
    : null;
  if (turn && turn.activeSeatIds.length === 0) {
    turn.activeSeatIds = [fallbackSeat];
  }
  if (turn && turn.prioritySeatIds.length === 0) {
    turn.prioritySeatIds = [fallbackSeat];
  }
  return {
    ...snapshot,
    players: snapshot.players.filter((p) => keepSeats.has(p.seatId)),
    visibleObjects: keptObjects,
    zones: keptZones,
    stack: keptStack,
    turn,
  };
}

function buildMulliganSnapshot(): PlayerSnapshot {
  const base = previewSnapshot();
  return {
    ...base,
    turn: {
      ...base.turn!,
      number: "1",
      activeSeatIds: [PREVIEW_VIEWER],
      prioritySeatIds: [PREVIEW_VIEWER],
      phase: "beginning",
      step: "upkeep",
    },
    stack: [],
    decisions: [
      {
        decision: "dev-mulligan-1",
        basis: base.basis,
        respondingSeatIds: [PREVIEW_VIEWER],
        visibility: "responding-seat",
        kind: "mulligan",
        deadlineAt: null,
        domain: {
          kind: "options",
          query: null,
          options: [
            { handle: "keep-7", label: "Keep 7 cards" },
            { handle: "mulligan-6", label: "Mulligan to 6" },
          ],
        },
      },
    ],
  };
}

/** Build a real top-level `PlayerSnapshot` (+ optional `GameResult`) for any Dev Director scenario. */
export function buildDevScenario(
  id: DevScenarioId,
  podSize: DevPodSize = 6,
): { snapshot: PlayerSnapshot; result: GameResult | null } {
  const opponentSeat = PREVIEW_SEATS[1].seatId;
  let snapshot: PlayerSnapshot;
  let result: GameResult | null = null;

  switch (id) {
    case "mulligan-hand":
      snapshot = buildMulliganSnapshot();
      break;
    case "stack-duel":
      snapshot = previewScene("stack");
      break;
    case "stack-deep":
      snapshot = previewScene("stack-long");
      break;
    case "modal-decision":
      snapshot = previewScene("ask-modes");
      break;
    case "combat-attack":
      snapshot = previewScene("attack");
      break;
    case "combat-block":
      snapshot = previewScene("block");
      break;
    case "combat-damage":
      snapshot = previewScene("trample");
      break;
    case "victory":
      snapshot = previewSnapshot();
      result = {
        outcome: "won",
        reason: "Opponents reached 0 life",
        winnerSeatIds: [PREVIEW_VIEWER],
      };
      break;
    case "defeat":
      snapshot = previewSnapshot();
      result = {
        outcome: "lost",
        reason: "Life total reached 0",
        winnerSeatIds: [opponentSeat],
      };
      break;
    case "opening-main":
    default:
      snapshot = previewSnapshot();
      break;
  }

  return {
    snapshot: sliceSnapshotToPod(snapshot, podSize),
    result,
  };
}
