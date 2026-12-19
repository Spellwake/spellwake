import type { ReactElement } from "react";
import { Tooltip } from "@spellwake/ui";
import {
  Burst,
  CardsBlankOne,
  CardsBlankTwo,
  Flag,
  FlagCheckered,
  MoonStars,
  Shield,
  SkipForward,
  Undo2,
  X,
  Sun,
  Sword,
  Swords,
  type IconComponent,
} from "@spellwake/ui/icons";
import type { PlayerTurn } from "@spellwake/application-contracts";
import * as s from "./match-hud.css";
import * as watch from "./replay.css";
import { PHASE_MAP } from "../../match/phase-map";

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

/** Read-only phase indicator uses the same track and iconography as the action rail. */
export function TurnSummary({ turn }: { turn: PlayerTurn | null }) {
  const active = turn?.phase === "combat" ? COMBAT_STEPS.find(item => item.id === turn.step) : null;
  const Icon = active?.icon ?? NORMAL_PHASES.find(item => item.id === turn?.phase)?.icon ?? Sun;
  return <div className={watch.phase}>
    <Icon size={25} aria-hidden />
    <div><span className={watch.title}>{turn ? "Turn " + turn.number : "Opening"}</span>
      {turn && <span className={watch.meta}>{active?.label ?? PHASE_MAP[turn.phase].label}</span>}
    </div>
  </div>;
}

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
  /** Optional hover detail naming who currently holds priority (e.g. "Weathered Chalice is thinking…"). */
  waitingTooltip?: string | null;
  /** An explicit step action takes precedence over turn-wide auto-pass. */
  skip?: RailAction | null | undefined;
  secondary?: RailAction | null | undefined;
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
  onToggleSkip?: () => void;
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
  phase,
  step,
  stops,
  onToggleStop,
  primary,
  waitingLabel,
  waitingTooltip,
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
    : (phase ?? "beginning");

  const skipLabel = skipActive ? "Cancel pass through turn" : "Pass through turn";
  const skipHint = skipShortcut ? `${skipLabel} (${skipShortcut})` : skipLabel;
  const cancelOnly =
    primary?.label === "Cancel" || primary?.label === "Cancel Blocks";
  const undo = secondary?.label === "Back" || secondary?.label === "Undo";
  const side = skip ?? (cancelOnly ? primary : secondary);
  const SideIcon = skip ? SkipForward : !cancelOnly && undo ? Undo2 : X;
  const sideLabel = !skip && !cancelOnly && undo ? "Undo" : side?.label;
  const action = cancelOnly ? secondary : primary;
  const message =
    cancelOnly && !action ? (status ?? "Choose a target") : waitingLabel;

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

        <div className={s.actionRow}>
          {watching ? (
            onLeave ? (
              <button
                type="button"
                className={s.primaryActionBtn}
                onClick={onLeave}
              >
                Leave table
              </button>
            ) : (
              <span className={s.waitActionLabel}>Watching</span>
            )
          ) : action ? (
            <button
              type="button"
              className={s.primaryActionBtn}
              disabled={action.disabled || action.pending}
              aria-busy={action.pending || undefined}
              onClick={action.onActivate}
            >
              {cancelOnly && undo ? "Undo" : action.label}
            </button>
          ) : message ? (
            waitingTooltip ? (
              <Tooltip
                text={waitingTooltip}
                placement="top"
                className={s.waitActionLabel}
                role="status"
                aria-label={waitingTooltip}
              >
                {message}
              </Tooltip>
            ) : (
              <span className={s.waitActionLabel} role="status">
                {message}
              </span>
            )
          ) : null}

          {!watching && side ? (
            <button
              type="button"
              className={s.skipBtn}
              disabled={side.disabled || side.pending}
              aria-label={sideLabel}
              title={sideLabel}
              onClick={side.onActivate}
            >
              <SideIcon size={20} aria-hidden="true" />
            </button>
          ) : (
            !watching &&
            onToggleSkip &&
            (skipActive || !skipDisabled) && (
              <button
                type="button"
                className={s.skipBtn}
                disabled={!skipActive && skipDisabled}
                aria-label={skipHint}
                aria-pressed={skipActive}
                title={skipHint}
                onClick={onToggleSkip}
              >
                <SkipForward size={19} aria-hidden="true" />
              </button>
            )
          )}
        </div>
      </div>
    </section>
  );
}
