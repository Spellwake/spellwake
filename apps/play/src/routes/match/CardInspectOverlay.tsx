import type { KingdomFace } from "./kingdoms-card";
import { visiblePrint, type matchPrint, type MatchPrints } from "../../match/match-prints";
import type { ReconstructedCardDescriptor } from "../../match/reconstructed-card";
import { faceDownLabel, faceDownScryfallUrl } from "../../match/face-down-art";
import { permanentRotation } from "../../match/table-model";
import { inspectionFacts } from "../../match/battlefield-stats";
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactElement } from "react";
import { CardZoomOverlay } from "../cards/CardZoomOverlay";
import { useAllowsControlMotion } from "@spellwake/ui";
import type { PlayerObject, PlayerSnapshot } from "@spellwake/application-contracts";
import type { SpecialActionItem } from "../../match/action-wiring";
import { abilityChoice } from "./AbilityChoice";
import { ChoiceText } from "./DecisionStage";
import * as choice from "./decision-stage.css";
import { cardDetails } from "./CardCounters";
import * as hud from "./match-hud.css";
import * as sheet from "./action-sheet.css";
import * as s from "./card-overlays.css";

function cardLabel(object: PlayerObject): string {
  return object.identity.kind === "known"
    ? object.identity.characteristics.name
    : faceDownLabel(object.faceDown);
}

/** History exposes a public printing without a live, actionable game object. */
export type HistoryCard = { id: string; name: string; print: ReturnType<typeof matchPrint> };

