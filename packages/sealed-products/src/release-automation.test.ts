import { describe, expect, test } from "bun:test";
import {
  DEEP_CUT_COOLDOWN_QUARTERS,
  DEEP_CUT_MIN_AGE_YEARS,
  PRE_PRERELEASE_LEAD_DAYS,
  PRINT_RUN_SUPPLY_RATIO_BPS,
  QUARTERLY_BALLOT_SLOT_QUOTAS,
  QUARTERLY_BALLOT_TOTAL_SLOTS,
  buildQuarterlySupplyDropPlan,
  computeIntroductionSupplyUnits,
  computePrePrereleaseUtcMs,
  computeSpoilerPreviewThreshold,
  computeSurgeWindowStarting,
  evaluateAutomatedSetRelease,
  inferPrintRunSupplyTier,
  quoteSmoothV2SealedProduct,
  windowUnitPriceCoins,
  type QuarterlyBallotCandidate,
} from "./index.ts";

describe("Automated Product Release, Spoiler Phantom Preview, & 7-Slot Supply Drop Tests", () => {
  test("executes the full automated release lifecycle ending on Pre-Prerelease Thursday (-8d 00:00 UTC)", () => {
    // Official global paper release: Friday 2026-11-20.
    // Paper midnight LGS prerelease: Friday 2026-11-13 (00:00).
    // Spellwake Pre-Prerelease Thursday launch: Thursday 2026-11-12T00:00:00.000Z (8 days early, 5 days before Arena).
    const globalRelease = "2026-11-20";
    const preMs = computePrePrereleaseUtcMs(globalRelease);
    const preDate = new Date(preMs);
    expect(preDate.toISOString()).toBe("2026-11-12T00:00:00.000Z");
    expect(preDate.getUTCDay()).toBe(4); // Thursday!
    expect(PRE_PRERELEASE_LEAD_DAYS).toBe(8);

    const baseSnapshot = {
      setCode: "ECL",
      setName: "Lorwyn Eclipsed",
      setType: "expansion",
      globalReleaseDate: globalRelease,
      expectedSetSize: 270,
      activeCollectionMau: 2_000,
    };

    // 1. Announced (0 spoilers): neither Open Play Future nor Collection Play Preview active yet.
    const announced = evaluateAutomatedSetRelease(
      { ...baseSnapshot, spoiledCardCount: 0, hasVerifiedCollationSheets: false },
      "2026-10-25T12:00:00.000Z",
    );
    expect(announced.phase).toBe("announced");
    expect(announced.openPlayFutureFormatsEnabled).toBe(false);
    expect(announced.collectionPlayShopLive).toBe(false);
    expect(announced.scheduledEvents.length).toBe(0);

    // 2. First spoiler drops (12 cards < 40 threshold): Open Play Future formats activate immediately,
    //    Collection Play waits for the 40-card Phantom Preview threshold.
    const earlySpoilers = evaluateAutomatedSetRelease(
      { ...baseSnapshot, spoiledCardCount: 12, hasVerifiedCollationSheets: false },
      "2026-10-29T18:00:00.000Z",
    );
    expect(earlySpoilers.phase).toBe("spoiler_open_play_only");
    expect(earlySpoilers.openPlayFutureFormatsEnabled).toBe(true);
    expect(earlySpoilers.collectionPlayShopLive).toBe(false);
    expect(earlySpoilers.scheduledEvents.length).toBe(0);

    // 3. Scryfall hits 40 spoiled cards -> Collection Play auto-schedules Phantom Preview Constructed!
    expect(computeSpoilerPreviewThreshold(270)).toBe(40);
    const phantomPreview = evaluateAutomatedSetRelease(
      { ...baseSnapshot, spoiledCardCount: 45, hasVerifiedCollationSheets: false },
      "2026-11-04T15:00:00.000Z",
    );
    expect(phantomPreview.phase).toBe("spoiler_phantom_preview");
    expect(phantomPreview.openPlayFutureFormatsEnabled).toBe(true);
    expect(phantomPreview.collectionPlayShopLive).toBe(false);
    expect(phantomPreview.scheduledEvents).toHaveLength(1);
    expect(phantomPreview.scheduledEvents[0]!.kind).toBe("phantom_preview_constructed");
    expect(phantomPreview.scheduledEvents[0]!.isPhantom).toBe(true);
    expect(phantomPreview.scheduledEvents[0]!.endsAtIso).toBe("2026-11-12T00:00:00.000Z");

    // 4. Pre-Prerelease Thursday arrives, but MTGJSON collation sheets are delayed by 2 hours:
    //    FAIL-CLOSED! Holds safely in awaiting_collation_verification (keeps Phantom Preview running).
    const awaitingSheets = evaluateAutomatedSetRelease(
      { ...baseSnapshot, spoiledCardCount: 270, hasVerifiedCollationSheets: false },
      "2026-11-12T00:05:00.000Z",
    );
    expect(awaitingSheets.phase).toBe("awaiting_collation_verification");
    expect(awaitingSheets.collectionPlayShopLive).toBe(false);
    expect(awaitingSheets.introductionSupplyUnits).toBe(0);
    expect(awaitingSheets.scheduledEvents[0]!.kind).toBe("phantom_preview_constructed");

    // 5. Verified MTGJSON collation sheets land on Pre-Prerelease Thursday:
    //    AUTOMATICALLY goes live with full supply + Pre-Prerelease Sealed, Draft, & 2HG events!
    const live = evaluateAutomatedSetRelease(
      { ...baseSnapshot, spoiledCardCount: 270, hasVerifiedCollationSheets: true },
      "2026-11-12T02:00:00.000Z",
    );
    expect(live.phase).toBe("pre_prerelease_live");
    expect(live.collectionPlayShopLive).toBe(true);
    expect(live.supplyTier).toBe("standard_premier");
    expect(live.relativeSupplyRatioBps).toBe(10_000);
    expect(live.introductionSupplyUnits).toBe(50_000); // 25 * 2,000 MAU * 1.00x
    expect(live.scheduledEvents.map((e) => e.kind)).toEqual([
      "pre_prerelease_sealed",
      "pre_prerelease_draft",
      "pre_prerelease_2hg",
    ]);
    // 4 full launch days: Thu Nov 12 00:00 UTC -> Mon Nov 16 00:00 UTC (covers Thu, Fri, Sat, Sun).
    expect(live.scheduledEvents[0]!.startsAtIso).toBe("2026-11-12T00:00:00.000Z");
    expect(live.scheduledEvents[0]!.endsAtIso).toBe("2026-11-16T00:00:00.000Z");
  });

  test("scales automatic release supply by real-world relative print-run tiers (1.0x / 0.65x / 0.25x)", () => {
    expect(inferPrintRunSupplyTier("expansion", "FDN", "Foundations")).toBe("standard_premier");
    expect(inferPrintRunSupplyTier("draft_innovation", "MH3", "Modern Horizons 3")).toBe(
      "innovation_supplemental",
    );
    expect(inferPrintRunSupplyTier("masters", "2X2", "Double Masters 2022")).toBe(
      "limited_collector",
    );
    expect(inferPrintRunSupplyTier("expansion", "FDN", "Foundations Collector Booster")).toBe(
      "limited_collector",
    );

    const stdUnits = computeIntroductionSupplyUnits(2_000, "standard_premier");
    const innUnits = computeIntroductionSupplyUnits(2_000, "innovation_supplemental");
    const limUnits = computeIntroductionSupplyUnits(2_000, "limited_collector");
    expect(stdUnits).toBe(50_000);
    expect(innUnits).toBe(32_500); // exact 0.65x
    expect(limUnits).toBe(12_500); // exact 0.25x
    expect(PRINT_RUN_SUPPLY_RATIO_BPS.limited_collector).toBe(2_500);
  });

  test("executes 7-slot (3 Premier + 2 Supplemental + 2 Deep-Cut) quarterly supply drop with strict cooldowns", () => {
    expect(QUARTERLY_BALLOT_TOTAL_SLOTS).toBe(7);
    expect(QUARTERLY_BALLOT_SLOT_QUOTAS).toEqual({ premier: 3, supplemental: 2, deep_cut: 2 });
    expect(DEEP_CUT_MIN_AGE_YEARS).toBe(5);
    expect(DEEP_CUT_COOLDOWN_QUARTERS).toBe(6);

    const candidates: QuarterlyBallotCandidate[] = [
      // Premier sets (one on 2-quarter cooldown must be skipped!)
      { setCode: "DSK", setName: "Duskmourn", setType: "expansion", releaseYear: 2024, slotBucket: "premier", quartersSinceLastDrop: 2, approvalVotes: 999 },
      { setCode: "KTK", setName: "Khans of Tarkir", setType: "expansion", releaseYear: 2014, slotBucket: "premier", quartersSinceLastDrop: 4, approvalVotes: 820 },
      { setCode: "ISD", setName: "Innistrad", setType: "expansion", releaseYear: 2011, slotBucket: "premier", quartersSinceLastDrop: null, approvalVotes: 790 },
      { setCode: "KLD", setName: "Kaladesh", setType: "expansion", releaseYear: 2016, slotBucket: "premier", quartersSinceLastDrop: 3, approvalVotes: 700 },
      { setCode: "NEO", setName: "Kamigawa: Neon Dynasty", setType: "expansion", releaseYear: 2022, slotBucket: "premier", quartersSinceLastDrop: null, approvalVotes: 650 },
      // Supplemental sets
      { setCode: "MH3", setName: "Modern Horizons 3", setType: "draft_innovation", releaseYear: 2024, slotBucket: "supplemental", quartersSinceLastDrop: 4, approvalVotes: 880, modifierNum: 2, modifierDen: 1 },
      { setCode: "CMR", setName: "Commander Legends", setType: "draft_innovation", releaseYear: 2020, slotBucket: "supplemental", quartersSinceLastDrop: null, approvalVotes: 620 },
      { setCode: "2X2", setName: "Double Masters 2022", setType: "masters", releaseYear: 2022, slotBucket: "supplemental", quartersSinceLastDrop: 1, approvalVotes: 950 }, // on cooldown!
      // Deep-cut candidates (NEO is <5 yrs old in 2026; LRW & MRD are >=5 yrs old & >=6 qtrs since drop; ROE was dropped 5 qtrs ago so ineligible for Deep-Cut)
      { setCode: "ROE", setName: "Rise of the Eldrazi", setType: "expansion", releaseYear: 2010, slotBucket: "premier", quartersSinceLastDrop: 5, approvalVotes: 600 },
      { setCode: "LRW", setName: "Lorwyn", setType: "expansion", releaseYear: 2007, slotBucket: "premier", quartersSinceLastDrop: null, approvalVotes: 510 },
      { setCode: "MRD", setName: "Mirrodin", setType: "expansion", releaseYear: 2003, slotBucket: "premier", quartersSinceLastDrop: 6, approvalVotes: 480 },
    ];

    const plan = buildQuarterlySupplyDropPlan({
      seasonId: "2026-Q4",
      currentYear: 2026,
      activeMau: 1_000,
      candidates,
    });

    expect(plan.winners).toHaveLength(7);
    expect(plan.winners.filter((w) => w.slotKind === "premier").map((w) => w.setCode)).toEqual([
      "KTK",
      "ISD",
      "KLD",
    ]);
    expect(plan.winners.filter((w) => w.slotKind === "supplemental").map((w) => w.setCode)).toEqual([
      "MH3",
      "CMR",
    ]);
    // Deep-Cut slots reject NEO (too young) and ROE (only 5 quarters since last drop), selecting LRW & MRD!
    expect(plan.winners.filter((w) => w.slotKind === "deep_cut").map((w) => w.setCode)).toEqual([
      "LRW",
      "MRD",
    ]);
    // Cooldown-blocked DSK and 2X2 never win.
    expect(plan.winners.some((w) => w.setCode === "DSK" || w.setCode === "2X2")).toBe(false);
    // Shares sum to exactly 10,000 bps and every winner has 3 monotonic monthly waves.
    expect(plan.winners.reduce((sum, w) => sum + w.shareBps, 0)).toBe(10_000);
    for (const w of plan.winners) {
      expect(w.waveUnlocks[0]).toBeLessThanOrEqual(w.waveUnlocks[1]);
      expect(w.waveUnlocks[1]).toBeLessThanOrEqual(w.waveUnlocks[2]);
      expect(w.waveUnlocks[2]).toBe(w.packQuantity);
    }
  });

  test("enforces bounded 0.60x (600-coin) overstock/clearance floor and preserves surge drip spot price", () => {
    // Normal fresh drop: 1,000 coins
    expect(
      windowUnitPriceCoins({ windowStarting: 10_000n, remaining: 10_000n, normalQuantity: 10_000n }),
    ).toBe(1_000n);
    // Unpopular set with 1.25x overstock carryover -> 800 coins
    expect(
      windowUnitPriceCoins({ windowStarting: 12_500n, remaining: 12_500n, normalQuantity: 10_000n }),
    ).toBe(800n);
    // Heavy overstock 1.50x -> 667 coins
    expect(
      windowUnitPriceCoins({ windowStarting: 15_000n, remaining: 15_000n, normalQuantity: 10_000n }),
    ).toBe(667n);
    // Extreme overstock (2x or 5x) -> hard 600-coin clearance floor (NEVER below 600!)
    expect(
      windowUnitPriceCoins({ windowStarting: 20_000n, remaining: 20_000n, normalQuantity: 10_000n }),
    ).toBe(600n);
    expect(
      windowUnitPriceCoins({ windowStarting: 50_000n, remaining: 50_000n, normalQuantity: 10_000n }),
    ).toBe(600n);

    // Multi-pack Clearance Prerelease Kit ($32.50 = 6,500 base) at 2x overstock starts at 0.60x = 3,900 coins
    const clearancePre = quoteSmoothV2SealedProduct({
      basePriceCoins: 6_500,
      packEquivalentUnits: 6,
      quantity: 1,
      startingPackUnits: 20_000,
      remainingPackUnits: 20_000,
      normalPackUnits: 10_000,
    });
    expect(clearancePre.unitPriceCoins).toBe(3_900);

    // Surge drip pins effective normal >= W' so spot price never drops on a surge restock
    const beforeSurge = windowUnitPriceCoins({
      windowStarting: 10_000n,
      remaining: 2_500n,
      normalQuantity: 10_000n,
    });
    const wPrime = computeSurgeWindowStarting(2_500n, 10_000n, 2_000n);
    const afterSurge = windowUnitPriceCoins({
      windowStarting: wPrime,
      remaining: 4_500n,
      normalQuantity: wPrime,
    });
    expect(afterSurge).toBe(beforeSurge);
  });
});
