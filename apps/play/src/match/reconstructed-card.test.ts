import { describe, expect, test } from "bun:test";
import {
  playerPublicPropertiesSchema,
  type PlayerObject,
} from "@spellwake/application-contracts";
import { customMatchPrint, matchPrint } from "./match-prints";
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

  test("does not false-positive on Changelings, Urza's lands, keyworded tokens, multi-color protection, or {0} colored creatures", () => {
    const print = makePrint({ setCode: "mh1", rarity: "rare", collectorNumber: "100" });

    // 1. Changeling creature with 30+ vocabulary creature subtypes
    const manySubtypes = [
      "Advisor", "Ally", "Angel", "Artificer", "Assassin", "Avatar", "Barbarian",
      "Bard", "Bear", "Beast", "Berserker", "Bird", "Cat", "Cleric", "Construct",
      "Demon", "Devil", "Dragon", "Druid", "Elf", "Elk", "Elemental", "Faerie",
      "Giant", "Goblin", "Human", "Knight", "Shapeshifter", "Wizard", "Zombie",
    ];
    const changeling = makeObject(
      {
        name: "Chameleon Colossus",
        typeLine: "Creature — Shapeshifter",
        rulesText: "Changeling\nProtection from black",
        manaCost: "{2}{G}{G}",
        printedPower: "4",
        printedToughness: "4",
      },
      {
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: manySubtypes,
        colors: ["green"],
        keywords: ["changeling", "protection-from-black"],
        power: "4",
        toughness: "4",
      },
    );
    expect(describeReconstructedCard(changeling, print)).toBeNull();

    // 2. Urza's Power-Plant with wire land types ["Urzas", "PowerPlant"]
    const powerPlant = makeObject(
      {
        name: "Urza's Power-Plant",
        typeLine: "Land — Urza's Power-Plant",
        rulesText: "{T}: Add {C}.",
        manaCost: null,
      },
      {
        cardTypes: ["land"],
        supertypes: [],
        landTypes: ["Urzas", "PowerPlant"],
        creatureTypes: [],
        colors: [],
        keywords: [],
        power: null,
        toughness: null,
      },
    );
    expect(describeReconstructedCard(powerPlant, print)).toBeNull();

    // 3. Unchanged Spirit token with empty rulesText and Flying
    const spiritToken = makeObject(
      {
        name: "Spirit Token",
        typeLine: "Token Creature — Spirit",
        rulesText: "",
        manaCost: null,
        printedPower: "1",
        printedToughness: "1",
      },
      {
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: ["Spirit"],
        colors: ["white"],
        keywords: ["flying"],
        power: "1",
        toughness: "1",
      },
      {
        identity: {
          kind: "known",
          definitionId: null,
          printingId: null,
          currentNames: ["Spirit Token"],
          characteristics: {
            name: "Spirit Token",
            typeLine: "Token Creature — Spirit",
            rulesText: "",
            manaCost: null,
            printedPower: "1",
            printedToughness: "1",
            printedLoyalty: null,
          },
        },
      },
    );
    expect(describeReconstructedCard(spiritToken, print)).toBeNull();

    // 4. Multi-color protection + synthetic keywords + damage-cannot-be-prevented
    const crusader = makeObject(
      {
        name: "Mirran Crusader",
        typeLine: "Creature — Human Knight",
        rulesText:
          "Double strike, protection from black and from green\nDamage can't be prevented.",
        manaCost: "{1}{W}{W}",
        printedPower: "2",
        printedToughness: "2",
      },
      {
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: ["Human", "Knight"],
        colors: ["white"],
        keywords: [
          "double-strike",
          "protection-from-black",
          "protection-from-green",
          "protection-from-creature-subtype",
          "any-protection",
          "damage-cannot-be-prevented",
        ],
        power: "2",
        toughness: "2",
      },
    );
    expect(describeReconstructedCard(crusader, print)).toBeNull();

    // 5. {0}-cost colored permanent with a color indicator (Rograkh)
    const rograkh = makeObject(
      {
        name: "Rograkh, Son of Rohgahh",
        typeLine: "Legendary Creature — Kobold Warrior",
        rulesText: "First strike, menace, trample\nPartner",
        manaCost: "{0}",
        printedPower: "0",
        printedToughness: "1",
      },
      {
        cardTypes: ["creature"],
        supertypes: ["legendary"],
        landTypes: [],
        creatureTypes: ["Kobold", "Warrior"],
        colors: ["red"],
        keywords: ["first-strike", "menace", "trample", "partner"],
        power: "0",
        toughness: "1",
      },
    );
    expect(describeReconstructedCard(rograkh, print)).toBeNull();
  });

  test("formats Urza's Power-Plant under Urborg cleanly and avoids dumping 30+ Changeling subtypes", () => {
    const print = makePrint({ setCode: "2xm", rarity: "common", collectorNumber: "330" });
    const urzaUrborg = makeObject(
      {
        name: "Urza's Power-Plant",
        typeLine: "Land — Urza's Power-Plant",
        rulesText: "{T}: Add {C}.",
        manaCost: null,
      },
      {
        cardTypes: ["land"],
        supertypes: [],
        landTypes: ["Urzas", "PowerPlant", "Swamp"],
        creatureTypes: [],
        colors: [],
        keywords: [],
        power: null,
        toughness: null,
      },
    );
    const desc = describeReconstructedCard(urzaUrborg, print);
    expect(desc).not.toBeNull();
    expect(desc!.input.face.typeLine).toBe("Land — Swamp Urza's Power-Plant");
    expect(desc!.input.face.oracleText).toContain("({T}: Add {B}.)");

    // Changeling granted Flying keeps "Creature — Shapeshifter" instead of overflowing 30+ types
    const manySubtypes = Array.from({ length: 30 }, (_, i) => `Type${i}`);
    const flyingChangeling = makeObject(
      {
        name: "Chameleon Colossus",
        typeLine: "Creature — Shapeshifter",
        rulesText: "Changeling",
        manaCost: "{2}{G}{G}",
        printedPower: "4",
        printedToughness: "4",
      },
      {
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: manySubtypes,
        colors: ["green"],
        keywords: ["changeling", "flying"],
        power: "4",
        toughness: "4",
      },
    );
    const chDesc = describeReconstructedCard(flyingChangeling, print);
    expect(chDesc).not.toBeNull();
    expect(chDesc!.input.face.typeLine).toBe("Creature — Shapeshifter");
    expect(chDesc!.input.face.oracleText).toContain("Flying");
  });

  test("preserves re-granted keywords under Darksteel Mutation and surviving mana under Imprisoned in the Moon", () => {
    const print = makePrint({ setCode: "mbs", rarity: "mythic", collectorNumber: "99" });

    // Blightsteel Colossus (printed Indestructible) enchanted with Darksteel Mutation
    const mutated = makeObject(
      {
        name: "Blightsteel Colossus",
        typeLine: "Artifact Creature — Phyrexian Golem",
        rulesText: "Trample, infect, indestructible",
        manaCost: "{12}",
        printedPower: "11",
        printedToughness: "11",
      },
      {
        cardTypes: ["artifact", "creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: ["Insect"],
        colors: [],
        abilitiesRemoved: true,
        keywords: ["indestructible"],
        power: "0",
        toughness: "1",
      },
    );
    const mutDesc = describeReconstructedCard(mutated, print);
    expect(mutDesc).not.toBeNull();
    expect(mutDesc!.input.face.typeLine).toBe("Artifact Creature — Insect");
    expect(mutDesc!.input.face.oracleText).toBe("Indestructible");
    expect(mutDesc!.bakedPower).toBe("0");
    expect(mutDesc!.bakedToughness).toBe("1");

    // Imprisoned in the Moon: colorless land with `{T}: Add {C}.` and abilitiesRemoved: true
    const imprisoned = makeObject(
      {
        name: "Sol Ring",
        typeLine: "Artifact",
        rulesText: "{T}: Add {C}{C}.",
        manaCost: "{1}",
      },
      {
        cardTypes: ["land"],
        supertypes: [],
        landTypes: [],
        creatureTypes: [],
        colors: [],
        abilitiesRemoved: true,
        keywords: [],
        power: null,
        toughness: null,
      },
      {
        abilities: [
          {
            handle: "ab-1",
            kind: "mana",
            label: "{T}: Add {C}.",
            oracleText: "{T}: Add {C}.",
          },
        ],
      },
    );
    const impDesc = describeReconstructedCard(imprisoned, print);
    expect(impDesc).not.toBeNull();
    expect(impDesc!.input.face.typeLine).toBe("Land");
    expect(impDesc!.input.face.oracleText).toBe("{T}: Add {C}.");
  });

  test("preserves crewed Vehicle printed P/T, detects granted keywords past target clauses, and recovers color-changed token art", () => {
    const print = makePrint({ setCode: "kld", rarity: "rare", collectorNumber: "235" });

    // Crewed Smuggler's Copter buffed to 5/5 keeps printed 3/3 baked so pumps still show green badge
    const copter = makeObject(
      {
        name: "Smuggler's Copter",
        typeLine: "Artifact — Vehicle",
        rulesText: "Flying\nCrew 1",
        manaCost: "{2}",
        printedPower: "3",
        printedToughness: "3",
      },
      {
        cardTypes: ["artifact", "creature"],
        supertypes: [],
        landTypes: [],
        artifactTypes: ["Vehicle"],
        creatureTypes: [],
        colors: [],
        keywords: ["flying"],
        power: "5",
        toughness: "5",
        basePower: "3",
        baseToughness: "3",
      },
    );
    const copterDesc = describeReconstructedCard(copter, print);
    expect(copterDesc).not.toBeNull();
    expect(copterDesc!.input.face.typeLine).toBe("Artifact Creature — Vehicle");
    expect(copterDesc!.bakedPower).toBe("3");
    expect(copterDesc!.bakedToughness).toBe("3");

    // Kraul Harpooner mentions "target creature with flying" — granting Flying must still reconstruct
    const harpooner = makeObject(
      {
        name: "Kraul Harpooner",
        typeLine: "Creature — Insect Warrior",
        rulesText: "Reach\nWhen this creature enters, it fights target creature with flying.",
        manaCost: "{1}{G}",
        printedPower: "3",
        printedToughness: "2",
      },
      {
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: ["Insect", "Warrior"],
        colors: ["green"],
        keywords: ["reach", "flying"],
        power: "3",
        toughness: "2",
      },
    );
    const harpDesc = describeReconstructedCard(harpooner, print);
    expect(harpDesc).not.toBeNull();
    expect(harpDesc!.input.face.oracleText).toContain("Flying");

    // 1/1 white Soldier token Oko'd into a 3/3 green Elk recovers Soldier art via color-agnostic fallback
    const elkToken = makeObject(
      {
        name: "Soldier Token",
        typeLine: "Token Creature — Soldier",
        rulesText: "",
        manaCost: null,
        printedPower: "1",
        printedToughness: "1",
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
      {
        identity: {
          kind: "known",
          definitionId: null,
          printingId: null,
          currentNames: ["Soldier Token"],
          characteristics: {
            name: "Soldier Token",
            typeLine: "Token Creature — Soldier",
            rulesText: "",
            manaCost: null,
            printedPower: "1",
            printedToughness: "1",
            printedLoyalty: null,
          },
        },
      },
    );
    const tokenDesc = describeReconstructedCard(elkToken, undefined);
    expect(tokenDesc).not.toBeNull();
    expect(tokenDesc!.input.face.typeLine).toBe("Token Creature — Elk");
    expect(tokenDesc!.input.face.artUrl).toContain("/art_crop/front/");
    expect(tokenDesc!.bakedPower).toBe("3");
    expect(tokenDesc!.bakedToughness).toBe("3");
  });

  test("handles live artifactTypes (Swift Reconfiguration / Bludgeon Brawl), Layer 7b basePower/baseToughness, and selective removedKeywords", () => {
    const print = makePrint({ setCode: "neo", rarity: "rare", collectorNumber: "50" });

    // 1. Swift Reconfiguration turns a creature into an Artifact — Vehicle
    const reconfigured = makeObject(
      {
        name: "Devoted Druid",
        typeLine: "Creature — Elf Druid",
        rulesText: "{T}: Add {G}.\nPut a -1/-1 counter on this creature: Untap it.",
        manaCost: "{1}{G}",
        printedPower: "0",
        printedToughness: "2",
      },
      {
        cardTypes: ["artifact"],
        supertypes: [],
        landTypes: [],
        artifactTypes: ["Vehicle"],
        creatureTypes: [],
        colors: ["green"],
        keywords: [],
        power: null,
        toughness: null,
      },
    );
    const recDesc = describeReconstructedCard(reconfigured, print);
    expect(recDesc).not.toBeNull();
    expect(recDesc!.input.face.typeLine).toBe("Artifact — Vehicle");
    expect(recDesc!.bakedPower).toBeNull();

    // 2. Bludgeon Brawl turns Sol Ring into an Artifact — Equipment
    const bludgeonSol = makeObject(
      {
        name: "Sol Ring",
        typeLine: "Artifact",
        rulesText: "{T}: Add {C}{C}.",
        manaCost: "{1}",
      },
      {
        cardTypes: ["artifact"],
        supertypes: [],
        landTypes: [],
        artifactTypes: ["Equipment"],
        creatureTypes: [],
        colors: [],
        keywords: [],
        power: null,
        toughness: null,
      },
    );
    const bludDesc = describeReconstructedCard(bludgeonSol, print);
    expect(bludDesc).not.toBeNull();
    expect(bludDesc!.input.face.typeLine).toBe("Artifact — Equipment");

    // 3. Oko'd Sol Ring (base 3/3 Elk) pumped with +1/+1 counters to 6/6 bakes base 3/3
    //    and keeps an identical signature across pump changes so no re-rasterization occurs!
    const elkUnpumped = makeObject(
      { name: "Sol Ring", typeLine: "Artifact", rulesText: "{T}: Add {C}{C}.", manaCost: "{1}" },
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
        basePower: "3",
        baseToughness: "3",
      },
    );
    const elkPumped = makeObject(
      { name: "Sol Ring", typeLine: "Artifact", rulesText: "{T}: Add {C}{C}.", manaCost: "{1}" },
      {
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: ["Elk"],
        colors: ["green"],
        abilitiesRemoved: true,
        keywords: [],
        power: "6",
        toughness: "6",
        basePower: "3",
        baseToughness: "3",
      },
    );
    const elkA = describeReconstructedCard(elkUnpumped, print)!;
    const elkB = describeReconstructedCard(elkPumped, print)!;
    expect(elkB.bakedPower).toBe("3");
    expect(elkB.bakedToughness).toBe("3");
    expect(elkB.signature).toBe(elkA.signature);

    // 4. Archetype of Imagination removes Flying from Serra Angel ("Flying, vigilance" -> "Vigilance")
    const groundedAngel = makeObject(
      {
        name: "Serra Angel",
        typeLine: "Creature — Angel",
        rulesText: "Flying, vigilance",
        manaCost: "{3}{W}{W}",
        printedPower: "4",
        printedToughness: "4",
      },
      {
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: ["Angel"],
        colors: ["white"],
        keywords: ["vigilance"],
        removedKeywords: ["flying"],
        power: "4",
        toughness: "4",
        basePower: "4",
        baseToughness: "4",
      },
    );
    const angelDesc = describeReconstructedCard(groundedAngel, print);
    expect(angelDesc).not.toBeNull();
    expect(angelDesc!.input.face.oracleText).toBe("Vigilance");

    // 5. Shadowspear removes Hexproof from Carnage Tyrant ("This spell can't be countered.\nTrample, hexproof")
    const spearsTyrant = makeObject(
      {
        name: "Carnage Tyrant",
        typeLine: "Creature — Dinosaur",
        rulesText: "This spell can't be countered.\nTrample, hexproof",
        manaCost: "{4}{G}{G}",
        printedPower: "7",
        printedToughness: "6",
      },
      {
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: ["Dinosaur"],
        colors: ["green"],
        keywords: ["trample"],
        removedKeywords: ["hexproof"],
        power: "7",
        toughness: "6",
        basePower: "7",
        baseToughness: "6",
      },
    );
    const tyrantDesc = describeReconstructedCard(spearsTyrant, print);
    expect(tyrantDesc).not.toBeNull();
    expect(tyrantDesc!.input.face.oracleText).toBe("This spell can't be countered.\nTrample");

    // 6. Contract validation invariants for artifactTypes, removedKeywords, and basePower/baseToughness
    expect(
      playerPublicPropertiesSchema.safeParse({
        cardTypes: ["artifact"],
        supertypes: [],
        landTypes: [],
        artifactTypes: ["Vehicle"],
        creatureTypes: [],
        colors: [],
        keywords: [],
        power: null,
        toughness: null,
      }).success,
    ).toBe(true);
    expect(
      playerPublicPropertiesSchema.safeParse({
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        artifactTypes: ["Vehicle"],
        creatureTypes: ["Human"],
        colors: [],
        keywords: [],
        power: "2",
        toughness: "2",
      }).success,
    ).toBe(false);
    expect(
      playerPublicPropertiesSchema.safeParse({
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: ["Elk"],
        colors: ["green"],
        keywords: [],
        removedKeywords: ["flying"],
        power: "5",
        toughness: "5",
        basePower: "3",
        baseToughness: "3",
      }).success,
    ).toBe(true);
    expect(
      playerPublicPropertiesSchema.safeParse({
        cardTypes: ["creature"],
        supertypes: [],
        landTypes: [],
        creatureTypes: ["Elk"],
        colors: ["green"],
        keywords: [],
        power: "5",
        toughness: "5",
        basePower: "3",
      }).success,
    ).toBe(false);
  });

  test("handles Cyberdrive Awakener tokens, Bands with other, archived snapshots without artifactTypes, Battles, and transformed custom DFCs", () => {
    const print = makePrint({ setCode: "neo", rarity: "rare", collectorNumber: "50" });

    // 1. Cyberdrive Awakener animates a Treasure token into a 4/4 Artifact Creature with Flying
    //    (must preserve BOTH Flying and the Treasure's mana ability even though printed rulesText is empty!)
    const animatedTreasure = makeObject(
      {
        name: "Treasure Token",
        typeLine: "Token Artifact — Treasure",
        rulesText: "",
        manaCost: null,
      },
      {
        cardTypes: ["artifact", "creature"],
        supertypes: [],
        landTypes: [],
        artifactTypes: ["Treasure"],
        creatureTypes: [],
        colors: [],
        keywords: ["flying"],
        power: "4",
        toughness: "4",
        basePower: "4",
        baseToughness: "4",
      },
      {
        identity: {
          kind: "known",
          definitionId: null,
          printingId: null,
          currentNames: ["Treasure Token"],
          characteristics: {
            name: "Treasure Token",
            typeLine: "Token Artifact — Treasure",
            rulesText: "",
            manaCost: null,
            printedPower: null,
            printedToughness: null,
            printedLoyalty: null,
          },
        },
        abilities: [
          {
            handle: "ab-treasure",
            kind: "mana",
            label: "{T}, Sacrifice this artifact: Add one mana of any color.",
            oracleText: "{T}, Sacrifice this artifact: Add one mana of any color.",
          },
        ],
      },
    );
    const treasureDesc = describeReconstructedCard(animatedTreasure, print);
    expect(treasureDesc).not.toBeNull();
    expect(treasureDesc!.input.face.typeLine).toBe("Token Artifact Creature — Treasure");
    expect(treasureDesc!.input.face.oracleText).toContain("Sacrifice this artifact");
    expect(treasureDesc!.input.face.oracleText).toContain("Flying");

    // 2. Unchanged "Bands with other legendary creatures" does not false-positive
    const cathedral = makeObject(
      {
        name: "Cathedral of Serra",
        typeLine: "Land",
        rulesText: "White legendary creatures you control have bands with other legendary creatures.",
        manaCost: null,
      },
      {
        cardTypes: ["land"],
        supertypes: [],
        landTypes: [],
        creatureTypes: [],
        colors: [],
        keywords: ["bands-with-other-legendary-creatures"],
        power: null,
        toughness: null,
      },
    );
    expect(describeReconstructedCard(cathedral, print)).toBeNull();

    // 3. Pre-update archived replay snapshot (artifactTypes omitted) does not false-positive on Equipment
    const archivedEquip = makeObject(
      {
        name: "Skullclamp",
        typeLine: "Artifact — Equipment",
        rulesText: "Equipped creature gets +1/-1.",
        manaCost: "{1}",
      },
      {
        cardTypes: ["artifact"],
        supertypes: [],
        landTypes: [],
        creatureTypes: [],
        colors: [],
        keywords: [],
        power: null,
        toughness: null,
      },
    );
    expect(describeReconstructedCard(archivedEquip, print)).toBeNull();

    // 4. Battle staying a Battle under Mycosynth Lattice is skipped (no sideways portrait bug),
    //    while a Battle turned into an Elk by Oko DOES reconstruct upright!
    const battleArtifact = makeObject(
      {
        name: "Invasion of Zendikar",
        typeLine: "Battle — Siege",
        rulesText: "When this Battle enters, search your library for up to two basic land cards.",
        manaCost: "{3}{G}",
      },
      {
        cardTypes: ["artifact", "battle"],
        supertypes: [],
        landTypes: [],
        creatureTypes: [],
        colors: ["green"],
        keywords: [],
        power: null,
        toughness: null,
      },
    );
    expect(describeReconstructedCard(battleArtifact, print)).toBeNull();

    const battleElk = makeObject(
      {
        name: "Invasion of Zendikar",
        typeLine: "Battle — Siege",
        rulesText: "When this Battle enters, search your library for up to two basic land cards.",
        manaCost: "{3}{G}",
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
        basePower: "3",
        baseToughness: "3",
      },
    );
    const battleElkDesc = describeReconstructedCard(battleElk, print);
    expect(battleElkDesc).not.toBeNull();
    expect(battleElkDesc!.input.layout).toBe("normal");
    expect(battleElkDesc!.input.face.typeLine).toBe("Creature — Elk");

    // 5. Transformed custom DFC (artCropUrl: null, backUrl: blob:back) never nests full card inside art box
    const customDfcPrint = customMatchPrint("nonfoil", "blob:custom-front", "blob:custom-back", {
      layout: "transform",
      typeLine: "Creature — Human // Creature — Werewolf",
    });
    const customBackElk = makeObject(
      {
        name: "Custom Wolf",
        typeLine: "Creature — Werewolf",
        rulesText: "Trample",
        manaCost: null,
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
      {
        transformFace: {
          backFaceUp: true,
          opposite: {
            name: "Custom Human",
            typeLine: "Creature — Human",
            rulesText: "",
            manaCost: "{2}{G}",
            printedPower: "2",
            printedToughness: "2",
            printedLoyalty: null,
          },
        },
      },
    );
    expect(describeReconstructedCard(customBackElk, customDfcPrint)).toBeNull();
  });
});
