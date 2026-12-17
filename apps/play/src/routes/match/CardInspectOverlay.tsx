import { visiblePrint, type MatchPrints } from "../../match/match-prints";
import { faceDownLabel, faceDownScryfallUrl } from "../../match/face-down-art";
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactElement } from "react";
import {
  StageZoomOverlay,
  ZoomCardFace,
  computeZoomOrigin,
  resolveZoomCardRotation,
  type CardZoomOrigin,
} from "../cards/CardZoomOverlay";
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

/** Keep the entire printed face readable above the available actions. */
export function CardInspectOverlay({
  object,
  fromPile = false,
  onBattlefield,
  artUrl,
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
  fromPile?: boolean;
  onBattlefield: boolean;
  artUrl: string | undefined;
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
  const [origin, setOrigin] = useState<CardZoomOrigin | null>(null);
  const [arrived, setArrived] = useState(false);
  const allowsMotion = useAllowsControlMotion();
  const handle = object?.handle;
  const details = object && cardDetails(object, onBattlefield);
  const showAbilities = hasPriority && abilities.length > 0;
  const showCastOrPlay = hasPriority && canCastOrPlay && Boolean(onCastOrPlay);
  const showSpecialActions =
    hasPriority && specialActions.length > 0 && Boolean(onSpecialAction);
  const hasDetails = !!details || showAbilities;
  const hasActions = showCastOrPlay || showSpecialActions;
  const below = useRef<HTMLDivElement>(null);
  const [stacked, setStacked] = useState(false);
  const [panelHeight, setPanelHeight] = useState(0);
  useLayoutEffect(() => {
    const node = below.current;
    if (!node || !stacked) return;
    const measure = () => setPanelHeight(node.offsetHeight);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(node);
    return () => observer.disconnect();
  }, [stacked, handle]);
  const knownTypeLine =
    object?.identity.kind === "known"
      ? object.identity.characteristics.typeLine
      : undefined;
  const print = object ? visiblePrint(prints, object) : undefined;
  const autoRotation = object
    ? resolveZoomCardRotation({
        layout: print?.layout,
        typeLine: knownTypeLine,
      })
    : 0;
  const isSideways = autoRotation === 90 || autoRotation === 270;
  useLayoutEffect(() => {
    const element = dialog.current;
    if (!element || !handle) {
      setStacked(false);
      setOrigin(null);
      setArrived(false);
      setClosing(false);
      return;
    }
    const measure = () => {
      // Shortcuts need a centered origin when no physical card was clicked.
      const rect =
        sourceRect ??
        new DOMRect(
          window.innerWidth / 2 - 40,
          window.innerHeight / 2 - 56,
          80,
          112,
        );
      const stack = (hasDetails || hasActions) && window.matchMedia(s.stackDetails).matches;
      setStacked(stack);
      const clearance = hasActions ? Math.min(184, 124 + window.innerHeight * 0.085) : 100;
      const next = computeZoomOrigin(rect, {
        maxWidth: hasDetails && !stack
          ? isSideways
            ? Math.min(480, Math.round((window.innerWidth - 478) * 0.717))
            : Math.min(440, window.innerWidth - 478)
          : isSideways
            ? 480
            : 440,
        verticalClearance: stack ? Math.min(panelHeight + 36, window.innerHeight * 0.6) : clearance,
        rotated: isSideways,
      });
      if (stack) next.dy += panelHeight / 2;
      setOrigin(next);
    };
    measure();
    window.addEventListener("resize", measure);
    return () => window.removeEventListener("resize", measure);
  }, [handle, sourceRect, hasActions, hasDetails, panelHeight, isSideways]);

  useLayoutEffect(() => {
    const element = dialog.current;
    if (!element || !handle) return;
    setClosing(false);
    element.showModal();
    element.focus({ preventScroll: true });
    return () => element.close();
  }, [handle]);

  useEffect(() => {
    if (!handle || !closing) return;
    const timer = window.setTimeout(() => onClose(), 320);
    return () => window.clearTimeout(timer);
  }, [handle, closing, onClose]);

  useEffect(() => {
    if (!handle) return;
    const onEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      if (!origin) onClose();
      else setClosing(true);
    };
    window.addEventListener("keydown", onEscape, true);
    return () => window.removeEventListener("keydown", onEscape, true);
  }, [handle, origin, onClose]);

  if (!object) return null;
  const dismiss = () => {
    if (!origin) {
      onClose();
      return;
    }
    setClosing(true);
  };
  const title = cardLabel(object);
  // The printing extends 0.697 widths below center (0.5 widths when rotated 90°).
  // Leave extra room for the lower corners to swing forward during perspective tilt.
  const controlsTop = origin
    ? Math.round(origin.width * (isSideways ? 0.56 : 0.775))
    : 0;
  const visualCardWidth = origin
    ? isSideways
      ? Math.round(origin.width / 0.717)
      : origin.width
    : 0;

  const controls = (
    <>
      {origin && hasDetails && (
        <div
          className={s.inspectDetails}
          style={{ "--card-width": `${visualCardWidth}px` } as CSSProperties}
        >
          {details}
          {showAbilities && (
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

      {origin && hasActions && (
        <div
          className={sheet.inspectActionRow}
          style={stacked ? undefined : {
            top: `calc(50% + ${controlsTop}px)`,
            maxHeight: `calc(50% - ${controlsTop}px)`,
          }}
          role="group"
          aria-label={`Actions for ${title}`}
        >
          {showCastOrPlay && onCastOrPlay && (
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
          {showSpecialActions &&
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
      {origin && (
        <StageZoomOverlay
          portal={false}
          belowCard={stacked && (
            <div
              className={s.inspectBelow}
              ref={below}
              style={{ visibility: !closing && (arrived || !allowsMotion) ? "visible" : "hidden" }}
              onClick={event => event.stopPropagation()}
            >
              {controls}
            </div>
          )}
          ariaLabel={title}
          isOpen={!closing}
          origin={origin}
          onClose={dismiss}
          onExitComplete={onClose}
          onArrive={() => setArrived(true)}
        >
          {(() => {
            const resolvedArtUrl =
              artUrl ??
              (object.identity.kind === "concealed"
                ? faceDownScryfallUrl(object.faceDown)
                : undefined);
            return resolvedArtUrl ? (
            <ZoomCardFace card={{
              url: resolvedArtUrl,
              name: title,
              finish: print?.finish,
              setCode: print?.setCode,
              layout: print?.layout,
              typeLine: knownTypeLine,
              rotation: autoRotation,
              collectorNumber: print?.collectorNumber,
              promoTypes: print?.promoTypes,
              squareCorners: print?.squareCorners,
              borderColor: print?.treatment.borderColor,
            }} />
          ) : (
            <div className={s.inspectFallbackFace} data-zoom-card="">
              <div className={s.inspectFallbackHeader}>
                <span>{title}</span>
                {object.identity.kind === "known" &&
                  object.identity.characteristics.manaCost && (
                    <span>{object.identity.characteristics.manaCost}</span>
                  )}
              </div>
              {object.identity.kind === "known" && (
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
          );
          })()}
        </StageZoomOverlay>
      )}

      {!stacked && !closing && (arrived || !allowsMotion) && controls}
    </dialog>
  );
}
