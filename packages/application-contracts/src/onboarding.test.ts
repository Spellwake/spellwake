import { describe, expect, test } from "bun:test";
import {
  claimStarterDeckRequestSchema,
  onboardingStatusSchema,
  saveOnboardingReferralRequestSchema,
} from "./onboarding.ts";

describe("onboarding contracts", () => {
  test("accepts two distinct Foundations half-deck colors and rejects duplicates", () => {
    expect(
      claimStarterDeckRequestSchema.safeParse({ colors: ["white", "blue"] })
        .success,
    ).toBe(true);
    expect(
      claimStarterDeckRequestSchema.safeParse({ colors: ["red", "red"] })
        .success,
    ).toBe(false);
    expect(
      claimStarterDeckRequestSchema.safeParse({ colors: ["white"] }).success,
    ).toBe(false);
  });

  test("parses full onboarding status with 5-step welcome milestones", () => {
    const parsed = onboardingStatusSchema.parse({
      completed: false,
      starterDeckClaim: null,
      howHeard: null,
      howHeardDetail: null,
      welcomeMilestones: {
        qualifyingGames: 3,
        totalEarnedCoins: 2500,
        totalPossibleCoins: 10000,
        allClaimed: false,
        steps: [
          {
            gamesRequired: 1,
            rewardCoins: 1000,
            claimed: true,
            awardedAt: "2026-12-03T12:00:00Z",
          },
          {
            gamesRequired: 3,
            rewardCoins: 1500,
            claimed: true,
            awardedAt: "2026-12-03T12:30:00Z",
          },
          {
            gamesRequired: 6,
            rewardCoins: 2000,
            claimed: false,
            awardedAt: null,
          },
          {
            gamesRequired: 10,
            rewardCoins: 2500,
            claimed: false,
            awardedAt: null,
          },
          {
            gamesRequired: 15,
            rewardCoins: 3000,
            claimed: false,
            awardedAt: null,
          },
        ],
      },
    });
    expect(parsed.welcomeMilestones.totalEarnedCoins).toBe(2500);
    expect(parsed.welcomeMilestones.steps).toHaveLength(5);
  });

  test("accepts skipped or populated referral payload", () => {
    expect(
      saveOnboardingReferralRequestSchema.safeParse({
        howHeard: null,
        detail: null,
      }).success,
    ).toBe(true);
    expect(
      saveOnboardingReferralRequestSchema.safeParse({
        howHeard: "other",
        detail: "Local game store",
      }).success,
    ).toBe(true);
  });
});
