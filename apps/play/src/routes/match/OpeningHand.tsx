import { useEffect, useMemo, useRef, useState, type PointerEvent } from "react";
import { motion, useIsPresent, useReducedMotion } from "motion/react";
import type {
  PlayerDecision,
  PlayerObject,
} from "@spellwake/application-contracts";
import {
  CardInteractionController,
  computeOpeningHandLayout,
  resolveCardCursor,
  type LivePhysicalOpeningHandCard,
  type LivePhysicalOpeningHandDrag,
  type LivePhysicalOpeningHandState,
  type LiveSceneCard,
} from "@spellwake/game-scene";
import { ActionButton } from "@spellwake/ui";
import type { KingdomFace } from "./kingdoms-card";
import { usePhysicalDecisionHost } from "./PhysicalDecisionHost";
import type { ReadyMatch } from "../../match/match-sources";
import { visiblePrint, type MatchPrints } from "../../match/match-prints";
import type { ReconciledMovementFrame } from "../../match/movement-reconciler";
import * as s from "./opening.css";
import * as stage from "./decision-stage.css";

type Answer = Extract<
  Parameters<ReadyMatch["sendAction"]>[0],
  { kind: "choose" }
>["response"];

function samePhysicalOpeningHandState(
  a: LivePhysicalOpeningHandState | null,
  b: LivePhysicalOpeningHandState | null,
): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  if (
    a.seatId !== b.seatId ||
    a.mode !== b.mode ||
    a.dealFromLibrary !== b.dealFromLibrary ||
    a.peeking !== b.peeking ||
    a.hoveredKey !== b.hoveredKey ||
    a.cards.length !== b.cards.length
  ) {
    return false;
  }
  const ad = a.draggedCard;
  const bd = b.draggedCard;
  if (ad !== bd) {
    if (
      !ad ||
      !bd ||
      ad.key !== bd.key ||
      ad.stageX !== bd.stageX ||
      ad.stageY !== bd.stageY ||
      ad.gripOffsetX !== bd.gripOffsetX ||
      ad.gripOffsetY !== bd.gripOffsetY
    ) {
      return false;
    }
  }
  for (let i = 0; i < a.cards.length; i++) {
    const ac = a.cards[i]!;
    const bc = b.cards[i]!;
    if (
      ac.key !== bc.key ||
      ac.visualId !== bc.visualId ||
      ac.faceUrl !== bc.faceUrl ||
      ac.backFaceUrl !== bc.backFaceUrl ||
      ac.selectable !== bc.selectable ||
      ac.selected !== bc.selected ||
      ac.orderIndex !== bc.orderIndex ||
      ac.deck !== bc.deck ||
      ac.print !== bc.print
    ) {
      return false;
    }
  }
  return true;
}

function homeLibraryRect(): DOMRect | null {
  if (typeof document === "undefined") return null;
  return (
    document
      .querySelector("[data-home-library]")
      ?.getBoundingClientRect() ?? null
  );
}

/**
 * Lightweight, zero-card-face HTML controls paired 1:1 with the real 3D
 * physical Opening Hand / London Mulligan / Companion actors rendered in
 * Foreground space inside `live-match-scene.ts`.
 *
 * Owns ONLY the title, revealed companion links, transparent accessible hit
 * buttons aligned to the 3D slots, bottom-order badges, and Keep / Mulligan /
 * Confirm / View battlefield controls. Never renders DOM card faces or images.
 */
