import { useMemo, useState } from "react";
import type { DailyQuest, QuestsSource } from "./quest-sources";

const QUESTS: readonly DailyQuest[] = [
  {
    id: "preview-quest-1",
    text: "Cast 20 red or green spells",
    progress: 12,
    target: 20,
    rewardCoins: 500,
    done: false,
  },
  {
    id: "preview-quest-2",
    text: "Cast 15 black or green spells",
    progress: 15,
    target: 15,
    rewardCoins: 500,
    done: true,
  },
  {
    id: "preview-quest-3",
    text: "Play 25 lands",
    progress: 18,
    target: 25,
    rewardCoins: 500,
    done: false,
  },
  {
    id: "preview-quest-4",
    text: "Cast 30 red or green spells",
    progress: 4,
    target: 30,
    rewardCoins: 750,
    done: false,
  },
  {
    id: "preview-quest-5",
    text: "Win 3 matches",
    progress: 2,
    target: 3,
    rewardCoins: 750,
    done: false,
  },
];
const SWAPPED: DailyQuest = {
  id: "preview-quest-swapped",
  text: "Cast 20 blue or white spells",
  progress: 0,
  target: 20,
  rewardCoins: 500,
  done: false,
};

/** How the preview's quests behave, for review and the stress checks. */
export type DemoQuests =
  /** Five quests (4 active bank + 1 finished today), today's swap unused. */
  | "five"
  /** Three quests, one finished, today's swap unused. */
  | "three"
  /** One quest and nothing won yet. */
  | "one"
  /** No quests: the row is absent. */
  | "none"
  /** The swap is refused. */
  | "refused";

/** The preview's stand-in for Collection Play daily quests. */
export function useDemoQuests(behaviour: DemoQuests = "five"): QuestsSource {
  const [swappedId, setSwappedId] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  return useMemo(() => {
    const base =
      behaviour === "none"
        ? []
        : behaviour === "one"
          ? QUESTS.slice(0, 1)
          : behaviour === "three"
            ? QUESTS.slice(0, 3)
            : QUESTS;
    const quests = base.map((quest) =>
      swappedId !== null && quest.id === swappedId ? SWAPPED : quest,
    );
    const swappableIds = new Set<string>(
      swappedId !== null
        ? []
        : quests.filter((q) => !q.done).map((q) => q.id),
    );
    return {
      status: "ready",
      quests,
      swappableIds,
      swappingId: null,
      swap: (questId: string) => {
        if (!swappableIds.has(questId)) return;
        if (behaviour === "refused")
          setNotice("No other quest is available today.");
        else setSwappedId(questId);
      },
      notice,
      wins:
        behaviour === "one" ? { count: 0, coins: 0 } : { count: 2, coins: 200 },
    };
  }, [behaviour, swappedId, notice]);
}
