import { describe, expect, it } from "bun:test";
import {
  describePodBracketMismatch,
  evaluateClientBracketPreview,
  isCommanderFormatLabel,
  isPermanentFastManaCard,
  toPublicBracketBadge,
} from "./commander-brackets";

describe("commander-brackets", () => {
  it("computes Dec 14, 2026 deterministic floors for Game Changers, Permanent Fast Mana, MLD, combos, extra turns, and UB tags", () => {
    const battlecruiser = evaluateClientBracketPreview([
      { name: "Sol Ring", quantity: 1 },
      { name: "Arcane Signet", quantity: 1 },
    ]);
    expect(battlecruiser.deterministicFloor).toBe(1);
    expect(battlecruiser.permanentFastManaCount).toBe(0);
    expect(battlecruiser.includesUb).toBe(false);

    const clash = evaluateClientBracketPreview([
      { name: "Rhystic Study", quantity: 1, isGameChanger: true },
      { name: "The One Ring", quantity: 1, isGameChanger: true, isUniversesBeyond: true },
    ]);
    expect(clash.deterministicFloor).toBe(3);
    expect(clash.label).toBe("Bracket 3: Clash");
    expect(clash.includesUb).toBe(true);
    expect(clash.publicTags).toContain("Includes UB");
    expect(clash.gameChangerCards).toEqual(["Rhystic Study", "The One Ring"]);
    expect(clash.permanentFastManaCards).toEqual([]);

    // 4..=6 Game Changers -> Bracket 4 (High-Power); 7+ -> Bracket 5 (Unlimited).
    const sixGcs = evaluateClientBracketPreview([
      { name: "Rhystic Study", quantity: 1, isGameChanger: true },
      { name: "Smothering Tithe", quantity: 1, isGameChanger: true },
      { name: "The One Ring", quantity: 1, isGameChanger: true },
      { name: "Cyclonic Rift", quantity: 1, isGameChanger: true },
      { name: "Force of Will", quantity: 1, isGameChanger: true },
      { name: "Mana Drain", quantity: 1, isGameChanger: true },
    ]);
    expect(sixGcs.deterministicFloor).toBe(4);
    expect(sixGcs.label).toBe("Bracket 4: High-Power");

    const sevenGcs = evaluateClientBracketPreview([
      { name: "Rhystic Study", quantity: 1, isGameChanger: true },
      { name: "Smothering Tithe", quantity: 1, isGameChanger: true },
      { name: "The One Ring", quantity: 1, isGameChanger: true },
      { name: "Cyclonic Rift", quantity: 1, isGameChanger: true },
      { name: "Force of Will", quantity: 1, isGameChanger: true },
      { name: "Mana Drain", quantity: 1, isGameChanger: true },
      { name: "Griselbrand", quantity: 1, isGameChanger: true },
    ]);
    expect(sevenGcs.deterministicFloor).toBe(5);
    expect(sevenGcs.label).toBe("Bracket 5: Unlimited");

    // Permanent Fast Mana: 1..=3 -> Bracket 4+, 4+ -> Bracket 5.
    const oneFastMana = evaluateClientBracketPreview([
      { name: "Ancient Tomb", quantity: 1, isGameChanger: true },
    ]);
    expect(oneFastMana.permanentFastManaCount).toBe(1);
    expect(oneFastMana.deterministicFloor).toBe(4);
    expect(oneFastMana.publicTags).toContain("Permanent Fast Mana");
    expect(oneFastMana.permanentFastManaCards).toEqual(["Ancient Tomb"]);
    expect(oneFastMana.gameChangerCards).toEqual(["Ancient Tomb"]);
    expect(isPermanentFastManaCard("Ancient Tomb")).toBe(true);
    expect(isPermanentFastManaCard("Sol Ring")).toBe(false);

    const fourFastMana = evaluateClientBracketPreview([
      { name: "Ancient Tomb", quantity: 1, isGameChanger: true },
      { name: "Chrome Mox", quantity: 1, isGameChanger: true },
      { name: "Mox Opal", quantity: 1, isGameChanger: true },
      { name: "Gemstone Caverns", quantity: 1, isGameChanger: true },
    ]);
    expect(fourFastMana.permanentFastManaCount).toBe(4);
    expect(fourFastMana.deterministicFloor).toBe(5);

    // Any 2-card combo (including formerly late-game pairs) requires Bracket 4+.
    const highPowerCombo = evaluateClientBracketPreview([
      { name: "Thassa's Oracle", quantity: 1 },
      { name: "Demonic Consultation", quantity: 1 },
    ]);
    expect(highPowerCombo.deterministicFloor).toBe(4);
    expect(highPowerCombo.publicTags).toContain("2-Card Combo");
    expect(highPowerCombo.twoCardComboPairs).toEqual([
      ["Thassa's Oracle", "Demonic Consultation"],
    ]);

    const formerlyLateCombo = evaluateClientBracketPreview([
      { name: "Exquisite Blood", quantity: 1 },
      { name: "Sanguine Bond", quantity: 1 },
    ]);
    expect(formerlyLateCombo.deterministicFloor).toBe(4);

    // Mass Land Denial now requires Bracket 5 (Unlimited).
    const mld = evaluateClientBracketPreview([
      { name: "Armageddon", quantity: 1, isMassLandDenial: true },
    ]);
    expect(mld.deterministicFloor).toBe(5);
    expect(mld.publicTags).toContain("Mass Land Denial");

    const curlyApostropheCombo = evaluateClientBracketPreview([
      { name: "Thassa\u2019s Oracle", quantity: 1 },
      { name: "Tainted Pact", quantity: 1 },
    ]);
    expect(curlyApostropheCombo.deterministicFloor).toBe(4);

    // 1 extra turn is allowed in B1-B3; 2+ extra turns require Bracket 4+.
    const oneExtraTurn = evaluateClientBracketPreview([
      { name: "Time Warp", quantity: 1, isExtraTurn: true },
    ]);
    expect(oneExtraTurn.deterministicFloor).toBe(1);

    const twoExtraTurns = evaluateClientBracketPreview([
      { name: "Time Warp", quantity: 1, isExtraTurn: true },
      { name: "Temporal Manipulation", quantity: 1, isExtraTurn: true },
    ]);
    expect(twoExtraTurns.deterministicFloor).toBe(4);
    expect(twoExtraTurns.publicTags).toContain("Multiple Extra Turns");

    // Non-GC nonland tutors do not independently escalate the deterministic floor.
    const nonGcTutors = evaluateClientBracketPreview([
      { name: "T1", quantity: 6, isNonlandTutor: true },
    ]);
    expect(nonGcTutors.deterministicFloor).toBe(1);
  });

  it("strips ownerExplanation when producing public spoiler-free pod badges", () => {
    const full = evaluateClientBracketPreview([
      { name: "Armageddon", quantity: 1, isMassLandDenial: true },
    ]);
    const badge = toPublicBracketBadge(full);
    expect("ownerExplanation" in badge).toBe(false);
    expect("gameChangerCount" in badge).toBe(false);
    expect(badge.assessedBracket).toBe(5);
    expect(badge.label).toBe("Bracket 5: Unlimited");
  });

  it("detects Commander format labels and pod bracket mismatches", () => {
    expect(isCommanderFormatLabel("Commander")).toBe(true);
    expect(isCommanderFormatLabel("PreDH")).toBe(true);
    expect(isCommanderFormatLabel("Modern")).toBe(false);
    expect(describePodBracketMismatch(2, 4)).toContain("above pod target Bracket 2");
    expect(describePodBracketMismatch(3, 3)).toBeNull();
  });
});
