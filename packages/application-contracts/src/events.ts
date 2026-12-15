import { z } from "zod";
import { amountSchema, identifierSchema, instantSchema } from "./primitives.ts";

export const eventOriginSchema = z.enum([
  "player",
  "system_scheduled",
  "system_queue",
]);
export type EventOrigin = z.infer<typeof eventOriginSchema>;

export const eventPlayModeSchema = z.enum(["open", "collection"]);
export type EventPlayMode = z.infer<typeof eventPlayModeSchema>;

export const eventVisibilitySchema = z.enum([
  "open",
  "friends_only",
  "invite_only",
]);
export type EventVisibility = z.infer<typeof eventVisibilitySchema>;

export const eventCardSourceSchema = z.enum([
  "constructed",
  "booster_draft",
  "sealed_deck",
  "prerelease_sealed",
  "cube_draft",
  "cube_sealed",
]);
export type EventCardSource = z.infer<typeof eventCardSourceSchema>;

export const eventTournamentStructureSchema = z.enum([
  "single_match",
  "swiss",
  "single_elimination",
  "round_robin",
  "multiplayer_pods",
]);
export type EventTournamentStructure = z.infer<
  typeof eventTournamentStructureSchema
>;

export const eventLimitedOwnershipSchema = z.enum([
  "keeper",
  "host_keeps_all",
  "system_phantom",
  "open_free",
]);
export type EventLimitedOwnership = z.infer<typeof eventLimitedOwnershipSchema>;

export const eventPackFundingModeSchema = z.enum([
  "none",
  "player_funded",
  "host_funded",
]);
export type EventPackFundingMode = z.infer<typeof eventPackFundingModeSchema>;

export const eventStateSchema = z.enum([
  "scheduled",
  "lobby",
  "drafting",
  "deckbuilding",
  "running",
  "completed",
  "canceled",
]);
export type EventState = z.infer<typeof eventStateSchema>;

export const eventPrizeSourceKindSchema = z.enum([
  "host_asset",
  "supply_purchase",
  "system_coin_pool",
]);
export type EventPrizeSourceKind = z.infer<typeof eventPrizeSourceKindSchema>;

export const eventPrizeDispositionSchema = z.enum([
  "pending",
  "awarded_to_human",
  "eaten_by_bot",
  "forfeited_retired",
  "released",
]);
export type EventPrizeDisposition = z.infer<typeof eventPrizeDispositionSchema>;

export const eventSummarySchema = z.strictObject({
  id: identifierSchema,
  origin: eventOriginSchema,
  hostAccountId: identifierSchema.nullable(),
  hostIsSpectator: z.boolean(),
  playMode: eventPlayModeSchema,
  visibility: eventVisibilitySchema,
  title: z.string().min(1).max(160),
  flightLabel: z.string().min(1).max(120).nullable(),
  cardSource: eventCardSourceSchema,
  tournamentStructure: eventTournamentStructureSchema,
  tableProfileRevisionId: identifierSchema,
  formatId: identifierSchema.nullable(),
  commanderBracket: z.number().int().min(1).max(5).nullable(),
  cubeRevisionId: identifierSchema.nullable(),
  limitedOwnership: eventLimitedOwnershipSchema,
  packFundingMode: eventPackFundingModeSchema,
  requiredSealedProductId: identifierSchema.nullable(),
  requiredProductQty: z.number().int().min(0).max(12),
  targetSeats: z.number().int().min(2).max(128),
  minSeats: z.number().int().min(2).max(128),
  totalRounds: z.number().int().min(1).max(16),
  currentRound: z.number().int().nonnegative(),
  allowAiBots: z.boolean(),
  allowCustomCards: z.boolean(),
  shareHostDecks: z.boolean(),
  planechaseEnabled: z.boolean(),
  rangeOfInfluence: z.number().int().min(1).max(5).nullable(),
  isTwoHeadedGiant: z.boolean(),
  isRanked: z.boolean(),
  entryProductUnitCoins: amountSchema,
  prizeFeePerPlayerCoins: amountSchema,
  hostExtraFeeCoins: amountSchema,
  spectatorDelaySeconds: z.number().int().min(0).max(900),
  organizerZeroDelay: z.boolean(),
  state: eventStateSchema,
  startsAt: instantSchema.nullable(),
  lobbyExpiresAt: instantSchema.nullable(),
  trophyTitle: z.string().min(1).max(120).nullable(),
  createdAt: instantSchema,
  startedAt: instantSchema.nullable(),
  completedAt: instantSchema.nullable(),
});
export type EventSummary = z.infer<typeof eventSummarySchema>;

