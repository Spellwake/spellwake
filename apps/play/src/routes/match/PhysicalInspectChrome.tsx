import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactElement,
} from "react";
import { RotateCw } from "@spellwake/ui/icons";
import {
  normalizeCardPointer,
  type LivePhysicalInspectionState,
  type ProjectedCardRect,
} from "@spellwake/game-scene";
import type { PlayerObject, PlayerSnapshot } from "@spellwake/application-contracts";
import type { SpecialActionItem } from "../../match/action-wiring";
import { inspectionFacts } from "../../match/battlefield-stats";
import type { ReconstructedCardDescriptor } from "../../match/reconstructed-card";
import { faceDownLabel } from "../../match/face-down-art";
import { CARD_RATIO } from "../../match/table-model";
import { abilityChoice } from "./AbilityChoice";
import { cardDetails } from "./CardCounters";
import { ChoiceText } from "./DecisionStage";
import type { KingdomFace } from "./kingdoms-card";
import * as choice from "./decision-stage.css";
import * as hud from "./match-hud.css";
import * as sheet from "./action-sheet.css";
import * as s from "./card-overlays.css";

export type PhysicalInspectLayout = {
  targetWidthPx: number;
  visualCardWidth: number;
  visualCardHeight: number;
  shiftLeftPx: number;
  shiftUpPx: number;
  stacked: boolean;
  controlsTop: number;
};

/**
 * Pure layout computation for foreground 3D inspection framing and adjacent
 * non-visual action/details chrome. Mirrors CardZoomOverlay proportions so the
 * live 3D actor sits cleanly beside (or above) actions without clipping.
 */
export function computePhysicalInspectLayout(options: {
  viewportWidth: number;
  viewportHeight: number;
  landscape: boolean;
  hasActions: boolean;
  hasDetails: boolean;
}): PhysicalInspectLayout {
  const vw = Math.max(320, options.viewportWidth);
  const vh = Math.max(320, options.viewportHeight);
  const stacked = vw < 760 || (options.hasDetails && vw < 920 && vh < 560);
  const maxH = stacked
    ? options.hasActions
      ? vh * 0.44
      : vh * 0.56
    : vh * 0.68;
  const maxW = stacked ? vw * 0.72 : options.hasActions ? vw * 0.44 : vw * 0.52;

  let targetWidthPx: number;
  let visualCardWidth: number;
  let visualCardHeight: number;
  if (options.landscape) {
    // Planar cards rotate 90° in foreground space: their displayed width is
    // targetWidthPx * CARD_RATIO and displayed height is targetWidthPx.
    targetWidthPx = Math.min(360, maxH, maxW / CARD_RATIO);
    visualCardWidth = targetWidthPx * CARD_RATIO;
    visualCardHeight = targetWidthPx;
  } else {
    targetWidthPx = Math.min(340, maxW, maxH / CARD_RATIO);
    visualCardWidth = targetWidthPx;
    visualCardHeight = targetWidthPx * CARD_RATIO;
  }

  const shiftLeftPx =
    !stacked && options.hasActions
      ? Math.min(200, Math.round(vw * 0.16))
      : !stacked && options.hasDetails
        ? Math.min(130, Math.round(vw * 0.1))
        : 0;
  const shiftUpPx =
    stacked && options.hasDetails
      ? Math.min(120, Math.round(vh * 0.14))
      : 0;
  const controlsTop = Math.round(visualCardHeight / 2 + 16);

  return {
    targetWidthPx: Math.round(targetWidthPx),
    visualCardWidth: Math.round(visualCardWidth),
    visualCardHeight: Math.round(visualCardHeight),
    shiftLeftPx,
    shiftUpPx,
    stacked,
    controlsTop,
  };
}

export function buildPhysicalInspectionState(options: {
  key: string;
  flipped: boolean;
  layout: PhysicalInspectLayout;
}): LivePhysicalInspectionState {
  return {
    key: options.key,
    flipped: options.flipped,
    shiftLeftPx: options.layout.shiftLeftPx,
    shiftUpPx: options.layout.shiftUpPx,
    targetWidthPx: options.layout.targetWidthPx,
  };
}

