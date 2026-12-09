import { lookupFormatLegality } from "../data/card-metadata-adapter";
import { stripLeadingSetName } from "../data/sealed-product-name";
import type {
  CardColor,
  CardFacets,
  CardQuery,
  Rarity,
} from "../collection/card-sources";

/**
 * Market Listings, as the screen reads them from the local preview or the
 * account: whole lots of one card printing or one pack product, each bought
 * whole at its total price. A source says only what it knows; a filter or
 * sort it cannot honour over every listing is not offered.
 */

/** One printing and finish of a card, with what the filters need when it is known. */
export type ListingCard = {
  kind: "card";
  /** The card's identity, for search and the filters. */
  cardId: string;
  name: string;
  setCode: string | null;
  setName: string;
  number: string | null;
  /** Full printing finish & treatment label (e.g. "Galaxy Foil", "Extended Art · Surge Foil", "Nonfoil"). */
  finish: string;
  /** Optional Scryfall/MTGJSON promoTypes for exact WebGL2 foil shader selection. */
  promoTypes?: readonly string[] | null;
  rarity: Rarity | null;
  faceUrl: string | null;
  artUrl: string | null;
  type: string | null;
  rules: string | null;
  manaValue: number | null;
  colors: readonly CardColor[] | null;
  identity: readonly CardColor[] | null;
  legality: Readonly<Record<string, string>> | null;
};
export type ListingPack = {
  kind: "pack";
  /** "Foundations Play Booster". */
  product: string;
  setName: string;
  setCode: string | null;
  keyArtUrl?: string | null;
};
export type ListingItem = ListingCard | ListingPack;

export type Listing = {
  id: string;
  /** Asset definition id, used when placing marketplace buy orders. */
  assetId?: string;
  /** The revision a purchase must name, as the service writes it. */
  revision: string;
  item: ListingItem;
  quantity: number;
  /** The total for the whole lot, or null when it is too large to show exactly. */
  total: number | null;
  /** The total as the service writes it, which a purchase must name. */
  totalText: string;
  seller: { id: string; name: string };
  /** Your own active listing: it can be cancelled, never bought. */
  isMine: boolean;
  /** Higher is newer, or null where the source does not know. */
  listedAt: number | null;
  /** Lifecycle state when included in My listings history. */
  state?: "listed" | "sold" | "canceled";
};

/** An open coin-escrowed marketplace buy order (anonymous buyer). */
export type BuyOrder = {
  id: string;
  assetId: string;
  item: ListingItem;
  quantity: number;
  unitPriceCoins: number;
  totalCoins: number;
  isMine: boolean;
  createdAt: number | null;
  /** Lifecycle state when included in My listings history. */
  state?: "open" | "filled" | "cancelled";
};

/** Something you own that a listing can offer: one printing and finish, or one pack product. */
export type ListableAsset = {
  id: string;
  item: ListingItem;
  /** Units that can be listed now: owned, less what trades and listings hold. Only this is shown. */
  available: number;
};

export type ListingSort = "newest" | "price-asc" | "price-desc" | "name-asc";
export const SORT_LABELS: Record<ListingSort, string> = {
  newest: "Newest",
  "price-asc": "Price: Low to high",
  "price-desc": "Price: High to low",
  "name-asc": "Name: A – Z",
};
/**
 * All 22 canonical Magic sealed product lines (`services/application/src/sealed_products.rs`)
 * plus All products, Single cards, and All sealed products.
 */
export type ListingKind =
  | "all"
  | "cards"
  | "sealed"
  | "draft_booster"
  | "play_booster"
  | "set_booster"
  | "collector_booster"
  | "jumpstart_booster"
  | "theme_booster"
  | "micro_booster"
  | "promo_pack"
  | "tournament_pack"
  | "prerelease_pack"
  | "booster_box"
  | "bundle"
  | "gift_bundle"
  | "commander_deck"
  | "precon_deck"
  | "starter_kit"
  | "duel_deck"
  | "secret_lair"
  | "box_set"
  | "anthology_box"
  | "multiplayer_box"
  | "sealed_case";

