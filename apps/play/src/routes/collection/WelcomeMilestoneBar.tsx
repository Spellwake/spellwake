import type { ReactElement } from "react";
import { Check } from "@spellwake/ui/icons";
import type { WelcomeMilestones } from "@spellwake/application-contracts";
import * as s from "./welcome-milestone-bar.css";

const formatCoins = (coins: number): string =>
  coins >= 1000 ? `${(coins / 1000).toFixed(coins % 1000 === 0 ? 0 : 1)}k` : String(coins);

/**
 * Compact smoked-obsidian Welcome Milestone strip shown on Collection Play
 * until all 5 milestones (+10,000 coins over the first 15 matchmade PvP games)
 * are claimed.
 */
export function WelcomeMilestoneBar({
  milestones,
  place,
}: {
  milestones: WelcomeMilestones;
  place: "edge" | "list";
}): ReactElement | null {
  if (milestones.allClaimed) return null;

  const nextUnclaimed = milestones.steps.find((step) => !step.claimed);

  return (
    <section
      className={s.bar}
      data-place={place}
      aria-label="Welcome milestone rewards"
    >
      <div className={s.meta}>
        <span className={s.label}>Welcome milestones</span>
        <span className={s.progressText}>
          {milestones.qualifyingGames}/15 games ·{" "}
          {milestones.totalEarnedCoins.toLocaleString()}/
          {milestones.totalPossibleCoins.toLocaleString()} coins
        </span>
      </div>

      <ol className={s.steps}>
        {milestones.steps.map((step) => {
          const isNext = nextUnclaimed?.gamesRequired === step.gamesRequired;
          return (
            <li
              key={step.gamesRequired}
              className={s.step}
              data-claimed={step.claimed}
              data-next={isNext}
              title={`Game ${step.gamesRequired}: +${step.rewardCoins.toLocaleString()} coins`}
            >
              {step.claimed && <Check className={s.check} aria-hidden="true" />}
              <span>
                G{step.gamesRequired} · +{formatCoins(step.rewardCoins)}
              </span>
            </li>
          );
        })}
      </ol>
    </section>
  );
}
