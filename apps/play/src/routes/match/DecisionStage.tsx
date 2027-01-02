import { useContext, useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { DecisionConnection } from "./decision-connection";
import { usePhysicalDecisionHost } from "./PhysicalDecisionHost";
import { ActionButton, QuantityControl, TextField } from "@spellwake/ui";
import { filterChoices, UNFILTERED_CHOICES } from "./choice-filter";
import type { CompositedTriggerCardSpec } from "./trigger-card-spec";
import { Check, SkipForward, Undo2 } from "@spellwake/ui/icons";
import * as hud from "./match-hud.css";
import { manaSymbolUrl } from "@spellwake/card-renderer/mana-symbols";
import { manaSymbols } from "../../match/seat-counters";
import * as s from "./decision-stage.css";
import { promptHint } from "./prompt-choice.css";

export type StageChoice = {
  id: string;
  label: string;
  cost?: ReactNode;
  disabled?: boolean;
  unavailableReason?: string | undefined;
};

type StageProps = {
  title: string;
  toolbar?: ReactNode;
  face?:
    | {
        name: string;
        rulesText?: string | undefined;
        src?: string | null | undefined;
        backFaceUrl?: string | undefined;
        visualId?: string | undefined;
        sourceHandle?: string | undefined;
        faceDown?: boolean | undefined;
        print?: import("@spellwake/booster-pack/table-foil").TablePrint | undefined;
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
  "title" | "toolbar" | "face" | "pending" | "onCancel" | "onBack" | "focusId"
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
  toolbar,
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
  const comparisonRef = useRef<HTMLDivElement>(null);
  const subjectRef = useRef<HTMLDivElement>(null);
  const connection = useContext(DecisionConnection);
  const physicalHost = usePhysicalDecisionHost();
  const physicalActive = Boolean(physicalHost?.active);
  const registerCardHost = physicalHost?.registerCard;
  const defaultDeckHost = physicalHost?.defaultDeck;
  const setPeekingHost = physicalHost?.setPeeking;
  const setTrayBoundsHost = physicalHost?.setTrayBounds;
  const hasToolbar = Boolean(toolbar);
  const lastControl = useRef<HTMLButtonElement | HTMLInputElement | null>(null);
  const initialFocus = useRef(focusId);
  const [peeking, setPeeking] = useState(false);
  useEffect(() => {
    setPeekingHost?.(peeking);
    return () => setPeekingHost?.(false);
  }, [setPeekingHost, peeking]);
  const hasCard = !wide && (!!face?.trigger || !!face?.src);
  const usePhysicalSubject = Boolean(hasCard && physicalActive);
  useEffect(() => {
    if ((!wide && !usePhysicalSubject) || !physicalActive || peeking) {
      setTrayBoundsHost?.(null);
      return;
    }
    const el = wide ? comparisonRef.current : subjectRef.current;
    if (!el) return;
    const minW = wide ? 120 : 60;
    const measure = () => {
      const box = el.getBoundingClientRect();
      if (box.width < minW || box.height < 80) return;
      const tableRect = document
        .querySelector("[data-match-table]")
        ?.getBoundingClientRect();
      const offsetX = tableRect?.left ?? 0;
      const offsetY = tableRect?.top ?? 0;
      setTrayBoundsHost?.({
        left: box.left - offsetX,
        top: box.top - offsetY,
        width: box.width,
        height: box.height,
      });
    };
    measure();
    const ro =
      typeof ResizeObserver !== "undefined" ? new ResizeObserver(measure) : null;
    ro?.observe(el);
    window.addEventListener("resize", measure);
    return () => {
      ro?.disconnect();
      window.removeEventListener("resize", measure);
      setTrayBoundsHost?.(null);
    };
  }, [wide, usePhysicalSubject, physicalActive, peeking, setTrayBoundsHost, hasToolbar, title]);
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

  const subjectKey = useId();
  const triggerSpec = face?.trigger;
  const triggerSignature = triggerSpec
    ? `${triggerSpec.name}|${triggerSpec.typeLine}|${triggerSpec.oracleText}|${triggerSpec.artUrl ?? ""}|${triggerSpec.artist ?? ""}|${triggerSpec.manaCost ?? ""}|${triggerSpec.frameAccent ?? ""}|${triggerSpec.colorIndicator?.join(",") ?? ""}|${triggerSpec.isLegendary ? "1" : "0"}`
    : "";
  const triggerSpecRef = useRef(triggerSpec);
  triggerSpecRef.current = triggerSpec;
  const subjectCardKey = face?.sourceHandle
    ? `subject:${face.sourceHandle}`
    : `subject:${subjectKey}`;
  const printSig = face?.print
    ? `${face.print.finish}|${face.print.borderColor ?? ""}|${face.print.neonColor ?? ""}|${face.print.patternKind ?? ""}|${face.print.originalFrame ?? ""}|${face.print.squareCorners ? "1" : "0"}|${face.print.serialNumber ?? ""}`
    : "";
  const facePrintRef = useRef(face?.print);
  facePrintRef.current = face?.print;
  useEffect(() => {
    if (!usePhysicalSubject || !registerCardHost || !face) return;
    return registerCardHost({
      zoneId: "subject",
      zoneLabel: title,
      index: 0,
      card: {
        key: subjectCardKey,
        visualId: face.faceDown ? undefined : face.visualId,
        faceUrl: face.faceDown ? undefined : (face.src ?? undefined),
        backFaceUrl: face.faceDown ? undefined : face.backFaceUrl,
        faceDown: Boolean(face.faceDown),
        print: face.faceDown ? undefined : facePrintRef.current,
        fallback: {
          name: face.name,
          rulesText: face.rulesText ?? triggerSpecRef.current?.oracleText,
        },
        deck: defaultDeckHost,
      },
      triggerSpec: triggerSpecRef.current,
    });
  }, [
    usePhysicalSubject,
    registerCardHost,
    defaultDeckHost,
    title,
    subjectCardKey,
    face?.visualId,
    face?.src,
    face?.backFaceUrl,
    face?.faceDown,
    face?.name,
    face?.rulesText,
    printSig,
    triggerSignature,
  ]);
  const actionControls = (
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
      <ActionButton
        className={s.next}
        disabled={!enabled || pending || connection !== "live"}
        onClick={onConfirm}
      >
        {connection === "ended"
          ? "Table connection ended"
          : connection === "reconnecting"
            ? "Reconnecting…"
            : confirmLabel}
      </ActionButton>
      {onUndo !== undefined && (!onSkip || onUndo) && connection !== "ended" && (
        <button
          type="button"
          className={hud.skipBtn}
          aria-label="Undo last move"
          aria-keyshortcuts="Control+z Meta+z"
          disabled={!onUndo || pending || connection !== "live"}
          onClick={() => onUndo?.()}
        >
          <Undo2 size={20} aria-hidden="true" />
          <span className={hud.skipTooltip} aria-hidden="true">Undo last move (Ctrl+Z)</span>
        </button>
      )}
      {onSkip && !onUndo && connection !== "ended" && (
        <button
          type="button"
          className={hud.skipBtn}
          aria-label={cancelCast ? "Cancel cast" : "Skip payment"}
          disabled={pending || connection !== "live"}
          onClick={onSkip}
        >
          {cancelCast ? <Undo2 size={20} aria-hidden="true" /> : <SkipForward size={20} aria-hidden="true" />}
          <span className={hud.skipTooltip} aria-hidden="true">{cancelCast ? "Cancel cast" : "Skip payment"}</span>
        </button>
      )}
    </div>
  );

  const handleFocusCapture = (event: React.FocusEvent<HTMLDivElement>) => {
    if (
      event.target instanceof HTMLButtonElement ||
      event.target instanceof HTMLInputElement
    )
      lastControl.current = event.target;
  };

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
      {wide ? (
        <div
          className={s.content}
          data-has-toolbar={toolbar ? "true" : undefined}
          aria-hidden={peeking}
          inert={peeking}
          onFocusCapture={handleFocusCapture}
        >
          <h1 className={s.heading} data-long={title.length > 28}>
            {title}
          </h1>
          {toolbar && <div className={s.toolbar}>{toolbar}</div>}
          <div
            ref={comparisonRef}
            className={s.comparison}
            data-has-card={false}
            data-many={many}
            data-wide={true}
          >
            {children}
          </div>
          {actionControls}
        </div>
      ) : hasCard ? (
        <div
          className={s.sideShell}
          aria-hidden={peeking}
          inert={peeking}
          onFocusCapture={handleFocusCapture}
        >
          <div
            ref={comparisonRef}
            className={s.sideGrid}
            data-has-card={true}
            data-many={many}
          >
            {usePhysicalSubject ? (
              <div
                ref={subjectRef}
                className={s.card}
                data-physical-decision-card={subjectCardKey}
                aria-label={face?.name}
              />
            ) : (
              <div className={s.card}>
                <p className={s.sourceName}>{face?.name}</p>
              </div>
            )}
            <section className={s.choicePanel}>
              <header className={s.vaultHeader}>
                <h1 className={s.vaultTitle}>{title}</h1>
              </header>
              {toolbar && <div className={s.toolbar}>{toolbar}</div>}
              <div className={s.vaultBody}>{children}</div>
              <footer className={s.vaultFooter}>{actionControls}</footer>
            </section>
          </div>
        </div>
      ) : (
        <div
          className={s.vaultShell}
          aria-hidden={peeking}
          inert={peeking}
          onFocusCapture={handleFocusCapture}
        >
          <section className={s.vaultCard}>
            <header className={s.vaultHeader}>
              {face?.name && <p className={s.vaultEyebrow}>{face.name}</p>}
              <h1 className={s.vaultTitle}>{title}</h1>
            </header>
            {toolbar && <div className={s.toolbar}>{toolbar}</div>}
            <div className={s.vaultBody}>{children}</div>
            <footer className={s.vaultFooter}>{actionControls}</footer>
          </section>
        </div>
      )}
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
  toolbar,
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
  const [query, setQuery] = useState("");
  const picked = next ? selected : single != null ? [single] : [];
  const current = choices.find(
    (choice) =>
      choice.id === single && !choice.disabled && !choice.unavailableReason,
  );
  const choose = next ? onChoose : setSingle;
  const filterable = choices.length > UNFILTERED_CHOICES;
  const matches = filterable ? filterChoices(choices, query) : choices;
  // A pick the filter hides would still be confirmed, so it stays in view.
  const shown = !filterable || !query.trim() ? choices : [
    ...choices.filter((choice) => picked.includes(choice.id) && !matches.includes(choice)),
    ...matches,
  ];
  const rows = (
    <DecisionChoiceRows choices={shown} picked={picked} pending={pending}
      onChoose={choose} onRemove={onRemove} />
  );
  return (
    <DecisionWorkspace
      title={title}
      toolbar={filterable ? (
        <>
          {toolbar}
          <TextField
            className={s.filterField}
            label="Search options"
            hideLabel
            placeholder="Search options"
            type="search"
            treatment="compact-form"
            value={query}
            maxLength={80}
            disabled={pending}
            onValueChange={setQuery}
            onKeyDown={(event) => {
              if (event.key !== "Enter" || !query.trim()) return;
              event.preventDefault();
              const best = matches.find((choice) => !choice.disabled && !choice.unavailableReason);
              // Enter picks the best match. Confirming stays a separate step.
              if (best && !picked.includes(best.id)) choose(best.id);
            }}
          />
        </>
      ) : toolbar}
      face={face}
      pending={pending}
      {...(onUndo !== undefined && { onUndo })}
      onBack={onBack}
      onCancel={onCancel}
      focusId={focusId}
      many={choices.length >= 4}
      enabled={next?.enabled ?? !!current}
      {...(next?.label !== undefined ? { confirmLabel: next.label } : {})}
      onConfirm={() => {
        if (next) next.onActivate();
        else if (current) onChoose(current.id);
      }}
    >
      {details}
      {filterable ? (
        <div className={s.filteredChoices}>
          {rows}
          {!matches.length && <p role="status" className={promptHint}>No matching options</p>}
        </div>
      ) : rows}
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
              <div className={s.stepperWrap}>
                <QuantityControl
                  size="sm"
                  label={label}
                  value={count}
                  disabled={pending}
                  canDecrease={count > 0}
                  canIncrease={!inactive}
                  onDecrease={() => onRemove(id)}
                  onIncrease={() => onChoose(id)}
                />
              </div>
            )}
          </div>
        );
      })}
    </>
  );
}
