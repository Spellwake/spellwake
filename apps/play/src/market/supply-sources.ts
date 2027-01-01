/**
 * Market Supply, as the screen reads it from the local preview or the
 * account: every set as a gallery of pack products, each bought at its
 * current sequential price, and the vote for the next supply drop. A source
 * says only what it knows; a quote or a ballot it cannot read is shown as
 * unknown, never as sold out or closed.
 */

import type {
  SealedProductLine,
  SealedProductModelKind,
} from "@spellwake/sealed-products";
import { isCollectibleCatalogueSet } from "../data/catalogue-policy";
import { isUniversesBeyondSet } from "../data/universes-beyond";

export type Availability = "all" | "available" | "sold-out";
export const AVAILABILITY_LABELS: Record<Availability, string> = {
  all: "All",
  available: "Available",
  "sold-out": "Sold out",
};

export type ProductCategory =
  | "all"
  | "boosters"
  | "boxes"
  | "bundles"
  | "precons"
  | "special";
export const PRODUCT_CATEGORY_LABELS: Record<ProductCategory, string> = {
  all: "All products",
  boosters: "Boosters",
  boxes: "Booster Boxes",
  bundles: "Bundles & Prerelease",
  precons: "Commander & Precons",
  special: "Box Sets & Secret Lairs",
};

export type SupplySort =
  | "default"
  | "price-low"
  | "price-high"
  | "name"
  | "stock-high";
export const SUPPLY_SORT_LABELS: Record<SupplySort, string> = {
  default: "Featured",
  "price-low": "Price low–high",
  "price-high": "Price high–low",
  name: "Name A–Z",
  "stock-high": "Most available",
};

export function categoryOfProductLine(
  line: SealedProductLine,
  modelKind: SealedProductModelKind,
): Exclude<ProductCategory, "all"> {
  if (modelKind === "booster_pack" || modelKind === "theme_booster") return "boosters";
  if (
    modelKind === "booster_box" ||
    modelKind === "collector_display_box" ||
    modelKind === "master_carton" ||
    modelKind === "multiplayer_board_box"
  ) {
    return "boxes";
  }
  if (
    line === "secret_lair" ||
    line === "box_set" ||
    line === "anthology_box" ||
    modelKind === "secret_lair_sleeve" ||
    modelKind === "scene_box" ||
    modelKind === "spellbook_vault"
  ) {
    return "special";
  }
  if (
    modelKind === "bundle_box" ||
    modelKind === "prerelease_pack" ||
    modelKind === "collector_vault_box" ||
    line === "bundle" ||
    line === "gift_bundle" ||
    line === "prerelease_pack"
  ) {
    return "bundles";
  }
  return "precons";
}

