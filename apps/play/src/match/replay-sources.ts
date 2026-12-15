import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import type { SourceGap } from "../decks/deck-sources";
import type { SeatBadgeDisplay } from "./match-sources";
import type { MatchPrints } from "./match-prints";
import type { ShuffleProofBundle } from "./shuffle-verifier";

/** A game of the match being replayed. */
export type ReplayGame = { id: string; label: string };

export type ReplaySource =
  | { status: SourceGap | "missing" }
  | {
      status: "ready";
      /** "vs Alex · Modern". */
      title: string;
      /** True for single-game matches (e.g. Commander / BO1), false for multi-game series (BO3/BO5). */
      isSingleGame?: boolean;
      games: readonly ReplayGame[];
      gameIndex: number;
      chooseGame: (index: number) => void;
      seatNames: ReadonlyMap<string, string>;
      /** Seat portraits and resolved 3D metallic portrait seals. */
      seatBadges?: ReadonlyMap<string, SeatBadgeDisplay>;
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
      /** Whether every hand is shown; null where only the player's own seat can be. */
      everyHand: boolean | null;
      setEveryHand: (on: boolean) => void;
      /** Set when part of the replay could not be read. */
      notice: string | null;
      /** Optional post-match commit-reveal shuffle proof bundle for local verification. */
      shuffleProof?: ShuffleProofBundle | null;
    };
