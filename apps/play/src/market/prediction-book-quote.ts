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

export function quotePredictionBetFromBook(
  book: readonly BookDepthLevel[],
  side: "yes" | "no",
  amountCoins: number,
): BookSideQuote {
  const safeBudget = Number.isFinite(amountCoins)
    ? Math.max(0, Math.floor(amountCoins))
    : 0;
  if (safeBudget <= 0) {
    return { contracts: 0, win: 0, matchedContracts: 0, limitCostCoins: 50 };
  }

  const opposingSide: "yes" | "no" = side === "yes" ? "no" : "yes";
  const opposingLevels = book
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
