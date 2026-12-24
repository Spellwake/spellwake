import { useContext, useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { DecisionConnection } from "./decision-connection";
import { usePhysicalDecisionHost } from "./PhysicalDecisionHost";
import { ActionButton } from "@spellwake/ui";
import {
  CompositedTriggerCard,
  type CompositedTriggerCardSpec,
} from "./CompositedTriggerCard";
import { Check, Minus, Plus, SkipForward, Undo2 } from "@spellwake/ui/icons";
import * as hud from "./match-hud.css";
import { manaSymbolUrl } from "@spellwake/card-renderer/mana-symbols";
import { manaSymbols } from "../../match/seat-counters";
import * as s from "./decision-stage.css";

export type StageChoice = {
  id: string;
  label: string;
  cost?: ReactNode;
  disabled?: boolean;
  unavailableReason?: string | undefined;
};

type StageProps = {
  title: string;
  face?:
    | {
        name: string;
        rulesText?: string | undefined;
        src?: string | null | undefined;
        trigger?: CompositedTriggerCardSpec | undefined;
      }
    | null
    | undefined;
  details?: ReactNode;
  choices: readonly StageChoice[];
  selected?: readonly string[];
  focusId?: string | null | undefined;
  pending?: boolean;
  onChoose: (id: string) => void;
  onUndo?: (() => void) | null;
  onRemove?: ((id: string) => void) | undefined;
  onBack?: (() => void) | undefined;
  onCancel?: (() => void) | undefined;
  next?:
    | { enabled: boolean; onActivate: () => void; label?: string }
    | null
    | undefined;
};

export type ChoiceFace = NonNullable<StageProps["face"]>;

type WorkspaceProps = Pick<
  StageProps,
  "title" | "face" | "pending" | "onCancel" | "onBack" | "focusId"
> & {
  children: ReactNode;
  wide?: boolean;
  many?: boolean;
  enabled: boolean;
  onConfirm: () => void;
  confirmLabel?: string;
  label?: string;
  onUndo?: (() => void) | null;
  onSkip?: (() => void) | undefined;
  cancelCast?: boolean;
};

/** Preserve input focus, draft and scroll while the live table is read-only. */
export function DecisionWorkspace({
  title,
  face,
  pending = false,
  onCancel,
  onBack,
  focusId,
  children,
  wide = false,
  many = false,
  enabled,
  onConfirm,
  confirmLabel = "Confirm",
  label,
  onUndo,
  onSkip,
  cancelCast = false,
}: WorkspaceProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const connection = useContext(DecisionConnection);
  const physicalHost = usePhysicalDecisionHost();
  const lastControl = useRef<HTMLButtonElement | HTMLInputElement | null>(null);
  const initialFocus = useRef(focusId);
  const [peeking, setPeeking] = useState(false);
  useEffect(() => {
    physicalHost?.setPeeking(peeking);
    return () => physicalHost?.setPeeking(false);
  }, [physicalHost, peeking]);
  useLayoutEffect(() => {
    const node = dialog.current;
    if (!node) return;
    if (peeking) {
      if (node.open) node.close();
      node.show();
      return;
    }
    if (node.open) node.close();
    node.showModal();
    if (
      lastControl.current?.isConnected &&
      !lastControl.current.disabled
    ) {
      lastControl.current.focus({ preventScroll: true });
      return;
    }
    const buttons = node.querySelectorAll<HTMLButtonElement>(
      "button[data-choice]:enabled",
    );
    const initial = Array.from(buttons).find(
      (button) => button.dataset.choice === initialFocus.current,
    );
    if (initial) initial.focus();
    else if (!(document.activeElement instanceof HTMLInputElement))
      buttons[0]?.focus();
  }, [peeking]);

  useLayoutEffect(() => {
    const node = dialog.current;
    return () => {
      if (node?.open) node.close();
    };
  }, []);

  const cancel = () => {
    if (peeking) setPeeking(false);
    else if (!pending) (onBack ?? onCancel)?.();
  };

  const hasCard = !wide && (!!face?.trigger || !!face?.src);
  const subjectKey = useId();
  const usePhysicalSubject = Boolean(hasCard && physicalHost?.active);
  useEffect(() => {
    if (!usePhysicalSubject || !physicalHost || !face) return;
    return physicalHost.registerCard({
      zoneId: "subject",
      zoneLabel: title,
      index: 0,
      card: {
        key: `subject:${subjectKey}`,
        faceUrl: face.src ?? undefined,
        fallback: {
          name: face.name,
          rulesText: face.rulesText ?? face.trigger?.oracleText,
        },
        deck: physicalHost.defaultDeck,
      },
      triggerSpec: face.trigger,
    });
  }, [
    usePhysicalSubject,
    physicalHost,
    title,
    subjectKey,
    face?.src,
    face?.name,
    face?.rulesText,
    face?.trigger,
  ]);
  return (
    <dialog
      ref={dialog}
      aria-label={peeking ? "View battlefield" : (label ?? title)}
      data-decision-stage="true"
      data-physical-cards={physicalHost?.hasPhysicalCards ? "true" : undefined}
      data-dragging={physicalHost?.activeDragKey ? "true" : undefined}
      className={s.stage}
      data-peeking={peeking}
      onCancel={(event) => {
        event.preventDefault();
        cancel();
      }}
      onKeyDown={(event) => {
        event.stopPropagation();
        if (
          onUndo !== undefined && !peeking &&
          (event.metaKey || event.ctrlKey) && !event.shiftKey &&
          event.key.toLowerCase() === "z" &&
          !(event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement)
        ) {
          event.preventDefault();
          if (!pending && connection === "live") onUndo?.();
        }
      }}
    >
      <div
        className={s.content}
        aria-hidden={peeking}
        inert={peeking}
        onFocusCapture={(event) => {
          if (
            event.target instanceof HTMLButtonElement ||
            event.target instanceof HTMLInputElement
          )
            lastControl.current = event.target;
        }}
      >
        <h1 className={s.heading} data-long={title.length > 28}>
          {title}
        </h1>
        <div
          className={s.comparison}
          data-has-card={hasCard}
          data-many={many}
          data-wide={wide}
        >
          {hasCard && usePhysicalSubject ? (
            <div className={s.card} data-physical-decision-card={`subject:${subjectKey}`} aria-label={face?.name} />
          ) : hasCard && face?.trigger ? (
            <div className={s.card}>
              <CompositedTriggerCard spec={face.trigger} />
            </div>
          ) : hasCard && face?.src ? (
            <div className={s.card}>
              <p className={s.sourceName}>{face.name}</p>
            </div>
          ) : null}
          {wide ? (
            children
          ) : (
            <div className={s.scroll}>
              {!hasCard && face?.name && (
                <p className={s.sourceName}>{face.name}</p>
              )}
              {children}
            </div>
          )}
        </div>
        <div
          className={s.actions}
          data-reversible={
            connection !== "ended" && (onUndo !== undefined || !!onSkip)
              ? true
              : undefined
          }
        >
          {onBack && (
            <ActionButton
              className={s.cancel}
              disabled={pending}
              onClick={onBack}
            >
              Back
            </ActionButton>
          )}
          {onCancel && (
            <ActionButton
              className={s.cancel}
              disabled={pending}
              onClick={onCancel}
            >
              Cancel
            </ActionButton>
          )}
          {connection === "ended" ? (
            <span role="status">Table connection ended</span>
          ) : (
            <ActionButton
              className={s.next}
              disabled={!enabled || pending || connection !== "live"}
              onClick={onConfirm}
            >
              {connection === "reconnecting" ? "Reconnecting…" : confirmLabel}
            </ActionButton>
          )}
          {onUndo !== undefined && (!onSkip || onUndo) && connection !== "ended" && (
            <button
              type="button"
              className={hud.skipBtn}
              aria-label="Undo last move"
              aria-keyshortcuts="Control+z Meta+z"
              title="Undo last move (Ctrl+Z)"
              disabled={!onUndo || pending || connection !== "live"}
              onClick={() => onUndo?.()}
            >
              <Undo2 size={20} aria-hidden="true" />
            </button>
          )}
          {onSkip && !onUndo && connection !== "ended" && (
            <button
              type="button"
              className={hud.skipBtn}
              aria-label={cancelCast ? "Cancel cast" : "Skip payment"}
              title={cancelCast ? "Cancel cast" : "Skip payment"}
              disabled={pending || connection !== "live"}
              onClick={onSkip}
            >
              {cancelCast ? <Undo2 size={20} aria-hidden="true" /> : <SkipForward size={20} aria-hidden="true" />}
            </button>
          )}
        </div>
      </div>
      <ActionButton
        treatment="compact-form"
        className={s.peek}
        onClick={() => setPeeking((value) => !value)}
      >
        {peeking ? "Return to choice" : "View battlefield"}
      </ActionButton>
    </dialog>
  );
}

/** Render only the mana glyphs present in the approved runtime set. */
export function RulesText({ text }: { text: string }) {
  return (
    <>
      {text.split(/(\{[^{}]+\})/g).map((part, index) => {
        const mana = Object.values(manaSymbols).find(
          (m) => part.toUpperCase() === "{" + m.symbol + "}",
        );
        const symbol =
          !mana && part.startsWith("{") ? manaSymbolUrl(part) : null;
        if (!symbol && /^\{\d+\}$/.test(part)) {
          const amount = part.slice(1, -1);
          return <span key={index} className={s.numericMana} role="img"
            aria-label={amount + " generic mana"}>{amount}</span>;
        }
        return symbol ? (
          <img
            key={index}
            className={s.mana}
            src={symbol}
            alt={
              part === "{T}"
                ? "Tap"
                : part === "{Q}"
                  ? "Untap"
                  : /^\{\d+\}$/.test(part)
                    ? `${part.slice(1, -1)} generic mana`
                    : part.slice(1, -1)
            }
          />
        ) : mana ? (
          <img
            key={index}
            className={s.mana}
            src={"/mana-symbols/" + mana.symbol + ".svg"}
            alt={mana.label}
          />
        ) : (
          part
        );
      })}
    </>
  );
}

export function ChoiceText({ cost, label }: Pick<StageChoice, "cost" | "label">) {
  return (
    <>
      {cost != null && (
        <>
          <strong>
            {typeof cost === "string" ? <RulesText text={cost} /> : cost}
          </strong>
          :{" "}
        </>
      )}
      <RulesText text={label} />
    </>
  );
}

/** Single picks stay editable until confirmation, just like multiple picks. */
export function DecisionStage({
  title,
  face,
  details,
  choices,
  selected = [],
  focusId,
  pending = false,
  onChoose,
  onRemove,
  onUndo,
  onBack,
  onCancel,
  next,
}: StageProps) {
  const [single, setSingle] = useState(selected[0]);
  const picked = next ? selected : single != null ? [single] : [];
  const current = choices.find(
    (choice) =>
      choice.id === single && !choice.disabled && !choice.unavailableReason,
  );
  return (
    <DecisionWorkspace
      title={title}
      face={face}
      pending={pending}
      {...(onUndo !== undefined && { onUndo })}
      onBack={onBack}
      onCancel={onCancel}
      focusId={focusId}
      many={choices.length >= 4}
      enabled={next?.enabled ?? !!current}
      onConfirm={() => {
        if (next) next.onActivate();
        else if (current) onChoose(current.id);
      }}
    >
      {details}
      <DecisionChoiceRows choices={choices} picked={picked} pending={pending}
        onChoose={next ? onChoose : setSingle} onRemove={onRemove} />
    </DecisionWorkspace>
  );
}

/** Both in-place casting and blocking decisions use the same selectable rows. */
export function DecisionChoiceRows({
  choices, picked, onChoose, onRemove, pending = false,
}: Pick<StageProps, "choices" | "onChoose" | "onRemove" | "pending"> & { picked: readonly string[] }) {
  return (
    <>
      {choices.map(({ id, label, cost, disabled, unavailableReason }) => {
        const count = picked.filter((pick) => pick === id).length;
        const inactive = pending || disabled || !!unavailableReason;
        return (
          <div
            className={s.option}
            key={id}
            data-picked={count > 0}
            data-repeat={!!onRemove}
          >
            <button
              type="button"
              data-choice={id}
              className={s.effect}
              disabled={inactive}
              aria-pressed={!onRemove ? count > 0 : undefined}
              onClick={() => onChoose(id)}
            >
              <span>
                <ChoiceText cost={cost} label={label} />
                {unavailableReason && (
                  <small className={s.reason}>{unavailableReason}</small>
                )}
              </span>
              {!onRemove && <Check aria-hidden="true" />}
            </button>
            {onRemove && (
              <div className={s.stepper}>
                <button
                  type="button"
                  data-choice={id}
                  aria-label={`One fewer: ${label}`}
                  disabled={pending || !count}
                  onClick={() => onRemove(id)}
                >
                  <Minus />
                </button>
                <span aria-live="polite" aria-atomic="true">{count}</span>
                <button
                  type="button"
                  aria-label={`One more: ${label}`}
                  disabled={inactive}
                  onClick={() => onChoose(id)}
                >
                  <Plus />
                </button>
              </div>
            )}
          </div>
        );
      })}
    </>
  );
}
