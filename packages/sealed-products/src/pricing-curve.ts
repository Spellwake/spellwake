import type { SealedProductLine } from "./product-spec.ts";

/**
 * Canonical Spellwake Sealed Product Pricing & Smooth V2 Depletion Math.
 *
 * Mirrors `services/application/src/policy.rs`, `services/application/src/sealed_products.rs`,
 * and Postgres `app.window_unit_price` (`scarcity-depletion-v2-smooth`) using exact BigInt
 * integer rationals (zero floating-point drift, coin-for-coin parity with Rust & SQL).
 */

/** Standard Play/Draft Booster reference: $5.00 USD MSRP = 1,000 coins. */
export const STANDARD_BOOSTER_BASE_COINS = 1_000;
export const STANDARD_BOOSTER_REFERENCE_USD_CENTS = 500;
export const DEFAULT_SUPPLY_COEFFICIENT_C = 76;
export const MAX_PACKS_PER_PURCHASE = 1_000;
/** Hard overstock/clearance floor (`3/5 = 0.60x` = 600 coins on a 1,000-coin standard pack). */
export const OVERSTOCK_FLOOR_NUM = 3n;
export const OVERSTOCK_FLOOR_DEN = 5n;

/**
 * Convert real-world retail MSRP (in USD cents) into canonical Spellwake base coins
 * anchored at `$5.00 = 1,000 coins` (exact round-to-nearest integer parity with Rust).
 */
export function coinsFromMsrpUsdCents(msrpUsdCents: number): number {
  if (!Number.isFinite(msrpUsdCents) || msrpUsdCents <= 0) return STANDARD_BOOSTER_BASE_COINS;
  const scaled = BigInt(Math.round(msrpUsdCents)) * BigInt(STANDARD_BOOSTER_BASE_COINS);
  const ref = BigInt(STANDARD_BOOSTER_REFERENCE_USD_CENTS);
  const rounded = (scaled + ref / 2n) / ref;
  return Number(rounded < 1n ? 1n : rounded);
}

/**
 * Bulk discount in basis points (100 bps = 1%) applied to multi-pack sealed containers
 * relative to buying the constituent packs individually, before Smooth V2 supply scaling.
 */
export function bulkDiscountBpsForLine(line: SealedProductLine): number {
  switch (line) {
    case "bundle":
    case "gift_bundle":
      return 500; // 5% off base pack value (plus 40 bonus set/foil basic lands)
    case "booster_box":
      return 1_000; // 10% off base pack value
    case "sealed_case":
      return 1_500; // 15% off base pack value (catalog reference; excluded from retail Supply)
    default:
      return 0;
  }
}

export function applyBulkDiscount(amount: number, line: SealedProductLine): number {
  const bps = bulkDiscountBpsForLine(line);
  if (bps <= 0) return amount;
  return Math.max(1, Math.round((amount * (10_000 - bps)) / 10_000));
}

function parseSetOfNMultiplier(title: string | undefined): number {
  if (!title) return 1;
  const match = title.match(/\bset of (\d+)\b/i);
  if (!match) return 1;
  const parsed = Number.parseInt(match[1] ?? "1", 10);
  return Number.isFinite(parsed) && parsed >= 2 ? Math.min(12, parsed) : 1;
}

/**
 * Default Smooth V2 pack-equivalent budget units for each of the 22 Magic product lines,
 * matching `services/application/src/sealed_products.rs`.
 */
