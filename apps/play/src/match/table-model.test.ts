import { MAT_GAP, TABLE_DEPTH, TABLE_LENGTH } from "@spellwake/game-scene/table-dimensions";
import { describe, expect, test } from "bun:test";
import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import { previewSnapshot } from "./preview-table";
import { CARD_RATIO, handHitSlots, layoutTable, seatBoard, tablePerspective } from "./table-model";

const snapshot = previewSnapshot();
const seat = snapshot.viewerSeatId;
const viewer = seatBoard(snapshot, seat);
const far = snapshot.players[3]!.seatId;
const view = { kind: "seat", seatId: seat } as const;
const stage = { width: 1536, height: 960 };

function battlefield(cards: PlayerObject[]): PlayerSnapshot {
  return {
    ...snapshot,
    visibleObjects: [...snapshot.visibleObjects, ...cards],
    zones: snapshot.zones.map((zone) =>
      zone.zoneType === "battlefield" && zone.visibility !== "hidden"
        ? { ...zone, objects: cards.map((card) => card.handle) }
        : zone,
    ),
  };
}

describe("canonical match seats", () => {
  test("new handles and reversed zone order do not exchange adjacent mana sources", () => {
    const artifact = viewer.others[0]!;
    if (artifact.identity.kind !== "known") throw new Error("Missing artifact face");
    const signet = { ...artifact, handle: "a", identity: { ...artifact.identity, printingId: "signet" } };
    const ring = { ...artifact, handle: "b", identity: { ...artifact.identity, printingId: "ring" } };
    const initial = layoutTable(battlefield([signet, ring]), view, stage);
    const next = layoutTable(battlefield([
      { ...ring, handle: "c" }, { ...signet, handle: "d", tapped: true },
    ]), view, stage);
    // A tapped permanent takes more space, but remains on the same side.
    const before = initial.placements.find(p => p.key === "b")!.x - initial.placements.find(p => p.key === "a")!.x;
    const after = next.placements.find(p => p.key === "c")!.x - next.placements.find(p => p.key === "d")!.x;
    expect(before * after).toBeGreaterThan(0);
  });

  test("every seat keeps its neighbours and views the same table from its side", () => {
    for (let count = 2; count <= 6; count++) {
      const seats = Array.from({ length: count }, (_, i) => String(i));
      const canonical = tablePerspective(seats, seats[0]!).slots;
      for (const player of canonical) {
        const { slots, roomReversed } = tablePerspective(seats, player.seatId);
        expect(roomReversed).toBe(player.top);
        expect(slots.find((s) => s.seatId === player.seatId)?.top).toBe(false);
        for (const [index, slot] of slots.entries()) {
          const original = canonical[index]!;
          expect(slot.seatId).toBe(original.seatId);
          expect(slot.top).toBe(original.top !== roomReversed);
          expect(slot.colOffset).toBeCloseTo(original.colOffset * (roomReversed ? -1 : 1));
        }
      }
    }
  });

  test("opposite seats see the same mats, host and attachment rotated together", () => {
    const host = { ...viewer.front[0]!, handle: "host" };
    const equipment = {
      ...viewer.others[0]!, handle: "equip",
      attachedTo: { kind: "object" as const, handle: host.handle },
    };
    const state = battlefield([host, equipment]);
    const a = layoutTable(state, view, stage);
    const opposite = a.playmats.find((m) => m.y < stage.height / 2)!.seatId;
    const b = layoutTable({ ...state, viewerSeatId: opposite }, { kind: "seat", seatId: opposite }, stage);
    expect(a.roomReversed).not.toBe(b.roomReversed);
    for (const mat of a.playmats) {
      const other = b.playmats.find((m) => m.seatId === mat.seatId)!;
      expect(mat.x + other.x).toBeCloseTo(stage.width);
      expect(mat.y + other.y).toBeCloseTo(stage.height);
      expect(other.seatIndex).toBe(mat.seatIndex);
    }
    for (const key of ["host", "equip"]) {
      const first = a.placements.find((p) => p.key === key)!;
      const second = b.placements.find((p) => p.key === key)!;
      expect(first.x + second.x).toBeCloseTo(stage.width);
      expect(first.y + second.y).toBeCloseTo(stage.height);
    }
  });
});

