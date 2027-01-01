import { useLayoutEffect, useRef, useState } from "react";
import { motion } from "motion/react";
import { useAllowsControlMotion } from "@spellwake/ui";
import { controlMotion } from "@spellwake/ui/motion";
import type { PlayerSnapshot } from "@spellwake/application-contracts";
import { manaSymbols } from "../../match/seat-counters";
import * as s from "./match-table.css";

type Seat = PlayerSnapshot["players"][number];
type Mana = Seat["manaPool"][number];
const manaLight: Record<Mana["color"], string> = {
  white: "#fff3c6",
  blue: "#67cdff",
  black: "#c597ff",
  red: "#ff8150",
  green: "#78eead",
  colourless: "#cdd4df",
};

/** An accepted activation may still be waiting for a choice. Only the
 * resulting increase in this player's pool can start a flight. */
export function ManaFlight({
  player,
  origin,
  fast,
  onFlight,
}: {
  onFlight?: (() => void) | undefined;
  player: Seat | undefined;
  origin: { handle: string; rect: DOMRect } | null;
  fast: boolean;
}) {
  const root = useRef<SVGSVGElement>(null);
  const previous = useRef(player);
  const allowed = useAllowsControlMotion() && !fast;
  const [flights, setFlights] = useState<{ path: string; color: string }[]>([]);
  useLayoutEffect(() => {
    const prior = previous.current;
    previous.current = player;
    if (!allowed || !origin || !player || player.seatId !== prior?.seatId)
      return;
    const bounds = root.current?.getBoundingClientRect();
    if (!bounds) return;
    const gains = player.manaPool.filter(
      (m) =>
        BigInt(m.amount) >
        BigInt(prior.manaPool.find((v) => v.color === m.color)?.amount ?? 0),
    );
    if (!gains.length) return;
    const source =
      document
        .querySelector(`[data-anchor="card:${CSS.escape(origin.handle)}"]`)
        ?.getBoundingClientRect() ?? origin.rect;
    const x = source.left + source.width / 2 - bounds.left;
    const y = source.top + source.height / 2 - bounds.top;
    const next = gains.flatMap(({ color }) => {
      const symbol = manaSymbols[color].symbol;
      const anchor = (attr: string) => document.querySelector(
        `[${attr}="${CSS.escape(player.seatId)}"][data-mana-symbol="${symbol}"]`,
      )?.getBoundingClientRect();
      const target = anchor("data-mana-seat") ?? anchor("data-bar-mana");
      if (!target) return [];
      const tx = target.left + target.width / 2 - bounds.left;
      const ty = target.top + target.height / 2 - bounds.top;
      return [
        {
          color: manaLight[color],
          path: `M${x} ${y} Q${(x + tx) / 2} ${Math.min(y, ty) - 55} ${tx} ${ty}`,
        },
      ];
    });
    setFlights(next);
    // Tap activations already sound on rotation. Other gains sound once per flight.
    if (next.length) onFlight?.();
  }, [player, origin, allowed, onFlight]);
  if (!allowed) return null;
  return (
    <svg ref={root} className={s.lines} aria-hidden="true">
      {flights.map(({ path, color }, i) => (
        <motion.path
          key={path + color}
          d={path}
          fill="none"
          stroke={color}
          strokeWidth={4}
          strokeLinecap="round"
          style={{ filter: `drop-shadow(0 0 6px ${color})` }}
          initial={{ pathLength: 0, pathOffset: 0, opacity: 0 }}
          animate={{
            pathLength: [0, 0.24, 0],
            pathOffset: [0, 0.36, 1],
            opacity: [0, 1, 0],
          }}
          transition={{ duration: controlMotion.settle * 1.6, delay: i * 0.05 }}
          onAnimationComplete={() => {
            if (i === flights.length - 1)
              setFlights((active) => (active === flights ? [] : active));
          }}
        />
      ))}
    </svg>
  );
}
