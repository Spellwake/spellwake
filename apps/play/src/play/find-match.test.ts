import { describe, expect, test } from "bun:test";
import { queueTiming } from "../data/ranked-queue-timing";
import {
  activeEntry,
  elapsedTime,
  enqueueFailure,
  enqueueRequest,
  queueChoices,
  queueEntries,
  queueSeatCounts,
  searchTerms,
  waitLabel,
} from "./find-match";

describe("ranked queue timing", () => {
  test("elapsed time stays in minutes and seconds across rollovers", () => {
    expect([0, 9, 59, 60, 599, 600, 6000].map(elapsedTime)).toEqual([
      "0:00",
      "0:09",
      "0:59",
      "1:00",
      "9:59",
      "10:00",
      "100:00",
    ]);
  });

  test("shows the same total range until it expires, never a countdown", () => {
    const range = { lowSeconds: 30, highSeconds: 45 };
    expect(waitLabel(range, 0)).toBe("Estimated wait · 30–45 seconds");
    expect(waitLabel(range, 38)).toBe(waitLabel(range, 0));
    expect(waitLabel(range, 45)).toBeNull();
    expect(waitLabel(range, 90)).toBeNull();
    expect(waitLabel(null, 0)).toBeNull();
    expect(waitLabel(undefined, 0)).toBeNull();
    expect(waitLabel({ lowSeconds: 0, highSeconds: 5 }, 1)).toBe(
      "Estimated wait · Up to 5 seconds",
    );
    expect(waitLabel({ lowSeconds: 10, highSeconds: 10 }, 1)).toBe(
      "Estimated wait · About 10 seconds",
    );
  });

  test("accepts timing without an estimate and rejects invalid samples", () => {
    const timing = {
      elapsedSeconds: 37,
      estimate: null,
      structure: "bo1" as const,
      seats: 4,
    };
    expect(queueTiming.parse(timing)).toEqual(timing);
    for (const estimate of [
      { lowSeconds: -1, highSeconds: 5 },
      { lowSeconds: 10, highSeconds: 5 },
      { lowSeconds: 10, highSeconds: 301 },
      { lowSeconds: 1, highSeconds: "20" },
    ]) {
      expect(queueTiming.safeParse({ ...timing, estimate }).success).toBe(
        false,
      );
    }
  });
});

const id = (n: number) =>
  `${String(n).padStart(8, "0")}-0000-4000-8000-000000000000`;
const MODERN = id(1);
const COMMANDER = id(2);
const DUEL = id(11);
const FREE_FOR_ALL = id(12);
const PRIVATE_ONLY = id(13);

const profile = (profileId: string, hasMatchmaking: boolean) => ({
  id: profileId,
  key: "profile",
  minimumSeats: "2",
  seatCapacity: "4",
  hasMatchmaking,
});
const configuration = (
  index: number,
  key: string,
  formatId: string,
  seatCount: string,
  structure: "bo1" | "bo3",
) => ({ index: String(index), key, formatId, seatCount, structure });

const profiles = [
  profile(DUEL, true),
  profile(FREE_FOR_ALL, true),
  profile(PRIVATE_ONLY, false),
];
const configurations = new Map([
  [
    DUEL,
    [
      configuration(0, "modern-bo1", MODERN, "2", "bo1"),
      configuration(1, "modern-bo3", MODERN, "2", "bo3"),
    ],
  ],
  [FREE_FOR_ALL, [configuration(0, "commander-4", COMMANDER, "4", "bo1")]],
  [PRIVATE_ONLY, [configuration(0, "modern-private", MODERN, "2", "bo1")]],
]);

