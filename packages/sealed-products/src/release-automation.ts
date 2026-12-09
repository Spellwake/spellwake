/**
 * Automated MTG Set Release, Spoiler-Season Phantom Preview Events, Relative
 * Print-Run Supply Ratios, and 7-Slot (`3 Premier + 2 Supplemental + 2 Deep-Cut`)
 * Quarterly Supply Drop Ballot Scheduler.
 *
 * Mirrors Rust `services/application/src/policy.rs` and `event_calendar.rs` so
 * automated supply drops and product releases can be tested deterministically
 * end-to-end across a full calendar year.
 */

import { DEFAULT_SUPPLY_COEFFICIENT_C } from "./pricing-curve.ts";

/** Launch new sets a full 24h before Friday midnight LGS prerelease (release_date - 8 days, 00:00 UTC). */
export const PRE_PRERELEASE_LEAD_DAYS = 8;
/** Pre-Prerelease Thursday + Friday + Saturday + Sunday launch event window (4 full days). */
export const PRERELEASE_EVENT_DURATION_DAYS = 4;

/** Canonical Quarterly Archive Ballot slot counts (7 total, synced to quarterly ranked seasons). */
export const QUARTERLY_BALLOT_SLOT_QUOTAS = {
  premier: 3,
  supplemental: 2,
  deep_cut: 2,
} as const;
export const QUARTERLY_BALLOT_TOTAL_SLOTS = 7;

/** Cooldown & Deep-Cut age rules. */
export const STANDARD_BALLOT_COOLDOWN_QUARTERS = 3;
export const DEEP_CUT_COOLDOWN_QUARTERS = 6;
export const DEEP_CUT_MIN_AGE_YEARS = 5;

/** Relative real-world print-run supply tiers (in basis points, 10_000 = 1.00x standard). */
export type PrintRunSupplyTier =
  | "standard_premier"
  | "innovation_supplemental"
  | "limited_collector";

export const PRINT_RUN_SUPPLY_RATIO_BPS: Readonly<Record<PrintRunSupplyTier, number>> = {
  standard_premier: 10_000, // 1.00x unlimited Standard print-to-demand baseline
  innovation_supplemental: 6_500, // 0.65x Modern Horizons / Commander Legends / Jumpstart
  limited_collector: 2_500, // 0.25x Masters / Remastered / Collector / Secret Lair / Vintage
};

export function inferPrintRunSupplyTier(
  setType: string,
  setCode = "",
  productTitle = "",
): PrintRunSupplyTier {
  const kind = setType.trim().toLowerCase();
  const code = setCode.trim().toUpperCase();
  const title = productTitle.trim().toLowerCase();
  if (
    title.includes("collector") ||
    title.includes("secret lair") ||
    title.includes("from the vault") ||
    kind === "masters" ||
    kind === "memorabilia" ||
    kind === "from_the_vault" ||
    kind === "spellbook" ||
    kind === "arsenal" ||
    code === "LEA" ||
    code === "LEB" ||
    code === "2ED" ||
    code === "ARN" ||
    code === "ATQ" ||
    code === "LEG" ||
    code === "CED" ||
    code === "CEI" ||
    code === "30A"
  ) {
    return "limited_collector";
  }
  if (
    kind === "draft_innovation" ||
    kind === "commander" ||
    kind === "funny" ||
    title.includes("horizons") ||
    title.includes("commander") ||
    title.includes("jumpstart") ||
    title.includes("remastered")
  ) {
    return "innovation_supplemental";
  }
  return "standard_premier";
}

/** Input snapshot from Scryfall + MTGJSON watchers for an upcoming or active Magic release. */
export type IncomingSetReleaseSnapshot = {
  setCode: string;
  setName: string;
  setType: string;
  /** Official global paper release date in `YYYY-MM-DD` UTC. */
  globalReleaseDate: string;
  /** Total printed cards currently visible on Scryfall for this set. */
  spoiledCardCount: number;
  /** Expected full base set size (e.g. 270 for a Premier set, 100 for a small set). */
  expectedSetSize: number;
  /** True once MTGJSON v5 booster collation sheets are published and verified. */
  hasVerifiedCollationSheets: boolean;
  /** Trailing 30-day active human-vs-human Collection Play MAU. */
  activeCollectionMau: number;
};

