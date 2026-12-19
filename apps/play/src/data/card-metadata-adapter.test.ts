import { describe, expect, test } from "bun:test";
import type { CardMetadata } from "@spellwake/application-contracts";
import {
  builderCardFromMetadata,
  matchesBuilderColorFilter,
  matchesBuilderTypeFilter,
  parseCardCharacteristics,
} from "./card-metadata-adapter";

const SAMPLE_META: CardMetadata = {
  printingId: "11111111-1111-4111-8111-111111111111",
  definitionId: "22222222-2222-4222-8222-222222222222",
  oracleRef: "33333333-3333-4333-8333-333333333333",
  name: "Lightning Bolt",
  externalPrintingRef: "f29ba16f-c8fb-42fe-aabf-87089cb214a7",
  rarity: "uncommon",
  finish: "nonfoil",
  imageUrl: null,
  setId: "44444444-4444-4444-8444-444444444444",
  setName: "Foundations",
  setCode: "fdn",
  rulesTextRef: "Lightning Bolt deals 3 damage to any target.",
  faces: [
    {
      faceIndex: 0,
      name: "Lightning Bolt",
      characteristicsRef: JSON.stringify({
        mana_cost: "{R}",
        cmc: 1,
        type_line: "Instant",
        colors: ["R"],
        artist: "Christopher Moeller",
        collector_number: "187",
      }),
    },
  ],
  legalities: {
    Modern: "legal",
    Standard: "not_legal",
    Commander: "legal",
  },
};

describe("card-metadata-adapter", () => {
  test("parses structured characteristicsRef JSON and computes Scryfall URLs", () => {
    const card = builderCardFromMetadata(SAMPLE_META);
    expect(card.name).toBe("Lightning Bolt");
    expect(card.cost).toEqual(["R"]);
    expect(card.manaValue).toBe(1);
    expect(card.type).toBe("Instant");
    expect(card.colors).toEqual(["R"]);
    expect(card.artist).toBe("Christopher Moeller");
    expect(card.printing).toEqual({ set: "FDN", number: "187" });
    expect(card.legality).toEqual({
      modern: "legal",
      standard: "not_legal",
      commander: "legal",
    });
    expect(card.faceUrl).toContain("cards.scryfall.io/normal/");
    expect(card.artUrl).toContain("cards.scryfall.io/art_crop/");
  });

  test("handles non-JSON characteristicsRef safely without throwing", () => {
    const plain: CardMetadata = {
      ...SAMPLE_META,
      faces: [{ faceIndex: 0, name: "Mystery", characteristicsRef: "opaque-ref" }],
      legalities: {},
    };
    const chars = parseCardCharacteristics(plain);
    expect(chars.typeLine).toBeNull();
    expect(chars.colors).toBeNull();
    const card = builderCardFromMetadata(plain);
    expect(card.legality).toBeNull();
    expect(card.type).toBe("Card");
  });

  test("filters by color and card type cleanly", () => {
    const card = builderCardFromMetadata(SAMPLE_META);
    expect(matchesBuilderColorFilter(card, "Red")).toBe(true);
    expect(matchesBuilderColorFilter(card, "Blue")).toBe(false);
    expect(matchesBuilderColorFilter(card, "Colorless")).toBe(false);
    expect(matchesBuilderTypeFilter(card, "Instant")).toBe(true);
    expect(matchesBuilderTypeFilter(card, "Creature")).toBe(false);
  });

  test("forwards isGameChanger and isUniversesBeyond metadata flags", () => {
    const gcCard = builderCardFromMetadata({
      ...SAMPLE_META,
      name: "The One Ring",
      isGameChanger: true,
      isUniversesBeyond: true,
    });
    expect(gcCard.isGameChanger).toBe(true);
    expect(gcCard.isUniversesBeyond).toBe(true);
  });

  test("derives backUrl for DFC/Battle layouts and forwards flavorName", () => {
    const battle = builderCardFromMetadata({
      ...SAMPLE_META,
      name: "Invasion of Ikoria // Zilortha, Apex of Ikoria",
      flavorName: "Stay with Me",
      layout: "transform",
    });
    expect(battle.flavorName).toBe("Stay with Me");
    expect(battle.backUrl).toBe(
      "https://cards.scryfall.io/normal/back/f/2/f29ba16f-c8fb-42fe-aabf-87089cb214a7.jpg",
    );
    expect(builderCardFromMetadata(SAMPLE_META).backUrl).toBeUndefined();
  });
});
