import { useId, type ReactElement } from "react";
import { motion } from "motion/react";
import { CardsBlank, Moon, Sunrise, Swords } from "@spellwake/ui/icons";
import { useAllowsControlMotion, type MatchPhase } from "@spellwake/ui";
import * as s from "./match.css";

const PHASES = [
  { id: "beginning", name: "Beginning", icon: Sunrise },
  { id: "first-main", name: "First main", icon: CardsBlank },
  { id: "combat", name: "Combat", icon: Swords },
  { id: "second-main", name: "Second main", icon: CardsBlank },
  { id: "end", name: "End", icon: Moon },
] as const;

export interface RailAction {
  label: string;
  disabled?: boolean;
  pending?: boolean;
  onActivate: () => void;
}

/**
 * Option A: Single-Row Obsidian Pill Rail combining turn ownership, current
 * phase, 5 minimal non-hover phase icons, and the integrated primary action
 * into one compact horizontal bar at the bottom-right corner.
 *
 * Secondary actions (`Cancel` / `Back`), status notes, and `DecisionPanel`
 * choices (`Choose X`, Scry, Surveil, modal options) float cleanly directly
 * above this rail without shifting its height or footprint.
 */
export function TurnPhaseRail({
  turnLabel,
  phase,
  phaseLabel,
  primary,
  secondary,
  status,
  watching = false,
}: {
  turnLabel: string;
  phase: MatchPhase;
  phaseLabel: string;
  primary?: RailAction | null | undefined;
  secondary?: RailAction | null | undefined;
  status?: string | null | undefined;
  watching?: boolean;
}): ReactElement {
  const instance = useId();
  const animate = useAllowsControlMotion();

  return (
    <section className={s.turnRailWrap} aria-label="Turn, phase and actions">
      {(status || secondary) && (
        <div className={s.turnRailMetaRow}>
          {status && <span className={s.turnRailStatus}>{status}</span>}
          {secondary && (
            <button
              type="button"
              className={s.turnRailSecondaryBtn}
              disabled={secondary.disabled || secondary.pending}
              onClick={secondary.onActivate}
            >
              {secondary.label}
            </button>
          )}
        </div>
      )}

      <div className={s.turnRailPill}>
        <div className={s.turnRailCopy}>
          <span className={s.turnRailWho}>{turnLabel}</span>
          <span className={s.turnRailPhase}>{phaseLabel}</span>
        </div>

        <ol className={s.turnRailPhases} aria-label="Turn phases">
          {PHASES.map(({ id, name, icon: Icon }) => {
            const active = phase === id;
            return (
              <li key={id} className={s.turnRailStep}>
                <span
                  role="img"
                  aria-label={name}
                  aria-current={active ? "step" : undefined}
                  className={s.turnRailPip}
                  data-active={active ? "true" : undefined}
                >
                  {active && (
                    <motion.span
                      aria-hidden="true"
                      className={s.turnRailPipGlow}
                      {...(animate ? { layoutId: `${instance}-pip` } : {})}
                      initial={false}
                      transition={
                        animate
                          ? { type: "spring", stiffness: 460, damping: 36 }
                          : { duration: 0 }
                      }
                    />
                  )}
                  <Icon size={14} strokeWidth={1.85} aria-hidden="true" />
                </span>
              </li>
            );
          })}
        </ol>

        {watching ? (
          <span className={s.turnRailWaitLabel}>Watching</span>
        ) : primary ? (
          <button
            type="button"
            className={s.turnRailPrimaryBtn}
            disabled={primary.disabled || primary.pending}
            onClick={primary.onActivate}
          >
            {primary.pending ? "…" : primary.label}
          </button>
        ) : (
          <span className={s.turnRailWaitLabel}>Waiting</span>
        )}
      </div>
    </section>
  );
}
