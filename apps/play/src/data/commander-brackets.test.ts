import { describe, expect, it } from "bun:test";
import {
  describePodBracketMismatch,
  evaluateClientBracketPreview,
  isCommanderFormatLabel,
  toPublicBracketBadge,
} from "./commander-brackets";

describe("commander-brackets", () => {
  it("computes deterministic floors for Game Changers, MLD, combos, tutors, and UB tags", () => {
    const precon = evaluateClientBracketPreview([
      { name: "Sol Ring", quantity: 1 },
      { name: "Arcane Signet", quantity: 1 },
    ]);
    expect(precon.deterministicFloor).toBe(1);
    expect(precon.includesUb).toBe(false);

    const upgraded = evaluateClientBracketPreview([
      { name: "Rhystic Study", quantity: 1, isGameChanger: true },
      { name: "The One Ring", quantity: 1, isGameChanger: true, isUniversesBeyond: true },
    ]);
    expect(upgraded.deterministicFloor).toBe(3);
    expect(upgraded.includesUb).toBe(true);
    expect(upgraded.publicTags).toContain("Includes UB");

    const optimized = evaluateClientBracketPreview([
      { name: "Thassa's Oracle", quantity: 1 },
      { name: "Demonic Consultation", quantity: 1 },
    ]);
    expect(optimized.deterministicFloor).toBe(4);
    expect(optimized.publicTags).toContain("Early 2-Card Combo");

    const mld = evaluateClientBracketPreview([
      { name: "Armageddon", quantity: 1, isMassLandDenial: true },
    ]);
    expect(mld.deterministicFloor).toBe(4);
    expect(mld.publicTags).toContain("Mass Land Denial");

    const curlyApostropheCombo = evaluateClientBracketPreview([
      { name: "Thassa\u2019s Oracle", quantity: 1 },
      { name: "Tainted Pact", quantity: 1 },
    ]);
    expect(curlyApostropheCombo.deterministicFloor).toBe(4);

    const moderateTutors = evaluateClientBracketPreview([
      { name: "Demonic Tutor", quantity: 1, isNonlandTutor: true },
      { name: "Vampiric Tutor", quantity: 1, isNonlandTutor: true },
      { name: "Imperial Seal", quantity: 1, isNonlandTutor: true },
      { name: "Time Warp", quantity: 1, isExtraTurn: true },
    ]);
    expect(moderateTutors.deterministicFloor).toBe(3);

    const highTutors = evaluateClientBracketPreview([
      { name: "T1", quantity: 6, isNonlandTutor: true },
    ]);
    expect(highTutors.deterministicFloor).toBe(4);
  });

  it("strips ownerExplanation when producing public spoiler-free pod badges", () => {
    const full = evaluateClientBracketPreview([
      { name: "Armageddon", quantity: 1, isMassLandDenial: true },
    ]);
    const badge = toPublicBracketBadge(full);
    expect("ownerExplanation" in badge).toBe(false);
    expect("gameChangerCount" in badge).toBe(false);
    expect(badge.assessedBracket).toBe(4);
    expect(badge.label).toBe("Bracket 4: Optimized");
  });

  it("detects Commander format labels and pod bracket mismatches", () => {
    expect(isCommanderFormatLabel("Commander")).toBe(true);
    expect(isCommanderFormatLabel("PreDH")).toBe(true);
    expect(isCommanderFormatLabel("Modern")).toBe(false);
    expect(describePodBracketMismatch(2, 4)).toContain("above pod target Bracket 2");
    expect(describePodBracketMismatch(3, 3)).toBeNull();
  });
});
