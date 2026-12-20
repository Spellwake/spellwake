import { describe, expect, it } from "bun:test";
import {
  buildTableChatTimeline,
  formatGameResultStatus,
  parseAiChatAuthor,
  resolveTableChatSender,
} from "./table-panels";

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

describe("buildTableChatTimeline", () => {
  it("merges human messages, AI messages, and status dividers in chronological order", () => {
    const seatNames = new Map([
      ["seat-2", "Weathered Chalice"],
      ["acct-3", "Mira"],
    ]);
    const timeline = buildTableChatTimeline(
      [
        {
          id: "m1",
          senderId: "acct-1",
          senderName: "Aaron",
          body: "Good luck everyone!",
          sentAt: "2026-12-19T16:00:01.000Z",
          isMine: true,
        },
        {
          id: "m2",
          senderId: "seat-2",
          senderName: "AI_Advanced_2",
          body: "Good luck! Ready for a fun game.",
          sentAt: "2026-12-19T16:00:05.000Z",
          isMine: false,
        },
      ],
      [
        {
          id: "s1",
          body: "Mira disconnected",
          occurredAt: "2026-12-19T16:00:03.000Z",
        },
        {
          id: "s2",
          body: "Mira reconnected",
          occurredAt: "2026-12-19T16:00:08.000Z",
        },
      ],
      seatNames,
    );

    expect(timeline.map((e) => [e.id, e.kind, e.senderName ?? null, e.body])).toEqual([
      ["m1", "message", "Aaron", "Good luck everyone!"],
      ["s1", "system", null, "Mira disconnected"],
      ["m2", "message", "Weathered Chalice", "Good luck! Ready for a fun game."],
      ["s2", "system", null, "Mira reconnected"],
    ]);
  });
});

describe("formatGameResultStatus", () => {
  const seats = new Map([
    ["seat-1", "Aaron"],
    ["seat-2", "Weathered Chalice"],
  ]);

  it("formats opponent concession, self concession, victory, defeat, and draw", () => {
    expect(
      formatGameResultStatus(
        { outcome: "won", reason: "Your opponent conceded.", winnerSeatIds: ["seat-1"] },
        "seat-1",
        seats,
      ),
    ).toBe("Weathered Chalice conceded");
    expect(
      formatGameResultStatus(
        { outcome: "lost", reason: "You conceded.", winnerSeatIds: ["seat-2"] },
        "seat-1",
        seats,
      ),
    ).toBe("You conceded");
    expect(
      formatGameResultStatus(
        { outcome: "won", reason: null, winnerSeatIds: ["seat-1"] },
        "seat-1",
        seats,
      ),
    ).toBe("You won the game");
    expect(
      formatGameResultStatus(
        { outcome: "lost", reason: null, winnerSeatIds: ["seat-2"] },
        "seat-1",
        seats,
      ),
    ).toBe("Weathered Chalice won the game");
    expect(
      formatGameResultStatus(
        { outcome: "draw", reason: null, winnerSeatIds: [] },
        "seat-1",
        seats,
      ),
    ).toBe("Game ended in a draw");
  });
});
