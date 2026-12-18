import { describe, expect, test } from "bun:test";
import type { PlayerObject } from "@spellwake/application-contracts";
import { matchPrint } from "./match-prints";
import { describeReconstructedCard, parsePrintedTypeLine } from "./reconstructed-card";

const SEAT = "00000000-0000-4000-8000-000000000001";
const DEF = "00000000-0000-4000-8000-000000000010";
const PRINT = "00000000-0000-4000-8000-000000000020";

function makePrint(overrides?: {
  ref?: string;
  setCode?: string;
  rarity?: string;
  collectorNumber?: string;
  typeLine?: string;
  isUniversesBeyond?: boolean;
}) {
  return matchPrint({
    externalPrintingRef: overrides?.ref ?? "5a9c9c7d-9b5a-4f16-a0a8-1234567890ab",
    finish: "nonfoil",
    promoTypes: null,
    borderColor: "black",
    squareCorners: false,
    layout: "normal",
    rarity: overrides?.rarity ?? "rare",
    language: "en",
    set: { code: overrides?.setCode ?? "grn" },
    collectorNumber: overrides?.collectorNumber ?? "257",
    typeLine: overrides?.typeLine ?? null,
    isUniversesBeyond: overrides?.isUniversesBeyond ?? false,
  });
}

function makeObject(
  characteristics: {
    name: string;
    typeLine: string;
    rulesText: string;
    manaCost: string | null;
    printedPower?: string | null;
    printedToughness?: string | null;
    printedLoyalty?: string | null;
  },
  publicProperties: NonNullable<PlayerObject["publicProperties"]>,
  extra?: Partial<PlayerObject>,
): PlayerObject {
  return {
    handle: "obj-1",
    zone: "zone-battlefield",
    ownerSeatId: SEAT,
    controllerSeatId: SEAT,
    identity: {
      kind: "known",
      definitionId: DEF,
      printingId: PRINT,
      currentNames: [characteristics.name],
      characteristics: {
        name: characteristics.name,
        typeLine: characteristics.typeLine,
        rulesText: characteristics.rulesText,
        manaCost: characteristics.manaCost,
        printedPower: characteristics.printedPower ?? null,
        printedToughness: characteristics.printedToughness ?? null,
        printedLoyalty: characteristics.printedLoyalty ?? null,
      },
    },
    publicProperties,
    tapped: false,
    counters: [],
    abilities: [],
    damageMarked: "0",
    attachedTo: null,
    ...extra,
  };
}

describe("parsePrintedTypeLine", () => {
  test("parses supertypes, card types, and subtypes cleanly", () => {
    const parsed = parsePrintedTypeLine("Legendary Snow Artifact Creature — Construct Soldier");
    expect([...parsed.supertypes]).toEqual(["legendary", "snow"]);
    expect([...parsed.cardTypes]).toEqual(["artifact", "creature"]);
    expect(parsed.subtypes).toEqual(["Construct", "Soldier"]);
  });
});

