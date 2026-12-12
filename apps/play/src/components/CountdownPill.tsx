import { useEffect, useState, type ReactElement } from "react";
import NumberFlow, { NumberFlowGroup } from "@number-flow/react";
import * as s from "./countdown-pill.css";

export interface CountdownPillProps {
  /** Leading muted label (e.g. `"Expires in"`, `"Refreshes in"`, `"Opens in"`). */
  label: string;
  /** Target UTC epoch timestamp in milliseconds. */
  targetMs: number;
  /**
   * Optional externally supplied current UTC epoch timestamp in milliseconds.
   * When omitted, the pill ticks internally so parent screens never re-render.
   */
  nowMs?: number | undefined;
  className?: string | undefined;
  /** Render a compact clock when the remaining time is under an hour. */
  compactClock?: boolean;
}

/**
 * Shared rolling `NumberFlow` countdown pill used across League surfaces
 * (Milestones, Season, and Events).
 */
export function CountdownPill({
  label,
  targetMs,
  nowMs: externalNowMs,
  className,
  compactClock = false,
}: CountdownPillProps): ReactElement {
  const [internalNowMs, setInternalNowMs] = useState(() => Date.now());
  const isExternal = externalNowMs !== undefined;
  const nowMs = externalNowMs ?? internalNowMs;
  const remainingSec = Math.max(0, Math.floor((targetMs - nowMs) / 1000));
  const days = Math.floor(remainingSec / 86400);

  useEffect(() => {
    if (isExternal) return;
    let timerId: number | null = null;
    const scheduleNext = () => {
      const now = Date.now();
      const remMs = targetMs - now;
      if (remMs <= 0) {
        setInternalNowMs(now);
        return;
      }
      const remSec = Math.floor(remMs / 1000);
      // When >= 1 day remains, seconds are hidden: sleep until the next exact
      // minute boundary (or the exact <1-day threshold) so transitions are crisp.
      let delayMs: number;
      if (remSec >= 86400) {
        const msUntilNextMinute = (remMs % 60_000) || 60_000;
        const msUntilUnderOneDay = remMs - 86_399_000;
        delayMs = Math.max(250, Math.min(msUntilNextMinute, msUntilUnderOneDay));
      } else {
        delayMs = Math.max(200, (remMs % 1000) || 1000);
      }
      timerId = window.setTimeout(() => {
        setInternalNowMs(Date.now());
        scheduleNext();
      }, delayMs);
    };
    setInternalNowMs(Date.now());
    scheduleNext();
    return () => {
      if (timerId !== null) window.clearTimeout(timerId);
    };
  }, [isExternal, targetMs]);

  const hours = Math.floor((remainingSec % 86400) / 3600);
  const minutes = Math.floor((remainingSec % 3600) / 60);
  const seconds = remainingSec % 60;

  return (
    <div className={className ? `${s.pill} ${className}` : s.pill}>
      <span className={s.label}>{label}</span>
      <NumberFlowGroup>
        <span className={s.numbers}>
          {compactClock && remainingSec < 3600 ? (
            <time dateTime={`PT${remainingSec}S`}>
              {String(minutes).padStart(2, "0")}:
              {String(seconds).padStart(2, "0")}
            </time>
          ) : days > 0 ? (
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
