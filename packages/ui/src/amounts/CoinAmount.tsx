import { AmountDigits } from "./AmountDigits";
import * as s from "./amounts.css";

export interface CoinAmountProps {
  amount: number | null;
  iconSrc: string;
  unavailableLabel?: string;
}
/** Render the supplied whole-coin amount immediately, or an accessible unavailable state. */
export function CoinAmount({
  amount,
  iconSrc,
  unavailableLabel = "Coin amount unavailable",
}: CoinAmountProps) {
  const known = amount !== null && Number.isSafeInteger(amount) && amount >= 0;
  const formatted = known ? amount.toLocaleString() : "–";
  return (
    <span className={s.coin}>
      {known && <img src={iconSrc} alt="" className={s.icon} />}
      <span className={s.coinValue} aria-hidden="true">
        <AmountDigits value={formatted} />
      </span>
      <span className={s.srOnly}>
        {known
          ? `${formatted} Spellwake ${amount === 1 ? "coin" : "coins"}`
          : unavailableLabel}
      </span>
    </span>
  );
}
