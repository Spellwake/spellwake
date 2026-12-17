import { describe, expect, test } from "bun:test";
import { named, otherParty, targetOf, toMarkRead, updates } from "./updates";

const id = (n: number) =>
  `${String(n).padStart(8, "0")}-0000-4000-8000-000000000000`;

test("a table invitation opens the event confirmation and rejects mismatched metadata", () => {
  const body = JSON.stringify({ eventId: id(101), invitedBy: id(7) });
  const list = updates([item(1, "event_invite", body), item(2, "event_invite", body)]);
  expect(list).toHaveLength(1);
  expect(targetOf(list[0]!)).toEqual({ to: "table", eventId: id(101) });
  expect(named(list[0]!, new Map([[id(7), "Rae"]])).text).toBe("Rae invited you to a game");
});
const item = (
  n: number,
  sourceKind: string,
  body: string,
  readAt: string | null = null,
) => ({ id: id(n), sourceKind, sourceRef: id(100 + n), body, readAt });

describe("the updates shown", () => {
  const list = updates([
    item(1, "trade_accepted", "Trade accepted", "2026-11-24T10:00:00Z"),
    item(2, "trade_offer", "Trade offer received"),
    { id: "broken" },
    item(3, "market_sold", "Marketplace listing sold"),
    item(4, "room_invite", "You were invited to a table"),
  ]);

  test("are those the contract allows, unread first, in the server's order", () => {
    expect(list.map((update) => [update.kind, update.isNew])).toEqual([
      ["trade-offer", true],
      ["sold", true],
      ["other", true],
      ["trade-accepted", false],
    ]);
    expect(list[0]?.text).toBe("Trade offer received");
  });

  test("mark only the unread ones read, a hundred at most", () => {
    expect(toMarkRead(list)).toEqual([id(2), id(3), id(4)]);
    const many = updates(
      Array.from({ length: 130 }, (_, n) => item(n + 10, "trade_offer", "x")),
    );
    expect(toMarkRead(many)).toHaveLength(100);
  });

  test("lead to the trade or to your listings, and completed trades or unknown kinds lead nowhere", () => {
    expect(targetOf(list[0]!)).toEqual({ to: "trade", tradeId: id(102) });
    expect(targetOf(list[1]!)).toEqual({ to: "listings" });
    expect(targetOf(list[2]!)).toBeNull();
    expect(targetOf(list[3]!)).toBeNull();
  });
});

describe("a game invitation", () => {
  const invite = (n: number, body: string) =>
    updates([item(n, "room_invite", body)])[0]!;
  const sent = invite(1, JSON.stringify({ roomId: id(7), invitedBy: id(8) }));

  test("leads to the lobby it names and is worded by who sent it", () => {
    expect(sent.kind).toBe("game-invite");
    expect(sent.text).toBe("You’re invited to a game");
    expect(targetOf(sent)).toEqual({ to: "game", roomId: id(7) });
    expect(named(sent, new Map([[id(8), "Mira"]])).text).toBe(
      "Mira invited you to a game",
    );
    expect(named(sent, new Map()).text).toBe("You’re invited to a game");
  });

  test("that names no lobby is still shown, as words, and leads nowhere", () => {
    for (const body of ["not json", JSON.stringify({ roomId: "x" }), "{}"]) {
      const broken = invite(2, body);
      expect(broken.kind).toBe("other");
      expect(broken.text).toBe("You’re invited to a game");
      expect(targetOf(broken)).toBeNull();
    }
  });
});

describe("the other person in a trade", () => {
  const trade = { sender: { id: id(50) }, recipient: { id: id(51) } };
  test("is whoever the viewer is not", () => {
    expect(otherParty(trade, id(50))).toBe(id(51));
    expect(otherParty(trade, id(51))).toBe(id(50));
  });
});

test("a Crucible format update opens the Crucible updates tab", () => {
  const list = updates([
    item(
      9,
      "crucible_update",
      "Crucible — February 2, 2027 B&R Update: Nykthos, Shrine to Nyx is banned.",
    ),
  ]);
  expect(list).toHaveLength(1);
  expect(list[0]?.kind).toBe("crucible-update");
  expect(targetOf(list[0]!)).toEqual({ to: "crucible" });
});