describe("the tables a format can be queued for", () => {
  test("a live policy change overrides previously cached ranked descriptors", () => {
    const cached = new Map([
      [DUEL, [configuration(0, "modern-ranked-bo1", MODERN, "2", "bo1")]],
      [
        PRIVATE_ONLY,
        [configuration(0, "modern-ranked-bo3", MODERN, "2", "bo3")],
      ],
    ]);
    for (const enabled of [false, true, false]) {
      const current = [profile(DUEL, true), profile(PRIVATE_ONLY, enabled)];
      const choices = queueChoices(current, cached, MODERN, "collection");
      expect(choices.single).toHaveLength(1);
      expect(choices.three).toHaveLength(enabled ? 1 : 0);
      expect(queueSeatCounts(current, cached, MODERN, "collection")).toEqual({
        single: 2,
        three: enabled ? 2 : null,
      });
    }
  });

  test("are its configurations on matchmaking profiles, by match length", () => {
    expect(queueChoices(profiles, configurations, MODERN)).toEqual({
      single: [{ profileId: DUEL, configurationKey: "modern-bo1" }],
      three: [{ profileId: DUEL, configurationKey: "modern-bo3" }],
    });
    expect(queueChoices(profiles, configurations, COMMANDER)).toEqual({
      single: [{ profileId: FREE_FOR_ALL, configurationKey: "commander-4" }],
      three: [],
    });
  });

  test("are none for a format no matchmaking profile carries", () => {
    expect(queueChoices(profiles, configurations, id(9))).toEqual({
      single: [],
      three: [],
    });
  });

  test("excludes Collection-only Ranked queues in Open Play mode", () => {
    const duelFmt = id(7);
    const rankedConfigs = new Map([
      [
        DUEL,
        [
          configuration(0, "duel-ranked-bo1", duelFmt, "2", "bo1"),
          configuration(1, "duel-ranked-bo3", duelFmt, "2", "bo3"),
        ],
      ],
    ]);
    expect(
      queueChoices(profiles, rankedConfigs, duelFmt, "collection"),
    ).toEqual({
      single: [{ profileId: DUEL, configurationKey: "duel-ranked-bo1" }],
      three: [{ profileId: DUEL, configurationKey: "duel-ranked-bo3" }],
    });
    expect(queueChoices(profiles, rankedConfigs, duelFmt, "open")).toEqual({
      single: [],
      three: [],
    });
  });

  test("reports uniform seat counts per match length, respecting mode scoping", () => {
    expect(queueSeatCounts(profiles, configurations, MODERN)).toEqual({
      single: 2,
      three: 2,
    });
    expect(queueSeatCounts(profiles, configurations, COMMANDER)).toEqual({
      single: 4,
      three: null,
    });
    const cedhConfigs = new Map([
      [
        FREE_FOR_ALL,
        [configuration(0, "commander-ranked-bo1", COMMANDER, "4", "bo1")],
      ],
    ]);
    expect(
      queueSeatCounts(profiles, cedhConfigs, COMMANDER, "collection"),
    ).toEqual({ single: 4, three: null });
    expect(queueSeatCounts(profiles, cedhConfigs, COMMANDER, "open")).toEqual({
      single: null,
      three: null,
    });
    const mixedConfigs = new Map([
      [DUEL, [configuration(0, "modern-2", MODERN, "2", "bo1")]],
      [FREE_FOR_ALL, [configuration(0, "modern-4", MODERN, "4", "bo1")]],
    ]);
    expect(queueSeatCounts(profiles, mixedConfigs, MODERN)).toEqual({
      single: null,
      three: null,
    });
    const nonMatchmakingDifferentSeats = new Map([
      [DUEL, [configuration(0, "modern-bo1", MODERN, "2", "bo1")]],
      [PRIVATE_ONLY, [configuration(0, "modern-6p", MODERN, "6", "bo1")]],
    ]);
    expect(
      queueSeatCounts(profiles, nonMatchmakingDifferentSeats, MODERN),
    ).toEqual({ single: 2, three: null });
    const invalidSeatConfigs = new Map([
      [DUEL, [configuration(0, "modern-invalid", MODERN, "1", "bo1")]],
      [FREE_FOR_ALL, [configuration(0, "modern-nan", MODERN, "abc", "bo3")]],
    ]);
    expect(queueSeatCounts(profiles, invalidSeatConfigs, MODERN)).toEqual({
      single: null,
      three: null,
    });
  });
});

