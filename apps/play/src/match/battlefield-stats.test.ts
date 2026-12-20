import { expect, test } from "bun:test";
import type { PlayerObject } from "@spellwake/application-contracts";
import { playerSnapshotSchema } from "@spellwake/application-contracts";
import { battlefieldCounters, battlefieldStats, inspectionFacts } from "./battlefield-stats";
import { previewSnapshot } from "./preview-table";
import { seatBoard } from "./table-model";

const snapshot = previewSnapshot();
const board = seatBoard(snapshot, snapshot.viewerSeatId);
const source = board.front[0]!;

test("Ring, goad and sector use only public designations on the current battlefield", () => {
  const card = { ...source, ringBearer: true, goaded: true, spaceSector: 0 };
  const frame = (spaceSector: number) => ({
    ...snapshot, visibleObjects: snapshot.visibleObjects.map(o => o === source ? { ...card, spaceSector } : o),
  });
  expect(playerSnapshotSchema.safeParse(frame(0)).success).toBe(true);
  expect(playerSnapshotSchema.safeParse(frame(3)).success).toBe(false);
  expect(inspectionFacts(card, true)).toEqual(["Ring-bearer", "Goaded", "Sector Alpha"]);
  expect(inspectionFacts(card, false)).toEqual([]);
  expect(inspectionFacts({ ...card, identity: { kind: "concealed" }, spaceSector: 2 }, true))
    .toEqual(["Ring-bearer", "Goaded", "Sector Gamma"]);
});

function creature(power = "3", toughness = "4", damageMarked = "0"): PlayerObject {
  if (source.identity.kind !== "known") throw Error("Expected a visible creature");
  return {
    ...source, damageMarked, counters: [],
    identity: { ...source.identity, characteristics: {
      ...source.identity.characteristics, printedPower: "3", printedToughness: "4",
    } },
    publicProperties: { ...source.publicProperties!, power, toughness },
  };
}

test("unchanged creatures and noncreatures have no second P/T", () => {
  expect(battlefieldStats(creature())).toBeNull();
  expect(battlefieldStats(board.lands[0]!)).toBeNull();
  expect(battlefieldStats({ ...creature(), publicProperties: null })).toBeNull();
});

test("the inspector names the protector, current type choice and live permanent states", () => {
  const card = creature();
  const names = new Map([["guard", "River"]]);
  expect(inspectionFacts(card, true, names)).toEqual([]);
  const battle = { ...card, protectorSeatId: "guard" };
  expect(inspectionFacts(battle, true, names)).toEqual(["Protected by River"]);
  expect(inspectionFacts(battle, true, new Map())).toEqual([]);
  const mount = {
    ...card, timesMutated: "2", saddled: true,
    publicProperties: { ...card.publicProperties!, chosenCreatureType: "Elf", renowned: true },
  };
  expect(inspectionFacts(mount, true)).toEqual(["Chosen type · Elf", "Renowned", "Saddled", "Mutated ×2"]);
  expect(inspectionFacts(mount, false)).toEqual([]);
  expect(inspectionFacts({ ...card, bestowed: true }, true)).toEqual(["Bestowed"]);
});

test("exile permissions only describe the visible card for this player", () => {
  const card: PlayerObject = { ...creature(), freeExileTypes: ["artifact", "creature"], exileMana: "any-type" };
  expect(inspectionFacts(card, false)).toEqual([
    "Unused types for a free cast: artifact, creature", "Spend mana as though it were any type",
  ]);
  expect(inspectionFacts({ ...card, identity: { kind: "concealed" } }, false)).toEqual([]);
  expect(inspectionFacts({ ...creature(), exileMana: "any-color" }, false))
    .toEqual(["Spend mana as though it were any color"]);
});

test("a concealed object only adds the public order, without reusing a private face", () => {
  const card = creature();
  const hidden = {
    ...card, faceDownOrder: "3", identity: { kind: "concealed" as const },
    publicProperties: { ...card.publicProperties!, chosenCreatureType: "Dragon" },
  };
  expect(inspectionFacts({ ...hidden, faceDown: "manifest" }, true)).toEqual(["Face down #3"]);
  expect(inspectionFacts({ ...hidden, exiledFaceDown: true }, false)).toEqual(["Face down #3"]);
});

