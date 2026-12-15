/**
 * Exact integer orderbook quote computation for prediction markets.
 *
 * Each contract settles for 100 coins on a win. The server endpoint
 * `POST /v1/predictions/markets/{id}/bet` accepts a per-contract `limitCostCoins`
 * in `1..=99` and integer `quantity >= 1`, and reserves `limitCostCoins * quantity`
 * coins upfront. Every quote returned here strictly preserves
 * `limitCostCoins * contracts <= safeBudget` and `1 <= limitCostCoins <= 99`.
 */

export interface BookDepthLevel {
  readonly side: "yes" | "no";
  readonly limitCost: string;
  readonly quantity: string;
}

export interface BookSideQuote {
  readonly contracts: number;
  readonly win: number;
  readonly matchedContracts: number;
  readonly limitCostCoins: number;
}

export interface BookSummary {
  /** Best taker coin cost per share (1..=99) for buying Yes (50 when opposing book is empty). */
  readonly yesPriceCents: number;
  /** Best taker coin cost per share (1..=99) for buying No (50 when opposing book is empty). */
  readonly noPriceCents: number;
  /** Coherent implied probability 1..=99 for Yes (always sums with noChance to 100), or null when book is empty. */
  readonly yesChance: number | null;
  /** Coherent implied probability 1..=99 for No (100 - yesChance), or null when book is empty. */
  readonly noChance: number | null;
  /** Implied payout multiplier string for Yes (e.g. "1.56"). */
  readonly yesMultiplier: string;
  /** Implied payout multiplier string for No (e.g. "2.78"). */
  readonly noMultiplier: string;
  /** Total resting contracts on the Yes side of the orderbook. */
  readonly yesDepth: number;
  /** Total resting contracts on the No side of the orderbook. */
  readonly noDepth: number;
  /** Whether resting opposing liquidity exists for an instant Yes fill. */
  readonly hasYesLiquidity: boolean;
  /** Whether resting opposing liquidity exists for an instant No fill. */
  readonly hasNoLiquidity: boolean;
}

export function formatMultiplier(priceCents: number): string {
  const safe = Math.max(1, Math.min(99, Math.round(priceCents)));
  return (100 / safe).toFixed(2);
}

interface ParsedLevel {
  readonly oppBid: number;
  readonly takerPrice: number;
  readonly qty: number;
}

function opposingLevelsFor(
  book: readonly BookDepthLevel[],
  side: "yes" | "no",
): ParsedLevel[] {
  const opposingSide: "yes" | "no" = side === "yes" ? "no" : "yes";
  return book
    .filter((level) => level.side === opposingSide)
    .map((level) => {
      const oppBid = Number(level.limitCost);
      const qty = Number(level.quantity);
      const takerPrice = 100 - oppBid;
      return { oppBid, takerPrice, qty };
    })
    .filter(
      (level) =>
        Number.isInteger(level.oppBid) &&
        level.oppBid >= 1 &&
        level.oppBid <= 99 &&
        Number.isInteger(level.takerPrice) &&
        level.takerPrice >= 1 &&
        level.takerPrice <= 99 &&
        Number.isInteger(level.qty) &&
        level.qty > 0,
    )
    .sort((a, b) => a.takerPrice - b.takerPrice);
}

export function summarizePredictionBook(
  book: readonly BookDepthLevel[],
): BookSummary {
  const yesOpposing = opposingLevelsFor(book, "yes");
  const noOpposing = opposingLevelsFor(book, "no");

  const hasYesLiquidity = yesOpposing.length > 0;
  const hasNoLiquidity = noOpposing.length > 0;
  const yesPriceCents = yesOpposing[0]?.takerPrice ?? 50;
  const noPriceCents = noOpposing[0]?.takerPrice ?? 50;

  let yesChance: number | null = null;
  let noChance: number | null = null;
  if (hasYesLiquidity && hasNoLiquidity) {
    yesChance = Math.max(
      1,
      Math.min(99, Math.round((yesPriceCents + (100 - noPriceCents)) / 2)),
    );
    noChance = 100 - yesChance;
  } else if (hasYesLiquidity) {
    yesChance = yesPriceCents;
    noChance = 100 - yesChance;
  } else if (hasNoLiquidity) {
    noChance = noPriceCents;
    yesChance = 100 - noChance;
  }

  let yesDepth = 0;
  let noDepth = 0;
  for (const level of book) {
    const qty = Number(level.quantity);
    const limit = Number(level.limitCost);
    if (
      !Number.isInteger(limit) ||
      limit < 1 ||
      limit > 99 ||
      !Number.isInteger(qty) ||
      qty <= 0
    ) {
      continue;
    }
    if (level.side === "yes") yesDepth += qty;
    else noDepth += qty;
  }

  return {
    yesPriceCents,
    noPriceCents,
    yesChance,
    noChance,
    yesMultiplier: formatMultiplier(yesPriceCents),
    noMultiplier: formatMultiplier(noPriceCents),
    yesDepth,
    noDepth,
    hasYesLiquidity,
    hasNoLiquidity,
  };
}

export function quotePredictionBetFromBook(
  book: readonly BookDepthLevel[],
  side: "yes" | "no",
  amountCoins: number,
  customLimitCostCoins?: number,
): BookSideQuote {
  const safeBudget = Number.isFinite(amountCoins)
    ? Math.max(0, Math.floor(amountCoins))
    : 0;
  const opposingLevels = opposingLevelsFor(book, side);

  if (
    customLimitCostCoins !== undefined &&
    Number.isFinite(customLimitCostCoins)
  ) {
    const limitCost = Math.max(1, Math.min(99, Math.round(customLimitCostCoins)));
    if (safeBudget <= 0) {
      return {
        contracts: 0,
        win: 0,
        matchedContracts: 0,
        limitCostCoins: limitCost,
      };
    }
    const contracts = Math.floor(safeBudget / limitCost);
    const availableAtOrBelow = opposingLevels
      .filter((level) => level.takerPrice <= limitCost)
      .reduce((sum, level) => sum + level.qty, 0);
    return {
      contracts,
      win: contracts * 100,
      matchedContracts: Math.min(contracts, availableAtOrBelow),
      limitCostCoins: limitCost,
    };
  }

  if (safeBudget <= 0) {
    return { contracts: 0, win: 0, matchedContracts: 0, limitCostCoins: 50 };
  }

  // Pick the highest affordable taker clearing price `P` (1..=99) whose upfront
  // reservation `P * contracts` fits within `safeBudget`.
  let bestContracts = 0;
  let bestLimit = 50;
  let cumulativeDepth = 0;
  for (const level of opposingLevels) {
    cumulativeDepth += level.qty;
    const maxAtPrice = Math.min(
      cumulativeDepth,
      Math.floor(safeBudget / level.takerPrice),
    );
    if (maxAtPrice > bestContracts) {
      bestContracts = maxAtPrice;
      bestLimit = level.takerPrice;
    }
  }

  if (bestContracts > 0) {
    return {
      contracts: bestContracts,
      win: bestContracts * 100,
      matchedContracts: bestContracts,
      limitCostCoins: bestLimit,
    };
  }

  // Empty opposing book (or budget below best ask): rest a valid limit order in 1..=99.
  if (safeBudget >= 50) {
    const contracts = Math.floor(safeBudget / 50);
    return {
      contracts,
      win: contracts * 100,
      matchedContracts: 0,
      limitCostCoins: 50,
    };
  }
  return {
    contracts: 1,
    win: 100,
    matchedContracts: 0,
    limitCostCoins: Math.max(1, Math.min(99, safeBudget)),
  };
}
