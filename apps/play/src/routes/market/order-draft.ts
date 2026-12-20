import { listingName, type ListingItem } from "../../market/listing-sources";
export type BuyOrderTarget = {
  assetId: string;
  item: ListingItem;
  referenceUnitPrice: number | null;
  highestBidPrice?: number | null;
  thumbUrl?: string | null;
};

export function productKey({ item, assetId }: BuyOrderTarget): string {
  if (item.kind === "pack") return assetId;
  return [
    item.name,
    item.flavorName ?? "",
    item.setCode ?? item.setName,
    item.number ?? "",
    item.finish,
  ]
    .map((part) => part.toLowerCase())
    .join("::");
}

export const formatDisplayTreatment = (finish: string): string | null => {
  const parts = finish
    .split("·")
    .map((part) => part.trim())
    .filter((part) => {
      const lower = part.toLowerCase();
      return lower.length > 0 && lower !== "nonfoil" && lower !== "non-foil";
    });
  return parts.length > 0 ? parts.join(" · ") : null;
};

export function productMatcher(query: string) {
  const tokens = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  return (item: ListingItem): boolean => {
    if (!tokens.length) return true;
    const treatment =
      item.kind === "card"
        ? (formatDisplayTreatment(item.finish) ?? "")
        : "sealed pack";
    const haystack = [
      listingName(item),
      item.setName,
      item.setCode ?? "",
      treatment,
      treatment.toLowerCase().includes("borderless") ? "full art fullart" : "",
    ]
      .join(" ")
      .toLowerCase();
    return tokens.every((token) => haystack.includes(token));
  };
}

export function priceBand(restricted: boolean, reference: number | null) {
  if (!restricted || reference === null || reference <= 0) return null;
  return {
    min: Math.max(1, Math.floor(reference * 0.6)),
    max: Math.max(1, Math.ceil(reference * 1.4)),
  };
}

export function initialBidPrice(
  bid: number | null | undefined,
  ask: number | null | undefined,
): string {
  if (bid != null) return String(ask != null && bid + 1 >= ask ? bid : bid + 1);
  return ask == null ? "" : String(Math.max(1, Math.round(ask * 0.9)));
}

export function suggestedOffer(target: BuyOrderTarget): string {
  const price =
    target.highestBidPrice != null
      ? target.highestBidPrice + 1
      : target.referenceUnitPrice;
  return price ? String(price) : "";
}
