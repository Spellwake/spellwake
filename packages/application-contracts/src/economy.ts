/** Immutable economy intent; prices, ownership, holds and outcomes remain server authority. */
import { z } from "zod";
import { packQuantitySchema } from "./pack-shop.ts";
import {
  amountSchema,
  identifierSchema,
  positiveAmountSchema,
} from "./primitives.ts";

export const assetLineSchema = z.strictObject({
  assetId: identifierSchema,
  quantity: positiveAmountSchema,
});
export const assetBundleSchema = z
  .array(assetLineSchema)
  .max(100)
  .refine(
    (lines) => new Set(lines.map((line) => line.assetId)).size === lines.length,
  );
export const sealedProductLineSchema = z.enum([
  "draft_booster",
  "play_booster",
  "set_booster",
  "collector_booster",
  "jumpstart_booster",
  "theme_booster",
  "micro_booster",
  "promo_pack",
  "tournament_pack",
  "prerelease_pack",
  "booster_box",
  "bundle",
  "gift_bundle",
  "commander_deck",
  "precon_deck",
  "starter_kit",
  "duel_deck",
  "secret_lair",
  "box_set",
  "anthology_box",
  "multiplayer_box",
  "sealed_case",
]);
export type SealedProductLineContract = z.infer<typeof sealedProductLineSchema>;

export const sealedPhysicalModelKindSchema = z.enum([
  "theme_booster",
  "collector_display_box",
  "planeswalker_window_box",
  "scene_box",
  "spellbook_vault",
  "booster_pack",
  "prerelease_pack",
  "booster_box",
  "bundle_box",
  "commander_precon_box",
  "starter_kit_box",
  "secret_lair_sleeve",
  "collector_vault_box",
  "vintage_deck_box",
  "multiplayer_board_box",
  "master_carton",
  "modern_deck_box",
  "draft_multipack",
  "collector_tin",
  "toolkit_box",
  "multi_deck_display",
  "secret_lair_bundle_box",
  "modern_tournament_pack",
]);
export type SealedPhysicalModelKindContract = z.infer<
  typeof sealedPhysicalModelKindSchema
>;

export const sealedLegalityScopeSchema = z.enum([
  "tournament_legal",
  "casual_un_set",
  "memorabilia_gold_border",
]);
export type SealedLegalityScopeContract = z.infer<
  typeof sealedLegalityScopeSchema
>;

export const sealedFinishKindSchema = z.enum([
  "nonfoil",
  "traditional",
  "etched",
  "galaxy",
  "surge",
  "fractured",
  "halo",
  "gilded",
  "neon_ink",
  "pattern_foil",
  "double_rainbow",
  "confetti",
  "oil_slick",
  "textured",
  "raised_foil",
  "ripple",
  "first_place",
  "silver_scroll",
]);
export type SealedFinishKindContract = z.infer<typeof sealedFinishKindSchema>;

export const sealedRevealModeSchema = z.enum(["mystery", "known"]);
export type SealedRevealMode = z.infer<typeof sealedRevealModeSchema>;

export const sealedRevealCardSchema = z.strictObject({
  printingId: identifierSchema,
  finishKind: sealedFinishKindSchema.default("nonfoil"),
  serialNumber: z.string().regex(/^[\x20-\x7E]{1,32}$/).optional(),
  chapter: z.number().int().min(0).max(32).optional(),
  reveal: sealedRevealModeSchema.optional(),
});
export type SealedRevealCard = z.infer<typeof sealedRevealCardSchema>;

export const sealedGrantSchema = z.strictObject({
  sealedProductId: identifierSchema.nullable().optional(),
  inventoryAssetId: identifierSchema.nullable().optional(),
  skuKey: z.string().min(1).max(128),
  title: z.string().min(1).max(200),
  setCode: z.string().min(1).max(16).nullable().optional(),
  productLine: sealedProductLineSchema,
  physicalModelKind: sealedPhysicalModelKindSchema,
  packCount: z.number().int().positive().nullable().optional(),
  quantity: positiveAmountSchema,
});
export type SealedGrant = z.infer<typeof sealedGrantSchema>;

