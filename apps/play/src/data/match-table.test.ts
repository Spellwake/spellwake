import { describe, expect, test } from "bun:test";
import { playerSnapshotSchema } from "@spellwake/application-contracts";
import { PREVIEW_SEATS, previewSnapshot } from "../match/preview-table";
import { collectPlayerCounters, collectSeatResources } from "../match/seat-counters";
import {
  layoutTable,
  fixedTableSlots,
  rowCentres,
  seatBoard,
} from "../match/table-model";

const snapshot = previewSnapshot();
const stage = { width: 1440, height: 900 };
const you = PREVIEW_SEATS[0].seatId;
const alex = PREVIEW_SEATS[1].seatId;

describe("the preview table", () => {
  test("is a snapshot the player-view contract accepts", () => {
    expect(playerSnapshotSchema.safeParse(snapshot).success).toBe(true);
  });

  test("exile replaces the empty graveyard hit area without moving any neighbours", () => {
    const view = { kind: "seat", seatId: you } as const;
    const initial = layoutTable(snapshot, view, stage);
    const grave = initial.placements.find((p) => p.seatId === you && p.kind === "graveyard")!;
    const library = initial.placements.find((p) => p.seatId === you && p.kind === "library")!;
    expect(grave.x).toBeLessThan(library.x);
    const zones = snapshot.zones.map((zone) => {
      if (zone.visibility === "hidden") return zone;
      if (zone.zoneType === "graveyard" && zone.ownerSeatId === you) return { ...zone, objects: [] };
      if (zone.zoneType === "exile") return { ...zone, objects: [grave.object!.handle] };
      return zone;
    });
    const after = layoutTable({ ...snapshot, zones }, view, stage);
    const moved = after.placements.find((p) => p.seatId === you && p.kind === "exile")!;
    expect(moved.x).toBeGreaterThan(grave.x);
    expect(moved.y).toBe(library.y);
    expect(moved.rotate).toBe(0);
    expect(after.placements.some(p => p.key === grave.key)).toBeFalse();
    expect(after.placements.find((p) => p.key === library.key)?.x).toBe(library.x);
    for (const card of initial.placements.filter(p => p.zone === "battlefield")) {
      const next = after.placements.find(p => p.key === card.key)!;
      expect([next.x, next.y, next.width]).toEqual([card.x, card.y, card.width]);
    }
  });

  test("each seat's board is read from the shared battlefield", () => {
    const board = seatBoard(snapshot, you);
    expect(board.front.map((card) => card.identity.kind)).toEqual([
      "known",
      "known",
      "known",
    ]);
    expect(board.lands).toHaveLength(4);
    expect(board.others).toHaveLength(1);
    expect(board.graveyard).toHaveLength(1);
    expect(board.hand).toHaveLength(10);
    // Another seat's hand is counted, never shown.
    const other = seatBoard(snapshot, alex);
    expect(other.hand).toHaveLength(0);
    expect(other.handCount).toBe(5);
  });
});

