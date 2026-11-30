import type { ReactElement } from "react";
import { motion } from "motion/react";
import { CoinAmount, RankIdentity, RankProgress } from "@spellwake/ui";
import {
  emblemUrl,
  highestSeasonPayout,
  playedOf,
  progressOf,
  ratingText,
  recordLong,
  rewardOf,
  tierLabelOf,
  tierOf,
  type FormatRank,
  type LeagueSource,
} from "../../league/league-sources";
import { useArrival, type ArrivalProps } from "../../lib/arrival";
import { motionLanguage as m } from "../../lib/motion";
import { COIN } from "../market/ListingDialogs";
import { GAP_COPY, LeagueHead, LeagueNotice } from "./LeagueParts";
import * as s from "./league.css";

function SeasonRow({
  row,
  isPeakFormat,
  arrival,
  fillAfter,
}: {
  row: FormatRank;
  isPeakFormat: boolean;
  arrival: ArrivalProps;
  /** When this row starts arriving, or null once the table is at rest. */
  fillAfter: number | null;
}): ReactElement {
  const tier = tierOf(row.rating, row.tier);
  const progress = progressOf(row.rating, row.tier);
  const reward = rewardOf(row.rating, row.record, row.tier);
  const played = row.record ? playedOf(row.record) : null;
  const remainingMatches =
    played !== null && played > 0 && played < tier.requiredMatches
      ? tier.requiredMatches - played
      : 0;
  return (
    <motion.div className={s.seasonRow} role="row" {...arrival}>
      <span className={s.format} role="rowheader">
        {row.format.name}
      </span>
      <span className={s.rankCell} role="cell">
        <RankIdentity
          presentation="season"
          tier={tierLabelOf(row.rating, null, row.tier)}
          emblemSrc={emblemUrl(tier.name, row.rating)}
          ratingLabel={
            tier.name === "Mythic"
              ? `Rating ${ratingText(row.rating)} · Mythic Elo`
              : `Rating ${ratingText(row.rating)} · Floor ${tier.name} IV`
          }
        />
      </span>
      <span className={s.progressCell} role="cell">
        {progress.highest ? (
          <RankProgress highest label={progress.label} />
        ) : (
          <RankProgress
            rating={row.rating}
            lowerBound={progress.lowerBound}
            nextBound={progress.nextBound}
            label={progress.label}
            // The bar is the row's one hero move: it fills as the row lands.
            {...(fillAfter !== null
              ? {
                  arrival: {
                    delay: fillAfter + m.duration.settle,
                    duration: m.duration.hero,
                  },
                }
              : {})}
          />
        )}
      </span>
      <span className={s.recordCell} role="cell">
        {recordLong(row.record)}
      </span>
      <span className={s.rewardCell} role="cell">
        {reward === null && remainingMatches > 0 ? (
          <span className={s.none}>
            {remainingMatches} more to unlock
          </span>
        ) : reward === null ? (
          <span className={s.none} aria-label="No season reward yet">
            —
          </span>
        ) : isPeakFormat ? (
          <CoinAmount amount={reward} iconSrc={COIN} />
        ) : remainingMatches > 0 ? (
          <span
            className={s.none}
            title={`Play ${remainingMatches} more matches to unlock full ${tier.name} tier payout`}
          >
            {remainingMatches} more for {tier.name}
          </span>
        ) : (
          <span
            className={s.none}
            title="Coin payout is awarded once for your single highest qualified format"
          >
            {tier.cosmetic ?? "Covered by peak"}
          </span>
        )}
      </span>
    </motion.div>
  );
}

function SkeletonRows(): ReactElement {
  return (
    <div aria-hidden="true">
      {[0, 1, 2, 3].map((index) => (
        <div key={index} className={`${s.seasonRow} ${s.skeletonRow}`}>
          <span className={s.skeleton} style={{ width: "70%" }} />
          <span style={{ display: "flex", gap: 18, alignItems: "center" }}>
            <span className={s.skeletonGem} />
            <span className={s.skeleton} style={{ width: "50%" }} />
          </span>
          <span className={s.skeleton} style={{ width: "85%" }} />
          <span className={s.skeleton} style={{ width: "70%" }} />
          <span
            className={s.skeletonDot}
            style={{ width: 22, height: 22, justifySelf: "end" }}
          />
        </div>
      ))}
    </div>
  );
}

/**
 * League · This season, as approved (LS-01 to LS-05): every ranked format in
 * one read-only table, with its rank and rating, progress to the next tier,
 * the season's record and the reward its current tier would earn. More
 * formats than fit scroll inside the table under fixed headings.
 */
export function SeasonPage({ source }: { source: LeagueSource }): ReactElement {
  const ranks = source.status === "ready" ? source.ranks : null;
  const arrival = useArrival((ranks?.rows.length ?? 0) > 0);
  const peak = ranks ? highestSeasonPayout(ranks.rows) : null;
  let body: ReactElement;
  if (source.status === "loading" || ranks?.state === "loading")
    body = <SkeletonRows />;
  else if (source.status === "signed-out" || source.status === "unregistered")
    body = <p className={s.quiet}>{GAP_COPY[source.status]}</p>;
  else if (source.status === "unavailable")
    body = <p className={s.quiet}>Your ranks are unavailable.</p>;
  else if (ranks && ranks.rows.length > 0)
    body = (
      <div role="rowgroup">
        {ranks.rows.map((row, index) => (
          <SeasonRow
            key={row.format.id}
            row={row}
            isPeakFormat={peak?.formatName === row.format.name}
            arrival={arrival.item(index)}
            fillAfter={arrival.delayOf(index)}
          />
        ))}
      </div>
    );
  // A failed first read leaves the body neutral; the notice says why.
  else body = <div className={s.neutral} />;
  return (
    <section className={s.root} aria-label="This season" role="region">
      <LeagueHead title="League" source={source} />
      {ranks && ranks.rows.length > 0 && (
        <div className={s.peakSummary}>
          <span>
            {peak ? (
              <>
                <span className={s.peakHighlight}>
                  Peak season payout ({peak.formatName} · {peak.tier.name}):
                </span>{" "}
                {peak.totalCoins.toLocaleString("en-US")} coins (
                {peak.instantCoins.toLocaleString("en-US")} instant 40% +{" "}
                {peak.seasonCloseCoins.toLocaleString("en-US")} at season close
                60%)
                {peak.tier.cosmetic ? ` · ${peak.tier.cosmetic}` : ""}
              </>
            ) : (
              <>
                <span className={s.peakHighlight}>Single-peak payout:</span>{" "}
                Complete 5 ranked matches in any format to unlock Bronze–Gold
                coin rewards (15 matches + 10 distinct opponents for
                Platinum–Mythic).
              </>
            )}
          </span>
          <span className={s.peakMeta}>
            Permanent quarterly Rank Floors · 2x win streaks through Platinum I
            · Mythic Elo leaderboard
          </span>
        </div>
      )}
      <div className={s.panel} role="table" aria-label="Your ranks this season">
        <div className={s.headRow} data-table="season" role="row">
          <span role="columnheader">Format</span>
          <span role="columnheader">Rank</span>
          <span role="columnheader">Progress</span>
          <span role="columnheader">Record</span>
          <span
            role="columnheader"
            className={s.end}
            aria-description="The reward your current rank would earn this season"
          >
            Season reward
          </span>
        </div>
        <div className={s.body} tabIndex={0} aria-label="Formats">
          {body}
        </div>
      </div>
      <LeagueNotice source={source} />
    </section>
  );
}
