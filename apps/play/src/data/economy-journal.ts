/** Immutable economic attempts; saved records never authorize automatic submission. */
import { z } from "zod";
import {
  identifierSchema,
  buyListingPartialRequestSchema,
  economyCommandSchema,
  economyCommandErrorsSchema,
  economyCommandDispositionSchema,
  economyAckMatches,
  commandAckSchema,
} from "@spellwake/application-contracts";
import { publicOrigin } from "./application-api";
import { createIntentJournal } from "./intent-journal";

const sealedBuySchema = z.strictObject({
  kind: z.literal("sealed_buy"),
  command: z.strictObject({
    requestId: identifierSchema,
    poolId: identifierSchema,
    sealedProductId: identifierSchema,
    quantity: z.number().int().min(1).max(1000),
    maxTotalCoins: z.string().regex(/^\d{1,78}$/),
  }),
});
export const journalIntentSchema = z.union([
  economyCommandSchema,
  sealedBuySchema,
  z.strictObject({
    kind: z.literal("listing_partial"),
    command: buyListingPartialRequestSchema.extend({
      listingId: identifierSchema,
    }),
  }),
]);
export type JournalIntent = z.infer<typeof journalIntentSchema>;

export const economySlotSchema = z.strictObject({
  kind: z.enum([
    "trade_create",
    "trade_response",
    "listing_create",
    "listing_cancel",
    "listing_buy",
    "pack_buy",
    "sealed_buy",
    "pack_open",
    "container_unpack",
  ]),
  targetId: identifierSchema,
});
export type EconomySlot = z.infer<typeof economySlotSchema>;
/** A response action shares its trade slot; changed terms cannot replace an unresolved attempt. */
export function economyIntentSlot(intent: JournalIntent): EconomySlot {
  switch (intent.kind) {
    case "trade_create":
      return { kind: intent.kind, targetId: intent.command.recipientId };
    case "trade_response":
      return { kind: intent.kind, targetId: intent.command.tradeId };
    case "listing_partial":
      return { kind: "listing_buy", targetId: intent.command.listingId };
    case "listing_create":
      return { kind: intent.kind, targetId: intent.command.lot.assetId };
    case "listing_cancel":
    case "listing_buy":
      return { kind: intent.kind, targetId: intent.command.listingId };
    case "sealed_buy":
      return { kind: intent.kind, targetId: intent.command.sealedProductId };
    case "pack_buy":
      return { kind: intent.kind, targetId: intent.command.recipeId };
    case "pack_open":
    case "container_unpack":
      return { kind: intent.kind, targetId: intent.command.inventoryAssetId };
  }
}
const scopedSchema = z.strictObject({
  subjectId: identifierSchema,
  intent: journalIntentSchema,
});
export type ScopedEconomyIntent = z.infer<typeof scopedSchema>;

/** Bind exact provider subject, API, account, operation and target before storing any attempt. */
export function createEconomyJournal(
  origin: string,
  accountId: string,
  subjectId: string,
  slotInput: EconomySlot,
  getStorage: () => Pick<Storage, "getItem" | "setItem">,
) {
  if (publicOrigin(origin) !== origin)
    throw new Error("Economy recovery scope is unavailable.");
  identifierSchema.parse(accountId);
  identifierSchema.parse(subjectId);
  const slot = economySlotSchema.parse(slotInput);
  const key = `spellwake.economy-command.v1:${origin}:${accountId}:${slot.kind}:${slot.targetId}`;
  const commandSchema = scopedSchema.refine((command) => {
    const target = economyIntentSlot(command.intent);
    return (
      command.subjectId === subjectId &&
      target.kind === slot.kind &&
      target.targetId === slot.targetId
    );
  });
  const source = {
    version: z.literal(1),
    apiOrigin: z.literal(origin),
    accountId: z.literal(accountId),
    command: commandSchema,
  };
  const schema = z
    .discriminatedUnion("state", [
      z.strictObject({ ...source, state: z.literal("unresolved") }),
      z.strictObject({
        ...source,
        state: z.literal("accepted"),
        ack: commandAckSchema,
      }),
      z.strictObject({
        ...source,
        state: z.literal("rejected"),
        errors: economyCommandErrorsSchema,
      }),
    ])
    .refine(
      (entry) =>
        entry.state !== "accepted" ||
        entry.command.intent.kind === "sealed_buy" ||
        entry.command.intent.kind === "listing_partial" ||
        economyAckMatches(entry.command.intent, entry.ack.resourceId),
    );
  return {
    ...createIntentJournal<
      ScopedEconomyIntent,
      z.infer<typeof economyCommandErrorsSchema>
    >(
      key,
      origin,
      accountId,
      schema,
      commandSchema,
      economyCommandDispositionSchema,
      (command) => command.intent.command.requestId,
      getStorage,
    ),
    origin,
    accountId,
    subjectId,
    slot,
  };
}