export type AutomatedReleasePhase =
  | "announced"
  | "spoiler_open_play_only"
  | "spoiler_phantom_preview"
  | "awaiting_collation_verification"
  | "pre_prerelease_live";

export type AutomatedEventScheduleEntry = {
  idempotencyKey: string;
  kind:
    | "phantom_preview_constructed"
    | "pre_prerelease_sealed"
    | "pre_prerelease_draft"
    | "pre_prerelease_2hg";
  title: string;
  setCode: string;
  startsAtIso: string;
  endsAtIso: string;
  isPhantom: boolean;
  entryCoins: number;
  burnCoins: number;
  houseBonusCoins: number;
  requiredSealedProductKind: string | null;
};

export type AutomatedReleaseDecision = {
  setCode: string;
  setName: string;
  phase: AutomatedReleasePhase;
  openPlayFutureFormatsEnabled: boolean;
  collectionPlayShopLive: boolean;
  prePrereleaseAtIso: string;
  globalReleaseAtIso: string;
  spoilerThreshold: number;
  supplyTier: PrintRunSupplyTier;
  relativeSupplyRatioBps: number;
  /** Published `origin = 'introduction'` pack-equivalent supply when live, else 0. */
  introductionSupplyUnits: number;
  /** Scheduled automated Collection Play events for this phase. */
  scheduledEvents: readonly AutomatedEventScheduleEntry[];
};

const DAY_MS = 86_400_000;

/** Parse `YYYY-MM-DD` as strict `00:00:00.000Z` UTC timestamp in milliseconds. */
export function parseUtcDateMs(isoDate: string): number {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(isoDate)) {
    throw new Error(`Invalid UTC date (expected YYYY-MM-DD): "${isoDate}"`);
  }
  const ms = Date.parse(`${isoDate}T00:00:00.000Z`);
  if (!Number.isFinite(ms)) {
    throw new Error(`Unparseable UTC date: "${isoDate}"`);
  }
  return ms;
}

/**
 * Compute exact Pre-Prerelease Thursday UTC timestamp (`globalReleaseDate - 8 days` at 00:00 UTC),
 * ensuring Spellwake opens a full day before Friday midnight LGS prerelease (and 5 days before Arena).
 */
export function computePrePrereleaseUtcMs(globalReleaseDate: string): number {
  return parseUtcDateMs(globalReleaseDate) - PRE_PRERELEASE_LEAD_DAYS * DAY_MS;
}

/**
 * Minimum spoiled card count on Scryfall that automatically opens Collection Play
 * Phantom Preview Constructed events (`min(40, max(15, ceil(25% of expectedSetSize)))`).
 */
export function computeSpoilerPreviewThreshold(expectedSetSize: number): number {
  const safeSize = Math.max(15, Math.trunc(expectedSetSize));
  return Math.min(40, Math.max(15, Math.ceil(safeSize * 0.25)));
}

/**
 * Compute initial `origin = 'introduction'` pack-equivalent supply scaled by
 * WotC's relative print-run tier (`25 * ratio * max(forecastFloor, activeMau)`).
 */
export function computeIntroductionSupplyUnits(
  activeCollectionMau: number,
  supplyTier: PrintRunSupplyTier,
  forecastFloorMau = 200,
): number {
  const mau = Math.max(forecastFloorMau, Math.trunc(activeCollectionMau));
  const ratioBps = PRINT_RUN_SUPPLY_RATIO_BPS[supplyTier];
  return Math.max(100, Math.ceil((25 * mau * ratioBps) / 10_000));
}

/**
 * Evaluate the automated release & event schedule for any incoming Magic set at timestamp `nowIso`.
 * Deterministic, pure, and idempotent: safe to run on a scheduled cron job every hour.
 */
