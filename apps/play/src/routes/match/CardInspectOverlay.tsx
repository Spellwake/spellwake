import type { KingdomFace } from "./kingdoms-card";
import { visiblePrint, type matchPrint, type MatchPrints } from "../../match/match-prints";
import type { ReconstructedCardDescriptor } from "../../match/reconstructed-card";
import { faceDownLabel, faceDownScryfallUrl } from "../../match/face-down-art";
import { permanentRotation } from "../../match/table-model";
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactElement } from "react";
import { CardZoomOverlay } from "../cards/CardZoomOverlay";
import { useAllowsControlMotion } from "@spellwake/ui";
import type { PlayerObject } from "@spellwake/application-contracts";
import type { SpecialActionItem } from "../../match/action-wiring";
import { abilityChoice } from "./AbilityChoice";
import { ChoiceText } from "./DecisionStage";
import * as choice from "./decision-stage.css";
import { cardDetails } from "./CardCounters";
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
  historyCard,
  roleCard,
  fromPile = false,
  onBattlefield,
  artUrl,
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
  historyCard?: HistoryCard;
  roleCard?: KingdomFace;
  fromPile?: boolean;
  onBattlefield: boolean;
  artUrl: string | undefined;
  reconstructedDescriptor?: ReconstructedCardDescriptor | undefined;
  sourceRect?: DOMRect | null | undefined;
  prints: MatchPrints;
  hasPriority: boolean;
  abilities?: PlayerObject["abilities"];
  commandPending: boolean;
  canCastOrPlay?: boolean;
  castOrPlayLabel?: string;
  onCastOrPlay?: ((object: PlayerObject) => void) | undefined;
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
  const handle = object?.handle ?? historyCard?.id ?? roleCard?.name;
  const details = object && cardDetails(object, onBattlefield, reconstructedDescriptor);
  const showAbilities = hasPriority && abilities.length > 0;
  const showCastOrPlay = hasPriority && canCastOrPlay && Boolean(onCastOrPlay);
  const showSpecialActions =
    hasPriority && specialActions.length > 0 && Boolean(onSpecialAction);
  const hasDetails = !!details || showAbilities;
  const hasActions = showCastOrPlay || showSpecialActions;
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
          (reconstructedDescriptor && !isTransformedOnTable ? artUrl : undefined) ??
          print?.url ??
          artUrl
        );
  const backArtUrl =
    reconstructedDescriptor && isTransformedOnTable
      ? (artUrl ?? print?.backUrl)
      : print?.backUrl;
  const effectiveLayout =
    roleCard || object?.identity.kind === "concealed"
      ? "normal"
      : (reconstructedDescriptor?.input.layout ?? print?.layout);
  useLayoutEffect(() => {
    const element = dialog.current;
    if (!element || !handle) return;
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

  const title = object ? cardLabel(object) : historyCard?.name ?? roleCard?.name;
  if (title === undefined) return null;
  const dismiss = () => setClosing(true);
  const controls = (visualCardWidth: number, controlsTop: number, stacked: boolean, tools: React.ReactNode) => (
    <>
      {hasDetails && (
        <div
          className={s.inspectDetails}
          style={{ "--card-width": `${visualCardWidth}px` } as CSSProperties}
        >
          {details}
          {object && showAbilities && (
            <div className={s.inspectAbilities} role="group" aria-label={`Abilities of ${title}`}>
              {abilities.map(ability => (
                <div key={ability.handle} className={choice.option}>
                  <button
                    type="button"
                    className={choice.effect}
                    disabled={commandPending}
                    onClick={() => {
                      onActivateAbility(object, ability);
                      onClose();
                    }}
                  >
                    <span><ChoiceText {...abilityChoice(ability)} /></span>
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {(hasActions || tools) && (
        <div
          className={sheet.inspectActionRow}
          style={stacked ? undefined : {
            top: `calc(50% + ${controlsTop}px)`,
            maxHeight: `calc(50% - ${controlsTop}px)`,
          }}
          role="group"
          aria-label={`Actions for ${title}`}
        >
          {object && showCastOrPlay && onCastOrPlay && (
            <button
              type="button"
              className={sheet.inspectPrimaryActionButton}
              disabled={commandPending}
              onClick={() => {
                onCastOrPlay(object);
                onClose();
              }}
            >
              {castOrPlayLabel}
            </button>
          )}
          {object && showSpecialActions &&
            onSpecialAction &&
            specialActions.map((item) => (
              <button
                key={item.id}
                type="button"
                className={sheet.inspectActionButton}
                disabled={commandPending}
                onClick={() => {
                  onSpecialAction(object, item);
                  onClose();
                }}
              >
                {item.label}
              </button>
            ))}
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
          backUrl: backArtUrl,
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
            <div className={s.inspectFallbackFace} data-zoom-card="">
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