export const KIND_LABELS: Record<ListingKind, string> = {
  all: "All products",
  cards: "Single cards",
  sealed: "All sealed products",
  play_booster: "Play Booster",
  draft_booster: "Draft Booster",
  set_booster: "Set Booster",
  collector_booster: "Collector Booster",
  jumpstart_booster: "Jumpstart Booster",
  theme_booster: "Theme Booster",
  micro_booster: "Micro Booster",
  promo_pack: "Promo Pack",
  tournament_pack: "Tournament Pack",
  prerelease_pack: "Prerelease Pack",
  booster_box: "Booster Box",
  bundle: "Bundle",
  gift_bundle: "Gift Bundle",
  commander_deck: "Commander Deck",
  precon_deck: "Precon Deck",
  starter_kit: "Starter Kit",
  duel_deck: "Duel Deck",
  secret_lair: "Secret Lair",
  box_set: "Box Set",
  anthology_box: "Anthology Box",
  multiplayer_box: "Multiplayer Box",
  sealed_case: "Sealed Case",
};

/**
 * Exact 18 Spellwake WebGL2 card foil treatments (`apps/play/src/cosmetics/card-foils.ts`
 * & `CardFinish` in `services/application/src/sealed_products.rs`) plus Any finish.
 */
export type Finish =
  | "any"
  | "nonfoil"
  | "traditional"
  | "etched"
  | "galaxy"
  | "surge"
  | "fractured"
  | "halo"
  | "gilded"
  | "neon_ink"
  | "pattern_foil"
  | "double_rainbow"
  | "confetti"
  | "oil_slick"
  | "textured"
  | "raised_foil"
  | "ripple"
  | "first_place"
  | "silver_scroll";

export const FINISH_LABELS: Record<Finish, string> = {
  any: "Any finish",
  nonfoil: "Nonfoil",
  traditional: "Traditional Foil",
  etched: "Etched Foil",
  galaxy: "Galaxy Foil",
  surge: "Surge Foil",
  fractured: "Fractured Foil",
  halo: "Halo Foil",
  gilded: "Gilded Foil",
  neon_ink: "Neon Ink Foil",
  pattern_foil: "Pattern Foil",
  double_rainbow: "Double Rainbow (Serialized)",
  confetti: "Confetti Foil",
  oil_slick: "Oil Slick Raised Foil",
  textured: "Textured Foil",
  raised_foil: "Raised Foil",
  ripple: "Ripple Foil",
  first_place: "First-Place Gold Foil",
  silver_scroll: "Silver Scroll Foil",
};

/** The card filters of Collection, plus Finish and the total price. */
export type ListingQuery = Omit<CardQuery, "sort"> & {
  kind: ListingKind;
  finish: Finish;
  priceMin: number | null;
  priceMax: number | null;
  sort: ListingSort;
};
export const NEUTRAL_LISTING_QUERY: ListingQuery = {
  search: "",
  format: null,
  sets: [],
  colorMode: "color",
  colors: [],
  colorless: false,
  types: [],
  rarities: [],
  manaMin: null,
  manaMax: null,
  kind: "all",
  finish: "any",
  priceMin: null,
  priceMax: null,
  sort: "newest",
};

export type ListingFacets = CardFacets & {
  /** The sorts this source can honour over every listing, default first. */
  sorts: readonly ListingSort[];
};

/** A command the screen keeps open until its outcome is known. */
export type OperationStage =
  | { kind: "pending" }
  /** Sent, and no answer came. Only Check status may settle it. */
  | { kind: "unconfirmed"; isChecking: boolean }
  /** The service said no; nothing changed. The dialog can close or try again. */
  | { kind: "rejected"; message: string };
export type Operation =
  | { kind: "buy"; listing: Listing; stage: OperationStage }
  | {
      kind: "create";
      asset: ListableAsset;
      quantity: number;
      total: number;
      stage: OperationStage;
    }
  | { kind: "cancel"; listing: Listing; stage: OperationStage };

/** Maximum copies/packs that can be purchased in a single click on Market or Supply. */
export const MAX_MARKET_BUY_QTY = 20;