describe("laying out the table", () => {
  test("a row is centred, and squeezes rather than leaving its room", () => {
    expect(rowCentres([100, 100], 500, 1000, 20)).toEqual([440, 560]);
    const squeezed = rowCentres(
      Array.from({ length: 12 }, () => 100),
      500,
      600,
      10,
    );
    expect(squeezed[0]! - 50).toBeGreaterThanOrEqual(199.9);
    expect(squeezed.at(-1)! + 50).toBeLessThanOrEqual(800.1);
    expect(squeezed).toEqual([...squeezed].sort((a, b) => a - b));
  });

  test("your view shows all seats on uniform 24x14 playmats plus your hand", () => {
    const layout = layoutTable(snapshot, { kind: "seat", seatId: you }, stage);
    expect(layout.tilted).toBe(true);
    expect(layout.playmats).toHaveLength(6);
    const firstMat = layout.playmats[0]!;
    for (const mat of layout.playmats) {
      expect(mat.width).toBeCloseTo(firstMat.width, 4);
      expect(mat.height).toBeCloseTo(firstMat.height, 4);
      expect(mat.width / mat.height).toBeCloseTo(24 / 14, 4);
    }
    const hand = layout.placements.filter((p) => p.zone === "hand" && !p.opponentFan);
    expect(hand).toHaveLength(10);
    expect(hand.every((p) => p.kind === "card")).toBe(true);
    // Viewer's lands lie nearer the player than creatures do.
    const y = (kind: string) =>
      layout.placements.find(
        (p) =>
          p.seatId === you &&
          p.object?.publicProperties?.cardTypes.includes(kind as never),
      )!.y;
    expect(y("land")).toBeGreaterThan(y("creature"));
  });

  test("visiting an opponent keeps the viewer's hand and preserves tapped cards", () => {
    const layout = layoutTable(snapshot, { kind: "seat", seatId: alex }, stage);
    const hand = layout.placements.filter((p) => p.zone === "hand" && !p.opponentFan);
    expect(hand.map((p) => p.object)).toEqual(seatBoard(snapshot, you).hand);
    expect(hand.every((p) => p.seatId === you)).toBe(true);
    // Alex's tapped lands lie on their side.
    expect(
      layout.placements.filter(
        (p) => p.seatId === alex && p.rotate === 90 && p.zone !== "hand",
      ),
    ).toHaveLength(2);
  });

  test("the whole table keeps every seat's exact physical playmat, cards, and your hand", () => {
    const home = layoutTable(snapshot, { kind: "seat", seatId: you }, stage);
    const whole = layoutTable(snapshot, { kind: "overview" }, stage);
    expect(whole.tilted).toBe(false);
    expect(whole.focusedSeatId).toBeNull();
    expect(whole.playmats.map((mat) => mat.seatId)).toEqual(
      snapshot.players.map((player) => player.seatId),
    );
    // Viewer hand stays right in place during overview.
    expect(whole.placements.filter((p) => p.zone === "hand" && !p.opponentFan)).toHaveLength(10);
    expect(fixedTableSlots(snapshot.players.map((p) => p.seatId)).filter((cell) => cell.top)).toHaveLength(3);
    // Zero playmat shrinking or teleporting between seated and overview views.
    expect(whole.playmats).toEqual(home.playmats);
    // Zero card teleporting between seated and overview views (table cards keep identical coords).
    const homeTable = home.placements.filter((p) => p.zone !== "hand");
    const wholeTable = whole.placements.filter((p) => p.zone !== "hand");
    expect(wholeTable.map((p) => [p.key, p.x, p.y, p.width])).toEqual(
      homeTable.map((p) => [p.key, p.x, p.y, p.width]),
    );
  });

  test("focusing another seat pans camera without shifting any playmat or card", () => {
    const home = layoutTable(snapshot, { kind: "seat", seatId: you }, stage);
    const opp = layoutTable(snapshot, { kind: "seat", seatId: alex }, stage);
    expect(opp.focusedSeatId).toBe(alex);
    expect(opp.playmats).toEqual(home.playmats);
    const homeTable = home.placements.filter((p) => p.zone !== "hand");
    const oppTable = opp.placements.filter((p) => p.zone !== "hand");
    expect(oppTable.map((p) => [p.key, p.x, p.y, p.width])).toEqual(
      homeTable.map((p) => [p.key, p.x, p.y, p.width]),
    );
  });

  test("a card keeps one identity across views, so it travels", () => {
    const home = layoutTable(snapshot, { kind: "seat", seatId: you }, stage);
    const whole = layoutTable(snapshot, { kind: "overview" }, stage);
    const keys = new Set(whole.placements.map((p) => p.key));
    for (const p of home.placements.filter((p) => p.zone !== "hand"))
      expect(keys.has(p.key)).toBe(true);
  });

  test("a dock reserves camera space without moving the physical mats or cards", () => {
    const phone = { width: 390, height: 844 };
    const free = layoutTable(snapshot, { kind: "seat", seatId: you }, phone);
    const docked = layoutTable(
      snapshot,
      { kind: "seat", seatId: you },
      phone,
      106,
    );
    expect(docked.clearBottom).toBeGreaterThan(106);
    expect(free.clearBottom).toBeLessThan(docked.clearBottom);
    expect(docked.playmats).toEqual(free.playmats);
    const physical = (layout: typeof free) =>
      layout.placements.filter((p) => p.seatId !== you || (p.zone !== "hand" && !p.inHandFan));
    expect(physical(docked)).toEqual(physical(free));
  });
});

