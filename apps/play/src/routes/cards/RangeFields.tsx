import { useEffect, useId, useState } from "react";
import { TextField } from "@spellwake/ui";
import * as s from "./cards.css";

type Bound = number | null;

export function RangeFields({
  minimum,
  maximum,
  parse,
  onChange,
}: {
  minimum: Bound;
  maximum: Bound;
  parse: (text: string) => Bound | "invalid";
  onChange: (low: Bound, high: Bound) => void;
}) {
  const errorId = useId();
  const [min, setMin] = useState(minimum?.toString() ?? "");
  const [max, setMax] = useState(maximum?.toString() ?? "");

  // Removing a filter chip also clears the draft.
  useEffect(() => {
    if (minimum === null && maximum === null) {
      setMin("");
      setMax("");
    }
  }, [minimum, maximum]);

  const low = parse(min);
  const high = parse(max);
  const error =
    low === "invalid" || high === "invalid"
      ? "Enter a whole number."
      : low !== null && high !== null && high < low
        ? "Maximum must be at least minimum."
        : null;

  function apply(nextLow: string, nextHigh: string) {
    const a = parse(nextLow);
    const b = parse(nextHigh);
    if (a === "invalid" || b === "invalid") return;
    if (a !== null && b !== null && b < a) return;
    onChange(a, b);
  }

  const common = {
    placeholder: "Any",
    format: "integer",
    min: 0,
    maxDigits: 7,
    treatment: "compact-form",
    ...(error ? { "aria-invalid": true, "aria-describedby": errorId } : {}),
  } as const;

  return (
    <>
      <div className={s.range}>
        <TextField
          {...common}
          label="Min"
          value={min}
          onValueChange={(value) => {
            setMin(value);
            apply(value, max);
          }}
        />
        <TextField
          {...common}
          label="Max"
          value={max}
          onValueChange={(value) => {
            setMax(value);
            apply(min, value);
          }}
        />
      </div>
      {error && (
        <p id={errorId} className={s.rangeError} role="status">
          {error}
        </p>
      )}
    </>
  );
}
