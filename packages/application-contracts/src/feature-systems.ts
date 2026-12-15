import { z } from "zod";
import {
  amountSchema,
  identifierSchema,
  instantSchema,
  positiveAmountSchema,
} from "./primitives.ts";

// ---------------------------------------------------------------------------
// 1. Sealed Product Full-Coverage Catalog
// ---------------------------------------------------------------------------
export const sealedProductCatalogEntrySchema = z.strictObject({
  id: identifierSchema,
  skuKey: z.string().min(1),
  setCode: z.string().min(1),
  title: z.string().min(1),
  productLine: z.string().min(1),
  physicalModelKind: z.string().min(1),
  legalityScope: z.string().min(1),
  packCount: z.number().int().nonnegative().nullable(),
  cardCount: z.number().int().nonnegative().nullable(),
  isContainer: z.boolean(),
  msrpUsdCents: z.number().int().nonnegative(),
  basePriceCoins: amountSchema,
  packEquivalentUnits: z.number().int().nonnegative(),
  recipe: z.unknown(),
});
export type SealedProductCatalogEntry = z.infer<
  typeof sealedProductCatalogEntrySchema
>;

export const sealedProductCatalogResponseSchema = z.strictObject({
  products: z.array(sealedProductCatalogEntrySchema),
});
export type SealedProductCatalogResponse = z.infer<
  typeof sealedProductCatalogResponseSchema
>;

// ---------------------------------------------------------------------------
// 2. Commander Deck Bracket Badge
// ---------------------------------------------------------------------------
export const deckBracketBadgeSchema = z.strictObject({
  deckRevisionId: identifierSchema,
  deterministicFloor: z.number().int().min(1).max(5),
  assessedBracket: z.number().int().min(1).max(5),
  layer2Source: z.string(),
  includesUb: z.boolean(),
  publicTags: z.array(z.string()),
});
export type DeckBracketBadge = z.infer<typeof deckBracketBadgeSchema>;

// ---------------------------------------------------------------------------
// 3. Commit-Reveal Shuffle & Opening D20 Entropy Proofs
// ---------------------------------------------------------------------------
export const gameEntropyCommitmentSchema = z.strictObject({
  gameId: identifierSchema,
  algorithm: z.string().min(1),
  seedCommitment: z.string().regex(/^[0-9a-f]{64}$/),
  committedAt: instantSchema,
  revealEligible: z.boolean(),
});
export type GameEntropyCommitment = z.infer<typeof gameEntropyCommitmentSchema>;

export const openingRollRevealSchema = z.strictObject({
  seatIds: z.array(identifierSchema),
  rollRounds: z.array(z.array(z.number().int().min(1).max(20))),
  chooserSeatId: identifierSchema,
});
export type OpeningRollReveal = z.infer<typeof openingRollRevealSchema>;

export const matchEntropyRevealSchema = z.strictObject({
  gameId: identifierSchema,
  algorithm: z.string().min(1),
  seedCommitment: z.string().regex(/^[0-9a-f]{64}$/),
  masterSeed: z.string().regex(/^[0-9a-f]{64}$/),
  committedAt: instantSchema,
  openingRoll: openingRollRevealSchema.nullable().optional(),
});
export type MatchEntropyReveal = z.infer<typeof matchEntropyRevealSchema>;

// ---------------------------------------------------------------------------
// 4. Collection Event Calendar, Blind Limited Pods, Swiss & Trophies
// ---------------------------------------------------------------------------
export const collectionCalendarPackMixEntrySchema = z.strictObject({
  sealedProductId: identifierSchema,
  setCode: z.string().min(1),
  setName: z.string().nullable().optional(),
  title: z.string().min(1),
  quantity: z.number().int().positive(),
  productLine: z.string().nullable().optional(),
  ownedPacks: z.number().int().nonnegative().optional(),
});
export type CollectionCalendarPackMixEntry = z.infer<
  typeof collectionCalendarPackMixEntrySchema
>;

export const collectionCalendarOccurrenceSchema = z.strictObject({
  id: identifierSchema,
  idempotencyKey: z.string().min(1),
  eventKind: z.string().min(1),
  title: z.string().min(1),
  formatKey: z.string().min(1),
  setCode: z.string().nullable(),
  setName: z.string().nullable().optional(),
  spoilerPackMix: z.array(z.string()).nullable().optional(),
  packMix: z.array(collectionCalendarPackMixEntrySchema).nullable().optional(),
  flightLabel: z.string().nullable().optional(),
  commanderBracket: z.number().int().min(1).max(5).nullable().optional(),
  entryCoins: z.number().int().nonnegative().optional(),
  burnCoins: z.number().int().nonnegative().optional(),
  houseBonusCoins: z.number().int().nonnegative().optional(),
  houseBonusMaxPlayers: z.number().int().nonnegative().max(256).optional(),
  requiredProductKind: z.string().nullable().optional(),
  requiredProductQty: z.number().int().nonnegative().optional(),
  minPlayers: z.number().int().positive().optional(),
  maxPlayers: z.number().int().positive().optional(),
  trophyTitle: z.string().optional(),
  startsAt: instantSchema,
  lobbyExpiresAt: instantSchema.nullable().optional(),
  unifiedEventId: identifierSchema.nullable().optional(),
  limitedEventId: identifierSchema.nullable(),
  swissTournamentId: identifierSchema.nullable(),
  participantCount: z.number().int().nonnegative().optional(),
  myParticipantId: identifierSchema.nullable().optional(),
  myOwnedPacks: z.number().int().nonnegative().optional(),
  state: z.string().min(1),
});
export type CollectionCalendarOccurrence = z.infer<
  typeof collectionCalendarOccurrenceSchema
