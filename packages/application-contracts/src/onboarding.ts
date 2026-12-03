import { z } from "zod";
import { identifierSchema, instantSchema } from "./primitives.ts";

/** Five monocolor Foundations (FDN) 30-card Welcome half-deck colors. */
export const foundationsHalfColorSchema = z.enum([
  "white",
  "blue",
  "black",
  "red",
  "green",
]);
export type FoundationsHalfColor = z.infer<typeof foundationsHalfColorSchema>;

/** Optional referral answers for the skippable onboarding discovery step. */
export const onboardingReferralSourceSchema = z.enum([
  "friend",
  "reddit",
  "youtube",
  "discord",
  "twitch",
  "search",
  "other",
]);
export type OnboardingReferralSource = z.infer<
  typeof onboardingReferralSourceSchema
>;

export const welcomeMilestoneStepSchema = z.strictObject({
  gamesRequired: z.number().int().positive(),
  rewardCoins: z.number().int().positive(),
  claimed: z.boolean(),
  awardedAt: instantSchema.nullable(),
});
export type WelcomeMilestoneStep = z.infer<typeof welcomeMilestoneStepSchema>;

export const welcomeMilestonesSchema = z.strictObject({
  qualifyingGames: z.number().int().nonnegative(),
  totalEarnedCoins: z.number().int().nonnegative(),
  totalPossibleCoins: z.number().int().positive(),
  allClaimed: z.boolean(),
  steps: z.array(welcomeMilestoneStepSchema),
});
export type WelcomeMilestones = z.infer<typeof welcomeMilestonesSchema>;

export const starterDeckClaimSummarySchema = z.strictObject({
  deckCodes: z.array(z.string()).length(2),
  deckId: identifierSchema.nullable(),
  claimedAt: instantSchema,
});
export type StarterDeckClaimSummary = z.infer<
  typeof starterDeckClaimSummarySchema
>;

export const onboardingStatusSchema = z.strictObject({
  completed: z.boolean(),
  starterDeckClaim: starterDeckClaimSummarySchema.nullable(),
  howHeard: onboardingReferralSourceSchema.nullable(),
  howHeardDetail: z.string().nullable(),
  welcomeMilestones: welcomeMilestonesSchema,
});
export type OnboardingStatus = z.infer<typeof onboardingStatusSchema>;

export const claimStarterDeckRequestSchema = z
  .strictObject({
    colors: z.tuple([foundationsHalfColorSchema, foundationsHalfColorSchema]),
  })
  .refine((v) => v.colors[0] !== v.colors[1], {
    message: "Select two distinct colors",
    path: ["colors"],
  });
export type ClaimStarterDeckRequest = z.infer<
  typeof claimStarterDeckRequestSchema
>;

export const claimStarterDeckResponseSchema = z.strictObject({
  alreadyClaimed: z.boolean(),
  deckCodes: z.array(z.string()).length(2),
  deckId: identifierSchema.nullable(),
  deckName: z.string().nullable(),
  cardsGranted: z.number().int().nonnegative(),
});
export type ClaimStarterDeckResponse = z.infer<
  typeof claimStarterDeckResponseSchema
>;

export const saveOnboardingReferralRequestSchema = z.strictObject({
  howHeard: onboardingReferralSourceSchema.nullable().optional(),
  detail: z.string().max(160).nullable().optional(),
});
export type SaveOnboardingReferralRequest = z.infer<
  typeof saveOnboardingReferralRequestSchema
>;

export const saveOnboardingReferralResponseSchema = z.strictObject({
  completed: z.boolean(),
  howHeard: onboardingReferralSourceSchema.nullable(),
  howHeardDetail: z.string().nullable(),
});
export type SaveOnboardingReferralResponse = z.infer<
  typeof saveOnboardingReferralResponseSchema
>;