/** What an accepted command leads to, said once as a toast. */
export type Completed =
  | { kind: "bought"; listing: Listing; quantity?: number }
  | { kind: "created"; listingId: string | null }
  | { kind: "cancelled"; listingId: string };

export type ListingsGap =
  "loading" | "signed-out" | "unregistered" | "unavailable";
export type ListingsSource =
  | { status: ListingsGap }
  | {
      status: "ready";
      listings: readonly Listing[];
      facets: ListingFacets;
      isAppending: boolean;
      /** True when the first read failed, so the market is not known to be empty. */
      isUnread: boolean;
      /** A read that failed after its retries, said once. */
      failure: string | null;
      dismissFailure: () => void;
      /** Coins you can spend, or null while unknown. */
      balance: number | null;
      /** What you can list, or null while it is being read. */
      assets: readonly ListableAsset[] | null;
      /** All catalog sealed products available to bid on even when unlisted. */
      catalogPacks?: readonly { assetId: string; item: ListingItem }[];
      /** False where the account may not create, buy or cancel. */
      canTrade: boolean;
      operation: Operation | null;
      completed: Completed | null;
      dismissCompleted: () => void;
      buy: (listingId: string) => void;
      /** Optional partial-lot purchase for multi-copy listings (`1 <= quantity < listing.quantity`). */
      buyPartial?: (listingId: string, quantity: number) => void;
      /** Optional coin-escrowed marketplace buy order (`quantity * unitPriceCoins`). */
      placeBuyOrder?: (input: {
        assetId: string;
        quantity: number;
        unitPriceCoins: number;
      }) => Promise<
        { ok: true; orderId: string } | { ok: false; message: string }
      >;
      /** Open marketplace buy orders (public + your own). */
      buyOrders?: readonly BuyOrder[];
      /** Your own historical completed/cancelled listings for My listings. */
      myListingHistory?: readonly Listing[];
      /** Your own historical filled/cancelled buy orders for My listings. */
      myBuyOrderHistory?: readonly BuyOrder[];
      /** Cancel one of your own open buy orders, releasing escrowed coins. */
      cancelBuyOrder?: (
        orderId: string,
      ) => Promise<{ ok: true } | { ok: false; message: string }>;
      /** Fill an open buy order by selling `quantity` owned copies into it. */
      fillBuyOrder?: (
        orderId: string,
        quantity: number,
      ) => Promise<{ ok: true } | { ok: false; message: string }>;
      create: (assetId: string, quantity: number, total: number) => void;
      cancel: (listingId: string) => void;
      /** Asks again about an unconfirmed command, never sending a new one. */
      checkStatus: () => void;
      /** Clears a rejected command, so its dialog can close. */
      dismissOperation: () => void;
    };
export type ReadyListings = Extract<ListingsSource, { status: "ready" }>;

export const listingName = (item: ListingItem): string =>
  item.kind === "card" ? item.name : item.product;
/** Product display name when the set name is already rendered alongside it. */
export const displayListingName = (item: ListingItem): string =>
  item.kind === "card"
    ? item.name
    : stripLeadingSetName(item.setName, item.product);
export const quantityLabel = (item: ListingItem, quantity: number): string =>
  item.kind === "pack"
    ? `${quantity} ${quantity === 1 ? "pack" : "packs"}`
    : `${quantity} ${quantity === 1 ? "copy" : "copies"}`;
/** The set key the set filter uses: the code where there is one, else the name. */
export const listingSetKey = (item: ListingItem): string =>
  item.setCode ?? item.setName;

/** "Purchased 3x Lightning Bolt." */
export const purchasedMessage = (
  listing: Listing,
  quantity = listing.quantity,
): string => `Purchased ${quantity}x ${listingName(listing.item)}.`;

