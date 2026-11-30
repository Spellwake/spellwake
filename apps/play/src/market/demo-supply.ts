import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useAtom } from "jotai";
import { atomWithStorage } from "jotai/utils";
import { z } from "zod";
import { quoteSmoothV2SealedProduct } from "@spellwake/sealed-products";
import {
  coinsOf,
  useDemoCollection,
  type DemoCollection,
} from "../collection/demo-collection";
import { useFullMtgSealedIndex } from "../data/sealed-index";
import {
  ballotDates,
  shortDate,
  type Ballot,
  type BallotCandidate,
  type BallotSave,
  type Completed,
  type Purchase,
  type QuoteTerms,
  type SupplySource,
  type SupplyTile,
} from "./supply-sources";

/**
 * The local preview of Market Supply. Its products, stock and prices are
 * examples: each pack costs a little more than the one before, so a total is
 * summed pack by pack. Buying moves packs into the preview collection and
 * coins out of the preview wallet. The vote follows the real calendar: it
 * closes 168 hours before the next quarter. Nothing reaches an account.
 */

const QUOTE_MS = 350;
const COMMAND_MS = 800;

type Product = {
  id: string;
  setCode: string;
  setName: string;
  product: string;
  stock: number;
  base: number;
  packEquivalentUnits: number;
  /** The preview collection's pack this product adds to. */
  packId: string;
};
const product = (
  setCode: string,
  setName: string,
  kind: string,
  stock: number,
  base: number,
  packEquivalentUnits: number,
  packId = `preview-pack-${setCode.toLowerCase()}`,
): Product => ({
  id: `preview-recipe-${setCode.toLowerCase()}-${kind.toLowerCase().replaceAll(" ", "-")}`,
  setCode,
  setName,
  product: kind,
  stock,
  base,
  packEquivalentUnits,
  packId,
});
const FEATURED_PRODUCTS: readonly Product[] = [
  product("FDN", "Foundations", "Play Booster", 420, 1000, 1),
  product(
    "FDN",
    "Foundations",
    "Collector Booster",
    40,
    5000,
    5,
    "preview-pack-fdn-collector",
  ),
  product("MH3", "Modern Horizons 3", "Play Booster", 280, 2000, 1),
  product("BLB", "Bloomburrow", "Play Booster", 160, 1000, 1),
  product("DSK", "Duskmourn", "Play Booster", 0, 1000, 1),
];
/** Sets with no qualified product: shown by name, never with invented pack art. */
const BARE_SETS = [
  { code: "P15A", name: "15th Anniversary Cards" },
  { code: "PHTR", name: "2016 Heroes of the Realm" },
] as const;
/** The vote's frozen candidates across all three v5 archive buckets (3 Premier + 2 Supplemental + 2 Deep-Cut). */
const CANDIDATES: readonly BallotCandidate[] = [
  // Premier Historical (3 slots, 3-quarter cooldown)
  { setId: "preview-set-blb", code: "BLB", name: "Bloomburrow", bucket: "premier" },
  { setId: "preview-set-dsk", code: "DSK", name: "Duskmourn: House of Horror", bucket: "premier" },
  { setId: "preview-set-isd", code: "ISD", name: "Innistrad", bucket: "premier" },
  { setId: "preview-set-ktk", code: "KTK", name: "Khans of Tarkir", bucket: "premier" },
  { setId: "preview-set-eld", code: "ELD", name: "Throne of Eldraine", bucket: "premier" },
  { setId: "preview-set-khm", code: "KHM", name: "Kaldheim", bucket: "premier" },
  // Supplemental / Commander / Masters (2 slots, 3-quarter cooldown)
  { setId: "preview-set-mh3", code: "MH3", name: "Modern Horizons 3", bucket: "supplemental" },
  { setId: "preview-set-dmr", code: "DMR", name: "Dominaria Remastered", bucket: "supplemental" },
  { setId: "preview-set-cmr", code: "CMR", name: "Commander Legends", bucket: "supplemental" },
  { setId: "preview-set-bbd", code: "BBD", name: "Battlebond", bucket: "supplemental" },
  // Deep-Cut Archive (2 slots, 5+ years old & 6-quarter cooldown)
  { setId: "preview-set-lrw", code: "LRW", name: "Lorwyn", bucket: "deep_cut" },
  { setId: "preview-set-mrd", code: "MRD", name: "Mirrodin", bucket: "deep_cut" },
  { setId: "preview-set-ala", code: "ALA", name: "Shards of Alara", bucket: "deep_cut" },
  { setId: "preview-set-chk", code: "CHK", name: "Champions of Kamigawa", bucket: "deep_cut" },
  { setId: "preview-set-usg", code: "USG", name: "Urza’s Saga", bucket: "deep_cut" },
  { setId: "preview-set-ons", code: "ONS", name: "Onslaught", bucket: "deep_cut" },
];

