import { QuantityControl, RadioGroup, type RadioGroupProps } from "@spellwake/ui";
import * as hud from "./match-hud.css";
import type { PlayerTarget } from "@spellwake/application-contracts";
import type { CardMark, SeatMark } from "./combat";
import { RulesText } from "./DecisionStage";
import * as s from "./match.css";

export const anchorOf = (target: PlayerTarget): string =>
  target.kind === "seat"
    ? `seat:${target.seatId}`
    : target.kind === "stack"
      ? `stack:${target.handle}`
      : `card:${target.handle}`;

export function CastPrice({ cost }: { cost: string }) {
  return (
    <span className={hud.castPrice} aria-live="polite">
      <RulesText text={cost} />
    </span>
  );
}

export function CastAllocation({ assigned, total, cost }: {
  assigned: number;
  total: number;
  cost: string;
}) {
  return (
    <div className={hud.castControl}>
      <span role="status">Divide {assigned}/{total}</span>
      {cost && <CastPrice cost={cost} />}
    </div>
  );
}

/** Short, mutually exclusive choices occupy the same row as the X stepper.
 * Choosing a segment only edits the draft. The rail owns commitment. */
export function CastOptions<Value extends string>({
  cost, ...props
}: Pick<RadioGroupProps<Value>, "options" | "label" | "value" | "onValueChange" | "disabled"> & {
  cost?: string;
}) {
  return (
    <div className={hud.castControl}>
      <RadioGroup {...props} treatment="segmented" />
      {cost && <CastPrice cost={cost} />}
    </div>
  );
}

/** The caller supplies legal neighbours, which need not be consecutive. */
export function CastAmount({ label, value, cost, less, more, onStep }: {
  label: string;
  value: number;
  cost: string;
  less: boolean;
  more: boolean;
  onStep: (by: -1 | 1) => void;
}) {
  return (
    <div className={hud.castControl}>
      <span>{label}</span>
      <QuantityControl
        label={label === "X" ? "Value of X" : label}
        treatment="joined"
        value={value}
        canDecrease={less}
        canIncrease={more}
        onDecrease={() => onStep(-1)}
        onIncrease={() => onStep(1)}
      />
      {cost && <CastPrice cost={cost} />}
    </div>
  );
}

export function CastTotal({ cost }: { cost: string }) {
  return (
    <div className={s.decisionRow} style={{ justifyContent: "space-between" }}>
      <span>Total cost</span>
      <span>
        <RulesText text={cost} />
      </span>
    </div>
  );
}

/** Highlight the source, legal targets and automatic taps in that order of priority. */
export function castMarks(
  source: string,
  locked: readonly PlayerTarget[],
  offered: readonly PlayerTarget[],
  taps: readonly string[],
) {
  const marks = new Map<string, CardMark>([[source, "gold"]]);
  const seatMarks = new Map<string, SeatMark>();
  for (const target of locked) {
    if (target.kind === "object") marks.set(target.handle, "linked");
    if (target.kind === "seat") seatMarks.set(target.seatId, "marked");
  }
  for (const target of offered) {
    if (target.kind === "object" && !marks.has(target.handle))
      marks.set(target.handle, "teal");
    if (target.kind === "seat") seatMarks.set(target.seatId, "target");
  }
  for (const handle of taps) if (!marks.has(handle)) marks.set(handle, "gold");
  return { marks, seatMarks };
}