export type PhysicalHistoryCard = {
  id: string;
  name: string;
  subtitle?: string | undefined;
  revealedFace?: NonNullable<PlayerSnapshot["players"][number]["searchReveal"]> | undefined;
};

function cardTitle(
  object: PlayerObject | null,
  roleCard?: KingdomFace,
  stackCard?: { entry: PlayerSnapshot["stack"][number]; controller?: string | undefined; lines: readonly string[] },
  historyCard?: PhysicalHistoryCard,
): string {
  if (roleCard) return roleCard.name;
  if (object) {
    return object.identity.kind === "known"
      ? object.identity.characteristics.name
      : faceDownLabel(object.faceDown);
  }
  if (historyCard) return historyCard.name;
  if (stackCard) return stackCard.entry.label;
  return "Card";
}

/**
 * Lightweight, zero-card-rendering HTML chrome paired with a live 3D card actor
 * lifted into Foreground space inside `live-match-scene.ts`.
 *
 * Owns ONLY pointer-tilt forwarding, click-outside/Escape dismissal, accessible
 * rules readout, DFC flip trigger, and gameplay actions (Cast / Play / Activate).
 * Never mounts `CardZoomOverlay`, `FoilCardCanvas`, or any replacement card image.
 */
export function PhysicalInspectChrome({
  inspectKey,
  object,
  roleCard,
  stackCard,
  historyCard,
  seatNames,
  onBattlefield,
  reconstructedDescriptor,
  layout,
  canFlip,
  flipped,
  onToggleFlip,
  hasPriority,
  abilities = [],
  commandPending,
  canCastOrPlay = false,
  castOrPlayLabel = "Cast",
  onCastOrPlay,
  specialActions = [],
  onSpecialAction,
  onActivateAbility,
  onPointerTilt,
  getProjectedRect,
  onClose,
}: {
  inspectKey: string;
  object: PlayerObject | null;
  roleCard?: KingdomFace | undefined;
  stackCard?:
    | {
        entry: PlayerSnapshot["stack"][number];
        controller?: string | undefined;
        lines: readonly string[];
      }
    | undefined;
  historyCard?: PhysicalHistoryCard | undefined;
  seatNames?: ReadonlyMap<string, string> | undefined;
  onBattlefield: boolean;
  reconstructedDescriptor?: ReconstructedCardDescriptor | undefined;
  layout: PhysicalInspectLayout;
  canFlip: boolean;
  flipped: boolean;
  onToggleFlip: () => void;
  hasPriority: boolean;
  abilities?: PlayerObject["abilities"] | undefined;
  commandPending: boolean;
  canCastOrPlay?: boolean | undefined;
  castOrPlayLabel?: string | undefined;
  onCastOrPlay?: ((object: PlayerObject, rect?: DOMRect) => void) | undefined;
  specialActions?: readonly SpecialActionItem[] | undefined;
  onSpecialAction?:
    | ((object: PlayerObject, action: SpecialActionItem) => void)
    | undefined;
  onActivateAbility: (
    object: PlayerObject,
    ability: PlayerObject["abilities"][number],
  ) => void;
  onPointerTilt: (nx: number, ny: number) => void;
  getProjectedRect: () => ProjectedCardRect | null;
  onClose: () => void;
}): ReactElement {
  const containerRef = useRef<HTMLDivElement>(null);
  const cardHitRef = useRef<HTMLDivElement>(null);
  const [selection, setSelection] = useState<string | null>(null);

  useEffect(() => {
    setSelection(null);
  }, [inspectKey]);

  useEffect(() => {
    const el = containerRef.current;
    el?.focus({ preventScroll: true });
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        onClose();
        return;
      }
      if (
        canFlip &&
        !event.metaKey &&
        !event.ctrlKey &&
        !event.altKey &&
        (event.key === "f" || event.key === "F")
      ) {
        event.preventDefault();
        event.stopPropagation();
        onToggleFlip();
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
      onPointerTilt(0, 0);
    };
  }, [canFlip, onClose, onPointerTilt, onToggleFlip]);

  const title = cardTitle(object, roleCard, stackCard, historyCard);
  const facts = useMemo(
    () => (object && !stackCard ? inspectionFacts(object, onBattlefield, seatNames) : []),
    [object, stackCard, onBattlefield, seatNames],
  );
  const details = useMemo(() => {
    if (historyCard) {
      const face = historyCard.revealedFace;
      const lines = [
        historyCard.subtitle,
        face?.manaCost,
        face?.rulesText,
        face && face.printedPower !== null && face.printedToughness !== null
          ? `${face.printedPower}/${face.printedToughness}`
          : undefined,
        face?.printedLoyalty !== null && face?.printedLoyalty !== undefined
          ? `Loyalty ${face.printedLoyalty}`
          : undefined,
        face?.printedDefense !== undefined ? `Defense ${face.printedDefense}` : undefined,
      ].filter((line): line is string => Boolean(line));
      if (!lines.length) return null;
      return (
        <div className={s.cardDetails}>
          {lines.map((line, i) => (
            <div key={i} className={s.inspectFacts}>
              {line}
            </div>
          ))}
        </div>
      );
    }
    if (stackCard) {
      const info = [
        stackCard.controller ? `Controlled by ${stackCard.controller}` : undefined,
        ...stackCard.lines,
        stackCard.entry.oracleText?.trim() || undefined,
      ].filter((line): line is string => Boolean(line));
      if (!info.length) return null;
      return (
        <div className={s.cardDetails}>
          {info.map((line, i) => (
            <div key={i} className={s.inspectFacts}>
              {line}
            </div>
          ))}
        </div>
      );
    }
    return object
      ? cardDetails(object, onBattlefield, reconstructedDescriptor, facts)
      : null;
  }, [historyCard, stackCard, object, onBattlefield, reconstructedDescriptor, facts]);

  const showAbilities = !stackCard && hasPriority && abilities.length > 0;
  const showCastOrPlay = !stackCard && hasPriority && canCastOrPlay && Boolean(onCastOrPlay);
  const showSpecialActions =
    !stackCard && hasPriority && specialActions.length > 0 && Boolean(onSpecialAction);

  const currentCardDomRect = (): DOMRect | undefined => {
    const tableEl = document.querySelector("[data-match-table]");
    const tableRect = tableEl?.getBoundingClientRect();
    const projected = getProjectedRect();
    if (projected && tableRect) {
      return new DOMRect(
        tableRect.left + projected.left,
        tableRect.top + projected.top,
        projected.width,
        projected.height,
      );
    }
    return cardHitRef.current?.getBoundingClientRect();
  };

  const actions = object
    ? [
        ...(showCastOrPlay && onCastOrPlay
          ? [
              {
                id: "play",
                label: castOrPlayLabel,
                choose: () => onCastOrPlay(object, currentCardDomRect()),
              },
            ]
          : []),
        ...(showAbilities
          ? abilities.map((ability) => ({
              id: "ability:" + ability.handle,
              label: <ChoiceText {...abilityChoice(ability)} />,
              choose: () => onActivateAbility(object, ability),
            }))
          : []),
        ...(showSpecialActions && onSpecialAction
          ? specialActions.map((item) => ({
              id: "special:" + item.id,
              label: <ChoiceText label={item.label} />,
              choose: () => onSpecialAction(object, item),
            }))
          : []),
      ]
    : [];

  const selected =
    actions.length === 1
      ? actions[0]
      : actions.find((item) => item.id === selection);
  const directPlay = actions.length === 1 && selected?.id === "play";
  const hasActions = actions.length > 0;
  const hasDetails = Boolean(details || hasActions);

  const cardLeftExpr = `calc(50% - ${layout.shiftLeftPx}px)`;
  const cardTopExpr = `calc(50% - ${layout.shiftUpPx}px)`;

  return (
    <div
      ref={containerRef}
      tabIndex={-1}
      role="dialog"
      aria-modal="true"
      aria-label={title}
      data-physical-inspect={inspectKey}
      className={s.physicalInspectLayer}
      onClick={(event) => {
        if (event.target === event.currentTarget) {
          onClose();
        }
      }}
      onContextMenu={(event) => {
        event.preventDefault();
        onClose();
      }}
    >
      {/* Invisible pointer-tilt hit surface over the actual 3D card actor */}
      <div
        ref={cardHitRef}
        data-physical-inspect-card=""
        data-card-cursor="grab"
        className={s.physicalInspectCardHit}
        style={{
          left: cardLeftExpr,
          top: cardTopExpr,
          width: `${layout.visualCardWidth}px`,
          height: `${layout.visualCardHeight}px`,
        }}
        onPointerMove={(event) => {
          const rect = event.currentTarget.getBoundingClientRect();
          const pt = normalizeCardPointer(rect, event.clientX, event.clientY);
          onPointerTilt(pt.x, pt.y);
        }}
        onPointerLeave={() => onPointerTilt(0, 0)}
      >
        <span className={s.physicalInspectSrSummary}>
          {title}
          {object?.identity.kind === "known" &&
            object.identity.characteristics.typeLine &&
            ` — ${object.identity.characteristics.typeLine}`}
          {object?.identity.kind === "known" &&
            object.identity.characteristics.rulesText &&
            `. ${object.identity.characteristics.rulesText}`}
          {roleCard && `. ${roleCard.oracleText}`}
        </span>
      </div>

      {hasDetails && (
        <div
          className={
            layout.stacked
              ? `${s.physicalInspectStackedDetails} ${s.inspectBelow}`
              : s.inspectDetails
          }
          style={
            {
              "--action-offset":
                !layout.stacked && layout.shiftLeftPx > 0
                  ? `${layout.shiftLeftPx}px`
                  : "0px",
              "--card-width": `${layout.visualCardWidth}px`,
            } as CSSProperties
          }
          onClick={(event) => event.stopPropagation()}
        >
          {!hasActions && details}
          {hasActions && (
            <div
              className={s.inspectAbilities}
              role="group"
              aria-label={`Actions for ${title}`}
            >
              <div className={s.inspectOptions}>
                {facts.length > 0 && (
                  <div className={s.inspectFacts}>{facts.join(" · ")}</div>
                )}
                {!directPlay &&
                  actions.map((item) => (
                    <div
                      key={item.id}
                      className={choice.option}
                      data-picked={selected === item}
                    >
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
                <button
                  type="button"
                  className={hud.secondaryActionBtn}
                  onClick={onClose}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  className={hud.primaryActionBtn}
                  disabled={commandPending || !selected}
                  onClick={() => {
                    if (!selected || commandPending) return;
                    selected.choose();
                    onClose();
                  }}
                >
                  {directPlay ? castOrPlayLabel : "Confirm"}
                </button>
              </div>
            </div>
          )}
        </div>
      )}

      {canFlip && (
        <div
          className={sheet.inspectActionRow}
          style={
            layout.stacked
              ? { top: `calc(${cardTopExpr} + ${layout.controlsTop}px)` }
              : {
                  left: cardLeftExpr,
                  transform: "translateX(-50%)",
                  top: `calc(${cardTopExpr} + ${layout.controlsTop}px)`,
                }
          }
          onClick={(event) => event.stopPropagation()}
        >
          <button
            type="button"
            className={hud.secondaryActionBtn}
            aria-pressed={flipped}
            onClick={onToggleFlip}
          >
            <RotateCw size={15} aria-hidden />
            <span>{flipped ? "Show front" : "Flip card"}</span>
          </button>
        </div>
      )}
    </div>
  );
}
