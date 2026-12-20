import { expect, test } from "bun:test";
import type {
  PlayerObject,
  PlayerSnapshot,
} from "@spellwake/application-contracts";
import { browsePile, groupPile } from "./browsed-pile";

const seatId = "player";
const names = new Map([[seatId, "Quzzar"]]);

function card(handle: string, zone: string): PlayerObject {
  return {
    handle,
    zone,
    ownerSeatId: seatId,
    controllerSeatId: null,
    identity: {
      kind: "known",
      definitionId: null,
      printingId: null,
      characteristics: {
        name: handle,
        typeLine: "Land",
        rulesText: "",
        manaCost: null,
        printedPower: null,
        printedToughness: null,
        printedLoyalty: null,
      },
      currentNames: [handle],
    },
    publicProperties: null,
    tapped: false,
    counters: [],
    abilities: [],
    damageMarked: "0",
    attachedTo: null,
  };
}

function view(objects: PlayerObject[]): PlayerSnapshot {
  return {
    basis: { gameId: "game", contextId: "ctx", epoch: "0", revision: "1" },
    viewerSeatId: seatId,
    throughEventSequence: "1",
    players: [
      {
        seatId,
        life: "20",
        poison: "0",
        counters: [],
        manaPool: [],
        handCount: "0",
        libraryCount: "79",
        eliminated: false,
      },
    ],
    turn: null,
    stack: [],
    decisions: [],
    visibleObjects: objects,
    zones: [],
  };
}

test("an exile marker opens only its owner's cards and respects concealed faces", () => {
  const objects = [
    card("shown", "out"),
    { ...card("hidden", "out"), exiledFaceDown: true },
    { ...card("foreign", "out"), ownerSeatId: "other" },
  ];
  const snapshot: PlayerSnapshot = {
    ...view(objects),
    zones: [{
      zoneType: "exile", handle: "out", ownerSeatId: null, visibility: "visible",
      objects: objects.map(o => o.handle), orderKnown: false,
    }],
  };
  const marker = { zone: "exile", seatId } as const;
  const { cards, shared } = browsePile(snapshot, marker, names, new Set(["shown", "hidden"]));
  expect(shared).toEqual({ zone: "exile", seatId, owner: "Quzzar", graveyard: 0, exile: 2 });
  expect(browsePile(snapshot, { ...marker, zone: "graveyard" }, names).shared)
    .toEqual({ zone: "graveyard", seatId, owner: "Quzzar", graveyard: 0, exile: 2 });
  expect(cards.map(c => c.id)).toEqual(["hidden", "shown"]);
  expect(cards[0]).toMatchObject({ faceUp: false, object: null, playable: false });
  expect(cards[1]?.playable).toBeTrue();
  expect(browsePile(snapshot, { ...marker, seatId: "other" }, names).cards.map(c => c.id))
    .toEqual(["foreign"]);
  expect(browsePile(view([]), marker, names).cards).toEqual([]);
});

test("only the authorized viewer may inspect and cast a foretold card", () => {
  const foretold = { ...card("spell", "out"), exiledFaceDown: true, foretoldOnTurn: "1" };
  const snapshot: PlayerSnapshot = {
    ...view([foretold]),
    zones: [{ zoneType: "exile", handle: "out", ownerSeatId: null, visibility: "visible",
      objects: ["spell"], orderKnown: false }],
    castOffers: [{ source: "spell", cost: "{U}" }],
  };
  const pile = { zone: "exile", seatId } as const;
  const offered = new Set(["spell"]);
  expect(browsePile(snapshot, pile, names, offered).cards[0]).toMatchObject({
    faceUp: true, object: foretold, playable: true,
  });
  for (const slot of [
    browsePile(snapshot, pile, names, offered, true),
    browsePile({ ...snapshot, viewerSeatId: "other" }, pile, names, offered),
    browsePile({ ...snapshot, visibleObjects: [{ ...foretold, identity: { kind: "concealed" } }] }, pile, names, offered),
  ]) expect(slot.cards[0]).toMatchObject({ object: null, faceUp: false, playable: false });
});