const supplySchema = z.strictObject({
  version: z.literal(1),
  /** Packs bought of each product in this preview. */
  sold: z.record(z.string(), z.number().int().nonnegative()),
  /** The saved vote, by set (max 7 across 3 Premier + 2 Supplemental + 2 Deep-Cut), or null before one is saved. */
  vote: z.array(z.string()).max(7).nullable(),
});
type DemoSupply = z.infer<typeof supplySchema>;
const EMPTY: DemoSupply = { version: 1, sold: {}, vote: null };
const storage = {
  getItem: (key: string, initial: DemoSupply): DemoSupply => {
    try {
      const saved = window.localStorage.getItem(key);
      if (saved === null) return initial;
      const parsed = supplySchema.safeParse(JSON.parse(saved));
      return parsed.success ? parsed.data : initial;
    } catch {
      return initial;
    }
  },
  setItem: (key: string, value: DemoSupply): void => {
    try {
      window.localStorage.setItem(key, JSON.stringify(value));
    } catch {
      // A private window may refuse storage. The preview then forgets on reload.
    }
  },
  removeItem: (key: string): void => {
    try {
      window.localStorage.removeItem(key);
    } catch {
      // As above.
    }
  },
};
export const DEMO_SUPPLY_KEY = "spellwake:supply:demo:v1";
const supplyAtom = atomWithStorage<DemoSupply>(
  DEMO_SUPPLY_KEY,
  EMPTY,
  storage,
  {
    getOnInit: true,
  },
);

/**
 * Exact Smooth V2 convex depletion terms (`scarcity-depletion-v2-smooth`, 1.0x -> 1.7x -> 3.5x),
 * matching Postgres `app.window_unit_price` and Rust `quote_sealed_product_coins` coin-for-coin.
 */
export function previewTerms(
  item: Product,
  sold: number,
  quantity: number,
): QuoteTerms {
  const remaining = Math.max(0, item.stock - sold);
  if (item.stock <= 0 || remaining === 0) {
    return {
      quantity,
      remaining: 0,
      total: null,
      policyId: `${item.id}-policy`,
      revision: String(sold + 1),
      totalText: null,
    };
  }
  const startingUnits = Math.max(1, item.stock * item.packEquivalentUnits);
  const remainingUnits = Math.max(0, remaining * item.packEquivalentUnits);
  const quote = quoteSmoothV2SealedProduct({
    basePriceCoins: item.base,
    packEquivalentUnits: item.packEquivalentUnits,
    quantity,
    startingPackUnits: startingUnits,
    remainingPackUnits: remainingUnits,
  });
  return {
    quantity,
    remaining,
    total: quote.totalCoins,
    policyId: `${item.id}-policy`,
    revision: String(sold + 1),
    totalText: quote.totalCoins === null ? null : String(quote.totalCoins),
  };
}

/** Adds bought packs to the preview collection and takes their total from the wallet. */
function receive(
  collection: DemoCollection,
  item: Product,
  quantity: number,
  total: number,
): DemoCollection {
  const owned = collection.packs.some((pack) => pack.id === item.packId);
  return {
    ...collection,
    coins: coinsOf(collection) - total,
    packs: owned
      ? collection.packs.map((pack) =>
          pack.id === item.packId
            ? { ...pack, owned: pack.owned + quantity }
            : pack,
        )
      : [
          ...collection.packs,
          {
            id: item.packId,
            product: `${item.setName} ${item.product}`,
            setName: item.setName,
            setCode: item.setCode,
            owned: quantity,
            held: 0,
          },
        ],
  };
}

