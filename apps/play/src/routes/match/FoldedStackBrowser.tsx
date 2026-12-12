import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import { RangeSlider } from "@spellwake/ui";
import type { AppearanceSelection, PlayerObject } from "@spellwake/application-contracts";
import { foldedFan } from "@spellwake/game-scene";
import { useAccountSummary } from "../../data/account";
import { resolveDeckSleeve } from "../../cosmetics/sleeve-catalog";
import { usePaintedSleeveDataUrl } from "../../cosmetics/use-painted-sleeve";
import { visiblePrint, type MatchPrints } from "../../match/match-prints";
import { MatchCardFace } from "./MatchCardFace";
import * as s from "./card-overlays.css";

export interface StackBrowserCard {
  id: string;
  object: PlayerObject | null;
  faceUp: boolean;
  /** Optional display title for face-up stack abilities without a visible card object. */
  fallbackTitle?: string | undefined;
  /** Optional subtitle for face-up stack abilities without a visible card object. */
  fallbackSubtitle?: string | undefined;
}

function labelForCard(card: StackBrowserCard, index: number): string {
  if (card.faceUp && card.object && card.object.identity.kind === "known") {
    return card.object.identity.characteristics.name;
  }
  if (card.faceUp && card.fallbackTitle) {
    return card.fallbackTitle;
  }
  return `Face-down card ${index + 1}`;
}

/** A mixed zone can contain face-down objects from different decks. */
function ObjectBack({ appearance }: { appearance: AppearanceSelection | null | undefined }): ReactElement | null {
  const url = usePaintedSleeveDataUrl(appearance ? resolveDeckSleeve(appearance) : null, true, 512);
  return url ? <img src={url} alt="" className={s.fanCardImg} /> : null;
}

/**
 * Universal Folded-Fan Stack Browser (S1-06 Rev 2):
 * Shared continuous folded-fan browser for Library (mixed face-down and face-up),
 * Graveyard, Exile, and Command piles with zero modal box.
 */
