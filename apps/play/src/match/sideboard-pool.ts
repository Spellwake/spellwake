import type { PoolCard } from "../routes/events/limited-pool";
import type { SideboardCard } from "./sideboard";

/** Sideboard basics are registered copies, never a source of free lands. */
export function registeredPool(
  cards: readonly SideboardCard[],
  face: (card: SideboardCard) => string | null,
) {
  const main: PoolCard[] = [];
  const side: PoolCard[] = [];
  for (const card of cards) {
    const faceUrl = face(card);
    const typeLine = card.typeLine ?? "";
    const colors = card.colors ?? [];
    for (let i = 0; i < card.main + card.side; i++) {
      (i < card.main ? main : side).push({
        id: card.key + ":" + i,
        poolKey: card.key,
        name: card.name,
        faceUrl,
        artUrl: faceUrl?.includes("/normal/") ? faceUrl.replace("/normal/", "/art_crop/") : null,
        typeLine,
        manaValue: card.manaValue ?? 0,
        color: /\bLand\b/.test(typeLine) ? "L" : colors.length > 1 ? "M" : colors[0] ?? "C",
        cost: card.cost ?? [],
        oracleText: "",
        rarity: "common",
      });
    }
  }
  return { main, side };
}

export function registeredList(cards: readonly SideboardCard[], main: readonly PoolCard[]) {
  const quantities = new Map<string, number>();
  for (const copy of main) {
    if (copy.poolKey) quantities.set(copy.poolKey, (quantities.get(copy.poolKey) ?? 0) + 1);
  }
  return cards.map((card) => {
    const quantity = quantities.get(card.key) ?? 0;
    return { ...card, main: quantity, side: card.main + card.side - quantity };
  });
}
