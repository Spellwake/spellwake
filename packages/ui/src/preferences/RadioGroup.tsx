import { useId, type ReactNode } from "react";
import { motion, useReducedMotion } from "motion/react";
import { hidden } from "../controls.css";
import * as s from "./preferences.css";

export interface RadioOption<Value extends string = string> {
  value: Value;
  label: string;
  decoration?: ReactNode;
  /** Optional rich face for a chip or segment. The label still names the native input. */
  chipContent?: ReactNode;
  /** Decorative leading icon in a segmented control. */
  icon?: ReactNode;
  disabled?: boolean;
}
export interface RadioGroupProps<Value extends string = string> {
  label: string;
  value: Value;
  options: readonly RadioOption<Value>[];
  onValueChange: (value: Value) => void;
  name?: string;
  treatment?: "rows" | "chips" | "segmented";
  /** Compact segments fit their labels. Regular segments share the available width. */
  segmentSize?: "regular" | "compact";
  disabled?: boolean;
}

const treatments = {
  rows: { group: s.options, option: s.optionLabel, input: s.radio },
  chips: { group: s.chips, option: s.chipLabel, input: hidden },
  segmented: {
    group: s.segmentTrack,
    option: s.segmentOption,
    input: s.segmentInput,
  },
};

/** One choice among the supplied options. The caller owns eligibility and saving. */
export function RadioGroup<const Value extends string>({
  label,
  value,
  options,
  onValueChange,
  name,
  treatment = "rows",
  segmentSize = "regular",
  disabled,
}: RadioGroupProps<Value>) {
  const uniqueName = useId();
  const reducedMotion = useReducedMotion();
  const styles = treatments[treatment];
  const chips = treatment === "chips";
  const segmented = treatment === "segmented";
  return (
    <fieldset
      className={styles.group}
      data-size={segmented ? segmentSize : undefined}
      role={segmented ? "radiogroup" : undefined}
      disabled={disabled}
    >
      <legend className={hidden}>{label}</legend>
      {options.map((option) => (
        <label className={styles.option} key={option.value}>
          <input
            type="radio"
            aria-label={chips || segmented ? option.label : undefined}
            className={styles.input}
            name={name ?? uniqueName}
            value={option.value}
            checked={value === option.value}
            disabled={option.disabled}
            onChange={() => onValueChange(option.value)}
          />
          {segmented ? (
            <>
              {value === option.value && (
                <motion.span
                  aria-hidden="true"
                  className={s.segmentPlate}
                  layoutId={`segment-${uniqueName}`}
                  transition={
                    reducedMotion
                      ? { duration: 0 }
                      : { type: "spring", stiffness: 480, damping: 36 }
                  }
                />
              )}
              <span aria-hidden="true" className={s.segmentContent}>
                {option.icon}
                <span data-segment-label="">{option.chipContent ?? option.label}</span>
              </span>
            </>
          ) : chips ? (
            <span className={s.chip} aria-hidden>
              {option.chipContent ?? option.label}
            </span>
          ) : (
            <span>
              {option.label}
              {option.decoration && (
                <span aria-hidden="true"> {option.decoration}</span>
              )}
            </span>
          )}
        </label>
      ))}
    </fieldset>
  );
}