describe("describeReconstructedCard", () => {
  test("returns null for unchanged cards, P/T buffs, damage, and counters", () => {
    const print = makePrint({ setCode: "fdn", rarity: "common", collectorNumber: "273" });
    const plains = makeObject(
      { name: "Plains", typeLine: "Basic Land — Plains", rulesText: "", manaCost: null },
      {
        cardTypes: ["land"],
        supertypes: ["basic"],
        landTypes: ["Plains"],
        creatureTypes: [],
        colors: [],
        keywords: [],
        power: null,
        toughness: null,
      },
    );
    expect(describeReconstructedCard(plains, print)).toBeNull();

    // Creature with +1/+1 counters, P/T pump, damage, and a flying counter -> stays Scryfall!
    const bear = makeObject(
      {
        name: "Grizzly Bears",
        typeLine: "Creature — Bear",
        rulesText: "",
        manaCost: "{1}{G}",
        printedPower: "2",
        printedToughness: "2",
      },
      {
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: ["Bear"],
        colors: ["green"],
        keywords: ["flying"],
        power: "5",
        toughness: "5",
      },
      {
        damageMarked: "2",
        counters: [
          { name: "+1/+1", count: "2" },
          { name: "flying", count: "1" },
        ],
      },
    );
    expect(describeReconstructedCard(bear, print)).toBeNull();

    // Face-down manifest creature stays on the dedicated manifest overlay.
    expect(describeReconstructedCard({ ...bear, faceDown: "manifest" }, print)).toBeNull();
  });

  test("reconstructs Steam Vents under Blood Moon as Land — Mountain with stripped text", () => {
    const print = makePrint({ setCode: "grn", rarity: "rare", collectorNumber: "257" });
    const steamVents = makeObject(
      {
        name: "Steam Vents",
        typeLine: "Land — Island Mountain",
        rulesText:
          "({T}: Add {U} or {R}.)\nAs Steam Vents enters, you may pay 2 life. If you don't, it enters tapped.",
        manaCost: null,
      },
      {
        cardTypes: ["land"],
        supertypes: [],
        landTypes: ["Mountain"],
        creatureTypes: [],
        colors: [],
        abilitiesRemoved: true,
        keywords: [],
        power: null,
        toughness: null,
      },
    );

    const desc = describeReconstructedCard(steamVents, print);
    expect(desc).not.toBeNull();
    expect(desc!.input.face.typeLine).toBe("Land — Mountain");
    expect(desc!.input.face.oracleText).toBe("({T}: Add {R}.)");
    expect(desc!.input.frameAccent).toBe("auto");
    expect(desc!.input.rarity).toBe("rare");
    expect(desc!.input.setSymbolUrl).toBe("https://svgs.scryfall.io/sets/grn.svg");
    expect(desc!.input.collector?.setCode).toBe("GRN");
    expect(desc!.input.collector?.number).toBe("257");
  });

  test("reconstructs Plains under Urborg as Basic Land — Plains Swamp", () => {
    const print = makePrint({ setCode: "fdn", rarity: "common", collectorNumber: "273" });
    const plains = makeObject(
      { name: "Plains", typeLine: "Basic Land — Plains", rulesText: "", manaCost: null },
      {
        cardTypes: ["land"],
        supertypes: ["basic"],
        landTypes: ["Plains", "Swamp"],
        creatureTypes: [],
        colors: [],
        keywords: [],
        power: null,
        toughness: null,
      },
    );

    const desc = describeReconstructedCard(plains, print);
    expect(desc).not.toBeNull();
    expect(desc!.input.face.typeLine).toBe("Basic Land — Plains Swamp");
    expect(desc!.input.face.oracleText).toBe("({T}: Add {W} or {B}.)");
  });

  test("reconstructs Plains under Prismatic Omen / Dryad with all five basic land types", () => {
    const print = makePrint({ setCode: "fdn", rarity: "common", collectorNumber: "273" });
    const plains = makeObject(
      { name: "Plains", typeLine: "Basic Land — Plains", rulesText: "", manaCost: null },
      {
        cardTypes: ["land"],
        supertypes: ["basic"],
        landTypes: ["Forest", "Swamp", "Plains", "Mountain", "Island"],
        creatureTypes: [],
        colors: [],
        keywords: [],
        power: null,
        toughness: null,
      },
    );

    const desc = describeReconstructedCard(plains, print);
    expect(desc).not.toBeNull();
    expect(desc!.input.face.typeLine).toBe(
      "Basic Land — Plains Island Swamp Mountain Forest",
    );
    expect(desc!.input.face.oracleText).toBe("({T}: Add {W}, {U}, {B}, {R}, or {G}.)");
  });

  test("reconstructs Sol Ring turned into a 3/3 green Elk by Oko", () => {
    const print = makePrint({ setCode: "cmm", rarity: "uncommon", collectorNumber: "410" });
    const solRing = makeObject(
      {
        name: "Sol Ring",
        typeLine: "Artifact",
        rulesText: "{T}: Add {C}{C}.",
        manaCost: "{1}",
      },
      {
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: ["Elk"],
        colors: ["green"],
        abilitiesRemoved: true,
        keywords: [],
        power: "3",
        toughness: "3",
      },
    );

    const desc = describeReconstructedCard(solRing, print);
    expect(desc).not.toBeNull();
    expect(desc!.input.face.typeLine).toBe("Creature — Elk");
    expect(desc!.input.face.oracleText).toBe("");
    expect(desc!.input.frameAccent).toBe("G");
    expect(desc!.input.face.colorIndicator).toEqual(["G"]);
    expect(desc!.input.face.power).toBe("3");
    expect(desc!.input.face.toughness).toBe("3");
    expect(desc!.bakedPower).toBe("3");
    expect(desc!.bakedToughness).toBe("3");
  });

  test("appends statically granted keywords without duplicating printed ones", () => {
    const print = makePrint({ setCode: "m10", rarity: "common", collectorNumber: "184" });
    const bear = makeObject(
      {
        name: "Grizzly Bears",
        typeLine: "Creature — Bear",
        rulesText: "",
        manaCost: "{1}{G}",
        printedPower: "2",
        printedToughness: "2",
      },
      {
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: ["Bear"],
        colors: ["green"],
        keywords: ["flying", "indestructible"],
        power: "2",
        toughness: "2",
      },
    );

    const desc = describeReconstructedCard(bear, print);
    expect(desc).not.toBeNull();
    expect(desc!.input.face.typeLine).toBe("Creature — Bear");
    expect(desc!.input.face.oracleText).toBe("Flying, Indestructible");
    expect(desc!.bakedPower).toBe("2");
    expect(desc!.bakedToughness).toBe("2");
  });
});