test("an undisclosed library exposes only sleeve slots, even with another visible card", () => {
  const snapshot = view([card("public", "other")]);
  const pile = browsePile(snapshot, { zone: "library", seatId }, names);
  expect(pile.title).toBe("Your library");
  expect(pile.cards).toHaveLength(79);
  expect(pile.cards.every((slot) => !slot.faceUp && !slot.object)).toBe(true);
});

test("mixed libraries preserve disclosed handles and leave all other slots anonymous", () => {
  const snapshot = view([card("revealed", "lib")]);
  snapshot.zones.push({
    handle: "lib",
    zoneType: "library",
    ownerSeatId: seatId,
    visibility: "mixed",
    objects: ["revealed"],
    orderKnown: true,
    hiddenCount: "78",
  });
  const pile = browsePile(snapshot, { zone: "library", seatId }, names);
  expect(pile.cards).toHaveLength(79);
  expect(pile.cards[0]?.object?.handle).toBe("revealed");
  expect(
    pile.cards.slice(1).every((slot) => !slot.faceUp && !slot.object),
  ).toBe(true);
});

test("scheme discard keeps the newest public reveal first without exposing any deck handles", () => {
  const snapshot = { ...view([]), archenemy: {
    sharedLife: true, seatId, current: "The Iron Guardian Stirs", deckSize: 10,
    departed: ["Roots of All Evil", "Look Skyward and Despair"], ongoing: [],
  }};
  const pile = browsePile(snapshot, { zone: "scheme", seatId }, names);
  expect(pile.cards.map(c => c.schemeName)).toEqual(["Look Skyward and Despair", "Roots of All Evil"]);
  expect(pile.cards.every(c => c.faceUp && !c.playable && c.object === null)).toBe(true);
});

test("planar discard follows the live public history, newest first, without playable handles", () => {
  const snapshot = view([]);
  const pile = { zone: "planar", seatId } as const;
  expect(browsePile(snapshot, pile, names).cards).toEqual([]);
  const departed = ["Gavony", "Krosa"];
  const game = { ...snapshot, planechase: { departed, deckSize: 39, canRoll: true, lastRoll: null, nextRollCost: 0 } };
  const cards = browsePile(game, pile, names).cards;
  expect(cards.map(c => c.planarName)).toEqual(["Krosa", "Gavony"]);
  expect(cards.every(c => c.faceUp && !c.object && !c.playable)).toBe(true);
  expect(departed).toEqual(["Gavony", "Krosa"]);
});

test("the fan starts with the visible pile top, preserving the source array", () => {
  const snapshot = view([card("older", "gy"), card("newer", "gy")]);
  snapshot.zones.push({
    handle: "gy",
    zoneType: "graveyard",
    ownerSeatId: seatId,
    visibility: "visible",
    objects: ["older", "newer"],
    orderKnown: true,
  });
  const pile = browsePile(snapshot, { zone: "graveyard", seatId }, names);
  expect(pile.cards.map((c) => c.id)).toEqual(["newer", "older"]);
  expect(snapshot.visibleObjects.map((c) => c.handle)).toEqual([
    "older",
    "newer",
  ]);
});

test("a group cannot keep an old face after it is moved, concealed or removed", () => {
  const stored = groupPile("Group", [
    card("moved", "old"),
    card("concealed", "ex"),
    card("gone", "old"),
    card("shown", "ex"),
  ]);
  const snapshot = view([
    card("moved", "new"),
    { ...card("concealed", "ex"), exiledFaceDown: true },
    card("shown", "ex"),
  ]);
  const pile = browsePile(
    snapshot,
    stored,
    names,
    new Set(["concealed", "shown"]),
  );
  expect(
    pile.cards.slice(0, 3).every((c) => !c.faceUp && !c.object && !c.playable),
  ).toBe(true);
  expect(pile.cards[3]?.playable).toBe(true);
});
