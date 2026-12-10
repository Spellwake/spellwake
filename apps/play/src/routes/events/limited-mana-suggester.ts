import type { BasicLandSpec, EventCard } from "./event-demo-data";

export type BasicSymbol = BasicLandSpec["symbol"];

const WUBRG: readonly BasicSymbol[] = ["W", "U", "B", "R", "G"];
const COLOR_SET = new Set<string>(WUBRG);

export interface ManaSuggestion {
  basics: Record<BasicSymbol, number>;
  totalBasics: number;
  targetLands: number;
  spellDelta: number;
}

function emptyBasics(): Record<BasicSymbol, number> {
  return { W: 0, U: 0, B: 0, R: 0, G: 0 };
}

function isLandCard(card: Pick<EventCard, "typeLine">): boolean {
  return /\bland\b/i.test(card.typeLine);
}

function mvUrgencyMultiplier(manaValue: number): number {
  if (manaValue <= 1) return 1.5;
  if (manaValue <= 2) return 1.3;
  if (manaValue <= 3) return 1.1;
  if (manaValue <= 4) return 1.0;
  return 0.85;
}

function pipIntensityWeight(count: number): number {
  if (count <= 0) return 0;
  if (count === 1) return 1.0;
  if (count === 2) return 2.3;
  return 3.6 + (count - 3) * 1.1;
}

/**
 * Karsten-informed Limited basic-land suggester for 40-card Draft/Sealed and
 * 60-card Commander Limited pools:
 * - Curve-aware target land count clamped to a playable band when the deck is still WIP.
 * - Two-pass pip weighting: strict pips establish committed colors; hybrid (`B/G`),
 *   twobrid (`2/W`), and Phyrexian (`B/P`) never force an off-color splash.
 * - Early-drop urgency & multi-pip intensity weighting.
 * - Nonbasic source accounting from oracle text (dual lands, any-color lands, basic fetchers).
 * - Splash minimum-source floor so 1–2 card splashes never round to 0 basics.
 */