describe("the request that queues a deck", () => {
  const choices = [{ profileId: DUEL, configurationKey: "modern-bo1" }];

  test("asks for players only, and for rank only from Collection", () => {
    expect(
      enqueueRequest({
        requestId: id(50),
        mode: "collection",
        ranked: true,
        deckRevisionId: id(60),
        choices,
      }),
    ).toEqual({
      requestId: id(50),
      mode: "collection",
      competitive: true,
      alternatives: [
        {
          deckRevisionId: id(60),
          choices: [
            {
              profileId: DUEL,
              configurationKey: "modern-bo1",
              maximumAiSeats: "0",
              maximumSponsoredAiSeats: "0",
            },
          ],
        },
      ],
    });
    expect(
      enqueueRequest({
        requestId: id(50),
        mode: "open",
        ranked: true,
        deckRevisionId: id(60),
        choices,
      })?.competitive,
    ).toBe(false);
  });

  test("is not made where the contract would refuse it", () => {
    expect(
      enqueueRequest({
        requestId: id(50),
        mode: "open",
        ranked: false,
        deckRevisionId: id(60),
        choices: [],
      }),
    ).toBeNull();
    expect(
      enqueueRequest({
        requestId: id(50),
        mode: "open",
        ranked: false,
        deckRevisionId: "not-a-deck",
        choices,
      }),
    ).toBeNull();
    expect(
      enqueueRequest({
        requestId: id(50),
        mode: "open",
        ranked: true,
        deckRevisionId: id(60),
        choices: [{ profileId: DUEL, configurationKey: "modern-ranked-bo1" }],
      }),
    ).toBeNull();
    expect(
      enqueueRequest({
        requestId: id(50),
        mode: "collection",
        ranked: false,
        deckRevisionId: id(60),
        choices: [{ profileId: DUEL, configurationKey: "modern-ranked-bo1" }],
      }),
    ).toBeNull();
  });
});

describe("the search an account has running", () => {
  const entry = (
    n: number,
    state: string,
    intentId: string | null = id(70),
  ) => ({
    id: id(n),
    intentId,
    deckRevisionId: id(60),
    mode: "open",
    competitive: false,
    alternativeIndex: intentId ? "0" : null,
    formatId: intentId ? MODERN : null,
    state,
    claimedRoomId: state === "claimed" || state === "reserved" ? id(80) : null,
    reservedMatchId: state === "reserved" ? id(81) : null,
  });

  test("is read only from entries the contract allows", () => {
    expect(queueEntries([entry(1, "queued"), { id: "x" }])).toHaveLength(1);
  });

  test("is the named request's entry, cancelled ones aside", () => {
    const entries = queueEntries([
      entry(1, "canceled"),
      entry(2, "queued", id(71)),
      entry(3, "reserved"),
    ]);
    expect(activeEntry(entries, id(70))?.id).toBe(id(3));
    expect(activeEntry(entries, id(72))).toBeNull();
  });

  test("is any entry still waiting or just matched where no request is named", () => {
    expect(
      activeEntry(
        queueEntries([entry(1, "reserved"), entry(2, "claimed")]),
        null,
      )?.id,
    ).toBe(id(2));
    expect(activeEntry(queueEntries([entry(1, "reserved")]), null)).toBeNull();
  });

  test("ignores claimed entries whose room was already dismissed as closed or stale", () => {
    const entries = queueEntries([entry(2, "claimed")]);
    expect(activeEntry(entries, null, new Set([id(80)]))).toBeNull();
    expect(activeEntry(entries, id(70), new Set([id(80)]))).toBeNull();
  });
});

describe("the dialog's words", () => {
  test("name the search's terms", () => {
    expect(searchTerms("Modern", "three", true)).toBe(
      "Modern · Best of three · Ranked",
    );
    expect(searchTerms("Modern", "single", false)).toBe("Modern · Single game");
    expect(searchTerms("Modern", "single", true, 2)).toBe(
      "Modern · Single game · Ranked",
    );
    expect(searchTerms("Commander", "single", true, 4)).toBe(
      "Commander · 4-player · Single game · Ranked",
    );
  });

  test("say why a search could not start", () => {
    expect(enqueueFailure({ deck: "owned sealed revision required" })).toBe(
      "Save this deck before finding a match.",
    );
    expect(
      enqueueFailure({ choice: "unsupported format, profile or AI allowance" }),
    ).toBe("This match isn’t available for this format.");
    expect(enqueueFailure({ account: "unavailable" })).toBe(
      "Couldn’t start the search.",
    );
  });
});
