import {
  formatRankLabel,
  parseRankTier,
  pickHighestRank,
  rankToSealId,
  type PortraitSealId,
} from "@spellwake/rank-emblem/spec";
import { seal2dUrl } from "../account/seal-assets";

/**
 * League (`hybrid-ladder-v1`): Hearthstone + League of Legends hybrid tiered
 * ladder with permanent quarterly Rank Floors, 2x win streaks through Platinum I,
 * Mythic Elo leaderboard, and single-highest-format Peak-Tier 40/60 coin payouts.
 * Mirrors `services/application/src/hybrid_ladder.rs` coin-for-coin.
 */
export const TIERS = [
  {
    name: "Bronze",
    lower: 0,
    eloFloor: 1000,
    reward: 500,
    requiredMatches: 5,
    requiredDistinctOpponents: 1,
    winStreakBonus: true,
    cosmetic: null,
  },
  {
    name: "Silver",
    lower: 1150,
    eloFloor: 1150,
    reward: 1500,
    requiredMatches: 5,
    requiredDistinctOpponents: 1,
    winStreakBonus: true,
    cosmetic: null,
  },
  {
    name: "Gold",
    lower: 1300,
    eloFloor: 1300,
    reward: 3000,
    requiredMatches: 5,
    requiredDistinctOpponents: 1,
    winStreakBonus: true,
    cosmetic: null,
  },
  {
    name: "Platinum",
    lower: 1450,
    eloFloor: 1450,
    reward: 5000,
    requiredMatches: 15,
    requiredDistinctOpponents: 10,
    winStreakBonus: true,
    cosmetic: null,
  },
  {
    name: "Diamond",
    lower: 1600,
    eloFloor: 1600,
    reward: 7500,
    requiredMatches: 15,
    requiredDistinctOpponents: 10,
    winStreakBonus: false,
    cosmetic: "Seasonal Sleeve",
  },
  {
    name: "Mythic",
    lower: 1700,
    eloFloor: 1700,
    reward: 12000,
    requiredMatches: 15,
    requiredDistinctOpponents: 10,
    winStreakBonus: false,
    cosmetic: "Seasonal Sleeve & Mythic Crest",
  },
] as const;
export type TierName = (typeof TIERS)[number]["name"];
export type TierSpec = (typeof TIERS)[number];
/** The rating every format starts the season with, before any match. */
export const STARTING_RATING = 1000;

export const tierByName = (name: string | null | undefined): TierSpec | null => {
  if (!name) return null;
  const lower = name.trim().toLowerCase();
  return TIERS.find((t) => t.name.toLowerCase() === lower) ?? null;
};

export const tierOf = (
  rating: number,
  explicitTier?: string | null,
): TierSpec =>
  tierByName(explicitTier) ??
  [...TIERS].reverse().find((tier) => rating >= tier.lower) ??
  TIERS[0];

/** Baked 512px 2D WebP portrait seal URL for a ranked tier (and optional division/rating). */
export const emblemUrl = (
  tier: TierName,
  rating?: number,
  division?: number | null,
): string => {
  const parsed = parseRankTier(tier);
  if (!parsed) return seal2dUrl("default-unbadged");
  if (parsed === "mythic") return seal2dUrl("ranked-mythic");
  if (division === 1 || division === 2 || division === 3 || division === 4) {
    return seal2dUrl(`ranked-${parsed}-${division}`);
  }
  if (rating !== undefined) {
    return seal2dUrl(rankToSealId({ tier: parsed, rating }));
  }
  return seal2dUrl(`ranked-${parsed}-1`);
};

/** Full formatted rank label including division (e.g. "Diamond I", "Mythic"). */
export const tierLabelOf = (
  rating: number,
  division?: number | null,
  explicitTier?: string | null,
): string => {
  const t = tierOf(rating, explicitTier);
  const parsed = parseRankTier(t.name);
  if (!parsed) return t.name;
  const resolved = pickHighestRank([{ tier: parsed, division, rating }]);
  return formatRankLabel(parsed, resolved?.division ?? null);
};

/** Resolve the exact 27-seal ID for a format standings row. */
export const standingSealId = (
  rating: number,
  tierName?: string | null,
  division?: number | null,
): PortraitSealId =>
  rankToSealId({
    tier: tierName ?? tierOf(rating).name,
    division,
    rating,
  });