export function suggestBasicsForPool(
  mainboard: readonly EventCard[],
  targetTotal: number,
): ManaSuggestion {
  if (mainboard.length === 0) {
    return {
      basics: emptyBasics(),
      totalBasics: 0,
      targetLands: 0,
      spellDelta: 0,
    };
  }

  const nonbasics = mainboard.filter(isLandCard);
  const spells = mainboard.filter((c) => !isLandCard(c));

  const is60 = targetTotal >= 60;
  const avgMv =
    spells.length > 0
      ? spells.reduce((sum, c) => sum + Math.max(0, c.manaValue), 0) /
        spells.length
      : 3.0;

  let idealLands = is60 ? 25 : 17;
  if (is60) {
    if (avgMv <= 2.6) idealLands = 24;
    else if (avgMv >= 3.8) idealLands = 26;
  } else {
    if (avgMv <= 2.4) idealLands = 16;
    else if (avgMv >= 3.6) idealLands = 18;
  }

  const minBand = is60 ? 22 : 15;
  const maxBand = is60 ? 27 : 18;
  const rawTarget = targetTotal - spells.length;
  const targetLands =
    rawTarget >= minBand && rawTarget <= maxBand ? rawTarget : idealLands;
  const basicsNeeded = Math.max(0, targetLands - nonbasics.length);
  const spellDelta = spells.length + targetLands - targetTotal;

  if (basicsNeeded === 0) {
    return {
      basics: emptyBasics(),
      totalBasics: 0,
      targetLands,
      spellDelta,
    };
  }

  // Pass 1: Identify committed colors from strict single-color pips (`{W}`, `{U}`, ...).
  const strictPipCounts: Record<BasicSymbol, number> = emptyBasics();
  const hybridMentions: Record<BasicSymbol, number> = emptyBasics();

  for (const card of spells) {
    for (const rawSym of card.cost) {
      const sym = rawSym.trim().toUpperCase();
      if (COLOR_SET.has(sym)) {
        strictPipCounts[sym as BasicSymbol] += 1;
      } else if (sym.includes("/")) {
        const parts = sym.split("/");
        const colors = parts.filter((p): p is BasicSymbol => COLOR_SET.has(p));
        if (colors.length === 2) {
          hybridMentions[colors[0]!] += 1;
          hybridMentions[colors[1]!] += 1;
        }
      }
    }
  }

  const committed = new Set<BasicSymbol>(
    WUBRG.filter((c) => strictPipCounts[c] > 0),
  );

  // Pass 2: Weighted per-card color demand.
  const demand: Record<BasicSymbol, number> = emptyBasics();
  for (const card of spells) {
    const urgency = mvUrgencyMultiplier(card.manaValue);
    const cardStrict: Record<BasicSymbol, number> = emptyBasics();

    for (const rawSym of card.cost) {
      const sym = rawSym.trim().toUpperCase();
      if (COLOR_SET.has(sym)) {
        cardStrict[sym as BasicSymbol] += 1;
      } else if (sym.includes("/")) {
        const parts = sym.split("/");
        const colors = parts.filter((p): p is BasicSymbol => COLOR_SET.has(p));
        if (colors.length === 2) {
          const [a, b] = [colors[0]!, colors[1]!];
          const hasA = committed.has(a);
          const hasB = committed.has(b);
          if (hasA && hasB) {
            demand[a] += 0.35 * urgency;
            demand[b] += 0.35 * urgency;
          } else if (hasA) {
            demand[a] += 0.5 * urgency;
          } else if (hasB) {
            demand[b] += 0.5 * urgency;
          } else {
            const pick =
              hybridMentions[a] >= hybridMentions[b] ? a : b;
            demand[pick] += 0.5 * urgency;
            committed.add(pick);
          }
        } else if (colors.length === 1) {
          // Twobrid (`2/W`) or Phyrexian (`B/P`): only weight if already committed.
          const c = colors[0]!;
          if (committed.has(c)) {
            demand[c] += 0.35 * urgency;
          }
        }
      }
    }

    for (const c of WUBRG) {
      if (cardStrict[c] > 0) {
        demand[c] += pipIntensityWeight(cardStrict[c]) * urgency;
      }
    }
  }

  const activeColors = WUBRG.filter((c) => demand[c] > 0);
  const totalDemand = activeColors.reduce((sum, c) => sum + demand[c], 0);

  // Colorless-only deck: split evenly across WUBRG rather than hardcoding BG.
  if (activeColors.length === 0 || totalDemand <= 0) {
    const result = emptyBasics();
    for (let i = 0; i < basicsNeeded; i += 1) {
      const sym = WUBRG[i % WUBRG.length]!;
      result[sym] += 1;
    }
    return {
      basics: result,
      totalBasics: basicsNeeded,
      targetLands,
      spellDelta,
    };
  }

  // Pass 3: Account for nonbasic land sources from oracle text.
  const existingSources: Record<BasicSymbol, number> = emptyBasics();
  let hasBasicFetcher = false;

  for (const land of nonbasics) {
    const text = land.oracleText ?? "";
    const isAnyColor = /mana of any (one )?color/i.test(text);
    const isBasicFetch = /search your library for a basic land/i.test(text);
    if (isBasicFetch) hasBasicFetcher = true;
    if (isAnyColor || isBasicFetch) {
      for (const c of activeColors) {
        existingSources[c] += 0.75;
      }
      continue;
    }
    const addMatch = text.match(/add\s+[^.\n]+/gi);
    if (addMatch) {
      const produced = new Set<BasicSymbol>();
      for (const clause of addMatch) {
        for (const symMatch of clause.matchAll(/\{([WUBRG])\}/g)) {
          const sym = symMatch[1] as BasicSymbol | undefined;
          if (sym && COLOR_SET.has(sym)) produced.add(sym);
        }
      }
      for (const c of produced) {
        existingSources[c] += 1;
      }
    }
  }

  // Pass 4: Reserve splash / fetcher minimum basic floors.
  const result = emptyBasics();
  const minFloorSources = is60 ? 4 : 3;
  const minBasics: Record<BasicSymbol, number> = emptyBasics();

  for (const c of activeColors) {
    const requiredTotal =
      activeColors.length === 1 ? basicsNeeded : minFloorSources;
    const neededForFloor = Math.max(
      hasBasicFetcher ? 1 : 0,
      Math.ceil(requiredTotal - existingSources[c]),
    );
    minBasics[c] = Math.max(1, neededForFloor);
  }

  let reserved = activeColors.reduce((sum, c) => sum + minBasics[c], 0);
  if (reserved > basicsNeeded) {
    // Scale down floors while keeping at least 1 basic for every active color when possible.
    const sortedAsc = [...activeColors].sort((a, b) => demand[a] - demand[b]);
    while (reserved > basicsNeeded) {
      let reduced = false;
      for (const c of sortedAsc) {
        if (reserved <= basicsNeeded) break;
        if (minBasics[c] > 1) {
          minBasics[c] -= 1;
          reserved -= 1;
          reduced = true;
        }
      }
      if (!reduced) {
        for (const c of sortedAsc) {
          if (reserved <= basicsNeeded) break;
          if (minBasics[c] > 0) {
            minBasics[c] -= 1;
            reserved -= 1;
          }
        }
      }
    }
  }

  let assigned = 0;
  for (const c of activeColors) {
    result[c] = minBasics[c];
    assigned += minBasics[c];
  }

  // Pass 5: Distribute remaining basics to minimize total-source deficit.
  const totalExisting = activeColors.reduce(
    (sum, c) => sum + existingSources[c],
    0,
  );
  const totalEffectiveSources = basicsNeeded + totalExisting;

  while (assigned < basicsNeeded) {
    let bestColor = activeColors[0]!;
    let bestDeficit = -Infinity;
    for (const c of activeColors) {
      const target = (demand[c] / totalDemand) * totalEffectiveSources;
      const current = result[c] + existingSources[c];
      const deficit = target - current;
      if (
        deficit > bestDeficit + 1e-9 ||
        (Math.abs(deficit - bestDeficit) <= 1e-9 && demand[c] > demand[bestColor])
      ) {
        bestDeficit = deficit;
        bestColor = c;
      }
    }
    result[bestColor] += 1;
    assigned += 1;
  }

  return {
    basics: result,
    totalBasics: assigned,
    targetLands,
    spellDelta,
  };
}