/** Preview Supply. `now` is the clock the vote's dates follow. */
export function useDemoSupply(now = new Date()): SupplySource {
  const [collection, updateCollection] = useDemoCollection();
  const [supply, setSupply] = useAtom(supplyAtom);
  const fullIndex = useFullMtgSealedIndex(true);
  const [quoteTarget, setQuoteTarget] = useState<{
    tileId: string;
    quantity: number;
  } | null>(null);
  const [quoteReady, setQuoteReady] = useState(false);
  const [purchase, setPurchase] = useState<Purchase | null>(null);
  const [save, setSave] = useState<BallotSave | null>(null);
  const [completed, setCompleted] = useState<Completed | null>(null);
  const timers = useRef<number[]>([]);
  useEffect(
    () => () => {
      for (const timer of timers.current) window.clearTimeout(timer);
    },
    [],
  );
  const later = useCallback((ms: number, run: () => void) => {
    timers.current.push(window.setTimeout(run, ms));
  }, []);

  // A new product or quantity is quoted after a moment, as a read would be.
  useEffect(() => {
    if (!quoteTarget) return;
    setQuoteReady(false);
    const timer = window.setTimeout(() => setQuoteReady(true), QUOTE_MS);
    return () => window.clearTimeout(timer);
  }, [quoteTarget]);

  const allProducts = useMemo((): readonly Product[] => {
    const seen = new Set(FEATURED_PRODUCTS.map((p) => p.id));
    const extras: Product[] = [];
    for (const entry of fullIndex.data?.products ?? []) {
      const id = `mtg-${entry.skuKey}`;
      if (seen.has(id)) continue;
      seen.add(id);
      const shortProduct = entry.title.startsWith(entry.setName)
        ? entry.title.slice(entry.setName.length).trim() || entry.title
        : entry.title;
      const defaultStock =
        entry.packEquivalentUnits >= 100
          ? 24
          : entry.packEquivalentUnits >= 20
            ? 60
            : entry.packEquivalentUnits >= 5
              ? 120
              : 300;
      extras.push({
        id,
        setCode: entry.setCode,
        setName: entry.setName,
        product: shortProduct,
        stock: defaultStock,
        base: entry.basePriceCoins,
        packEquivalentUnits: entry.packEquivalentUnits,
        packId: `vault-${entry.skuKey}`,
      });
    }
    return [...FEATURED_PRODUCTS, ...extras];
  }, [fullIndex.data]);

  const productById = useMemo(
    () => new Map(allProducts.map((item) => [item.id, item] as const)),
    [allProducts],
  );

  const tiles = useMemo((): SupplyTile[] => {
    const products = allProducts.map((item): SupplyTile => ({
      kind: "product",
      id: item.id,
      setId: `preview-set-${item.setCode.toLowerCase()}`,
      setName: item.setName,
      setCode: item.setCode,
      product: item.product,
      fullName: item.product.startsWith(item.setName)
        ? item.product
        : `${item.setName} ${item.product}`,
      quote: previewTerms(item, supply.sold[item.id] ?? 0, 1),
      quoteState: "ready",
    }));
    const bare = BARE_SETS.map((set): SupplyTile => ({
      kind: "set",
      id: `preview-set-${set.code.toLowerCase()}`,
      setName: set.name,
      setCode: set.code,
    }));
    return [...products, ...bare];
  }, [allProducts, supply.sold]);

  const dates = ballotDates(now);
  const isOpen = now.getTime() < dates.closes.getTime();
  const ballot: Ballot = {
    status: "ready",
    closes: shortDate(dates.closes),
    nextDrop: shortDate(dates.nextDrop),
    isOpen,
    canVote: isOpen,
    qualifies: true,
    candidates: CANDIDATES,
    saved: supply.vote ?? [],
    results: null,
    readFailed: false,
    save,
  };

  // Stable, so a dialog can name its quote in an effect without re-quoting each render.
  const quoteFor = useCallback(
    (tileId: string | null, quantity: number) =>
      setTarget(tileId, quantity),
    [],
  );
  function setTarget(tileId: string | null, quantity: number) {
    setQuoteTarget((current) =>
      tileId === null
        ? null
        : current?.tileId === tileId && current.quantity === quantity
          ? current
          : { tileId, quantity },
    );
  }
  const productOf = (tileId: string) => productById.get(tileId);
  const quoted = quoteTarget ? productOf(quoteTarget.tileId) : undefined;
  return {
    status: "ready",
    tiles,
    isAppending: false,
    isUnread: false,
    failure: null,
    dismissFailure: () => undefined,
    balance: coinsOf(collection),
    canBuy: true,
    quote:
      quoteTarget && quoted
        ? {
            ...quoteTarget,
            state: quoteReady ? "ready" : "loading",
            terms: quoteReady
              ? previewTerms(
                  quoted,
                  supply.sold[quoted.id] ?? 0,
                  quoteTarget.quantity,
                )
              : null,
          }
        : null,
    quoteFor,
    purchase,
    buy: (tileId, quantity, terms) => {
      const item = productOf(tileId);
      if (!item || terms.total === null) return;
      if (purchase && purchase.stage.kind !== "rejected") return;
      setPurchase({ tileId, quantity, terms, stage: { kind: "pending" } });
      later(COMMAND_MS, () => {
        const current = previewTerms(item, supply.sold[item.id] ?? 0, quantity);
        const coins = coinsOf(collection);
        if (
          current.total === null ||
          current.total !== terms.total ||
          coins < current.total
        ) {
          setPurchase({
            tileId,
            quantity,
            terms,
            stage: {
              kind: "rejected",
              message:
                current.total !== null && coins < current.total
                  ? "Not enough available coins."
                  : "Product no longer available.",
            },
          });
          return;
        }
        const total = current.total;
        updateCollection((existing) =>
          receive(existing, item, quantity, total),
        );
        setSupply((existing) => ({
          ...existing,
          sold: {
            ...existing.sold,
            [item.id]: (existing.sold[item.id] ?? 0) + quantity,
          },
        }));
        setPurchase(null);
        setCompleted({ kind: "bought", setName: item.setName, quantity });
      });
    },
    // The preview always answers, so nothing is left unconfirmed.
    checkPurchase: () => undefined,
    dismissPurchase: () =>
      setPurchase((current) =>
        current?.stage.kind === "rejected" ? null : current,
      ),
    ballot,
    saveBallot: (setIds) => {
      if (!isOpen || (save && save.kind !== "rejected")) return;
      setSave({ kind: "pending" });
      later(COMMAND_MS, () => {
        setSupply((existing) => ({ ...existing, vote: [...setIds] }));
        setSave(null);
        setCompleted({ kind: "voted" });
      });
    },
    checkBallot: () => undefined,
    dismissBallot: () =>
      setSave((current) => (current?.kind === "rejected" ? null : current)),
    completed,
    dismissCompleted: () => setCompleted(null),
  };
}
