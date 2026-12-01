import { useId, type ReactElement } from "react";
import { motion } from "motion/react";
import { Moon, Swords } from "@spellwake/ui/icons";
import { useAllowsControlMotion, type MatchPhase } from "@spellwake/ui";
import * as s from "./match.css";

function BeginningIcon(): ReactElement {
  return (
    <svg
      aria-hidden="true"
      width={15}
      height={15}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.85"
      strokeLinecap="round"
    >
      <circle cx="12" cy="14" r="4" />
      <path d="M12 4v3M4 14h2M18 14h2M6.3 8.3l1.4 1.4M17.7 8.3l-1.4 1.4M3 19h18" />
    </svg>
  );
}

function MainIcon(): ReactElement {
  return (
    <svg
      aria-hidden="true"
      width={15}
      height={15}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.85"
      strokeLinejoin="round"
    >
      <rect x="4" y="4" width="11" height="15" rx="2" />
      <path d="M15 7h3a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-7" />
    </svg>
  );
}

const PHASES = [
  { id: "beginning", name: "Beginning", icon: BeginningIcon },
  { id: "first-main", name: "First main", icon: MainIcon },
  { id: "combat", name: "Combat", icon: Swords },
  { id: "second-main", name: "Second main", icon: MainIcon },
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
