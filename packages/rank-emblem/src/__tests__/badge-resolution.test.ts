import { describe, expect, test } from "bun:test";
import {
  DEFAULT_UNBADGED_SEAL_ID,
  PORTRAIT_SEAL_CATALOG,
  deriveRankDivision,
  getUnlockedPatreonTiers,
  parsePortraitBadgeSelection,
  pickHighestRank,
  resolvePortraitSealId,
} from "../emblem-spec";
import { SEAL_GEM_SOCKETS, buildSealGemOverlays } from "../seal-gem-overlays";

describe("27-seal badge resolution policy", () => {
  test("catalog contains all 27 canonical seals (1 default + 21 ranked + 5 patreon)", () => {
    expect(PORTRAIT_SEAL_CATALOG).toHaveLength(27);
    expect(PORTRAIT_SEAL_CATALOG[0]?.id).toBe(DEFAULT_UNBADGED_SEAL_ID);
  });

  test("defaults to default-unbadged when badge is none or unset", () => {
    expect(
      resolvePortraitSealId({
        context: "profile",
        selectedBadge: null,
        activePatreonTier: "benefactor",
        highestRank: { tier: "diamond", division: 1, rating: "1880" },
      }),
    ).toBe("default-unbadged");

    expect(
      resolvePortraitSealId({
        context: "profile",
        selectedBadge: "none",
        activePatreonTier: "archmage",
        highestRank: { tier: "mythic", division: null, rating: "2100" },
      }),
    ).toBe("default-unbadged");
  });

  test("rank badge displays highest competitive rank across formats, or default if unranked", () => {
    const highest = pickHighestRank([
      { tier: "bronze", rating: "1050" },
      { tier: "diamond", rating: "1870" },
      { tier: "gold", rating: "1420" },
    ]);
    expect(highest).toEqual({ tier: "diamond", division: 1, rating: 1870 });

    expect(
      resolvePortraitSealId({
        context: "profile",
        selectedBadge: "rank",
        highestRank: highest,
      }),
    ).toBe("ranked-diamond-1");

    expect(
      resolvePortraitSealId({
        context: "profile",
        selectedBadge: "rank",
        highestRank: null,
      }),
    ).toBe("default-unbadged");
  });

  test("Patreon badge honors downward tier access and falls back cleanly if expired", () => {
    expect(getUnlockedPatreonTiers("archmage")).toEqual([
      "initiate",
      "adept",
      "mage",
      "archmage",
    ]);

    expect(
      resolvePortraitSealId({
        context: "profile",
        selectedBadge: "patreon:mage",
        activePatreonTier: "benefactor",
      }),
    ).toBe("patreon-mage");

    // Cannot equip a tier higher than active Patreon tier
    expect(
      resolvePortraitSealId({
        context: "profile",
        selectedBadge: "patreon:benefactor",
        activePatreonTier: "mage",
      }),
    ).toBe("default-unbadged");

    // Expired supporter falls back to default-unbadged
    expect(
      resolvePortraitSealId({
        context: "profile",
        selectedBadge: "patreon:archmage",
        activePatreonTier: null,
      }),
    ).toBe("default-unbadged");
  });

  test("competitive surfaces ALWAYS override badge with the format-specific competitive rank", () => {
    // Diamond in Commander, Bronze I in Modern, with Benefactor Patreon badge equipped:
    // playing Competitive Modern MUST show Bronze I!
    expect(
      resolvePortraitSealId({
        context: "competitive",
        selectedBadge: "patreon:benefactor",
        activePatreonTier: "benefactor",
        highestRank: { tier: "diamond", division: 2, rating: "1810" },
        formatRank: { tier: "bronze", division: 1, rating: "1050" },
      }),
    ).toBe("ranked-bronze-1");

    // Competitive player unranked in THAT format shows default-unbadged (not their other-format Diamond!)
    expect(
      resolvePortraitSealId({
        context: "ranked_matchmaking",
        selectedBadge: "rank",
        highestRank: { tier: "diamond", division: 1, rating: "1890" },
        formatRank: null,
      }),
    ).toBe("default-unbadged");
  });

  test("legacy supporter badge selection normalizes to active Patreon tier", () => {
    expect(parsePortraitBadgeSelection("supporter", "archmage")).toBe("patreon:archmage");
    expect(parsePortraitBadgeSelection("supporter", null)).toBe("none");
    expect(deriveRankDivision("mythic", 2100)).toBeNull();
    expect(deriveRankDivision("gold", 1310)).toBe(4);
    expect(deriveRankDivision("gold", 1480)).toBe(1);
  });

  test("builds and disposes sparkling 3D gemstone overlays cleanly for every gemmed seal", () => {
    expect(buildSealGemOverlays(DEFAULT_UNBADGED_SEAL_ID)).toBeNull();
    const gemmedIds = Object.keys(SEAL_GEM_SOCKETS);
    expect(gemmedIds.length).toBeGreaterThanOrEqual(8);
    for (const id of gemmedIds) {
      const attachment = buildSealGemOverlays(id);
      expect(attachment).not.toBeNull();
      expect(attachment!.group.children.length).toBeGreaterThan(0);
      attachment!.update(0.5);
      attachment!.dispose();

      const tabletopAttachment = buildSealGemOverlays(id, { fastTabletop: true });
      expect(tabletopAttachment).not.toBeNull();
      tabletopAttachment!.group.traverse((obj) => {
        if ("material" in obj && obj.material && "transmission" in (obj.material as Record<string, unknown>)) {
          expect((obj.material as { transmission: number }).transmission).toBe(0);
        }
      });
      tabletopAttachment!.dispose();
    }
  });
});