/** Progress to the next tier: the bounds the meter spans and its words. */
export function progressOf(
  rating: number,
  explicitTier?: string | null,
):
  | { highest: true; label: string }
  | {
      highest: false;
      lowerBound: number;
      nextBound: number;
      label: string;
    } {
  const current = tierOf(rating, explicitTier);
  const at = TIERS.findIndex((tier) => tier.name === current.name);
  const next = TIERS[at + 1];
  if (!next) return { highest: true, label: "Mythic Elo Leaderboard" };
  return {
    highest: false,
    lowerBound: TIERS[at]!.lower,
    nextBound: next.lower,
    label: `${Math.max(0, next.lower - rating)} to ${next.name}`,
  };
}

export interface MatchRecord {
  wins: number;
  losses: number;
  draws: number;
}
export const playedOf = (record: MatchRecord): number =>
  record.wins + record.losses + record.draws;
const count = new Intl.NumberFormat("en-US");
const plural = (amount: number, one: string, many: string) =>
  `${count.format(amount)} ${amount === 1 ? one : many}`;
/**
 * A season record is null when matches were played but the source cannot
 * say how many were won, lost or drawn; it is shown as unavailable, never
 * guessed.
 */
export type SeasonRecord = MatchRecord | null;
/** "12 wins · 7 losses · 1 draw", No matches, or Record unavailable. */
export function recordLong(record: SeasonRecord): string {
  if (record === null) return "Record unavailable";
  if (playedOf(record) === 0) return "No matches";
  return [
    plural(record.wins, "win", "wins"),
    plural(record.losses, "loss", "losses"),
    ...(record.draws > 0 ? [plural(record.draws, "draw", "draws")] : []),
  ].join(" · ");
}
/** "40–12", with draws as a third count when there are any. */
export function recordShort(record: SeasonRecord): string {
  if (record === null) return "—";
  if (playedOf(record) === 0) return "No matches";
  return [record.wins, record.losses, ...(record.draws ? [record.draws] : [])]
    .map((value) => count.format(value))
    .join("–");
}
export const ratingText = (rating: number): string => count.format(rating);

/**
 * The season coin reward a format qualifies for under `hybrid-ladder-v1`:
 * Bronze/Silver/Gold require >= 5 ranked matches; Platinum/Diamond/Mythic
 * require >= 15 matches (and >= 10 distinct opponents server-side).
 * Mirrors `services/application/src/hybrid_ladder.rs::qualified_peak_tier`:
 * a Platinum+ player with 5-14 matches qualifies at Gold (3,000 coins) until
 * reaching the 15-match threshold.
 */
export const rewardOf = (
  rating: number,
  record: SeasonRecord,
  explicitTier?: string | null,
): number | null => {
  if (record === null) return null;
  const tier = tierOf(rating, explicitTier);
  const played = playedOf(record);
  if (played === 0) return null;
  if (played >= tier.requiredMatches) return tier.reward;
  const tierIdx = TIERS.findIndex((t) => t.name === tier.name);
  for (let i = tierIdx - 1; i >= 0; i -= 1) {
    const lower = TIERS[i]!;
    if (played >= lower.requiredMatches) return lower.reward;
  }
  return null;
};

/**
 * Single-highest-format Peak-Tier payout across the season (`hybrid-ladder-v1`):
 * pays 40% instantly upon qualifying and 60% at season close, with zero double-dipping.
 */
export function highestSeasonPayout(rows: readonly FormatRank[]): {
  formatName: string;
  tier: TierSpec;
  totalCoins: number;
  instantCoins: number;
  seasonCloseCoins: number;
} | null {
  let best: {
    formatName: string;
    tier: TierSpec;
    totalCoins: number;
  } | null = null;
  for (const row of rows) {
    const coins = rewardOf(row.rating, row.record, row.tier);
    if (coins === null) continue;
    const tier =
      TIERS.find((t) => t.reward === coins) ?? tierOf(row.rating, row.tier);
    if (!best || coins > best.totalCoins) {
      best = { formatName: row.format.name, tier, totalCoins: coins };
    }
  }
  if (!best) return null;
  const instantCoins = Math.floor((best.totalCoins * 40) / 100);
  return {
    ...best,
    instantCoins,
    seasonCloseCoins: best.totalCoins - instantCoins,
  };
}

