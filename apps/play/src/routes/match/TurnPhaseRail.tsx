import type { ReactElement } from "react";
import {
  Burst,
  CardsBlankOne,
  CardsBlankTwo,
  Flag,
  FlagCheckered,
  MoonStars,
  Shield,
  SkipForward,
  Sun,
  Sword,
  Swords,
  type IconComponent,
} from "@spellwake/ui/icons";
import type { PlayerTurn } from "@spellwake/application-contracts";
import * as s from "./match-hud.css";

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
  { id: "beginning-combat", label: "Begin Combat", icon: Flag },
  { id: "declare-attackers", label: "Declare Attackers", icon: Sword },
  { id: "declare-blockers", label: "Declare Blockers", icon: Shield },
  { id: "combat-damage", label: "Combat Damage", icon: Burst },
  { id: "end-combat", label: "End Combat", icon: FlagCheckered },
];

export interface RailAction {
  label: string;
  disabled?: boolean;
  pending?: boolean;
  onActivate: () => void;
}

export interface TurnPhaseRailProps {
  /** Current authoritative turn phase from the rules engine snapshot. */
  phase: PlayerTurn["phase"] | null;
  /** Current authoritative turn step from the rules engine snapshot. */
  step: PlayerTurn["step"] | null;
  /** Active phase/step stop keys toggled by the player. */
  stops: ReadonlySet<string>;
  /** Toggle a stop on a phase or combat step. */
  onToggleStop: (stopKey: string) => void;
  /** Primary priority or declaration action (Pass / Resolve / Attack / etc.). */
  primary?: RailAction | null | undefined;
  /** Live server-confirmed wait in the same space as Pass. */
  waitingLabel?: string | null;
  /** Optional secondary action (Cancel / Back) floating above the phase track. */
  secondary?: RailAction | null | undefined;
  /** Optional quiet status note (Full Control, Yield EOT, targeting note, or degraded connection). */
  status?: string | null | undefined;
  /** Tone for the optional status pill. */
  statusTone?: "neutral" | "warning";
  /** True when auto-skip / smart yield to end of turn is currently armed. */
  skipActive?: boolean;
  /** Disable Skip while resolving a mandatory decision or declaration (unless already armed so it can be cancelled). */
  skipDisabled?: boolean;
  /** Toggle smart yield through turn (same behavior as F6). */
  onToggleSkip?: () => void;
  /** True when viewer is eliminated and observing the table. */
  watching?: boolean;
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
  phase,
  step,
  stops,
  onToggleStop,
  primary,
  waitingLabel,
  secondary,
  status,
  statusTone = "neutral",
  skipActive = false,
  skipDisabled = false,
  onToggleSkip,
  watching = false,
}: TurnPhaseRailProps): ReactElement {
  const inCombat = phase === "combat";
  const trackSteps = inCombat ? COMBAT_STEPS : NORMAL_PHASES;
  const activeKey = inCombat ? (step ?? "beginning-combat") : (phase ?? "beginning");

  return (
    <section
      className={s.bottomHudWrap}
      aria-label="Turn phase and priority controls"
    >
      {(status || secondary) && (
        <div className={s.bottomHudMetaRow}>
          {status && (
            <span
              className={s.bottomHudStatus}
              role="status"
              data-tone={statusTone}
            >
              {status}
            </span>
          )}
          {secondary && (
            <button
              type="button"
              className={s.bottomHudSecondaryBtn}
              disabled={secondary.disabled || secondary.pending}
              onClick={secondary.onActivate}
            >
              {secondary.label}
            </button>
          )}
        </div>
      )}

      <div className={s.bottomHudDock}>
        <ol
          className={s.phaseTrack}
          aria-label={inCombat ? "Combat steps" : "Turn phases"}
        >
          {trackSteps.map(({ id, label, icon: Icon }) => {
            const isActive = activeKey === id;
            const isCombatPhaseNode = !inCombat && id === "combat";
            const hasStop = isCombatPhaseNode
              ? COMBAT_STEPS.some((cs) => stops.has(cs.id))
              : stops.has(id);
            const stopToggleKey = isCombatPhaseNode ? "beginning-combat" : id;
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

        <div className={s.actionRow}>
          {watching ? (
            <span className={s.waitActionLabel}>Watching</span>
          ) : primary ? (
            <button
              type="button"
              className={s.primaryActionBtn}
              disabled={primary.disabled || primary.pending}
              onClick={primary.onActivate}
            >
              {primary.pending ? "…" : primary.label}
            </button>
          ) : waitingLabel ? (
            <span className={s.waitActionLabel} role="status">
              {waitingLabel}
            </span>
          ) : null}

          {!watching && onToggleSkip && (!skipDisabled || skipActive) && (
            <button
              type="button"
              className={s.skipBtn}
              disabled={!skipActive && skipDisabled}
              aria-label={
                skipActive
                  ? "Cancel pass through turn"
                  : "Pass through turn (F6)"
              }
              aria-pressed={skipActive}
              title={
                skipActive
                  ? "Cancel pass through turn (Esc)"
                  : "Pass through turn (F6)"
              }
              onClick={onToggleSkip}
            >
              <SkipForward size={19} aria-hidden="true" />
            </button>
          )}
        </div>
      </div>
    </section>
  );
}
