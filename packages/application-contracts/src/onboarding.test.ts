import { describe, expect, test } from "bun:test";
import {
  claimStarterDeckRequestSchema,
  claimStarterDeckResponseSchema,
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

  test("parses dual Standard and Crucible starter deck claim payloads", () => {
    const claimed = claimStarterDeckResponseSchema.parse({
      alreadyClaimed: false,
      deckCodes: ["fdn_welcome_red", "fdn_welcome_white"],
      deckId: "11111111-1111-4111-8111-111111111111",
      deckName: "RW Foundations",
      crucibleDeckId: "22222222-2222-4222-8222-222222222222",
      crucibleDeckName: "RW Crucible",
      cardsGranted: 68,
    });
    expect(claimed.deckName).toBe("RW Foundations");
    expect(claimed.crucibleDeckName).toBe("RW Crucible");

    const status = onboardingStatusSchema.parse({
      completed: true,
      starterDeckClaim: {
        deckCodes: ["fdn_welcome_red", "fdn_welcome_white"],
        deckId: "11111111-1111-4111-8111-111111111111",
        crucibleDeckId: "22222222-2222-4222-8222-222222222222",
        claimedAt: "2026-12-14T00:00:00.000Z",
      },
      howHeard: null,
      howHeardDetail: null,
    });
    expect(status.starterDeckClaim?.crucibleDeckId).toBe(
      "22222222-2222-4222-8222-222222222222",
    );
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
