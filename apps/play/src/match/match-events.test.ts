import { describe, expect, test } from "bun:test";
import type { PlayerObject, PlayerSnapshot } from "@spellwake/application-contracts";
import { diffMatchFeedback, liveResultArrived, objectColorHex, permanentImpactTier, type MatchEventCursor } from "./match-events";

type SnapshotOverrides = {
  seq?: number;
  gameId?: string;
  turn?: PlayerSnapshot["turn"];
  lifeA?: number;
  lifeB?: number;
  handA?: number;
  libA?: number;
  manaA?: number;
  battlefield?: PlayerObject[];
  graveyardA?: PlayerObject[];
  graveyardB?: PlayerObject[];
  exile?: PlayerObject[];
  handCardsA?: PlayerObject[];
  stack?: PlayerSnapshot["stack"];
  stackObjects?: PlayerObject[];
  combat?: PlayerSnapshot["combat"];
  decisions?: PlayerSnapshot["decisions"];
  continuityMode?: "forward" | "snapshot-reset" | "replay-seek";
};

function makeCard(
  handle: string,
  name: string,
  opts?: {
    owner?: string;
    controller?: string;
    zone?: string;
    tapped?: boolean;
    damage?: number;
    cardTypes?: ("creature" | "land" | "instant" | "sorcery" | "artifact" | "enchantment" | "planeswalker")[];
    supertypes?: ("legendary" | "basic")[];
    colors?: ("white" | "blue" | "black" | "red" | "green")[];
    power?: string | null;
    toughness?: string | null;
  },
): PlayerObject {
  return {
    handle,
    zone: opts?.zone ?? "z-bf",
    ownerSeatId: opts?.owner ?? "seat-a",
    controllerSeatId: opts?.controller ?? opts?.owner ?? "seat-a",
    identity: {
      kind: "known",
      definitionId: "def-" + name.toLowerCase().replaceAll(" ", "-"),
      printingId: "print-1",
      characteristics: {
        name,
        typeLine: (opts?.cardTypes ?? ["creature"]).join(" "),
        rulesText: "",
        manaCost: null,
        printedPower: opts?.power ?? null,
        printedToughness: opts?.toughness ?? null,
        printedLoyalty: null,
      },
      currentNames: [name],
    },
    publicProperties: {
      cardTypes: opts?.cardTypes ?? ["creature"],
      supertypes: opts?.supertypes ?? [],
      landTypes: [],
      creatureTypes: [],
      colors: opts?.colors ?? ["red"],
      keywords: [],
      power: opts?.power ?? "2",
      toughness: opts?.toughness ?? "2",
    },
    tapped: opts?.tapped ?? false,
    counters: [],
    abilities: [],
    damageMarked: String(opts?.damage ?? 0),
    attachedTo: null,
  };
}

