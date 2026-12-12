import { describe, expect, test } from "bun:test";
import {
  economyCommandSchema,
  ownedPackOutcomeSchema,
  sealedFinishKindSchema,
  sealedLegalityScopeSchema,
  sealedPhysicalModelKindSchema,
  sealedProductCatalogItemSchema,
  sealedProductLineSchema,
  sealedRevealTreeSchema,
} from "./economy.ts";

const ID_1 = "11111111-1111-4111-8111-111111111111";
const ID_2 = "22222222-2222-4222-8222-222222222222";
const ID_3 = "33333333-3333-4333-8333-333333333333";
const ID_4 = "44444444-4444-4444-8444-444444444444";
const ID_5 = "55555555-5555-4555-8555-555555555555";

describe("sealed product catalog & container_unpack contracts", () => {
  test("covers all 22 product lines, 16 physical 3D models, 3 legality scopes, and 18 foil shaders", () => {
    expect(sealedProductLineSchema.options).toHaveLength(22);
    expect(sealedPhysicalModelKindSchema.options).toHaveLength(16);
    expect(sealedLegalityScopeSchema.options).toHaveLength(3);
    expect(sealedFinishKindSchema.options).toHaveLength(18);
  });

  test("validates container_unpack economy command and rejects extra authority fields", () => {
    const valid = {
      kind: "container_unpack" as const,
      command: { requestId: ID_1, inventoryAssetId: ID_2 },
    };
    expect(economyCommandSchema.parse(valid)).toEqual(valid);
    expect(
      economyCommandSchema.safeParse({
        ...valid,
        command: { ...valid.command, seed: "forged" },
      }).success,
    ).toBe(false);
  });

  test("supports optional hierarchical revealTree on ownedPackOutcomeSchema while preserving flat contents", () => {
    const base = {
      accountId: ID_1,
      outcome: {
        id: ID_2,
        inventoryAssetId: ID_3,
        recipeId: ID_4,
        operationId: ID_5,
        contents: [{ printingId: ID_1, quantity: "1" }],
      },
    };
    expect(ownedPackOutcomeSchema.safeParse(base).success).toBe(true);

    const withTree = {
      ...base,
      outcome: {
        ...base.outcome,
        revealTree: {
          containerSkuKey: "fdn_play_booster_box_36",
          packs: [
            {
              packCode: "fdn-play-01",
              setCode: "FDN",
              cards: [
                {
                  printingId: ID_1,
                  finishKind: "double_rainbow" as const,
                  serialNumber: "042 / 500",
                  chapter: 2,
                },
              ],
            },
          ],
        },
      },
    };
    expect(sealedRevealTreeSchema.safeParse(withTree.outcome.revealTree).success).toBe(true);
    expect(ownedPackOutcomeSchema.safeParse(withTree).success).toBe(true);

    // Mismatched revealTree printingId or quantity must fail closed.
    const mismatched = {
      ...base,
      outcome: {
        ...base.outcome,
        revealTree: {
          packs: [
            {
              packCode: "fdn-play-01",
              setCode: "FDN",
              cards: [{ printingId: ID_2, finishKind: "nonfoil" as const }],
            },
          ],
        },
      },
    };
    expect(ownedPackOutcomeSchema.safeParse(mismatched).success).toBe(false);
  });

  test("validates sealed product catalog RPC rows", () => {
    const row = {
      id: ID_1,
      skuKey: "lea_vintage_starter_deck",
      setCode: "LEA",
      title: "Limited Edition Alpha 60-Card Starter Deck",
      productLine: "tournament_pack" as const,
      physicalModelKind: "vintage_deck_box" as const,
      legalityScope: "tournament_legal" as const,
      packCount: null,
      cardCount: 60,
      isContainer: false,
      msrpUsdCents: 795,
      basePriceCoins: "3500",
      packEquivalentUnits: 4,
      recipe: [{ sheet: "lea_rare", count: 2 }],
    };
    expect(sealedProductCatalogItemSchema.safeParse(row).success).toBe(true);
  });
});
