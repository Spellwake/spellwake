/** Canonical accepted cosmetic selections; IDs alone do not establish entitlement. */
import { z } from "zod";
import { identifierSchema } from "./primitives.ts";
export const appearanceSchema = z.strictObject({
  backId: identifierSchema,
  sleeveId: identifierSchema.nullable(),
  diceId: identifierSchema,
  petId: identifierSchema.nullable().optional(),
  playmatId: identifierSchema.nullable(),
  cardEffectId: identifierSchema.nullable().optional(),
  sleeveEffectId: identifierSchema.nullable().optional(),
  playmatEffectId: identifierSchema.nullable().optional(),
});
export type AppearanceSelection = z.infer<typeof appearanceSchema>;
