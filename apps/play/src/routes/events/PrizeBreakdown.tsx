import type { ReactElement } from "react";
import { CoinAmount } from "@spellwake/ui";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import {
  effectivePrizePoolSeats,
  resolveTablePayoutModel,
  swissPayoutWeightsBps,
  totalPrizePoolCoins,
  type CoinPayoutRow,
  type PayoutModelKind,
  type TableSummary,
} from "./tables-types";
import * as s from "./prize-breakdown.css";

/** Format basis points (e.g. 1250 -> "12.5%", 5000 -> "50%", 575 -> "5.75%"). */
export function formatSharePercent(shareBps: number): string {
  const pct = shareBps / 100;
  if (Number.isInteger(pct)) return `${pct}%`;
  return `${Number(pct.toFixed(2))}%`;
}

/** Medal tier helper for numeric ranks (1=gold, 2=silver, 3=bronze, 4+=neutral). */
export function medalForRank(
  rank: number,
): "gold" | "silver" | "bronze" | "neutral" {
  if (rank === 1) return "gold";
  if (rank === 2) return "silver";
  if (rank === 3) return "bronze";
  return "neutral";
}

function formatOrdinal(n: number): string {
  const mod100 = n % 100;
  if (mod100 >= 11 && mod100 <= 13) return `${n}th`;
  switch (n % 10) {
    case 1:
      return `${n}st`;
    case 2:
      return `${n}nd`;
    case 3:
      return `${n}rd`;
    default:
      return `${n}th`;
  }
}

/** Plain-English suffix describing how a coin pot pays out in a 1-line summary. */
export function payoutModelSummarySuffix(
  model: PayoutModelKind,
  effectiveSeats: number,
): string {
  switch (model) {
    case "record_pod":
      return "by record";
    case "pod_winner":
      return "to winner";
    case "team_winner":
      return "to winning team";
    case "swiss_place": {
      const paid = swissPayoutWeightsBps(Math.max(1, effectiveSeats)).length;
      if (paid <= 1) return "to winner";
      return `split 1st–${formatOrdinal(paid)}`;
    }
  }
}

export interface CoinPayoutRowsViewProps {
  rows: readonly CoinPayoutRow[];
  /** When true, displays exact coin amounts; when false (upcoming events), shows coin icon + % share. */
  showCoins?: boolean;
  /** When true and `showCoins` is true, displays the tier's % share next to its rank badge. */
  showSharePercent?: boolean;
  /** Optional plain-English footnote beneath the rows. */
  footnote?: string | null;
}

/**
 * Shared per-rank / per-record / per-pod coin prize rows used by both
 * the League Events modal and the Table Lobby so both surfaces match 1-for-1.
 */
export function CoinPayoutRowsView({
  rows,
  showCoins = true,
  showSharePercent = false,
  footnote = null,
}: CoinPayoutRowsViewProps): ReactElement | null {
  if (rows.length === 0) return null;

  return (
    <>
      <div className={s.prizeList}>
        {rows.map((row) => {
          const isBucketSplit = row.bucketShareBps != null;
          const isTeamPot = row.label === "Winning team";
          const displayShareBps = isBucketSplit
            ? row.bucketShareBps!
            : isTeamPot
              ? 10_000
              : row.shareBps;
          const shareText = formatSharePercent(displayShareBps);
          const isPerPlayer = row.recipientCount > 1;
          const percentSuffix = isBucketSplit
            ? "split"
            : row.label === "Pod winner" || isTeamPot
              ? "of pod pot"
              : isPerPlayer
                ? "each"
                : null;

          return (
            <div key={`${row.label}-${row.rank ?? "tier"}`} className={s.prizeRow}>
              <span className={s.prizeBadge} data-medal={row.medal}>
                {row.label}
              </span>
              {showCoins && showSharePercent && (
                <span className={s.prizeShare}>
                  {formatSharePercent(row.shareBps)}
                  {isPerPlayer ? " each" : ""}
                </span>
              )}
              <span className={s.prizeValueGroup}>
                {showCoins ? (
                  <>
                    <CoinAmount
                      amount={row.amount}
                      iconSrc={COIN_ICON_SRC}
                      className={s.prizeCoinValue}
                    />
                    {isPerPlayer && (
                      <span className={s.prizeUnitSuffix}>each</span>
                    )}
                  </>
                ) : (
                  <>
                    <img
                      src={COIN_ICON_SRC}
                      alt="Coins"
                      className={s.prizeCoinIcon}
                    />
                    <span className={s.prizePercentValue}>{shareText}</span>
                    {percentSuffix && (
                      <span className={s.prizeUnitSuffix}>{percentSuffix}</span>
                    )}
                  </>
                )}
              </span>
            </div>
          );
        })}
      </div>
      {footnote && <p className={s.prizeFootnote}>{footnote}</p>}
    </>
  );
}

/**
 * Compact plain-English one-line prize summary for Tables Browser Inspector and Join Table Dialog.
 * Returns null if the table has neither a coin prize pool nor hosted prize slots.
 */
export function PrizeSummaryInline({
  table,
}: {
  table: TableSummary;
}): ReactElement | null {
  const prizePoolCoins = totalPrizePoolCoins(table);
  const slotCount = table.prizeSlotCount ?? 0;

  if (prizePoolCoins <= 0 && slotCount <= 0) {
    return null;
  }

  const model = resolveTablePayoutModel(table);
  const seats = effectivePrizePoolSeats(table);
  const suffix = payoutModelSummarySuffix(model, seats);
  const slotLabel = slotCount === 1 ? "1 prize" : `${slotCount} prizes`;

  return (
    <span className={s.prizeSummaryInline}>
      {prizePoolCoins > 0 && (
        <CoinAmount
          amount={prizePoolCoins}
          iconSrc={COIN_ICON_SRC}
          className={s.prizeSummaryCoin}
        />
      )}
      {prizePoolCoins > 0 && slotCount > 0 ? (
        <span className={s.prizeSummaryTag}>+ {slotLabel}</span>
      ) : prizePoolCoins > 0 ? (
        <span className={s.prizeSummaryTag}>{suffix}</span>
      ) : (
        <span>{slotLabel}</span>
      )}
    </span>
  );
}