export const sealedRevealPackSchema = z.strictObject({
  packCode: z.string().regex(/^[\x20-\x7E]{1,96}$/),
  setCode: z.string().regex(/^[A-Za-z0-9]{2,16}$/),
  cards: z.array(sealedRevealCardSchema).min(1).max(400),
});
export type SealedRevealPack = z.infer<typeof sealedRevealPackSchema>;

export const sealedRevealTreeSchema = z.strictObject({
  containerSkuKey: z.string().regex(/^[a-z0-9][a-z0-9_-]{2,95}$/).optional(),
  packs: z.array(sealedRevealPackSchema).min(1).max(240),
});
export type SealedRevealTree = z.infer<typeof sealedRevealTreeSchema>;

export const sealedProductCatalogItemSchema = z.strictObject({
  id: identifierSchema,
  skuKey: z.string().regex(/^[a-z0-9][a-z0-9_-]{2,95}$/),
  setCode: z.string().regex(/^[A-Za-z0-9]{2,16}$/),
  title: z.string().min(1).max(200),
  productLine: sealedProductLineSchema,
  physicalModelKind: sealedPhysicalModelKindSchema,
  legalityScope: sealedLegalityScopeSchema,
  packCount: z.number().int().positive().nullable(),
  cardCount: z.number().int().positive().nullable(),
  isContainer: z.boolean(),
  msrpUsdCents: z.number().int().positive(),
  basePriceCoins: positiveAmountSchema,
  packEquivalentUnits: z.number().int().positive(),
  recipe: z.array(z.unknown()).min(1).max(256),
});
export type SealedProductCatalogItem = z.infer<
  typeof sealedProductCatalogItemSchema
>;

export const economyCommandSchema = z.discriminatedUnion("kind", [
  z.strictObject({
    kind: z.literal("trade_create"),
    command: z
      .strictObject({
        requestId: identifierSchema,
        recipientId: identifierSchema,
        give: assetBundleSchema,
        request: assetBundleSchema,
      })
      .refine((command) => command.give.length + command.request.length > 0),
  }),
  z.strictObject({
    kind: z.literal("trade_response"),
    command: z.strictObject({
      requestId: identifierSchema,
      tradeId: identifierSchema,
      action: z.enum(["accept", "reject", "cancel"]),
    }),
  }),
  z.strictObject({
    kind: z.literal("listing_create"),
    command: z.strictObject({
      requestId: identifierSchema,
      lot: assetLineSchema,
      totalPrice: positiveAmountSchema,
    }),
  }),
  z.strictObject({
    kind: z.literal("listing_cancel"),
    command: z.strictObject({
      requestId: identifierSchema,
      listingId: identifierSchema,
    }),
  }),
  z.strictObject({
    kind: z.literal("listing_buy"),
    command: z.strictObject({
      requestId: identifierSchema,
      listingId: identifierSchema,
      expectedRevision: positiveAmountSchema,
      expectedTotal: positiveAmountSchema,
    }),
  }),
  z.strictObject({
    kind: z.literal("pack_buy"),
    command: z.strictObject({
      requestId: identifierSchema,
      recipeId: identifierSchema,
      expectedPolicyId: identifierSchema,
      quantity: packQuantitySchema,
      expectedRevision: amountSchema,
      expectedTotal: positiveAmountSchema,
    }),
  }),
  z.strictObject({
    kind: z.literal("pack_open"),
    command: z.strictObject({
      requestId: identifierSchema,
      inventoryAssetId: identifierSchema,
    }),
  }),
  z.strictObject({
    kind: z.literal("container_unpack"),
    command: z.strictObject({
      requestId: identifierSchema,
      inventoryAssetId: identifierSchema,
    }),
  }),
]);
export type EconomyCommand = z.infer<typeof economyCommandSchema>;

