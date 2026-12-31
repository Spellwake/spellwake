import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactElement,
  type WheelEvent as ReactWheelEvent,
} from "react";
import type { PlayerObject } from "@spellwake/application-contracts";
import {
  CardInteractionController,
  clampPhysicalPileScroll,
  computePhysicalPileLayout,
  exposedPhysicalPileIndex,
  maxPhysicalPileScroll,
  resolveCardCursor,
  type LivePhysicalPileKind,
  type PhysicalPileSlotPose,
} from "@spellwake/game-scene";
import type { StackBrowserCard } from "../../match/browsed-pile";
import { usePhysicalDecisionHost } from "./PhysicalDecisionHost";
import * as s from "./card-overlays.css";

type DragState = {
  pointerId: number;
  startX: number;
  originScroll: number;
  pressedIndex: number | null;
  lastMoveMs: number;
  moved: boolean;
};

function cardAccessibleLabel(card: StackBrowserCard): string {
  if (!card.faceUp) return "Face-down card";
  if (card.object?.identity.kind === "known") {
    return card.object.identity.characteristics.name;
  }
  return card.fallbackTitle ?? "Card";
}

/**
 * Zero-chrome interaction overlay paired directly with the live 3D pile fan
 * rendered in Foreground space inside `live-match-scene.ts`.
 *
 * - Graveyard & Exile: STRICTLY zero visible chrome (no title, no owner header,
 *   no tabs, no panel, no close button). The 3D cards ARE the interface.
 * - Library: ONLY the upgraded tactile bottom scrub slider (~58% desktop width,
 *   zero title, zero competing numeric labels).
 * - Stays continuously mounted while a card from the fan is inspected so the
 *   remaining fan never closes or reopens and the inspected card returns
 *   straight into its reserved slot.
 */
