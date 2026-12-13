import { useRef, useState, type ReactNode } from "react";
import { X } from "@spellwake/ui/icons";
import { ActionButton } from "@spellwake/ui";
import { findNextVisualSelection } from "../../components/builder/use-builder-keyboard";
import type { Sideboard } from "../../match/match-sources";
import type { MatchPrints } from "../../match/match-prints";
import {
  changed,
  counts,
  moveCard,
  type SideboardCard,
} from "../../match/sideboard";
import { MatchCardFace } from "./MatchCardFace";
import * as progress from "./match-progress.css";
import * as s from "./sideboard.css";

export type SideboardArt = {
  formatName?: string | undefined;
  faceByName?: ReadonlyMap<string, string> | undefined;
  prints: MatchPrints;
};

function Column({
  title,
  count,
  cards,
  side,
  sideboard,
  prints,
  faceByName,
  onMove,
}: SideboardArt & {
  title: string;
  count: number;
  cards: readonly SideboardCard[];
  side: "main" | "side";
  sideboard: Sideboard;
  onMove: (key: string) => void;
}) {
  const shown = cards.filter((card) => card[side] > 0);
  const main = side === "main";
  const to = main ? "the sideboard" : "the main deck";
  const buttons = useRef(new Map<string, HTMLButtonElement>());
  const heading = useRef<HTMLHeadingElement>(null);
  return (
    <section className={s.column} aria-label={title}>
      <h3
        className={s.columnTitle}
        ref={heading}
        tabIndex={-1}
        aria-live="polite"
      >
        {title} · {count}
      </h3>
      {shown.length === 0 ? (
        <p className={s.empty}>No cards</p>
      ) : (
        <div className={main ? s.grid : s.list}>
          {shown.map((card) => {
            const printingId = card.key.split("/")[1];
            const print = printingId
              ? (sideboard.prints?.get(printingId) ?? prints.get(printingId))
              : undefined;
            const url = print?.url ?? faceByName?.get(card.name);
            return (
              <button
                key={card.key}
                ref={(node) => {
                  if (node) buttons.current.set(card.key, node);
                  else buttons.current.delete(card.key);
                }}
                type="button"
                className={main ? s.card : s.row}
                title={card.name}
                disabled={sideboard.pending || !!sideboard.retryStart}
                aria-label={`Move one ${card.name} to ${to}, ${card[side]} in ${title}`}
                onClick={(event) => {
                  if (!event.detail && card[side] === 1) {
                    const next = findNextVisualSelection(
                      [
                        {
                          label: title,
                          entries: shown.map((item) => ({ id: item.key })),
                        },
                      ],
                      card.key,
                    );
                    (next
                      ? buttons.current.get(next.entryId)
                      : heading.current
                    )?.focus();
                  }
                  onMove(card.key);
                }}
              >
                {url && (
                  <span className={s.image}>
                    <MatchCardFace
                      className={s.scan}
                      url={url}
                      name={card.name}
                      print={print}
                    />
                  </span>
                )}
                {(!main || !url) && <span className={s.name}>{card.name}</span>}
                {card[side] > 1 && (
                  <span className={s.quantity}>×{card[side]}</span>
                )}
              </button>
            );
          })}
        </div>
      )}
    </section>
  );
}

/** A local draft over the exact match pool. Neither pane can add cards. */
export function SideboardDialog({
  sideboard,
  gameNumber,
  formatName,
  clock,
  onClose,
  ...art
}: SideboardArt & {
  sideboard: Sideboard;
  gameNumber: number;
  clock: ReactNode;
  onClose: () => void;
}) {
  const [cards, setCards] = useState<readonly SideboardCard[] | null>(null);
  const start = sideboard.cards;
  const shown = cards ?? start;
  const total = shown ? counts(shown) : null;
  const short =
    total !== null &&
    (total.main < sideboard.minimumMain ||
      (sideboard.fixedSize && total.main !== sideboard.minimumMain));
  const move = (key: string, to: "main" | "side") =>
    setCards((current) => moveCard(current ?? start ?? [], key, to));
  const retry = sideboard.retryStart;
  return (
    <section className={s.builder}>
      <header className={s.header}>
        <h2 className={s.title}>Sideboard</h2>
        <span className={s.details}>
          Game {gameNumber}
          {formatName && ` · ${formatName}`}
          {clock}
        </span>
        <button
          type="button"
          className={s.close}
          aria-label="Close sideboard"
          disabled={sideboard.pending}
          onClick={onClose}
        >
          <X size={22} aria-hidden="true" />
        </button>
      </header>
      {shown && total ? (
        <div className={s.columns}>
          <Column
            {...art}
            sideboard={sideboard}
            title="Main deck"
            count={total.main}
            cards={shown}
            side="main"
            onMove={(key) => move(key, "side")}
          />
          <Column
            {...art}
            sideboard={sideboard}
            title="Sideboard"
            count={total.side}
            cards={shown}
            side="side"
            onMove={(key) => move(key, "main")}
          />
        </div>
      ) : (
        <p className={s.empty} role="status">
          Reading your deck…
        </p>
      )}
      <footer className={s.footer}>
        {short ? (
          <p className={s.note} role="status">
            Keep {sideboard.fixedSize ? "exactly" : "at least"}{" "}
            {sideboard.minimumMain} cards in your main deck.
          </p>
        ) : (
          sideboard.failure && (
            <p className={s.note} role="alert">
              {sideboard.failure}
            </p>
          )
        )}
        <div className={progress.actions}>
          {retry && sideboard.edit && (
            <ActionButton
              className={progress.other}
              disabled={sideboard.pending}
              onClick={sideboard.edit}
            >
              Edit sideboard
            </ActionButton>
          )}
          {!retry && (
            <ActionButton
              className={progress.other}
              disabled={
                sideboard.pending || !start || !shown || !changed(start, shown)
              }
              onClick={() => setCards(null)}
            >
              Reset changes
            </ActionButton>
          )}
          <ActionButton
            className={progress.next}
            pending={sideboard.pending}
            disabled={!retry && (!shown || !start || short)}
            onClick={retry ?? (() => shown && sideboard.use(shown))}
          >
            {retry ? "Retry start" : "Submit deck"}
          </ActionButton>
        </div>
      </footer>
    </section>
  );
}
