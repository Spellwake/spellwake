import { describe, expect, test } from "bun:test";
import { publishPredictionSchema } from "@spellwake/application-contracts";
import { betFromPositions } from "../market/connected-predictions";
import { NEUTRAL_QUERY } from "../collection/card-sources";
import {
  amountProblem,
  betStatus,
  canonicalTarget,
  dateProblem,
  entryOf,
  filterPredictions,
  matchPredictions,
  publicationTimes,
  questionOf,
  questionStatus,
  returnedOf,
  scheduleFrom,
  targetProblem,
  usd,
  type Prediction,
} from "../market/prediction-sources";

const base: Prediction = {
  id: "p",
  card: {
    printingId: "x",
    name: "Lightning Bolt",
    setCode: "M11",
    finish: "Nonfoil",
    faceUrl: null,
  },
  targetUsd: "3.50",
  condition: "reached_by",
  deadline: "2027-01-31",
  closesAt: "2026-11-13T12:00:00Z",
  state: "open",
  accepting: true,
  outcome: null,
  evidence: null,
  voidReason: null,
  mine: { kind: "none" },
  authored: false,
};
const bet = { kind: "bet" as const, side: "yes" as const, cost: 200, win: 500 };

describe("the question", () => {
  test("names the card, the price and the end date as the cards do", () => {
    expect(questionOf(base)).toBe("Will Lightning Bolt reach $3.50 by Jan 31?");
    expect(
      questionOf({ ...base, condition: "at_deadline", targetUsd: "4" }),
    ).toBe("Will Lightning Bolt be at least $4 on Jan 31?");
    expect(usd("2.0")).toBe("$2");
    expect(usd("0.125")).toBe("$0.125");
    expect(usd("3.5")).toBe("$3.50");
  });

  test("search matches the card, its set and the question", () => {
    const sol = {
      ...base,
      id: "s",
      targetUsd: "2",
      card: { ...base.card, name: "Sol Ring", setCode: "CMM" },
    };
    expect(matchPredictions([base, sol], "ring").map((p) => p.id)).toEqual([
      "s",
    ]);
    expect(matchPredictions([base, sol], "m11").map((p) => p.id)).toEqual([
      "p",
    ]);
    expect(matchPredictions([base, sol], "$3.50").map((p) => p.id)).toEqual([
      "p",
    ]);
  });

  test("filterPredictions applies shared card facets including Universes Beyond and finish", () => {
    const boltPred: Prediction = {
      ...base,
      id: "bolt",
      card: {
        ...base.card,
        rarity: "common",
        type: "Instant",
        manaValue: 1,
        colors: ["R"],
        identity: ["R"],
        legality: { modern: "legal" },
        isUniversesBeyond: false,
      },
    };
    const ringPred: Prediction = {
      ...base,
      id: "ring",
      card: {
        ...base.card,
        name: "The One Ring",
        setCode: "LTR",
        finish: "Traditional Foil",
        rarity: "mythic",
        type: "Legendary Artifact",
        manaValue: 4,
        colors: [],
        identity: [],
        legality: { commander: "legal" },
        isUniversesBeyond: true,
      },
    };
    const all = [boltPred, ringPred];

    expect(
      filterPredictions(all, {
        ...NEUTRAL_QUERY,
        includeUniversesBeyond: false,
      }).map((p) => p.id),
    ).toEqual(["bolt"]);

    expect(
      filterPredictions(all, {
        ...NEUTRAL_QUERY,
        finish: "traditional",
        rarities: ["mythic"],
        types: ["Artifact"],
        colorless: true,
      }).map((p) => p.id),
    ).toEqual(["ring"]);

    expect(
      filterPredictions(all, {
        ...NEUTRAL_QUERY,
        format: "Modern",
        colors: ["R"],
        manaMin: 1,
        manaMax: 2,
      }).map((p) => p.id),
    ).toEqual(["bolt"]);
  });
});