function cardMatches(card: ListingCard, query: ListingQuery): boolean {
  if (query.format) {
    if (lookupFormatLegality(card.legality, query.format) !== "legal") {
      return false;
    }
  }
  if (query.colors.length > 0 || query.colorless) {
    const colors = query.colorMode === "color" ? card.colors : card.identity;
    if (colors === null) return false;
    if (!(
      (query.colorless && colors.length === 0) ||
      query.colors.some((color) => colors.includes(color))
    ))
      return false;
  }
  if (
    query.types.length > 0 &&
    !(
      card.type !== null &&
      query.types.some((type) =>
        card.type
          ?.toLowerCase()
          .split(/[\s—-]+/)
          .includes(type.toLowerCase()),
      )
    )
  )
    return false;
  if (
    query.rarities.length > 0 &&
    !(card.rarity !== null && query.rarities.includes(card.rarity))
  )
    return false;
  if (query.manaMin !== null || query.manaMax !== null) {
    if (card.manaValue === null) return false;
    if (query.manaMin !== null && card.manaValue < query.manaMin) return false;
    if (query.manaMax !== null && card.manaValue > query.manaMax) return false;
  }
  if (query.finish !== "any") {
    const normalized = card.finish.trim().toLowerCase().replace(/[\s-]+/g, "_");
    const matchesFinish =
      query.finish === "traditional"
        ? normalized === "foil" || normalized === "traditional" || normalized === "traditional_foil"
        : normalized === query.finish ||
          normalized.includes(query.finish.replace(/_/g, " "));
    if (!matchesFinish) return false;
  }
  return true;
}

function sealedMatchesKind(product: string, kind: ListingKind): boolean {
  const lower = product.toLowerCase();
  if (kind === "sealed") return true;
  const label = KIND_LABELS[kind].toLowerCase();
  if (lower.includes(label)) return true;
  if (kind === "booster_box") return lower.includes("box") || lower.includes("display");
  if (kind === "prerelease_pack") return lower.includes("prerelease");
  if (kind === "commander_deck") return lower.includes("commander");
  if (kind === "sealed_case") return lower.includes("case") || lower.includes("carton");
  return false;
}

/** Unit ask price for a listing, falling back to lot total when indivisible. */
export function listingUnitAsk(listing: Listing): number | null {
  if (listing.total === null) return null;
  if (listing.quantity > 1 && listing.total % listing.quantity === 0) {
    return listing.total / listing.quantity;
  }
  return listing.total;
}

/**
 * The listings that match, in the chosen order. Search matches card and
 * product names, set names and set codes. Facets combine with AND and the
 * choices within one facet with OR. Card-only facets apply when All products
 * or Cards is chosen, so they never hide sealed products when a sealed kind
 * is selected.
 */
export function matchListings(
  listings: readonly Listing[],
  query: ListingQuery,
): Listing[] {
  const tokens = query.search
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean);
  const matched = listings.filter((listing) => {
    const { item } = listing;
    if (query.kind === "cards" && item.kind !== "card") return false;
    if (query.kind !== "all" && query.kind !== "cards") {
      if (item.kind !== "pack") return false;
      if (!sealedMatchesKind(item.product, query.kind)) return false;
    }
    if (tokens.length > 0) {
      const treatment =
        item.kind === "card"
          ? item.finish
              .split("·")
              .map((p) => p.trim().toLowerCase())
              .filter((p) => p.length > 0 && p !== "nonfoil" && p !== "non-foil")
              .join(" ")
          : "sealed pack";
      const haystack = [
        listingName(item),
        item.setName,
        item.setCode ?? "",
        treatment,
        treatment.includes("borderless") ? "full art fullart" : "",
      ]
        .join(" ")
        .toLowerCase();
      if (!tokens.every((token) => haystack.includes(token))) return false;
    }
    if (query.sets.length > 0 && !query.sets.includes(listingSetKey(item)))
      return false;
    if (query.priceMin !== null || query.priceMax !== null) {
      const unit = listingUnitAsk(listing);
      if (unit === null) return false;
      if (query.priceMin !== null && unit < query.priceMin) return false;
      if (query.priceMax !== null && unit > query.priceMax) return false;
    }
    const hasCardFacet =
      query.format !== null ||
      query.colors.length > 0 ||
      query.colorless ||
      query.types.length > 0 ||
      query.rarities.length > 0 ||
      query.manaMin !== null ||
      query.manaMax !== null ||
      query.finish !== "any";
    if (query.kind === "cards" || (query.kind === "all" && hasCardFacet)) {
      if (item.kind !== "card") return false;
      return cardMatches(item, query);
    }
    return true;
  });
  return sortListings(matched, query.sort);
}