export function evaluateAutomatedSetRelease(
  snapshot: IncomingSetReleaseSnapshot,
  nowIso: string,
): AutomatedReleaseDecision {
  const setCode = snapshot.setCode.trim().toUpperCase();
  const nowMs = Date.parse(nowIso);
  if (!Number.isFinite(nowMs)) {
    throw new Error(`Invalid evaluation timestamp: "${nowIso}"`);
  }
  const globalReleaseMs = parseUtcDateMs(snapshot.globalReleaseDate);
  const prePrereleaseMs = computePrePrereleaseUtcMs(snapshot.globalReleaseDate);
  const spoilerThreshold = computeSpoilerPreviewThreshold(snapshot.expectedSetSize);
  const supplyTier = inferPrintRunSupplyTier(
    snapshot.setType,
    setCode,
    snapshot.setName,
  );
  const relativeSupplyRatioBps = PRINT_RUN_SUPPLY_RATIO_BPS[supplyTier];

  const prePrereleaseAtIso = new Date(prePrereleaseMs).toISOString();
  const globalReleaseAtIso = new Date(globalReleaseMs).toISOString();
  const prereleaseEndIso = new Date(
    prePrereleaseMs + PRERELEASE_EVENT_DURATION_DAYS * DAY_MS,
  ).toISOString();

  const openPlayFutureFormatsEnabled = snapshot.spoiledCardCount > 0;
  const fullSetReady =
    snapshot.hasVerifiedCollationSheets &&
    snapshot.spoiledCardCount >= Math.max(1, snapshot.expectedSetSize);

  const buildPhantomPreviewEvent = (): AutomatedEventScheduleEntry => ({
    idempotencyKey: `auto:phantom-preview:${setCode.toLowerCase()}:${snapshot.globalReleaseDate}`,
    kind: "phantom_preview_constructed",
    title: `${snapshot.setName} Phantom Preview Constructed`,
    setCode,
    startsAtIso: new Date(nowMs).toISOString(),
    endsAtIso:
      nowMs < prePrereleaseMs
        ? prePrereleaseAtIso
        : new Date(nowMs + DAY_MS).toISOString(),
    isPhantom: true,
    entryCoins: 400,
    burnCoins: 0,
    houseBonusCoins: 150,
    requiredSealedProductKind: null,
  });

  if (nowMs >= prePrereleaseMs) {
    if (!fullSetReady) {
      return {
        setCode,
        setName: snapshot.setName,
        phase: "awaiting_collation_verification",
        openPlayFutureFormatsEnabled,
        collectionPlayShopLive: false,
        prePrereleaseAtIso,
        globalReleaseAtIso,
        spoilerThreshold,
        supplyTier,
        relativeSupplyRatioBps,
        introductionSupplyUnits: 0,
        scheduledEvents:
          snapshot.spoiledCardCount >= spoilerThreshold
            ? [buildPhantomPreviewEvent()]
            : [],
      };
    }

    const introductionSupplyUnits = computeIntroductionSupplyUnits(
      snapshot.activeCollectionMau,
      supplyTier,
    );

    return {
      setCode,
      setName: snapshot.setName,
      phase: "pre_prerelease_live",
      openPlayFutureFormatsEnabled: true,
      collectionPlayShopLive: true,
      prePrereleaseAtIso,
      globalReleaseAtIso,
      spoilerThreshold,
      supplyTier,
      relativeSupplyRatioBps,
      introductionSupplyUnits,
      scheduledEvents: [
        {
          idempotencyKey: `auto:pre-prerelease-sealed:${setCode.toLowerCase()}:${snapshot.globalReleaseDate}`,
          kind: "pre_prerelease_sealed",
          title: `${snapshot.setName} Pre-Prerelease Sealed`,
          setCode,
          startsAtIso: prePrereleaseAtIso,
          endsAtIso: prereleaseEndIso,
          isPhantom: false,
          entryCoins: 600,
          burnCoins: 0,
          houseBonusCoins: 250,
          requiredSealedProductKind: "prerelease_pack",
        },
        {
          idempotencyKey: `auto:pre-prerelease-draft:${setCode.toLowerCase()}:${snapshot.globalReleaseDate}`,
          kind: "pre_prerelease_draft",
          title: `${snapshot.setName} Pre-Prerelease Draft`,
          setCode,
          startsAtIso: prePrereleaseAtIso,
          endsAtIso: prereleaseEndIso,
          isPhantom: false,
          entryCoins: 600,
          burnCoins: 0,
          houseBonusCoins: 200,
          requiredSealedProductKind: "play_booster",
        },
        {
          idempotencyKey: `auto:pre-prerelease-2hg:${setCode.toLowerCase()}:${snapshot.globalReleaseDate}`,
          kind: "pre_prerelease_2hg",
          title: `${snapshot.setName} Two-Headed Giant Prerelease`,
          setCode,
          startsAtIso: prePrereleaseAtIso,
          endsAtIso: prereleaseEndIso,
          isPhantom: false,
          entryCoins: 600,
          burnCoins: 0,
          houseBonusCoins: 250,
          requiredSealedProductKind: "prerelease_pack",
        },
      ],
    };
  }

  if (snapshot.spoiledCardCount >= spoilerThreshold) {
    return {
      setCode,
      setName: snapshot.setName,
      phase: "spoiler_phantom_preview",
      openPlayFutureFormatsEnabled: true,
      collectionPlayShopLive: false,
      prePrereleaseAtIso,
      globalReleaseAtIso,
      spoilerThreshold,
      supplyTier,
      relativeSupplyRatioBps,
      introductionSupplyUnits: 0,
      scheduledEvents: [buildPhantomPreviewEvent()],
    };
  }

  return {
    setCode,
    setName: snapshot.setName,
    phase: snapshot.spoiledCardCount > 0 ? "spoiler_open_play_only" : "announced",
    openPlayFutureFormatsEnabled,
    collectionPlayShopLive: false,
    prePrereleaseAtIso,
    globalReleaseAtIso,
    spoilerThreshold,
    supplyTier,
    relativeSupplyRatioBps,
    introductionSupplyUnits: 0,
    scheduledEvents: [],
  };
}

