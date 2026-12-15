import type { SourceGap } from "../decks/deck-sources";

/** One of today's quests, as its card shows it. */
export type DailyQuest = {
  id: string;
  /** What to do, as a short sentence: "Cast 20 red or green spells". */
  text: string;
  progress: number;
  target: number;
  rewardCoins: number;
  done: boolean;
};

export type QuestsSource =
  | { status: SourceGap }
  | {
      status: "ready";
      quests: readonly DailyQuest[];
      /** Any active incomplete quest IDs that today's 1 free swap may be spent on; empty once used. */
      swappableIds: ReadonlySet<string>;
      /** The quest ID currently being swapped, or null when idle. */
      swappingId: string | null;
      /** Spends today's free swap on the chosen active quest. */
      swap: (questId: string) => void;
      /** Why the last swap did not happen; cleared by the next. */
      notice: string | null;
      /** Games won today and the coins they have paid; null where that is not read. */
      wins: { count: number; coins: number } | null;
    };
