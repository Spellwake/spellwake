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
  CardInteractionController,
  normalizeCardPointer,
  resolveCardCursor,
  type LivePhysicalInspectionState,
  type ProjectedCardRect,
} from "@spellwake/game-scene";
import type { PlayerObject, PlayerSnapshot } from "@spellwake/application-contracts";
import type { SpecialActionItem } from "../../match/action-wiring";
import { battlefieldStats, inspectionFacts } from "../../match/battlefield-stats";
import type { ReconstructedCardDescriptor } from "../../match/reconstructed-card";
import { faceDownLabel } from "../../match/face-down-art";
import { CARD_RATIO } from "../../match/table-model";
import { abilityChoice } from "./AbilityChoice";
import { cardDetails, inspectedValue, StatReading } from "./CardCounters";
import { ChoiceText, RulesText } from "./DecisionStage";
import type { KingdomFace } from "./kingdoms-card";
import { usePhysicalDecisionHost } from "./PhysicalDecisionHost";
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

export type PhysicalHelperCard = {
  name: string;
  typeLine?: string | undefined;
  oracleText: string;
  ownerName?: string | undefined;
  actionLabel?: string | undefined;
  onActivate?: (() => void) | undefined;
};

function cardTitle(
  object: PlayerObject | null,
  roleCard?: KingdomFace,
  helperCard?: PhysicalHelperCard,
  stackCard?: { entry: PlayerSnapshot["stack"][number]; controller?: string | undefined; lines: readonly string[] },
  historyCard?: PhysicalHistoryCard,
): string {
  if (helperCard) return helperCard.name;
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
  helperCard,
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
  helperCard?: PhysicalHelperCard | undefined;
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
  const callbacksRef = useRef({ onClose, onToggleFlip, onPointerTilt });
  callbacksRef.current = { onClose, onToggleFlip, onPointerTilt };

  useEffect(() => {
    const previousFocus =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    const el = containerRef.current;
    el?.focus({ preventScroll: true });
    return () => {
      callbacksRef.current.onPointerTilt(0, 0);
      if (previousFocus && previousFocus.isConnected) {
        previousFocus.focus({ preventScroll: true });
      }
    };
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        callbacksRef.current.onClose();
        return;
      }
      if (event.key === "Tab") {
        const root = containerRef.current;
        if (root) {
          const focusables = Array.from(
            root.querySelectorAll<HTMLElement>(
              'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
            ),
          ).filter((node) => node.offsetParent !== null);
          if (focusables.length === 0) {
            event.preventDefault();
            root.focus({ preventScroll: true });
          } else {
            const first = focusables[0]!;
            const last = focusables[focusables.length - 1]!;
            const active = document.activeElement;
            if (event.shiftKey) {
              if (active === first || !root.contains(active)) {
                event.preventDefault();
                last.focus();
              }
            } else if (active === last || !root.contains(active)) {
              event.preventDefault();
              first.focus();
            }
          }
        }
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
        callbacksRef.current.onToggleFlip();
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
    };
  }, [canFlip, inspectKey]);

  const title = cardTitle(object, roleCard, helperCard, stackCard, historyCard);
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
        face?.printedLoyalty !== null && face?.printedLoyalty !== undefined
          ? `Loyalty ${face.printedLoyalty}`
          : undefined,
        face?.printedDefense !== undefined ? `Defense ${face.printedDefense}` : undefined,
      ].filter((line): line is string => Boolean(line));
      if (!lines.length) return null;
      return (
        <section className={s.cardDetails} aria-label="Card details">
          {lines.map((line, i) => (
            <div key={i} className={s.inspectFacts}>
              <RulesText text={line} />
            </div>
          ))}
        </section>
      );
    }
    if (stackCard) {
      const info = [
        stackCard.controller ? `Controlled by ${stackCard.controller}` : undefined,
        ...stackCard.lines,
      ].filter((line): line is string => Boolean(line));
      if (!info.length) return null;
      return (
        <section className={s.cardDetails} aria-label="Card details">
          {info.map((line, i) => (
            <div key={i} className={s.inspectFacts}>
              <RulesText text={line} />
            </div>
          ))}
        </section>
      );
    }
    if (helperCard) {
      // The 3D Emblem / Monarch / City's Blessing card face already prints its
      // own title, type line, and oracle text — never duplicate it beside the card.
      return null;
    }
    return object ? cardDetails(object, facts) : null;
  }, [historyCard, stackCard, helperCard, object, facts]);
  const value = object && !stackCard && !helperCard && !historyCard
    ? inspectedValue(object, onBattlefield, facts, flipped) : null;
  const stats = useMemo(() => {
    const face = historyCard?.revealedFace;
    if (historyCard) {
      return face && face.printedPower !== null && face.printedToughness !== null
        ? { power: face.printedPower, toughness: face.printedToughness, powerTone: "normal", toughnessTone: "normal" }
        : null;
    }
    return object && onBattlefield && !stackCard && !helperCard
      ? battlefieldStats(object, reconstructedDescriptor) : null;
  }, [historyCard, stackCard, helperCard, object, onBattlefield, reconstructedDescriptor]);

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

  const actions = helperCard?.onActivate && hasPriority
    ? [
        {
          id: "helper:activate",
          label: helperCard.actionLabel ?? "Activate",
          choose: helperCard.onActivate,
        },
      ]
    : object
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

  // Playing the card is its one call to action, under the card. Everything the
  // card itself can do reads as rules text, so even a single ability sits beside it.
  const isPrimary = (id: string) => id === "play" || id === "helper:activate";
  const primaryAction = actions.find(({ id }) => isPrimary(id));
  const sideActions = actions.filter(({ id }) => !isPrimary(id));
  const hasSideActions = sideActions.length > 0;
  const hasDetails = Boolean(details || stats || value || hasSideActions);
  const decisionHost = usePhysicalDecisionHost();
  const localControllerRef = useRef<CardInteractionController | null>(null);
  if (!decisionHost?.interaction && !localControllerRef.current) {
    localControllerRef.current = new CardInteractionController();
  }
  const interaction = decisionHost?.interaction ?? localControllerRef.current;
  const activePointerIdRef = useRef<number | null>(null);
  const lastMoveMsRef = useRef<number>(0);
  const suppressBackdropClickRef = useRef<boolean>(false);
  const suppressBackdropTimerRef = useRef<number | null>(null);
  const [inspectHeld, setInspectHeld] = useState(false);

  useEffect(() => {
    interaction?.setInspectedCard(inspectKey);
    return () => {
      activePointerIdRef.current = null;
      suppressBackdropClickRef.current = false;
      if (suppressBackdropTimerRef.current !== null) {
        window.clearTimeout(suppressBackdropTimerRef.current);
        suppressBackdropTimerRef.current = null;
      }
      interaction?.setInspectedCard(null);
      if (!decisionHost?.interaction) {
        interaction?.reset();
      }
      setInspectHeld(false);
    };
  }, [inspectKey, interaction, decisionHost]);

  const finishInspectPointer = (
    element: HTMLDivElement,
    pointerId: number,
    cancelled: boolean,
  ): void => {
    if (activePointerIdRef.current !== pointerId) return;
    activePointerIdRef.current = null;
    if (element.hasPointerCapture(pointerId)) {
      element.releasePointerCapture(pointerId);
    }
    const release = interaction?.endPointer(pointerId, cancelled);
    if (release?.suppressClick) {
      suppressBackdropClickRef.current = true;
      if (suppressBackdropTimerRef.current !== null) {
        window.clearTimeout(suppressBackdropTimerRef.current);
      }
      suppressBackdropTimerRef.current = window.setTimeout(() => {
        suppressBackdropTimerRef.current = null;
        suppressBackdropClickRef.current = false;
      }, 0);
    }
    setInspectHeld(false);
  };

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
        if (suppressBackdropClickRef.current) {
          suppressBackdropClickRef.current = false;
          return;
        }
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
        data-card-cursor={resolveCardCursor({
          targetKind: "card",
          held: inspectHeld,
        })}
        className={s.physicalInspectCardHit}
        style={{
          left: cardLeftExpr,
          top: cardTopExpr,
          width: `${layout.visualCardWidth}px`,
          height: `${layout.visualCardHeight}px`,
        }}
        onPointerDown={(event) => {
          if (!event.isPrimary || event.button !== 0) return;
          if (activePointerIdRef.current !== null) return;
          if (!interaction) return;
          suppressBackdropClickRef.current = false;
          activePointerIdRef.current = event.pointerId;
          const now = performance.now();
          lastMoveMsRef.current = now;
          try {
            event.currentTarget.setPointerCapture(event.pointerId);
          } catch {
            // Synthetic or non-capturable pointers safely fall back.
          }
          interaction.beginPointerDown({
            targetKind: "card",
            visualId: inspectKey,
            pointerId: event.pointerId,
            pointerType: event.pointerType,
            clientX: event.clientX,
            clientY: event.clientY,
            nowMs: now,
          });
          setInspectHeld(true);
        }}
        onPointerMove={(event) => {
          const rect = event.currentTarget.getBoundingClientRect();
          const pt = normalizeCardPointer(rect, event.clientX, event.clientY);
          onPointerTilt(pt.x, pt.y);
          if (activePointerIdRef.current !== event.pointerId) return;
          const now = performance.now();
          interaction?.handlePointerMove({
            pointerId: event.pointerId,
            clientX: event.clientX,
            clientY: event.clientY,
            dtSec: Math.max(0.001, (now - lastMoveMsRef.current) * 0.001),
            cardHalfWidthPx: Math.max(1, rect.width * 0.5),
            nowMs: now,
          });
          lastMoveMsRef.current = now;
        }}
        onPointerUp={(event) => {
          finishInspectPointer(event.currentTarget, event.pointerId, false);
        }}
        onPointerCancel={(event) => {
          finishInspectPointer(event.currentTarget, event.pointerId, true);
        }}
        onLostPointerCapture={(event) => {
          finishInspectPointer(event.currentTarget, event.pointerId, true);
        }}
        onPointerLeave={() => {
          if (activePointerIdRef.current === null) {
            onPointerTilt(0, 0);
          }
        }}
      >
        <span className={s.physicalInspectSrSummary}>
          {title}
          {object?.identity.kind === "known" &&
            object.identity.characteristics.typeLine &&
            `. ${object.identity.characteristics.typeLine}`}
          {object?.identity.kind === "known" &&
            object.identity.characteristics.rulesText &&
            `. ${object.identity.characteristics.rulesText}`}
          {roleCard && `. ${roleCard.oracleText}`}
          {helperCard && `. ${helperCard.oracleText}`}
        </span>
      </div>

      {hasDetails && (
        <div
          // A different card flies in from its own place, so its notes settle again.
          key={inspectKey}
          className={layout.stacked ? s.inspectBelow : s.inspectDetails}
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
          <div className={s.inspectPanel}>
            {(details || hasSideActions) && <div className={s.inspectScroll}>
              {details}
              {hasSideActions && (
                <div className={s.inspectActions} role="group" aria-label={`Actions for ${title}`}>
                  {sideActions.map((item) => (
                    <button
                      key={item.id}
                      type="button"
                      className={s.inspectAction}
                      disabled={commandPending}
                      onClick={() => {
                        if (commandPending) return;
                        item.choose();
                        onClose();
                      }}
                    >
                      {item.label}
                    </button>
                  ))}
                </div>
              )}
            </div>}
            <StatReading stats={stats} value={value} />
          </div>
        </div>
      )}

      {(canFlip || primaryAction) && (
        <div
          key={`actions:${inspectKey}`}
          className={s.inspectActionRow}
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
          {canFlip && (
            <button
              type="button"
              className={s.inspectFlipBtn}
              aria-pressed={flipped}
              onClick={onToggleFlip}
            >
              <RotateCw size={15} aria-hidden />
              <span>{flipped ? "Show front" : "Flip card"}</span>
            </button>
          )}
          {primaryAction && (
            <button
              type="button"
              className={s.inspectPrimaryBtn}
              disabled={commandPending}
              onClick={() => {
                if (commandPending) return;
                primaryAction.choose();
                onClose();
              }}
            >
              {primaryAction.label}
            </button>
          )}
        </div>
      )}
    </div>
  );
}