export function defaultPackEquivalentUnits(
  line: SealedProductLine,
  packCount?: number | null,
  opts: { isCollector?: boolean; title?: string } = {},
): number {
  const titleLower = (opts.title ?? "").toLowerCase();
  if (titleLower.includes("sample pack")) return 1;
  const setOfN = parseSetOfNMultiplier(opts.title);
  const isCollector = opts.isCollector || titleLower.includes("collector");
  if (packCount && Number.isFinite(packCount) && packCount > 0) {
    const clean = Math.trunc(packCount);
    if (line === "booster_box") return isCollector ? clean * 5 : clean;
    if (line === "sealed_case") {
      if (isCollector) return clean <= 12 ? clean * 12 * 5 : clean * 5;
      return clean <= 12 ? clean * 36 : clean;
    }
    if (line === "prerelease_pack") {
      return setOfN > 1 ? 6 * setOfN : Math.max(6, clean);
    }
    if (line === "bundle") return Math.max(8, clean);
    if (line === "gift_bundle") return Math.max(12, clean + 5);
  }
  const singleUnits = (() => {
    switch (line) {
      case "draft_booster":
      case "play_booster":
      case "set_booster":
      case "jumpstart_booster":
      case "micro_booster":
      case "promo_pack":
        return 1;
      case "theme_booster":
        return 2;
      case "precon_deck":
        return 3;
      case "tournament_pack":
      case "starter_kit":
      case "duel_deck":
        return 4;
      case "collector_booster":
      case "multiplayer_box":
        return 5;
      case "prerelease_pack":
      case "anthology_box":
        return 6;
      case "secret_lair":
        return 8;
      case "bundle":
      case "commander_deck":
      case "box_set":
        return 9;
      case "gift_bundle":
        return 14;
      case "booster_box":
        return isCollector ? 60 : 36;
      case "sealed_case":
        return isCollector ? 360 : 216;
    }
  })();
  if (
    setOfN > 1 &&
    (line === "commander_deck" ||
      line === "precon_deck" ||
      line === "duel_deck" ||
      line === "starter_kit" ||
      line === "theme_booster" ||
      line === "box_set" ||
      line === "secret_lair" ||
      line === "prerelease_pack")
  ) {
    return singleUnits * setOfN;
  }
  return singleUnits;
}

/**
 * Estimate authentic retail MSRP in USD cents when MTGJSON metadata omits MSRP.
 * Anchored at `$5.00` (500 cents) per standard booster so `coinsFromMsrpUsdCents()`
 * produces clean, predictable MSRP-proportional coin prices across all 4,367 SKUs.
 */
export function estimateMsrpUsdCents(
  line: SealedProductLine,
  opts: {
    packCount?: number | null;
    cardCount?: number | null;
    title?: string;
    isCollectorChild?: boolean;
  } = {},
): number {
  const titleLower = (opts.title ?? "").toLowerCase();
  if (titleLower.includes("sample pack")) return 500;
  const setOfN = parseSetOfNMultiplier(opts.title);
  const isCollector =
    line === "collector_booster" ||
    opts.isCollectorChild ||
    titleLower.includes("collector");
  const isMastersOrHorizons =
    titleLower.includes("masters") ||
    titleLower.includes("modern horizons") ||
    titleLower.includes("commander legends") ||
    titleLower.includes("remastered") ||
    titleLower.includes("final fantasy");

  const unitCents = isCollector ? 2_500 : isMastersOrHorizons ? 1_000 : 500;
  const packCount = opts.packCount && opts.packCount > 0 ? Math.trunc(opts.packCount) : null;

  switch (line) {
    case "draft_booster":
    case "play_booster":
    case "set_booster":
    case "jumpstart_booster":
      return isMastersOrHorizons ? 1_000 : 500;
    case "collector_booster":
      return 2_500;
    case "micro_booster":
    case "promo_pack":
      return 400;
    case "theme_booster":
      return 700 * setOfN;
    case "tournament_pack":
      return 2_000;
    case "precon_deck":
      return 1_500 * setOfN;
    case "starter_kit":
    case "duel_deck":
      return 2_000 * setOfN;
    case "prerelease_pack":
      return (setOfN > 1 ? 6 * setOfN : (packCount ?? 6)) * unitCents; // 6 boosters ($30 standard, parity with single packs)
    case "bundle":
      return applyBulkDiscount((packCount ?? 9) * unitCents, line); // 5% bulk discount ($42.75 -> 8,550 coins + 40 bonus basic lands)
    case "gift_bundle": {
      // Total packCount includes 1 Collector Booster + (packCount - 1) regular boosters (default 9 + 1).
      const regularPacks = packCount && packCount > 1 ? packCount - 1 : 9;
      return applyBulkDiscount(regularPacks * 500 + 2_500, line); // 5% bulk discount ($66.50 -> 13,300 coins)
    }
    case "commander_deck":
      return (titleLower.includes("collector") ? 15_000 : 4_500) * setOfN;
    case "secret_lair":
      return (titleLower.includes("foil") ? 4_000 : 3_000) * setOfN;
    case "anthology_box":
      return 3_500;
    case "multiplayer_box":
      return 3_000;
    case "box_set":
      return titleLower.includes("redemption")
        ? 15_000
        : titleLower.includes("collector's edition")
          ? 6_000 * setOfN
          : 4_500 * setOfN;
    case "booster_box": {
      const packs = packCount ?? (isCollector ? 12 : isMastersOrHorizons ? 24 : 36);
      return applyBulkDiscount(packs * unitCents, line); // 10% bulk discount
    }
    case "sealed_case": {
      const boxes = packCount && packCount <= 12 ? packCount : 6;
      const packsPerBox = isCollector ? 12 : isMastersOrHorizons ? 24 : 36;
      return applyBulkDiscount(boxes * packsPerBox * unitCents, line); // 15% bulk discount
    }
  }
}

