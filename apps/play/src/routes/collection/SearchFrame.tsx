import type { ReactNode } from "react";
import { DeckBoxStill, type BoxAppearance } from "@spellwake/deck-box";
import { Divider } from "@spellwake/ui";
import * as s from "./ranked-search.css";

export const DECK_BOX_MODEL_URL = `${import.meta.env.BASE_URL}models/deck-box-leather.glb?v=9c6e2b10`;

export type SearchDeck = {
  name: string;
  format: string | null;
  appearance: BoxAppearance;
};

export function SearchHeader({
  title,
  details,
  children,
}: {
  title: string;
  details: string;
  children?: ReactNode;
}) {
  return (
    <>
      <div aria-hidden="true" className={s.sparks}>
        {Array.from({ length: 32 }, (_, i) => (
          <i
            key={i}
            style={{
              left: `${(i * 37) % 99}%`,
              top: `${16 + ((i * 23) % 70)}%`,
              animationDelay: `-${(i * 3.7) % 13}s`,
              animationDuration: `${9 + (i % 8)}s`,
            }}
          />
        ))}
      </div>
      <header className={s.header}>
        <img
          className={s.mark}
          src={`${import.meta.env.BASE_URL}logo.svg`}
          alt="Spellwake"
        />
        <Divider orientation="vertical" className={s.markDivider} />
        <div className={s.terms}>
          <h1>{title}</h1>
          {details && <span>{details}</span>}
        </div>
        {children}
      </header>
    </>
  );
}

export function SearchFooter({ deck }: { deck: SearchDeck | null }) {
  return (
    <footer className={s.footer}>
      {deck && (
        <>
          <DeckBoxStill
            className={s.box}
            appearance={deck.appearance}
            modelUrl={DECK_BOX_MODEL_URL}
            artworkUrl={import.meta.env.BASE_URL}
          />
          <div className={s.details}>
            <span className={s.deck} title={deck.name}>
              {deck.name}
            </span>
            <span>{deck.format}</span>
          </div>
        </>
      )}
    </footer>
  );
}
