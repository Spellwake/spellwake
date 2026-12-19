import { describe, expect, it } from "bun:test";
import { parseAiChatAuthor } from "./table-panels";

describe("parseAiChatAuthor", () => {
  it("recognizes normal and advanced native AI table-chat authors", () => {
    expect(parseAiChatAuthor("AI_Bot_2")).toEqual({
      aiTier: "normal",
      seatNumber: 2,
      displayName: "AI Bot (Seat 2)",
    });
    expect(parseAiChatAuthor("AI_Advanced_4")).toEqual({
      aiTier: "advanced",
      seatNumber: 4,
      displayName: "Advanced AI (Seat 4)",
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
