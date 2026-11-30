import { describe, expect, it } from "bun:test";
import {
  createInitialBotChatState,
  selectBotChatLine,
} from "./bot-chat";

describe("bot-chat", () => {
  it("silences bots when disabled and enforces spam cooldown when enabled", () => {
    const initial = createInitialBotChatState();
    const disabled = selectBotChatLine("opening_hand", initial, 1_000, {
      enabled: false,
      cooldownMs: 18_000,
    });
    expect(disabled.line).toBeNull();

    const first = selectBotChatLine("opening_hand", initial, 1_000);
    expect(first.line).not.toBeNull();

    const throttled = selectBotChatLine("big_swing", first.nextState, 5_000);
    expect(throttled.line).toBeNull();

    const allowed = selectBotChatLine("board_wipe", first.nextState, 25_000);
    expect(allowed.line).not.toBeNull();

    // Endgame GG bypasses mid-game cooldown so matches always close cleanly.
    const gg = selectBotChatLine("gg_loss", allowed.nextState, 26_000);
    expect(gg.line).not.toBeNull();
  });

  it("handles negative, NaN, and Infinity seeds and NaN cooldowns safely", () => {
    let state = createInitialBotChatState();
    const seen: string[] = [];
    for (let i = 0; i < 3; i += 1) {
      const res = selectBotChatLine(
        "opening_hand",
        state,
        (i + 1) * 30_000,
        undefined,
        -1,
      );
      expect(typeof res.line).toBe("string");
      seen.push(res.line!);
      state = res.nextState;
    }
    // Cycles smoothly through all 3 distinct lines without bouncing at 0.
    expect(new Set(seen).size).toBe(3);

    const nanSeed = selectBotChatLine(
      "opening_hand",
      createInitialBotChatState(),
      1_000,
      undefined,
      Number.NaN,
    );
    expect(typeof nanSeed.line).toBe("string");

    const infSeed = selectBotChatLine(
      "opening_hand",
      createInitialBotChatState(),
      1_000,
      undefined,
      Number.POSITIVE_INFINITY,
    );
    expect(typeof infSeed.line).toBe("string");

    // NaN cooldown falls back to default 18s cooldown rather than disabling throttling.
    const a = selectBotChatLine("opening_hand", createInitialBotChatState(), 1_000, {
      enabled: true,
      cooldownMs: Number.NaN,
    });
    const b = selectBotChatLine("big_swing", a.nextState, 5_000, {
      enabled: true,
      cooldownMs: Number.NaN,
    });
    expect(b.line).toBeNull();
  });
});
