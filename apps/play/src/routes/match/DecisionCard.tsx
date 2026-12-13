import type { ReactElement, ReactNode } from "react";
import { Minus, Plus } from "@spellwake/ui/icons";
import { ActionButton } from "@spellwake/ui";
import type { PlayerChoice, PlayerDecision, PlayerTarget } from "@spellwake/application-contracts";
import * as s from "./match.css";

export type Domain<Kind extends PlayerDecision["domain"]["kind"]> = Extract<
  PlayerDecision["domain"],
  { kind: Kind }
>;
export type Shared = {
  /** What the question is about, where the game says. */
  subject: string | undefined;
  pending: boolean;
  onChoose: (response: PlayerChoice) => void;
};
export type Names = {
  nameOf: (handle: string) => string;
  labelOf: (target: PlayerTarget) => string;
  seatNameOf: (seatId: string) => string;
};

const MANA_NAMES: Record<string, string> = {
  white: "White",
  blue: "Blue",
  black: "Black",
  red: "Red",
  green: "Green",
  colourless: "Colorless",
};
export const manaName = (color: string): string =>
  MANA_NAMES[color] ?? color.charAt(0).toUpperCase() + color.slice(1);
export const range = (least: number, most: number): string =>
  least === most
    ? String(most)
    : least === 0
      ? `up to ${most}`
      : `${least} to ${most}`;

export function Card({
  label,
  title,
  subject,
  children,
}: {
  label: string;
  title: string;
  subject: string | undefined;
  children: ReactNode;
}): ReactElement {
  return (
    <div className={s.decisionCard} role="region" aria-label={label}>
      <p className={s.decisionTitle}>
        {title}
        {subject ? ` · ${subject}` : ""}
      </p>
      {children}
    </div>
  );
}

/** One amount with a button either side, said as "2 of 5". */
export function Stepper({
  label,
  value,
  most,
  least = 0,
  canAdd,
  disabled,
  onStep,
}: {
  label: string;
  value: number;
  most: number;
  least?: number;
  canAdd: boolean;
  disabled: boolean;
  onStep: (delta: 1 | -1) => void;
}): ReactElement {
  return (
    <div className={s.decisionRow} role="group" aria-label={label}>
      <span className={s.decisionLabel}>{label}</span>
      <span className={s.decisionControls}>
        <ActionButton
          aria-label={`One fewer: ${label}`}
          icon={<Minus />}
          disabled={disabled || value <= least}
          onClick={() => onStep(-1)}
        />
        <span className={s.decisionAmount} aria-live="polite">
          {value} of {most}
        </span>
        <ActionButton
          aria-label={`One more: ${label}`}
          icon={<Plus />}
          disabled={disabled || !canAdd || value >= most}
          onClick={() => onStep(1)}
        />
      </span>
    </div>
  );
}
