import { movePoolCopies } from "../routes/events/limited-pool";
import { registeredList, registeredPool } from "./sideboard-pool";
import { describe, expect, test } from "bun:test";
import {
  changed,
  counts,
  moveCard,
  confirmSideboardReply,
  retrySideboardRevision,
  samePool,
  sideboardCards,
  withSideboard,
} from "./sideboard";

const BOLT = "11111111-1111-4111-8111-111111111111";
const ABRADE = "22222222-2222-4222-8222-222222222222";
const SHOCK = "33333333-3333-4333-8333-333333333333";
const PRINT = "44444444-4444-4444-8444-444444444444";
const names: Record<string, string> = {
  [BOLT]: "Lightning Bolt",
  [ABRADE]: "Abrade",
  [SHOCK]: "Shock",
};
const nameOf = (id: string) => names[id];

const entries = [
  { definitionId: BOLT, printingId: PRINT, section: "main", quantity: "4" },
  { definitionId: SHOCK, printingId: null, section: "main", quantity: "2" },
  {
    definitionId: SHOCK,
    printingId: null,
    section: "sideboard",
    quantity: "2",
  },
  {
    definitionId: ABRADE,
    printingId: null,
    section: "sideboard",
    quantity: "3",
  },
  {
    definitionId: ABRADE,
    printingId: null,
    section: "considering",
    quantity: "1",
  },
];

describe("a deck's main deck and sideboard", () => {
  const cards = sideboardCards(entries, nameOf);

  test("read as one row per card, by name, without the builder's other sections", () => {
    expect(cards).toEqual([
      { key: `${ABRADE}/`, name: "Abrade", main: 0, side: 3 },
      { key: `${BOLT}/${PRINT}`, name: "Lightning Bolt", main: 4, side: 0 },
      { key: `${SHOCK}/`, name: "Shock", main: 2, side: 2 },
    ]);
    expect(counts(cards)).toEqual({ main: 6, side: 5 });
  });

  test("move one copy at a time, and never below none", () => {
    const moved = moveCard(
      moveCard(cards, `${ABRADE}/`, "main"),
      `${BOLT}/${PRINT}`,
      "side",
    );
    expect(counts(moved)).toEqual({ main: 6, side: 5 });
    expect(moved.find((card) => card.name === "Abrade")).toMatchObject({
      main: 1,
      side: 2,
    });
    expect(changed(cards, moved)).toBe(true);
    expect(moveCard(cards, `${BOLT}/${PRINT}`, "main")).toEqual(cards);
    expect(changed(cards, cards)).toBe(false);
  });

  test("save as entries that keep every other section and the same cards", () => {
    const moved = moveCard(cards, `${ABRADE}/`, "main");
    const saved = withSideboard(entries, moved);
    expect(saved).toContainEqual({
      definitionId: ABRADE,
      printingId: null,
      section: "considering",
      quantity: "1",
    });
    expect(saved).toContainEqual({
      definitionId: ABRADE,
      printingId: null,
      section: "main",
      quantity: "1",
    });
    expect(samePool(entries, saved)).toBe(true);
  });
});

describe("the same cards", () => {
  test("moves the selected printing only, even when names match", () => {
    const other = { ...entries[0]!, printingId: SHOCK };
    const pool = [...entries, other];
    const cards = sideboardCards(pool, nameOf);
    const moved = moveCard(cards, `${BOLT}/${PRINT}`, "side");
    const saved = withSideboard(pool, moved);
    expect(saved).toContainEqual(other);
    expect(saved).toContainEqual({
      ...entries[0]!,
      section: "sideboard",
      quantity: "1",
    });
    expect(samePool(pool, saved)).toBe(true);
  });
  test("is false once a card is added or taken out", () => {
    expect(
      samePool(entries, [
        ...entries,
        {
          definitionId: BOLT,
          printingId: PRINT,
          section: "sideboard",
          quantity: "1",
        },
      ]),
    ).toBe(false);
    expect(samePool(entries, entries.slice(1))).toBe(false);
  });
});

test("retry a saved sideboard only during the decision that saved it", () => {
  const saved = {
    savedRevisionId: "revision-3",
    savedForDecisionId: "after-game-1",
  };
  expect(retrySideboardRevision(saved, "after-game-1")).toBe("revision-3");
  expect(retrySideboardRevision(saved, "after-game-2")).toBeNull();
  expect(retrySideboardRevision(saved, null)).toBeNull();
  expect(
    retrySideboardRevision({ savedRevisionId: "older-save" }, "after-game-1"),
  ).toBeNull();
  expect(retrySideboardRevision(null, "after-game-1")).toBeNull();
});

test("the Limited builder moves only registered copies of the chosen printing", () => {
  const cards = [
    { name: "Mountain", key: "land/a", main: 23, side: 0, typeLine: "Basic Land — Mountain" },
    { name: "Mountain", key: "land/b", main: 1, side: 1 },
    { name: "Shock", key: "shock/c", main: 0, side: 2, cost: ["R"] },
  ];
  const pool = registeredPool(cards, (card) => card.key);
  expect(registeredList(cards, pool.main)).toEqual(cards);
  expect(pool.main[0]?.color).toBe("L");
  const outgoing = movePoolCopies(pool.main, "land/b", "all");
  expect(outgoing.moved.map((c) => c.faceUrl)).toEqual(["land/b"]);
  const incoming = movePoolCopies(pool.side, "shock/c", 1);
  expect(incoming.moved[0]?.cost).toEqual(["R"]);
  const submitted = registeredList(cards, [...outgoing.remaining, ...incoming.moved]);
  expect(submitted.map((c) => [c.main, c.side])).toEqual([[23, 0], [0, 2], [1, 1]]);
  const next = registeredPool(submitted, () => null);
  expect(registeredList(submitted, next.main)).toEqual(submitted);
  expect(new Set([...next.main, ...next.side].map((c) => c.id)).size).toBe(27);
});

test("a lost sideboard reply reuses one request for the same pending decision", async () => {
  const reply = { requestId: "r", decisionId: "a", expectedRevision: "2", selectedRevisionId: "d" };
  const sends: typeof reply[] = [];
  const ok = await confirmSideboardReply(reply, async command => {
    sends.push(command);
    return sends.length === 1 ? "error" : "success";
  }, async () => ({ decisionId: "a", matchRevision: "2" }));
  expect(ok).toBe(true);
  expect(sends).toEqual([reply, reply]);
});

test("a refusal or superseded sideboard choice is never replayed", async () => {
  const reply = { requestId: "r", decisionId: "a", expectedRevision: "2", selectedRevisionId: "d" };
  for (const next of [null, {decisionId:"b", matchRevision:"2"}, {decisionId:"a", matchRevision:"3"}]) {
    let sends = 0;
    await confirmSideboardReply(reply, async () => { sends++; return "error"; }, async () => next);
    expect(sends).toBe(1);
  }
  expect(await confirmSideboardReply(reply, async () => "fail", async () => {
    throw Error("Do not replay a rejection");
  })).toBe(false);
});
