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

  test("parses onboarding status without legacy welcome milestones", () => {
    const parsed = onboardingStatusSchema.parse({
      completed: false,
      starterDeckClaim: null,
      howHeard: null,
      howHeardDetail: null,
    });
    expect(parsed.completed).toBe(false);
    expect(parsed.starterDeckClaim).toBeNull();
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
