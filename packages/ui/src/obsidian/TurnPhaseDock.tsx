import type { ReactElement } from "react";
import { Moon, Shield, Sparkles, Sun, Swords } from "lucide-react";
import { ObsidianButton } from "./ObsidianButton";
import * as s from "./obsidian.css";

export type ObsidianPhase =
  | "beginning"
  | "main1"
  | "combat"
  | "main2"
  | "ending";

export interface TurnPhaseDockProps {
  turnLabel: string;
  phase: ObsidianPhase;
  phaseLabel: string;
  /** Optional phases with player stops set. */
  stops?: ReadonlySet<ObsidianPhase>;
  onToggleStop?: (phase: ObsidianPhase) => void;
  primaryAction?: {
    label: string;
    disabled?: boolean;
    onActivate: () => void;
  };
  secondaryAction?: {
    label: string;
    disabled?: boolean;
    onActivate: () => void;
  };
}

const PHASES: readonly {
  id: ObsidianPhase;
  label: string;
  renderIcon: () => ReactElement;
}[] = [
  {
    id: "beginning",
    label: "Beginning",
    renderIcon: () => <Sun size={15} strokeWidth={2} aria-hidden="true" />,
  },
  {
    id: "main1",
    label: "First main",
    renderIcon: () => (
      <span
        style={{ fontSize: "13px", fontWeight: 700, lineHeight: 1 }}
        aria-hidden="true"
      >
        1
      </span>
    ),
  },
  {
    id: "combat",
    label: "Combat",
    renderIcon: () => <Swords size={15} strokeWidth={2} aria-hidden="true" />,
  },
  {
    id: "main2",
    label: "Second main",
    renderIcon: () => <Sparkles size={15} strokeWidth={2} aria-hidden="true" />,
  },
  {
    id: "ending",
    label: "End",
    renderIcon: () => <Moon size={15} strokeWidth={2} aria-hidden="true" />,
  },
];

/**
 * Direction A signature Turn & Phase Dock: a single frosted obsidian pill rail
 * with glowing circular brass active phase indicator and attached sculpted-brass
 * primary action tab right beneath it.
 */
export function TurnPhaseDock({
  turnLabel,
  phase,
  phaseLabel,
  stops,
  onToggleStop,
  primaryAction,
  secondaryAction,
}: TurnPhaseDockProps): ReactElement {
  return (
    <div className={s.turnDockWrap} role="region" aria-label="Turn and phases">
      <div className={s.turnPill}>
        <span className={s.turnLabel}>
          {turnLabel} · {phaseLabel}
        </span>
        <ol className={s.phaseRow}>
          {PHASES.map((step) => {
            const active = step.id === phase;
            const stopped = stops?.has(step.id) ?? false;
            return (
              <li key={step.id}>
                <button
                  type="button"
                  className={s.phaseButton}
                  data-active={active || undefined}
                  data-stopped={stopped || undefined}
                  aria-label={step.label}
                  aria-current={active ? "step" : undefined}
                  aria-pressed={onToggleStop ? stopped : undefined}
                  onClick={() => onToggleStop?.(step.id)}
                  title={
                    onToggleStop
                      ? `${step.label}${stopped ? " (stop set)" : " (click to set stop)"}`
                      : step.label
                  }
                >
                  {step.id === "ending" && stopped ? (
                    <Shield size={15} strokeWidth={2} aria-hidden="true" />
                  ) : (
                    step.renderIcon()
                  )}
                </button>
              </li>
            );
          })}
        </ol>
      </div>
      {(primaryAction || secondaryAction) && (
        <div className={s.turnActionRow}>
          {secondaryAction && (
            <ObsidianButton
              variant="secondary"
              size="sm"
              disabled={secondaryAction.disabled}
              onClick={secondaryAction.onActivate}
            >
              {secondaryAction.label}
            </ObsidianButton>
          )}
          {primaryAction && (
            <button
              type="button"
              className={s.turnPrimaryTab}
              disabled={primaryAction.disabled}
              onClick={primaryAction.onActivate}
            >
              {primaryAction.label}
            </button>
          )}
        </div>
      )}
    </div>
  );
}
