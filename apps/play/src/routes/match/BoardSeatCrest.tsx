import type { CSSProperties, ReactElement } from "react";
import {
  CircleDot,
  Radiation,
  Skull,
  Sparkles,
  Ticket,
  Zap,
} from "@spellwake/ui/icons";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import {
  collectPlayerCounters,
  type DisplaySeatCounter,
} from "../../match/seat-counters";
import * as s from "./match-table.css";

function CounterIcon({ counter }: { counter: DisplaySeatCounter }): ReactElement {
  const size = 12;
  switch (counter.tone) {
    case "poison":
      return <Skull size={size} strokeWidth={2.2} aria-hidden="true" />;
    case "energy":
      return <Zap size={size} strokeWidth={2.2} aria-hidden="true" />;
    case "experience":
      return <Sparkles size={size} strokeWidth={2.2} aria-hidden="true" />;
    case "rad":
      return <Radiation size={size} strokeWidth={2.2} aria-hidden="true" />;
    default:
      if (counter.key.includes("ticket")) {
        return <Ticket size={size} strokeWidth={2.2} aria-hidden="true" />;
      }
      return <CircleDot size={size} strokeWidth={2.2} aria-hidden="true" />;
  }
}

export interface BoardSeatCrestProps {
  name: string;
  player: PlayerSnapshot["players"][number] | undefined;
  /** Exact projected pixel diameter of the native 3D portrait seal on the tabletop. */
  diameter: number;
  size?: "regular" | "compact";
  /** Hide the name caption (e.g. for your own lower-left seal when you don't need "You" repeated). */
  hideName?: boolean;
  style: CSSProperties;
  canTarget?: boolean;
  isTargeted?: boolean;
  ariaLabel?: string | undefined;
  onClick?: (() => void) | undefined;
}

/**
 * Lightweight interactive overlay anchored directly over each seat's native 3D
 * Portrait Seal in the WebGL tabletop scene:
 * - Transparent circular hitbox matching the 3D seal (portrait stays 100% unobstructed)
 * - Compact life badge cleanly below the seal's lower rim (never covers the face)
 * - Clean understated serif name beneath
 * - Icon-only player counter chips (Skull, Zap, Sparkles, Radiation, etc. + count)
 */
export function BoardSeatCrest({
  name,
  player,
  diameter,
  size = "regular",
  hideName = false,
  style,
  canTarget = false,
  isTargeted = false,
  ariaLabel,
  onClick,
}: BoardSeatCrestProps): ReactElement {
  const counters = collectPlayerCounters(player);
  const showLife = Boolean(player && !player.eliminated);
  const interactive = Boolean(onClick);
  const hitDiameter = Math.max(40, Math.round(diameter));

  const inner = (
    <>
      {/* Transparent circular hitbox aligned directly over the native 3D seal */}
      <span
        className={s.seatCrestHitbox}
        style={{ width: hitDiameter, height: hitDiameter }}
      />
      {/* Compact life total sitting cleanly BELOW the 3D seal rim (never covers portrait) */}
      {showLife && player && (
        <span className={s.seatCrestLifeBadge} aria-label={`${player.life} life`}>
          {player.life}
        </span>
      )}
      {!hideName && <span className={s.seatCrestName}>{name}</span>}
      {/* Icon-only player counters flanking neatly to the right of the 3D seal */}
      {counters.length > 0 && (
        <span className={s.seatCrestCounters} aria-label="Player counters">
          {counters.map((counter) => (
            <span
              key={counter.key}
              className={s.seatCrestCounterChip}
              data-tone={counter.tone}
              title={`${counter.count} ${counter.label}`}
              aria-label={`${counter.count} ${counter.label} counters`}
            >
              <CounterIcon counter={counter} />
              <span className={s.seatCrestCounterCount}>{counter.count}</span>
            </span>
          ))}
        </span>
      )}
    </>
  );

  if (interactive) {
    return (
      <button
        type="button"
        className={s.seatCrest}
        data-size={size}
        data-targetable={canTarget ? "true" : undefined}
        data-targeted={isTargeted ? "true" : undefined}
        style={style}
        aria-label={ariaLabel}
        onClick={onClick}
      >
        {inner}
      </button>
    );
  }

  return (
    <span
      className={s.seatCrest}
      data-size={size}
      data-inert="true"
      data-targetable={canTarget ? "true" : undefined}
      data-targeted={isTargeted ? "true" : undefined}
      style={style}
    >
      {inner}
    </span>
  );
}
