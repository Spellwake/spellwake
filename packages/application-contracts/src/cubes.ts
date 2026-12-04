import { z } from "zod";
import { identifierSchema, instantSchema } from "./primitives.ts";

export const cubeModeSchema = z.enum(["open", "collection"]);
export type CubeMode = z.infer<typeof cubeModeSchema>;

export const cubeDraftMethodSchema = z.enum(["booster_draft", "sealed"]);
export type CubeDraftMethod = z.infer<typeof cubeDraftMethodSchema>;

export const cubeCollationModeSchema = z.enum(["random", "tagged_slots"]);
export type CubeCollationMode = z.infer<typeof cubeCollationModeSchema>;

export const cubeCollationSlotSchema = z.strictObject({
  tag: z.string().trim().min(1).max(32).nullable(),
  count: z.number().int().min(1).max(30),
});
export type CubeCollationSlot = z.infer<typeof cubeCollationSlotSchema>;

export const cubeRulesSchema = z
  .strictObject({
    draftMethod: cubeDraftMethodSchema,
    packCount: z.number().int().min(1).max(12),
    packSize: z.number().int().min(5).max(30),
    picksPerPass: z.number().int().min(1).max(4),
    burnsPerPass: z.number().int().min(0).max(4),
    collationMode: cubeCollationModeSchema,
    collationSlots: z.array(cubeCollationSlotSchema).nullable(),
    isCommanderCube: z.boolean(),
    minDeckSize: z.number().int().min(30).max(100),
    startingLife: z.number().int().min(10).max(60),
    unlimitedBasicLands: z.boolean(),
  })
  .refine((r) => r.picksPerPass + r.burnsPerPass <= r.packSize, {
    message: "picksPerPass + burnsPerPass must not exceed packSize",
  })
  .refine(
    (r) =>
      r.collationMode !== "tagged_slots" ||
      (Array.isArray(r.collationSlots) &&
        r.collationSlots.length > 0 &&
        r.collationSlots.reduce((sum, s) => sum + s.count, 0) === r.packSize),
    {
      message: "tagged_slots requires non-empty collationSlots summing to packSize",
    },
  );
export type CubeRules = z.infer<typeof cubeRulesSchema>;

export const cubeSummarySchema = z.strictObject({
  id: identifierSchema,
  mode: cubeModeSchema,
  name: z.string().min(1).max(128),
  description: z.string().nullable(),
  faceDefinitionId: identifierSchema.nullable(),
  faceCustomCardRevisionId: identifierSchema.nullable(),
  currentRevisionId: identifierSchema.nullable(),
  cardCount: z.number().int().nonnegative(),
  hasCustomCards: z.boolean(),
  playable: z.boolean(),
  isCommanderCube: z.boolean(),
  defaultDraftMethod: cubeDraftMethodSchema,
  defaultPackCount: z.number().int().min(1).max(12),
  defaultPackSize: z.number().int().min(5).max(30),
  updatedAt: instantSchema,
});
export type CubeSummary = z.infer<typeof cubeSummarySchema>;

export const cubeListResponseSchema = z.strictObject({
  cubes: z.array(cubeSummarySchema),
});
export type CubeListResponse = z.infer<typeof cubeListResponseSchema>;

export const cubeEntryInputSchema = z.strictObject({
  definitionId: identifierSchema,
  printingId: identifierSchema.nullable().optional(),
  quantity: z.number().int().min(1).max(99).default(1),
  tags: z.array(z.string().min(1).max(32)).default([]),
});
export type CubeEntryInput = z.infer<typeof cubeEntryInputSchema>;

export const cubeCustomEntryInputSchema = z.strictObject({
  customCardRevisionId: identifierSchema,
  quantity: z.number().int().min(1).max(99).default(1),
  tags: z.array(z.string().min(1).max(32)).default([]),
});
export type CubeCustomEntryInput = z.infer<typeof cubeCustomEntryInputSchema>;
