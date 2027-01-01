export type TextFieldFormat = "integer" | "decimal" | "code";

export interface FormatInputOptions {
  format?: TextFieldFormat | undefined;
  /**
   * Pattern mask where:
   * - `#` = digit (0-9)
   * - `H` = uppercase hex digit (0-9, A-F)
   * - `A` = uppercase ASCII letter (A-Z)
   * - `a` = lowercase ASCII letter (a-z)
   * - `X` = uppercase alphanumeric (0-9, A-Z)
   * Any other character is treated as a literal separator inserted automatically.
   */
  mask?: string | undefined;
  /** Allow a leading minus sign for `"integer"` or `"decimal"` formats. */
  allowNegative?: boolean | undefined;
  /** Maximum number of integer digits allowed for `"integer"` / `"decimal"`. */
  maxDigits?: number | undefined;
  /** Maximum number of fractional digits allowed for `"decimal"` (default unlimited). */
  maxDecimals?: number | undefined;
  /** Custom single-character allowlist filter applied when `format` and `mask` are absent. */
  allowedChar?: RegExp | undefined;
}

const MASK_SLOTS: Record<string, (ch: string) => string | null> = {
  "#": (ch) => (ch >= "0" && ch <= "9" ? ch : null),
  H: (ch) => {
    const up = ch.toUpperCase();
    return /^[0-9A-F]$/.test(up) ? up : null;
  },
  A: (ch) => {
    const up = ch.toUpperCase();
    return /^[A-Z]$/.test(up) ? up : null;
  },
  a: (ch) => {
    const low = ch.toLowerCase();
    return /^[a-z]$/.test(low) ? low : null;
  },
  X: (ch) => {
    const up = ch.toUpperCase();
    return /^[0-9A-Z]$/.test(up) ? up : null;
  },
};

export function isMaskSlot(ch: string): boolean {
  return Object.prototype.hasOwnProperty.call(MASK_SLOTS, ch);
}

/** True when a mask only accepts numeric digits (`#`) plus literal separators. */
export function isNumericOnlyMask(mask: string): boolean {
  let hasSlot = false;
  for (const ch of mask) {
    if (isMaskSlot(ch)) {
      if (ch !== "#") return false;
      hasSlot = true;
    }
  }
  return hasSlot;
}

/**
 * Apply a pattern mask to raw user input (typing, pasting, or backspacing).
 * Literal separators are auto-inserted once the preceding slot is filled and
 * gracefully dropped when deleting across a separator boundary.
 */
export function applyInputMask(
  raw: string,
  mask: string,
  previous = "",
): string {
  const deleting = raw.length < previous.length;
  const out: string[] = [];
  let ri = 0;
  let mi = 0;

  while (mi < mask.length && ri < raw.length) {
    const m = mask[mi]!;
    const matcher = MASK_SLOTS[m];
    if (!matcher) {
      if (raw[ri] === m) {
        out.push(m);
        ri += 1;
        mi += 1;
      } else {
        out.push(m);
        mi += 1;
      }
      continue;
    }

    const accepted = matcher(raw[ri]!);
    if (accepted !== null) {
      out.push(accepted);
      mi += 1;
    }
    ri += 1;
  }

  // Strip trailing dangling literal separators when the user backspaces,
  // or if no slot follows what was entered.
  while (out.length > 0 && !isMaskSlot(mask[out.length - 1]!)) {
    out.pop();
  }

  // When typing forward and the next mask position is a literal, keep the
  // cursor cleanly ready unless we are deleting.
  if (!deleting && out.length > 0) {
    let next = out.length;
    let hasMoreSlots = false;
    for (let k = next; k < mask.length; k++) {
      if (isMaskSlot(mask[k]!)) {
        hasMoreSlots = true;
        break;
      }
    }
    if (hasMoreSlots) {
      // Only auto-append a literal separator if the user typed the literal explicitly
      // or once they enter the next slot character; keep the displayed string clean.
      while (
        next < mask.length &&
        !isMaskSlot(mask[next]!) &&
        raw.endsWith(mask[next]!)
      ) {
        out.push(mask[next]!);
        next += 1;
      }
    }
  }

  return out.join("");
}

/** Sanitize and format input text according to `format`, `mask`, and length constraints. */
export function formatTextFieldValue(
  raw: string,
  options: FormatInputOptions,
  previous = "",
): string {
  if (options.mask) {
    return applyInputMask(raw, options.mask, previous);
  }

  if (options.format === "integer") {
    let negative = false;
    let digits = "";
    for (let i = 0; i < raw.length; i++) {
      const ch = raw[i]!;
      if (ch === "-" && options.allowNegative && digits.length === 0 && !negative) {
        negative = true;
      } else if (ch >= "0" && ch <= "9") {
        digits += ch;
      }
    }
    if (options.maxDigits !== undefined && digits.length > options.maxDigits) {
      digits = digits.slice(0, options.maxDigits);
    }
    return (negative ? "-" : "") + digits;
  }

  if (options.format === "decimal") {
    let negative = false;
    let intPart = "";
    let fracPart = "";
    let hasDot = false;
    for (let i = 0; i < raw.length; i++) {
      const ch = raw[i]!;
      if (
        ch === "-" &&
        options.allowNegative &&
        intPart.length === 0 &&
        !hasDot &&
        !negative
      ) {
        negative = true;
      } else if (ch === "." && !hasDot) {
        hasDot = true;
      } else if (ch >= "0" && ch <= "9") {
        if (hasDot) {
          fracPart += ch;
        } else {
          intPart += ch;
        }
      }
    }
    if (options.maxDigits !== undefined && intPart.length > options.maxDigits) {
      intPart = intPart.slice(0, options.maxDigits);
    }
    if (
      options.maxDecimals !== undefined &&
      fracPart.length > options.maxDecimals
    ) {
      fracPart = fracPart.slice(0, options.maxDecimals);
    }
    return (negative ? "-" : "") + intPart + (hasDot ? "." + fracPart : "");
  }

  if (options.format === "code") {
    return raw
      .toUpperCase()
      .replace(/[^0-9A-Z-]/g, "");
  }

  if (options.allowedChar) {
    let filtered = "";
    for (const ch of raw) {
      if (options.allowedChar.test(ch)) filtered += ch;
    }
    return filtered;
  }

  return raw;
}

/** Step a formatted numeric string up or down by `delta`, respecting `min`, `max`, and precision. */
export function stepNumericValue(
  current: string,
  delta: number,
  options: {
    format: "integer" | "decimal";
    min?: number | undefined;
    max?: number | undefined;
    maxDecimals?: number | undefined;
    allowNegative?: boolean | undefined;
  },
): string {
  const parsed = Number(current);
  const base = current.trim() === "" || !Number.isFinite(parsed) ? 0 : parsed;
  let next = base + delta;
  const floor = options.min ?? (options.allowNegative ? -Infinity : 0);
  const ceil = options.max ?? Infinity;
  next = Math.min(ceil, Math.max(floor, next));
  if (options.format === "integer") {
    return String(Math.round(next));
  }
  const decimals = options.maxDecimals ?? 2;
  const factor = 10 ** decimals;
  const rounded = Math.round(next * factor) / factor;
  return Number.isInteger(rounded) ? String(rounded) : rounded.toFixed(decimals).replace(/0+$/, "").replace(/\.$/, "");
}
