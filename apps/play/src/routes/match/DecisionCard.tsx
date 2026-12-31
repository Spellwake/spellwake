import {
  createContext,
  useContext,
  useEffect,
  useId,
  useRef,
  type CSSProperties,
  type ReactElement,
  type ReactNode,
  type WheelEvent as ReactWheelEvent,
} from "react";
import { ChevronLeft, ChevronRight } from "@spellwake/ui/icons";
import { resolveCardCursor } from "@spellwake/game-scene";
import { QuantityControl } from "@spellwake/ui";
import { manaSymbols } from "../../match/seat-counters";
import { parseRulesInteger } from "../../match/decision-drafts";
import {
  decisionMana as manaFor,
  manaOrder,
  splitManaRows,
} from "../../match/decision-mana";
import { DecisionWorkspace, RulesText, type ChoiceFace } from "./DecisionStage";
import {
  usePhysicalCardMove,
  usePhysicalDecisionHost,
  type PhysicalCardMove,
} from "./PhysicalDecisionHost";
import { handPosition } from "./hand-position";
import * as opening from "./opening.css";
import * as ui from "./decision-fields.css";
import type {
  PlayerChoice,
  PlayerDecision,
  PlayerTarget,
} from "@spellwake/application-contracts";

type CardMove = PhysicalCardMove;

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

const DecisionZoneContext = createContext<{ id: string; label: string }>({
  id: "default",
  label: "Cards",
});

