import { useMemo, type ReactNode } from "react";
import type { Sideboard } from "../../match/match-sources";
import type { MatchPrints } from "../../match/match-prints";
import { registeredList, registeredPool } from "../../match/sideboard-pool";
import { LimitedDeckBuilder } from "../events/EventDeckbuildPage";

export type SideboardArt = {
  formatName?: string | undefined;
  faceByName?: ReadonlyMap<string, string> | undefined;
  prints: MatchPrints;
};

export function SideboardDialog({
  sideboard,
  prints,
  faceByName,
  gameNumber,
  clock,
  onClose,
}: SideboardArt & {
  sideboard: Sideboard;
  gameNumber: number;
  clock: ReactNode;
  onClose: () => void;
}) {
  const { cards, pending, retryStart, edit } = sideboard;
  const pool = useMemo(() => registeredPool(cards ?? [], (card) => {
    const id = card.key.split("/")[1];
    const print = id ? (sideboard.prints?.get(id) ?? prints.get(id)) : undefined;
    return {
      faceUrl: print?.url ?? faceByName?.get(card.name) ?? null,
      print,
    };
  }), [cards, sideboard.prints, prints, faceByName]);
  if (!cards) return <span role="status">Reading match deck…</span>;
  return (
    <LimitedDeckBuilder
      key={gameNumber}
      match={{
        ...pool,
        title: `Game ${gameNumber} · Sideboard`,
        minimumMain: sideboard.minimumMain,
        fixedSize: !!sideboard.fixedSize,
        pending,
        clock,
        failure: sideboard.failure,
        retryStart,
        edit,
        close: () => { if (!pending) onClose(); },
        submit: (main) => sideboard.use(registeredList(cards, main)),
      }}
    />
  );
}