export type QuarterlyBallotSlotKind = "premier" | "supplemental" | "deep_cut";

export type QuarterlyBallotCandidate = {
  setCode: string;
  setName: string;
  setType: string;
  releaseYear: number;
  slotBucket: "premier" | "supplemental";
  quartersSinceLastDrop: number | null;
  approvalVotes: number;
  modifierNum?: number;
  modifierDen?: number;
};

export type QuarterlySupplyDropPlan = {
  seasonId: string;
  activeMau: number;
  supplyCoefficientC: number;
  archiveBudgetShareBps: number;
  winners: readonly {
    setCode: string;
    setName: string;
    slotKind: QuarterlyBallotSlotKind;
    approvalVotes: number;
    shareBps: number;
    coinBudget: number;
    packQuantity: number;
    waveUnlocks: readonly [number, number, number];
    supplyTier: PrintRunSupplyTier;
    relativeSupplyRatioBps: number;
  }[];
};

/**
 * Select the 7 winning historical archive sets (`3 Premier + 2 Supplemental + 2 Deep-Cut`)
 * enforcing 3-quarter standard cooldown, 5-year Deep-Cut age + 6-quarter Deep-Cut cooldown,
 * approval-weighted `1/m` coin-budgeted allocation, and 3 monthly availability waves.
 */