function makeSnapshot(o: SnapshotOverrides = {}): PlayerSnapshot {
  const bf = o.battlefield ?? [];
  const gyA = (o.graveyardA ?? []).map((c) => ({ ...c, zone: "z-gy-a" }));
  const gyB = (o.graveyardB ?? []).map((c) => ({ ...c, zone: "z-gy-b" }));
  const ex = (o.exile ?? []).map((c) => ({ ...c, zone: "z-exile" }));
  const handA = (o.handCardsA ?? []).map((c) => ({ ...c, zone: "z-hand-a" }));
  const stackObjs = (o.stackObjects ?? []).map((c) => ({ ...c, zone: "z-stack" }));
  const seq = String(o.seq ?? 1);
  return {
    basis: {
      gameId: o.gameId ?? "game-1",
      contextId: "ctx-1",
      epoch: "1",
      revision: seq,
    },
    viewerSeatId: "seat-a",
    players: [
      {
        seatId: "seat-a",
        life: String(o.lifeA ?? 20),
        poison: "0",
        counters: [],
        manaPool: o.manaA ? [{ color: "red", amount: String(o.manaA) }] : [],
        handCount: String(o.handA ?? handA.length),
        libraryCount: String(o.libA ?? 50),
        eliminated: false,
      },
      {
        seatId: "seat-b",
        life: String(o.lifeB ?? 20),
        poison: "0",
        counters: [],
        manaPool: [],
        handCount: "5",
        libraryCount: "50",
        eliminated: false,
      },
    ],
    turn:
      o.turn === undefined
        ? {
            number: "1",
            activeSeatIds: ["seat-a"],
            prioritySeatIds: ["seat-a"],
            phase: "precombat-main",
            step: "precombat-main",
          }
        : o.turn,
    visibleObjects: [...bf, ...gyA, ...gyB, ...ex, ...handA, ...stackObjs],
    zones: [
      { handle: "z-bf", zoneType: "battlefield", ownerSeatId: null, visibility: "visible", objects: bf.map((c) => c.handle), orderKnown: false },
      { handle: "z-gy-a", zoneType: "graveyard", ownerSeatId: "seat-a", visibility: "visible", objects: gyA.map((c) => c.handle), orderKnown: true },
      { handle: "z-gy-b", zoneType: "graveyard", ownerSeatId: "seat-b", visibility: "visible", objects: gyB.map((c) => c.handle), orderKnown: true },
      { handle: "z-exile", zoneType: "exile", ownerSeatId: null, visibility: "visible", objects: ex.map((c) => c.handle), orderKnown: false },
      { handle: "z-hand-a", zoneType: "hand", ownerSeatId: "seat-a", visibility: "visible", objects: handA.map((c) => c.handle), orderKnown: false },
      { handle: "z-stack", zoneType: "stack", ownerSeatId: null, visibility: "visible", objects: stackObjs.map((c) => c.handle), orderKnown: true },
    ],
    stack: o.stack ?? [],
    decisions: o.decisions ?? [],
    ...(o.combat ? { combat: o.combat } : {}),
    ...(o.continuityMode
      ? {
          movements: {
            fromEventSequence: seq,
            toEventSequence: seq,
            continuityMode: o.continuityMode,
            events: [],
          },
        }
      : {}),
    throughEventSequence: seq,
  };
}