export function PhysicalPileChrome({
  kind,
  seatId,
  accessibleLabel,
  cards,
  viewport,
  scrollPosition,
  onScrollChange,
  hoveredIndex,
  onHoverIndexChange,
  inspectedKey,
  onSelectCard,
  onInspectCard,
  onInspectHistoryCard,
  onClose,
  interaction: interactionProp,
}: {
  kind: LivePhysicalPileKind;
  seatId: string;
  accessibleLabel: string;
  cards: readonly StackBrowserCard[];
  viewport: { width: number; height: number };
  scrollPosition: number;
  onScrollChange: (nextScroll: number) => void;
  hoveredIndex: number | null;
  onHoverIndexChange: (nextIndex: number | null) => void;
  inspectedKey: string | null;
  onSelectCard: (object: PlayerObject, rect?: DOMRect) => void;
  onInspectCard: (object: PlayerObject, rect?: DOMRect) => void;
  onInspectHistoryCard?: ((card: StackBrowserCard, rect?: DOMRect) => void) | undefined;
  onClose: () => void;
  interaction?: CardInteractionController | undefined;
}): ReactElement {
  const decisionHost = usePhysicalDecisionHost();
  const localInteractionRef = useRef<CardInteractionController | null>(null);
  if (!interactionProp && !decisionHost && !localInteractionRef.current) {
    localInteractionRef.current = new CardInteractionController();
  }
  const interaction =
    interactionProp ?? decisionHost?.interaction ?? localInteractionRef.current!;
  const layerRef = useRef<HTMLDivElement>(null);
  const dragRef = useRef<DragState | null>(null);
  const lastPressRef = useRef<{ pressedIndex: number | null; moved: boolean } | null>(null);
  const [focusedIndex, setFocusedIndex] = useState(0);
  const idPrefix = useId();
  const count = cards.length;
  const maxScroll = maxPhysicalPileScroll(count);
  const clampedScroll = clampPhysicalPileScroll(scrollPosition, count);
  const inspecting = inspectedKey !== null;

  const inspectedIndex = useMemo(() => {
    if (!inspectedKey) return null;
    const idx = cards.findIndex((c) => c.id === inspectedKey);
    return idx >= 0 ? idx : null;
  }, [cards, inspectedKey]);

  const layout = useMemo(
    () =>
      computePhysicalPileLayout({
        count,
        scrollPosition: clampedScroll,
        viewportWidth: viewport.width,
        viewportHeight: viewport.height,
        kind,
        hoveredIndex: inspecting ? null : hoveredIndex,
        inspectedIndex,
      }),
    [
      count,
      clampedScroll,
      viewport.width,
      viewport.height,
      kind,
      inspecting,
      hoveredIndex,
      inspectedIndex,
    ],
  );

  // Clamp keyboard focus when pile contents shrink.
  useEffect(() => {
    setFocusedIndex((prev) => (count <= 0 ? 0 : Math.min(prev, count - 1)));
  }, [count]);

  // Focus the interaction layer on open and whenever returning from inspection.
  useEffect(() => {
    if (!inspecting) {
      layerRef.current?.focus({ preventScroll: true });
    }
  }, [inspecting, kind, seatId]);

  // Escape closes the pile when no card inspection is active above it.
  useEffect(() => {
    if (inspecting) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [inspecting, onClose]);

  const scrollTo = useCallback(
    (next: number) => {
      const clamped = clampPhysicalPileScroll(next, count);
      onScrollChange(clamped);
      if (count > 0) {
        const minVisible = Math.max(0, Math.floor(clamped));
        const maxVisible = Math.min(count - 1, Math.ceil(clamped) + 6);
        setFocusedIndex((prev) =>
          Math.max(minVisible, Math.min(maxVisible, prev)),
        );
      }
    },
    [count, onScrollChange],
  );

  const stepSelection = useCallback(
    (nextIndex: number) => {
      if (count <= 0) return;
      const clamped = Math.max(0, Math.min(count - 1, Math.round(nextIndex)));
      setFocusedIndex(clamped);
      if (maxScroll > 0) {
        const minVisible = Math.floor(clampedScroll);
        const maxVisible = Math.ceil(clampedScroll) + 6;
        if (clamped < minVisible) {
          scrollTo(clamped);
        } else if (clamped > maxVisible) {
          scrollTo(clamped - 6);
        }
      }
      const target = cards[clamped];
      onHoverIndexChange(target?.faceUp ? clamped : null);
    },
    [cards, clampedScroll, count, maxScroll, onHoverIndexChange, scrollTo],
  );

  const activateCardAt = useCallback(
    (index: number, readOnly: boolean, element?: Element | null) => {
      const card = cards[index];
      // Strict concealment privacy: concealed cards can never be inspected or selected.
      if (!card?.faceUp) return;
      const rect = element?.getBoundingClientRect();
      if (card.object?.identity.kind === "known") {
        if (readOnly) {
          onInspectCard(card.object, rect);
        } else {
          onSelectCard(card.object, rect);
        }
        return;
      }
      if (card.fallbackTitle || card.planarName || card.schemeName || card.revealedFace) {
        onInspectHistoryCard?.(card, rect);
      }
    },
    [cards, onInspectCard, onInspectHistoryCard, onSelectCard],
  );

  const handleWheel = useCallback(
    (event: ReactWheelEvent<HTMLDivElement>) => {
      event.stopPropagation();
      if (inspecting || count <= 0 || event.ctrlKey) return;
      const raw =
        Math.abs(event.deltaX) > Math.abs(event.deltaY)
          ? event.deltaX
          : event.deltaY;
      const px = raw * (event.deltaMode ? 32 : 1);
      if (maxScroll > 0) {
        scrollTo(clampedScroll + px / 92);
      } else if (Math.abs(px) >= 24) {
        stepSelection(focusedIndex + Math.sign(px));
      }
    },
    [
      clampedScroll,
      count,
      focusedIndex,
      inspecting,
      maxScroll,
      scrollTo,
      stepSelection,
    ],
  );

  const handleLayerKeyDown = useCallback(
    (event: ReactKeyboardEvent<HTMLDivElement>) => {
      if (inspecting) return;
      if (event.target instanceof HTMLInputElement) return;
      if (event.ctrlKey || event.altKey || event.metaKey) return;
      const moves: Record<string, number> = {
        ArrowLeft: focusedIndex - 1,
        ArrowRight: focusedIndex + 1,
        Home: 0,
        End: Math.max(0, count - 1),
        PageUp: focusedIndex - 7,
        PageDown: focusedIndex + 7,
      };
      const target = moves[event.key];
      if (target !== undefined) {
        event.preventDefault();
        event.stopPropagation();
        stepSelection(target);
      } else if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        event.stopPropagation();
        if (!event.repeat) {
          const el = layerRef.current?.querySelector(
            `[data-pile-index="${focusedIndex}"]`,
          );
          activateCardAt(focusedIndex, false, el);
        }
      }
    },
    [activateCardAt, count, focusedIndex, inspecting, stepSelection],
  );

  const handlePointerDown = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      if (inspecting || !event.isPrimary || event.button !== 0) return;
      if (
        event.target instanceof Element &&
        event.target.closest("[data-physical-library-scrubber]")
      ) {
        return;
      }
      const bounds = event.currentTarget.getBoundingClientRect();
      const stageX = event.clientX - bounds.left;
      const stageY = event.clientY - bounds.top;
      const leaf =
        event.target instanceof Element
          ? event.target.closest<HTMLElement>("[data-pile-index]")
          : null;
      const hitIndex = leaf
        ? Number(leaf.dataset.pileIndex)
        : exposedPhysicalPileIndex(layout, stageX, stageY);
      const pressedIndex =
        hitIndex !== null && Number.isFinite(hitIndex) ? hitIndex : null;
      const visualId =
        (pressedIndex !== null ? cards[pressedIndex]?.id : undefined) ??
        `${seatId}:${kind}`;
      interaction.beginPointerDown({
        targetKind: pressedIndex !== null ? "card" : "pile",
        visualId,
        pointerId: event.pointerId,
        pointerType: event.pointerType,
        clientX: event.clientX,
        clientY: event.clientY,
        thresholdPx: 6,
        holdDelayMs: Number.POSITIVE_INFINITY,
      });
      lastPressRef.current = null;
      dragRef.current = {
        pointerId: event.pointerId,
        startX: event.clientX,
        originScroll: clampedScroll,
        pressedIndex,
        lastMoveMs: performance.now(),
        moved: false,
      };
    },
    [cards, clampedScroll, inspecting, interaction, kind, layout, seatId],
  );

  const handlePointerMove = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      if (inspecting) return;
      const drag = dragRef.current;
      if (drag && event.buttons && drag.pointerId === event.pointerId) {
        const nowMs = performance.now();
        const dtSec = Math.min(0.05, Math.max(1 / 120, (nowMs - drag.lastMoveMs) / 1000));
        drag.lastMoveMs = nowMs;
        const dragStep = interaction.handlePointerMove({
          pointerId: event.pointerId,
          clientX: event.clientX,
          clientY: event.clientY,
          dtSec,
          cardHalfWidthPx: Math.max(40, layout.stridePx * 0.6),
        });
        if (!dragStep?.held) return;
        const dx = event.clientX - drag.startX;
        if (!drag.moved) {
          drag.moved = true;
          try {
            event.currentTarget.setPointerCapture(event.pointerId);
          } catch {
            // Synthetic pointer events in tests may not have an active pointerId.
          }
        }
        onHoverIndexChange(null);
        if (maxScroll > 0) {
          const stepPx = Math.max(42, layout.stridePx * 1.08);
          scrollTo(drag.originScroll - dx / stepPx);
        }
        return;
      }
      if (event.pointerType === "mouse" && !event.buttons) {
        if (
          event.target instanceof Element &&
          event.target.closest("[data-physical-library-scrubber]")
        ) {
          onHoverIndexChange(null);
          return;
        }
        const bounds = event.currentTarget.getBoundingClientRect();
        const hit = exposedPhysicalPileIndex(
          layout,
          event.clientX - bounds.left,
          event.clientY - bounds.top,
        );
        if (hit !== null && cards[hit]?.faceUp) {
          onHoverIndexChange(hit);
        } else {
          onHoverIndexChange(null);
        }
      }
    },
    [cards, inspecting, interaction, layout, maxScroll, onHoverIndexChange, scrollTo],
  );

  const handlePointerUp = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      const drag = dragRef.current;
      if (!drag || drag.pointerId !== event.pointerId) return;
      const release = interaction.endPointer(event.pointerId, false);
      if (drag.moved) {
        try {
          event.currentTarget.releasePointerCapture(event.pointerId);
        } catch {
          // Ignore if pointer capture was not active.
        }
      }
      lastPressRef.current = {
        pressedIndex: drag.pressedIndex,
        moved: drag.moved || Boolean(release?.wasHeld),
      };
      dragRef.current = null;
    },
    [interaction],
  );

  const handlePointerCancel = useCallback(() => {
    const drag = dragRef.current;
    if (drag) {
      interaction.endPointer(drag.pointerId, true);
    }
    dragRef.current = null;
    lastPressRef.current = null;
  }, [interaction]);

  // Ensure a press that ends outside the pile layer or while unmounting never
  // leaves an active pointer wedged inside the shared CardInteractionController.
  useEffect(() => {
    const releaseIfActive = (event?: PointerEvent) => {
      const drag = dragRef.current;
      if (!drag) return;
      if (event && event.pointerId !== drag.pointerId) return;
      interaction.endPointer(drag.pointerId, true);
      dragRef.current = null;
    };
    const onBlur = () => releaseIfActive();
    window.addEventListener("pointerup", releaseIfActive);
    window.addEventListener("pointercancel", releaseIfActive);
    window.addEventListener("blur", onBlur);
    return () => {
      releaseIfActive();
      window.removeEventListener("pointerup", releaseIfActive);
      window.removeEventListener("pointercancel", releaseIfActive);
      window.removeEventListener("blur", onBlur);
    };
  }, [interaction]);

  const handleContextMenu = useCallback(
    (event: ReactPointerEvent<HTMLDivElement> | React.MouseEvent<HTMLDivElement>) => {
      if (inspecting) return;
      event.preventDefault();
      event.stopPropagation();
      if (dragRef.current) {
        interaction.endPointer(dragRef.current.pointerId, true);
      }
      dragRef.current = null;
      const bounds = event.currentTarget.getBoundingClientRect();
      const hit = exposedPhysicalPileIndex(
        layout,
        event.clientX - bounds.left,
        event.clientY - bounds.top,
      );
      if (hit !== null) {
        const el = layerRef.current?.querySelector(`[data-pile-index="${hit}"]`);
        activateCardAt(hit, true, el);
      }
    },
    [activateCardAt, inspecting, interaction, layout],
  );

  const showLibraryScrubber = kind === "library" && maxScroll > 0;
  const scrubFraction = maxScroll > 0 ? clampedScroll / maxScroll : 0;

  return (
    <div
      ref={layerRef}
      tabIndex={-1}
      role="listbox"
      aria-label={accessibleLabel}
      aria-orientation="horizontal"
      aria-activedescendant={count > 0 ? `${idPrefix}-${focusedIndex}` : undefined}
      data-physical-pile={kind}
      data-pile-seat={seatId}
      data-pile-inspecting={inspecting ? "true" : undefined}
      className={s.physicalPileLayer}
      onWheel={handleWheel}
      onKeyDown={handleLayerKeyDown}
      onPointerDown={handlePointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={handlePointerUp}
      onPointerCancel={handlePointerCancel}
      onPointerLeave={(event) => {
        if (event.pointerType === "mouse" && !event.buttons) {
          onHoverIndexChange(null);
        }
      }}
      onContextMenu={handleContextMenu}
      onClick={(event) => {
        if (inspecting) return;
        const press = lastPressRef.current;
        lastPressRef.current = null;
        if (press?.moved) return;
        if (
          event.target instanceof Element &&
          event.target.closest("[data-physical-library-scrubber]")
        ) {
          return;
        }
        const leaf =
          event.target instanceof Element
            ? event.target.closest<HTMLElement>("[data-pile-index]")
            : null;
        const index =
          press !== null
            ? press.pressedIndex
            : leaf
              ? Number(leaf.dataset.pileIndex)
              : null;
        if (index === null || !Number.isFinite(index)) {
          onClose();
          return;
        }
        const clickedCard = cards[index];
        if (
          clickedCard &&
          !interaction.shouldAcceptCardClick(clickedCard.id, event.detail === 0)
        ) {
          return;
        }
        const el =
          leaf ?? layerRef.current?.querySelector(`[data-pile-index="${index}"]`);
        activateCardAt(index, false, el);
      }}
    >
      {layout.slots.map((slot: PhysicalPileSlotPose) => {
        const card = cards[slot.index];
        if (!card) return null;
        const label = cardAccessibleLabel(card);
        const hiddenFace = !card.faceUp;
        return (
          <div
            key={card.id}
            id={`${idPrefix}-${slot.index}`}
            role="option"
            tabIndex={-1}
            aria-label={label}
            aria-selected={slot.raised || slot.reserved}
            aria-posinset={slot.index + 1}
            aria-setsize={count}
            data-pile-index={slot.index}
            data-pile-card-key={card.id}
            data-hidden-face={hiddenFace ? "true" : undefined}
            data-playable={Boolean(card.faceUp && card.playable) ? "true" : undefined}
            data-reserved-slot={slot.reserved ? "true" : undefined}
            data-card-cursor={resolveCardCursor({
              targetKind: "card",
              held: Boolean(dragRef.current?.moved),
              interactive: !hiddenFace,
            })}
            className={s.physicalPileCardHit}
            style={{
              left: `${slot.stageCenterX - slot.stageWidth / 2}px`,
              top: `${slot.stageCenterY - slot.stageHeight / 2}px`,
              width: `${slot.stageWidth}px`,
              height: `${slot.stageHeight}px`,
              zIndex: Math.round(slot.depthOrder),
              transform: `rotate(${slot.angleRad}rad)`,
            }}
          />
        );
      })}

      {showLibraryScrubber && (
        <div
          className={s.physicalLibraryScrubDock}
          data-physical-library-scrubber=""
          onPointerDown={(event) => event.stopPropagation()}
          onClick={(event) => event.stopPropagation()}
        >
          <div className={s.physicalLibraryScrubHit}>
            <div className={s.physicalLibraryScrubTrack} aria-hidden="true">
              <div
                className={s.physicalLibraryScrubFill}
                style={{ width: `${(scrubFraction * 100).toFixed(3)}%` }}
              />
            </div>
            <div
              className={s.physicalLibraryScrubThumb}
              aria-hidden="true"
              style={{ left: `${(scrubFraction * 100).toFixed(3)}%` }}
            />
            <input
              type="range"
              className={s.physicalLibraryScrubInput}
              aria-label={`Browse ${accessibleLabel}`}
              aria-valuetext={`Position ${Math.round(clampedScroll) + 1} of ${count}`}
              min={0}
              max={maxScroll}
              step={0.01}
              value={clampedScroll}
              onChange={(event) => {
                const next = Number(event.currentTarget.value);
                if (Number.isFinite(next)) {
                  scrollTo(next);
                  setFocusedIndex(
                    Math.min(Math.max(0, count - 1), Math.max(0, Math.round(next))),
                  );
                }
              }}
              onKeyDown={(event) => {
                // Step by whole cards on keyboard navigation while keeping
                // continuous float scrubbing for pointer & touch gestures.
                let nextScroll: number | null = null;
                if (event.key === "ArrowRight" || event.key === "ArrowUp") {
                  nextScroll = Math.floor(clampedScroll) + 1;
                } else if (event.key === "ArrowLeft" || event.key === "ArrowDown") {
                  nextScroll = Math.ceil(clampedScroll) - 1;
                } else if (event.key === "PageUp") {
                  nextScroll = clampedScroll - 7;
                } else if (event.key === "PageDown") {
                  nextScroll = clampedScroll + 7;
                } else if (event.key === "Home") {
                  nextScroll = 0;
                } else if (event.key === "End") {
                  nextScroll = maxScroll;
                }
                if (nextScroll !== null) {
                  event.preventDefault();
                  event.stopPropagation();
                  const clampedNext = clampPhysicalPileScroll(nextScroll, count);
                  scrollTo(clampedNext);
                  setFocusedIndex(
                    Math.min(Math.max(0, count - 1), Math.max(0, Math.round(clampedNext))),
                  );
                }
              }}
            />
          </div>
        </div>
      )}
    </div>
  );
}
