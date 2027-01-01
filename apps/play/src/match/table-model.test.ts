import { MAT_GAP, TABLE_DEPTH, TABLE_LENGTH } from "@spellwake/game-scene/table-dimensions";
import { describe, expect, test } from "bun:test";
import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import { previewSnapshot } from "./preview-table";
import { CARD_RATIO, handHitSlots, layoutTable, moveHandOrder, seatBoard, tablePerspective, tableSeatOrder } from "./table-model";
import { cardInsertion, moved } from "./card-order";
import { pulledSeat } from "./table-navigation";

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
  test("only a revealed companion joins the commander display", () => {
    const chosen = { ...viewer.hand[0]!, handle: "chosen", revealedCompanion: true };
    const other = { ...viewer.hand[0]!, handle: "other" };
    const hand = snapshot.zones.find(z => z.zoneType === "hand" && z.ownerSeatId === seat);
    if (!hand || hand.visibility === "hidden") throw new Error("Missing viewer hand");
    const updated: PlayerSnapshot = {
      ...snapshot,
      visibleObjects: [...snapshot.visibleObjects, chosen, other],
      zones: [...snapshot.zones, {
        ...hand, zoneType: "outside-the-game", handle: "outside", objects: ["chosen", "other"],
      }],
    };
    expect(seatBoard(updated, seat).command).toEqual([...viewer.command, chosen]);
  });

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

  test("a block and its damage stay on the same copy across combat revisions", () => {
    const creature = viewer.front[0]!;
    const pair = (first: string, second: string, damaged: boolean) => {
      const blocked = { ...creature, handle: first, tapped: true, damageMarked: damaged ? "1" : "0" };
      const free = { ...creature, handle: second, tapped: true };
      const blocker = { ...creature, ownerSeatId: far, controllerSeatId: far, handle: "blocker" };
      const state = battlefield(damaged ? [blocked, free] : [free, blocker, blocked]);
      state.combat = {
        attackers: [first, second].map(attacker => ({
          attacker, defender: { kind: "seat" as const, seatId: far },
        })),
        blockers: damaged ? [] : [{ blocker: blocker.handle, attackers: [first] }],
      };
      const { placements } = layoutTable(state, view, stage);
      return placements.find(p => p.key === first)!.x - placements.find(p => p.key === second)!.x;
    };
    expect(pair("b", "a", false) * pair("c", "d", true)).toBeGreaterThan(0);
  });

  test("identical blockers keep their declared order when handles change", () => {
    const creature = viewer.front[0]!;
    const state = battlefield(["a", "b", "c"].map(handle => ({ ...creature, handle })));
    state.combat = { blockers: ["c", "a"].map(blocker => ({ blocker, attackers: ["other"] })) };
    const { placements } = layoutTable(state, view, stage);
    const x = (key: string) => placements.find(p => p.key === key)!.x;
    expect(x("c")).toBeLessThan(x("a"));
    expect(x("a")).toBeLessThan(x("b"));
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

  test("6-player Emperor places each Emperor on the center throne flanked by teammates", () => {
    const emperorPlayers = [
      { seatId: "t0-ltL", emperorPosition: 0, teamId: 0 },
      { seatId: "t0-emp", emperorPosition: 1, teamId: 0 },
      { seatId: "t0-ltR", emperorPosition: 2, teamId: 0 },
      { seatId: "t1-ltL", emperorPosition: 3, teamId: 1 },
      { seatId: "t1-emp", emperorPosition: 4, teamId: 1 },
      { seatId: "t1-ltR", emperorPosition: 5, teamId: 1 },
    ];
    const ordered = tableSeatOrder(emperorPlayers);
    const fromTeam0 = tablePerspective(ordered, "t0-emp").slots;
    expect(fromTeam0.find((s) => s.seatId === "t0-emp")).toEqual({ seatId: "t0-emp", colOffset: 0, top: false });
    expect(fromTeam0.find((s) => s.seatId === "t0-ltL")).toEqual({ seatId: "t0-ltL", colOffset: -1, top: false });
    expect(fromTeam0.find((s) => s.seatId === "t0-ltR")).toEqual({ seatId: "t0-ltR", colOffset: 1, top: false });
    expect(fromTeam0.find((s) => s.seatId === "t1-emp")).toEqual({ seatId: "t1-emp", colOffset: 0, top: true });
    const fromTeam1 = tablePerspective(ordered, "t1-emp").slots;
    expect(fromTeam1.find((s) => s.seatId === "t1-emp")).toEqual({ seatId: "t1-emp", colOffset: 0, top: false });
    expect(fromTeam1.find((s) => s.seatId === "t1-ltL")).toEqual({ seatId: "t1-ltL", colOffset: -1, top: false });
    expect(fromTeam1.find((s) => s.seatId === "t1-ltR")).toEqual({ seatId: "t1-ltR", colOffset: 1, top: false });
    expect(fromTeam1.find((s) => s.seatId === "t0-emp")).toEqual({ seatId: "t0-emp", colOffset: 0, top: true });
  });

  test("4-player 2HG seats teammates side-by-side while Alternating Teams keeps diagonal seating", () => {
    const twoHg = [
      { seatId: "a0", teamId: 0 },
      { seatId: "a1", teamId: 0 },
      { seatId: "b0", teamId: 1 },
      { seatId: "b1", teamId: 1 },
    ];
    const hgOrder = tableSeatOrder(twoHg);
    const fromA = tablePerspective(hgOrder, "a0").slots;
    expect(fromA.find((s) => s.seatId === "a0")?.top).toBe(false);
    expect(fromA.find((s) => s.seatId === "a1")?.top).toBe(false);
    expect(fromA.find((s) => s.seatId === "b0")?.top).toBe(true);
    expect(fromA.find((s) => s.seatId === "b1")?.top).toBe(true);

    const alternating = [
      { seatId: "a0", teamId: 0, teamPosition: 0 },
      { seatId: "b0", teamId: 1, teamPosition: 1 },
      { seatId: "a1", teamId: 0, teamPosition: 2 },
      { seatId: "b1", teamId: 1, teamPosition: 3 },
    ];
    const altOrder = tableSeatOrder(alternating);
    const fromAlt = tablePerspective(altOrder, "a0").slots;
    expect(fromAlt.find((s) => s.seatId === "a0")?.top).toBe(false);
    expect(fromAlt.find((s) => s.seatId === "a1")?.top).toBe(true);
  });

  test("Giant teammates share one side even when they joined alternately", () => {
    for (const count of [4, 6]) {
      const players = snapshot.players.slice(0, count).map((p, i) => ({
        ...p, teamPosition: i, teamId: i % 2, sharedTeamLife: true,
      }));
      for (const player of players) {
        const { playmats } = layoutTable(
          { ...snapshot, players, viewerSeatId: player.seatId },
          { kind: "seat", seatId: player.seatId }, stage,
        );
        for (const mat of playmats) {
          const owner = players.find((p) => p.seatId === mat.seatId)!;
          expect(mat.y > stage.height / 2).toBe(owner.teamId === player.teamId);
        }
      }
    }
  });

  test("camera pulls follow the same Emperor seats as the table", () => {
    const players = snapshot.players.map((p, i) => ({
      ...p, emperorPosition: i, teamId: Math.floor(i / 3),
    }));
    const emperor = players[1]!.seatId;
    const { slots } = layoutTable(
      { ...snapshot, players, viewerSeatId: emperor },
      { kind: "seat", seatId: emperor }, stage,
    );
    expect(pulledSeat(slots, emperor, 210, 0, 800, null)).toBe(players[0]!.seatId);
    expect(pulledSeat(slots, emperor, -210, 0, 800, null)).toBe(players[2]!.seatId);
    expect(pulledSeat(slots, emperor, 0, 151, 800, null)).toBe(players[4]!.seatId);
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

  test("dragging across the hand shifts neighbours before a local reorder and survives a pass", () => {
    const layout = layoutTable(snapshot, view, stage);
    const slots = layout.placements.filter((p) => p.zone === "hand" && p.seatId === seat);
    const first = slots[0]!;
    const target = slots[2]!;
    expect(cardInsertion(slots, "other", target.x)).toBeNull();
    expect(cardInsertion(slots, first.key, first.x)).toBeNull();
    const preview = cardInsertion(slots, first.key, target.x)!;
    expect(preview.positions.get(first.key)).toBe(target);
    expect(preview.positions.get(slots[1]!.key)).toBe(first);
    expect(preview.positions.has(slots[3]!.key)).toBe(false);
    const order = layout.handOrder!;
    const reordered = { ...order, faces: moved(order.faces, preview.from, preview.to) };
    const fresh = viewer.hand.map((card, i) => ({ ...card, handle: "fresh-" + i }));
    const next = layoutTable(withHand(fresh), view, stage, 0, undefined, reordered);
    expect(next.handOrder).toBe(reordered);
    expect(keys(next).slice(0, 3)).toEqual(["fresh-1", "fresh-2", "fresh-0"]);
    expect(keys(layout)[0]).toBe(first.key);
  });

  test("wrapped trigger order uses both axes and keeps the original hit slots", () => {
    const slots = ["a", "b", "c", "d"].map((key, i) => ({
      key, x: (i % 2) * 100, y: Math.floor(i / 2) * 150,
    }));
    const preview = cardInsertion(slots, "d", 10, 20)!;
    expect(preview.to).toBe(0);
    expect(preview.positions.get("b")).toBe(slots[2]!);
    expect(preview.positions.get("c")).toBe(slots[3]!);
    expect(cardInsertion(slots, "d", 0, 130)?.to).toBe(2);
    expect(slots.map(slot => slot.key)).toEqual(["a", "b", "c", "d"]);
  });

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

  test("manual hand reorder preserves visualIds and newly drawn identical cards append instead of stealing departed slots", () => {
    const [cardA, cardB] = viewer.hand;
    const c1 = { ...cardA!, handle: "h1" };
    const c2 = { ...cardB!, handle: "h2" };
    const c3 = { ...cardA!, handle: "h3" };
    const vis1 = new Map<string, string>([
      ["h1", "vc.1"],
      ["h2", "vc.2"],
      ["h3", "vc.3"],
    ]);
    const initial = layoutTable(
      withHand([c1, c2, c3]),
      view,
      stage,
      0,
      undefined,
      undefined,
      undefined,
      undefined,
      (h) => vis1.get(h),
    );
    expect(keys(initial)).toEqual(["h1", "h2", "h3"]);

    // Manual reorder: move slot 0 ("vc.1") after slot 2 -> [vc.2, vc.3, vc.1]
    const reordered = moveHandOrder(initial.handOrder!, 0, 2);
    const afterReorder = layoutTable(
      withHand([
        { ...cardA!, handle: "h1-rot" },
        { ...cardB!, handle: "h2-rot" },
        { ...cardA!, handle: "h3-rot" },
      ]),
      view,
      stage,
      0,
      undefined,
      reordered,
      undefined,
      undefined,
      (h) =>
        ({ "h1-rot": "vc.1", "h2-rot": "vc.2", "h3-rot": "vc.3" })[h],
    );
    expect(keys(afterReorder)).toEqual(["h2-rot", "h3-rot", "h1-rot"]);

    // Card "vc.1" departs and an identically printed card "vc.4" is drawn ->
    // "vc.4" must append at the right ([vc.2, vc.3, vc.4]), never steal a departed slot.
    const c4 = { ...cardA!, handle: "h4-new" };
    const vis2 = new Map<string, string>([
      ["h4-new", "vc.4"],
      ["h2-rot2", "vc.2"],
      ["h3-rot2", "vc.3"],
    ]);
    const afterDraw = layoutTable(
      withHand([
        c4,
        { ...cardB!, handle: "h2-rot2" },
        { ...cardA!, handle: "h3-rot2" },
      ]),
      view,
      stage,
      0,
      undefined,
      afterReorder.handOrder,
      undefined,
      undefined,
      (h) => vis2.get(h),
    );
    expect(keys(afterDraw)).toEqual(["h2-rot2", "h3-rot2", "h4-new"]);
  });
});

describe("fixed mat geometry", () => {
  test("both rows use full-size cards with room to spare", () => {
    const layout = layoutTable(snapshot, view, stage);
    const mat = layout.playmats[0]!;
    const unit = mat.height / 14;
    expect((mat.height * 32) / stage.height).toBeCloseTo(12.1);
    for (const [row, offset] of [
      [viewer.front, -0.2],
      [viewer.others, 4.075],
      [viewer.lands, 4.075],
    ] as const) {
      for (const card of row) {
        const p = layout.placements.find((entry) => entry.key === card.handle || entry.group?.includes(card))!;
        expect((p.y - mat.y) / unit).toBeCloseTo(offset);
        expect(p.rearRow).toBe(row !== viewer.front);
        expect(p.width / unit).toBeCloseTo(2.62);
        expect((p.width * CARD_RATIO) / unit).toBeCloseTo(3.65);
      }
    }
    for (const id of [seat, far]) {
      const sign = id === seat ? 1 : -1;
      const m = layout.playmats.find((entry) => entry.seatId === id)!;
      for (const [pile, x, y] of [
        ["graveyard", -10.025, 4.59],
        ["library", -6.59, 4.075],
      ] as const) {
        const p = layout.placements.find(
          (entry) => entry.kind === pile && entry.seatId === id,
        )!;
        expect((p.x - m.x) / unit).toBeCloseTo(sign * x);
        expect((p.y - m.y) / unit).toBeCloseTo(sign * y);
        const inset = m.height / 2 - sign * (p.y - m.y) - p.width * (p.rotate ? 1 : CARD_RATIO) / 2;
        expect(inset / unit).toBeCloseTo(1.1);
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
            for (const [kind, x, y] of [
              ["library", -6.59, 4.075], ["graveyard", -10.025, 4.59], ["exile", -9.59, 4.075],
            ] as const) {
              const pile = placements.find(p => p.seatId === mat.seatId && p.kind === kind)!;
              expect((pile.x - mat.x) / unit).toBeCloseTo(x, 6);
              expect((pile.y - mat.y) / unit).toBeCloseTo(y, 6);
              expect(pile.rotate).toBe(kind === "graveyard" ? -90 * Math.sign(unit) : 0);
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

  test("tapping one or several lands preserves every pivot in a normal mana row", () => {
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
    for (const count of [1, 2, 3, 4, 5, 6, 7]) {
      const rest = positions(count, 0);
      expect(new Set(rest.map(([x]) => x)).size).toBe(count);
      for (const mask of [1, 2, 5, (1 << count) - 1]) expect(positions(count, mask)).toEqual(rest);
    }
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

  test("48 matching lands keep one stable counted stack independent of tapped state", () => {
    const cards = Array.from({ length: 48 }, (_, i) => ({
      ...viewer.lands[0]!,
      handle: "land-" + i,
      tapped: i % 3 === 0,
    }));
    const untapped = cards.map((card) => ({ ...card, tapped: false }));
    const { placements: restPlacements } = layoutTable(
      battlefield(untapped),
      view,
      stage,
    );
    const { placements, playmats } = layoutTable(
      battlefield(cards),
      view,
      stage,
    );
    const mat = playmats[0]!;
    const lands = placements.filter((p) => p.zone === "battlefield");
    const restLands = restPlacements.filter((p) => p.zone === "battlefield");
    expect(lands).toHaveLength(3);
    const stacks = lands.filter((p) => p.landStack);
    expect(stacks.map((p) => p.landStack!.count)).toEqual([48]);
    expect(stacks.map((p) => p.landStack!.folded.length)).toEqual([45]);
    expect(new Set(stacks.flatMap((p) => p.group))).toEqual(new Set(cards));
    expect(lands.reduce((depth, p) => depth + (p.thickness ?? 1), 0)).toBeLessThanOrEqual(6);
    // Every visible land keeps the exact same physical (x, y) pivot independent of tapped state.
    expect(lands.map((p) => [p.key, p.x, p.y])).toEqual(
      restLands.map((p) => [p.key, p.x, p.y]),
    );
    const library = placements.find(
      (p) => p.seatId === seat && p.kind === "library",
    )!;
    let lastEdge = -Infinity;
    for (const p of lands) {
      expect(p.group).toContain(p.object!);
      if (p.landStack) expect(p.landStack.count).toBe(p.group!.length);
      expect(p.rotate).toBe(p.object!.tapped ? 90 : 0);
      const half = (p.width * (p.rotate === 90 ? CARD_RATIO : 1)) / 2;
      // Each later card sits above the previous card, so it must leave
      // some of the previous card's leading edge available to click.
      expect(p.x - half).toBeGreaterThan(lastEdge);
      lastEdge = p.x - half;
      expect(p.x - half).toBeGreaterThan(library.x + library.width / 2);
      expect(p.x + half).toBeLessThan(mat.x + mat.width / 2);
    }
    expect(lands.every((p) => p.x < mat.x + mat.width * 0.1)).toBeTrue();
  });

  test("tapping lands in a crowded mixed mana row preserves group membership and every pivot", () => {
    const mountain = viewer.lands[0]!;
    if (mountain.identity.kind !== "known") throw new Error("Missing land face");
    const island: PlayerObject = {
      ...mountain,
      identity: {
        ...mountain.identity,
        definitionId: "def-island",
        printingId: "print-island",
        characteristics: {
          ...mountain.identity.characteristics,
          name: "Island",
          typeLine: "Basic Land — Island",
        },
        currentNames: ["Island"],
      },
    };
    const build = (tappedHandles: ReadonlySet<string>) => {
      const cards = [
        ...Array.from({ length: 6 }, (_, i) => ({
          ...mountain,
          handle: `m-${i}`,
          tapped: tappedHandles.has(`m-${i}`),
        })),
        ...Array.from({ length: 6 }, (_, i) => ({
          ...island,
          handle: `u-${i}`,
          tapped: tappedHandles.has(`u-${i}`),
        })),
      ];
      return layoutTable(battlefield(cards), view, stage)
        .placements.filter((p) => p.zone === "battlefield")
        .map((p) => ({
          key: p.key,
          x: p.x,
          y: p.y,
          rotate: p.rotate,
          groupSize: p.group?.length ?? 1,
        }));
    };
    const untouched = build(new Set());
    const tappedSubset = build(new Set(["m-0", "m-2", "u-1", "u-4"]));
    expect(tappedSubset.map(({ key, x, y, groupSize }) => ({ key, x, y, groupSize }))).toEqual(
      untouched.map(({ key, x, y, groupSize }) => ({ key, x, y, groupSize })),
    );
    expect(tappedSubset.find((p) => p.key === "m-0")?.rotate).toBe(90);
    expect(tappedSubset.find((p) => p.key === "m-1")?.rotate).toBe(0);
    expect(tappedSubset.find((p) => p.key === "u-1")?.rotate).toBe(90);
  });

  test("committed targets stay distinct until the stack clears", () => {
    const cards = Array.from({ length: 10 }, (_, i) => ({
      ...viewer.lands[0]!, handle: "copy-" + i,
    }));
    const board = battlefield(cards);
    const pending = layoutTable({ ...board, stack: [{
      handle: "pending", controllerSeatId: seat, sourceObject: null, label: "Ability",
      targets: cards.slice(0, 2).map(card => ({ kind: "object" as const, handle: card.handle })),
      unavailableTargets: "0",
    }] }, view, stage);
    for (const card of cards.slice(0, 2))
      expect(pending.placements.find(p => p.key === card.handle)?.group).toBeUndefined();
    expect(pending.placements.find(p => p.landStack)?.landStack?.count).toBe(8);
    expect(layoutTable(board, view, stage).placements.find(p => p.landStack)?.landStack?.count).toBe(10);
  });

  test("land stacks separate differing abilities, counters, attachments and selected copies", () => {
    const cards = Array.from({ length: 10 }, (_, i) => ({
      ...viewer.lands[0]!, handle: "land-" + i,
    }));
    cards[2]!.abilities = cards[2]!.abilities.map(a => ({ ...a, exhausted: true }));
    cards[3]!.counters = [{ name: "charge", count: "1" }];
    const aura = { ...viewer.others[0]!, handle: "aura",
      attachedTo: { kind: "object" as const, handle: "land-4" } };
    const layout = layoutTable(battlefield([...cards, aura]), view, stage,
      0, undefined, undefined, undefined, card => Number(card.handle.split("-")[1]) >= 5 ? card.handle : "");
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

  test("only a crowded row shrinks, and it recovers when space opens up", () => {
    for (const count of [1, 5, 6, 10, 24, 5]) {
      const lands = Array.from({ length: count }, (_, i) => ({
        ...viewer.lands[0]!, handle: "distinct-" + i, tapped: false,
        counters: [{ name: "charge", count: String(i + 1) }],
      }));
      const creature = viewer.front[0]!;
      const { placements } = layoutTable(battlefield([...lands, creature]), view, stage);
      const full = placements.find(p => p.kind === "library" && p.seatId === seat)!.width;
      expect(placements.find(p => p.key === creature.handle)!.width).toBeCloseTo(full);
      const row = placements.filter(p => p.key.startsWith("distinct-"));
      expect(row).toHaveLength(count);
      for (const p of row) {
        if (count <= 5) expect(p.width).toBeCloseTo(full);
        else if (count === 6) {
          expect(p.width).toBeLessThan(full);
          expect(p.width).toBeGreaterThan(full * 0.9);
        } else expect(p.width).toBeCloseTo(full * 0.68);
      }
    }
  });

  test("artifacts extend into the middle on crowded boards, then return as space opens", () => {
    for (const [left, right] of [[1, 1], [1, 18], [12, 10], [18, 1], [3, 3], [1, 1]] as const) {
      const cards = Array.from({ length: left + right }, (_, i) => ({
        ...(i < left ? viewer.lands[0]! : viewer.others[0]!),
        handle: "item-" + i, tapped: i % 2 === 0,
        counters: [{ name: "charge", count: String(i + 1) }],
      }));
      const creature = viewer.front[0]!;
      const { placements } = layoutTable(battlefield([...cards, creature]), view, stage);
      const library = placements.find(p => p.seatId === seat && p.kind === "library")!;
      const front = placements.find(p => p.key === creature.handle)!;
      const items = placements.filter(p => p.key.startsWith("item-"));
      const middle = items.filter(p => !p.rearRow);
      const rear = items.filter(p => p.rearRow);
      expect(items).toHaveLength(cards.length);
      expect(front.width).toBeCloseTo(library.width);
      expect(middle.length > 0).toBe(left + right > 2);
      const half = (p: typeof front) => p.width * (p.rotate ? CARD_RATIO : 1) / 2;
      for (const line of [middle, rear]) {
        let edge = line === middle ? front.x + half(front) : library.x + half(library);
        for (const card of line) {
          expect(card.y).toBeCloseTo(line === middle ? front.y : library.y);
          if (line === middle) expect(card.object!.publicProperties!.cardTypes).toContain("artifact");
          expect(card.x - half(card)).toBeGreaterThan(edge);
          edge = card.x - half(card);
        }
      }
      if (rear.length > left) {
        expect(Math.max(...rear.slice(0, left).map(p => p.x + half(p))))
          .toBeLessThan(Math.min(...rear.slice(left).map(p => p.x - half(p))));
      }
    }
  });

  test("walkers and landscape battles stay beside creatures while other support starts below", () => {
    const source = viewer.others[0]!;
    const items = (["battle", "planeswalker", "enchantment", "artifact"] as const).map(type => ({
      ...source, handle: type, tapped: false,
      publicProperties: { ...source.publicProperties!, cardTypes: [type] },
    }));
    const { placements, playmats } = layoutTable(battlefield([...items, viewer.front[0]!]), view, stage);
    const at = (key: string) => placements.find(p => p.key === key)!;
    const creature = at(viewer.front[0]!.handle);
    expect(creature.x).toBeCloseTo(playmats[0]!.x);
    expect(at("battle").rotate).toBe(90);
    expect(at("planeswalker").rotate).toBe(0);
    for (const id of ["battle", "planeswalker"]) {
      expect(at(id).x).toBeGreaterThan(creature.x);
      expect(at(id).y).toBe(creature.y);
    }
    expect(Math.abs(at("battle").x - at("planeswalker").x))
      .toBeGreaterThan(creature.width * (CARD_RATIO + 1) / 2);
    expect(at("enchantment").rearRow).toBeTrue();
    expect(at("artifact").rearRow).toBeTrue();
  });

  test("token fans move up first and leave the central creature line intact", () => {
    const source = viewer.front[0]!;
    if (source.identity.kind !== "known") throw Error("Missing face");
    const identity = { ...source.identity,
      characteristics: { ...source.identity.characteristics, typeLine: "Token Creature" } };
    const tokens = Array.from({ length: 8 }, (_, i) => ({ ...source, identity, handle: "fan-" + i }));
    const creatures = Array.from({ length: 9 }, (_, i) => ({ ...source, handle: "unit-" + i }));
    const { placements } = layoutTable(battlefield([...tokens, ...creatures]), view, stage);
    const fans = placements.filter(p => p.key.startsWith("fan-"));
    expect(fans).toHaveLength(8);
    expect(fans.every(p => p.group?.length === 4 && p.y === fans[0]!.y)).toBeTrue();
    expect(placements.some(p => p.key.startsWith("unit-") && p.y > fans[0]!.y)).toBeTrue();
  });

  test("creatures wrap before overlapping and keep the same size in both lines", () => {
    const creatures = Array.from({ length: 15 }, (_, i) => ({
      ...viewer.front[0]!, handle: "creature-" + i, tapped: false,
    }));
    for (const count of [7, 8, 15]) {
      const { playmats, placements } = layoutTable(battlefield(creatures.slice(0, count)), view, stage);
      const mat = playmats[0]!;
      const unit = mat.height / 14;
      const cards = placements.filter(p => p.key.startsWith("creature-"));
      const lines = [...new Set(cards.map(p => p.y))];
      expect(lines).toHaveLength(count === 15 ? 2 : 1);
      expect(cards.map(p => p.key)).toEqual(creatures.slice(0, count).map(c => c.handle));
      for (const card of cards) {
        expect(card.width).toBeCloseTo(cards[0]!.width);
        if (count === 7) expect(card.width).toBeCloseTo(2.62 * unit);
        else expect(card.width / unit).toBeGreaterThan(2.62 * 0.9);
        expect(card.y - card.width * CARD_RATIO / 2).toBeGreaterThan(mat.y - mat.height / 2);
        expect(card.y + card.width * CARD_RATIO / 2).toBeLessThan(mat.y + unit * (4.075 - 3.65 / 2));
      }
      if (count === 15) {
        expect(lines[0]! - lines[1]!).toBeGreaterThan(cards[0]!.width * CARD_RATIO);
        expect(lines.map(y => cards.filter(c => c.y === y).length).sort()).toEqual([7, 8]);
      }
      for (const y of lines) {
        const line = cards.filter(p => p.y === y);
        for (let i = 1; i < line.length; i++)
          expect(line[i]!.x - line[i - 1]!.x).toBeGreaterThan(line[i]!.width);
      }
    }
  });

  test("only the top row leaves the pet’s corner free", () => {
    const cards = Array.from({ length: 12 }, (_, i) => ({
      ...viewer.front[0]!, handle: "creature-" + i, tapped: i % 2 === 0,
    }));
    const layout = layoutTable(battlefield(cards), view, stage, 0, undefined, undefined, new Map([[seat, "pet"]]));
    const mat = layout.playmats[0]!;
    const placed = layout.placements.filter(p => p.zone === "battlefield" && p.seatId === seat);
    expect(new Set(placed.map(p => p.y)).size).toBe(2);
    const top = Math.min(...placed.map(p => p.y));
    for (const p of placed) {
      const bound = p.y === top ? 0.32 : 0.5;
      expect(p.x + p.width * (p.rotate ? CARD_RATIO : 1) / 2).toBeLessThan(mat.x + mat.width * bound);
    }
  });

  test.each([2, 3, 4, 5, 6])("mixed boards stay inside every mat at %i seats", count => {
    const players = Array.from({ length: count }, (_, i) =>
      snapshot.players[i] ?? { ...snapshot.players[0]!, seatId: `extra-${i}` });
    const pets = new Map(players.map(p => [p.seatId, "pet"]));
    for (const size of [1, 8, 15, 32]) {
      const cards = players.flatMap(({ seatId }) =>
        Array.from({ length: size + 14 }, (_, i) => {
          const type = i < size ? "creature" : i < size + 5 ? "land"
            : i === size + 5 ? "battle" : i === size + 6 ? "planeswalker"
            : i % 2 ? "enchantment" : "artifact";
          const source = type === "creature" ? viewer.front[0]! : viewer.others[0]!;
          return {
            ...source, ownerSeatId: seatId, controllerSeatId: seatId, handle: `${seatId}-mix-${i}`,
            tapped: i % 4 === 0, counters: [{ name: "charge", count: String(i + 1) }],
            publicProperties: { ...source.publicProperties!, cardTypes: [type] },
          } satisfies PlayerObject;
        }));
      const game = { ...battlefield(cards), players };
      for (const viewport of [stage, { width: 390, height: 740 }]) {
        const { placements, playmats } = layoutTable(game, view, viewport, 0, undefined, undefined, pets);
        for (const mat of playmats) {
          const local = placements.filter(p => p.seatId === mat.seatId && p.zone === "battlefield");
          expect(local).toHaveLength(size + 14);
          expect(new Set(local.map(p => p.y)).size).toBeLessThanOrEqual(3);
          for (const card of local) {
            const sideways = card.rotate % 180 !== 0;
            const hx = card.width * (sideways ? CARD_RATIO : 1) / 2;
            const hy = card.width * (sideways ? 1 : CARD_RATIO) / 2;
            expect(Math.abs(card.x - mat.x) + hx).toBeLessThan(mat.width / 2);
            expect(Math.abs(card.y - mat.y) + hy).toBeLessThan(mat.height / 2);
          }
        }
      }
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
    const choosing = layoutTable(battlefield(cards), view, stage, 0, undefined, undefined, undefined,
      card => card.handle).placements.filter(p => p.key.startsWith("token-"));
    expect(choosing).toHaveLength(3);
    expect(choosing.every(p => !p.group)).toBe(true);
    expect(Math.abs(choosing[0]!.x - choosing[1]!.x)).toBeGreaterThanOrEqual(choosing[0]!.width);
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

  test("scheme deck reveals only public schemes and stays separate from commanders and planes", () => {
    if (commander.identity.kind !== "known") throw Error("Expected commander");
    const identity = commander.identity;
    const names = ["Roots of All Evil", "The Very Soil Shall Shake", "Gavony"];
    const cards = names.map((name, index) => ({
      ...commander, handle: name, identity: { ...identity, characteristics: {
        ...identity.characteristics, typeLine: ["Scheme", "Ongoing Scheme", "Plane — Innistrad"][index]!, name,
      }},
    }));
    const game = {
      ...testSnapshot,
      archenemy: { sharedLife: true, seatId: seat, current: names[0]!, ongoing: [names[1]!], departed: ["Look Skyward and Despair"], deckSize: 9 },
      planechase: { canRoll: false, lastRoll: null, nextRollCost: 0, deckSize: 39 },
      visibleObjects: [...testSnapshot.visibleObjects, ...cards],
      zones: testSnapshot.zones.map(zone => zone.zoneType === "command" && zone.visibility === "visible"
        ? { ...zone, objects: [...zone.objects, ...names] } : zone),
    };
    expect(seatBoard(game, seat).command).toEqual([commander]);
    const { placements } = layoutTable(game, view, stage);
    const schemes = placements.filter(p => p.scheme);
    expect(schemes.map(p => p.object)).toEqual([null, cards[0]!, cards[1]!]);
    expect(schemes[0]).toMatchObject({ kind: "exile", scheme: "departed", count: 1 });
    expect(schemes[1]).toMatchObject({ scheme: "current", count: 9, rotate: 0 });
    expect(schemes[2]!.x).toBeLessThan(placements.find(p => p.planar === "active")!.x);
    const extra = { ...cards[0]!, handle: "extra", identity: { ...identity,
      characteristics: { ...identity.characteristics, name: "The Iron Guardian Stirs", typeLine: "Scheme" },
    } };
    const multiple = layoutTable({ ...game, visibleObjects: [...game.visibleObjects, extra],
      zones: game.zones.map(zone => zone.zoneType === "command" && zone.visibility === "visible"
        ? { ...zone, objects: [...zone.objects, extra.handle] } : zone),
    }, view, stage).placements.filter(p => p.scheme === "current");
    expect(multiple.map(p => p.object)).toEqual([cards[0]!, extra]);
    const before = layoutTable({ ...testSnapshot, archenemy: {
      sharedLife: true, seatId: seat, current: null, ongoing: [], departed: [], deckSize: 10,
    } }, view, stage);
    expect(before.placements.find(p => p.scheme)).toMatchObject({ scheme: "deck", count: 10, object: null });
  });

  test("shared planes and phenomena stay out of the commander's fan", () => {
    if (commander.identity.kind !== "known") throw Error("Expected visible commander");
    const identity = commander.identity;
    const planar = ["Plane — Tarkir", "Phenomenon"].map((typeLine) => ({
      ...commander,
      handle: typeLine,
      identity: { ...identity, characteristics: { ...identity.characteristics, typeLine, name: typeLine.startsWith("Plane") ? "Gavony" : "Spatial Merging" } },
    }));
    const game = {
      ...testSnapshot,
      planechase: { canRoll: true, lastRoll: null, nextRollCost: 0, deckSize: 39, departed: ["Otaria", "Krosa"] },
      visibleObjects: [...testSnapshot.visibleObjects, ...planar],
      zones: testSnapshot.zones.map((zone) =>
        zone.zoneType === "command" && zone.visibility === "visible"
          ? { ...zone, objects: [...zone.objects, ...planar.map((p) => p.handle)] }
          : zone),
    };
    expect(seatBoard(game, seat).command).toEqual([commander]);
    const { placements, planarDie } = layoutTable(game, { kind: "overview" }, stage);
    const piles = placements.filter(p => p.planar);
    expect(piles.map(p => p.object)).toEqual([null, ...planar]);
    expect(piles[1]).toMatchObject({ zone: "pile", count: 38, rotate: 90, x: stage.width / 2 });
    expect(piles[2]).toMatchObject({ zone: "pile", count: 1, rotate: 90 });
    expect(piles[0]).toMatchObject({ kind: "exile", planar: "departed", count: 2 });
    expect(piles[0]!.x).toBeLessThan(piles[1]!.x);
    expect(piles[1]!.x - piles[0]!.x).toBeLessThan(piles[1]!.width);
    const single = { ...game, visibleObjects: game.visibleObjects.filter(o => o !== planar[1]) };
    const activeX = (width: number) => layoutTable(single, view,
      { width, height: stage.height }).placements.find(p => p.planar === "active")!.x;
    expect(layoutTable(single, { kind: "overview" }, stage).placements
      .find(p => p.planar === "active")!.x).toBe(stage.width / 2);
    expect(activeX(stage.width)).toBeGreaterThan(stage.width / 2);
    expect(activeX(480)).toBe(240);
    const reversed = layoutTable({ ...game, visibleObjects: [...game.visibleObjects].reverse() }, view, stage);
    expect(reversed.placements.filter(p => p.planar).map(p => p.object)).toEqual([null, ...planar]);
    expect(planarDie!.x).toBeGreaterThan(piles[2]!.x + piles[2]!.width);
    expect(layoutTable(testSnapshot, view, stage).planarDie).toBeUndefined();
  });

  test("the private role stays beside partners without becoming a commander or a hand card", () => {
    const partner = { ...commander, handle: "partner" };
    const withPartners = {
      ...testSnapshot,
      visibleObjects: [...testSnapshot.visibleObjects, partner],
      zones: testSnapshot.zones.map((z) => z.zoneType === "command"
        ? { ...z, objects: [commander.handle, partner.handle] } : z),
    };
    const local = { ...stage, showRoleCard: true };
    const { placements, handOrder } = layoutTable(withPartners, view, local, 0, playableNow);
    const shortcuts = placements.filter((p) => p.inHandFan);
    expect(shortcuts.map((p) => p.object)).toEqual([commander, partner, null, playable]);
    expect(shortcuts[2]).toMatchObject({ roleCard: true, zone: "command", seatId: seat });
    const replay = { width: 1152, height: 720, showRoleCard: true, handBottomInset: 58 };
    const { placements: replayCards } = layoutTable(withPartners, view, replay, 0, playableNow);
    const dockTop = replay.height - replay.handBottomInset;
    for (const tucked of [true, false]) {
      const slots = handHitSlots(replayCards, tucked, dockTop);
      for (const shortcut of shortcuts) {
        const slot = slots.get(shortcut.key)!;
        expect(slot.bottom).toBeLessThanOrEqual(dockTop);
        expect(slot.top).toBeLessThan(slot.bottom);
      }
    }
    expect(placements.filter((p) => p.roleCard)).toHaveLength(1);
    const observer = layoutTable(withPartners, view, stage);
    expect(observer.placements.some((p) => p.roleCard)).toBe(false);
    expect(handOrder).toEqual(observer.handOrder);
    const afterCast = layoutTable(snapshot, view, local);
    expect(afterCast.placements.filter((p) => p.roleCard).map((p) => p.key))
      .toEqual([shortcuts[2]!.key]);
  });

  test("exile peeks above the library-facing end of each sideways graveyard", () => {
    const { placements, playmats } = layoutTable(testSnapshot, view, stage);
    for (const id of [seat, far]) {
      const marker = placements.find(p => p.kind === "exile" && p.seatId === id)!;
      const grave = placements.find(p => p.kind === "graveyard" && p.seatId === id)!;
      const library = placements.find(p => p.kind === "library" && p.seatId === id)!;
      const sign = id === seat ? 1 : -1;
      expect(grave.rotate).toBe(-90 * sign);
      expect(marker.rotate).toBe(0);
      expect(marker.y).toBe(library.y);
      expect(marker.width).toBe(library.width);
      expect(marker.order).toBeLessThan(grave.order);
      const half = marker.width * CARD_RATIO / 2;
      const mat = playmats.find(m => m.seatId === id)!;
      const left = sign * mat.x - mat.width / 2;
      const unit = mat.height / 14;
      expect(sign * grave.x - half).toBeCloseTo(left + 0.15 * unit);
      expect(sign * marker.x + marker.width / 2).toBeCloseTo(sign * grave.x + half - 0.08 * unit);
      expect(sign * grave.x + half).toBeLessThan(sign * library.x - library.width / 2);
      expect(sign * marker.y + half).toBeCloseTo(sign * grave.y + grave.width / 2);
      expect(sign * marker.y - half).toBeLessThan(sign * grave.y - grave.width / 2);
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

  test("a known foretold card with a current offer is available only in the owner's fan", () => {
    const offered = { ...testSnapshot, castOffers: [{ source: "foretold", cost: "{X}{W}{W}" }] };
    for (const dimensions of [stage, { ...stage, width: 390, height: 844 }]) {
      const { placements } = layoutTable(offered, view, dimensions, 0, playableNow);
      const found = placements.filter(p => p.inHandFan && p.object?.handle === "foretold");
      expect(found).toHaveLength(1);
      expect(found[0]?.zone).toBe("exile");
      expect(placements.some(p => p.inHandFan && p.object?.handle === "face-down")).toBe(false);
    }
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
