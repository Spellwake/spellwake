import type { ReactElement, ReactNode } from "react";
import { AnimatePresence, motion, useIsPresent } from "motion/react";
import { useAllowsControlMotion } from "@spellwake/ui";
import { controlMotion } from "@spellwake/ui/motion";
import {
  Burst,
  CardsBlankOne,
  CardsBlankTwo,
  HourglassHalf,
  MoonStars,
  Shield,
  SkipForward,
  Undo2,
  Sun,
  Sword,
  Swords,
  type IconComponent,
} from "@spellwake/ui/icons";
import type { PlayerTurn } from "@spellwake/application-contracts";
import * as s from "./match-hud.css";
import * as watch from "./replay.css";
import { PHASE_MAP } from "../../match/phase-map";
import { railActions, type MatchAction } from "../../match/combat-actions";

interface TrackStep {
  readonly id: string;
  readonly label: string;
  readonly icon: IconComponent;
}

const NORMAL_PHASES: readonly TrackStep[] = [
  { id: "beginning", label: "Beginning", icon: Sun },
  { id: "precombat-main", label: "Main 1", icon: CardsBlankOne },
  { id: "combat", label: "Combat", icon: Swords },
  { id: "postcombat-main", label: "Main 2", icon: CardsBlankTwo },
  { id: "ending", label: "End", icon: MoonStars },
];

const COMBAT_STEPS: readonly TrackStep[] = [
  { id: "beginning-combat", label: "Begin Combat", icon: Swords },
  { id: "declare-attackers", label: "Declare Attackers", icon: Sword },
  { id: "declare-blockers", label: "Declare Blockers", icon: Shield },
  { id: "combat-damage", label: "Combat Damage", icon: Burst },
  { id: "end-combat", label: "End Combat", icon: HourglassHalf },
];

/** Read-only phase indicator uses the same track and iconography as the action rail. */
export function TurnSummary({ turn, priority }: { turn: PlayerTurn | null; priority?: string | null }) {
  const active = turn?.phase === "combat" ? COMBAT_STEPS.find(item => item.id === turn.step) : null;
  const Icon = active?.icon ?? NORMAL_PHASES.find(item => item.id === turn?.phase)?.icon ?? Sun;
  return <div className={watch.phase}>
    <Icon size={25} aria-hidden />
    <div><span className={watch.title}>{turn ? "Turn " + turn.number : "Opening"}</span>
      {turn && <span className={watch.meta}>{active?.label ?? PHASE_MAP[turn.phase].label}</span>}
      {priority && <span className={watch.meta}><span>{priority}</span></span>}
    </div>
  </div>;
}

function SwapFace({ className, waiting, turn = 0, children }: {
  className: string;
  waiting: boolean;
  turn?: number;
  children: ReactNode;
}) {
  const present = useIsPresent();
  const animate = useAllowsControlMotion();
  const timing = (duration: number, delay = 0) =>
    animate ? { duration, delay, ease: controlMotion.ease } : { duration: 0 };
  return (
    <motion.span
      className={className}
      data-waiting={waiting || undefined}
      // Only the arriving face names the control.
      aria-hidden={!present || undefined}
      initial={{ opacity: 0, rotate: -turn, scale: turn ? 0.7 : 1 }}
      // The old face clears first, so two labels are never read over each other.
      animate={{ opacity: 1, rotate: 0, scale: 1, transition: timing(controlMotion.settle, 0.07) }}
      exit={{ opacity: 0, rotate: turn, scale: turn ? 0.7 : 1, transition: timing(0.1) }}
    >
      {children}
    </motion.span>
  );
}

/** Crosses a control's label or icon in place. The button itself stays mounted,
 * so it keeps focus and a click can never land on a departing action. */
function Swap({ id, ...face }: { id: string } & Parameters<typeof SwapFace>[0]) {
  return (
    <AnimatePresence initial={false}>
      <SwapFace key={id} {...face} />
    </AnimatePresence>
  );
}

export interface TurnPhaseRailProps {
  controls?: ReactElement | null;
  /** Current authoritative turn phase from the rules engine snapshot. */
  phase: PlayerTurn["phase"] | null;
  /** Current authoritative turn step from the rules engine snapshot. */
  step: PlayerTurn["step"] | null;
  /** Active phase/step stop keys toggled by the player. */
  stops: ReadonlySet<string>;
  /** Toggle a stop on a phase or combat step. */
  onToggleStop: (stopKey: string) => void;
  /** Primary priority or declaration action (Pass / Resolve / Attack / etc.). */
  primary?: MatchAction | null | undefined;
  /** Live server-confirmed wait in the same space as Pass. */
  waitingLabel?: string | null;
  /** An explicit step action takes precedence over turn-wide auto-pass. */
  skip?: MatchAction | null | undefined;
  secondary?: MatchAction | null | undefined;
  /** Optional quiet status note (Full Control, Yield EOT, targeting note, or degraded connection). */
  status?: string | null | undefined;
  /** Tone for the optional status pill. */
  statusTone?: "neutral" | "warning";
  /** True when auto-skip / smart yield to end of turn is currently armed. */
  skipActive?: boolean;
  /** Disable Skip while resolving a mandatory decision or declaration (unless already armed so it can be cancelled). */
  skipDisabled?: boolean;
  skipShortcut?: string;
  /** Toggle smart yield through turn. */
  onToggleSkip?: (() => void) | undefined;
  /** True when viewer is eliminated and observing the table. */
  watching?: boolean;
  /** Optional direct exit handler shown when the viewer is watching after elimination. */
  onLeave?: (() => void) | undefined;
}

