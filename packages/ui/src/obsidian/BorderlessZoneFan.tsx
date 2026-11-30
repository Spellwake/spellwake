import { useEffect, useRef, useState, type ReactElement } from "react";
import { RangeSlider } from "../preferences/RangeSlider";
import * as s from "./obsidian.css";

export interface ZoneFanCard {
  id: string;
  name: string;
  artUrl?: string;
  /** Optional type line shown when art is unavailable for a known face-up card. */
  typeLine?: string;
  /** False renders the card back sleeve instead of face art. Defaults to true. */
  faceUp?: boolean;
  playable?: boolean;
}

export interface BorderlessZoneFanProps {
  /** Quiet floating serif label, e.g. "Library · 44" or "Graveyard · 6". */
  caption: string;
  cards: readonly ZoneFanCard[];
  /** Card back sleeve URL used when a card has `faceUp === false`. */
  backArtUrl?: string;
  /** Empty message shown when `cards` is empty. */
  emptyText?: string;
  /** "overlay" renders full-screen click-outside-to-dismiss; "inline" embeds directly in a gallery. */
  presentation?: "overlay" | "inline";
  open?: boolean;
  onSelectCard?: (card: ZoneFanCard) => void;
  onClose?: () => void;
}

/**
 * Borderless 3D zone fan viewer. Intentionally omits web-modal header bars and
 * [X] close buttons: click outside or press Esc to dismiss.
 */
export function BorderlessZoneFan({
  caption,
  cards,
  backArtUrl,
  emptyText,
  presentation = "overlay",
  open = true,
  onSelectCard,
  onClose,
}: BorderlessZoneFanProps): ReactElement | null {
  const dialogRef = useRef<HTMLDivElement>(null);
  const [focusIndex, setFocusIndex] = useState(() =>
    Math.min(Math.floor(cards.length / 2), Math.max(0, cards.length - 1)),
  );

  useEffect(() => {
    if (!open) return;
    setFocusIndex(
      cards.length === 0
        ? 0
        : Math.min(Math.floor(cards.length / 2), cards.length - 1),
    );
  }, [open, caption, cards.length]);

  useEffect(() => {
    if (!open || presentation !== "overlay") return;
    const opener = document.activeElement;
    dialogRef.current?.focus({ preventScroll: true });
    return () => {
      if (opener instanceof HTMLElement && opener.isConnected) {
        opener.focus({ preventScroll: true });
      }
    };
  }, [open, presentation]);

  useEffect(() => {
    if (!open || presentation !== "overlay") return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        onClose?.();
        return;
      }
      if (event.target instanceof HTMLInputElement) return;
      if (event.key === "ArrowLeft") {
        event.preventDefault();
        setFocusIndex((i) => Math.max(0, i - 1));
      } else if (event.key === "ArrowRight") {
        event.preventDefault();
        setFocusIndex((i) => Math.min(cards.length - 1, i + 1));
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [open, presentation, cards.length, onClose]);

  if (!open) return null;

  const content = (
    <>
      <p className={s.zoneCaption}>{caption}</p>
      {cards.length === 0 ? (
        <p className={s.zoneEmpty}>
          {emptyText ?? `No cards in ${caption.toLowerCase()}.`}
        </p>
      ) : (
        <>
          <div
            className={s.zoneFanArc}
            role="listbox"
            aria-label={caption}
            onWheel={(event) => {
              if (cards.length <= 1) return;
              const delta =
                Math.abs(event.deltaX) > Math.abs(event.deltaY)
                  ? event.deltaX
                  : event.deltaY;
              if (delta === 0) return;
              const dir = delta > 0 ? 1 : -1;
              setFocusIndex((i) =>
                Math.max(0, Math.min(cards.length - 1, i + dir)),
              );
            }}
          >
            {cards.map((card, index) => {
              const offset = index - focusIndex;
              const abs = Math.abs(offset);
              if (abs > 4) return null;
              const focused = offset === 0;
              const isFaceUp = card.faceUp !== false;
              const tx = offset * 68;
              const ty = abs * abs * 5.5 - (focused ? 10 : 0);
              const rot = offset * 6.5;
              const scale = focused ? 1.08 : Math.max(0.84, 1 - abs * 0.055);
              const zIndex = 20 - abs;
              const imageSrc = isFaceUp ? card.artUrl : backArtUrl;
              return (
                <button
                  key={card.id}
                  type="button"
                  role="option"
                  aria-selected={focused}
                  aria-label={card.name}
                  className={s.zoneCardButton}
                  data-focused={focused || undefined}
                  data-hidden-face={!isFaceUp || undefined}
                  style={{
                    zIndex,
                    opacity: Math.max(0.45, 1 - abs * 0.14),
                    transform: `translate3d(${tx}px, ${ty}px, 0) rotate(${rot}deg) scale(${scale})`,
                  }}
                  onPointerEnter={(event) => {
                    if (event.pointerType === "mouse") setFocusIndex(index);
                  }}
                  onFocus={() => setFocusIndex(index)}
                  onClick={() => {
                    if (focused) {
                      if (isFaceUp) onSelectCard?.(card);
                    } else {
                      setFocusIndex(index);
                    }
                  }}
                >
                  {imageSrc ? (
                    <img
                      src={imageSrc}
                      alt={isFaceUp ? card.name : ""}
                      className={s.zoneCardImg}
                    />
                  ) : (
                    <div className={s.zoneCardFallback}>
                      <strong>{card.name}</strong>
                      {isFaceUp && card.typeLine && <span>{card.typeLine}</span>}
                    </div>
                  )}
                </button>
              );
            })}
          </div>
          {cards.length > 7 ? (
            <div className={s.zoneScrubWrap}>
              <RangeSlider
                label={`Scrub through ${caption}`}
                min={0}
                max={cards.length - 1}
                step={1}
                value={focusIndex}
                valueText={`Card ${focusIndex + 1} of ${cards.length}`}
                onValueChange={(next) => setFocusIndex(Math.round(next))}
              />
            </div>
          ) : cards.length > 1 ? (
            <div className={s.zoneDots} role="group" aria-label="Scroll cards">
              {cards.map((card, index) => (
                <button
                  key={card.id}
                  type="button"
                  aria-pressed={index === focusIndex}
                  aria-label={`Focus ${card.name}`}
                  className={s.zoneDot}
                  data-active={index === focusIndex || undefined}
                  onClick={() => setFocusIndex(index)}
                />
              ))}
            </div>
          ) : null}
        </>
      )}
    </>
  );

  if (presentation === "inline") {
    return <div className={s.zoneInlineStage}>{content}</div>;
  }

  return (
    <div
      ref={dialogRef}
      tabIndex={-1}
      className={s.zoneBackdrop}
      role="dialog"
      aria-modal="true"
      aria-label={caption}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose?.();
      }}
    >
      {content}
    </div>
  );
}