/** A stable order: the chosen key, then name, then identity. */
export function sortListings(
  listings: readonly Listing[],
  sort: ListingSort,
): Listing[] {
  const byName = (a: Listing, b: Listing) =>
    listingName(a.item).localeCompare(listingName(b.item)) ||
    a.id.localeCompare(b.id);
  const price = (listing: Listing) =>
    listingUnitAsk(listing) ?? Number.POSITIVE_INFINITY;
  return [...listings].sort((a, b) => {
    switch (sort) {
      case "newest":
        return (b.listedAt ?? 0) - (a.listedAt ?? 0) || byName(a, b);
      case "price-asc":
        return price(a) - price(b) || byName(a, b);
      case "price-desc":
        return price(b) - price(a) || byName(a, b);
      case "name-asc":
        return byName(a, b);
    }
  });
}

/** How many restrictions apply for the chosen kind, as the Filters button counts them. */
export function listingFilterCount(query: ListingQuery): number {
  const common =
    query.sets.length +
    (query.priceMin !== null || query.priceMax !== null ? 1 : 0);
  if (query.kind !== "all" && query.kind !== "cards") return common;
  return (
    common +
    (query.format ? 1 : 0) +
    query.colors.length +
    (query.colorless ? 1 : 0) +
    query.types.length +
    query.rarities.length +
    (query.manaMin !== null || query.manaMax !== null ? 1 : 0) +
    (query.finish !== "any" ? 1 : 0)
  );
}

/** The sets the listings come from, each once, by name, for the set filter. */
export function listingSets(
  listings: readonly Listing[],
  kind: ListingKind,
): { key: string; name: string; code: string | null }[] {
  const sets = new Map<
    string,
    { key: string; name: string; code: string | null }
  >();
  for (const { item } of listings) {
    if (kind === "cards" && item.kind !== "card") continue;
    if (kind !== "all" && kind !== "cards" && item.kind !== "pack") continue;
    sets.set(listingSetKey(item), {
      key: listingSetKey(item),
      name: item.setName,
      code: item.setCode,
    });
  }
  return [...sets.values()].sort((a, b) => a.name.localeCompare(b.name));
}

/**
 * The listing to select after one leaves the list: the next, or the
 * previous at the end, or none.
 */
export function nextSelection(
  shown: readonly Listing[],
  removedId: string,
): string | null {
  const index = shown.findIndex((listing) => listing.id === removedId);
  if (index < 0) return shown[0]?.id ?? null;
  return shown[index + 1]?.id ?? shown[index - 1]?.id ?? null;
}

/** A whole number typed into a field, blank as null, anything else invalid. */
export function readWhole(text: string): number | null | "invalid" {
  const trimmed = text.trim();
  if (trimmed === "") return null;
  return /^\d{1,15}$/.test(trimmed) ? Number(trimmed) : "invalid";
}

/**
 * Macro v5 Marketplace seller-deducted 3% coin burn:
 * exempt when unit price < 25 coins or total < 34 coins; Direct Trades are 0%.
 */
export function marketplaceFeeCoins(quantity: number, total: number): number {
  if (quantity <= 0 || total <= 0) return 0;
  const unitPrice = Math.floor(total / quantity);
  if (unitPrice < 25 || total < 34) return 0;
  return Math.floor((total * 3) / 100);
}

/** What is wrong with a listing's terms, field by field, or nulls when they can be sent. */
export function termsProblems(
  quantity: string,
  total: string,
  available: number,
): { quantity: string | null; total: string | null } {
  const count = readWhole(quantity);
  const price = readWhole(total);
  const minTotalProblem =
    typeof count === "number" &&
    count >= 1 &&
    typeof price === "number" &&
    price >= 1 &&
    price < count
      ? "Total must be at least 1 coin per unit."
      : null;
  return {
    quantity:
      count === "invalid" || count === null || count < 1
        ? "Enter a whole number above 0."
        : count > available
          ? `Only ${available} available.`
          : null,
    total:
      price === "invalid" || price === null || price < 1
        ? "Enter a whole number above 0."
        : minTotalProblem,
  };
}