describe("local hand continuity", () => {
  function withHand(cards: PlayerObject[]): PlayerSnapshot {
    const handZone = viewer.hand[0]!.zone;
    return {
      ...snapshot,
      visibleObjects: [
        ...snapshot.visibleObjects.filter((card) => card.zone !== handZone),
        ...cards,
      ],
      zones: snapshot.zones.map((zone) =>
        zone.handle === handZone && zone.visibility !== "hidden"
          ? { ...zone, objects: cards.map((card) => card.handle) }
          : zone,
      ),
      players: snapshot.players.map((player) =>
        player.seatId === seat
          ? { ...player, handCount: String(cards.length) }
          : player,
      ),
    };
  }

  const keys = (layout: ReturnType<typeof layoutTable>) =>
    layout.placements
      .filter((p) => p.zone === "hand" && p.seatId === seat)
      .map((p) => p.object?.handle);

  test("passing priority keeps slots but uses the newly issued action handles", () => {
    const initial = layoutTable(snapshot, view, stage);
    const fresh = viewer.hand.map((card, i) => ({
      ...card,
      handle: "new-" + i,
    }));
    const reversed = withHand([...fresh].reverse());
    const updated = layoutTable(
      reversed,
      { kind: "overview" },
      stage,
      0,
      undefined,
      initial.handOrder,
    );
    expect(keys(updated)).toEqual(fresh.map((card) => card.handle));
    expect(updated.handOrder).toBe(initial.handOrder);
    expect(seatBoard(reversed, seat).hand[0]).toBe(fresh.at(-1)!);
    const reset = {
      ...reversed,
      basis: { ...reversed.basis, gameId: "another-game" },
    };
    expect(
      keys(layoutTable(reset, view, stage, 0, undefined, initial.handOrder)),
    ).toEqual(fresh.map((card) => card.handle).reverse());
  });

  test("removed cards leave, duplicates keep distinct handles and new draws join at the right", () => {
    const [first, second, draw, removed] = viewer.hand;
    const initial = layoutTable(
      withHand([first!, second!, { ...first!, handle: "copy" }, removed!]),
      view,
      stage,
    );
    const next = withHand([
      draw!,
      { ...first!, handle: "a" },
      { ...first!, handle: "b" },
      second!,
    ]);
    expect(
      keys(layoutTable(next, view, stage, 0, undefined, initial.handOrder)),
    ).toEqual(["a", second!.handle, "b", draw!.handle]);
    expect(
      layoutTable(withHand([]), view, stage, 0, undefined, initial.handOrder)
        .handOrder,
    ).toBeUndefined();
  });

  test("a partially concealed hand discards prior visual order", () => {
    const previous = layoutTable(snapshot, view, stage).handOrder;
    const partial = withHand([...viewer.hand].reverse());
    const hand = partial.zones.find(
      (zone) => zone.zoneType === "hand" && zone.ownerSeatId === seat,
    );
    if (hand?.visibility !== "visible") throw new Error("Expected visible hand");
    partial.zones[partial.zones.indexOf(hand)] = {
      ...hand,
      visibility: "mixed",
      hiddenCount: "1",
      objects: hand.objects.slice(1),
    };
    const layout = layoutTable(partial, view, stage, 0, undefined, previous);
    expect(layout.handOrder).toBeUndefined();
    expect(keys(layout).slice(0, -1)).toEqual(hand.objects.slice(1));
  });
});

