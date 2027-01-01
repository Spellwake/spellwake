import {
  useCallback,
  useEffect,
  type PointerEvent as ReactPointerEvent,
  type ReactElement,
  type RefCallback,
} from "react";
import { motion } from "motion/react";
import { useAllowsControlMotion } from "@spellwake/ui";
import { controlMotion } from "@spellwake/ui/motion";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { collectSeatResources } from "../../match/seat-counters";
import type { SeatTurnClock } from "../../match/seat-turn-clock";
import { SeatCounterIcon } from "./SeatCounterIcon";
import { SeatSealArcFuse } from "./SeatSealArcFuse";
import { seatManaImg, seatMicroIcon } from "./match-hud.css";
import * as s from "./match-table.css";

export interface BoardSeatCrestProps {
  player: PlayerSnapshot["players"][number] | undefined;
  players?: PlayerSnapshot["players"];
  visibleObjects?: readonly PlayerSnapshot["visibleObjects"][number][];
  focusedSeatId?: string | undefined;
  seatNames?: ReadonlyMap<string, string> | undefined;
  /** Exact projected pixel diameter of the native 3D portrait seal on the tabletop. */
  diameter: number;
  size?: "regular" | "compact";
  anchorRef: RefCallback<HTMLElement>;
  turnClock?: SeatTurnClock | undefined;
  canTarget?: boolean;
  isTargeted?: boolean;
  ariaLabel?: string | undefined;
  onClick?: (() => void) | undefined;
  /** Normalized cursor offset `[-1, 1]` while hovering the 3D tabletop seal. */
  onHoverTilt?:
    | ((tilt: { readonly x: number; readonly y: number } | null) => void)
    | undefined;
}

/**
 * Lightweight interactive overlay anchored directly over each seat's native 3D
 * Portrait Seal in the WebGL tabletop scene:
 * - Transparent circular hitbox matching the 3D seal (portrait stays 100% unobstructed)
 * - Life on the lower rim. The player bar owns the visible name.
 * - Floating mana to the left and player counters to the right.
 */