export function DecisionCardChoice({
  face,
  selected,
  disabled,
  onClick,
  index,
  orderPosition,
  oracleText,
  label,
  hint,
  move,
  hand,
  cardKey,
  zoneId,
}: {
  face: ChoiceFace;
  selected: boolean;
  disabled: boolean;
  onClick: () => void;
  index?: number | undefined;
  orderPosition?: number | undefined;
  oracleText?: string | undefined;
  label?: string;
  hint?: string;
  move?: CardMove | undefined;
  hand?: { slot: number; count: number } | undefined;
  cardKey?: string | undefined;
  zoneId?: string | undefined;
}) {
  const host = usePhysicalDecisionHost();
  const hostActive = Boolean(host?.active);
  const registerCard = host?.registerCard;
  const defaultDeck = host?.defaultDeck;
  const zoneCtx = useContext(DecisionZoneContext);
  const autoKey = useId();
  const resolvedZoneId = zoneId ?? zoneCtx.id;
  const resolvedKey = cardKey ?? `${resolvedZoneId}:${face.name}:${orderPosition ?? index ?? 0}:${autoKey}`;
  const movement = usePhysicalCardMove(
    resolvedKey,
    disabled ? undefined : move,
    onClick,
  );
  const isCardVisual = Boolean(face.trigger || (!oracleText && face.src));
  const usePhysical3D = Boolean(hostActive && !oracleText);
  const slot = usePhysical3D ? host?.layout?.slotsByKey.get(resolvedKey) : undefined;
  const triggerSpec = face.trigger;
  const triggerSignature = triggerSpec
    ? `${triggerSpec.name}|${triggerSpec.typeLine}|${triggerSpec.oracleText}|${triggerSpec.artUrl ?? ""}|${triggerSpec.artist ?? ""}|${triggerSpec.manaCost ?? ""}|${triggerSpec.frameAccent ?? ""}|${triggerSpec.colorIndicator?.join(",") ?? ""}|${triggerSpec.isLegendary ? "1" : "0"}`
    : "";
  const triggerSpecRef = useRef(triggerSpec);
  triggerSpecRef.current = triggerSpec;

  const printSig = face.print
    ? `${face.print.finish}|${face.print.borderColor ?? ""}|${face.print.neonColor ?? ""}|${face.print.patternKind ?? ""}|${face.print.originalFrame ?? ""}|${face.print.squareCorners ? "1" : "0"}|${face.print.serialNumber ?? ""}`
    : "";
  const facePrintRef = useRef(face.print);
  facePrintRef.current = face.print;

  useEffect(() => {
    if (!hostActive || !registerCard || !usePhysical3D) return;
    return registerCard({
      zoneId: resolvedZoneId,
      zoneLabel: zoneCtx.label,
      index: orderPosition ?? index ?? hand?.slot ?? 0,
      card: {
        key: resolvedKey,
        visualId: face.faceDown ? undefined : face.visualId,
        faceUrl: face.faceDown ? undefined : (face.src ?? undefined),
        backFaceUrl: face.faceDown ? undefined : face.backFaceUrl,
        faceDown: Boolean(face.faceDown),
        print: face.faceDown ? undefined : facePrintRef.current,
        fallback: {
          name: face.name,
          rulesText: face.rulesText ?? triggerSpecRef.current?.oracleText,
        },
        deck: defaultDeck,
        selected,
        disabled,
        orderIndex: index != null ? index + 1 : undefined,
        rim: selected ? "gold" : null,
      },
      triggerSpec: triggerSpecRef.current,
    });
  }, [
    hostActive,
    registerCard,
    defaultDeck,
    usePhysical3D,
    resolvedZoneId,
    zoneCtx.label,
    orderPosition,
    index,
    hand?.slot,
    resolvedKey,
    face.visualId,
    face.src,
    face.backFaceUrl,
    face.faceDown,
    face.name,
    face.rulesText,
    printSig,
    triggerSignature,
    selected,
    disabled,
  ]);

  const stageOffsetX = host?.stageOffset.left ?? 0;
  const stageOffsetY = host?.stageOffset.top ?? 0;
  const slotStyle: CSSProperties | undefined = slot
    ? {
        left: `${stageOffsetX + slot.stageCenterX - slot.stageWidth / 2}px`,
        top: `${stageOffsetY + slot.stageCenterY - slot.stageHeight / 2}px`,
        width: `${slot.stageWidth}px`,
        height: `${slot.stageHeight}px`,
        zIndex: slot.depthOrder,
        display: slot.visible ? undefined : "none",
      }
    : hand
      ? handPosition(hand.slot, hand.count, true)
      : undefined;

  const isDraggingThis = host?.activeDragKey === resolvedKey;

  return (
    <button
      type="button"
      className={hand && !slot ? opening.face : ui.piece}
      style={slotStyle}
      data-selectable={hand && !disabled ? true : undefined}
      data-order={index}
      data-print={isCardVisual}
      data-physical-decision-card={usePhysical3D ? resolvedKey : undefined}
      data-physical-slot={slot ? "true" : undefined}
      data-trigger-card={Boolean(face.trigger) || undefined}
      data-card-cursor={resolveCardCursor({
        targetKind: "card",
        held: isDraggingThis,
        disabled,
      })}
      aria-label={label ?? face.name}
      aria-pressed={selected}
      disabled={disabled}
      title={
        move
          ? [hint ?? oracleText ?? face.trigger?.oracleText, move.reorder && "Drag to reorder"].filter(Boolean).join(" · ")
          : (hint ?? face.name)
      }
      onPointerEnter={() => {
        if (usePhysical3D) host?.setHover(resolvedKey);
      }}
      onPointerLeave={() => {
        if (usePhysical3D) host?.setHover(null);
      }}
      onFocus={() => {
        if (usePhysical3D) host?.setFocus(resolvedKey);
      }}
      onBlur={() => {
        if (usePhysical3D) host?.setFocus(null);
      }}
      {...movement}
    >
      {usePhysical3D ? (
        <span className={ui.srOnlyName}>{face.name}</span>
      ) : oracleText ? (
        <span className={ui.orderText}><RulesText text={oracleText} /></span>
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
      <CardZone title={null}>
        {cards.map(({ id, face, disabled }, idx) => (
          <DecisionCardChoice key={id} cardKey={id} orderPosition={idx} face={face} selected={selected.includes(id)}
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
  const host = usePhysicalDecisionHost();
  const hostActive = Boolean(host?.active);
  const registerZone = host?.registerZone;
  const autoZoneId = useId();
  const resolvedZoneId = zone ?? autoZoneId;
  const resolvedLabel =
    ariaLabel ?? (typeof title === "string" ? title : resolvedZoneId);

  useEffect(() => {
    if (!hostActive || !registerZone) return;
    return registerZone(resolvedZoneId, resolvedLabel);
  }, [hostActive, registerZone, resolvedZoneId, resolvedLabel]);

  const zoneRect = host?.hasPhysicalCards
    ? host.layout?.zonesById.get(resolvedZoneId)
    : undefined;
  const stageOffsetX = host?.stageOffset.left ?? 0;
  const stageOffsetY = host?.stageOffset.top ?? 0;
  const currentScroll = host?.getZoneScroll(resolvedZoneId) ?? 0;
  const nudgeScroll = (delta: number) => {
    if (!host || !zoneRect || zoneRect.maxScroll <= 0) return;
    host.setZoneScroll(
      resolvedZoneId,
      Math.max(0, Math.min(zoneRect.maxScroll, Math.round(currentScroll + delta))),
    );
  };

  const handleWheel = (event: ReactWheelEvent<HTMLDivElement>) => {
    if (!host || !zoneRect || zoneRect.maxScroll <= 0 || event.ctrlKey) return;
    event.stopPropagation();
    const raw =
      Math.abs(event.deltaX) > Math.abs(event.deltaY)
        ? event.deltaX
        : event.deltaY;
    const px = raw * (event.deltaMode ? 32 : 1);
    const current = host.getZoneScroll(resolvedZoneId);
    const next = Math.max(
      0,
      Math.min(zoneRect.maxScroll, current + px / 120),
    );
    host.setZoneScroll(resolvedZoneId, next);
  };

  return (
    <DecisionZoneContext.Provider
      value={{ id: resolvedZoneId, label: resolvedLabel }}
    >
      <div
        className={hand && !zoneRect ? ui.handZone : frameless ? ui.stackZone : ui.zone}
        data-card-zone={resolvedZoneId}
        data-physical-zone={zoneRect ? "true" : undefined}
        style={
          zoneRect
            ? {
                left: `${stageOffsetX + zoneRect.left}px`,
                top: `${stageOffsetY + zoneRect.top}px`,
                width: `${zoneRect.width}px`,
                height: `${zoneRect.height}px`,
              }
            : undefined
        }
        onWheel={zoneRect && zoneRect.maxScroll > 0 ? handleWheel : undefined}
        role="group"
        aria-label={ariaLabel ?? (typeof title === "string" ? title : undefined)}
      >
        {frameless ? (
          <div className={ui.stackHeader}>
            <div className={ui.stackImprint}>Stack</div>
            {title && <div className={ui.stackOrderSub}>{title}</div>}
          </div>
        ) : title ? (
          <div className={ui.zoneTitle}>{title}</div>
        ) : null}
        <div className={hand && !zoneRect ? opening.hand : ui.cards}>{children}</div>
        {zoneRect && zoneRect.maxScroll > 0 && (
          <>
            {currentScroll > 0.05 && (
              <button
                type="button"
                className={ui.zoneScrollBtn}
                data-dir="prev"
                aria-label="Scroll cards left"
                onClick={() => nudgeScroll(-1)}
              >
                <ChevronLeft size={18} aria-hidden="true" />
              </button>
            )}
            {currentScroll < zoneRect.maxScroll - 0.05 && (
              <button
                type="button"
                className={ui.zoneScrollBtn}
                data-dir="next"
                aria-label="Scroll cards right"
                onClick={() => nudgeScroll(1)}
              >
                <ChevronRight size={18} aria-hidden="true" />
              </button>
            )}
          </>
        )}
        {controls && <div className={ui.controls}>{controls}</div>}
      </div>
    </DecisionZoneContext.Provider>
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
      value={value}
      setAmount={onChange}
      inputMode={low < 0n ? "text" : "numeric"}
      disabled={disabled}
      less={amount !== null && amount > low}
      more={amount !== null && (high === null || amount < high)}
      onStep={(delta) => onChange(String((amount ?? low) + BigInt(delta)))}
    />
  );
}

function Amount({
  label,
  disabled,
  less,
  more,
  onStep,
  value,
  setAmount,
  inputMode,
  color,
}: {
  label: string;
  disabled: boolean;
  less: boolean;
  more: boolean;
  onStep: (delta: -1 | 1) => void;
  value: string | number;
  setAmount?: ((text: string) => void) | undefined;
  inputMode?: "numeric" | "text" | "decimal" | undefined;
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
      <QuantityControl
        label={label}
        value={value}
        {...(setAmount
          ? {
              edit: {
                draft: String(value),
                onChange: setAmount,
                ...(inputMode ? { inputMode } : {}),
              },
            }
          : {})}
        size="sm"
        disabled={disabled}
        canDecrease={less}
        canIncrease={more}
        onDecrease={() => onStep(-1)}
        onIncrease={() => onStep(1)}
      />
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
  assigned: number | bigint | string;
  total: number | bigint | string;
  unit?: string;
}) {
  return (
    <output className={ui.total}>
      {String(assigned)} / {String(total)} {unit}
    </output>
  );
}
