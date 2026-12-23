import type { ReactElement, ReactNode } from "react";
import { Minus, Plus } from "@spellwake/ui/icons";
import {
  ActionButton,
  OriginalCardFace,
  QuantityControl,
  TextField,
} from "@spellwake/ui";
import { CompositedTriggerCard } from "./CompositedTriggerCard";
import { manaSymbols } from "../../match/seat-counters";
import { parseRulesInteger } from "../../match/decision-drafts";
import {
  decisionMana as manaFor,
  manaOrder,
  splitManaRows,
} from "../../match/decision-mana";
import { DecisionWorkspace, RulesText, type ChoiceFace } from "./DecisionStage";
import { useCardMove, type CardMove } from "./use-card-move";
import { handPosition } from "./hand-position";
import * as opening from "./opening.css";
import * as ui from "./decision-fields.css";
import type {
  PlayerChoice,
  PlayerDecision,
  PlayerTarget,
} from "@spellwake/application-contracts";

export type Domain<Kind extends PlayerDecision["domain"]["kind"]> = Extract<
  PlayerDecision["domain"],
  { kind: Kind }
>;
export type Shared = {
  /** What the question is about, where the game says. */
  subject: string | undefined;
  face?: ChoiceFace | null | undefined;
  cardFace?: (handle: string, label?: string) => ChoiceFace;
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

export function DecisionCardChoice({
  face,
  selected,
  disabled,
  onClick,
  index,
  oracleText,
  label,
  hint,
  move,
  hand,
}: {
  face: ChoiceFace;
  selected: boolean;
  disabled: boolean;
  onClick: () => void;
  index?: number | undefined;
  oracleText?: string | undefined;
  label?: string;
  hint?: string;
  move?: CardMove | undefined;
  hand?: { slot: number; count: number } | undefined;
}) {
  const movement = useCardMove(disabled ? undefined : move, onClick);
  const isCardVisual = Boolean(face.trigger || (!oracleText && face.src));
  return (
    <button
      type="button"
      className={hand ? opening.face : ui.piece}
      style={hand && handPosition(hand.slot, hand.count, true)}
      data-selectable={hand && !disabled ? true : undefined}
      data-order={index}
      data-print={isCardVisual}
      data-trigger-card={Boolean(face.trigger) || undefined}
      aria-label={label ?? face.name}
      aria-pressed={selected}
      disabled={disabled}
      title={
        move
          ? [hint ?? oracleText ?? face.trigger?.oracleText, move.reorder && "Drag to reorder"].filter(Boolean).join(" · ")
          : (hint ?? face.name)
      }
      {...movement}
    >
      {face.trigger ? (
        <CompositedTriggerCard spec={face.trigger} />
      ) : oracleText ? (
        <span className={ui.orderText}><RulesText text={oracleText} /></span>
      ) : face.src ? (
        <OriginalCardFace
          image={{ name: face.name, src: face.src, width: 488, height: 680 }}
        />
      ) : (
        face.name
      )}
      {index != null && <span className={ui.badge} data-position={index + 1} aria-hidden="true" />}
    </button>
  );
}

/** Visible cards selected as part of an uncommitted spell or activation. */
export function DraftCards({
  title, cards, selected, enabled, pending, onPick, onConfirm, onBack, onCancel, onUndo,
  confirmLabel = "Confirm",
}: {
  title: string;
  cards: readonly { id: string; face: ChoiceFace; disabled?: boolean }[];
  selected: readonly string[];
  enabled: boolean;
  pending: boolean;
  onPick: (id: string) => void;
  onConfirm: () => void;
  onBack?: (() => void) | undefined;
  onCancel: () => void;
  onUndo?: () => void;
  confirmLabel?: string;
}) {
  return (
    <DecisionWorkspace wide title={title} enabled={enabled} pending={pending}
      onConfirm={onConfirm} confirmLabel={confirmLabel} onCancel={onCancel} onBack={onBack}
      {...(onUndo && { onUndo })}>
      <CardZone title={`${selected.length} selected`}>
        {cards.map(({ id, face, disabled }) => (
          <DecisionCardChoice key={id} face={face} selected={selected.includes(id)}
            disabled={pending || !!disabled} onClick={() => onPick(id)} />
        ))}
      </CardZone>
    </DecisionWorkspace>
  );
}

export function CardZone({
  title,
  ariaLabel,
  children,
  controls,
  zone,
  hand = false,
  frameless = false,
}: {
  title: ReactNode;
  ariaLabel?: string | undefined;
  children: ReactNode;
  controls?: ReactNode;
  zone?: string;
  hand?: boolean;
  frameless?: boolean;
}) {
  return (
    <div
      className={hand ? ui.handZone : frameless ? ui.stackZone : ui.zone}
      data-card-zone={zone}
      role="group"
      aria-label={ariaLabel ?? (typeof title === "string" ? title : undefined)}
    >
      {frameless ? (
        <div className={ui.stackHeader}>
          <div className={ui.stackImprint}>Stack</div>
          {title && <div className={ui.stackOrderSub}>{title}</div>}
        </div>
      ) : (
        <div className={ui.zoneTitle}>{title}</div>
      )}
      <div className={hand ? opening.hand : ui.cards}>{children}</div>
      {controls && <div className={ui.controls}>{controls}</div>}
    </div>
  );
}
const allMana = Object.values(manaSymbols);
export function ColorChoices({
  options,
  value,
  onChange,
  disabled,
}: {
  options: readonly { id: string; label: string }[];
  value: string | null | undefined;
  onChange: (v: string) => void;
  disabled: boolean;
}) {
  const colors = options
    .map((option) => ({ ...option, mana: manaFor(option.label) }))
    .sort((a, b) => manaOrder(a.label, b.label));
  const wheel =
    colors.length === 5 &&
    colors.every((c, index) => c.mana === allMana[index]);
  return (
    <div className={ui.colors} data-wheel={wheel}>
      {colors.map(({ id, label, mana }, index) => {
        const angle = (index * 2 * Math.PI) / 5;
        return (
          <button
            key={id}
            type="button"
            aria-label={mana?.label.replace(" mana", "") ?? label}
            aria-pressed={value === id}
            disabled={disabled}
            onClick={() => onChange(id)}
            style={
              wheel
                ? {
                    left: 50 + 35 * Math.sin(angle) + "%",
                    top: 50 - 35 * Math.cos(angle) + "%",
                  }
                : undefined
            }
          >
            {mana ? (
              <img alt="" src={"/mana-symbols/" + mana.symbol + ".svg"} />
            ) : (
              label
            )}
          </button>
        );
      })}
    </div>
  );
}

type NumericProps = {
  label: string;
  value: string;
  minimum: string;
  maximum?: string;
  onChange: (value: string) => void;
  disabled: boolean;
};
export function NumberChoice({
  label,
  value,
  minimum,
  maximum,
  onChange,
  disabled,
}: NumericProps) {
  const amount = parseRulesInteger(value);
  const low = BigInt(minimum);
  const high = maximum === undefined ? null : BigInt(maximum);
  return (
    <Amount
      label={label}
      disabled={disabled}
      less={amount !== null && amount > low}
      more={amount !== null && (high === null || amount < high)}
      onStep={(delta) => onChange(String((amount ?? low) + BigInt(delta)))}
    >
      <TextField
        label={label}
        hideLabel
        type="text"
        inputMode={low < 0n ? "text" : "numeric"}
        value={value}
        disabled={disabled}
        onValueChange={onChange}
        treatment="compact-form"
      />
    </Amount>
  );
}

function Amount({
  label,
  disabled,
  less,
  more,
  onStep,
  children,
  value,
  setAmount,
  color,
}: {
  label: string;
  disabled: boolean;
  less: boolean;
  more: boolean;
  onStep: (delta: -1 | 1) => void;
  children?: ReactNode;
  value?: string | number;
  setAmount?: ((text: string) => void) | undefined;
  color?: string | undefined;
}) {
  const mana = color && manaFor(color);
  return (
    <div className={ui.quantity}>
      {mana ? (
        <img
          alt={mana.label}
          className={ui.symbol}
          src={"/mana-symbols/" + mana.symbol + ".svg"}
        />
      ) : (
        <span>{label}</span>
      )}
      {value !== undefined ? (
        <QuantityControl
          label={label}
          value={value}
          {...(setAmount ? { edit: { draft: String(value), onChange: setAmount } } : {})}
          treatment="joined"
          disabled={disabled}
          canDecrease={less}
          canIncrease={more}
          onDecrease={() => onStep(-1)}
          onIncrease={() => onStep(1)}
        />
      ) : (
        <span className={ui.adjust}>
          <ActionButton
            aria-label={`One fewer: ${label}`}
            icon={<Minus />}
            disabled={disabled || !less}
            onClick={() => onStep(-1)}
          />
          {children}
          <ActionButton
            aria-label={`One more: ${label}`}
            icon={<Plus />}
            disabled={disabled || !more}
            onClick={() => onStep(1)}
          />
        </span>
      )}
    </div>
  );
}
export function Stepper({
  label,
  value,
  setAmount,
  most,
  least = 0,
  canAdd,
  disabled,
  onStep,
  color,
}: {
  label: string;
  value: number | string;
  setAmount?: (text: string) => void;
  most: number | string;
  least?: number;
  canAdd: boolean;
  disabled: boolean;
  onStep: (delta: 1 | -1) => void;
  color?: string;
}): ReactElement {
  return (
    <Amount
      label={label}
      color={color}
      disabled={disabled}
      setAmount={setAmount}
      less={BigInt(value) > BigInt(least)}
      more={canAdd && BigInt(value) < BigInt(most)}
      onStep={onStep}
      value={value}
    />
  );
}

export function ManaSplit({
  colors,
  value,
  minimum,
  maximum,
  onChange,
  disabled,
}: Omit<NumericProps, "label" | "maximum"> & {
  colors: readonly string[];
  maximum: string;
}) {
  const rows = splitManaRows(colors, value, minimum, maximum);
  return (
    <>
      {rows.map(({ index, color, amount, less, more }) => (
        <Amount
          key={index}
          color={color}
          label={manaName(color) + " mana"}
          disabled={disabled}
          less={less !== null}
          more={more !== null}
          onStep={(delta) => {
            const result = delta === 1 ? more : less;
            if (result !== null) onChange(result);
          }}
          value={amount.toString()}
        />
      ))}
      <div className={ui.total} aria-live="polite">
        Total{" "}
        {rows.map(({ amount, color, index }) => {
          const mana = manaFor(color);
          if (amount === 0n) return null;
          if (!mana)
            return (
              <span key={index}>
                {amount.toString()} {manaName(color)}
              </span>
            );
          return (
            <span key={index}>
              {amount > 8n ? amount.toString() + " × " : null}
              {Array.from(
                { length: amount > 8n ? 1 : Number(amount) },
                (_, i) => (
                  <img
                    key={i}
                    alt={mana.label}
                    src={"/mana-symbols/" + mana.symbol + ".svg"}
                  />
                ),
              )}
            </span>
          );
        })}
      </div>
    </>
  );
}

export function AllocationTotal({
  assigned,
  total,
  unit = "assigned",
}: {
  assigned: number;
  total: number;
  unit?: string;
}) {
  return (
    <output className={ui.total}>
      {assigned} / {total} {unit}
    </output>
  );
}
