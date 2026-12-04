import { AmountDigits } from "./AmountDigits";
import * as s from "./amounts.css";

export type CoinAmountProps = {
  amount: number | null;
  iconSrc: string;
  /** Optional unit suffix rendered on the baseline beside the amount (e.g. `"/ ea"`). */
  unit?: string | undefined;
  unavailableLabel?: string;
};
/** Render the supplied whole-coin amount immediately, or an accessible unavailable state. */
export function CoinAmount({
  amount,
  iconSrc,
  unit,
  unavailableLabel = "Coin amount unavailable",
}: CoinAmountProps) {
  const known = amount !== null && Number.isSafeInteger(amount) && amount >= 0;
  const formatted = known ? amount.toLocaleString() : "–";
  const unitLabel = unit === "/ ea" ? "each" : unit;
  return (
    <span className={s.coin}>
      {known && <img src={iconSrc} alt="" className={s.icon} />}
      <span className={s.coinText} aria-hidden="true">
        <span className={s.coinValue}>
          <AmountDigits value={formatted} />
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
