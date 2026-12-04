import type { ReactElement } from "react";
import { CoinAmount, EmptyState } from "@spellwake/ui";
import { Check } from "@spellwake/ui/icons";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { StageEmpty } from "../../components/StageEmpty";
import { useConnectedOnboarding } from "../../play/connected-onboarding";
import { COIN } from "../market/ListingDialogs";
import * as s from "./milestones.css";

/**
 * League · Milestones: account milestone progression and coin rewards.
 */
export function MilestonesPage(): ReactElement {
  const { state } = useConnectedOnboarding();

  if (state.status === "idle" || state.status === "loading") {
    return (
      <section className={s.page} aria-label="Milestones" role="region">
        <StageEmpty>
          <EmblemLoader label="Loading milestones" />
        </StageEmpty>
      </section>
    );
  }

  if (state.status !== "ready") {
    return (
      <section className={s.page} aria-label="Milestones" role="region">
        <StageEmpty>
          <EmptyState title="Milestones unavailable" />
        </StageEmpty>
      </section>
    );
  }

  const { welcomeMilestones } = state.data;
  const { qualifyingGames, totalEarnedCoins, totalPossibleCoins, steps } =
    welcomeMilestones;

  return (
    <section className={s.page} aria-label="Milestones" role="region">
      <header className={s.header}>
        <h1 className={s.title}>Milestones</h1>
        <div className={s.summary}>
          <span>
            <span className={s.summaryValue}>
              {qualifyingGames.toLocaleString()}
            </span>{" "}
            {qualifyingGames === 1 ? "match" : "matches"}
          </span>
          <span className={s.summaryDivider} aria-hidden="true" />
          <span>
            <span className={s.summaryValue}>
              {totalEarnedCoins.toLocaleString()}
            </span>{" "}
            / {totalPossibleCoins.toLocaleString()} coins
          </span>
        </div>
      </header>

      <ul className={s.grid} aria-label="Account milestones">
        {steps.map((step) => {
          const current = Math.min(qualifyingGames, step.gamesRequired);
          const pct = Math.round((current / step.gamesRequired) * 100);
          return (
            <li
              key={step.gamesRequired}
              className={s.card}
              data-claimed={step.claimed ? "true" : undefined}
            >
              <div className={s.cardHead}>
                <h2 className={s.cardTitle}>
                  Play {step.gamesRequired}{" "}
                  {step.gamesRequired === 1 ? "match" : "matches"}
                </h2>
                <span
                  className={s.statusPill}
                  data-claimed={step.claimed ? "true" : undefined}
                >
                  {step.claimed ? (
                    <>
                      <Check size={12} strokeWidth={2.8} aria-hidden="true" />
                      <span>Claimed</span>
                    </>
                  ) : (
                    "In progress"
                  )}
                </span>
              </div>

              <div className={s.progressWrap}>
                <div className={s.progressMeta}>
                  <span>Progress</span>
                  <span>
                    {current} / {step.gamesRequired}
                  </span>
                </div>
                <div className={s.progressTrack} aria-hidden="true">
                  <div
                    className={s.progressFill}
                    style={{ width: `${pct}%` }}
                  />
                </div>
              </div>

              <div className={s.cardFoot}>
                <span className={s.rewardLabel}>Reward</span>
                <CoinAmount amount={step.rewardCoins} iconSrc={COIN} />
              </div>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