export function sortTiles(
  tiles: readonly SupplyTile[],
  sort: SupplySort,
): SupplyTile[] {
  if (sort === "default") {
    return [...tiles].sort((a, b) => {
      // 1. In-stock products before checking/sold-out items.
      const availRank = (tile: SupplyTile): number => {
        const status = tileAvailability(tile);
        if (status === "available") return 0;
        if (status === "checking") return 1;
        return 2;
      };
      const byAvail = availRank(a) - availRank(b);
      if (byAvail !== 0) return byAvail;

      // 2. Newest set release date first.
      const relA = a.releasedAt ?? "";
      const relB = b.releasedAt ?? "";
      if (relA !== relB) return relB.localeCompare(relA);

      // 3. Booster packs before other sealed products (boxes, bundles, precons).
      const modelRank = (tile: SupplyTile): number => {
        if (tile.kind !== "product") return 2;
        return (tile.physicalModelKind ?? "booster_pack") === "booster_pack"
          ? 0
          : 1;
      };
      const byModel = modelRank(a) - modelRank(b);
      if (byModel !== 0) return byModel;

      // 4. Price: low to high.
      const priceA =
        a.kind === "product" ? (a.quote?.total ?? Infinity) : Infinity;
      const priceB =
        b.kind === "product" ? (b.quote?.total ?? Infinity) : Infinity;
      if (priceA !== priceB) return priceA - priceB;

      // 5. Final alphabetical tie-breaker.
      const bySet = a.setName.localeCompare(b.setName);
      if (bySet !== 0) return bySet;
      const nameA = a.kind === "product" ? a.fullName : a.setName;
      const nameB = b.kind === "product" ? b.fullName : b.setName;
      return nameA.localeCompare(nameB);
    });
  }
  return [...tiles].sort((a, b) => {
    if (sort === "name") {
      return a.setName.localeCompare(b.setName);
    }
    const priceA = a.kind === "product" ? (a.quote?.total ?? Infinity) : Infinity;
    const priceB = b.kind === "product" ? (b.quote?.total ?? Infinity) : Infinity;
    if (sort === "price-low") {
      return priceA - priceB || a.setName.localeCompare(b.setName);
    }
    if (sort === "price-high") {
      const hiA = a.kind === "product" ? (a.quote?.total ?? -1) : -1;
      const hiB = b.kind === "product" ? (b.quote?.total ?? -1) : -1;
      return hiB - hiA || a.setName.localeCompare(b.setName);
    }
    const stockA =
      a.kind === "product"
        ? (a.quote?.availableNow ?? a.quote?.remaining ?? 0)
        : 0;
    const stockB =
      b.kind === "product"
        ? (b.quote?.availableNow ?? b.quote?.remaining ?? 0)
        : 0;
    return stockB - stockA || a.setName.localeCompare(b.setName);
  });
}

/** The terms one quote gives for a quantity. */
export type QuoteTerms = {
  quantity: number;
  remaining: number;
  /** Starting/total units for this window (used to display `remaining / total`). */
  totalCapacity?: number;
  /** Wave-gated units currently unlocked for purchase (when lower than quarter `remaining`). */
  availableNow?: number;
  /** The exact total for the quantity, or null when not enough remain. */
  total: number | null;
  /** What a purchase must name back, as the service writes it. */
  policyId: string;
  revision: string;
  totalText: string | null;
};

/** One gallery tile: a sealed product backed by a per-set supply pool, or a sold-out set. */
export type SupplyTile =
  | {
      kind: "product";
      /** Unique tile key (recipe id for single boosters, or sealed SKU id). */
      id: string;
      /** Recipe id when directly purchasable via `pack_buy`. */
      recipeId?: string | null;
      setId: string;
      setName: string;
      setCode: string | null;
      releasedAt?: string | null;
      keyArtUrl?: string | null;
      /** "Play Booster", "Booster Box", "Commander Deck", etc. */
      product: string;
      /** "Foundations Play Booster". */
      fullName: string;
      productLine?: SealedProductLine;
      physicalModelKind?: SealedProductModelKind;
      packEquivalentUnits?: number;
      /** Null while the quantity-one quote is being read, or failed. */
      quote: QuoteTerms | null;
      quoteState: "checking" | "ready" | "failed";
    }
  | {
      kind: "set";
      id: string;
      setName: string;
      setCode: string | null;
      releasedAt?: string | null;
      keyArtUrl?: string | null;
    };

/**
 * Whether a catalogue set represents collectible Magic cards rather than
 * non-product sets, derived directly from `crates/contracts/catalogue-policy.v1.json`.
 */
export function isCollectibleSupplySet(set: {
  code?: string | null | undefined;
  name: string;
  setType?: string | null | undefined;
}): boolean {
  return isCollectibleCatalogueSet(set);
}

/** A tile's availability: unstocked sets and depleted products share one unified `sold-out` status. */
export function tileAvailability(
  tile: SupplyTile,
): "checking" | "available" | "sold-out" {
  if (tile.kind === "set") return "sold-out";
  if (tile.quoteState !== "ready" || !tile.quote) return "checking";
  const unlocked = tile.quote.availableNow ?? tile.quote.remaining;
  return unlocked > 0 ? "available" : "sold-out";
}