/**
 * Exact Smooth V2 multiplier rational `(num, den)` matching Postgres `app.window_unit_price`
 * and Rust `services/application/src/sealed_products.rs`:
 * - For `r = R/W >= 0.30` (`10*R >= 3*W`): `(2W - R) / W` (`1.00x -> 1.70x`)
 * - For `10*R < 3*W`: `(21*W^2 - 66*W*R + 100*R^2) / (6*W^2)` (`1.70x -> 3.50x`, C1-smooth)
 */
export function smoothV2MultiplierRational(
  windowStarting: bigint,
  remaining: bigint,
): { num: bigint; den: bigint } {
  if (windowStarting <= 0n || remaining < 0n || remaining > windowStarting) {
    throw new Error(
      `Invalid Smooth V2 window bounds: W=${windowStarting}, R=${remaining}`,
    );
  }
  if (remaining * 10n >= windowStarting * 3n) {
    return { num: 2n * windowStarting - remaining, den: windowStarting };
  }
  const w2 = windowStarting * windowStarting;
  const r2 = remaining * remaining;
  const wr = windowStarting * remaining;
  return {
    num: 21n * w2 - 66n * wr + 100n * r2,
    den: 6n * w2,
  };
}

/**
 * Exact Smooth V2 scarcity factor `max(3/5, N / W) = max(3*W, 5*N) / (5*W)`.
 *
 * - Normal fresh drop (`W = N`): `1.00x` (`1,000` coins).
 * - Short-print / scarce run (`W < N`): `N / W > 1.00x` (starts higher).
 * - Overstock / slow-moving carryover (`W > N`): smoothly discounts down to `0.60x` (`600` coins floor).
 */
export function boundedScarcityFactorRational(
  windowStarting: bigint,
  normalQuantity: bigint,
): { num: bigint; den: bigint } {
  const floorScaled = OVERSTOCK_FLOOR_NUM * windowStarting;
  const ratioScaled = OVERSTOCK_FLOOR_DEN * normalQuantity;
  return {
    num: ratioScaled >= floorScaled ? ratioScaled : floorScaled,
    den: OVERSTOCK_FLOOR_DEN * windowStarting,
  };
}

/**
 * Exact unit coin price for a single pack-equivalent at state `(W, R, N, m)` matching
 * Postgres `app.window_unit_price` and Rust `policy::PricingWindow` (`scarcity-depletion-v2-smooth`):
 * `ceil(base_price_coins * (m_num / m_den) * max(3/5, N / W) * smoothV2(W, R))`.
 */
export function windowUnitPriceCoins(params: {
  basePriceCoins?: bigint;
  modifierNum?: bigint;
  modifierDen?: bigint;
  windowStarting: bigint;
  remaining: bigint;
  normalQuantity: bigint;
}): bigint {
  const base = params.basePriceCoins ?? BigInt(STANDARD_BOOSTER_BASE_COINS);
  const mNum = params.modifierNum ?? 1n;
  const mDen = params.modifierDen ?? 1n;
  const w = params.windowStarting;
  const r = params.remaining;
  const n = params.normalQuantity;
  if (w <= 0n || n <= 0n || mNum <= 0n || mDen <= 0n || r < 0n || r > w) {
    throw new Error("Invalid Smooth V2 pricing inputs.");
  }
  const { num: scNum, den: scDen } = boundedScarcityFactorRational(w, n);
  const { num: curveNum, den: curveDen } = smoothV2MultiplierRational(w, r);
  const num = base * mNum * scNum * curveNum;
  const den = mDen * scDen * curveDen;
  return (num + den - 1n) / den;
}