/** Committed contents only; server randomness and private recipe proofs never cross this boundary. */
export const ownedPackOutcomeSchema = z.strictObject({
  accountId: identifierSchema,
  outcome: z
    .strictObject({
      id: identifierSchema,
      inventoryAssetId: identifierSchema,
      recipeId: identifierSchema,
      operationId: identifierSchema,
      contents: z
        .array(
          z.strictObject({
            printingId: identifierSchema,
            quantity: positiveAmountSchema,
          }),
        )
        .min(0)
        .max(10000),
      revealTree: sealedRevealTreeSchema.optional(),
      sealedGrants: z.array(sealedGrantSchema).max(240).optional(),
      revealMode: sealedRevealModeSchema.optional(),
    })
    .refine((outcome) => {
      if (
        outcome.contents.length === 0 &&
        (outcome.sealedGrants?.length ?? 0) === 0
      ) {
        return false;
      }
      const expected = new Map<string, bigint>();
      let total = 0n;
      for (const card of outcome.contents) {
        if (
          !positiveAmountSchema.safeParse(card.quantity).success ||
          expected.has(card.printingId)
        )
          return false;
        const qty = BigInt(card.quantity);
        expected.set(card.printingId, qty);
        total += qty;
      }
      if (total > 64000n) return false;
      if (outcome.revealTree) {
        const revealed = new Map<string, bigint>();
        let revealedTotal = 0n;
        for (const pack of outcome.revealTree.packs) {
          for (const card of pack.cards) {
            revealed.set(
              card.printingId,
              (revealed.get(card.printingId) ?? 0n) + 1n,
            );
            revealedTotal += 1n;
            if (revealedTotal > 64000n) return false;
          }
        }
        if (revealedTotal !== total || revealed.size !== expected.size) {
          return false;
        }
        for (const [printingId, qty] of expected) {
          if (revealed.get(printingId) !== qty) return false;
        }
      }
      return true;
    }),
});
export type OwnedPackOutcome = z.infer<typeof ownedPackOutcomeSchema>;

/** Fixed-target commands cannot accept an acknowledgment for a different resource. */
export function economyAckMatches(
  command: EconomyCommand,
  resourceId: string,
): boolean {
  switch (command.kind) {
    case "trade_response":
      return resourceId === command.command.tradeId;
    case "listing_cancel":
    case "listing_buy":
      return resourceId === command.command.listingId;
    default:
      return identifierSchema.safeParse(resourceId).success;
  }
}
export const economyCommandErrorsSchema = z.union([
  z.strictObject({
    account: z.enum(["account unavailable", "market accounts unavailable"]),
  }),
  z.strictObject({ contact: z.literal("trade contact unavailable") }),
  z.strictObject({
    assets: z.enum([
      "invalid trade bundle",
      "trade assets unavailable",
      "not enough available offered assets",
      "trade assets no longer available",
      "not enough available assets",
      "market assets no longer available",
    ]),
  }),
  z.strictObject({
    trade: z.enum(["trade action unavailable", "trade is already terminal"]),
  }),
  z.strictObject({
    listing: z.enum([
      "invalid whole-lot listing",
      "invalid whole-lot listing (minimum 1 coin per unit)",
      "listing unavailable",
      "listing terms or state changed",
    ]),
  }),
  z.strictObject({
    restriction: z.string().min(1),
  }),
  z.strictObject({
    value: z.literal("restricted outgoing value exceeds the allowed limit"),
  }),
  z.strictObject({
    product: z.enum(["opening recipe not qualified", "product unavailable"]),
  }),
  z.strictObject({
    quote: z.enum([
      "invalid purchase terms",
      "stock or price changed; request a new quote",
    ]),
  }),
  z.strictObject({ coins: z.literal("not enough available coins") }),
  z.strictObject({
    pack: z.enum([
      "owned pack unavailable",
      "opening recipe not qualified",
      "no unheld pack available",
    ]),
  }),
]);