/** Search matches set names, set codes and product names; Category, Availability, and UB apply as chosen. */
export function matchTiles(
  tiles: readonly SupplyTile[],
  query: string,
  availability: Availability,
  category: ProductCategory = "all",
  includeUniversesBeyond = true,
): SupplyTile[] {
  const needle = query.trim().toLowerCase();
  return tiles.filter((tile) => {
    if (
      !includeUniversesBeyond &&
      isUniversesBeyondSet({
        code: tile.setCode,
        name: tile.setName,
        product: tile.kind === "product" ? tile.fullName : null,
      })
    ) {
      return false;
    }
    const text = [
      tile.setName,
      tile.setCode ?? "",
      tile.kind === "product" ? tile.fullName : "",
    ]
      .join(" ")
      .toLowerCase();
    if (needle && !text.includes(needle)) return false;
    if (category !== "all") {
      if (tile.kind !== "product") return false;
      const line = tile.productLine ?? "play_booster";
      const model = tile.physicalModelKind ?? "booster_pack";
      if (categoryOfProductLine(line, model) !== category) return false;
    }
    if (availability === "all") return true;
    return tileAvailability(tile) === availability;
  });
}

export const MAX_QUANTITY = 20;
/** What is wrong with a typed quantity, or null when it can be quoted. */
export function quantityProblem(text: string): string | null {
  const trimmed = text.trim();
  const msg = `Enter a whole number from 1 to ${MAX_QUANTITY}.`;
  if (!/^\d{1,4}$/.test(trimmed)) return msg;
  const value = Number(trimmed);
  return value < 1 || value > MAX_QUANTITY ? msg : null;
}

/** "Purchased 3x Foundations packs." */
export const boughtMessage = (setName: string, quantity: number): string =>
  `Purchased ${quantity}x ${setName} ${quantity === 1 ? "pack" : "packs"}.`;

export type PurchaseStage =
  | { kind: "pending" }
  /** Sent, and no answer came. Only Check status may settle it. */
  | { kind: "unconfirmed"; isChecking: boolean }
  | { kind: "rejected"; message: string };
export type Purchase = {
  kind?: "pack_buy" | "sealed_buy";
  tileId: string;
  quantity: number;
  terms: QuoteTerms;
  stage: PurchaseStage;
};

export type BallotBucket = "premier" | "supplemental" | "deep_cut";
export const BALLOT_BUCKET_ORDER: readonly BallotBucket[] = [
  "premier",
  "supplemental",
  "deep_cut",
];
export const BALLOT_BUCKET_QUOTAS: Readonly<Record<BallotBucket, number>> = {
  premier: 2,
  supplemental: 2,
  deep_cut: 1,
};
export const BALLOT_BUCKET_META: Readonly<
  Record<BallotBucket, { label: string; shortLabel: string; rule: string }>
> = {
  premier: {
    label: "Premier Historical",
    shortLabel: "Premier",
    rule: "2 slots · 3-quarter cooldown",
  },
  supplemental: {
    label: "Supplemental / Masters / Commander",
    shortLabel: "Supplemental",
    rule: "2 slots · 3-quarter cooldown",
  },
  deep_cut: {
    label: "Deep-Cut Archive",
    shortLabel: "Deep-Cut",
    rule: "1 slot · 5+ yrs old · 6-quarter cooldown",
  },
};

const SUPPLEMENTAL_SET_TYPES = new Set([
  "masters",
  "draft_innovation",
  "commander",
  "funny",
  "jumpstart",
  "starter",
  "duel_deck",
  "box",
  "from_the_vault",
  "planechase",
  "archenemy",
  "spellbook",
  "premium_deck",
  "arsenal",
]);

/**
 * Classifies a historical set into its quarterly ballot bucket:
 * Supplemental (Masters / Commander / Draft Innovation / Jumpstart),
 * Deep-Cut (5+ years old), or Premier (recent Standard/Core expansions).
 */
