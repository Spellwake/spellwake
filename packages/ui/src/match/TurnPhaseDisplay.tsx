import { useId } from "react";
import { motion } from "motion/react";
import { CardsBlank, Moon, Sunrise, Swords } from "../icons";
import { controlMotion } from "../control-motion";
import { useAllowsControlMotion } from "../useAllowsControlMotion";
import * as s from "./match.css";

const phases = [
  { id: "beginning", name: "Beginning", icon: Sunrise },
  { id: "first-main", name: "First main", icon: CardsBlank },
  { id: "combat", name: "Combat", icon: Swords },
  { id: "second-main", name: "Second main", icon: CardsBlank },
  { id: "end", name: "End", icon: Moon },
] as const;
export type MatchPhase = (typeof phases)[number]["id"];
export interface TurnPhaseDisplayProps {
  turnLabel: string;
  phase: MatchPhase;
  phaseLabel: string;
}

/** Phase icons describe the source's current turn. Only the separate offered action advances play. */
export function TurnPhaseDisplay({
  turnLabel,
  phase,
  phaseLabel,
}: TurnPhaseDisplayProps) {
  const instance = useId();
  const animate = useAllowsControlMotion();
  return (
    <section className={s.panel} aria-label="Turn and phases">
      <div className={s.heading}>
        {turnLabel} <span aria-hidden>·</span> {phaseLabel}
      </div>
      <ol className={s.phases}>
        {phases.map(({ id, name, icon: Icon }) => (
          <li key={id} className={s.phase}>
            <span
              role="img"
              aria-label={name}
              aria-current={phase === id ? "step" : undefined}
              className={s.phaseButton}
            >
              {phase === id && (
                <motion.span
                  aria-hidden
                  className={s.marker}
                  {...(animate ? { layoutId: instance + "-phase" } : {})}
                  initial={false}
                  transition={{
                    duration: animate ? controlMotion.settle : 0,
                    ease: controlMotion.ease,
                  }}
                />
              )}
              <Icon aria-hidden strokeWidth={1.45} />
            </span>
          </li>
        ))}
      </ol>
    </section>
  );
}