/**
 * Exact sequential multi-unit Smooth V2 quote for buying `quantity` sealed SKUs
 * (each consuming `packEquivalentUnits` from the shared set supply pool `W`, `R`).
 * Matches Rust `quote_sealed_product_coins` coin-for-coin.
 */
export function quoteSmoothV2SealedProduct(params: {
  basePriceCoins: number;
  packEquivalentUnits: number;
  quantity: number;
  startingPackUnits: number;
  remainingPackUnits: number;
  normalPackUnits?: number;
}): {
  unitPriceCoins: number;
  totalCoins: number | null;
  unitsNeeded: number;
  multiplierAtStart: number;
} {
  const {
    basePriceCoins,
    packEquivalentUnits,
    quantity,
    startingPackUnits,
    remainingPackUnits,
  } = params;
  const w = BigInt(Math.max(1, Math.trunc(startingPackUnits)));
  const rStart = BigInt(
    Math.max(0, Math.min(Math.trunc(remainingPackUnits), Math.trunc(startingPackUnits))),
  );
  const n = BigInt(Math.max(1, Math.trunc(params.normalPackUnits ?? startingPackUnits)));
  const pe = BigInt(Math.max(1, Math.trunc(packEquivalentUnits)));
  const base = BigInt(Math.max(1, Math.trunc(basePriceCoins)));
  const qty = Math.max(1, Math.trunc(quantity));
  const unitsNeeded = Number(pe) * qty;

  const { num: scNum, den: scDen } = boundedScarcityFactorRational(w, n);
  const { num: startNum, den: startDen } = smoothV2MultiplierRational(w, rStart);
  const multiplierAtStart =
    (Number(scNum) / Number(scDen)) * (Number(startNum) / Number(startDen));

  const spotUnit = Number(
    windowUnitPriceCoins({
      basePriceCoins: base,
      modifierNum: 1n,
      modifierDen: 1n,
      windowStarting: w,
      remaining: rStart,
      normalQuantity: n,
    }),
  );

  if (BigInt(unitsNeeded) > rStart) {
    return {
      unitPriceCoins: spotUnit,
      totalCoins: null,
      unitsNeeded,
      multiplierAtStart,
    };
  }

  let total = 0n;
  for (let i = 0; i < unitsNeeded; i += 1) {
    const r = rStart - BigInt(i);
    const { num: cNum, den: cDen } = smoothV2MultiplierRational(w, r);
    const stepNum = base * scNum * cNum;
    const stepDen = pe * scDen * cDen;
    total += (stepNum + stepDen - 1n) / stepDen;
  }

  return {
    unitPriceCoins: spotUnit,
    totalCoins: Number(total),
    unitsNeeded,
    multiplierAtStart,
  };
}

/**
 * Exact port of Rust `compute_surge_window_starting` & Postgres `publish_supply_window`
 * for `origin = 'surge'` micro-tranches.
 * Preserves current `R/W` when `R/W >= 0.15` so adding surge stock NEVER crashes price
 * back to 1,000; when `R/W < 0.15` (e.g. sold out), restores `r_eff = 0.15`.
 */
export function computeSurgeWindowStarting(
  remaining: bigint,
  windowStarting: bigint,
  drip: bigint,
): bigint {
  const nextRemaining = remaining + drip;
  if (windowStarting <= 0n || nextRemaining <= 0n) {
    return nextRemaining > 1n ? nextRemaining : 1n;
  }
  if (remaining * 20n >= windowStarting * 3n && remaining > 0n) {
    const wPrime = (windowStarting * nextRemaining + remaining - 1n) / remaining;
    return wPrime > nextRemaining ? wPrime : nextRemaining;
  }
  const wPrime = (20n * nextRemaining + 2n) / 3n;
  return wPrime > nextRemaining ? wPrime : nextRemaining;
}
