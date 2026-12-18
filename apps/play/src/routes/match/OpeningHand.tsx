import { useLayoutEffect, useRef, useState, type PointerEvent } from "react";
import { motion, useIsPresent, useReducedMotion } from "motion/react";
import type {
  PlayerDecision,
  PlayerObject,
} from "@spellwake/application-contracts";
import { ActionButton } from "@spellwake/ui";
import type { KingdomFace } from "./kingdoms-card";
import { handPosition } from "./hand-position";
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
  choosingCompanion = false,
  revealedCompanions,
  seatNames,
  kingdomFace,
  inspectRole,
  prints,
  pending,
  faceOf,
  inspect,
  answer,
  firstSeatId,
  firstName,
  viewerSeatId,
  deal = false,
  backUrl,
  fastMode = false,
  hidden = false,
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
  pending: boolean;
  faceOf: (card: PlayerObject) => string | undefined;
  inspect: (card: PlayerObject, rect: DOMRect) => void;
  answer: (response: Answer) => void;
  firstSeatId?: string | null | undefined;
  firstName?: string | undefined;
  viewerSeatId: string;
  /** The table has just launched and its projected library is visible. */
  deal?: boolean;
  backUrl?: string | undefined;
  fastMode?: boolean;
  hidden?: boolean;
}) {
  const slots = cards.length + Number(!!kingdomFace);
  const domain = decision?.domain;
  const bottom = !choosingCompanion && domain?.kind === "objects" ? domain : null;
  const limit = Number(bottom?.maximum ?? 0);
  const [order, setOrder] = useState<string[]>([]);
  const [selected, setSelected] = useState(cards.length === 1 ? cards[0]?.handle : undefined);
  const [over, setOver] = useState(false);
  const [peeking, setPeeking] = useState(false);
  const hand = useRef<HTMLDivElement>(null);
  const dealt = useRef(false);
  const reduced = useReducedMotion();
  const present = useIsPresent();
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
    <motion.section
      inert={!present}
      initial={false}
      exit={{ opacity: 0 }}
      transition={{ duration: fastMode || reduced ? 0 : 0.16 }}
      className={s.presentation}
      data-opening=""
      data-motion={!fastMode && !reduced}
      data-deal={deal && !fastMode && !reduced && !bottom}
      data-peeking={peeking}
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
          {choosingCompanion ? (cards.length > 1 ? "Choose a companion" : "Reveal companion?") : bottom
            ? `Put ${count} ${limit === 1 ? "card" : "cards"} on the bottom`
            : firstSeatId === viewerSeatId
              ? "You play first"
              : firstName ? `${firstName} plays first` : "Opening hand"}
        </h2>
        {!!revealedCompanions?.length && (
          <div className={s.reveals}>
            {revealedCompanions.map(card => {
              if (card.identity.kind !== "known") return null;
              const owner = card.ownerSeatId === viewerSeatId ? "You" : seatNames?.get(card.ownerSeatId) ?? "Opponent";
              return (
                <button key={card.handle} type="button" className={s.reveal}
                  onClick={e => inspect(card, e.currentTarget.getBoundingClientRect())}>
                  {owner} revealed <strong>{card.identity.characteristics.name}</strong>
                </button>
              );
            })}
          </div>
        )}
        </div>
        <div ref={hand} className={s.hand} data-companion={choosingCompanion || undefined}>
          {kingdomFace && (
            <button type="button" className={s.face} style={handPosition(0, slots)}
              onClick={e => inspectRole?.(e.currentTarget.getBoundingClientRect())}
              aria-label={`${kingdomFace.name}, Kingdoms role. ${kingdomFace.oracleText}`}>
              {kingdomFace.url
                ? <img className={s.image} src={kingdomFace.url} alt="" draggable={false} />
                : kingdomFace.name}
            </button>
          )}
          {cards.map((card, slot) => {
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
                style={handPosition(slot + Number(!!kingdomFace), slots)}
                aria-label={index < 0 ? name : `${name}, position ${index + 1}`}
                aria-pressed={choosingCompanion && cards.length > 1 ? selected === id : bottom ? index >= 0 : undefined}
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
                  if (choosingCompanion && selected !== id) setSelected(id);
                  else if (bottom) select(id, true);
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
          {choosingCompanion && (
            <>
              <ActionButton className={progress.other} disabled={pending}
                onClick={() => answer({ kind: "objects", objects: [] })}>Skip</ActionButton>
              <ActionButton className={progress.next} disabled={pending || !selected}
                onClick={() => selected && answer({ kind: "objects", objects: [selected] })}>Reveal</ActionButton>
            </>
          )}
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
        {peeking ? (choosingCompanion ? "Return to companions" : "Return to hand") : "View battlefield"}
      </ActionButton>
    </motion.section>
  );
}
