import type { PoolCard } from "../routes/events/limited-pool";
import type { MatchPrint } from "./match-prints";
import type { SideboardCard } from "./sideboard";

export type SideboardFaceInput =
  | string
  | null
  | {
      faceUrl: string | null;
      print?: MatchPrint | undefined;
    };

/** Sideboard basics are registered copies, never a source of free lands. */
export function registeredPool(
  cards: readonly SideboardCard[],
  face: (card: SideboardCard) => SideboardFaceInput,
) {
  const main: PoolCard[] = [];
  const side: PoolCard[] = [];
  for (const card of cards) {
    const resolved = face(card);
    const faceUrl =
      typeof resolved === "string" || resolved === null
        ? resolved
        : resolved.faceUrl;
    const print =
      resolved && typeof resolved === "object" ? resolved.print : undefined;
    const typeLine = card.typeLine ?? print?.typeLine ?? "";
    const colors = card.colors ?? [];
    const rarity =
      print?.rarity === "uncommon" ||
      print?.rarity === "rare" ||
      print?.rarity === "mythic"
        ? print.rarity
        : "common";
    for (let i = 0; i < card.main + card.side; i++) {
      (i < card.main ? main : side).push({
        id: card.key + ":" + i,
        poolKey: card.key,
        name: card.name,
        faceUrl,
        backUrl: print?.backUrl ?? null,
        artUrl:
          print?.artCropUrl ??
          (faceUrl?.includes("/normal/")
            ? faceUrl.replace("/normal/", "/art_crop/")
            : null),
        typeLine,
        manaValue: card.manaValue ?? 0,
        color: /\bLand\b/.test(typeLine)
          ? "L"
          : colors.length > 1
            ? "M"
            : colors[0] ?? "C",
        cost: card.cost ?? [],
        oracleText: "",
        rarity,
        finish: print?.finish ?? null,
        setCode: print?.setCode ?? null,
        collectorNumber: print?.collectorNumber ?? null,
        layout: print?.layout ?? null,
        promoTypes: print?.promoTypes ?? null,
        frameEffects: print?.frameEffects ?? null,
        borderColor: print?.treatment.borderColor ?? null,
        squareCorners: print?.squareCorners === true,
        serialNumber: print?.treatment.serialNumber ?? null,
        ...(print?.treatment.neonColor ? { neonColor: print.treatment.neonColor } : {}),
        ...(print?.treatment.patternKind ? { patternKind: print.treatment.patternKind } : {}),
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
