/**
 * Optional, user-toggleable AI bot tabletop chat with strict spam cooldowns.
 * Disabling bot chat completely silences automated tabletop lines.
 */

export type BotChatTrigger =
  | "opening_hand"
  | "big_swing"
  | "board_wipe"
  | "close_game"
  | "gg_win"
  | "gg_loss";

export interface BotChatConfig {
  readonly enabled: boolean;
  readonly cooldownMs: number;
}

export const DEFAULT_BOT_CHAT_CONFIG: BotChatConfig = {
  enabled: true,
  cooldownMs: 18_000,
};

const BOT_LINES: Readonly<Record<BotChatTrigger, readonly string[]>> = {
  opening_hand: [
    "Good luck, have fun.",
    "Shuffle up and play. Good luck.",
    "Keeping seven. Ready when you are.",
  ],
  big_swing: [
    "That was a serious hit.",
    "Alright, that changed the board fast.",
    "Oof, felt that one across the table.",
  ],
  board_wipe: [
    "Clean slate. Back to rebuilding.",
    "Well, there goes the battlefield.",
    "Resetting the table. Fair play.",
  ],
  close_game: [
    "Down to the wire now.",
    "Every draw step counts from here.",
    "Razor-thin margins on this board.",
  ],
  gg_win: [
    "Good game. Well played.",
    "GG, thanks for the match.",
  ],
  gg_loss: [
    "Good game, you had the line.",
    "Well played. GG.",
  ],
};

export interface BotChatState {
  readonly lastSentAtMs: number | null;
  readonly sentCount: number;
}

export function createInitialBotChatState(): BotChatState {
  return { lastSentAtMs: null, sentCount: 0 };
}

export function selectBotChatLine(
  trigger: BotChatTrigger,
  state: BotChatState,
  nowMs: number,
  config: BotChatConfig = DEFAULT_BOT_CHAT_CONFIG,
  seed = 0,
): { readonly line: string | null; readonly nextState: BotChatState } {
  if (!config.enabled) {
    return { line: null, nextState: state };
  }
  const cooldownMs = Number.isFinite(config.cooldownMs)
    ? Math.max(0, config.cooldownMs)
    : DEFAULT_BOT_CHAT_CONFIG.cooldownMs;
  const isEndgame = trigger === "gg_win" || trigger === "gg_loss";
  if (
    !isEndgame &&
    state.lastSentAtMs !== null &&
    nowMs - state.lastSentAtMs < cooldownMs
  ) {
    return { line: null, nextState: state };
  }
  const pool = BOT_LINES[trigger];
  const safeSeed = Number.isFinite(seed) ? Math.trunc(seed) : 0;
  const index =
    (((safeSeed + state.sentCount) % pool.length) + pool.length) % pool.length;
  return {
    line: pool[index]!,
    nextState: {
      lastSentAtMs: nowMs,
      sentCount: state.sentCount + 1,
    },
  };
}
