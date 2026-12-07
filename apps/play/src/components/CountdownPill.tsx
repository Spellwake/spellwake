import type { ReactElement } from "react";
import NumberFlow, { NumberFlowGroup } from "@number-flow/react";
import * as s from "./countdown-pill.css";

export interface CountdownPillProps {
  /** Leading muted label (e.g. `"Expires in"`, `"Refreshes in"`, `"Opens in"`). */
  label: string;
  /** Target UTC epoch timestamp in milliseconds. */
  targetMs: number;
  /** Current UTC epoch timestamp in milliseconds. */
  nowMs: number;
  className?: string | undefined;
}

/**
 * Shared rolling `NumberFlow` countdown pill used across League surfaces
 * (Milestones, Season, and Events).
 */
export function CountdownPill({
  label,
  targetMs,
  nowMs,
  className,
}: CountdownPillProps): ReactElement {
  const remainingSec = Math.max(0, Math.floor((targetMs - nowMs) / 1000));
  const days = Math.floor(remainingSec / 86400);
  const hours = Math.floor((remainingSec % 86400) / 3600);
  const minutes = Math.floor((remainingSec % 3600) / 60);
  const seconds = remainingSec % 60;

  return (
    <div className={className ? `${s.pill} ${className}` : s.pill}>
      <span className={s.label}>{label}</span>
      <NumberFlowGroup>
        <span className={s.numbers}>
          {days > 0 ? (
            <>
              <NumberFlow value={days} suffix="d" />
              <span>:</span>
              <NumberFlow
                value={hours}
                format={{ minimumIntegerDigits: 2 }}
                suffix="h"
              />
              <span>:</span>
              <NumberFlow
                value={minutes}
                format={{ minimumIntegerDigits: 2 }}
                suffix="m"
              />
            </>
          ) : (
            <>
              <NumberFlow
                value={hours}
                format={{ minimumIntegerDigits: 2 }}
                suffix="h"
              />
              <span>:</span>
              <NumberFlow
                value={minutes}
                format={{ minimumIntegerDigits: 2 }}
                suffix="m"
              />
              <span>:</span>
              <NumberFlow
                value={seconds}
                format={{ minimumIntegerDigits: 2 }}
                suffix="s"
              />
            </>
          )}
        </span>
      </NumberFlowGroup>
    </div>
  );
}