export function FoldedStackBrowser({
  open,
  title,
  cards,
  prints,
  seatId,
  appearances,
  faceOf,
  onSelectCard,
  onClose,
}: {
  open: boolean;
  title: string;
  cards: readonly StackBrowserCard[];
  prints: MatchPrints;
  seatId?: string | undefined;
  appearances?: ReadonlyMap<string, AppearanceSelection> | undefined;
  faceOf: (object: PlayerObject) => string | undefined;
  onSelectCard: (object: PlayerObject) => void;
  onClose: () => void;
}): ReactElement | null {
  // Replays and spectator snapshots carry no presentation. They share the
  // viewer's equipped choices with MatchTable. A live seat always owns its art.
  const account = useAccountSummary().data?.defaults;
  const appearance = appearances ? (seatId ? appearances.get(seatId) : null) : account;
  const sleeveUrl = usePaintedSleeveDataUrl(
    appearance ? resolveDeckSleeve(appearance) : null,
    open && cards.some((card) => !card.faceUp),
    512,
  );
  const backdropRef = useRef<HTMLDivElement>(null);
  const [targetFocus, setTargetFocus] = useState(0);
  const [displayFocus, setDisplayFocus] = useState(0);
  const springRef = useRef({ pos: 0, vel: 0, target: 0 });

  useEffect(() => {
    if (!open) return;
    const mid = Math.max(0, Math.min(cards.length - 1, Math.floor(cards.length / 2)));
    springRef.current = { pos: mid, vel: 0, target: mid };
    setTargetFocus(mid);
    setDisplayFocus(mid);
  }, [open, title, cards.length]);

  useEffect(() => {
    if (!open) return;
    springRef.current.target = targetFocus;
    let raf = 0;
    let last = performance.now();
    const stiffness = 115;
    const damping = 18.5;
    const tick = (now: number) => {
      const dt = Math.min(0.05, Math.max(0.001, (now - last) / 1000));
      last = now;
      const st = springRef.current;
      const force = (st.target - st.pos) * stiffness - st.vel * damping;
      st.vel += force * dt;
      st.pos += st.vel * dt;
      if (
        Math.abs(st.target - st.pos) < 0.004 &&
        Math.abs(st.vel) < 0.01
      ) {
        st.pos = st.target;
        st.vel = 0;
        setDisplayFocus(st.target);
        return;
      }
      setDisplayFocus(st.pos);
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [open, targetFocus]);

  const focus = targetFocus;
  const setFocus = setTargetFocus;

  useEffect(() => {
    if (!open) return;
    const opener = document.activeElement;
    backdropRef.current?.focus({ preventScroll: true });
    return () => {
      if (opener instanceof HTMLElement && opener.isConnected) {
        opener.focus({ preventScroll: true });
      }
    };
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        onClose();
        return;
      }
      if (event.target instanceof HTMLInputElement) return;
      if (event.key === "ArrowLeft") {
        event.preventDefault();
        setFocus((current) => Math.max(0, current - 1));
      } else if (event.key === "ArrowRight") {
        event.preventDefault();
        setFocus((current) => Math.min(cards.length - 1, current + 1));
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [open, cards.length, onClose]);

  const poses = useMemo(
    () => foldedFan(cards.length, displayFocus),
    [cards.length, displayFocus],
  );

  if (!open) return null;

  return (
    <div
      ref={backdropRef}
      tabIndex={-1}
      className={s.fanBackdrop}
      role="dialog"
      aria-modal="true"
      aria-label={title}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
      onWheel={(event) => {
        if (cards.length <= 1) return;
        const delta = Math.abs(event.deltaX) > Math.abs(event.deltaY)
          ? event.deltaX
          : event.deltaY;
        if (delta === 0) return;
        setFocus((current) =>
          Math.max(0, Math.min(cards.length - 1, current + (delta > 0 ? 1 : -1))),
        );
      }}
    >
      {cards.length === 0 ? (
        <div className={s.fanEmpty}>No cards in {title.toLowerCase()}.</div>
      ) : (
        <>
          <div className={s.fanStage}>
            {cards.map((card, index) => {
              const pose = poses[index];
              if (!pose) return null;
              const isFocused = index === Math.round(focus);
              const knownObject =
                card.faceUp &&
                card.object !== null &&
                card.object.identity.kind === "known";
              const known = knownObject || Boolean(card.faceUp && card.fallbackTitle);
              const artUrl =
                knownObject && card.object ? faceOf(card.object) : undefined;
              const translateX = pose.x * 112;
              const translateY = -pose.y * 92 + (isFocused ? -26 : 0);
              const rotateDeg = (pose.angle * 180) / Math.PI;
              const scale = isFocused ? 1.12 : pose.folded ? 0.9 : 1;
              return (
                <button
                  key={card.id}
                  type="button"
                  className={s.fanCardButton}
                  data-focused={isFocused ? "true" : undefined}
                  data-hidden-face={!known ? "true" : undefined}
                  aria-label={labelForCard(card, index)}
                  style={{
                    zIndex: isFocused ? cards.length + 20 : Math.round(pose.depth) + 1,
                    transform: `translate(-50%, -50%) translate3d(${translateX.toFixed(1)}px, ${translateY.toFixed(1)}px, 0) rotate(${rotateDeg.toFixed(2)}deg) scale(${scale})`,
                  }}
                  onPointerEnter={(event) => {
                    if (event.pointerType === "mouse") setFocus(index);
                  }}
                  onFocus={() => setFocus(index)}
                  onClick={() => {
                    if (!isFocused) {
                      setFocus(index);
                      return;
                    }
                    if (knownObject && card.object) {
                      onSelectCard(card.object);
                    }
                  }}
                >
                  {!known ? (
                    seatId || !appearances ? (
                      sleeveUrl && <img src={sleeveUrl} alt="" className={s.fanCardImg} />
                    ) : (
                      <ObjectBack appearance={card.object && appearances?.get(card.object.ownerSeatId)} />
                    )
                  ) : artUrl ? (
                    <MatchCardFace
                      url={artUrl}
                      name={labelForCard(card, index)}
                      print={visiblePrint(prints, card.object)}
                      className={s.fanCardImg}
                    />
                  ) : (
                    <div className={s.fanCardFallback}>
                      <strong>{labelForCard(card, index)}</strong>
                      {card.object?.identity.kind === "known" ? (
                        <span>{card.object.identity.characteristics.typeLine}</span>
                      ) : card.fallbackSubtitle ? (
                        <span>{card.fallbackSubtitle}</span>
                      ) : null}
                    </div>
                  )}
                </button>
              );
            })}
          </div>

          {cards.length > 7 && (
            <div className={s.fanScrubWrap}>
              <RangeSlider
                label={`Scrub through ${title}`}
                min={0}
                max={cards.length - 1}
                step={1}
                value={Math.round(focus)}
                valueText={`Card ${Math.round(focus) + 1} of ${cards.length}`}
                onValueChange={(next) => setFocus(Math.round(next))}
              />
            </div>
          )}
        </>
      )}
    </div>
  );
}
