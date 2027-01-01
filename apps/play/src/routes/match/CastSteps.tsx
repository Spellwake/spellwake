import { QuantityControl, RadioGroup, type RadioGroupProps } from "@spellwake/ui";
import * as hud from "./match-hud.css";
import type { ManaStepUi } from "../../match/mana-allocation";
import { formatFaceUpCost } from "../../match/action-wiring";
import type { PlayerTarget } from "@spellwake/application-contracts";
import type { CardMark, SeatMark } from "./combat";
import { manaName } from "./DecisionCard";
import { RulesText } from "./DecisionStage";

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
  assigned: number | string;
  total: number | string;
  cost: string;
}) {
  return (
    <div className={hud.castControl}>
      <span role="status" style={{ overflowX: "auto", whiteSpace: "nowrap" }}>Divide {assigned}/{total}</span>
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
        size="xs"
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

export function ManaAllocation({ step, onChange, paying = false }: {
  paying?: boolean;
  step: ManaStepUi;
  onChange: (edit: string) => void;
}) {
  const { color, edit, amount, min, max, command } = step;
  const customLabel = "label" in step ? step.label : undefined;
  const count = amount ?? min;
  const colorLabel = manaName(color);
  const label = customLabel ?? ((paying ? "Spend " : "Add ") + colorLabel + " mana");
  const chosen = command && (paying && "payment" in command ? command.payment?.spend :
    !paying && "bundle" in command ? command.bundle?.spend : null);
  const price = formatFaceUpCost({ generic: "0", required: chosen ?? [{ color, amount: "1" }] });
  return (
    <div className={hud.castControl}>
      <span>{customLabel ?? (paying ? `Pay ${colorLabel}` : colorLabel)}</span>
      <QuantityControl
        label={label}
        size="xs"
        value={edit}
        edit={{ draft: edit, onChange: text => {
          if (/^[0-9]*$/.test(text) && text.length <= String(max).length)
            onChange(text.replace(/^0+(?=[0-9])/, ""));
        } }}
        canDecrease={count > min}
        canIncrease={count < max}
        onDecrease={() => onChange(String(count > max ? max : count - 1n))}
        onIncrease={() => onChange(String(count + 1n))}
      />
      <CastPrice cost={price} />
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
    if (target.kind === "seat") seatMarks.set(target.seatId, "assigned");
  }
  for (const target of offered) {
    if (target.kind === "object" && !marks.has(target.handle))
      marks.set(target.handle, "teal");
    if (target.kind === "seat" && !seatMarks.has(target.seatId))
      seatMarks.set(target.seatId, "target");
  }
  for (const handle of taps) if (!marks.has(handle)) marks.set(handle, "gold");
  return { marks, seatMarks };
}