/** Competition places: equal ratings share a place, and the next skips (1, 1, 3). */
export function competitionPlaces(ratings: readonly number[]): number[] {
  return ratings.map((rating, index) => {
    let first = index;
    while (first > 0 && ratings[first - 1] === rating) first -= 1;
    return first + 1;
  });
}

const MONTHS = [
  "Jan",
  "Feb",
  "Mar",
  "Apr",
  "May",
  "Jun",
  "Jul",
  "Aug",
  "Sep",
  "Oct",
  "Nov",
  "Dec",
];
/** Canonical compact season identifier for a UTC calendar quarter, e.g. "26-Q4". */
export function seasonCodeOf(now: Date): string {
  const year = now.getUTCFullYear();
  const quarter = Math.floor(now.getUTCMonth() / 3) + 1;
  return `${String(year).slice(-2)}-Q${quarter}`;
}

/** The UTC quarter a moment falls in: "26-Q4", ending "Jan 1". */
export function seasonOf(now: Date): {
  label: string;
  ends: string;
  endAt: string;
} {
  const first = Math.floor(now.getUTCMonth() / 3) * 3;
  const end = new Date(Date.UTC(now.getUTCFullYear(), first + 3, 1));
  return {
    label: seasonCodeOf(now),
    ends: `${MONTHS[end.getUTCMonth()]} ${end.getUTCDate()}`,
    endAt: end.toISOString(),
  };
}

/**
 * Selects the current competitive season from `/v1/seasons` using the same
 * UTC `[startAt, endAt)` clock boundary as match completion so a quarter
 * rollover never stays stuck on an expired `"active"` row showing 0d 00h 00m 00s.
 */
export function pickCurrentSeason<
  T extends { readonly startAt: string; readonly endAt: string; readonly state: string },
>(seasons: readonly T[], nowMs: number = Date.now()): T | null {
  if (seasons.length === 0) return null;
  const byNewest = [...seasons].sort((a, b) => {
    const aStart = Date.parse(a.startAt);
    const bStart = Date.parse(b.startAt);
    return (Number.isFinite(bStart) ? bStart : 0) - (Number.isFinite(aStart) ? aStart : 0);
  });
  const spanning = byNewest.filter((item) => {
    const start = Date.parse(item.startAt);
    const end = Date.parse(item.endAt);
    return Number.isFinite(start) && Number.isFinite(end) && start <= nowMs && nowMs < end;
  });
  if (spanning.length > 0) {
    return spanning.find((item) => item.state === "active") ?? spanning[0]!;
  }
  const activeUnexpired = byNewest.find((item) => {
    const end = Date.parse(item.endAt);
    return item.state === "active" && Number.isFinite(end) && end > nowMs;
  });
  if (activeUnexpired) return activeUnexpired;
  return byNewest.find((item) => item.state === "active") ?? byNewest[0] ?? null;
}

export interface LeagueFormat {
  id: string;
  name: string;
  /** Scheduled competitive Limited formats (Draft, Sealed) vs Constructed formats. */
  category?: "constructed" | "limited";
}
export interface FormatRank {
  format: LeagueFormat;
  rating: number;
  /** Optional server-authoritative `hybrid-ladder-v1` tier name. */
  tier?: TierName;
  record: SeasonRecord;
}
export interface PortraitData {
  artUrl: string;
  crop: { x: number; y: number; scale: number };
}
export interface StandingRow {
  place: number | null;
  playerId: string;
  name: string;
  portrait: PortraitData | null;
  rating: number;
  record: SeasonRecord;
  isYou: boolean;
}
export interface Standings {
  format: LeagueFormat;
  state: "loading" | "ready" | "failed";
  rows: readonly StandingRow[];
  hasMore: boolean;
  isAppending: boolean;
  loadMore: () => void;
  /** Your row when you have played this format; null before you have. */
  own: StandingRow | null;
}
export type LeagueGap =
  | "loading"
  | "signed-out"
  | "unregistered"
  | "unavailable";
export type LeagueSource =
  | { status: LeagueGap }
  | {
      status: "ready";
      season: { label: string; ends: string; endAt?: string } | null;
      formats: readonly LeagueFormat[];
      ranks: {
        state: "loading" | "ready" | "failed";
        rows: readonly FormatRank[];
      };
      standings: Standings | null;
      notice: string | null;
      dismissNotice: () => void;
    };
export type ReadyLeague = Extract<LeagueSource, { status: "ready" }>;