export const eventParticipantSchema = z.strictObject({
  id: identifierSchema,
  eventId: identifierSchema,
  seatIndex: z.number().int().nonnegative(),
  podIndex: z.number().int().nonnegative(),
  teamRef: z.string().min(1).max(32).nullable(),
  accountId: identifierSchema.nullable(),
  controllerKind: z.enum(["human", "ai"]),
  sponsorAccountId: identifierSchema.nullable(),
  aiTier: z.enum(["normal", "advanced"]).nullable(),
  deckRevisionId: identifierSchema.nullable(),
  ownedPacksUsed: z.number().int().nonnegative(),
  matchPoints: z.number().int().nonnegative(),
  matchesPlayed: z.number().int().nonnegative(),
  gameWins: z.number().int().nonnegative(),
  gameLosses: z.number().int().nonnegative(),
  consecutiveNoShows: z.number().int().nonnegative(),
  autoPickMode: z.boolean(),
  dropped: z.boolean(),
  activeCommitment: z.boolean(),
  finalRank: z.number().int().positive().nullable(),
  joinedAt: instantSchema,
});
export type EventParticipant = z.infer<typeof eventParticipantSchema>;

export const eventPrizeSlotSchema = z.strictObject({
  id: identifierSchema,
  eventId: identifierSchema,
  targetRank: z.number().int().positive(),
  sourceKind: eventPrizeSourceKindSchema,
  assetDefinitionId: identifierSchema.nullable(),
  sealedProductId: identifierSchema.nullable(),
  quantity: z.number().int().positive(),
  awardedParticipantId: identifierSchema.nullable(),
  disposition: eventPrizeDispositionSchema,
  createdAt: instantSchema,
  resolvedAt: instantSchema.nullable(),
});
export type EventPrizeSlot = z.infer<typeof eventPrizeSlotSchema>;

/** Public outcomes for the participating seats. Never includes shuffle material. */
export const tableOpeningSchema = z.strictObject({
  gameId: identifierSchema,
  preparing: z.literal(true).optional(),
  chooserSeatId: identifierSchema.nullable(),
  firstSeatId: identifierSchema.nullable(),
  yourChoice: z.boolean(),
  seats: z.array(z.strictObject({
    seatId: identifierSchema,
    name: z.string().nullable(),
    aiTier: z.string().nullable(),
    diceId: identifierSchema,
  })).min(2).max(6),
  fromPreviousGame: z.literal(true).optional(),
  rollRounds: z.array(z.array(z.number().int().min(1).max(20)).min(2).max(6)),
}).refine(({ seats, preparing, chooserSeatId, firstSeatId, yourChoice, fromPreviousGame, rollRounds }) => {
  if (preparing) {
    return chooserSeatId === null && firstSeatId === null && !yourChoice &&
      !fromPreviousGame && rollRounds.length === 0;
  }
  return seats.some(s => s.seatId === chooserSeatId) &&
    (!firstSeatId || seats.some(s => s.seatId === firstSeatId)) &&
    (fromPreviousGame ? seats.length === 2 && rollRounds.length === 0 : rollRounds.length > 0);
});
export type TableOpening = z.infer<typeof tableOpeningSchema>;

export const activeMatchSummarySchema = z.strictObject({
  opening: tableOpeningSchema.optional(),
  matchId: identifierSchema,
  state: z.string().min(1),
  mode: eventPlayModeSchema,
  structure: z.enum(["bo1", "bo3"]),
  eventId: identifierSchema.nullable(),
  eventPairingId: identifierSchema.nullable(),
}).refine(match => !match.opening?.fromPreviousGame || match.structure === "bo3");
export type ActiveMatchSummary = z.infer<typeof activeMatchSummarySchema>;

export const activeSyncEventSummarySchema = z.strictObject({
  awaitingStarter: z.boolean().optional(),
  eventId: identifierSchema,
  title: z.string().min(1).max(160),
  state: z.enum(["lobby", "drafting", "deckbuilding", "running"]),
  playMode: eventPlayModeSchema,
  cardSource: eventCardSourceSchema,
  tournamentStructure: eventTournamentStructureSchema,
  currentRound: z.number().int().nonnegative(),
  totalRounds: z.number().int().min(1).max(16),
  isHost: z.boolean(),
  hostIsSpectator: z.boolean(),
  participantId: identifierSchema.nullable(),
  seatIndex: z.number().int().nonnegative().nullable(),
});
export type ActiveSyncEventSummary = z.infer<
  typeof activeSyncEventSummarySchema
>;

export const activeSessionResponseSchema = z.strictObject({
  activeMatch: activeMatchSummarySchema.nullable(),
  activeSyncEvent: activeSyncEventSummarySchema.nullable(),
});
export type ActiveSessionResponse = z.infer<typeof activeSessionResponseSchema>;
