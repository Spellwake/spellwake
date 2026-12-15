import type { z } from "zod";
import {
  dailyWinPageSchema,
  type QuestPage,
} from "@spellwake/application-contracts";
import type { DailyQuest } from "./quest-sources";

type QuestAssignment = QuestPage["items"][number];
type QuestObjective = NonNullable<QuestAssignment["objective"]>;
type DailyWins = z.infer<typeof dailyWinPageSchema>;

const COLOR_WORDS = ["white", "blue", "black", "red", "green"] as const;
const COLOR_TO_SYMBOL: Readonly<Record<string, "W" | "U" | "B" | "R" | "G">> = {
  white: "W",
  blue: "U",
  black: "B",
  red: "R",
  green: "G",
};

/**
 * What a quest asks, as a short sentence. Maps known color-pair and
 * color-neutral Collection Play objectives; unknown keys read as "Daily quest".
 */
export function questText(objective: QuestObjective): string {
  const named = `${objective.definitionKey} ${objective.objectiveRef}`.toLowerCase();
  const count = objective.target;
  const colorPair = named.match(
    /cast-(white|blue|black|red|green)-or-(white|blue|black|red|green)/,
  );
  if (colorPair) {
    return `Cast ${count} ${colorPair[1]} or ${colorPair[2]} spells`;
  }
  if (named.includes("play-nonbasic-land") || named.includes("play_nonbasic_land")) {
    return `Play ${count} nonbasic lands`;
  }
  if (named.includes("play-land") || named.includes("play_land")) {
    return `Play ${count} lands`;
  }
  if (named.includes("cast-instant-or-sorcery") || named.includes("cast_instant_or_sorcery")) {
    return `Cast ${count} instant or sorcery spells`;
  }
  if (
    named.includes("cast-artifact-or-enchantment") ||
    named.includes("cast_artifact_or_enchantment")
  ) {
    return `Cast ${count} artifact or enchantment spells`;
  }
  if (named.includes("cast-opponent-turn") || named.includes("cast_opponent_turn")) {
    return `Cast ${count} spells on an opponent's turn`;
  }
  if (named.includes("cast-mv-5") || named.includes("cast_mv_5") || named.includes("cast-big-spell")) {
    return `Cast ${count} spells with mana value 5 or greater`;
  }
  if (named.includes("cast-multicolor") || named.includes("cast_multicolor")) {
    return `Cast ${count} multicolor spells`;
  }
  if (named.includes("cast-creature") || named.includes("cast_creature")) {
    return `Cast ${count} creature spells`;
  }
  if (named.includes("cast-spell") || named.includes("cast_spell")) {
    return `Cast ${count} spells`;
  }
  if (named.includes("draw-card") || named.includes("draw_card")) {
    return `Draw ${count} cards`;
  }
  if (named.includes("create-token") || named.includes("create_token")) {
    return `Create ${count} tokens`;
  }
  if (named.includes("gain-life") || named.includes("gain_life")) {
    return `Gain ${count} life`;
  }
  if (named.includes("combat-damage") || named.includes("combat_damage")) {
    return `Deal ${count} combat damage to opponents`;
  }
  if (named.includes("counter-or-destroy") || named.includes("counter_or_destroy")) {
    return `Counter spells or destroy ${count} nonland permanents`;
  }
  if (named.includes("attack-creature") || named.includes("attack_creature")) {
    return `Attack with ${count} creatures`;
  }
  if (named.includes("destroy-creature") || named.includes("destroy_creature")) {
    return `Destroy or exile ${count} opponents' creatures`;
  }
  if (named.includes("win-match") || named.includes("win_match")) {
    return `Win ${count} matches`;
  }
  if (named.includes("win-game") || named.includes("win_game")) {
    return `Win ${count} games`;
  }
  return "Daily quest";
}

/** Extract official Scryfall mana symbols ("W"|"U"|"B"|"R"|"G") referenced by a quest label. */
export function questManaSymbols(
  text: string,
): readonly ("W" | "U" | "B" | "R" | "G")[] {
  const lower = text.toLowerCase();
  const out: ("W" | "U" | "B" | "R" | "G")[] = [];
  for (const word of COLOR_WORDS) {
    if (new RegExp(`\\b${word}\\b`).test(lower)) {
      out.push(COLOR_TO_SYMBOL[word]!);
    }
  }
  return out;
}

/**
 * The quests to show today: those still to do, and those finished today.
 * A quest that was swapped away is gone, and one whose objective cannot be
 * read is left out rather than shown without a target.
 */
export function shownQuests(page: QuestPage): DailyQuest[] {
  return page.items.flatMap((item) => {
    const objective = item.objective;
    if (!objective || item.replacedById !== null) return [];
    const done = item.completedAt !== null;
    if (done && item.completedAt!.slice(0, 10) !== page.utcDay) return [];
    return [
      {
        id: item.id,
        text: questText(objective),
        progress: Number(item.progress),
        target: Number(objective.target),
        rewardCoins: Number(objective.rewardCoins),
        done,
      },
    ];
  });
}

/**
 * All active incomplete quests that today's 1 free daily swap may be spent on.
 * Mirrors `app.apply_quest_reroll`: any unfinished, unreplaced quest can be
 * swapped while `rerollsUsed === "0"`; once used, none remain swappable today.
 */
export function swappableQuestIds(page: QuestPage): ReadonlySet<string> {
  if (page.daily?.rerollsUsed === "1") return new Set();
  const ids = new Set<string>();
  for (const item of page.items) {
    if (
      item.objective !== null &&
      item.completedAt === null &&
      item.replacedById === null
    ) {
      ids.add(item.id);
    }
  }
  return ids;
}

/** Games won today and the coins they have paid. Nothing won yet reads as none. */
export function winsToday(
  page: DailyWins,
  utcDay: string,
): { count: number; coins: number } {
  const today = page.items.find((item) => item.utcDay === utcDay);
  return {
    count: Number(today?.wins ?? 0),
    coins: Number(today?.issuedCoins ?? 0),
  };
}

/** Why a swap did not happen, in the row's words. */
export function swapFailure(errors: Record<string, unknown>): string {
  if ("reroll" in errors) return "Today’s swap is already used.";
  if ("definition" in errors) return "No other quest is available today.";
  if ("day" in errors || "assignment" in errors)
    return "This quest can no longer be swapped.";
  return "Couldn’t swap the quest.";
}
