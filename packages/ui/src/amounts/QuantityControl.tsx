import { Minus, Plus, Trash2 } from "../icons";
import { useEffect, useRef } from "react";
import { useHoldRepeat, type HoldRepeatModifiers } from "./useHoldRepeat";
import * as s from "./amounts.css";

export type QuantityControlSize = "xs" | "sm" | "md" | "lg";

interface QuantityEdit {
  draft: string;
  onChange: (text: string) => void;
  onCommit?: () => void;
  onCancel?: () => void;
  error?: string;
  descriptionId?: string;
  inputMode?: "numeric" | "text" | "decimal";
}

export interface QuantityControlProps {
  /** Accessible label for the stepper group (e.g. "Lightning Bolt copies"). */
  label: string;
  /** Optional visible label rendered to the left of the pill (e.g. "Quantity"). */
  displayLabel?: string;
  /** Current quantity value (supports numbers, formatted strings, and rules BigInt strings). */
  value: number | string;
  /** Invoked on decrement (receives optional Shift/Ctrl/Meta modifiers). */
  onDecrease: (modifiers?: HoldRepeatModifiers) => void;
  /** Invoked on increment (receives optional Shift/Ctrl/Meta modifiers). */
  onIncrease: (modifiers?: HoldRepeatModifiers) => void;
  canDecrease: boolean;
  canIncrease: boolean;
  disabled?: boolean;
  /** Render a Trash2 icon on the decrease button when stepping down removes the item. */
  removeOnDecrease?: boolean;
  /** Unified pill sizing scale. Defaults to `"md"`. */
  size?: QuantityControlSize;
  /** Surface styling: `"subtle"` for dialogs/lists (default) or `"glass"` for floating tabletop overlays. */
  surface?: "subtle" | "glass";
  /** Optional "Max" pill button rendered to the right. */
  showMax?: boolean;
  canMax?: boolean;
  onMax?: () => void;
  /** Stop pointer/click propagation (useful when nested inside clickable rows or cards). */
  stopPropagation?: boolean;
  /** Accessible override for decrease/increase buttons. */
  decreaseLabel?: string;
  increaseLabel?: string;
  /** Optional direct numeric input inside the pill. */
  edit?: QuantityEdit;
}

/**
 * Canonical Spellwake rounded pill quantity stepper.
 * Sole quantity control visual across match, deck/cube builders, trade, market, and lobbies.
 */
export function QuantityControl({
  label,
  displayLabel,
  value,
  onDecrease,
  onIncrease,
  canDecrease,
  canIncrease,
  disabled = false,
  removeOnDecrease = false,
  size = "md",
  surface = "subtle",
  showMax = false,
  canMax = false,
  onMax,
  stopPropagation = false,
  decreaseLabel,
  increaseLabel,
  edit,
}: QuantityControlProps) {
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    input.current?.setCustomValidity(edit?.error ?? "");
  }, [edit?.error]);

  const DecreaseIcon = removeOnDecrease ? Trash2 : Minus;
  const decreaseHold = useHoldRepeat({
    onStep: onDecrease,
    disabled: disabled || !canDecrease,
    repeat: !removeOnDecrease,
    stopPropagation,
  });
  const increaseHold = useHoldRepeat({
    onStep: onIncrease,
    disabled: disabled || !canIncrease,
    stopPropagation,
  });

  const decLabel =
    decreaseLabel ?? `${removeOnDecrease ? "Remove" : "Decrease"} ${label}`;
  const incLabel = increaseLabel ?? `Increase ${label}`;
  const btnClass = `${s.pillBtn} ${s.pillBtnSize[size]}`;
  const glyphClass = s.glyphSize[size];
  const valClass = `${s.pillValue} ${s.pillValueSize[size]}`;

  const pillNode = (
    <div
      className={[
        s.pill,
        s.pillSize[size],
        surface === "glass" ? s.pillGlass : "",
      ]
        .filter(Boolean)
        .join(" ")}
      role={displayLabel || showMax ? undefined : "group"}
      aria-label={displayLabel || showMax ? undefined : label}
      onClick={stopPropagation ? (e) => e.stopPropagation() : undefined}
    >
      <button
        className={btnClass}
        type="button"
        aria-label={decLabel}
        disabled={disabled || !canDecrease}
        {...decreaseHold}
      >
        <DecreaseIcon aria-hidden="true" className={glyphClass} strokeWidth={1.6} />
      </button>
      {edit ? (
        <input
          ref={input}
          className={`${valClass} ${s.pillInput}`}
          aria-label={label}
          aria-invalid={edit.error ? true : undefined}
          aria-describedby={edit.descriptionId}
          disabled={disabled}
          type="text"
          inputMode={edit.inputMode ?? "numeric"}
          value={edit.draft}
          onChange={(e) => edit.onChange(e.currentTarget.value)}
          onBlur={edit.onCommit}
          onClick={stopPropagation ? (e) => e.stopPropagation() : undefined}
          onKeyDown={(e) => {
            if (e.key === "Escape" && edit.onCancel) {
              e.preventDefault();
              edit.onCancel();
              return;
            }
            if (e.key === "Enter" && !e.nativeEvent.isComposing) {
              e.preventDefault();
              e.currentTarget.blur();
            }
          }}
        />
      ) : (
        <span className={valClass}>{value}</span>
      )}
      <button
        className={btnClass}
        type="button"
        aria-label={incLabel}
        disabled={disabled || !canIncrease}
        {...increaseHold}
      >
        <Plus aria-hidden="true" className={glyphClass} strokeWidth={1.6} />
      </button>
    </div>
  );

  if (!displayLabel && !showMax) {
    return pillNode;
  }

  return (
    <div
      className={displayLabel ? s.stepperLine : s.stepperSolo}
      role="group"
      aria-label={label}
    >
      {displayLabel && <span className={s.stepperLabel}>{displayLabel}</span>}
      {displayLabel && showMax && onMax ? (
        <div className={s.stepperSolo}>
          {pillNode}
          <button
            type="button"
            className={`${s.pillMax} ${s.pillMaxSize[size]}`}
            disabled={disabled || !canMax}
            onClick={onMax}
          >
            Max
          </button>
        </div>
      ) : (
        <>
          {pillNode}
          {showMax && onMax && (
            <button
              type="button"
              className={`${s.pillMax} ${s.pillMaxSize[size]}`}
              disabled={disabled || !canMax}
              onClick={onMax}
            >
              Max
            </button>
          )}
        </>
      )}
    </div>
  );
}
