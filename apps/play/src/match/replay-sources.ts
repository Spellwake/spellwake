import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import type { SourceGap } from "../decks/deck-sources";
import type { ReadyMatch } from "./match-sources";
import type { MatchPrints } from "./match-prints";

/** A game of the match being replayed. */
export type ReplayGame = { id: string; label: string };

export type ReplaySource =
  | { status: SourceGap | "missing" }
  | (Pick<ReadyMatch, "seatBadges" | "seatPets" | "seatAppearances"> & {
      status: "ready";
      formatName?: string;
      turnStarts?: readonly number[];
      framePending?: boolean;
      /** "vs Alex · Modern". */
      title: string;
      /** True for single-game matches (e.g. Commander / BO1), false for multi-game series (BO3/BO5). */
      isSingleGame?: boolean;
      games: readonly ReplayGame[];
      gameIndex: number;
      chooseGame: (index: number) => void;
      seatNames: ReadonlyMap<string, string>;
      faceOf: (object: PlayerObject) => string | undefined;
      prints: MatchPrints;
      /** The table after the current step; null while it is read. */
      snapshot: PlayerSnapshot | null;
      step: number;
      /** How many steps the game has; zero while they are read. */
      steps: number;
      go: (step: number) => void;
      nextTurn: () => void;
      previousTurn: () => void;
      /** Full replay visibility. Null when the viewer cannot change disclosure. */
      everyHand: boolean | null;
      setEveryHand: (on: boolean) => void;
      /** Authoritative disclosure scope key for movement continuity reconciliation. */
      disclosureKey?: string | undefined;
      /** Set when part of the replay could not be read. */
      notice: string | null;
    });

/** The authorized frame may show who owes a pass, never private choices. */
export function viewingPriority(
  frame: PlayerSnapshot,
  seatNames: ReadonlyMap<string, string>,
): string | null {
  const seats = frame.turn?.prioritySeatIds;
  if (!seats?.length || frame.decisions.length) return null;
  const names = seats.map(id => seatNames.get(id)?.trim()).filter(Boolean);
  return names.length ? `Priority · ${names.join(", ")}` : null;
}

/** The authorized projection supplies all visible data. No priority or command offers belong to viewers. */
export function viewingSnapshot(frame: PlayerSnapshot): PlayerSnapshot {
  return {
    ...frame,
    decisions: [],
    castOffers: [],
    actionOffers: [],
    landPlayOffers: [],
    hasPriorityAction: false,
    ...(frame.planechase && { planechase: { ...frame.planechase, canRoll: false } }),
    turn: frame.turn && { ...frame.turn, prioritySeatIds: [] },
  };
}
