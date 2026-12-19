import { describe, expect, it } from "bun:test";
import { parseAiChatAuthor, resolveTableChatSender } from "./table-panels";

describe("parseAiChatAuthor", () => {
  it("recognizes normal and advanced native AI table-chat authors", () => {
    expect(parseAiChatAuthor("AI_Bot_2")).toEqual({
      aiTier: "normal",
      seatNumber: 2,
      displayName: "Basic Bot",
    });
    expect(parseAiChatAuthor("AI_Advanced_4")).toEqual({
      aiTier: "advanced",
      seatNumber: 4,
      displayName: "Advanced AI",
    });
  });

  it("returns null for human usernames and malformed labels", () => {
    expect(parseAiChatAuthor("HumanPlayer")).toBeNull();
    expect(parseAiChatAuthor("AI_Bot_0")).toBeNull();
    expect(parseAiChatAuthor("AI_Bot_2_fake")).toBeNull();
    expect(parseAiChatAuthor("")).toBeNull();
    expect(parseAiChatAuthor(null)).toBeNull();
  });
});

describe("resolveTableChatSender", () => {
  it("prefers the bot's actual table seat name and pairs it with tier in the avatar tooltip", () => {
    const seatNames = new Map([["seat-2", "Weathered Chalice"]]);
    expect(resolveTableChatSender("seat-2", "AI_Advanced_2", seatNames)).toEqual({
      displayName: "Weathered Chalice",
      tooltipLabel: "Weathered Chalice · Advanced AI",
      aiTier: "advanced",
    });
    expect(resolveTableChatSender("seat-2", "AI_Bot_2", seatNames)).toEqual({
      displayName: "Weathered Chalice",
      tooltipLabel: "Weathered Chalice · Basic Bot",
      aiTier: "normal",
    });
  });

  it("falls back cleanly when seatNames has no entry and preserves human names", () => {
    expect(resolveTableChatSender("seat-9", "AI_Advanced_2")).toEqual({
      displayName: "Advanced AI",
      tooltipLabel: "Advanced AI",
      aiTier: "advanced",
    });
    expect(resolveTableChatSender("acct-1", "AaronDemo")).toEqual({
      displayName: "AaronDemo",
      tooltipLabel: "AaronDemo",
      aiTier: null,
    });
  });
});
