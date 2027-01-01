import { useRef } from "react";
import { QuantityControl, type QuantityControlSize } from "./QuantityControl";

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
  /** Unified pill sizing scale. Defaults to `"lg"` (matching dialog & market pills). */
  size?: QuantityControlSize;
  /** Render Trash2 icon when stepping down removes the item. */
  removeOnDecrease?: boolean;
  /** Accessible label for the decrease button. */
  decreaseLabel?: string;
  /** Accessible label for the increase button. */
  increaseLabel?: string;
  /** Called with the next clamped value. */
  onChange: (next: number) => void;
}

/**
 * Thin bounded whole-number adapter over the canonical `QuantityControl` pill stepper.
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
  size = "lg",
  removeOnDecrease = false,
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

  const noun = label ? label.toLowerCase() : "quantity";
  const groupLabel = ariaLabel ?? `Select ${noun}`;

  return (
    <QuantityControl
      label={groupLabel}
      {...(label ? { displayLabel: label } : {})}
      value={value.toLocaleString()}
      size={size}
      disabled={disabled}
      canDecrease={canDecrease}
      canIncrease={canIncrease}
      removeOnDecrease={removeOnDecrease}
      showMax={showMax && max !== undefined}
      canMax={canMax}
      {...(max !== undefined ? { onMax: () => onChange(max) } : {})}
      decreaseLabel={decreaseLabel ?? `Decrease ${noun}`}
      increaseLabel={increaseLabel ?? `Increase ${noun}`}
      onDecrease={() => stepBy(-step)}
      onIncrease={() => stepBy(step)}
    />
  );
}