describe("fixed mat geometry", () => {
  test("two rows per seat, with a smaller back row aligned with the mirrored piles", () => {
    const layout = layoutTable(snapshot, view, stage);
    const mat = layout.playmats[0]!;
    const unit = mat.height / 14;
    expect((mat.height * 32) / stage.height).toBeCloseTo(12.1);
    for (const [row, offset, scale] of [
      [viewer.front, -2.05, 1],
      [viewer.others, 4.2625, 0.88],
      [viewer.lands, 4.2625, 0.88],
    ] as const) {
      for (const card of row) {
        const p = layout.placements.find((entry) => entry.key === card.handle || entry.group?.includes(card))!;
        expect((p.y - mat.y) / unit).toBeCloseTo(offset);
        expect(p.rearRow).toBe(row !== viewer.front);
        expect(p.width / unit).toBeCloseTo(2.62 * scale);
        expect((p.width * CARD_RATIO) / unit).toBeCloseTo(3.65 * scale);
      }
    }
    for (const id of [seat, far]) {
      const sign = id === seat ? 1 : -1;
      const m = layout.playmats.find((entry) => entry.seatId === id)!;
      for (const [pile, x, y] of [
        ["graveyard", -8.58, 4.2625],
        ["library", -5.74, 4.2625],
      ] as const) {
        const p = layout.placements.find(
          (entry) => entry.kind === pile && entry.seatId === id,
        )!;
        expect((p.x - m.x) / unit).toBeCloseTo(sign * x);
        expect((p.y - m.y) / unit).toBeCloseTo(sign * y);
      }
      expect(layout.placements.some(p => p.kind === "exile" && p.seatId === id)).toBeFalse();
    }
  });

  test.each([2, 3, 4, 5, 6])("all %i places share one gap and fit within the table", (count) => {
    const players = Array.from({ length: count }, (_, i) =>
      snapshot.players[i] ?? { ...snapshot.players[0]!, seatId: `extra-${i}` },
    );
    for (const viewport of [stage, { width: 390, height: 740 }]) {
      const { playmats } = layoutTable({ ...snapshot, players }, view, viewport);
      const scale = 32 / viewport.height;
      expect(playmats).toHaveLength(count);
      for (const mat of playmats) {
        const row = playmats.filter((other) => other.y === mat.y && other !== mat);
        const offset = Math.abs(mat.x - viewport.width / 2);
        expect((offset + mat.width / 2) * scale).toBeLessThan(TABLE_LENGTH / 2);
        expect((Math.abs(mat.y - viewport.height / 2) * 2 - mat.height) * scale).toBeCloseTo(MAT_GAP);
        expect(TABLE_DEPTH / 2 - mat.height * scale - MAT_GAP / 2).toBeCloseTo(2.09);
        for (const other of row) expect(Math.abs(mat.x - other.x)).toBeGreaterThan(mat.width);
        if (count % 2 === 0) {
          expect(playmats.some((other) => other.y !== mat.y && other.x === mat.x)).toBeTrue();
        }
      }
    }
  });

  test.each([2, 3, 4, 5, 6])("every perspective preserves the approved pile positions at %i seats", count => {
    const players = Array.from({ length: count }, (_, index) =>
      snapshot.players[index] ?? { ...snapshot.players[0]!, seatId: `extra-${index}` });
    const publicCards = players.flatMap(({ seatId }, i) => ["graveyard", "exile"].map(zone => ({
      ...viewer.hand[0]!, ownerSeatId: seatId, handle: `${zone}-${i}`, zone: zone === "exile" ? "out" : `grave-${i}`,
    })));
    const zones: PlayerSnapshot["zones"] = [
      ...snapshot.zones.filter(zone => zone.zoneType !== "graveyard" && zone.zoneType !== "exile"),
      ...players.map(({ seatId }, i) => ({
        zoneType: "graveyard" as const, ownerSeatId: seatId, handle: `grave-${i}`,
        visibility: "visible" as const, orderKnown: true, objects: [`graveyard-${i}`],
      })),
      { zoneType: "exile", ownerSeatId: null, handle: "out", visibility: "visible",
        orderKnown: false, objects: players.map((_, i) => `exile-${i}`) },
    ];
    for (const { seatId: viewerSeatId } of players) {
      const game = { ...snapshot, players, viewerSeatId, zones, visibleObjects: [...snapshot.visibleObjects, ...publicCards] };
      for (const viewport of [stage, { width: 390, height: 844 }]) {
        for (const camera of [{ kind: "overview" }, { kind: "seat", seatId: viewerSeatId }] as const) {
          const { playmats, placements } = layoutTable(game, camera, viewport);
          for (const mat of playmats) {
            const unit = mat.height / 14 * (mat.y > viewport.height / 2 ? 1 : -1);
            for (const [kind, x] of [["library", -5.74], ["graveyard", -8.58], ["exile", -9.095]] as const) {
              const pile = placements.find(p => p.seatId === mat.seatId && p.kind === kind)!;
              expect((pile.x - mat.x) / unit).toBeCloseTo(x, 6);
              expect((pile.y - mat.y) / unit).toBeCloseTo(4.2625, 6);
            }
          }
        }
      }
    }
  });

  test("the duel gap and physical mat dimensions survive viewport changes", () => {
    const duel = { ...snapshot, players: snapshot.players.slice(0, 2) };
    for (const viewport of [
      stage,
      { width: 320, height: 568 },
      { width: 844, height: 390 },
    ]) {
      const { playmats } = layoutTable(duel, view, viewport);
      const [near, far] = playmats;
      expect((near!.height * 32) / viewport.height).toBeCloseTo(12.1);
      expect(
        ((near!.y - far!.y - near!.height) * 32) / viewport.height,
      ).toBeCloseTo(0.42);
    }
  });

  test("matching lands overlap in compact groups and split when tapped", () => {
    const positions = (count: number, mask: number) => {
      const cards = Array.from({ length: count }, (_, index) => ({
        ...viewer.lands[0]!,
        handle: "mana-" + index,
        tapped: Boolean(mask & (1 << index)),
      }));
      const table = layoutTable(battlefield(cards), view, stage);
      return cards.map((card) => {
        const p = table.placements.find((entry) => entry.key === card.handle)!;
        expect(p.rotate).toBe(card.tapped ? 90 : 0);
        return [p.x, p.y];
      });
    };
    expect(positions(1, 1)).toEqual(positions(1, 0));
    const row = positions(3, 0).map(([x]) => x!).sort((a, b) => a - b);
    const step = row[1]! - row[0]!;
    expect(step).toBeGreaterThan(0);
    expect(row[2]! - row[1]!).toBeCloseTo(step);
    const mat = layoutTable(snapshot, view, stage).playmats[0]!;
    expect(row[2]!).toBeLessThan(mat.x);
    expect(row[2]! - row[0]!).toBeLessThan(mat.width * 2.62 / 24);
    const split = positions(2, 1);
    expect(Math.abs(split[0]![0]! - split[1]![0]!)).toBeGreaterThan(mat.width * 3.135 * 0.88 / 24);
  });

  test("all artifacts including mana rocks sit on the right, animated lands in front", () => {
    const land = viewer.lands[0]!;
    const vial = viewer.others[0]!;
    const rock = { ...vial, handle: "rock", abilities: land.abilities };
    const animated = {
      ...land, handle: "animated",
      publicProperties: { ...land.publicProperties!, cardTypes: ["land", "creature"] },
    } satisfies PlayerObject;
    const { placements, playmats } = layoutTable(battlefield([land, rock, vial, animated]), view, stage);
    const at = (card: PlayerObject) => placements.find(p => p.key === card.handle)!;
    const mat = playmats[0]!;
    expect(at(rock).x).toBeGreaterThan(mat.x);
    expect(at(rock).y).toBe(at(land).y);
    expect(at(vial).x).toBeGreaterThan(mat.x);
    expect(at(vial).y).toBe(at(land).y);
    expect(at(animated).x).toBeCloseTo(mat.x);
    expect(at(animated).y).toBeLessThan(at(vial).y);
  });

  test("48 lands occupy two counted stacks with all handles available for inspection", () => {
    const cards = Array.from({ length: 48 }, (_, i) => ({
      ...viewer.lands[0]!,
      handle: "land-" + i,
      tapped: i % 3 === 0,
    }));
    const { placements, playmats } = layoutTable(
      battlefield(cards),
      view,
      stage,
    );
    const mat = playmats[0]!;
    const lands = placements.filter((p) => p.zone === "battlefield");
    expect(lands).toHaveLength(6);
    const stacks = lands.filter(p => p.landStack);
    expect(stacks.map(p => p.landStack!.count)).toEqual([32, 16]);
    expect(stacks.map(p => p.landStack!.folded.length)).toEqual([29, 13]);
    expect(new Set(stacks.flatMap(p => p.group))).toEqual(new Set(cards));
    expect(lands.reduce((depth, p) => depth + (p.thickness ?? 1), 0)).toBeLessThanOrEqual(6);
    const library = placements.find(
      (p) => p.seatId === seat && p.kind === "library",
    )!;
    let lastEdge = -Infinity;
    for (const p of lands) {
      expect(p.group).toContain(p.object!);
      if (p.landStack) expect(p.landStack.count).toBe(p.group!.length);
      expect(p.group!.every((card) => card.tapped === p.object!.tapped)).toBe(
        true,
      );
      const half = (p.width * (p.rotate === 90 ? CARD_RATIO : 1)) / 2;
      // Each later card sits above the previous card, so it must leave
      // some of the previous card's leading edge available to click.
      expect(p.x - half).toBeGreaterThan(lastEdge);
      lastEdge = p.x - half;
      expect(p.x - half).toBeGreaterThan(library.x + library.width / 2);
      expect(p.x + half).toBeLessThan(mat.x + mat.width / 2);
    }
    expect(lands.every(p => p.x < mat.x + mat.width * 0.1)).toBeTrue();
  });

  test("land stacks separate differing abilities, counters, attachments and selected copies", () => {
    const cards = Array.from({ length: 6 }, (_, i) => ({
      ...viewer.lands[0]!, handle: "land-" + i,
    }));
    cards[2]!.abilities = cards[2]!.abilities.map(a => ({ ...a, exhausted: true }));
    cards[3]!.counters = [{ name: "charge", count: "1" }];
    const aura = { ...viewer.others[0]!, handle: "aura",
      attachedTo: { kind: "object" as const, handle: "land-4" } };
    const layout = layoutTable(battlefield([...cards, aura]), view, stage,
      0, undefined, undefined, undefined, card => card.handle === "land-5" ? "selected" : "");
    const groups = layout.placements.filter(p => p.landStack);
    expect(groups).toHaveLength(1);
    expect(groups[0]!.landStack).toEqual({ count: 2, folded: [] });
    expect(groups[0]!.group).toEqual(cards.slice(0, 2));
    expect(layout.placements.find(p => p.key === "land-4")?.group).toEqual([cards[4]!, aura]);
    const host = layout.placements.find(p => p.key === "land-4")!;
    expect(host.y).toBe(layout.placements.find(p => p.kind === "library" && p.seatId === seat)!.y);
    expect(layout.placements.find(p => p.key === "aura")!.y).toBeLessThan(host.y);
    for (const i of [2, 3, 5]) {
      expect(layout.placements.find(p => p.key === "land-" + i)?.group).toBeUndefined();
    }
  });

  test("distinct lands and artifacts share the rear baseline and shrink independently of combat", () => {
    for (const [left, right] of [[1, 18], [12, 10], [18, 1], [3, 3]] as const) {
      const cards = Array.from({ length: left + right }, (_, i) => ({
        ...(i < left ? viewer.lands[0]! : viewer.others[0]!),
        handle: "rear-" + i, tapped: i % 2 === 0,
        counters: [{ name: "charge", count: String(i + 1) }],
      }));
      const creature = viewer.front[0]!;
      const { placements } = layoutTable(battlefield([...cards, creature]), view, stage);
      const library = placements.find(p => p.seatId === seat && p.kind === "library")!;
      const front = placements.find(p => p.key === creature.handle)!;
      const rear = placements.filter(p => p.key.startsWith("rear-"));
      expect(rear).toHaveLength(cards.length);
      expect(front.width).toBeCloseTo(library.width);
      expect(rear[0]!.width).toBeLessThan(front.width * 0.88);
      const half = (p: typeof front) => p.width * (p.rotate ? CARD_RATIO : 1) / 2;
      let edge = library.x + library.width / 2;
      for (const card of rear) {
        expect(card.y).toBeCloseTo(library.y);
        expect(card.x - half(card)).toBeGreaterThan(edge);
        edge = card.x - half(card);
      }
      expect(Math.max(...rear.slice(0, left).map(p => p.x + half(p))))
        .toBeLessThan(Math.min(...rear.slice(left).map(p => p.x - half(p))));
    }
  });

  test("a full creature row leaves only the pet’s corner free", () => {
    const cards = Array.from({ length: 12 }, (_, i) => ({
      ...viewer.front[0]!, handle: "creature-" + i, tapped: i % 2 === 0,
    }));
    const layout = layoutTable(battlefield(cards), view, stage, 0, undefined, undefined, new Map([[seat, "pet"]]));
    const mat = layout.playmats[0]!;
    for (const p of layout.placements.filter(p => p.zone === "battlefield" && p.seatId === seat)) {
      expect(p.x + p.width * (p.rotate ? CARD_RATIO : 1) / 2).toBeLessThan(mat.x + mat.width * 0.32);
    }
  });

  test("host comes forward while its attachments remain individually addressable", () => {
    const host = { ...viewer.front[0]!, handle: "host" };
    const equipment = {
      ...viewer.others[0]!,
      handle: "equip",
      attachedTo: { kind: "object" as const, handle: host.handle },
    };
    const { placements } = layoutTable(
      battlefield([equipment, host]),
      view,
      stage,
    );
    const front = placements.find((p) => p.key === host.handle)!;
    const back = placements.find((p) => p.key === equipment.handle)!;
    expect(front.group).toEqual([host, equipment]);
    expect(back.group).toBe(front.group);
    expect(front.order).toBeGreaterThan(back.order);
    expect(front.y).toBeGreaterThan(back.y);
    expect(front.y - back.y).toBeLessThan(front.width * 0.25);
    expect(front.x).toBeGreaterThan(back.x);
  });

  test("token faces group only when their visible state matches", () => {
    const source = viewer.front[0]!;
    if (source.identity.kind !== "known")
      throw Error("Expected a visible creature");
    const identity = {
      ...source.identity,
      characteristics: {
        ...source.identity.characteristics,
        typeLine: "Token Creature",
      },
    };
    const cards = Array.from({ length: 3 }, (_, i) => ({
      ...source,
      identity,
      handle: "token-" + i,
      damageMarked: i === 2 ? "1" : "0",
    }));
    const { placements } = layoutTable(battlefield(cards), view, stage);
    expect(placements.find((p) => p.key === "token-0")?.group).toEqual(
      cards.slice(0, 2),
    );
    expect(placements.find((p) => p.key === "token-2")?.group).toBeUndefined();
    const combat = battlefield(cards);
    combat.turn = { ...combat.turn!, phase: "combat", step: "declare-blockers" };
    const row = layoutTable(combat, view, stage).placements.filter(p => p.key.startsWith("token-"));
    expect(row).toHaveLength(3);
    expect(row.every(p => !p.group)).toBe(true);
    expect(Math.abs(row[0]!.x - row[1]!.x)).toBeGreaterThanOrEqual(row[0]!.width);
  });
});

