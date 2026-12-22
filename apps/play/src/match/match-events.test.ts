import { describe, expect, test } from "bun:test";
import type { PlayerObject, PlayerSnapshot } from "@spellwake/application-contracts";
import { diffMatchFeedback, type MatchEventCursor } from "./match-events";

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
  return {
    basis: {
      gameId: o.gameId ?? "game-1",
      contextId: "ctx-1",
      epoch: "1",
      revision: String(o.seq ?? 1),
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
    throughEventSequence: String(o.seq ?? 1),
  };
}

describe("diffMatchFeedback", () => {
  test("initial mid-game mount emits no spurious cues, opening hand emits shuffle", () => {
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
    expect(opening.events).toEqual([{ kind: "shuffle" }]);
  });

  test("detects card destruction even when object handle changes on graveyard transition", () => {
    const bear = makeCard("bf-1", "Grizzly Bears", { owner: "seat-b", colors: ["green"], power: "2" });
    const first = diffMatchFeedback(null, makeSnapshot({ seq: 10, battlefield: [bear] }));

    const deadBear = makeCard("gy-99", "Grizzly Bears", { owner: "seat-b", zone: "z-gy-b", colors: ["green"] });
    const second = diffMatchFeedback(
      first.cursor,
      makeSnapshot({ seq: 11, battlefield: [], graveyardB: [deadBear] }),
    );
    expect(second.events.some((e) => e.kind === "card-destroy" && e.handles.includes("bf-1"))).toBe(true);
  });

  test("detects single card exile into exile zone", () => {
    const angel = makeCard("bf-angel", "Serra Angel", { owner: "seat-b", colors: ["white"], power: "4" });
    const first = diffMatchFeedback(null, makeSnapshot({ seq: 10, battlefield: [angel] }));

    const exiledAngel = makeCard("ex-42", "Serra Angel", { owner: "seat-b", zone: "z-exile", colors: ["white"] });
    const second = diffMatchFeedback(
      first.cursor,
      makeSnapshot({ seq: 11, battlefield: [], exile: [exiledAngel] }),
    );
    expect(second.events.some((e) => e.kind === "card-exile" && e.handles.includes("bf-angel"))).toBe(true);
  });

  test("detects mass destruction board wipe (Wrath of God) when 3+ permanents die together", () => {
    const cards = [
      makeCard("bf-1", "Llanowar Elves", { owner: "seat-a" }),
      makeCard("bf-2", "Elvish Mystic", { owner: "seat-a" }),
      makeCard("bf-3", "Savannah Lions", { owner: "seat-b" }),
    ];
    const first = diffMatchFeedback(null, makeSnapshot({ seq: 20, battlefield: cards }));
    const second = diffMatchFeedback(
      first.cursor,
      makeSnapshot({
        seq: 21,
        battlefield: [],
        graveyardA: [
          makeCard("gy-1", "Llanowar Elves", { owner: "seat-a" }),
          makeCard("gy-2", "Elvish Mystic", { owner: "seat-a" }),
        ],
        graveyardB: [makeCard("gy-3", "Savannah Lions", { owner: "seat-b" })],
      }),
    );
    const wipe = second.events.find((e) => e.kind === "board-wipe");
    expect(wipe).toEqual({
      kind: "board-wipe",
      variant: "destroy",
      handles: ["bf-1", "bf-2", "bf-3"],
      items: [
        { handle: "bf-1", ownerSeatId: "seat-a", departure: "rip" },
        { handle: "bf-2", ownerSeatId: "seat-a", departure: "rip" },
        { handle: "bf-3", ownerSeatId: "seat-b", departure: "rip" },
      ],
    });
  });

  test("detects mass exile board wipe (Farewell) with exile variant", () => {
    const cards = [
      makeCard("bf-1", "Sol Ring", { owner: "seat-a", cardTypes: ["artifact"] }),
      makeCard("bf-2", "Arcane Signet", { owner: "seat-a", cardTypes: ["artifact"] }),
      makeCard("bf-3", "Rhystic Study", { owner: "seat-b", cardTypes: ["enchantment"] }),
    ];
    const first = diffMatchFeedback(null, makeSnapshot({ seq: 30, battlefield: cards }));
    const second = diffMatchFeedback(
      first.cursor,
      makeSnapshot({
        seq: 31,
        battlefield: [],
        exile: [
          makeCard("ex-1", "Sol Ring", { owner: "seat-a" }),
          makeCard("ex-2", "Arcane Signet", { owner: "seat-a" }),
          makeCard("ex-3", "Rhystic Study", { owner: "seat-b" }),
        ],
      }),
    );
    expect(second.events.find((e) => e.kind === "board-wipe")).toEqual({
      kind: "board-wipe",
      variant: "exile",
      handles: ["bf-1", "bf-2", "bf-3"],
      items: [
        { handle: "bf-1", ownerSeatId: "seat-a", departure: "burn" },
        { handle: "bf-2", ownerSeatId: "seat-a", departure: "burn" },
        { handle: "bf-3", ownerSeatId: "seat-b", departure: "burn" },
      ],
    });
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

  test("detects counterspell when a stack-targeted spell resolves and removes its target", () => {
    const boltObj = makeCard("st-bolt", "Lightning Bolt", {
      owner: "seat-a",
      zone: "z-stack",
      cardTypes: ["instant"],
      colors: ["red"],
    });
    const counterObj = makeCard("st-cs", "Counterspell", {
      owner: "seat-b",
      zone: "z-stack",
      cardTypes: ["instant"],
      colors: ["blue"],
    });
    const prev = diffMatchFeedback(
      null,
      makeSnapshot({
        seq: 50,
        stackObjects: [boltObj, counterObj],
        stack: [
          {
            handle: "stack-bolt",
            controllerSeatId: "seat-a",
            sourceObject: "st-bolt",
            label: "Lightning Bolt",
            targets: [{ kind: "seat", seatId: "seat-b" }],
            unavailableTargets: "0",
          },
          {
            handle: "stack-cs",
            controllerSeatId: "seat-b",
            sourceObject: "st-cs",
            label: "Counterspell",
            targets: [{ kind: "stack", handle: "stack-bolt" }],
            unavailableTargets: "0",
          },
        ],
      }),
    );

    const next = diffMatchFeedback(
      prev.cursor,
      makeSnapshot({
        seq: 51,
        stack: [],
        graveyardA: [makeCard("gy-bolt", "Lightning Bolt", { owner: "seat-a" })],
        graveyardB: [makeCard("gy-cs", "Counterspell", { owner: "seat-b" })],
      }),
    );
    expect(next.events.some((e) => e.kind === "counterspell")).toBe(true);
  });

  test("detects spell cast, draw, mana tap, life gain, turn start, and game end", () => {
    const mountain = makeCard("bf-mtn", "Mountain", {
      owner: "seat-a",
      cardTypes: ["land"],
      colors: ["red"],
      power: null,
      toughness: null,
    });
    let cursor: MatchEventCursor | null = diffMatchFeedback(
      null,
      makeSnapshot({ seq: 1, battlefield: [mountain], handA: 5, libA: 45, lifeA: 20 }),
    ).cursor;

    const tappedMtn = { ...mountain, tapped: true };
    const step1 = diffMatchFeedback(
      cursor,
      makeSnapshot({
        seq: 2,
        battlefield: [tappedMtn],
        handA: 6,
        libA: 44,
        manaA: 1,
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
    expect(step1.events.some((e) => e.kind === "draw" && e.count === 1)).toBe(true);
    expect(step1.events.some((e) => e.kind === "tap" && e.isMana)).toBe(true);
    expect(step1.events.some((e) => e.kind === "life-gain" && e.amount === 3)).toBe(true);
    expect(step1.events.some((e) => e.kind === "game-end" && e.outcome === "victory")).toBe(true);
  });

  test("replay rewind resets cursor without emitting events", () => {
    const first = diffMatchFeedback(null, makeSnapshot({ seq: 15, lifeA: 12 }));
    const rewound = diffMatchFeedback(first.cursor, makeSnapshot({ seq: 8, lifeA: 20 }));
    expect(rewound.events).toEqual([]);
  });
});