describe("diffMatchFeedback (non-movement state cues only)", () => {
  test("initial mount (mid-game or opening hand) emits zero cues", () => {
    const mid = diffMatchFeedback(null, makeSnapshot({ seq: 5 }));
    expect(mid.events).toEqual([]);

    const opening = diffMatchFeedback(
      null,
      makeSnapshot({
        seq: 1,
        turn: null,
        handA: 7,
        handCardsA: [makeCard("h1", "Mountain", { zone: "z-hand-a", cardTypes: ["land"] })],
      }),
    );
    expect(opening.events).toEqual([]);
  });

  test("does NOT emit legacy heuristic movement cues (draw, tap, enter, destroy, exile, cast, counter)", () => {
    const bear = makeCard("bf-1", "Grizzly Bears", { owner: "seat-b", colors: ["green"], power: "2" });
    const mountain = makeCard("bf-mtn", "Mountain", { owner: "seat-a", cardTypes: ["land"], colors: ["red"] });
    const first = diffMatchFeedback(
      null,
      makeSnapshot({ seq: 10, battlefield: [bear, mountain], handA: 5, libA: 45 }),
    );

    const second = diffMatchFeedback(
      first.cursor,
      makeSnapshot({
        seq: 11,
        battlefield: [{ ...mountain, tapped: true }, makeCard("bf-new", "Forest", { cardTypes: ["land"] })],
        graveyardB: [makeCard("gy-99", "Grizzly Bears", { owner: "seat-b", zone: "z-gy-b" })],
        handA: 6,
        libA: 44,
        manaA: 1,
      }),
    );
    // All movement cues are exclusively driven by MovementLifecycleBus — zero duplicate snapshot-diff cues!
    expect(second.events).toEqual([]);
  });

  test("detects combat strikes with power scaling and life loss when entering combat-damage", () => {
    const dragon = makeCard("bf-dragon", "Shivan Dragon", {
      owner: "seat-a",
      colors: ["red"],
      power: "5",
      toughness: "5",
    });
    const prev = diffMatchFeedback(
      null,
      makeSnapshot({
        seq: 40,
        battlefield: [dragon],
        turn: {
          number: "4",
          activeSeatIds: ["seat-a"],
          prioritySeatIds: ["seat-b"],
          phase: "combat",
          step: "declare-blockers",
        },
        combat: {
          attackers: [{ attacker: "bf-dragon", defender: { kind: "seat", seatId: "seat-b" } }],
        },
      }),
    );

    const next = diffMatchFeedback(
      prev.cursor,
      makeSnapshot({
        seq: 41,
        battlefield: [dragon],
        lifeB: 15,
        turn: {
          number: "4",
          activeSeatIds: ["seat-a"],
          prioritySeatIds: ["seat-a"],
          phase: "combat",
          step: "combat-damage",
        },
        combat: {
          attackers: [{ attacker: "bf-dragon", defender: { kind: "seat", seatId: "seat-b" } }],
        },
      }),
    );

    const strike = next.events.find((e) => e.kind === "combat-strikes");
    expect(strike).toBeDefined();
    if (strike?.kind === "combat-strikes") {
      expect(strike.strikes[0]).toEqual({
        attacker: "bf-dragon",
        target: { seat: "seat-b" },
        power: 5,
        blocked: false,
      });
    }
    expect(
      next.events.some(
        (e) =>
          e.kind === "damage-hit" &&
          e.target.kind === "seat" &&
          e.target.seatId === "seat-b" &&
          e.amount === 5 &&
          e.fromCombat === true,
      ),
    ).toBe(true);
  });

  test("detects turn start, life gain, creature damage, and game end", () => {
    const bear = makeCard("bf-bear", "Grizzly Bears", { owner: "seat-a", power: "2", toughness: "4" });
    const cursor: MatchEventCursor = diffMatchFeedback(
      null,
      makeSnapshot({ seq: 1, battlefield: [bear], lifeA: 20 }),
    ).cursor;

    const step1 = diffMatchFeedback(
      cursor,
      makeSnapshot({
        seq: 2,
        battlefield: [{ ...bear, damageMarked: "3" }],
        lifeA: 23,
        turn: {
          number: "2",
          activeSeatIds: ["seat-b"],
          prioritySeatIds: ["seat-b"],
          phase: "beginning",
          step: "upkeep",
        },
      }),
      { outcome: "victory" },
    );

    expect(step1.events.some((e) => e.kind === "turn-start" && e.seatId === "seat-b")).toBe(true);
    expect(step1.events.some((e) => e.kind === "life-gain" && e.amount === 3)).toBe(true);
    expect(
      step1.events.some(
        (e) => e.kind === "damage-hit" && e.target.kind === "card" && e.target.handle === "bf-bear" && e.amount === 3,
      ),
    ).toBe(true);
    expect(step1.events.some((e) => e.kind === "game-end" && e.outcome === "victory")).toBe(true);
  });

  test("counter changes share one accent, without doubling damage or replaying on reset", () => {
    const card = makeCard("bf", "Creature");
    const first = diffMatchFeedback(null, makeSnapshot({ seq: 1, battlefield: [card] }));
    const next = makeSnapshot({
      seq: 2, battlefield: [{ ...card, counters: [{ name: "+1/+1", count: "2" }] }],
    });
    next.players[0]!.poison = "1";
    expect(diffMatchFeedback(first.cursor, next).events).toEqual([{ kind: "counter-change" }]);
    next.players[0]!.life = "19";
    expect(diffMatchFeedback(first.cursor, next).events.map(e => e.kind)).toEqual(["damage-hit"]);
    next.movements = { fromEventSequence: "1", toEventSequence: "2", continuityMode: "snapshot-reset", events: [] };
    expect(diffMatchFeedback(first.cursor, next).events).toEqual([]);
  });

  test("chance cues require a contiguous forward batch and fire once", () => {
    const first = diffMatchFeedback(null, makeSnapshot({ seq: 10 }));
    const next = makeSnapshot({ seq: 11 });
    next.movements = { fromEventSequence: "10", toEventSequence: "11", continuityMode: "forward",
      events: [], coinFlipped: true, dieRolled: true };
    const step = diffMatchFeedback(first.cursor, next);
    expect(step.events).toEqual([{ kind: "coin-flip" }, { kind: "dice-roll" }]);
    expect(diffMatchFeedback(step.cursor, next).events).toEqual([]);
    expect(diffMatchFeedback(null, next).events).toEqual([]);
    next.movements.fromEventSequence = "9";
    expect(diffMatchFeedback(first.cursor, next).events).toEqual([]);
  });

  test("terminal cues also work on an unchanged sequence without repeating", () => {
    for (const outcome of ["victory", "defeat", "draw", "no-result"] as const) {
      const snapshot = makeSnapshot({ seq: 9 });
      const seed = diffMatchFeedback(null, snapshot);
      const end = diffMatchFeedback(seed.cursor, snapshot, { outcome });
      expect(end.events).toEqual([{ kind: "game-end", outcome }]);
      expect(diffMatchFeedback(end.cursor, snapshot, { outcome }).events).toEqual([]);
    }
  });

  test("replay rewind, replay-seek, and snapshot-reset emit zero events (including game-end)", () => {
    const first = diffMatchFeedback(null, makeSnapshot({ seq: 15, lifeA: 12 }));
    expect(diffMatchFeedback(first.cursor, makeSnapshot({ seq: 8, lifeA: 20 }), { outcome: "victory" }).events).toEqual([]);
    expect(
      diffMatchFeedback(first.cursor, makeSnapshot({ seq: 20, lifeA: 20, continuityMode: "replay-seek" }), {
        outcome: "victory",
      }).events,
    ).toEqual([]);
    expect(
      diffMatchFeedback(first.cursor, makeSnapshot({ seq: 20, lifeA: 20, continuityMode: "snapshot-reset" }), {
        outcome: "defeat",
      }).events,
    ).toEqual([]);
  });

  test("objectColorHex and permanentImpactTier classify lands subtly and large creatures heavily", () => {
    const land = makeCard("l1", "Forest", { cardTypes: ["land"], colors: ["green"], power: null });
    const titan = makeCard("c1", "Primeval Titan", { cardTypes: ["creature"], colors: ["green"], power: "6" });
    expect(objectColorHex(land)).toBe(0x68cc84);
    expect(permanentImpactTier(land)).toBe("subtle");
    expect(permanentImpactTier(titan)).toBe("heavy");
  });

  test("preserves lethal blocker targets and dead multi-blockers when next.confirmedCombat drops dead blockers", () => {
    const dragon = makeCard("bf-dragon", "Shivan Dragon", {
      owner: "seat-a",
      power: "5",
      toughness: "5",
    });
    const b1 = makeCard("bf-b1", "Goblin Guide", {
      owner: "seat-b",
      power: "2",
      toughness: "2",
    });
    const b2 = makeCard("bf-b2", "Raging Goblin", {
      owner: "seat-b",
      power: "1",
      toughness: "1",
    });
    const prev = diffMatchFeedback(
      null,
      makeSnapshot({
        seq: 50,
        battlefield: [dragon, b1, b2],
        turn: {
          number: "5",
          activeSeatIds: ["seat-a"],
          prioritySeatIds: ["seat-b"],
          phase: "combat",
          step: "declare-blockers",
        },
        combat: {
          attackers: [{ attacker: "bf-dragon", defender: { kind: "seat", seatId: "seat-b" } }],
          blockers: [
            { blocker: "bf-b1", attackers: ["bf-dragon"] },
            { blocker: "bf-b2", attackers: ["bf-dragon"] },
          ],
        },
      }),
    );

    // Case A: Attacker survives, both blockers die (next.confirmedCombat omits blockers).
    const bothDie = diffMatchFeedback(
      prev.cursor,
      makeSnapshot({
        seq: 51,
        battlefield: [{ ...dragon, damageMarked: "3" }],
        turn: {
          number: "5",
          activeSeatIds: ["seat-a"],
          prioritySeatIds: ["seat-a"],
          phase: "combat",
          step: "combat-damage",
        },
        combat: {
          attackers: [{ attacker: "bf-dragon", defender: { kind: "seat", seatId: "seat-b" } }],
          blockers: [],
        },
      }),
    );
    const strikeA = bothDie.events.find((e) => e.kind === "combat-strikes");
    expect(strikeA?.kind).toBe("combat-strikes");
    if (strikeA?.kind === "combat-strikes") {
      expect(strikeA.strikes).toEqual([
        { attacker: "bf-dragon", target: { card: "bf-b1" }, power: 5, blocked: true },
      ]);
      expect(strikeA.blockerCounterStrikes).toEqual([
        { from: "bf-b1", to: "bf-dragon", power: 2 },
        { from: "bf-b2", to: "bf-dragon", power: 1 },
      ]);
    }

    // Case B: Attacker + b1 survive, b2 dies (next.confirmedCombat drops b2).
    const oneDies = diffMatchFeedback(
      prev.cursor,
      makeSnapshot({
        seq: 51,
        battlefield: [
          { ...dragon, damageMarked: "3" },
          { ...b1, damageMarked: "1" },
        ],
        turn: {
          number: "5",
          activeSeatIds: ["seat-a"],
          prioritySeatIds: ["seat-a"],
          phase: "combat",
          step: "combat-damage",
        },
        combat: {
          attackers: [{ attacker: "bf-dragon", defender: { kind: "seat", seatId: "seat-b" } }],
          blockers: [{ blocker: "bf-b1", attackers: ["bf-dragon"] }],
        },
      }),
    );
    const strikeB = oneDies.events.find((e) => e.kind === "combat-strikes");
    expect(strikeB?.kind).toBe("combat-strikes");
    if (strikeB?.kind === "combat-strikes") {
      expect(strikeB.blockerCounterStrikes).toEqual([
        { from: "bf-b1", to: "bf-dragon", power: 2 },
        { from: "bf-b2", to: "bf-dragon", power: 1 },
      ]);
    }
  });

  test("does not double-translate current-snapshot combat handles across A<->B handle swaps", () => {
    const prevA = makeCard("h-a", "Big Attacker", { owner: "seat-a", power: "4", toughness: "4" });
    const prevB = makeCard("h-b", "Small Blocker", { owner: "seat-b", power: "1", toughness: "4" });
    const prev = diffMatchFeedback(
      null,
      makeSnapshot({
        seq: 60,
        battlefield: [prevA, prevB],
        turn: {
          number: "6",
          activeSeatIds: ["seat-a"],
          prioritySeatIds: ["seat-b"],
          phase: "combat",
          step: "declare-blockers",
        },
      }),
    );

    // Suppose prev had no confirmedCombat yet and next swaps h-a <-> h-b so the
    // 4-power attacker now has handle "h-b" and the 1-power blocker has "h-a".
    const nextSnapshot = makeSnapshot({
      seq: 61,
      battlefield: [
        makeCard("h-b", "Big Attacker", { owner: "seat-a", power: "4", toughness: "4" }),
        makeCard("h-a", "Small Blocker", { owner: "seat-b", power: "1", toughness: "4" }),
      ],
      turn: {
        number: "6",
        activeSeatIds: ["seat-a"],
        prioritySeatIds: ["seat-a"],
        phase: "combat",
        step: "combat-damage",
      },
      combat: {
        attackers: [{ attacker: "h-b", defender: { kind: "seat", seatId: "seat-b" } }],
        blockers: [{ blocker: "h-a", attackers: ["h-b"] }],
      },
    });
    nextSnapshot.movements = {
      fromEventSequence: "60",
      toEventSequence: "61",
      continuityMode: "forward",
      events: [],
      handleContinuity: [
        { previousHandle: "h-a", currentHandle: "h-b" },
        { previousHandle: "h-b", currentHandle: "h-a" },
      ],
    };

    const next = diffMatchFeedback(prev.cursor, nextSnapshot);
    const strike = next.events.find((e) => e.kind === "combat-strikes");
    expect(strike?.kind).toBe("combat-strikes");
    if (strike?.kind === "combat-strikes") {
      expect(strike.strikes).toEqual([
        { attacker: "h-b", target: { card: "h-a" }, power: 4, blocked: true },
      ]);
      expect(strike.blockerCounterStrikes).toEqual([
        { from: "h-a", to: "h-b", power: 1 },
      ]);
    }
  });

  test("preserves newly confirmed blockers introduced on the combat-damage snapshot", () => {
    const dragon = makeCard("bf-dragon", "Shivan Dragon", {
      owner: "seat-a",
      power: "5",
      toughness: "5",
    });
    const wall = makeCard("bf-wall", "Wall of Stone", {
      owner: "seat-b",
      power: "0",
      toughness: "8",
    });
    const prev = diffMatchFeedback(
      null,
      makeSnapshot({
        seq: 70,
        battlefield: [dragon, wall],
        turn: {
          number: "7",
          activeSeatIds: ["seat-a"],
          prioritySeatIds: ["seat-b"],
          phase: "combat",
          step: "declare-attackers",
        },
        combat: {
          attackers: [{ attacker: "bf-dragon", defender: { kind: "seat", seatId: "seat-b" } }],
        },
      }),
    );

    const next = diffMatchFeedback(
      prev.cursor,
      makeSnapshot({
        seq: 71,
        battlefield: [dragon, { ...wall, damageMarked: "5" }],
        turn: {
          number: "7",
          activeSeatIds: ["seat-a"],
          prioritySeatIds: ["seat-a"],
          phase: "combat",
          step: "combat-damage",
        },
        combat: {
          attackers: [{ attacker: "bf-dragon", defender: { kind: "seat", seatId: "seat-b" } }],
          blockers: [{ blocker: "bf-wall", attackers: ["bf-dragon"] }],
        },
      }),
    );

    const strike = next.events.find((e) => e.kind === "combat-strikes");
    expect(strike?.kind).toBe("combat-strikes");
    if (strike?.kind === "combat-strikes") {
      expect(strike.strikes).toEqual([
        { attacker: "bf-dragon", target: { card: "bf-wall" }, power: 5, blocked: true },
      ]);
      expect(strike.blockerCounterStrikes).toEqual([
        { from: "bf-wall", to: "bf-dragon", power: 1 },
      ]);
    }
  });
});

test("a separate live result survives the terminal board reset exactly once", () => {
  const live = diffMatchFeedback(null, makeSnapshot({ seq: 5 })).cursor;
  const final = makeSnapshot({ seq: 6, continuityMode: "snapshot-reset" });
  const end = diffMatchFeedback(live, final, { outcome: "victory" }).cursor;
  expect(liveResultArrived(live, end, final)).toBe(true);
  expect(liveResultArrived(end, end, final)).toBe(false);
  expect(liveResultArrived(null, end, final)).toBe(false);
  expect(liveResultArrived(live, end, makeSnapshot({ seq: 6, continuityMode: "replay-seek" }))).toBe(false);
  expect(liveResultArrived(live, { ...end, sessionKey: "different" }, final)).toBe(false);
});
