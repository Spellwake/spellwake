import { visiblePrint, type MatchPrints } from "../../match/match-prints";
import { useLayoutEffect, useRef, useState, type ReactElement } from "react";
import {
  StageZoomOverlay,
  ZoomCardFace,
  computeZoomOrigin,
  type CardZoomOrigin,
} from "../cards/CardZoomOverlay";
import { useAllowsControlMotion } from "@spellwake/ui";
import type { PlayerObject } from "@spellwake/application-contracts";
import { abilityActionLabel, type SpecialActionItem } from "../../match/action-wiring";
import * as sheet from "./action-sheet.css";
import * as s from "./card-overlays.css";

function cardLabel(object: PlayerObject): string {
  return object.identity.kind === "known"
    ? object.identity.characteristics.name
    : "Face-down card";
}

/** Keep the entire printed face readable above the available actions. */
export function CardInspectOverlay({
  object,
  fromPile = false,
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
  const showAbilities = hasPriority && abilities.length > 0;
  const showCastOrPlay = hasPriority && canCastOrPlay && Boolean(onCastOrPlay);
  const showSpecialActions =
    hasPriority && specialActions.length > 0 && Boolean(onSpecialAction);
  const hasActions = showCastOrPlay || showSpecialActions || showAbilities;
  useLayoutEffect(() => {
    const element = dialog.current;
    if (!element || !handle) {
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
      setOrigin(
        computeZoomOrigin(rect, {
          verticalClearance: hasActions
            ? Math.min(184, 124 + window.innerHeight * 0.085)
            : 100,
        }),
      );
    };
    measure();
    setClosing(false);
    element.showModal();
    element.focus({ preventScroll: true });
    window.addEventListener("resize", measure);
    return () => {
      window.removeEventListener("resize", measure);
      element.close();
    };
  }, [handle, sourceRect, hasActions]);

  if (!object) return null;
  const dismiss = () => setClosing(true);
  const title = cardLabel(object);
  const print = visiblePrint(prints, object);
  // The printing extends 0.697 widths below center. Leave extra room
  // for the lower corners to swing forward during perspective tilt.
  const controlsTop = origin ? Math.round(origin.width * 0.775) : 0;

  return (
    <dialog
      ref={dialog}
      className={s.inspectBackdrop}
      onCancel={(event) => {
        event.preventDefault();
        dismiss();
      }}
      onKeyDown={(event) => {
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
          ariaLabel={title}
          isOpen={!closing}
          origin={origin}
          onClose={dismiss}
          onExitComplete={onClose}
          onArrive={() => setArrived(true)}
        >
          {artUrl ? (
            <ZoomCardFace card={{
              url: artUrl,
              name: title,
              finish: print?.finish,
              setCode: print?.setCode,
              layout: print?.layout,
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
          )}
        </StageZoomOverlay>
      )}

      {origin && hasActions && !closing && (arrived || !allowsMotion) && (
        <div
          className={sheet.inspectActionRow}
          style={{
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
          {showAbilities &&
            abilities.map((ability, index) => (
              <button
                key={ability.handle}
                type="button"
                className={sheet.inspectActionButton}
                disabled={commandPending}
                onClick={() => {
                  onActivateAbility(object, ability);
                  onClose();
                }}
              >
                {abilityActionLabel(ability)}
                {abilities.some(
                  (other, i) => i !== index && other.label === ability.label,
                ) && ` ${index + 1}`}
              </button>
            ))}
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
    </dialog>
  );
}
