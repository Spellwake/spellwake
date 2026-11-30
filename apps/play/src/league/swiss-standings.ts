/**
 * Client-side MTR Swiss standings formatting, Limited / Weekly Swiss event
 * summary descriptors, and Trophy Wall presentation helpers.
 */

export interface SwissStandingRow {
  readonly rank: number;
  readonly playerId: string;
  readonly displayName: string;
  readonly matchPoints: number;
  readonly wins: number;
  readonly losses: number;
  readonly draws: number;
  readonly omwBps: number;
  readonly gwBps: number;
  readonly ogwBps: number;
  readonly dropped: boolean;
}

export interface FormattedSwissRow {
  readonly playerId: string;
  readonly rank: number;
  readonly displayName: string;
  readonly record: string;
  readonly points: number;
  readonly omwPercent: string;
  readonly gwPercent: string;
  readonly ogwPercent: string;
  readonly statusLabel: string;
}

function safeNonNegInt(n: number): number {
  return Number.isFinite(n) ? Math.max(0, Math.floor(n)) : 0;
}

/**
 * Formats integer basis points (0..10000) as a fixed two-decimal percentage string
 * (e.g. 6667 -> "66.67%", 3333 -> "33.33%").
 */
export function formatBpsPercent(bps: number): string {
  const safe = Number.isFinite(bps) ? Math.max(0, Math.min(10_000, Math.round(bps))) : 0;
  return `${(safe / 100).toFixed(2)}%`;
}

export function formatSwissRecord(
  wins: number,
  losses: number,
  draws: number,
): string {
  const w = safeNonNegInt(wins);
  const l = safeNonNegInt(losses);
  const d = safeNonNegInt(draws);
  return d > 0 ? `${w}-${l}-${d}` : `${w}-${l}`;
}

export function formatSwissStandings(
  rows: readonly SwissStandingRow[],
): readonly FormattedSwissRow[] {
  return rows.map((row) => ({
    playerId: row.playerId,
    rank: Number.isFinite(row.rank) ? Math.max(1, Math.floor(row.rank)) : 0,
    displayName: row.displayName,
    record: formatSwissRecord(row.wins, row.losses, row.draws),
    points: safeNonNegInt(row.matchPoints),
    omwPercent: formatBpsPercent(row.omwBps),
    gwPercent: formatBpsPercent(row.gwBps),
    ogwPercent: formatBpsPercent(row.ogwBps),
    statusLabel: row.dropped ? "Dropped" : "Active",
  }));
}

export type EventTrophyKind = "limited_league" | "limited_pod" | "weekly_swiss";

export interface EventTrophyItem {
  readonly id: string;
  readonly eventKind: EventTrophyKind;
  readonly formatKey: string;
  readonly title: string;
  readonly recordLabel: string;
  readonly awardedAt: string;
}

export function describeTrophyKind(kind: EventTrophyKind): string {
  switch (kind) {
    case "limited_league":
      return "Limited League Trophy";
    case "limited_pod":
      return "Draft Pod Champion";
    case "weekly_swiss":
      return "Weekly Swiss Winner";
  }
}

export type LimitedEventTier =
  | "open_free"
  | "new_player_phantom_draft"
  | "collection_phantom_draft"
  | "collection_phantom_sealed"
  | "collection_keeper_draft"
  | "collection_keeper_sealed"
  | "weekly_swiss_open"
  | "weekly_swiss_collection";

export interface EventEntryBadge {
  readonly entryLabel: string;
  readonly sinkLabel: string;
  readonly maturityRequired: boolean;
  readonly keepsCards: boolean;
}

export function describeEventEntry(tier: LimitedEventTier): EventEntryBadge {
  switch (tier) {
    case "open_free":
      return {
        entryLabel: "Free (Open Play)",
        sinkLabel: "No fee",
        maturityRequired: false,
        keepsCards: false,
      };
    case "new_player_phantom_draft":
      return {
        entryLabel: "500 coins (New Player Phantom)",
        sinkLabel: "75 coin burn (15%)",
        maturityRequired: false,
        keepsCards: false,
      };
    case "collection_phantom_draft":
      return {
        entryLabel: "1,500 coins (Phantom Draft)",
        sinkLabel: "225 coin burn (15%)",
        maturityRequired: true,
        keepsCards: false,
      };
    case "collection_phantom_sealed":
      return {
        entryLabel: "2,000 coins (Phantom Sealed League)",
        sinkLabel: "300 coin burn (15%)",
        maturityRequired: true,
        keepsCards: false,
      };
    case "collection_keeper_draft":
      return {
        entryLabel: "3 owned packs + 600 coins (Keeper Draft)",
        sinkLabel: "200 coin burn",
        maturityRequired: true,
        keepsCards: true,
      };
    case "collection_keeper_sealed":
      return {
        entryLabel: "6 owned packs + 600 coins (Keeper Sealed)",
        sinkLabel: "200 coin burn",
        maturityRequired: true,
        keepsCards: true,
      };
    case "weekly_swiss_open":
      return {
        entryLabel: "Free (Open Play Swiss)",
        sinkLabel: "No fee",
        maturityRequired: false,
        keepsCards: false,
      };
    case "weekly_swiss_collection":
      return {
        entryLabel: "500 coins (Collection Swiss)",
        sinkLabel: "75 coin burn (15%)",
        maturityRequired: true,
        keepsCards: false,
      };
  }
}