>;

export const collectionEventCalendarResponseSchema = z.strictObject({
  occurrences: z.array(collectionCalendarOccurrenceSchema),
});
export type CollectionEventCalendarResponse = z.infer<
  typeof collectionEventCalendarResponseSchema
>;

export const limitedPodSeatSchema = z.strictObject({
  seatIndex: z.number().int().nonnegative(),
  seatLabel: z.string().min(1),
  controllerKind: z.string().min(1),
  teamIndex: z.number().int().nonnegative().nullable(),
  isSelf: z.boolean(),
  enrollmentId: identifierSchema.nullable(),
  accountId: identifierSchema.nullable(),
  wins: z.number().int().nonnegative(),
  losses: z.number().int().nonnegative(),
  draws: z.number().int().nonnegative(),
  matchesCompleted: z.number().int().nonnegative(),
  dropped: z.boolean(),
  enrolledAt: instantSchema.nullable(),
});
export type LimitedPodSeat = z.infer<typeof limitedPodSeatSchema>;

export const limitedPodRosterSchema = z.strictObject({
  eventId: identifierSchema,
  playMode: z.string().min(1),
  state: z.string().min(1),
  podBlinded: z.boolean(),
  maxSeats: z.number().int().positive(),
  seats: z.array(limitedPodSeatSchema),
});
export type LimitedPodRoster = z.infer<typeof limitedPodRosterSchema>;

export const limitedEnrollAckSchema = z.strictObject({
  resourceId: identifierSchema,
  seatIndex: z.number().int().nonnegative(),
});
export type LimitedEnrollAck = z.infer<typeof limitedEnrollAckSchema>;

export const eventResourceAckSchema = z.strictObject({
  resourceId: identifierSchema,
});
export type EventResourceAck = z.infer<typeof eventResourceAckSchema>;

export const accountTrophySchema = z.strictObject({
  id: identifierSchema,
  eventKind: z.string().min(1),
  sourceEventId: identifierSchema,
  formatKey: z.string().min(1),
  title: z.string().min(1),
  recordLabel: z.string().min(1),
  awardedAt: instantSchema,
});
export type AccountTrophy = z.infer<typeof accountTrophySchema>;

export const accountTrophiesResponseSchema = z.strictObject({
  accountId: identifierSchema,
  trophies: z.array(accountTrophySchema),
});
export type AccountTrophiesResponse = z.infer<
  typeof accountTrophiesResponseSchema
>;

// ---------------------------------------------------------------------------
// 5. Anti-Snipe Delayed Spectator Stream Window
// ---------------------------------------------------------------------------
export const spectatorStreamWindowSchema = z.strictObject({
  matchId: identifierSchema,
  delaySeconds: z.number().int().nonnegative(),
  visibleThroughAt: instantSchema,
  revealHandsAfterDelay: z.boolean(),
  broadcastOverlayEnabled: z.boolean(),
  isOrganizer: z.boolean(),
});
export type SpectatorStreamWindow = z.infer<typeof spectatorStreamWindowSchema>;

// ---------------------------------------------------------------------------
// 6. Marketplace Partial-Lot Fills & Buy Orders
// ---------------------------------------------------------------------------
export const marketFillAckSchema = z.strictObject({
  resourceId: identifierSchema,
  remainingQuantity: amountSchema,
  feeCoins: amountSchema,
});
export type MarketFillAck = z.infer<typeof marketFillAckSchema>;

export const marketBuyOrderAckSchema = z.strictObject({
  resourceId: identifierSchema,
  orderId: identifierSchema.nullable().optional(),
  filledQuantity: amountSchema.optional(),
  remainingOrderQuantity: amountSchema.optional(),
  spentCoins: amountSchema.optional(),
  feeCoins: amountSchema.optional(),
});
export type MarketBuyOrderAck = z.infer<typeof marketBuyOrderAckSchema>;

export const buyListingPartialRequestSchema = z.strictObject({
  quantity: positiveAmountSchema,
  expectedRevision: positiveAmountSchema,
  requestId: identifierSchema,
});
export type BuyListingPartialRequest = z.infer<
  typeof buyListingPartialRequestSchema
>;

export const placeBuyOrderRequestSchema = z.union([
  z.strictObject({
    assetId: identifierSchema,
    quantity: positiveAmountSchema,
    unitPriceCoins: positiveAmountSchema,
    requestId: identifierSchema,
  }),
  z.strictObject({
    externalPrintingRef: z.string().regex(/^[\x21-\x7e]{1,128}$/),
    finish: z.enum(["nonfoil", "foil", "etched"]),
    quantity: positiveAmountSchema,
    unitPriceCoins: positiveAmountSchema,
    requestId: identifierSchema,
  }),
]);
export type PlaceBuyOrderRequest = z.infer<typeof placeBuyOrderRequestSchema>;

export const fillBuyOrderRequestSchema = z.strictObject({
  quantity: positiveAmountSchema,
  requestId: identifierSchema,
});
export type FillBuyOrderRequest = z.infer<typeof fillBuyOrderRequestSchema>;