/**
 * Bottom-right in-game turn HUD:
 * - Compact frosted pill with 5 solid Font Awesome phase icons connected by a crisp hairline
 * - Dynamically expands to the 5 Combat steps while inside Combat
 * - Clicking any phase/step icon sets or clears an interactive priority stop
 * - Directly beneath, locked to the exact same width: canonical warm-ivory primary action
 *   button (`Pass` / `Resolve` / declaration confirm) + circular icon-only `Skip` button
 */
export function TurnPhaseRail({
  controls,
  phase,
  step,
  stops,
  onToggleStop,
  primary,
  waitingLabel,
  secondary,
  skip,
  status,
  statusTone = "neutral",
  skipActive = false,
  skipDisabled = false,
  skipShortcut,
  onToggleSkip,
  watching = false,
  onLeave,
}: TurnPhaseRailProps): ReactElement {
  const inCombat = phase === "combat";
  const trackSteps = inCombat ? COMBAT_STEPS : NORMAL_PHASES;
  const activeKey = inCombat
    ? (step ?? "beginning-combat")
    : phase;

  const skipLabel = skipActive ? "Cancel pass through turn" : "Pass through turn";
  const skipHint = skipShortcut ? `${skipLabel} (${skipShortcut})` : skipLabel;
  const { action, side } = railActions({ primary, secondary, skip });
  const SideIcon = side && !skip ? Undo2 : SkipForward;
  const message = primary?.cancelOnly ? status : waitingLabel;
  const leaving = watching && !!onLeave;
  const main = watching
    ? { label: onLeave ? "Leave table" : "Watching", waiting: false }
    : action
      ? { label: action.label, waiting: false }
      : message
        ? { label: message, waiting: true }
        : null;
  const yields = !watching && !side && !!onToggleSkip;

  return (
    <section
      className={s.bottomHudWrap}
      aria-label="Turn phase and priority controls"
    >
      {status && status !== message && (
        <span className={s.tableStatus} role="status" data-tone={statusTone}>
          {status}
        </span>
      )}
      <div className={s.bottomHudDock}>
        {controls ?? (
          <ol
            className={s.phaseTrack}
            aria-label={inCombat ? "Combat steps" : "Turn phases"}
          >
            {trackSteps.map(({ id, label, icon: Icon }) => {
              const isActive = activeKey === id;
              const isCombatPhaseNode = !inCombat && id === "combat";
              const stopToggleKey = isCombatPhaseNode ? "beginning-combat" : id;
              const hasStop = stops.has(stopToggleKey);
              return (
                <li key={id} className={s.phaseStepItem}>
                  <button
                    type="button"
                    className={s.phaseStepBtn}
                    data-active={isActive ? "true" : undefined}
                    data-stop={hasStop ? "true" : undefined}
                    aria-label={
                      hasStop ? `${label} (stop set)` : `Set stop on ${label}`
                    }
                    aria-current={isActive ? "step" : undefined}
                    aria-pressed={hasStop}
                    disabled={watching}
                    onClick={() => onToggleStop(stopToggleKey)}
                  >
                    <Icon size={20} aria-hidden="true" />
                    <span className={s.phaseStepTooltip} aria-hidden="true">
                      {label}
                      {hasStop ? " · Stop" : ""}
                    </span>
                  </button>
                </li>
              );
            })}
          </ol>
        )}

        <div className={s.actionRow}>
          {main && (
            <button
              type="button"
              className={s.primaryActionBtn}
              data-waiting={main.waiting || undefined}
              role={main.waiting ? "status" : undefined}
              disabled={main.waiting || (watching ? !leaving : action?.disabled || action?.pending)}
              aria-busy={(!watching && action?.pending) || undefined}
              onClick={watching ? onLeave : action?.onActivate}
            >
              <Swap id={main.label} className={s.actionLabel} waiting={main.waiting}>
                {main.label}
              </Swap>
            </button>
          )}

          {!watching && (side || yields) && (
            <button
              type="button"
              className={s.skipBtn}
              disabled={side ? side.disabled || side.pending : !skipActive && skipDisabled}
              aria-label={side ? side.label : skipHint}
              aria-pressed={side ? undefined : skipActive}
              onClick={side ? side.onActivate : onToggleSkip}
            >
              <Swap id={side && !skip ? "back" : "skip"} className={s.sideIcon} waiting={false} turn={40}>
                <SideIcon size={20} aria-hidden="true" />
              </Swap>
              <span className={s.skipTooltip} aria-hidden="true">{side ? side.label : skipHint}</span>
            </button>
          )}
        </div>
      </div>
    </section>
  );
}