export function classifyBallotBucket(
  setType: string | null | undefined,
  releasedAt: string | null | undefined,
  now: Date = new Date(),
): BallotBucket {
  const normalized = setType?.trim().toLowerCase();
  if (normalized && SUPPLEMENTAL_SET_TYPES.has(normalized)) {
    return "supplemental";
  }
  if (releasedAt && releasedAt.length >= 10) {
    const cutoffYear = now.getUTCFullYear() - 5;
    const cutoffMonth = String(now.getUTCMonth() + 1).padStart(2, "0");
    const cutoffDay = String(now.getUTCDate()).padStart(2, "0");
    const deepCutoff = `${cutoffYear}-${cutoffMonth}-${cutoffDay}`;
    if (releasedAt.slice(0, 10) <= deepCutoff) {
      return "deep_cut";
    }
  }
  return "premier";
}

export type BallotCandidate = {
  setId: string;
  name: string;
  code: string | null;
  bucket?: BallotBucket;
  releaseYear?: string | null;
  artUrl?: string | null;
  cooldownLabel?: string | null;
};
export type BallotResult = {
  setId?: string | null;
  name: string;
  code: string | null;
  bucket?: BallotBucket;
  releaseYear?: string | null;
  artUrl?: string | null;
  votes: number | null;
  packs: number | null;
  isCrucibleAuto?: boolean;
};

export type CrucibleAutoDropSet = {
  code: string;
  name: string;
  blockName: string;
  releaseYear: string | null;
};

export type CrucibleAutoDrop = {
  seasonLabel: string;
  blockNames: readonly string[];
  sets: readonly CrucibleAutoDropSet[];
};

export type CrucibleQueuedRotationLike = {
  seasonLabel: string;
  effectiveAt: string;
  status: string;
  incomingBlocks: readonly {
    name: string;
    sets: readonly {
      code: string;
      name: string;
      releasedAt?: string | null;
    }[];
  }[];
};

/** The market can show published results from cutoff until the next drop. */
export function isUpcomingBallotSeason(
  startAt: string | null | undefined,
  nowMs: number = Date.now(),
): boolean {
  if (!startAt || !Number.isFinite(nowMs)) return false;
  const { opens, nextDrop } = ballotDates(new Date(nowMs));
  return nowMs >= opens.getTime() && Date.parse(startAt) === nextDrop.getTime();
}

/** Notifications only need a ballot while voting could still be open. */
export function isVotingWindow(startAt: string, nowMs = Date.now()): boolean {
  return (
    isUpcomingBallotSeason(startAt, nowMs) &&
    nowMs < ballotDates(new Date(nowMs)).closes.getTime()
  );
}

/**
 * Resolves any announced automatic Crucible rotation supply drop scheduled for `nextDrop`
 * from the public (zero-leak) Crucible rotation queue. Returns null if no announced
 * Crucible sets are scheduled for that quarter.
 */
export function findCrucibleAutoDropForDate(
  rotationQueue: readonly CrucibleQueuedRotationLike[],
  nextDrop: Date,
): CrucibleAutoDrop | null {
  if (!Number.isFinite(nextDrop.getTime())) return null;
  const targetDate = nextDrop.toISOString().slice(0, 10);
  const match = rotationQueue.find(
    (entry) => entry.effectiveAt.slice(0, 10) === targetDate,
  );
  if (
    !match ||
    match.status === "to_be_announced" ||
    match.incomingBlocks.length === 0
  ) {
    return null;
  }

  const seen = new Set<string>();
  const sets: CrucibleAutoDropSet[] = [];
  for (const block of match.incomingBlocks) {
    for (const set of block.sets) {
      const code = set.code.trim().toUpperCase();
      if (!code || seen.has(code)) continue;
      seen.add(code);
      sets.push({
        code,
        name: set.name,
        blockName: block.name,
        releaseYear:
          set.releasedAt && set.releasedAt.length >= 4
            ? set.releasedAt.slice(0, 4)
            : null,
      });
    }
  }

  if (sets.length === 0) return null;

  sets.sort((a, b) => a.code.localeCompare(b.code));

  return {
    seasonLabel: match.seasonLabel,
    blockNames: match.incomingBlocks.map((b) => b.name),
    sets,
  };
}