const RARITY_RANK: Record<EventCard["rarity"], number> = {
  mythic: 4,
  rare: 3,
  uncommon: 2,
  common: 1,
};

/**
 * Guarantees a legal Limited deck when the deckbuilding clock expires at `00:00`:
 * 1. If already `>= minDeckSize`, returns unchanged.
 * 2. If spells are short of the target spell count (`minDeckSize - idealLands`),
 *    pulls on-color (then highest-rarity) cards from Sideboard.
 * 3. Runs `suggestBasicsForPool` and tops off any remaining shortfall with basics
 *    so the submitted deck always reaches `minDeckSize`.
 */
export function autoCompleteLimitedDeck(
  mainboard: readonly EventCard[],
  sideboard: readonly EventCard[],
  basics: Readonly<Record<BasicSymbol, number>>,
  minDeckSize: number,
): {
  mainboard: EventCard[];
  sideboard: EventCard[];
  basics: Record<BasicSymbol, number>;
  addedCount: number;
} {
  const currentBasics =
    basics.W + basics.U + basics.B + basics.R + basics.G;
  const currentTotal = mainboard.length + currentBasics;
  if (currentTotal >= minDeckSize) {
    return {
      mainboard: [...mainboard],
      sideboard: [...sideboard],
      basics: { ...basics },
      addedCount: 0,
    };
  }

  let nextMain = [...mainboard];
  let nextSide = [...sideboard];
  const idealLands = minDeckSize >= 60 ? 25 : 17;
  const targetNonBasicCount = Math.max(0, minDeckSize - idealLands);

  // Pull on-color / highest-rarity sideboard cards if the player has too few spells.
  if (nextMain.length < targetNonBasicCount && nextSide.length > 0) {
    const activeColors = new Set<string>();
    for (const c of nextMain) {
      for (const sym of c.cost) {
        const up = sym.trim().toUpperCase();
        if (COLOR_SET.has(up)) activeColors.add(up);
      }
    }
    const rankedSide = [...nextSide].sort((a, b) => {
      const aOn = activeColors.has(a.color) ? 1 : 0;
      const bOn = activeColors.has(b.color) ? 1 : 0;
      if (aOn !== bOn) return bOn - aOn;
      if (RARITY_RANK[a.rarity] !== RARITY_RANK[b.rarity]) {
        return RARITY_RANK[b.rarity] - RARITY_RANK[a.rarity];
      }
      return a.manaValue - b.manaValue;
    });
    const pullCount = Math.min(
      targetNonBasicCount - nextMain.length,
      rankedSide.length,
    );
    const pulledIds = new Set(rankedSide.slice(0, pullCount).map((c) => c.id));
    nextMain = [...nextMain, ...rankedSide.slice(0, pullCount)];
    nextSide = nextSide.filter((c) => !pulledIds.has(c.id));
  }

  // Suggest basics for the resulting mainboard, then top off any exact shortfall.
  const suggestion = suggestBasicsForPool(nextMain, minDeckSize);
  const nextBasics: Record<BasicSymbol, number> = { ...suggestion.basics };
  let totalNow =
    nextMain.length +
    nextBasics.W +
    nextBasics.U +
    nextBasics.B +
    nextBasics.R +
    nextBasics.G;

  if (totalNow < minDeckSize) {
    const primaryOrder = [...WUBRG].sort(
      (a, b) => nextBasics[b] - nextBasics[a],
    );
    const fallback = primaryOrder[0] ?? "W";
    let idx = 0;
    while (totalNow < minDeckSize) {
      const pick =
        primaryOrder.find((c) => nextBasics[c] > 0) ??
        WUBRG[idx % WUBRG.length] ??
        fallback;
      nextBasics[pick] += 1;
      totalNow += 1;
      idx += 1;
    }
  }

  return {
    mainboard: nextMain,
    sideboard: nextSide,
    basics: nextBasics,
    addedCount: Math.max(0, totalNow - currentTotal),
  };
}