export function BoardSeatCrest({
  player,
  players,
  visibleObjects,
  focusedSeatId,
  seatNames,
  diameter,
  size = "regular",
  anchorRef,
  turnClock,
  canTarget = false,
  isTargeted = false,
  ariaLabel,
  onClick,
  onHoverTilt,
}: BoardSeatCrestProps): ReactElement {
  const handlePointerMove = useCallback(
    (event: ReactPointerEvent<HTMLElement>) => {
      if (!onHoverTilt || event.pointerType === "touch") return;
      const rect = event.currentTarget.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      const x = ((event.clientX - rect.left) / rect.width) * 2 - 1;
      const y = ((event.clientY - rect.top) / rect.height) * 2 - 1;
      onHoverTilt({ x, y });
    },
    [onHoverTilt],
  );
  const handlePointerLeave = useCallback(() => {
    onHoverTilt?.(null);
  }, [onHoverTilt]);
  useEffect(() => {
    return () => {
      onHoverTilt?.(null);
    };
  }, [onHoverTilt]);
  const { commanderDamage, counters: allCounters, mana } = player
    ? collectSeatResources(player, visibleObjects, focusedSeatId, seatNames, players)
    : { commanderDamage: [], counters: [], mana: [] };
  // Monarch and City's Blessing are rendered as real 3D helper cards on the
  // seat's playmat flank, so keep the crest focused on counters/status gauges
  // (MatchSeatBar still shows them in the top strip for off-screen seats).
  const counters = allCounters.filter(
    (entry) => entry.key !== "monarch" && entry.key !== "city-blessing",
  );
  const hasRightResources = commanderDamage.length > 0 || counters.length > 0;
  const animate = useAllowsControlMotion();
  const reveal = {
    initial: animate ? { opacity: 0, y: 3 } : (false as const),
    animate: { opacity: 1, y: 0 },
    transition: { duration: animate ? controlMotion.feedback : 0, ease: controlMotion.ease },
  };
  const showLife = Boolean(player && !player.eliminated);
  const interactive = Boolean(onClick);
  // The player bar already carries this information. At a distance, the
  // minimum-size caption and counters would cover cards on the mat.
  const showDetails = diameter >= 44;

  const inner = (
    <>
      {/* Transparent circular hitbox aligned directly over the native 3D seal */}
      <span
        className={s.seatCrestHitbox}
        onPointerMove={handlePointerMove}
        onPointerLeave={handlePointerLeave}
        onPointerCancel={handlePointerLeave}
      />
      {turnClock && <SeatSealArcFuse clock={turnClock} />}
      {showDetails && showLife && player && (
        <span
          className={s.seatCrestLifeBadge}
          aria-label={`${player.life} life`}
        >
          {player.life}
        </span>
      )}
      {showDetails && mana.length > 0 && (
        <span className={s.seatCrestMana} aria-label="Floating mana">
          {mana.map(({ symbol, label, count }) => (
            <motion.span
              {...reveal}
              key={symbol}
              data-mana-seat={player?.seatId}
              data-mana-symbol={symbol}
              className={s.seatCrestChip}
              aria-label={`${count} ${label}`}
            >
              <img className={seatManaImg} src={`/mana-symbols/${symbol}.svg`} alt="" />
              <span className={s.seatCrestCount}>{count}</span>
            </motion.span>
          ))}
        </span>
      )}
      {showDetails && hasRightResources && (
        <span className={s.seatCrestCounters} aria-label="Player counters">
          {commanderDamage.length > 0 && (
            <span className={s.seatCrestResourceGroup}>
              {commanderDamage.map((entry) => (
                <motion.span
                  {...reveal}
                  key={entry.key}
                  className={s.seatCrestChip}
                  data-tone={entry.tone}
                  title={entry.detail ?? `${entry.count} ${entry.label}`}
                  aria-label={entry.detail ?? `${entry.count} ${entry.label}`}
                >
                  <span className={seatMicroIcon} data-tone={entry.tone}>
                    <SeatCounterIcon counter={entry} size={12} strokeWidth={2.2} />
                  </span>
                  {entry.count !== "" && (
                    <span className={s.seatCrestCount}>{entry.count}</span>
                  )}
                </motion.span>
              ))}
            </span>
          )}
          {commanderDamage.length > 0 && counters.length > 0 && (
            <span className={s.seatCrestDivider} aria-hidden="true" />
          )}
          {counters.length > 0 && (
            <span className={s.seatCrestCounterGrid}>
              {counters.map((counter) => (
                <motion.span
                  {...reveal}
                  key={counter.key}
                  className={s.seatCrestChip}
                  data-tone={counter.tone}
                  title={counter.detail ?? `${counter.count} ${counter.label}`}
                  aria-label={counter.detail ?? `${counter.count} ${counter.label} counters`}
                >
                  <span className={seatMicroIcon} data-tone={counter.tone}>
                    <SeatCounterIcon counter={counter} size={12} strokeWidth={2.2} />
                  </span>
                  {counter.count !== "" && (
                    <span className={s.seatCrestCount}>{counter.count}</span>
                  )}
                </motion.span>
              ))}
            </span>
          )}
        </span>
      )}
    </>
  );

  if (interactive) {
    return (
      <button
        type="button"
        className={s.seatCrest}
        data-anchor={player && `seat-crest:${player.seatId}`}
        data-size={size}
        data-targetable={canTarget ? "true" : undefined}
        data-targeted={isTargeted ? "true" : undefined}
        ref={anchorRef}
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
      data-anchor={player && `seat-crest:${player.seatId}`}
      data-size={size}
      data-inert="true"
      data-targetable={canTarget ? "true" : undefined}
      data-targeted={isTargeted ? "true" : undefined}
      ref={anchorRef}
    >
      {inner}
    </span>
  );
}
