import { useLayoutEffect, useRef, useState, type PointerEvent } from "react";
import { useReducedMotion } from "motion/react";
import type {
  PlayerDecision,
  PlayerObject,
} from "@spellwake/application-contracts";
import { ActionButton } from "@spellwake/ui";
import { assignInlineVars } from "@vanilla-extract/dynamic";
import type { ReadyMatch } from "../../match/match-sources";
import { visiblePrint, type MatchPrints } from "../../match/match-prints";
import { MatchCardFace } from "./MatchCardFace";
import { dealOpeningCards, homeLibrary } from "./opening-deal";
import * as s from "./opening.css";
import * as progress from "./match-progress.css";
import * as stage from "./decision-stage.css";

type Answer = Extract<
  Parameters<ReadyMatch["sendAction"]>[0],
  { kind: "choose" }
>["response"];

/** The server offers the actions and, after keep, the exact bottom count. */
export function OpeningHand({
  decision,
  cards,
  prints,
  pending,
  faceOf,
  inspect,
  answer,
  firstSeatId,
  viewerSeatId,
  deal = false,
  backUrl,
  fastMode = false,
  hidden = false,
}: {
  /** The hand may already be visible before our turn in mulligan order. */
  decision: PlayerDecision | null;
  cards: readonly PlayerObject[];
  prints: MatchPrints;
  pending: boolean;
  faceOf: (card: PlayerObject) => string | undefined;
  inspect: (card: PlayerObject, rect: DOMRect) => void;
  answer: (response: Answer) => void;
  firstSeatId?: string | null | undefined;
  viewerSeatId: string;
  /** The table has just launched and its projected library is visible. */
  deal?: boolean;
  backUrl?: string | undefined;
  fastMode?: boolean;
  hidden?: boolean;
}) {
  const domain = decision?.domain;
  const bottom = domain?.kind === "objects" ? domain : null;
  const limit = Number(bottom?.maximum ?? 0);
  const [order, setOrder] = useState<string[]>([]);
  const [over, setOver] = useState(false);
  const [peeking, setPeeking] = useState(false);
  const hand = useRef<HTMLDivElement>(null);
  const dealt = useRef(false);
  const reduced = useReducedMotion();
  useLayoutEffect(() => {
    // Consume a launch even if motion is off or the player is viewing another
    // board. Returning to this decision should show the cards immediately.
    if (!deal || dealt.current || decision?.kind === "bottom" || !cards.length)
      return;
    dealt.current = true;
    if (hand.current && !fastMode && !reduced) dealOpeningCards(hand.current);
  }, [deal, decision?.kind, cards.length, fastMode, reduced]);
  const drop = useRef<HTMLDivElement>(null);
  const pointer = useRef<{
    x: number;
    y: number;
    id: number;
    moved: boolean;
  } | null>(null);
  const suppressClick = useRef(false);
  const canSelect = (id: string) => bottom?.objects.includes(id) && !pending;
  const select = (id: string, toggle: boolean) => {
    if (!canSelect(id)) return;
    setOrder((previous) => {
      if (previous.includes(id))
        return toggle ? previous.filter((item) => item !== id) : previous;
      return previous.length < limit ? [...previous, id] : previous;
    });
  };
  const onTarget = (e: PointerEvent) => {
    const library = homeLibrary(e.currentTarget);
    return [drop.current, library].some((node) => {
      const rect = node?.getBoundingClientRect();
      return (
        rect &&
        e.clientX >= rect.left &&
        e.clientX <= rect.right &&
        e.clientY >= rect.top &&
        e.clientY <= rect.bottom
      );
    });
  };
  const release = (e: PointerEvent<HTMLButtonElement>) => {
    pointer.current = null;
    e.currentTarget.style.removeProperty("translate");
    delete e.currentTarget.dataset.dragging;
    setOver(false);
  };

  // Keep the bottom order while the player checks another board or overview.
  if (hidden) return null;
  const options = domain?.kind === "options" ? domain.options : [];
  const keep = options.find((option) => /^keep\b/i.test(option.label));
  const count =
    ["zero", "one", "two", "three", "four", "five", "six", "seven"][limit] ??
    limit;
  return (
    <section
      className={s.presentation}
      data-opening=""
      data-peeking={peeking}
      onKeyDown={(event) => {
        if (peeking && event.key === "Escape") {
          event.stopPropagation();
          setPeeking(false);
        }
      }}
      aria-label="Opening hand"
    >
      <div className={s.focus} aria-hidden={peeking}>
        <h2 className={s.heading} role="status">
          {bottom
            ? `Put ${count} ${limit === 1 ? "card" : "cards"} on the bottom`
            : firstSeatId === viewerSeatId
              ? "You play first"
              : "Opening hand"}
        </h2>
        <div ref={hand} className={s.hand}>
          {cards.map((card, slot) => {
            const arc =
              cards.length > 1 ? (2 * slot) / (cards.length - 1) - 1 : 0;
            const id = card.handle;
            const index = order.indexOf(id);
            const name =
              card.identity.kind === "known"
                ? card.identity.characteristics.name
                : "Face-down card";
            const url = faceOf(card);
            return (
              <button
                type="button"
                key={id}
                className={s.face}
                style={assignInlineVars({
                  [s.tilt]: `${arc * 11}deg`,
                  [s.sag]: `${arc * arc * 16}%`,
                  [s.spread]: `${96 / Math.max(cards.length, 7)}vw`,
                })}
                aria-label={index < 0 ? name : `${name}, position ${index + 1}`}
                aria-pressed={bottom ? index >= 0 : undefined}
                disabled={pending}
                data-selectable={canSelect(id) || undefined}
                onContextMenu={(e) => {
                  e.preventDefault();
                  inspect(card, e.currentTarget.getBoundingClientRect());
                }}
                onPointerDown={(e) => {
                  if (!e.isPrimary || e.button !== 0) return;
                  suppressClick.current = false;
                  if (!canSelect(id)) return;
                  pointer.current = {
                    x: e.clientX,
                    y: e.clientY,
                    id: e.pointerId,
                    moved: false,
                  };
                  e.currentTarget.setPointerCapture(e.pointerId);
                }}
                onPointerMove={(e) => {
                  const start = pointer.current;
                  if (!start || e.pointerId !== start.id) return;
                  const x = e.clientX - start.x;
                  const y = e.clientY - start.y;
                  if (!start.moved && Math.hypot(x, y) < 6) return;
                  start.moved = true;
                  suppressClick.current = true;
                  e.currentTarget.dataset.dragging = "true";
                  e.currentTarget.style.translate = `${x}px ${y}px`;
                  setOver(Boolean(onTarget(e)));
                }}
                onPointerUp={(e) => {
                  if (e.pointerId !== pointer.current?.id) return;
                  if (pointer.current.moved && onTarget(e)) select(id, false);
                  release(e);
                }}
                onLostPointerCapture={release}
                onPointerCancel={release}
                onClick={(e) => {
                  if (e.detail && suppressClick.current) return;
                  if (bottom) select(id, true);
                  else inspect(card, e.currentTarget.getBoundingClientRect());
                }}
              >
                {url ? (
                  <MatchCardFace
                    url={url}
                    name={name}
                    print={visiblePrint(prints, card)}
                    className={s.image}
                  />
                ) : (
                  name
                )}
                {backUrl && !bottom && (
                  <img
                    data-deal-back=""
                    src={backUrl}
                    className={s.image}
                    draggable={false}
                    alt=""
                    style={{
                      position: "absolute",
                      inset: 0,
                      backfaceVisibility: "hidden",
                      transform: "rotateY(180deg) translateZ(0.5px)",
                    }}
                  />
                )}
                {index >= 0 && limit > 1 && (
                  <span className={s.number}>{index + 1}</span>
                )}
              </button>
            );
          })}
        </div>
        <div className={progress.actions} ref={drop} data-over={over}>
          {!domain && (
            <span role="status" className={s.waiting}>
              Waiting for opening decisions…
            </span>
          )}
          {[
            ...options.filter((option) => option !== keep),
            ...(keep ? [keep] : []),
          ].map((option) => (
            <ActionButton
              key={option.handle}
              className={option === keep ? progress.next : progress.other}
              disabled={pending}
              onClick={() => answer({ kind: "option", option: option.handle })}
            >
              {option.label}
            </ActionButton>
          ))}
          {bottom && (
            <ActionButton
              className={progress.next}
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
      <ActionButton
        treatment="compact-form"
        className={stage.peek}
        onClick={() => setPeeking(!peeking)}
      >
        {peeking ? "Return to hand" : "View battlefield"}
      </ActionButton>
    </section>
  );
}