export function OpeningHand({
  decision,
  cards,
  choosingCompanion = false,
  revealedCompanions,
  seatNames,
  kingdomFace,
  inspectRole,
  prints,
  movementFrame,
  deck,
  pending,
  faceOf,
  inspect,
  answer,
  firstSeatId,
  firstName,
  viewerSeatId,
  deal = false,
  fastMode = false,
  hidden = false,
  inspectedKey = null,
  onPhysicalStateChange,
  onHoverCard,
  onDragCard,
  onPeekingChange,
  interaction: interactionProp,
}: {
  /** The hand may already be visible before our turn in mulligan order. */
  decision: PlayerDecision | null;
  cards: readonly PlayerObject[];
  choosingCompanion?: boolean;
  revealedCompanions?: readonly PlayerObject[];
  seatNames?: ReadonlyMap<string, string>;
  kingdomFace?: KingdomFace | undefined;
  inspectRole?: (rect: DOMRect) => void;
  prints: MatchPrints;
  movementFrame?: ReconciledMovementFrame | undefined;
  deck?: LiveSceneCard["deck"] | undefined;
  pending: boolean;
  faceOf: (card: PlayerObject) => string | undefined;
  inspect: (card: PlayerObject, rect: DOMRect) => void;
  answer: (response: Answer) => void;
  firstSeatId?: string | null | undefined;
  firstName?: string | undefined;
  viewerSeatId: string;
  /** The table has just launched and its projected library is visible. */
  deal?: boolean;
  fastMode?: boolean;
  hidden?: boolean;
  inspectedKey?: string | null | undefined;
  onPhysicalStateChange?: (state: LivePhysicalOpeningHandState | null) => void;
  onHoverCard?: (key: string | null) => void;
  onDragCard?: (drag: LivePhysicalOpeningHandDrag | null) => void;
  onPeekingChange?: (peeking: boolean) => void;
  interaction?: CardInteractionController | undefined;
}) {
  const decisionHost = usePhysicalDecisionHost();
  const localInteractionRef = useRef<CardInteractionController | null>(null);
  if (!interactionProp && !decisionHost && !localInteractionRef.current) {
    localInteractionRef.current = new CardInteractionController();
  }
  const interaction =
    interactionProp ?? decisionHost?.interaction ?? localInteractionRef.current!;
  const domain = decision?.domain;
  const bottom = !choosingCompanion && domain?.kind === "objects" ? domain : null;
  const limit = Number(bottom?.maximum ?? 0);
  const [order, setOrder] = useState<string[]>([]);
  const [selected, setSelected] = useState(
    cards.length === 1 ? cards[0]?.handle : undefined,
  );
  const [over, setOver] = useState(false);
  const [peeking, setPeeking] = useState(false);
  const [hoveredKey, setHoveredKey] = useState<string | null>(null);
  const [draggedCard, setDraggedCard] =
    useState<LivePhysicalOpeningHandDrag | null>(null);
  const [viewport, setViewport] = useState(() => ({
    width: typeof window !== "undefined" ? window.innerWidth : 1280,
    height: typeof window !== "undefined" ? window.innerHeight : 720,
  }));
  useEffect(() => {
    if (typeof window === "undefined") return;
    const onResize = () =>
      setViewport({ width: window.innerWidth, height: window.innerHeight });
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  const reduced = useReducedMotion();
  const present = useIsPresent();
  const drop = useRef<HTMLDivElement>(null);
  const pointer = useRef<{
    gripOffsetX: number;
    gripOffsetY: number;
    lastMoveMs: number;
    id: number;
    moved: boolean;
  } | null>(null);
  const suppressClick = useRef(false);

  const canSelect = (id: string) => Boolean(bottom?.objects.includes(id) && !pending);
  const select = (id: string, toggle: boolean) => {
    if (!canSelect(id)) return;
    setOrder((previous) => {
      if (previous.includes(id))
        return toggle ? previous.filter((item) => item !== id) : previous;
      return previous.length < limit ? [...previous, id] : previous;
    });
  };

  const onTarget = (e: PointerEvent) => {
    const library = homeLibraryRect();
    const dropRect = drop.current?.getBoundingClientRect() ?? null;
    return [dropRect, library].some(
      (rect) =>
        rect &&
        e.clientX >= rect.left &&
        e.clientX <= rect.right &&
        e.clientY >= rect.top &&
        e.clientY <= rect.bottom,
    );
  };

  const releaseDrag = (cancelled = true) => {
    if (pointer.current) {
      interaction.endPointer(pointer.current.id, cancelled);
    }
    pointer.current = null;
    setDraggedCard(null);
    onDragCard?.(null);
    setOver(false);
  };

  useEffect(() => {
    if (hidden) {
      if (peeking) setPeeking(false);
      if (pointer.current) releaseDrag(true);
    }
  }, [hidden, peeking]);

  const lastPeekingRef = useRef(false);
  useEffect(() => {
    const next = !hidden && peeking;
    if (lastPeekingRef.current !== next) {
      lastPeekingRef.current = next;
      onPeekingChange?.(next);
    }
  }, [hidden, peeking, onPeekingChange]);

  useEffect(
    () => () => {
      if (lastPeekingRef.current) {
        lastPeekingRef.current = false;
        onPeekingChange?.(false);
      }
    },
    [onPeekingChange],
  );

  useEffect(() => {
    if (hidden || (!peeking && !draggedCard)) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      if (draggedCard) {
        suppressClick.current = true;
        releaseDrag();
      } else if (peeking) {
        setPeeking(false);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [hidden, peeking, draggedCard]);

  const mode: LivePhysicalOpeningHandState["mode"] = choosingCompanion
    ? "companion"
    : bottom
      ? "bottom"
      : "opening";

  const physicalCards = useMemo((): readonly LivePhysicalOpeningHandCard[] => {
    const list: LivePhysicalOpeningHandCard[] = [];
    if (kingdomFace) {
      list.push({
        key: `${viewerSeatId}:role`,
        faceUrl: kingdomFace.url,
        fallback: {
          name: kingdomFace.name,
          typeLine: kingdomFace.typeLine,
          rulesText: kingdomFace.oracleText,
        },
        deck,
      });
    }
    for (const card of cards) {
      const known =
        card.identity.kind === "known" ? card.identity.characteristics : null;
      const print = visiblePrint(prints, card);
      const faceUrl = faceOf(card);
      const isTransformed = Boolean(card.transformFace?.backFaceUp);
      const backFaceUrl = print?.backUrl
        ? ((isTransformed ? print.url : print.backUrl) ?? undefined)
        : undefined;
      const bottomIdx = order.indexOf(card.handle);
      const isSelected =
        choosingCompanion && cards.length > 1
          ? selected === card.handle
          : bottom
            ? bottomIdx >= 0
            : false;
      list.push({
        key: card.handle,
        visualId: movementFrame?.objectVisualIds.get(card.handle),
        faceUrl,
        backFaceUrl,
        fallback: known
          ? {
              name: known.name,
              typeLine: known.typeLine,
              rulesText: known.rulesText,
              stats:
                known.printedPower != null && known.printedToughness != null
                  ? `${known.printedPower}/${known.printedToughness}`
                  : undefined,
            }
          : { name: "Face-down card" },
        print: faceUrl ? print?.treatment : undefined,
        deck,
        selectable: canSelect(card.handle) || (choosingCompanion && cards.length > 1),
        selected: isSelected,
        orderIndex: bottomIdx >= 0 ? bottomIdx + 1 : undefined,
      });
    }
    return list;
  }, [
    kingdomFace,
    viewerSeatId,
    deck,
    cards,
    prints,
    faceOf,
    order,
    choosingCompanion,
    selected,
    bottom,
    movementFrame,
    pending,
  ]);

  const physicalState = useMemo((): LivePhysicalOpeningHandState | null => {
    if (hidden || physicalCards.length === 0) return null;
    return {
      seatId: viewerSeatId,
      mode,
      dealFromLibrary: deal && !choosingCompanion && !bottom,
      peeking,
      cards: physicalCards,
      hoveredKey: inspectedKey ? null : hoveredKey,
      draggedCard,
    };
  }, [
    hidden,
    physicalCards,
    viewerSeatId,
    mode,
    deal,
    choosingCompanion,
    bottom,
    peeking,
    inspectedKey,
    hoveredKey,
    draggedCard,
  ]);

  const lastPhysicalStateRef = useRef<LivePhysicalOpeningHandState | null>(null);
  useEffect(() => {
    if (samePhysicalOpeningHandState(lastPhysicalStateRef.current, physicalState)) {
      return;
    }
    lastPhysicalStateRef.current = physicalState;
    onPhysicalStateChange?.(physicalState);
  }, [physicalState, onPhysicalStateChange]);

  useEffect(
    () => () => {
      if (pointer.current) {
        interaction.endPointer(pointer.current.id, true);
        pointer.current = null;
      }
      if (lastPhysicalStateRef.current !== null) {
        lastPhysicalStateRef.current = null;
        onPhysicalStateChange?.(null);
      }
      onHoverCard?.(null);
      onDragCard?.(null);
    },
    [interaction, onPhysicalStateChange, onHoverCard, onDragCard],
  );

  const layout = useMemo(
    () =>
      computeOpeningHandLayout({
        cards: physicalCards,
        viewportWidth: viewport.width,
        viewportHeight: viewport.height,
        mode,
        hoveredKey: inspectedKey ? null : hoveredKey,
        draggedCard,
        inspectedKey,
      }),
    [
      physicalCards,
      viewport.width,
      viewport.height,
      mode,
      inspectedKey,
      hoveredKey,
      draggedCard,
    ],
  );

  // Keep the bottom order while the player checks another board or overview.
  if (hidden) return null;
  const options = domain?.kind === "options" ? domain.options : [];
  const keep = options.find((option) => /^keep\b/i.test(option.label));
  const count =
    ["zero", "one", "two", "three", "four", "five", "six", "seven"][limit] ??
    limit;

  return (
    <motion.section
      inert={!present}
      initial={false}
      exit={{ opacity: 0 }}
      transition={{ duration: fastMode || reduced ? 0 : 0.16 }}
      className={s.presentation}
      data-opening=""
      data-physical-opening="true"
      data-motion={!fastMode && !reduced}
      data-deal={deal && !fastMode && !reduced && !bottom}
      data-peeking={peeking}
      data-dragging={draggedCard ? "true" : undefined}
      onKeyDown={(event) => {
        if (peeking && event.key === "Escape") {
          event.stopPropagation();
          setPeeking(false);
        }
      }}
      aria-label={choosingCompanion ? "Companion reveal" : "Opening hand"}
    >
      <div className={s.focus} aria-hidden={peeking} inert={peeking}>
        <div className={s.openingTitle}>
          <h2 className={s.heading} role="status">
            {choosingCompanion
              ? cards.length > 1
                ? "Choose a companion"
                : "Reveal companion?"
              : bottom
                ? `Put ${count} ${limit === 1 ? "card" : "cards"} on the bottom`
                : firstSeatId === viewerSeatId
                  ? "You play first"
                  : firstName
                    ? `${firstName} plays first`
                    : "Opening hand"}
          </h2>
          {!!revealedCompanions?.length && (
            <div className={s.reveals}>
              {revealedCompanions.map((card) => {
                if (card.identity.kind !== "known") return null;
                const owner =
                  card.ownerSeatId === viewerSeatId
                    ? "You"
                    : seatNames?.get(card.ownerSeatId) ?? "Opponent";
                return (
                  <button
                    key={card.handle}
                    type="button"
                    className={s.reveal}
                    onClick={(e) =>
                      inspect(card, e.currentTarget.getBoundingClientRect())
                    }
                  >
                    {owner} revealed{" "}
                    <strong>{card.identity.characteristics.name}</strong>
                  </button>
                );
              })}
            </div>
          )}
        </div>

        {/* Reserves the vertical band occupied by the 3D cards so title sits above and actions sit below */}
        <div className={s.handSpacer} aria-hidden="true" />

        <div className={s.openingHandActions} ref={drop} data-over={over}>
          {choosingCompanion && (
            <>
              <ActionButton
                treatment="form"
                emphasis="neutral"
                className={s.openingHandBtn}
                disabled={pending}
                onClick={() => answer({ kind: "objects", objects: [] })}
              >
                Skip
              </ActionButton>
              <ActionButton
                treatment="form"
                emphasis="primary"
                className={s.openingHandBtn}
                disabled={pending || !selected}
                onClick={() =>
                  selected && answer({ kind: "objects", objects: [selected] })
                }
              >
                Reveal
              </ActionButton>
            </>
          )}
          {!domain && (
            <ActionButton
              treatment="form"
              emphasis="neutral"
              className={s.openingHandBtn}
              disabled
              role="status"
            >
              {seatNames && seatNames.size > 2
                ? "Waiting for players…"
                : "Waiting for opponent…"}
            </ActionButton>
          )}
          {[
            ...options.filter((option) => option !== keep),
            ...(keep ? [keep] : []),
          ].map((option) => (
            <ActionButton
              key={option.handle}
              treatment="form"
              emphasis={option === keep ? "primary" : "neutral"}
              className={s.openingHandBtn}
              disabled={pending}
              onClick={() => answer({ kind: "option", option: option.handle })}
            >
              {option.label}
            </ActionButton>
          ))}
          {bottom && (
            <ActionButton
              treatment="form"
              emphasis="primary"
              className={s.openingHandBtn}
              disabled={
                pending ||
                order.length < Number(bottom.minimum) ||
                order.length > limit
              }
              onClick={() => answer({ kind: "objects", objects: order })}
            >
              Confirm
            </ActionButton>
          )}
        </div>
      </div>
      {/* Transparent accessible hit buttons aligned 1:1 over the real 3D Foreground cards */}
      <div
        className={s.physicalHandLayer}
        aria-hidden={peeking}
        inert={peeking}
      >
        {kingdomFace &&
          (() => {
            const roleKey = `${viewerSeatId}:role`;
            const slot = layout.slotsByKey.get(roleKey);
            if (!slot) return null;
            return (
              <button
                type="button"
                key={roleKey}
                className={s.physicalHitSlot}
                data-card-cursor={resolveCardCursor({
                  targetKind: "card",
                  disabled: peeking,
                })}
                style={{
                  left: `${slot.stageCenterX - slot.stageWidth / 2}px`,
                  top: `${slot.stageCenterY - slot.stageHeight / 2}px`,
                  width: `${slot.stageWidth}px`,
                  height: `${slot.stageHeight}px`,
                  zIndex: slot.depthOrder,
                  transform: `rotate(${slot.angleRad}rad)`,
                }}
                onPointerEnter={() => {
                  setHoveredKey(roleKey);
                  onHoverCard?.(roleKey);
                }}
                onPointerLeave={() => {
                  setHoveredKey((cur) => (cur === roleKey ? null : cur));
                  onHoverCard?.(null);
                }}
                onClick={(e) =>
                  inspectRole?.(e.currentTarget.getBoundingClientRect())
                }
                aria-label={`${kingdomFace.name}, Kingdoms role. ${kingdomFace.oracleText}`}
              />
            );
          })()}
        {cards.map((card) => {
          const id = card.handle;
          const slot = layout.slotsByKey.get(id);
          if (!slot) return null;
          const index = order.indexOf(id);
          const name =
            card.identity.kind === "known"
              ? card.identity.characteristics.name
              : "Face-down card";
          return (
            <button
              type="button"
              key={id}
              className={s.physicalHitSlot}
              data-opening-card={id}
              data-card-cursor={resolveCardCursor({
                targetKind: "card",
                held: draggedCard?.key === id,
                disabled: pending,
              })}
              style={{
                left: `${slot.stageCenterX - slot.stageWidth / 2}px`,
                top: `${slot.stageCenterY - slot.stageHeight / 2}px`,
                width: `${slot.stageWidth}px`,
                height: `${slot.stageHeight}px`,
                zIndex: slot.depthOrder,
                transform: `rotate(${slot.angleRad}rad)`,
              }}
              aria-label={index < 0 ? name : `${name}, position ${index + 1}`}
              aria-pressed={
                choosingCompanion && cards.length > 1
                  ? selected === id
                  : bottom
                    ? index >= 0
                    : undefined
              }
              disabled={pending}
              data-selectable={canSelect(id) || undefined}
              onPointerEnter={() => {
                if (!pointer.current) {
                  setHoveredKey(id);
                  onHoverCard?.(id);
                }
              }}
              onPointerLeave={() => {
                setHoveredKey((cur) => (cur === id ? null : cur));
                onHoverCard?.(null);
              }}
              onContextMenu={(e) => {
                e.preventDefault();
                inspect(card, e.currentTarget.getBoundingClientRect());
              }}
              onPointerDown={(e) => {
                if (!e.isPrimary || e.button !== 0) return;
                suppressClick.current = false;
                if (!canSelect(id)) return;
                const decision = interaction.beginPointerDown({
                  targetKind: "card",
                  visualId: id,
                  pointerId: e.pointerId,
                  pointerType: e.pointerType,
                  clientX: e.clientX,
                  clientY: e.clientY,
                  thresholdPx: 6,
                  holdDelayMs: Number.POSITIVE_INFINITY,
                });
                if (
                  !decision.allowCardClick &&
                  decision.owner !== "mandatory-decision" &&
                  decision.owner !== "ordinary-card"
                ) {
                  interaction.endPointer(e.pointerId, true);
                  return;
                }
                const rect = e.currentTarget.getBoundingClientRect();
                pointer.current = {
                  gripOffsetX: e.clientX - (rect.left + rect.width / 2),
                  gripOffsetY: e.clientY - (rect.top + rect.height / 2),
                  lastMoveMs: performance.now(),
                  id: e.pointerId,
                  moved: false,
                };
                try {
                  e.currentTarget.setPointerCapture(e.pointerId);
                } catch {
                  // Synthetic test events may lack active pointer capture.
                }
              }}
              onPointerMove={(e) => {
                const start = pointer.current;
                if (!start || e.pointerId !== start.id) return;
                const nowMs = performance.now();
                const dtSec = Math.min(0.05, Math.max(1 / 120, (nowMs - start.lastMoveMs) / 1000));
                start.lastMoveMs = nowMs;
                const dragStep = interaction.handlePointerMove({
                  pointerId: e.pointerId,
                  clientX: e.clientX,
                  clientY: e.clientY,
                  dtSec,
                  cardHalfWidthPx: Math.max(40, slot.stageWidth * 0.5),
                  reducedMotion: Boolean(reduced),
                });
                if (!dragStep?.held) return;
                start.moved = true;
                suppressClick.current = true;
                const tableRect = document
                  .querySelector("[data-match-table]")
                  ?.getBoundingClientRect();
                const dragPose: LivePhysicalOpeningHandDrag = {
                  key: id,
                  stageX: tableRect ? e.clientX - tableRect.left : e.clientX,
                  stageY: tableRect ? e.clientY - tableRect.top : e.clientY,
                  gripOffsetX: start.gripOffsetX,
                  gripOffsetY: start.gripOffsetY,
                };
                setDraggedCard(dragPose);
                onDragCard?.(dragPose);
                setOver(Boolean(onTarget(e)));
              }}
              onPointerUp={(e) => {
                if (e.pointerId !== pointer.current?.id) return;
                if (pointer.current.moved && onTarget(e)) select(id, false);
                releaseDrag(false);
              }}
              onLostPointerCapture={() => releaseDrag(true)}
              onPointerCancel={() => releaseDrag(true)}
              onClick={(e) => {
                const keyboard = e.detail === 0;
                if (
                  (!keyboard && suppressClick.current) ||
                  !interaction.shouldAcceptCardClick(id, keyboard)
                ) {
                  return;
                }
                if (choosingCompanion && selected !== id) setSelected(id);
                else if (bottom) select(id, true);
                else inspect(card, e.currentTarget.getBoundingClientRect());
              }}
            >
              {index >= 0 && limit > 1 && (
                <span className={s.number}>{index + 1}</span>
              )}
            </button>
          );
        })}
      </div>
      <ActionButton
        treatment="compact-form"
        className={stage.peek}
        onClick={() => setPeeking(!peeking)}
      >
        {peeking
          ? choosingCompanion
            ? "Return to companions"
            : "Return to hand"
          : "View battlefield"}
      </ActionButton>
    </motion.section>
  );
}
