import type { ReactElement, ReactNode } from "react";
import * as s from "./obsidian.css";

export interface SeatPillProps {
  name: string;
  life?: number;
  monogram?: string;
  avatar?: ReactNode;
  activeTurn?: boolean;
  viewing?: boolean;
  targetable?: boolean;
  eliminated?: boolean;
  onActivate?: () => void;
  ariaLabel?: string;
}

/**
 * Frosted obsidian glass player seat pill with recessed monogram ring,
 * tabular life counter, sculpted gold active-turn underline, and teal targeting halo.
 */
export function SeatPill({
  name,
  life,
  monogram,
  avatar,
  activeTurn = false,
  viewing = false,
  targetable = false,
  eliminated = false,
  onActivate,
  ariaLabel,
}: SeatPillProps): ReactElement {
  const initial = (monogram ?? name.trim().charAt(0) ?? "?").toUpperCase();
  return (
    <button
      type="button"
      className={s.seatPill}
      data-active-turn={activeTurn || undefined}
      data-viewing={viewing || undefined}
      data-targetable={targetable || undefined}
      data-eliminated={eliminated || undefined}
      aria-label={ariaLabel ?? `${name}${life !== undefined ? `, ${life} life` : ""}`}
      onClick={onActivate}
    >
      <span className={s.seatAvatar} aria-hidden="true">
        {avatar ?? initial}
      </span>
      <span className={s.seatName}>{name}</span>
      {life !== undefined && <span className={s.seatLife}>{life}</span>}
      {activeTurn && <span className={s.seatTurnUnderline} aria-hidden="true" />}
    </button>
  );
}

export function SeatRail({
  children,
  ariaLabel = "Players",
}: {
  children: ReactNode;
  ariaLabel?: string;
}): ReactElement {
  return (
    <div className={s.seatRail} role="region" aria-label={ariaLabel}>
      {children}
    </div>
  );
}