test("face-down creatures omit corner P/T when unmodified 2/2 and show live P/T when adjusted or damaged", () => {
  const manifest = {
    ...creature("2", "2"),
    faceDown: "manifest" as const,
    identity: { kind: "concealed" as const },
  };
  expect(battlefieldStats(manifest)).toBeNull();
  expect(battlefieldStats({ ...manifest, faceDown: "cloak" })).toMatchObject({
    power: "2", toughness: "2", description: "2/2",
  });
  const buffedMorph = { ...creature("5", "4", "1"), faceDown: "morph" as const };
  expect(battlefieldStats(buffedMorph)).toEqual({
    power: "5",
    toughness: "3",
    powerTone: "buffed",
    toughnessTone: "reduced",
    description: "5/4, 1 damage marked",
  });
});

test("only changed digits are tinted and damage only affects the display", () => {
  const druid = creature("5", "7", "1");
  if (druid.identity.kind !== "known") throw Error("Expected a visible creature");
  druid.identity.characteristics.printedPower = "5";
  druid.identity.characteristics.printedToughness = "7";
  expect(battlefieldStats(druid)).toMatchObject({
    power: "5", toughness: "6", powerTone: "normal", toughnessTone: "reduced",
  });
  const card = creature("3", "4", "1");
  expect(battlefieldStats(card)).toEqual({
    power: "3", toughness: "3", powerTone: "normal", toughnessTone: "reduced",
    description: "3/4, 1 damage marked",
  });
  expect(card.publicProperties!.toughness).toBe("4");
  expect(battlefieldStats(creature("3", "6"))).toMatchObject({
    powerTone: "normal", toughnessTone: "buffed",
  });
  expect(battlefieldStats(creature("4", "4"))).toMatchObject({
    powerTone: "buffed", toughnessTone: "normal",
  });
  expect(battlefieldStats(creature("5", "7", "1"))).toMatchObject({
    power: "5", toughness: "6", powerTone: "buffed", toughnessTone: "reduced",
  });
});

test("signed counter counts are independent of net stats and never applied twice", () => {
  const card = { ...creature("2", "3"), counters: [{ name: "-1/-1", count: "1" }] };
  expect(battlefieldStats(card)).toMatchObject({
    power: "2", toughness: "3", powerTone: "reduced", toughnessTone: "reduced",
  });
  expect(battlefieldCounters(card).marks[0]?.text).toBe("−1");
  const same = { ...creature(), counters: [{ name: "+1/+1", count: "2" }] };
  expect(battlefieldStats(same)).toBeNull();
  expect(battlefieldCounters(same).marks[0]?.text).toBe("+2");
});

test("loyalty and defense have a single numeric readout and other counters stay distinct", () => {
  for (const [type, name] of [["planeswalker", "loyalty"], ["battle", "defense"]] as const) {
    const card = { ...creature(), publicProperties: { ...source.publicProperties!, cardTypes: [type] },
      counters: [{ name, count: "5" }, { name: "charge", count: "2" }] };
    const { value, marks } = battlefieldCounters(card);
    expect(value).toBe("5");
    expect(marks.map(c => c.text)).toEqual(["2 charge"]);
    expect(battlefieldCounters({ ...card, counters: [] }).value).toBe("0");
  }
});

test("unregistered named counters pass through with their full label and count", () => {
  const counters = [{ name: "moonwake", count: "3" }, { name: "vigilance", count: "1" }];
  const result = battlefieldCounters({ ...creature(), counters });
  expect(result.value).toBeNull();
  expect(result.marks.map(({ name, count }) => ({ name, count }))).toEqual(counters);
  expect(result.description).toBe("3 moonwake counters, 1 vigilance counter");
});

test("asymmetric modifiers preserve both signs and the number of distinct counters", () => {
  const card = { ...creature("4", "3"), counters: [
    { name: "+1/-1", count: "1" }, { name: "+1/+2", count: "2" },
    { name: "-0/-2", count: "1" }, { name: "−2/+3", count: "1" },
  ] };
  const { marks, description } = battlefieldCounters(card);
  expect(marks.map(m => m.text)).toEqual(["+1/−1", "2× +1/+2", "−0/−2", "−2/+3"]);
  expect(marks.map(m => [m.delta?.power.tone, m.delta?.toughness.tone])).toEqual([
    ["buffed", "reduced"], ["buffed", "buffed"], ["normal", "reduced"], ["reduced", "buffed"],
  ]);
  expect(description).toContain("2 +1/+2 counters");
  expect(battlefieldStats(card)).toMatchObject({
    power: "4", toughness: "3", powerTone: "buffed", toughnessTone: "reduced",
  });
});
