import {
  useEffect,
  useId,
  useRef,
  type InputHTMLAttributes,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { Search, X } from "../icons";
import * as s from "../controls.css";
import { designPixels } from "../design-pixels";
import {
  formatTextFieldValue,
  isNumericOnlyMask,
  stepNumericValue,
  type TextFieldFormat,
} from "./input-format";

export type { TextFieldFormat };

export interface TextFieldProps extends Omit<
  InputHTMLAttributes<HTMLInputElement>,
  "value" | "onChange" | "defaultValue" | "type" | "size" | "children" | "min" | "max" | "step"
> {
  label: string;
  value: string;
  onValueChange: (value: string) => void;
  type?: "text" | "search" | "url" | "email" | "password" | "number";
  /** Structured input constraint & keyboard preset (`"integer"`, `"decimal"`, `"code"`). */
  format?: TextFieldFormat | undefined;
  /** Pattern mask (`#` digit, `H` hex, `A`/`a` letter, `X` alphanumeric, other chars auto-inserted). */
  mask?: string | undefined;
  /** Allow leading minus sign when `format` is `"integer"` or `"decimal"`. */
  allowNegative?: boolean | undefined;
  /** Maximum integer digits allowed for `"integer"` or `"decimal"`. */
  maxDigits?: number | undefined;
  /** Maximum fractional digits allowed for `"decimal"`. */
  maxDecimals?: number | undefined;
  /** Custom single-character allowlist when `format` and `mask` are omitted. */
  allowedChar?: RegExp | undefined;
  /** Lower bound used for ArrowDown stepping on numeric formats. */
  min?: number | undefined;
  /** Upper bound used for ArrowUp stepping on numeric formats. */
  max?: number | undefined;
  /** Increment used for ArrowUp / ArrowDown stepping (Shift multiplies by 10). */
  step?: number | undefined;
  hideLabel?: boolean;
  treatment?: "default" | "header" | "compact-form" | "toolbar";
  leading?: ReactNode;
  trailing?: ReactNode;
  hint?: string;
  error?: string;
}

export function TextField({
  id,
  label,
  value,
  onValueChange,
  type = "text",
  format,
  mask,
  allowNegative,
  maxDigits,
  maxDecimals,
  allowedChar,
  min,
  max,
  step,
  hideLabel = false,
  treatment = "default",
  leading,
  trailing,
  hint,
  error,
  readOnly,
  disabled,
  className,
  style,
  inputMode,
  enterKeyHint,
  autoCapitalize,
  autoCorrect,
  spellCheck,
  pattern,
  maxLength,
  onKeyDown,
  "aria-describedby": describedBy,
  ...props
}: TextFieldProps) {
  const generated = useId();
  const inputId = id ?? generated;
  const description = error || hint;
  const descriptions = [describedBy, description && inputId + "-description"]
    .filter(Boolean)
    .join(" ");
  const input = useRef<HTMLInputElement>(null);
  const search = type === "search";
  const isNumericFormat = format === "integer" || format === "decimal";

  // Resolve appropriate virtual keyboard & text-entry defaults for mobile and assistive tech.
  const resolvedInputMode =
    inputMode ??
    (mask && isNumericOnlyMask(mask)
      ? "numeric"
      : format === "integer"
        ? "numeric"
        : format === "decimal"
          ? "decimal"
          : type === "email"
            ? "email"
            : type === "url"
              ? "url"
              : search
                ? "search"
                : undefined);

  const resolvedPattern =
    pattern ??
    (format === "integer" && !allowNegative ? "[0-9]*" : undefined);

  const resolvedEnterKeyHint =
    enterKeyHint ?? (search ? "search" : undefined);

  const resolvedAutoCapitalize =
    autoCapitalize ??
    (format === "code" || mask
      ? "characters"
      : isNumericFormat || search || type === "email" || type === "url"
        ? "none"
        : undefined);

  const resolvedAutoCorrect =
    autoCorrect ??
    (format || mask || search || type === "email" || type === "url"
      ? "off"
      : undefined);

  const resolvedSpellCheck =
    spellCheck ??
    (format || mask || type === "email" || type === "url" ? false : undefined);

  const resolvedMaxLength = maxLength ?? (mask ? mask.length : undefined);

  const wantsAutoFocus =
    Boolean(props.autoFocus) ||
    (props as Record<string, unknown>)["data-autofocus"] !== undefined;
  useEffect(() => {
    if (!wantsAutoFocus || disabled) return;
    const raf = window.requestAnimationFrame(() => {
      input.current?.focus({ preventScroll: true });
    });
    return () => window.cancelAnimationFrame(raf);
  }, [wantsAutoFocus, disabled]);

  const handleChange = (raw: string) => {
    const next =
      format || mask || allowedChar
        ? formatTextFieldValue(
            raw,
            { format, mask, allowNegative, maxDigits, maxDecimals, allowedChar },
            value,
          )
        : raw;
    if (next !== value) {
      onValueChange(next);
    }
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (
      isNumericFormat &&
      !readOnly &&
      !disabled &&
      (event.key === "ArrowUp" || event.key === "ArrowDown")
    ) {
      event.preventDefault();
      const baseStep = step ?? (format === "decimal" ? 1 : 1);
      const delta =
        (event.key === "ArrowUp" ? 1 : -1) *
        baseStep *
        (event.shiftKey ? 10 : 1);
      const next = stepNumericValue(value, delta, {
        format,
        min,
        max,
        maxDecimals,
        allowNegative,
      });
      if (next !== value) onValueChange(next);
    } else if (
      search &&
      event.key === "Escape" &&
      value &&
      !readOnly &&
      !disabled
    ) {
      event.preventDefault();
      event.stopPropagation();
      onValueChange("");
    }
    onKeyDown?.(event);
  };

  return (
    <div className={[s.field, className].filter(Boolean).join(" ")} style={style}>
      <label className={hideLabel ? s.hidden : s.label} htmlFor={inputId}>
        {label}
      </label>
      <div
        className={[
          s.frame,
          search && s.searchFrame,
          treatment === "header" && s.headerFrame,
          treatment === "compact-form" && s.compactField,
          treatment === "toolbar" && s.toolbarFrame,
        ]
          .filter(Boolean)
          .join(" ")}
        data-disabled={disabled}
      >
        {search && (
          <span className={s.icon} aria-hidden="true">
            <Search />
          </span>
        )}
        {leading}
        <input
          {...props}
          id={inputId}
          type={isNumericFormat ? "text" : type}
          ref={input}
          className={s.input}
          value={value}
          disabled={disabled}
          readOnly={readOnly}
          inputMode={resolvedInputMode}
          enterKeyHint={resolvedEnterKeyHint}
          autoCapitalize={resolvedAutoCapitalize}
          autoCorrect={resolvedAutoCorrect}
          spellCheck={resolvedSpellCheck}
          pattern={resolvedPattern}
          maxLength={resolvedMaxLength}
          aria-invalid={error ? true : props["aria-invalid"]}
          aria-describedby={descriptions || undefined}
          onKeyDown={handleKeyDown}
          onChange={(event) => handleChange(event.currentTarget.value)}
        />
        {search && value && !readOnly && !disabled && (
          <button
            type="button"
            className={s.clear}
            aria-label={`Clear ${label.toLowerCase()}`}
            onClick={() => {
              onValueChange("");
              input.current?.focus();
            }}
          >
            <X size={designPixels(25)} aria-hidden="true" />
          </button>
        )}
        {trailing}
      </div>
      {description && (
        <span
          id={inputId + "-description"}
          className={[s.hint, error && s.errorText].filter(Boolean).join(" ")}
          role={error ? "alert" : undefined}
          aria-live={error ? "polite" : undefined}
        >
          {description}
        </span>
      )}
    </div>
  );
}
