import type { ReactNode } from "react";
import { AmountDigits } from "./AmountDigits";
import * as s from "./amounts.css";

export type CoinAmountTone = "gold" | "primary" | "muted" | "inverse";

export type CoinAmountProps = {
  amount: number | null;
  iconSrc: string;
  /** Semantic ink tone: gold (default: balances/prices/rewards/yields), primary/muted (costs/meta), inverse (ivory buttons). */
  tone?: CoinAmountTone | undefined;
  /** Optional unit suffix rendered on the baseline beside the amount (e.g. `"/ ea"`). */
  unit?: string | undefined;
  unavailableLabel?: string;
  /** Optional custom digit renderer (e.g. `@number-flow/react`) for animated balances. */
  renderDigits?: ((amount: number) => ReactNode) | undefined;
  className?: string | undefined;
};
/** Render the supplied whole-coin amount immediately, or an accessible unavailable state. */
export function CoinAmount({
  amount,
  iconSrc,
  tone = "gold",
  unit,
  unavailableLabel = "Coin amount unavailable",
  renderDigits,
  className,
}: CoinAmountProps) {
  const known = amount !== null && Number.isSafeInteger(amount) && amount >= 0;
  const formatted = known ? amount.toLocaleString() : "–";
  const unitLabel = unit === "/ ea" ? "each" : unit;
  return (
    <span
      className={className ? `${s.coin} ${className}` : s.coin}
      data-tone={tone}
    >
      {known && <img src={iconSrc} alt="" className={s.icon} />}
      <span className={s.coinText} aria-hidden="true">
        <span className={s.coinValue}>
          {known && renderDigits ? (
            renderDigits(amount)
          ) : (
            <AmountDigits value={formatted} />
          )}
        </span>
        {known && unit && <span className={s.coinUnit}>{unit}</span>}
      </span>
      <span className={s.srOnly}>
        {known
          ? `${formatted} Spellwake ${amount === 1 ? "coin" : "coins"}${unitLabel ? ` ${unitLabel}` : ""}`
          : unavailableLabel}
      </span>
    </span>
  );
}
