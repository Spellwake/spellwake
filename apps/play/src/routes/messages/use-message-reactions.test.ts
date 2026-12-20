import { describe, expect, test } from "bun:test";
import type { MessageReactionSummary } from "@spellwake/application-contracts";
import {
  applyOptimisticReaction,
  formatReactorTooltip,
  parseRawReactions,
} from "./use-message-reactions";

describe("applyOptimisticReaction", () => {
  test("adds a first reaction in canonical emoji order", () => {
    const next = applyOptimisticReaction([], "🔥", "Alice");
    expect(next).toEqual([
      {
        emoji: "🔥",
        count: 1,
        reactedByMe: true,
        reactors: ["Alice"],
      },
    ]);
  });

  test("swaps the caller's existing reaction (one reaction per person per message)", () => {
    const initial: MessageReactionSummary[] = [
      {
        emoji: "😂",
        count: 2,
        reactedByMe: true,
        reactors: ["Alice", "Mira"],
      },
      {
        emoji: "💀",
        count: 1,
        reactedByMe: false,
        reactors: ["Kade"],
      },
    ];
    const swapped = applyOptimisticReaction(initial, "👍", "Alice");
    expect(swapped).toEqual([
      {
        emoji: "👍",
        count: 1,
        reactedByMe: true,
        reactors: ["Alice"],
      },
      {
        emoji: "😂",
        count: 1,
        reactedByMe: false,
        reactors: ["Mira"],
      },
      {
        emoji: "💀",
        count: 1,
        reactedByMe: false,
        reactors: ["Kade"],
      },
    ]);
  });

  test("removes the caller's active reaction when clicked again and drops empty chips", () => {
    const initial: MessageReactionSummary[] = [
      {
        emoji: "❤️",
        count: 1,
        reactedByMe: true,
        reactors: ["Alice"],
      },
      {
        emoji: "🔥",
        count: 1,
        reactedByMe: false,
        reactors: ["Mira"],
      },
    ];
    const toggled = applyOptimisticReaction(initial, "❤️", "Alice");
    expect(toggled).toEqual([
      {
        emoji: "🔥",
        count: 1,
        reactedByMe: false,
        reactors: ["Mira"],
      },
    ]);
  });
});

describe("formatReactorTooltip", () => {
  test("replaces current username with You first and lists remaining reactors", () => {
    const label = formatReactorTooltip(
      {
        emoji: "😂",
        count: 3,
        reactedByMe: true,
        reactors: ["Mira", "Alice", "Kade"],
      },
      "Alice",
    );
    expect(label).toBe("You, Mira, Kade");
  });

  test("shows overflow count when total exceeds displayed reactor names", () => {
    const label = formatReactorTooltip(
      {
        emoji: "👍",
        count: 5,
        reactedByMe: false,
        reactors: ["Mira", "Kade"],
      },
      "Alice",
    );
    expect(label).toBe("Mira, Kade +3 more");
  });
});

describe("parseRawReactions", () => {
  test("accepts valid canonical summaries and rejects unknown emojis safely", () => {
    const valid = parseRawReactions([
      {
        emoji: "👍",
        count: 2,
        reactedByMe: true,
        reactors: ["Alice", "Mira"],
      },
      {
        emoji: "💀",
        count: 1,
        reactedByMe: false,
        reactors: ["Kade"],
      },
    ]);
    expect(valid).toHaveLength(2);
    expect(valid[0]?.emoji).toBe("👍");

    expect(
      parseRawReactions([
        { emoji: "🚀", count: 1, reactedByMe: true, reactors: ["Alice"] },
      ]),
    ).toEqual([]);
  });
});