describe("on-board player seat counters", () => {
  test("a seat keeps counters as mana clears and removes both groups on elimination", () => {
    const player = {
      ...snapshot.players[0]!,
      eliminated: false,
      poison: "3",
      counters: [{ name: "experience", count: "2" }],
      manaPool: [
        { color: "blue" as const, amount: "2" },
        { color: "red" as const, amount: "0" },
        { color: "colourless" as const, amount: "12" },
      ],
    };
    const mixed = collectSeatResources(player);
    expect(mixed.counters.map((c) => c.key)).toEqual(["poison", "experience"]);
    expect(mixed.mana).toEqual([
      { symbol: "U", label: "Blue mana", count: "2" },
      { symbol: "C", label: "Colorless mana", count: "12" },
    ]);
    expect(collectSeatResources({ ...player, manaPool: [] })).toEqual({
      commanderDamage: [],
      counters: mixed.counters,
      mana: [],
    });
    expect(collectSeatResources({ ...player, eliminated: true })).toEqual({
      commanderDamage: [],
      counters: [],
      mana: [],
    });
  });

  test("commander damage is strictly relative to the focused seat and hidden on the focused seat itself", () => {
    const seatNames = new Map([
      ["seat-1", "KieranVex"],
      ["seat-2", "RhysticDevon"],
    ]);
    const objects = [
      {
        ...snapshot.visibleObjects[0]!,
        handle: "cmd-1",
        ownerSeatId: "seat-1",
        identity: {
          kind: "known" as const,
          definitionId: null,
          printingId: null,
          currentNames: ["Urza, Lord High Artificer"],
          characteristics: {
            name: "Urza, Lord High Artificer",
            manaCost: "{2}{U}{U}",
            typeLine: "Legendary Creature — Human Artificer",
            rulesText: "",
            printedPower: "1",
            printedToughness: "4",
            printedLoyalty: null,
          },
        },
        commander: {
          commandZoneCasts: "0",
          combatDamage: [{ lossThreshold: "21", seatId: "seat-2", amount: "17" }],
        },
      },
      {
        ...snapshot.visibleObjects[0]!,
        handle: "cmd-2",
        ownerSeatId: "seat-2",
        identity: {
          kind: "known" as const,
          definitionId: null,
          printingId: null,
          currentNames: ["Tatyova, Benthic Druid"],
          characteristics: {
            name: "Tatyova, Benthic Druid",
            manaCost: "{3}{G}{U}",
            typeLine: "Legendary Creature — Merfolk Druid",
            rulesText: "",
            printedPower: "3",
            printedToughness: "3",
            printedLoyalty: null,
          },
        },
        commander: {
          commandZoneCasts: "0",
          combatDamage: [{ lossThreshold: "21", seatId: "seat-1", amount: "12" }],
        },
      },
    ];
    const p1 = { ...snapshot.players[0]!, seatId: "seat-1", eliminated: false, poison: "0", counters: [], manaPool: [] };
    const p2 = { ...snapshot.players[0]!, seatId: "seat-2", eliminated: false, poison: "0", counters: [], manaPool: [] };

    // Focused on seat-1: seat-1 itself has no chip; seat-2 shows dealt (17/21 danger) + taken (12/21)
    expect(collectSeatResources(p1, objects, "seat-1", seatNames).commanderDamage).toEqual([]);
    expect(collectSeatResources(p2, objects, "seat-1", seatNames).commanderDamage).toEqual([
      expect.objectContaining({ key: "commander-dealt", count: "17/21", tone: "commander-danger", direction: "dealt" }),
      expect.objectContaining({ key: "commander-taken", count: "12/21", tone: "commander", direction: "taken" }),
    ]);

    // Focused on seat-2: seat-2 itself has no chip; seat-1 flips to dealt (12/21) + taken (17/21 danger)
    expect(collectSeatResources(p2, objects, "seat-2", seatNames).commanderDamage).toEqual([]);
    expect(collectSeatResources(p1, objects, "seat-2", seatNames).commanderDamage).toEqual([
      expect.objectContaining({ key: "commander-dealt", count: "12/21", tone: "commander", direction: "dealt" }),
      expect.objectContaining({ key: "commander-taken", count: "17/21", tone: "commander-danger", direction: "taken" }),
    ]);
  });

  test("merges poison and custom player counters without duplicates and skips zeros", () => {
    expect(
      collectPlayerCounters({ poison: "0", counters: [] }),
    ).toEqual([]);
    expect(
      collectPlayerCounters({
        poison: "3",
        counters: [
          { name: "energy", count: "4" },
          { name: "experience", count: "0" },
          { name: "rad", count: "2" },
        ],
      }),
    ).toEqual([
      { key: "poison", label: "Poison", count: "3", tone: "poison" },
      { key: "energy", label: "Energy", count: "4", tone: "energy" },
      { key: "rad", label: "Rad", count: "2", tone: "rad" },
    ]);
    expect(
      collectPlayerCounters({
        poison: "2",
        counters: [{ name: "poison", count: "2" }],
      }),
    ).toEqual([{ key: "poison", label: "Poison", count: "2", tone: "poison" }]);
  });
});