describe("one bet per prediction", () => {
  test("a card offers a bet only while betting and none is placed", () => {
    expect(entryOf(base)).toBe("bet");
    expect(entryOf({ ...base, mine: bet })).toBe("view");
    expect(entryOf({ ...base, mine: { kind: "unverified" } })).toBe("view");
    expect(entryOf({ ...base, accepting: false })).toBe("view");
    expect(entryOf({ ...base, state: "resolved", outcome: "no" })).toBe("view");
  });

  test("a bet's status and return follow the public outcome and its side", () => {
    expect(betStatus(base, bet)).toBe("Active");
    expect(betStatus({ ...base, state: "closed", accepting: false }, bet)).toBe(
      "Awaiting result",
    );
    const resolved = { ...base, state: "resolved" as const };
    expect(betStatus({ ...resolved, outcome: "yes" }, bet)).toBe("Won");
    expect(betStatus({ ...resolved, outcome: "no" }, bet)).toBe("Lost");
    expect(betStatus({ ...resolved, outcome: "void" }, bet)).toBe("Void");
    expect(returnedOf(bet, "yes")).toBe(500);
    expect(returnedOf(bet, "no")).toBe(0);
    expect(returnedOf(bet, "void")).toBe(200);
  });

  test("a creator's question shows its own status, never winnings", () => {
    expect(questionStatus(base)).toBe("Betting open");
    expect(questionStatus({ ...base, state: "resolved", outcome: "no" })).toBe(
      "No",
    );
  });

  test("positions make one bet, or none is claimed", () => {
    expect(betFromPositions([])).toEqual({ kind: "none" });
    expect(
      betFromPositions([
        { side: "no", quantity: "2", actualCost: "120" },
        { side: "no", quantity: "1", actualCost: "65" },
      ]),
    ).toEqual({ kind: "bet", side: "no", cost: 185, win: 300 });
    expect(
      betFromPositions([
        { side: "no", quantity: "1", actualCost: "60" },
        { side: "yes", quantity: "1", actualCost: "40" },
      ]),
    ).toEqual({ kind: "unverified" });
    expect(
      betFromPositions([
        { side: "yes", quantity: "1", actualCost: "9".repeat(20) },
      ]),
    ).toEqual({ kind: "unverified" });
  });
});

describe("betting amounts", () => {
  test("a bet is a positive whole number the wallet covers", () => {
    expect(amountProblem("", 8000)).toBe("Enter an amount.");
    expect(amountProblem("0", 8000)).toBe("Enter an amount.");
    expect(amountProblem("200.5", 8000)).toBe("Enter a whole number.");
    expect(amountProblem("-3", 8000)).toBe("Enter a whole number.");
    expect(amountProblem("9000", 8000)).toBe("Not enough coins.");
    expect(amountProblem("200", 8000)).toBeNull();
  });
});

describe("creating a prediction", () => {
  test("a target is a positive decimal of dollars", () => {
    for (const bad of ["", "0", "0.00", "abc", "-1", "1.2.3"])
      expect(targetProblem(bad)).toBe("Enter a price above $0.");
    expect(targetProblem("3.50")).toBeNull();
    expect(targetProblem("$0.01")).toBeNull();
    expect(canonicalTarget("$03.50")).toBe("3.50");
  });

  test("betting closes in seven days; the end date ensures a complete 12:00 UTC slot after the 24h cutoff", () => {
    const afternoon = scheduleFrom(new Date("2026-11-06T15:30:12.345Z"));
    expect(afternoon.closesAt).toBe("2026-11-13T15:30:12Z");
    expect(afternoon.earliest).toBe("2026-11-15");
    expect(dateProblem("2026-11-14", afternoon)).toBe(
      "Choose Nov 15 or later.",
    );
    expect(dateProblem("2026-11-15", afternoon)).toBeNull();
    expect(dateProblem(afternoon.latest, afternoon)).toBeNull();
    expect(dateProblem("2027-12-31", afternoon)).toBe(
      "Choose Nov 14, 2027 or earlier.",
    );

    const morning = scheduleFrom(new Date("2026-11-06T09:00:00Z"));
    expect(morning.closesAt).toBe("2026-11-13T09:00:00Z");
    expect(morning.earliest).toBe("2026-11-14");
  });

  test("the publication terms are ones the contract accepts, at the latest date too, with 24h cutoff and 12:00 UTC slot", () => {
    const schedule = scheduleFrom(new Date("2026-11-06T15:30:12Z"));
    for (const day of [schedule.earliest, schedule.latest]) {
      const times = publicationTimes(day, schedule);
      expect(
        Date.parse(times.observationStartsAt) -
          Date.parse(times.tradingClosesAt),
      ).toBeGreaterThanOrEqual(86_400_000);
      expect(Date.parse(`${day}T12:00:00Z`)).toBeGreaterThanOrEqual(
        Date.parse(times.observationStartsAt),
      );
      const parsed = publishPredictionSchema.safeParse({
        requestId: "00000000-0000-4000-8000-000000000001",
        printingId: "00000000-0000-4000-8000-000000000002",
        probeId: "00000000-0000-4000-8000-000000000003",
        targetUsd: "3.50",
        condition: "reached_by",
        ...times,
      });
      expect(parsed.success).toBe(true);
    }
  });
});
