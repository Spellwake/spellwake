import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { ActionButton, OriginalCardFace } from "@spellwake/ui";
import { Check, Minus, Plus } from "@spellwake/ui/icons";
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
  face?: { name: string; src?: string | null | undefined } | null | undefined;
  choices: readonly StageChoice[];
  selected?: readonly string[];
  focusId?: string | null | undefined;
  pending?: boolean;
  onChoose: (id: string) => void;
  onRemove?: ((id: string) => void) | undefined;
  onBack?: (() => void) | undefined;
  onCancel?: (() => void) | undefined;
  next?:
    | { enabled: boolean; onActivate: () => void; label?: string }
    | null
    | undefined;
};

/** Keep the native modal open during a peek so the exposed table stays read-only. */
export function DecisionStage({
  title,
  face,
  choices,
  selected = [],
  focusId,
  pending = false,
  onChoose,
  onRemove,
  onBack,
  onCancel,
  next,
}: StageProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  const lastControl = useRef<HTMLButtonElement | null>(null);
  const initialFocus = useRef(focusId);
  const [peeking, setPeeking] = useState(false);
  useLayoutEffect(() => {
    const node = dialog.current;
    if (!node) return;
    node.showModal();
    const buttons = node.querySelectorAll<HTMLButtonElement>(
      "button[data-choice]:enabled",
    );
    const initial = Array.from(buttons).find(
      (button) => button.dataset.choice === initialFocus.current,
    );
    (initial ?? buttons[0])?.focus();
    return () => node.close();
  }, []);

  useLayoutEffect(() => {
    if (
      !peeking &&
      lastControl.current?.isConnected &&
      !lastControl.current.disabled
    )
      lastControl.current.focus({ preventScroll: true });
  }, [peeking]);

  const cancel = () => {
    if (peeking) setPeeking(false);
    else if (!pending) (onBack ?? onCancel)?.();
  };
  const multi = Boolean(next || onRemove);
  const hasCard = !!face?.src;
  const labels = new Map(choices.map(({ id, label }) => [id, label]));
  const actions = (
    <div className={s.actions}>
      {onBack && (
        <ActionButton disabled={pending} onClick={onBack}>
          Back
        </ActionButton>
      )}
      {onCancel && (
        <ActionButton disabled={pending} onClick={onCancel}>
          Cancel
        </ActionButton>
      )}
      {next && (
        <ActionButton
          className={s.next}
          disabled={pending || !next.enabled}
          onClick={next.onActivate}
        >
          {next.label ?? "Next"}
        </ActionButton>
      )}
    </div>
  );
  return (
    <dialog
      ref={dialog}
      aria-label={peeking ? "View battlefield" : title}
      className={s.stage}
      data-peeking={peeking}
      onCancel={(event) => {
        event.preventDefault();
        cancel();
      }}
      onKeyDown={(event) => event.stopPropagation()}
    >
      <div
        className={s.content}
        aria-hidden={peeking}
        onFocusCapture={(event) => {
          if (event.target instanceof HTMLButtonElement)
            lastControl.current = event.target;
        }}
      >
        <h1 className={s.heading}>{title}</h1>
        <div
          className={s.comparison}
          data-has-card={hasCard}
          data-many={choices.length >= 4}
          data-multi={multi}
        >
          {face?.src && (
            <div className={s.card}>
              <OriginalCardFace
                image={{
                  src: face.src,
                  name: face.name,
                  width: 488,
                  height: 680,
                }}
              />
            </div>
          )}
          <div className={s.right}>
            <div className={s.scroll}>
              {!hasCard && face?.name && (
                <p className={s.sourceName}>{face.name}</p>
              )}
              {choices.map(
                ({ id, label, cost, disabled, unavailableReason }) => {
                  const count = selected.filter((pick) => pick === id).length;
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
                        aria-pressed={
                          multi && !onRemove ? count > 0 : undefined
                        }
                        onClick={() => onChoose(id)}
                      >
                        <span>
                          {cost != null && (
                            <>
                              <strong>{cost}</strong> —{" "}
                            </>
                          )}
                          {label}
                          {unavailableReason && (
                            <small className={s.reason}>
                              {unavailableReason}
                            </small>
                          )}
                        </span>
                        {multi && !onRemove && <Check aria-hidden="true" />}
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
                          <span>{count}</span>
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
                },
              )}
              {multi && selected.length > 0 && (
                <ol
                  className={s.order}
                  aria-label="Selected modes"
                  aria-live="polite"
                >
                  {selected.map((id, index) => (
                    <li key={index}>
                      <span aria-hidden="true">{index + 1}</span>
                      {labels.get(id)}
                    </li>
                  ))}
                </ol>
              )}
            </div>
            {multi && actions}
          </div>
        </div>
        {!multi && actions}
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