export function buildQuarterlySupplyDropPlan(params: {
  seasonId: string;
  currentYear: number;
  activeMau: number;
  candidates: readonly QuarterlyBallotCandidate[];
  supplyCoefficientC?: number;
  archiveBudgetShareBps?: number;
}): QuarterlySupplyDropPlan {
  const supplyC = params.supplyCoefficientC ?? DEFAULT_SUPPLY_COEFFICIENT_C;
  const archiveShareBps = params.archiveBudgetShareBps ?? 6_500;
  if (params.activeMau <= 0 || supplyC <= 0) {
    throw new Error("activeMau and supplyCoefficientC must be positive.");
  }

  const byVotesDesc = (a: QuarterlyBallotCandidate, b: QuarterlyBallotCandidate): number =>
    b.approvalVotes - a.approvalVotes || a.setCode.localeCompare(b.setCode);

  const eligibleStandard = (c: QuarterlyBallotCandidate): boolean =>
    c.quartersSinceLastDrop === null ||
    c.quartersSinceLastDrop >= STANDARD_BALLOT_COOLDOWN_QUARTERS;

  const eligibleDeepCut = (c: QuarterlyBallotCandidate): boolean =>
    params.currentYear - c.releaseYear >= DEEP_CUT_MIN_AGE_YEARS &&
    (c.quartersSinceLastDrop === null ||
      c.quartersSinceLastDrop >= DEEP_CUT_COOLDOWN_QUARTERS);

  const chosenCodes = new Set<string>();
  const picked: {
    candidate: QuarterlyBallotCandidate;
    slotKind: QuarterlyBallotSlotKind;
  }[] = [];

  const take = (
    pool: readonly QuarterlyBallotCandidate[],
    limit: number,
    slotKind: QuarterlyBallotSlotKind,
  ): void => {
    for (const candidate of [...pool].sort(byVotesDesc)) {
      if (picked.filter((p) => p.slotKind === slotKind).length >= limit) break;
      const code = candidate.setCode.toUpperCase();
      if (chosenCodes.has(code)) continue;
      chosenCodes.add(code);
      picked.push({ candidate, slotKind });
    }
  };

  // 1. Pick 3 Premier Historical
  take(
    params.candidates.filter((c) => c.slotBucket === "premier" && eligibleStandard(c)),
    QUARTERLY_BALLOT_SLOT_QUOTAS.premier,
    "premier",
  );
  // 2. Pick 2 Supplemental / Commander / Masters
  take(
    params.candidates.filter((c) => c.slotBucket === "supplemental" && eligibleStandard(c)),
    QUARTERLY_BALLOT_SLOT_QUOTAS.supplemental,
    "supplemental",
  );
  // 3. Pick 2 Deep-Cut Archive (>= 5 yrs old & >= 6 quarters since last drop)
  take(
    params.candidates.filter(eligibleDeepCut),
    QUARTERLY_BALLOT_SLOT_QUOTAS.deep_cut,
    "deep_cut",
  );

  if (picked.length === 0) {
    throw new Error("No eligible ballot candidates available for quarterly supply drop.");
  }

  const totalVotes = picked.reduce((sum, item) => sum + Math.max(0, item.candidate.approvalVotes), 0);
  const baseBps = Math.floor(4_000 / picked.length);
  const rawBps = picked.map(({ candidate }) => {
    const votePart =
      totalVotes > 0
        ? Math.floor((6_000 * Math.max(0, candidate.approvalVotes)) / totalVotes)
        : Math.floor(6_000 / picked.length);
    return Math.min(3_200, Math.max(800, baseBps + votePart));
  });
  const sumRaw = rawBps.reduce((a, b) => a + b, 0);
  const normalized = rawBps.map((v) => Math.floor((v * 10_000) / sumRaw));
  const rem = 10_000 - normalized.reduce((a, b) => a + b, 0);
  if (normalized.length > 0) normalized[0] = normalized[0]! + rem;

  const totalArchiveCoinBudget = Math.floor(
    (params.activeMau * supplyC * 1_000 * archiveShareBps) / 10_000,
  );

  const winners = picked.map(({ candidate, slotKind }, idx) => {
    const shareBps = normalized[idx]!;
    const coinBudget = Math.floor((totalArchiveCoinBudget * shareBps) / 10_000);
    const mNum = Math.max(1, candidate.modifierNum ?? 1);
    const mDen = Math.max(1, candidate.modifierDen ?? 1);
    const supplyTier = inferPrintRunSupplyTier(
      candidate.setType,
      candidate.setCode,
      candidate.setName,
    );
    const relativeSupplyRatioBps = PRINT_RUN_SUPPLY_RATIO_BPS[supplyTier];
    const basePackQty = Math.max(1, Math.floor((coinBudget * mDen) / (1_000 * mNum)));
    // Apply relative print-run cap for genuinely limited-run sets while preserving coin balance.
    const packQuantity = Math.max(
      1,
      Math.floor((basePackQty * Math.max(5_000, relativeSupplyRatioBps)) / 10_000),
    );
    const w1 = Math.floor(packQuantity / 3);
    const w2 = Math.floor((packQuantity * 2) / 3);
    const w3 = packQuantity;
    return {
      setCode: candidate.setCode.toUpperCase(),
      setName: candidate.setName,
      slotKind,
      approvalVotes: candidate.approvalVotes,
      shareBps,
      coinBudget,
      packQuantity,
      waveUnlocks: [w1, w2, w3] as const,
      supplyTier,
      relativeSupplyRatioBps,
    };
  });

  return {
    seasonId: params.seasonId,
    activeMau: params.activeMau,
    supplyCoefficientC: supplyC,
    archiveBudgetShareBps: archiveShareBps,
    winners,
  };
}