export type BallotSave =
  | { kind: "pending" }
  | { kind: "unconfirmed"; isChecking: boolean }
  | { kind: "rejected"; message: string };
/**
 * The quarterly historical archive supply vote (2 Premier + 2 Supplemental + 1 Deep-Cut = 5 slots),
 * paired with automatic Crucible rotation drops (1–3 newly entering sets on rotation quarters).
 * New Magic releases enter automatically on Pre-Prerelease Thursday without a ballot.
 */
export type Ballot =
  | { status: "loading" }
  | { status: "none" }
  | { status: "unavailable" }
  | {
      status: "ready";
      /** "Dec 25". */
      closes: string;
      /** "Jan 1". */
      nextDrop: string;
      /** Compact season code for the drop being voted on, e.g. "27-Q1". */
      seasonLabel: string;
      isOpen: boolean;
      /** Open, active account with at least one qualifying real game. */
      canVote: boolean;
      qualifies: boolean;
      candidates: readonly BallotCandidate[];
      /** The saved choices, by set. */
      saved: readonly string[];
      /** Automatic Crucible drop paired with this quarter's rotation, if any. */
      crucibleAutoDrop?: CrucibleAutoDrop | null;
      /** Winners once published; null until then. */
      results: readonly BallotResult[] | null;
      /** The last read failed; the shown choices are the last good ones. */
      readFailed: boolean;
      save: BallotSave | null;
    };
export const BALLOT_LIMIT = 5;

export type Completed =
  { kind: "bought"; setName: string; quantity: number } | { kind: "voted" };

export type SupplyGap =
  "loading" | "signed-out" | "unregistered" | "unavailable";
export type SupplySource =
  | { status: SupplyGap }
  | {
      status: "ready";
      tiles: readonly SupplyTile[];
      isAppending: boolean;
      /** True when the first read failed, so the gallery is not known to be empty. */
      isUnread: boolean;
      failure: string | null;
      dismissFailure: () => void;
      retry?: () => void;
      balance: number | null;
      canBuy: boolean;
      /** The quote for the open purchase dialog's product and quantity. */
      quote: {
        tileId: string;
        quantity: number;
        state: "loading" | "ready" | "failed";
        terms: QuoteTerms | null;
      } | null;
      /** Says which product and quantity to quote; null stops quoting. */
      quoteFor: (tileId: string | null, quantity: number) => void;
      purchase: Purchase | null;
      buy: (tileId: string, quantity: number, terms: QuoteTerms) => void;
      checkPurchase: () => void;
      dismissPurchase: () => void;
      /** Null where there is no ballot source at all; the banner is then not shown. */
      ballot: Ballot | null;
      saveBallot: (setIds: readonly string[]) => void;
      checkBallot: () => void;
      dismissBallot: () => void;
      completed: Completed | null;
      dismissCompleted: () => void;
    };
export type ReadySupply = Extract<SupplySource, { status: "ready" }>;

/** Voting starts one week into the UTC quarter and closes one week before the drop. */
export function ballotDates(now: Date): { opens: Date; closes: Date; nextDrop: Date } {
  const year = now.getUTCFullYear();
  const quarter = Math.floor(now.getUTCMonth() / 3);
  const nextDrop = new Date(Date.UTC(year, (quarter + 1) * 3, 1));
  const opens = new Date(Date.UTC(year, quarter * 3, 8));
  return { opens, closes: new Date(nextDrop.getTime() - 168 * 3600 * 1000), nextDrop };
}
/** "Dec 25", in UTC. */
export const shortDate = (date: Date): string =>
  date.toLocaleDateString("en-US", {
    month: "short",
    day: "numeric",
    timeZone: "UTC",
  });
