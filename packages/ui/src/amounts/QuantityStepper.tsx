import { useRef } from "react";
import { useHoldRepeat } from "./useHoldRepeat";
import * as s from "./amounts.css";

export interface QuantityStepperProps {
  /** Visible label on the left (e.g. "Quantity", "Shares"). Optional for solo pills. */
  label?: string;
  /** Accessible label for the stepper group. */
  ariaLabel?: string;
  /** Current whole-number value. */
  value: number;
  /** Lower bound (inclusive). Defaults to `1`. */
  min?: number;
  /** Upper bound (inclusive). Omit when unbounded. */
  max?: number | undefined;
  /** Increment per step. Defaults to `1`. */
  step?: number;
  /** Disables all buttons in the stepper. */
  disabled?: boolean;
  /** Show the "Max" button when `max` is defined. Defaults to `false`. */
  showMax?: boolean;
  /**
   * Visual treatment:
   * - `"row"`: Full-width bordered obsidian row used in Market, Supply, and Predictions inspectors.
   * - `"pill"`: Compact rounded pill used in listing and buy-order dialogs.
   */
  treatment?: "row" | "pill";
  /** Accessible label for the decrease button. */
  decreaseLabel?: string;
  /** Accessible label for the increase button. */
  increaseLabel?: string;
  /** Called with the next clamped value. */
  onChange: (next: number) => void;
}

/**
 * Standardized whole-number quantity stepper with immediate press response
 * and press-and-hold acceleration on `−` and `+`.
 */
export function QuantityStepper({
  label,
  ariaLabel,
  value,
  min = 1,
  max,
  step = 1,
  disabled = false,
  showMax = false,
  treatment = "row",
  decreaseLabel,
  increaseLabel,
  onChange,
}: QuantityStepperProps) {
  const valueRef = useRef(value);
  valueRef.current = value;

  const canDecrease = !disabled && value > min;
  const canIncrease = !disabled && (max === undefined || value < max);
  const canMax = !disabled && max !== undefined && value !== max;

  const stepBy = (delta: number) => {
    const current = valueRef.current;
    const unclamped = current + delta;
    const clamped = Math.max(
      min,
      max !== undefined ? Math.min(max, unclamped) : unclamped,
    );
    if (clamped !== current) {
      valueRef.current = clamped;
      onChange(clamped);
    }
  };

  const decreaseHold = useHoldRepeat({
    onStep: () => stepBy(-step),
    disabled: !canDecrease,
  });

  const increaseHold = useHoldRepeat({
    onStep: () => stepBy(step),
    disabled: !canIncrease,
  });

  const noun = label ? label.toLowerCase() : "quantity";
  const groupLabel = ariaLabel ?? `Select ${noun}`;
  const decLabel = decreaseLabel ?? `Decrease ${noun}`;
  const incLabel = increaseLabel ?? `Increase ${noun}`;

  if (treatment === "pill") {
    return (
      <div
        className={label ? s.stepperPillLine : s.stepperPillSolo}
        role="group"
        aria-label={groupLabel}
      >
        {label && <span className={s.stepperPillLabel}>{label}</span>}
        <div className={s.stepperPill}>
          <button
            type="button"
            className={s.stepperPillBtn}
            aria-label={decLabel}
            disabled={!canDecrease}
            {...decreaseHold}
          >
            −
          </button>
          <span className={s.stepperPillValue}>{value.toLocaleString()}</span>
          <button
            type="button"
            className={s.stepperPillBtn}
            aria-label={incLabel}
            disabled={!canIncrease}
            {...increaseHold}
          >
            +
          </button>
        </div>
        {showMax && max !== undefined && (
          <button
            type="button"
            className={s.stepperPillMax}
            disabled={!canMax}
            onClick={() => onChange(max)}
          >
            Max
          </button>
        )}
      </div>
    );
  }

  return (
    <div className={s.stepperRow} role="group" aria-label={groupLabel}>
      {label && <span className={s.stepperRowLabel}>{label}</span>}
      <div className={s.stepperRowControls}>
        <button
          type="button"
          className={s.stepperRowBtn}
          aria-label={decLabel}
          disabled={!canDecrease}
          {...decreaseHold}
        >
          −
        </button>
        <span className={s.stepperRowValue}>{value.toLocaleString()}</span>
        <button
          type="button"
          className={s.stepperRowBtn}
          aria-label={incLabel}
          disabled={!canIncrease}
          {...increaseHold}
        >
          +
        </button>
        {showMax && max !== undefined && (
          <button
            type="button"
            className={s.stepperRowMax}
            disabled={!canMax}
            onClick={() => onChange(max)}
          >
            Max
          </button>
        )}
      </div>
    </div>
  );
}