describe("viewer fan", () => {
  const commander = { ...viewer.hand[0]!, handle: "captain", zone: "cmd" };
  const playable = { ...viewer.hand[1]!, handle: "playable", zone: "out" };
  const blocked = { ...playable, handle: "blocked" };
  const foreign = { ...playable, handle: "foreign", ownerSeatId: far };
  const hidden = {
    ...playable,
    handle: "unknown",
    identity: { kind: "concealed" as const },
  };
  const exiled = [
    blocked,
    foreign,
    hidden,
    { ...playable, handle: "face-down", exiledFaceDown: true },
    { ...playable, handle: "foretold", foretoldOnTurn: "1" },
    playable,
  ];
  const testSnapshot: PlayerSnapshot = {
    ...snapshot,
    visibleObjects: [...snapshot.visibleObjects, commander, ...exiled],
    zones: [
      ...snapshot.zones.filter(
        (zone) => zone.zoneType !== "command" && zone.zoneType !== "exile",
      ),
      {
        zoneType: "command",
        handle: "cmd",
        ownerSeatId: null,
        visibility: "visible",
        objects: [commander.handle],
        orderKnown: false,
      },
      {
        zoneType: "exile",
        handle: "out",
        ownerSeatId: null,
        visibility: "visible",
        objects: exiled.map((card) => card.handle),
        orderKnown: false,
      },
    ],
  };
  const playableNow = (card: PlayerObject) => card !== blocked;

  test("exile peeks out on each player's left inside the mat, away from the library", () => {
    const { placements, playmats } = layoutTable(testSnapshot, view, stage);
    for (const id of [seat, far]) {
      const marker = placements.find(p => p.kind === "exile" && p.seatId === id)!;
      const grave = placements.find(p => p.kind === "graveyard" && p.seatId === id)!;
      const library = placements.find(p => p.kind === "library" && p.seatId === id)!;
      const sign = id === seat ? 1 : -1;
      expect(marker.rotate).toBe(90 * sign);
      expect(marker.y).toBe(grave.y);
      expect(marker.order).toBeLessThan(grave.order);
      const half = marker.width * CARD_RATIO / 2;
      const mat = playmats.find(m => m.seatId === id)!;
      expect(sign * marker.x - half).toBeGreaterThan(sign * mat.x - mat.width / 2);
      expect(sign * marker.x - half).toBeLessThan(sign * grave.x - grave.width / 2);
      expect(sign * marker.x + half).toBeCloseTo(sign * grave.x + grave.width / 2);
      expect(sign * marker.x + half).toBeLessThan(sign * library.x - library.width / 2);
      expect(marker.count).toBe(id === seat ? 5 : 1);
      expect(marker.object).toBeNull();
    }
  });

  test("exile shortcuts keep source identity and only show permitted local faces", () => {
    const { placements } = layoutTable(
      testSnapshot,
      view,
      stage,
      0,
      playableNow,
    );
    const local = placements.filter((p) => p.inHandFan);
    expect(local.map((p) => p.zone)).toEqual(["command", "exile"]);
    expect(local[1]!.object).toBe(playable);
    expect(local[0]!.x).toBeGreaterThan(local[1]!.x);
    expect(
      placements.filter((p) => p.zone === "hand" && !p.opponentFan),
    ).toHaveLength(viewer.hand.length);
    const denied = layoutTable(testSnapshot, view, stage);
    expect(
      denied.placements.filter((p) => p.inHandFan).map((p) => p.object),
    ).toEqual([commander]);
    expect(placements).toEqual(
      layoutTable(
        testSnapshot,
        { kind: "seat", seatId: far },
        stage,
        0,
        playableNow,
      ).placements,
    );
  });

  test("a continuing exile permission keeps its slot between priority windows", () => {
    const permitted = {
      ...testSnapshot,
      visibleObjects: testSnapshot.visibleObjects.map((card) =>
        card === playable ? { ...card, mayPlayFromExile: true } : card,
      ),
    };
    const { placements } = layoutTable(permitted, view, stage, 0, () => false);
    expect(placements.filter((p) => p.inHandFan).map((p) => p.key)).toEqual([
      commander.handle,
      playable.handle,
    ]);
  });

  test("both fans follow a curved edge and their shortcuts stay tucked into the arc", () => {
    const { placements, playmats } = layoutTable(
      testSnapshot,
      view,
      stage,
      0,
      playableNow,
    );
    for (const id of [seat, far]) {
      const mat = playmats.find((m) => m.seatId === id)!;
      const hand = placements.filter(
        (p) => p.seatId === id && p.zone === "hand",
      );
      const middle = hand[Math.floor(hand.length / 2)]!;
      const outer = hand[0]!;
      const sign = id === far ? -1 : 1;
      expect(outer.rotate).toBeLessThan(middle.rotate);
      expect((outer.y - middle.y) * sign).toBeGreaterThan(0);
      const extra = placements.find(
        (p) =>
          p.seatId === id &&
          (p.inHandFan || p.opponentFan) &&
          p.zone !== "hand",
      )!;
      expect(extra.rotate).toBeLessThan(outer.rotate);
      expect((extra.y - outer.y) * sign).toBeGreaterThan(0);
      expect((extra.y - outer.y) * sign).toBeLessThan(extra.width * 0.15);
      if (id === seat) {
        expect(Math.abs(middle.x - mat.x)).toBeLessThan(outer.width / 2);
        expect(
          stage.height - extra.y + (extra.width * CARD_RATIO) / 2,
        ).toBeGreaterThan(extra.width * 0.34);
      } else {
        expect(Math.abs(outer.y - mat.y)).toBeGreaterThan(mat.height / 2);
      }
    }
  });

  test("on phones the entire tilted fan clears the bottom controls", () => {
    for (const viewport of [
      { width: 320, height: 568 },
      { width: 390, height: 844 },
    ]) {
      const dock = 106;
      const { placements, clearBottom } = layoutTable(
        testSnapshot,
        view,
        viewport,
        dock,
        playableNow,
      );
      const fan = placements.filter(
        (p) => p.inHandFan || (p.zone === "hand" && !p.opponentFan),
      );
      expect(fan.some((p) => p.zone === "command")).toBe(true);
      expect(fan.some((p) => p.zone === "exile")).toBe(true);
      for (const p of fan) {
        const angle = (Math.abs(p.rotate) * Math.PI) / 180;
        const half =
          (p.width * (Math.sin(angle) + CARD_RATIO * Math.cos(angle))) / 2;
        expect(p.y + half).toBeLessThanOrEqual(viewport.height - dock + 0.01);
        expect(p.y - half).toBeGreaterThan(viewport.height - clearBottom);
      }
    }
  });

  test("hand slots divide overlap at the midpoint, including left shortcuts", () => {
    for (const viewport of [stage, { width: 390, height: 844 }]) {
      const { placements } = layoutTable(testSnapshot, view, viewport, 0, playableNow);
      const slots = handHitSlots(placements, false);
      const tucked = handHitSlots(placements, true);
      const fan = placements
        .filter((p) => !p.opponentFan && (p.inHandFan || p.zone === "hand"))
        .sort((a, b) => a.x - b.x);
      expect(slots.size).toBe(fan.length);
      expect(fan[0]?.inHandFan).toBe(true);
      for (const [i, p] of fan.entries()) {
        const slot = slots.get(p.key)!;
        expect(slot.left).toBeLessThan(p.x);
        expect(slot.right).toBeGreaterThan(p.x);
        expect(tucked.get(p.key)!.top).toBeCloseTo(slot.top + p.width * 0.24);
        const next = fan[i + 1];
        if (!next) continue;
        const adjacent = slots.get(next.key)!;
        expect(slot.right).toBeLessThanOrEqual(adjacent.left);
        if (p.zone === "hand" && next.zone === "hand") {
          expect(slot.right).toBeCloseTo((p.x + next.x) / 2);
          expect(slot.right).toBeCloseTo(adjacent.left);
        }
      }
    }
  });

  test("the replay transport lifts the fan and reserves the same space in the camera", () => {
    const stage = { width: 1440, height: 810 };
    const normal = layoutTable(testSnapshot, view, stage, 0, playableNow);
    const replay = layoutTable(testSnapshot, view, { ...stage, handBottomInset: 78 }, 0, playableNow);
    const fan = replay.placements.filter(p => p.zone === "hand" && !p.opponentFan);
    expect(fan.length).toBeGreaterThan(0);
    for (const card of fan) {
      const original = normal.placements.find(item => item.key === card.key)!;
      expect(card.y).toBeCloseTo(original.y - 78);
      expect(card.width).toBe(original.width);
    }
    expect(replay.clearBottom).toBeCloseTo(normal.clearBottom + 78);
  });

  test("the phase rail stays clear of the tilted rightmost hand card", () => {
    const viewport = { width: 980, height: 620, handRightInset: 260 };
    const { placements } = layoutTable(
      testSnapshot,
      view,
      viewport,
      0,
      playableNow,
    );
    for (const p of placements.filter(
      (p) => p.inHandFan || (p.zone === "hand" && !p.opponentFan),
    )) {
      const angle = (Math.abs(p.rotate) * Math.PI) / 180;
      const half =
        (p.width * (Math.cos(angle) + CARD_RATIO * Math.sin(angle))) / 2;
      expect(p.x + half).toBeLessThan(viewport.width - viewport.handRightInset);
      expect(p.x - half).toBeGreaterThan(0);
    }
  });

  test("opposing hands use anonymous slots, expose only projected faces and keep the exile pile", () => {
    const known = { ...foreign, handle: "visible", zone: "other-hand" };
    const concealed = {
      ...hidden,
      handle: "sensitive",
      ownerSeatId: far,
      zone: "other-hand",
    };
    const mixed: PlayerSnapshot = {
      ...testSnapshot,
      visibleObjects: [...testSnapshot.visibleObjects, known, concealed],
      zones: testSnapshot.zones.map((zone) =>
        zone.zoneType === "hand" && zone.ownerSeatId === far
          ? {
              zoneType: "hand",
              handle: "other-hand",
              ownerSeatId: far,
              visibility: "mixed",
              hiddenCount: String(seatBoard(testSnapshot, far).handCount - 2),
              objects: [known.handle, concealed.handle],
              orderKnown: false,
            }
          : zone,
      ),
    };
    const { placements, playmats } = layoutTable(mixed, view, stage);
    const mat = playmats.find((m) => m.seatId === far)!;
    const fan = placements.filter((p) => p.seatId === far && p.opponentFan);
    const hand = fan.filter((p) => p.zone === "hand");
    expect(hand).toHaveLength(seatBoard(mixed, far).handCount);
    expect(hand.filter((p) => p.kind === "card").map((p) => p.object)).toEqual([
      known,
    ]);
    expect(
      hand
        .filter((p) => p.kind === "back")
        .every((p) => p.object === null && !p.key.includes("sensitive")),
    ).toBe(true);
    expect(fan.every((p) => p.y < mat.y - mat.height / 2)).toBe(true);
    expect(
      fan.every(
        (p) =>
          Math.abs(p.x - mat.x) + p.width / 2 <=
          mat.width / 2 + 1e-6,
      ),
    ).toBe(true);
    expect(fan.find((p) => p.zone === "exile")?.object).toBe(foreign);
    expect(
      placements.find((p) => p.seatId === far && p.kind === "exile")?.count,
    ).toBe(1);
    expect(new Set(placements.map((p) => p.key)).size).toBe(placements.length);
    const withPet = layoutTable(mixed, view, stage, 0, undefined, undefined, new Map([[far, "pet"]]));
    const besidePet = withPet.placements.filter(p => p.seatId === far && p.opponentFan);
    expect(besidePet).toEqual(fan);
  });

  test("the entire strip fits narrow, wide and short screens, including rotated edges", () => {
    for (const viewport of [
      stage,
      { width: 320, height: 568 },
      { width: 844, height: 390 },
    ]) {
      const { placements, clearBottom } = layoutTable(
        testSnapshot,
        view,
        viewport,
        0,
        playableNow,
      );
      for (const p of placements.filter(
        (p) => p.inHandFan || (p.zone === "hand" && !p.opponentFan),
      )) {
        const angle = (Math.abs(p.rotate) * Math.PI) / 180;
        const half =
          (p.width * (Math.cos(angle) + CARD_RATIO * Math.sin(angle))) / 2;
        expect(p.x - half).toBeGreaterThan(0);
        expect(p.x + half).toBeLessThan(viewport.width);
        expect(p.y - (p.width * CARD_RATIO) / 2).toBeGreaterThan(
          viewport.height - clearBottom,
        );
      }
    }
  });
});
