import type { LiveSceneCard } from "./live-match-scene";

/**
 * The sleeve and back a card wears on the table. Every card in a deck shares
 * its equipped sleeve wherever it goes. Tokens never come from the deck, so
 * they lie bare. The projection has no token flag, only the public type line.
 */
export function deckOnTable(
  card: Pick<LiveSceneCard, "deck" | "kind" | "faceDown" | "fallback">,
): LiveSceneCard["deck"] {
  const { deck } = card;
  if (!deck?.sleeve || card.faceDown || card.kind === "back") return deck;
  if (!/\btoken\b/i.test(card.fallback?.typeLine ?? "")) return deck;
  return { ...deck, sleeve: null, back: deck.printedBack ?? null, sleeveEffect: undefined };
}