/** Keep the entire printed face readable above the available actions. */
export function CardInspectOverlay({
  object,
  seatNames,
  stackCard,
  historyCard,
  roleCard,
  fromPile = false,
  onBattlefield,
  artUrl,
  faceDownBackUrl,
  reconstructedDescriptor,
  sourceRect,
  prints,
  hasPriority,
  abilities = [],
  commandPending,
  canCastOrPlay = false,
  castOrPlayLabel = "Cast",
  onCastOrPlay,
  specialActions = [],
  onSpecialAction,
  onActivateAbility,
  onClose,
}: {
  object: PlayerObject | null;
  seatNames?: ReadonlyMap<string, string>;
  stackCard?: {
    entry: PlayerSnapshot["stack"][number];
    controller: string | undefined;
    lines: string[];
  } | undefined;
  historyCard?: HistoryCard;
  roleCard?: KingdomFace;
  fromPile?: boolean;
  onBattlefield: boolean;
  artUrl: string | undefined;
  faceDownBackUrl?: string | undefined;
  reconstructedDescriptor?: ReconstructedCardDescriptor | undefined;
  sourceRect?: DOMRect | null | undefined;
  prints: MatchPrints;
  hasPriority: boolean;
  abilities?: PlayerObject["abilities"];
  commandPending: boolean;
  canCastOrPlay?: boolean;
  castOrPlayLabel?: string;
  onCastOrPlay?: ((object: PlayerObject, rect?: DOMRect) => void) | undefined;
  specialActions?: readonly SpecialActionItem[];
  onSpecialAction?:
    ((object: PlayerObject, action: SpecialActionItem) => void) | undefined;
  onActivateAbility: (
    object: PlayerObject,
    ability: PlayerObject["abilities"][number],
  ) => void;
  onClose: () => void;
}): ReactElement | null {
  const dialog = useRef<HTMLDialogElement>(null);
  const pileTap = useRef<{ x: number; y: number } | null>(null);
  const [closing, setClosing] = useState(false);
  const [arrived, setArrived] = useState(false);
  const allowsMotion = useAllowsControlMotion();
  const handle = stackCard?.entry.handle ?? object?.handle ?? historyCard?.id ?? roleCard?.name;
  const facts = object && !stackCard ? inspectionFacts(object, onBattlefield, seatNames) : [];
  const details = object && cardDetails(object, onBattlefield, reconstructedDescriptor, facts);
  const showAbilities = hasPriority && abilities.length > 0;
  const showCastOrPlay = hasPriority && canCastOrPlay && Boolean(onCastOrPlay);
  const showSpecialActions =
    hasPriority && specialActions.length > 0 && Boolean(onSpecialAction);
  const [selection, setSelection] = useState<string | null>(null);
  const actions = object ? [
    ...(showCastOrPlay && onCastOrPlay ? [{
      id: "play", label: castOrPlayLabel,
      choose: () => onCastOrPlay(object, dialog.current?.querySelector("[data-zoom-card]")?.getBoundingClientRect()),
    }] : []),
    ...(showAbilities ? abilities.map(ability => ({
      id: "ability:" + ability.handle,
      label: <ChoiceText {...abilityChoice(ability)} />,
      choose: () => onActivateAbility(object, ability),
    })) : []),
    ...(showSpecialActions && onSpecialAction ? specialActions.map(item => ({
      id: "special:" + item.id,
      label: <ChoiceText label={item.label} />,
      choose: () => onSpecialAction(object, item),
    })) : []),
  ] : [];
  const selected = actions.length === 1 ? actions[0] : actions.find(item => item.id === selection);
  const directPlay = actions.length === 1 && selected?.id === "play";
  const hasActions = actions.length > 0;
  const hasDetails = !!details || hasActions || !!stackCard;
  const knownTypeLine =
    object?.identity.kind === "known"
      ? object.identity.characteristics.typeLine
      : undefined;
  const print = object ? visiblePrint(prints, object) : historyCard?.print;
  const sourceRotation = object && onBattlefield && !fromPile
    ? permanentRotation(object)
    : print?.layout === "planar" ? 90 : 0;
  const fullTypeLine = reconstructedDescriptor
    ? reconstructedDescriptor.input.face.typeLine
    : (print?.typeLine ?? knownTypeLine);
  const isTransformedOnTable = Boolean(object?.transformFace?.backFaceUp);
  // When a transformed DFC (back face up) is reconstructed, `artUrl` is the
  // reconstructed back face — bind it to `backUrl` and keep the real front
  // scan on `url` so opening inspect shows the reconstructed back face and
  // flipping reveals the real front face.
  const frontArtUrl =
    object?.identity.kind === "concealed"
      ? (artUrl ?? faceDownScryfallUrl(object.faceDown))
      : (
          roleCard?.url ??
          (object?.faceDown ? print?.url : undefined) ??
          (reconstructedDescriptor && !isTransformedOnTable ? artUrl : undefined) ??
          print?.url ??
          artUrl
        );
  const backArtUrl =
    object?.identity.kind === "concealed"
      ? null
      : object?.faceDown
        ? (faceDownBackUrl ?? faceDownScryfallUrl(object.faceDown))
        : reconstructedDescriptor && isTransformedOnTable
          ? (artUrl ?? print?.backUrl)
          : print?.backUrl;
  const effectiveLayout =
    roleCard || object?.identity.kind === "concealed"
      ? "normal"
      : (reconstructedDescriptor?.input.layout ?? print?.layout);
  useLayoutEffect(() => {
    const element = dialog.current;
    if (!element || !handle) return;
    setSelection(null);
    setClosing(false);
    setArrived(false);
    element.showModal();
    element.focus({ preventScroll: true });
    return () => element.close();
  }, [handle]);

  useEffect(() => {
    if (!handle || !closing) return;
    const timer = window.setTimeout(() => onClose(), 320);
    return () => window.clearTimeout(timer);
  }, [handle, closing, onClose]);

  const title = object ? cardLabel(object) : historyCard?.name ?? roleCard?.name ?? stackCard?.entry.label;
  if (title === undefined) return null;
  const dismiss = () => setClosing(true);
  const controls = (visualCardWidth: number, controlsTop: number, stacked: boolean, tools: React.ReactNode) => (
    <>
      {hasDetails && (
        <div
          className={s.inspectDetails}
          style={{ "--action-offset": hasActions && !stacked ? "min(200PX, 18vw)" : "0px", "--card-width": `${visualCardWidth}px` } as CSSProperties}
        >
          {stackCard && (
            <div className={s.cardDetails}>
              <strong>{[stackCard.entry.label, stackCard.controller].filter(Boolean).join(" · ")}</strong>
              {stackCard.entry.oracleText && <p><ChoiceText label={stackCard.entry.oracleText} /></p>}
              {stackCard.lines.map((line) => <div key={line}>{line}</div>)}
            </div>
          )}
          {!hasActions && details}
          {hasActions && (
            <div className={s.inspectAbilities} role="group" aria-label={`Actions for ${title}`}>
              <div className={s.inspectOptions}>
                {facts.length > 0 && <div className={s.inspectFacts}>{facts.join(" · ")}</div>}
                {!directPlay && actions.map(item => (
                  <div key={item.id} className={choice.option} data-picked={selected === item}>
                    <button
                      type="button"
                      className={choice.effect}
                      disabled={commandPending}
                      aria-pressed={selected === item}
                      onClick={() => setSelection(item.id)}
                    >
                      <span>{item.label}</span>
                    </button>
                  </div>
                ))}
              </div>
              <div className={s.inspectConfirm}>
                <button type="button" className={hud.secondaryActionBtn} onClick={dismiss}>Cancel</button>
                <button
                  type="button"
                  className={hud.primaryActionBtn}
                  disabled={commandPending || !selected}
                  onClick={() => {
                    if (!selected || commandPending) return;
                    selected.choose();
                    onClose();
                  }}
                >{directPlay ? castOrPlayLabel : "Confirm"}</button>
              </div>
            </div>
          )}
        </div>
      )}

      {tools && (
        <div
          className={sheet.inspectActionRow}
          style={stacked ? undefined : {
            top: `calc(50% + ${controlsTop}px)`,
            maxHeight: `calc(50% - ${controlsTop}px)`,
          }}
        >
          {tools}
        </div>
      )}
    </>
  );

  return (
    <dialog
      ref={dialog}
      className={s.inspectBackdrop}
      onCancel={(event) => {
        event.preventDefault();
        dismiss();
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          dismiss();
          return;
        }
        event.stopPropagation();
        if (
          fromPile &&
          event.target === event.currentTarget &&
          (event.key === "Enter" || event.key === " ")
        ) {
          event.preventDefault();
          if (!event.repeat) dismiss();
        }
      }}
      aria-label={title}
      onPointerDownCapture={(event) => {
        pileTap.current =
          fromPile && event.button === 0
            ? { x: event.clientX, y: event.clientY }
            : null;
      }}
      onPointerMoveCapture={(event) => {
        const start = pileTap.current;
        if (
          start &&
          Math.hypot(event.clientX - start.x, event.clientY - start.y) > 6
        )
          pileTap.current = null;
      }}
      onClickCapture={(event) => {
        if (
          pileTap.current &&
          event.target instanceof Element &&
          event.target.closest("[data-zoom-card]") &&
          !event.target.closest("button")
        )
          dismiss();
        pileTap.current = null;
      }}
      onContextMenu={(event) => {
        event.preventDefault();
        dismiss();
      }}
    >
      <CardZoomOverlay
        key={handle}
        card={{
          url: frontArtUrl ?? null,
          backUrl: object?.identity.kind === "concealed" ? null : backArtUrl,
          name: title,
          finish: print?.finish,
          setCode: print?.setCode,
          layout: effectiveLayout,
          rulesText: object?.identity.kind === "known" ? object.identity.characteristics.rulesText : undefined,
          typeLine: fullTypeLine,
          flipped: isTransformedOnTable,
          collectorNumber: print?.collectorNumber,
          promoTypes: print?.promoTypes,
          squareCorners: print?.squareCorners,
          borderColor: print?.treatment.borderColor,
        }}
        origin={null}
        sourceRect={sourceRect}
        sourceRotation={sourceRotation}
        portal={false}
        closing={closing}
        onClose={dismiss}
        onExitComplete={onClose}
        onArrive={() => setArrived(true)}
        hasDetails={hasDetails}
        hasActions={hasActions}
        panel={({width, top, stacked, tools}) => (
          <div className={stacked ? s.inspectBelow : undefined}
            style={{
              display: stacked ? "grid" : "contents",
              visibility: !closing && (arrived || !allowsMotion) ? "visible" : "hidden",
            }}>
            {controls(width, top, stacked, tools)}
          </div>
        )}
        fallback={
            <div className={s.inspectFallbackFace}>
              <div className={s.inspectFallbackHeader}>
                <span>{title}</span>
                {object?.identity.kind === "known" &&
                  object.identity.characteristics.manaCost && (
                    <span>{object.identity.characteristics.manaCost}</span>
                  )}
              </div>
              {roleCard && <p className={s.inspectFallbackRules}>{roleCard.oracleText}</p>}
              {object?.identity.kind === "known" && (
                <>
                  <span className={s.inspectFallbackType}>
                    {object.identity.characteristics.typeLine}
                  </span>
                  <p className={s.inspectFallbackRules}>
                    {object.identity.characteristics.rulesText ||
                      "No rules text."}
                  </p>
                </>
              )}
            </div>
        }
      />
    </dialog>
  );
}
