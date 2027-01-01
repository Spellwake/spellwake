import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  keepPreviousData,
  useInfiniteQuery,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import {
  ballotPageSchema,
  type BallotPage,

} from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import type { ApplicationServices } from "../auth/services";
import { ownerBearer, useAccountSummary } from "../data/account";
import { journalIntentSchema, type JournalIntent } from "../data/economy-journal";
import { useEconomyCommand } from "../data/economy-commands";
import type { EconomyJournal } from "../data/economy-recovery";
import {
  usePackProducts,
  usePackQuote,
} from "../data/economy-queries";
import { useScryfallSets } from "../data/scryfall-sets";
import { useCrucibleManifest } from "../data/crucible-manifest";
import { stripLeadingSetName } from "../data/sealed-product-name";
import type {
  SealedProductLine,
  SealedProductModelKind,
} from "@spellwake/sealed-products";
import {
  READ_ATTEMPTS,
  useInventoryGap,
} from "../collection/connected-inventory";
import { seasonCodeOf } from "../league/league-sources";
import {
  classifyBallotBucket,
  findCrucibleAutoDropForDate,
  isCollectibleSupplySet,
  isUpcomingBallotSeason,
  shortDate,
  type Ballot,
  type BallotResult,
  type BallotSave,
  type Completed,
  type Purchase,
  type PurchaseStage,
  type QuoteTerms,
  type SupplySource,
  type SupplyTile,
} from "./supply-sources";

const LOAD_FAILED = "Couldn’t load sets.";
const NO_COINS = "Not enough available coins.";
const CHANGED = "Price changed. Check the new total.";
const GONE = "Product no longer available.";
const CLOSED = "Buying is unavailable.";

/** A wire amount as a number, or null when it is too large to show exactly. */
const exact = (amount: string | null): number | null => {
  if (amount === null) return null;
  const value = Number(amount);
  return Number.isSafeInteger(value) ? value : null;
};
type WireQuote = {
  quantity: string;
  remaining: string;
  availableNow?: string | undefined;
  total: string | null;
  policyId: string;
  revision: string;
};
const termsOf = (quote: WireQuote): QuoteTerms | null => {
  const remaining = exact(quote.remaining);
  const quantity = exact(quote.quantity);
  if (remaining === null || quantity === null) return null;
  const availableNow =
    quote.availableNow !== undefined ? exact(quote.availableNow) : null;
  return {
    quantity,
    remaining,
    ...(availableNow !== null ? { availableNow } : {}),
    total: exact(quote.total),
    policyId: quote.policyId,
    revision: quote.revision,
    totalText: quote.total,
  };
};

function rejection(journal: EconomyJournal): string {
  if (journal.state !== "rejected") return GONE;
  const errors = journal.errors as Record<string, unknown>;
  if ("coins" in errors) return NO_COINS;
  if ("quote" in errors) return CHANGED;
  if ("account" in errors) return CLOSED;
  return GONE;
}

/** Purchases this account sent whose answer never came. Reading sends nothing. */
function unresolvedPurchases(
  origin: string,
  accountId: string,
): JournalIntent[] {
  const prefix = `spellwake.economy-command.v1:${origin}:${accountId}:`;
  const found: JournalIntent[] = [];
  try {
    for (let index = 0; index < window.localStorage.length; index += 1) {
      const key = window.localStorage.key(index);
      if (!key?.startsWith(prefix + "pack_buy:") && !key?.startsWith(prefix + "sealed_buy:")) continue;
      const value = JSON.parse(window.localStorage.getItem(key) ?? "null") as {
        state?: string;
        command?: { intent?: unknown };
      } | null;
      const intent = journalIntentSchema.safeParse(value?.command?.intent);
      if (value?.state === "unresolved" && intent.success) found.push(intent.data);
    }
  } catch {
    // Unreadable storage restores nothing; the journal still guards any new send.
  }
  return found;
}

/** Every published set, read in full so search covers the whole catalogue. */
export function useAllSets() {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  const read = useInfiniteQuery({
    queryKey: ["supply-sets", owner?.accountId, owner?.sessionId],
    enabled: !!owner && !!services,
    initialPageParam: null as string | null,
    staleTime: 5 * 60_000,
    refetchOnWindowFocus: false,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ pageParam, signal }) => {
      if (!owner || !services) throw new Error("Sign in to see sets.");
      const result = await services.api.sets(
        await ownerBearer(services, owner),
        "",
        pageParam,
        signal,
      );
      if (result.status !== "success") throw new Error(LOAD_FAILED);
      return result.data;
    },
    getNextPageParam: (page) => page.nextCursor ?? undefined,
  });
  const { hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage } = read;
  useEffect(() => {
    if (hasNextPage && !isFetchingNextPage && !isFetchNextPageError) {
      void fetchNextPage();
    }
  }, [hasNextPage, isFetchingNextPage, isFetchNextPageError, fetchNextPage]);
  return read;
}

export type SupplyBallotPayload = {
  seasonId: string;
  seasonStartAt: string | null;
  page: BallotPage;
};

export async function fetchSupplyBallot(
  services: ApplicationServices,
  session: Parameters<typeof ownerBearer>[1],
  signal?: AbortSignal,
): Promise<SupplyBallotPayload | null> {
  const bearer = await ownerBearer(services, session);
  const rawItems: Array<Record<string, unknown>> = [];
  let seasonCursor: string | null = null;
  for (let pageIndex = 0; pageIndex < 20; pageIndex++) {
    const seasonsRes = await services.api.seasons(
      bearer,
      seasonCursor,
      100,
      signal,
    );
    if (seasonsRes.status !== "success") {
      if (pageIndex === 0) return null;
      throw new Error("seasons_page_read_failed");
    }
    const batch = Array.isArray(seasonsRes.data["items"])
      ? (seasonsRes.data["items"] as Array<Record<string, unknown>>)
      : [];
    rawItems.push(...batch);
    seasonCursor =
      typeof seasonsRes.data["nextCursor"] === "string"
        ? seasonsRes.data["nextCursor"]
        : null;
    if (!seasonCursor) break;
  }

  // Only show upcoming seasons whose drop hasn't landed yet; once a quarter starts,
  // the banner disappears cleanly during the 1-week breather until the next ballot opens.
  const nowMs = Date.now();
  const candidates = rawItems
    .filter(
      (s) =>
        typeof s["id"] === "string" &&
        isUpcomingBallotSeason(
          typeof s["startAt"] === "string" ? s["startAt"] : null,
          nowMs,
        ),
    )
    .sort((a, b) => {
      const aStart = typeof a["startAt"] === "string" ? a["startAt"] : "";
      const bStart = typeof b["startAt"] === "string" ? b["startAt"] : "";
      return aStart.localeCompare(bStart);
    });

  for (const entry of candidates) {
    const seasonId = entry["id"] as string;
    const seasonStartAt =
      typeof entry["startAt"] === "string" ? entry["startAt"] : null;
    const firstRes = await services.api.seasonBallot(
      bearer,
      seasonId,
      signal,
      null,
      100,
    );
    if (firstRes.status !== "success") continue;
    const firstParsed = ballotPageSchema.safeParse(firstRes.data);
    if (!firstParsed.success) continue;
    const allItems = [...firstParsed.data.items];
    let cursor = firstParsed.data.nextCursor;
    while (cursor) {
      const nextRes = await services.api.seasonBallot(
        bearer,
        seasonId,
        signal,
        cursor,
        100,
      );
      if (nextRes.status !== "success") {
        throw new Error("ballot_page_read_failed");
      }
      const nextParsed = ballotPageSchema.safeParse(nextRes.data);
      if (!nextParsed.success) {
        throw new Error("ballot_page_parse_failed");
      }
      allItems.push(...nextParsed.data.items);
      cursor = nextParsed.data.nextCursor;
    }
    return {
      seasonId,
      seasonStartAt,
      page: { ...firstParsed.data, items: allItems, nextCursor: null },
    };
  }
  return null;
}

/**
 * The account's Supply. Every set and every qualified pack product are read
 * in full and joined by set, so search and Availability cover the whole
 * catalogue; each product's quantity-one quote says whether it is available,
 * sold out or not yet known. Buy packs quotes the chosen quantity and sends
 * one journaled `pack_buy` naming that quote's policy, revision and exact
 * total; an unknown outcome keeps the dialog and Check status recovers that
 * same purchase, and a reload restores it without sending. The vote banner
 * shows while an active season has a supply ballot, read and saved whole.
 */
export function useConnectedSupply(): SupplySource {
  const gap = useInventoryGap();
  const { state, services } = useAccount();
  const session =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  const summary = useAccountSummary();
  const sets = useAllSets();
  const products = usePackProducts();
  const {
    hasNextPage: moreProducts,
    isFetchingNextPage: fetchingProducts,
    isFetchNextPageError: productsFetchError,
    fetchNextPage: fetchProducts,
  } = products;
  useEffect(() => {
    if (moreProducts && !fetchingProducts && !productsFetchError) {
      void fetchProducts();
    }
  }, [moreProducts, fetchingProducts, productsFetchError, fetchProducts]);

  const productList = useMemo(
    () => (products.data?.pages ?? []).flatMap((page) => page.items),
    [products.data],
  );
  const supplyShop = useQuery({
    queryKey: ["set-supply-shop", session?.accountId, session?.sessionId],
    enabled: Boolean(session && services),
    staleTime: 60_000,
    placeholderData: keepPreviousData,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ signal }) => {
      if (!session || !services) throw new Error(LOAD_FAILED);
      const result = await services.api.supplyShop(
        await ownerBearer(services, session),
        undefined,
        signal,
      );
      if (result.status !== "success") throw new Error(LOAD_FAILED);
      return result.data.pools;
    },
  });

  // Never discard already-loaded live shop pools on a transient post-purchase
  // refetch hiccup or empty race, which would otherwise drop all sets into
  // "Archive Set · 0 / 0 · Sold out".
  const lastPoolsRef = useRef<{
    accountId: string | null;
    pools: NonNullable<typeof supplyShop.data>;
  }>({ accountId: null, pools: [] });
  if (lastPoolsRef.current.accountId !== (session?.accountId ?? null)) {
    lastPoolsRef.current = { accountId: session?.accountId ?? null, pools: [] };
  }
  if (supplyShop.data && supplyShop.data.length > 0) {
    lastPoolsRef.current = {
      accountId: session?.accountId ?? null,
      pools: supplyShop.data,
    };
  }
  const effectivePools =
    supplyShop.data && supplyShop.data.length > 0
      ? supplyShop.data
      : lastPoolsRef.current.pools;

  const scryfallSets = useScryfallSets();
  const scryfallByCode = useMemo(
    () => new Map(scryfallSets.map((entry) => [entry.code, entry] as const)),
    [scryfallSets],
  );

  const tiles = useMemo((): SupplyTile[] => {
    const setList = (sets.data?.pages ?? []).flatMap((page) => page.items);
    const setByCode = new Map(
      setList
        .filter((entry) => Boolean(entry.code))
        .map((entry) => [entry.code!.toUpperCase(), entry]),
    );

    const pools = effectivePools;
    const offeredCodes = new Set<string>();
    const productTiles: SupplyTile[] = [];

    for (const pool of pools) {
      const code = pool.setCode.toUpperCase();
      if (offeredCodes.has(code)) continue;
      offeredCodes.add(code);
      const set = setByCode.get(code);
      const setName = pool.setName ?? set?.name ?? code;
      const setId = set?.id ?? pool.poolId;
      const keyArtUrl = pool.keyArtUrl ?? set?.keyArtUrl ?? null;

      for (const sku of pool.products) {
        const productLine = sku.productLine as SealedProductLine;
        const physicalModelKind =
          sku.physicalModelKind as SealedProductModelKind;
        const unitPrice = exact(sku.unitQuoteCoins) ?? exact(sku.basePriceCoins);
        const packEquiv = Math.max(1, sku.packEquivalentUnits);
        const totalCap = Math.max(
          0,
          Math.floor(pool.startingPackUnits / packEquiv),
        );
        // `unlockedPackUnits` tracks remaining unlocked units (decremented on each sale),
        // so cumulative wave capacity is `sold + unlocked`, capped at `startingPackUnits`.
        const soldUnits = Math.max(
          0,
          pool.startingPackUnits - pool.remainingPackUnits,
        );
        const cumulativeWaveUnits = Math.min(
          pool.startingPackUnits,
          soldUnits + pool.unlockedPackUnits,
        );
        const waveCap = Math.max(
          0,
          Math.floor(cumulativeWaveUnits / packEquiv),
        );
        const quarterRem = Math.max(
          0,
          Math.floor(pool.remainingPackUnits / packEquiv),
        );
        const availableNow = Math.max(0, sku.availableQuantity);
        // For wave-gated sets (cumulative wave cap < starting), show the current wave
        // capacity so Day-1 untouched supply shows 100% full AND partial sales decrement
        // accurately (e.g. 200 / 500 rather than 200 / 200).
        const displayTotal =
          cumulativeWaveUnits < pool.startingPackUnits
            ? Math.max(availableNow, waveCap)
            : totalCap;
        const label = stripLeadingSetName(setName, sku.title);

        productTiles.push({
          kind: "product",
          id: sku.id,
          recipeId: null,
          setId,
          setName,
          setCode: code,
          releasedAt:
            set?.releasedAt ?? scryfallByCode.get(code)?.releasedAt ?? null,
          keyArtUrl,
          product: label,
          fullName: sku.title,
          productLine,
          physicalModelKind,
          packEquivalentUnits: sku.packEquivalentUnits,
          quote: {
            quantity: 1,
            remaining: quarterRem,
            totalCapacity: displayTotal,
            availableNow,
            total: unitPrice,
            policyId: pool.poolId,
            revision: "0",
            totalText: sku.unitQuoteCoins ?? sku.basePriceCoins,
          },
          quoteState: "ready",
        });
      }
    }

    const bare =
      pools.length === 0 && (supplyShop.isFetching || supplyShop.isError)
        ? []
        : setList
            .filter(
              (set) =>
                isCollectibleSupplySet(set) &&
                (!set.code || !offeredCodes.has(set.code.toUpperCase())),
            )
            .map((set): SupplyTile => {
              const code = set.code?.toUpperCase() ?? null;
              return {
                kind: "set",
                id: set.id,
                setName: set.name,
                setCode: code,
                releasedAt:
                  set.releasedAt ??
                  (code ? (scryfallByCode.get(code)?.releasedAt ?? null) : null),
                keyArtUrl: set.keyArtUrl ?? null,
              };
            });
    return [...productTiles, ...bare];
  }, [sets.data, effectivePools, supplyShop.isFetching, supplyShop.isError, scryfallByCode]);

  // The open dialog's quote, for its product and quantity.
  const [target, setTarget] = useState<{
    tileId: string;
    quantity: number;
  } | null>(null);
  const quoteFor = useCallback(
    (tileId: string | null, quantity: number) =>
      setTarget((current) =>
        tileId === null
          ? null
          : current?.tileId === tileId && current.quantity === quantity
            ? current
            : { tileId, quantity },
      ),
    [],
  );
  const targetTile = useMemo(
    () =>
      target
        ? (tiles.find(
            (entry): entry is Extract<SupplyTile, { kind: "product" }> =>
              entry.kind === "product" && entry.id === target.tileId,
          ) ?? null)
        : null,
    [target, tiles],
  );
  const isDirectPackTarget = Boolean(targetTile?.recipeId);
  const dialogQuote = usePackQuote(
    isDirectPackTarget ? (target?.tileId ?? null) : null,
    String(target?.quantity ?? 1),
    target !== null && isDirectPackTarget,
  );
  const sealedQuote = useQuery({
    queryKey: [
      "sealed-product-quote",
      session?.accountId,
      services?.api.origin,
      targetTile?.quote?.policyId ?? null,
      target?.tileId ?? null,
      target?.quantity ?? 1,
    ],
    enabled: Boolean(
      session &&
        services &&
        target !== null &&
        targetTile &&
        !isDirectPackTarget &&
        targetTile.quote?.policyId,
    ),
    staleTime: 15_000,
    placeholderData: keepPreviousData,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ signal }) => {
      if (!session || !services || !target || !targetTile?.quote?.policyId) {
        throw new Error(LOAD_FAILED);
      }
      const res = await services.api.supplyShopQuote(
        await ownerBearer(services, session),
        targetTile.quote.policyId,
        target.tileId,
        target.quantity,
        signal,
      );
      if (res.status !== "success") throw new Error(LOAD_FAILED);
      return res.data;
    },
  });

  // One purchase at a time, held open until its outcome is known.
  const [purchase, setPurchase] = useState<
    (Purchase & { setName?: string | undefined }) | null
  >(null);
  const [wantsSubmit, setWantsSubmit] = useState<JournalIntent | null>(null);
  const [completed, setCompleted] = useState<Completed | null>(null);
  const [isFailureDismissed, setIsFailureDismissed] = useState(false);
  const command = useEconomyCommand(
    purchase ? { kind: purchase.kind ?? "pack_buy", targetId: purchase.tileId } : null,
  );
  const { journal, run } = command;
  const withStage = (
    current: Purchase & { setName?: string | undefined },
    stage: PurchaseStage,
  ): Purchase & { setName?: string | undefined } => ({
    ...current,
    stage,
  });
  const settle = useCallback(
    (result: EconomyJournal | null) =>
      setPurchase((current) => {
        if (!current) return current;
        if (result?.state === "accepted") {
          const item = tiles.find((entry) => entry.kind === "product" && entry.id === current.tileId);
          setCompleted({
            kind: "bought",
            setName:
              current.setName ??
              (item?.kind === "product"
                ? item.setName
                : (productList.find((entry) => entry.id === current.tileId)
                    ?.setName ?? "")),
            quantity: current.quantity,
          });
          return null;
        }
        if (result?.state === "rejected")
          return withStage(current, {
            kind: "rejected",
            message: rejection(result),
          });
        return withStage(current, { kind: "unconfirmed", isChecking: false });
      }),
    [tiles, productList],
  );
  useEffect(() => {
    if (!wantsSubmit || !purchase) return;
    setWantsSubmit(null);
    if (journal.status === "unavailable")
      return setPurchase((current) =>
        current
          ? withStage(current, { kind: "rejected", message: CLOSED })
          : current,
      );
    const prior = journal.status === "saved" ? journal.value : null;
    if (prior?.state === "unresolved")
      return setPurchase((current) =>
        current
          ? withStage(current, { kind: "unconfirmed", isChecking: false })
          : current,
      );
    run.mutate(
      { type: "submit", expected: prior, draft: wantsSubmit },
      { onSuccess: settle, onError: () => settle(null) },
    );
  }, [wantsSubmit, purchase, journal, run, settle]);

  // A reload restores a purchase that never got its answer, and sends nothing.
  const origin = services?.api.origin ?? null;
  const accountId = session?.accountId ?? null;
  useEffect(() => {
    if (!origin || !accountId || purchase) return;
    for (const intent of unresolvedPurchases(origin, accountId)) {
      if (intent.kind === "sealed_buy") {
        const { sealedProductId, quantity, maxTotalCoins, poolId } = intent.command;
        setPurchase({ kind: "sealed_buy", tileId: sealedProductId, quantity,
          terms: { quantity, total: exact(maxTotalCoins), totalText: maxTotalCoins, policyId: poolId, remaining: quantity, revision: "" },
          stage: { kind: "unconfirmed", isChecking: false } });
        return;
      }
      if (intent.kind !== "pack_buy") continue;
      const {
        recipeId,
        quantity,
        expectedPolicyId,
        expectedRevision,
        expectedTotal,
      } = intent.command;
      const count = exact(quantity);
      const total = exact(expectedTotal);
      if (count === null || total === null) continue;
      setPurchase({
        tileId: recipeId,
        quantity: count,
        terms: {
          quantity: count,
          remaining: count,
          total,
          policyId: expectedPolicyId,
          revision: expectedRevision,
          totalText: expectedTotal,
        },
        stage: { kind: "unconfirmed", isChecking: false },
      });
      return;
    }
  }, [origin, accountId, purchase]);

  const queries = useQueryClient();
  const [ballotSave, setBallotSave] = useState<BallotSave | null>(null);

  // Read active seasons and their supply ballot when available.
  const ballotQuery = useQuery({
    queryKey: ["supply-ballot", session?.accountId, session?.sessionId],
    enabled: !!session && !!services,
    staleTime: 60_000,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ signal }): Promise<SupplyBallotPayload | null> => {
      if (!session || !services) return null;
      return fetchSupplyBallot(services, session, signal);
    },
  });

  const { setMetaById, setMetaByCode } = useMemo(() => {
    const byId = new Map<
      string,
      {
        id: string;
        code: string | null;
        setType: string | null;
        releasedAt: string | null;
        keyArtUrl: string | null;
      }
    >();
    const byCode = new Map<
      string,
      {
        id: string;
        code: string;
        setType: string | null;
        releasedAt: string | null;
        keyArtUrl: string | null;
      }
    >();
    for (const page of sets.data?.pages ?? []) {
      for (const set of page.items) {
        const code = set.code?.toUpperCase() ?? null;
        const entry = {
          id: set.id,
          code,
          setType: set.setType ?? null,
          releasedAt: set.releasedAt ?? null,
          keyArtUrl: set.keyArtUrl ?? null,
        };
        byId.set(set.id, entry);
        if (code) {
          byCode.set(code, { ...entry, code });
        }
      }
    }
    return { setMetaById: byId, setMetaByCode: byCode };
  }, [sets.data]);

  const { manifest: crucibleManifest } = useCrucibleManifest();

  const ballot: Ballot | null = useMemo(() => {
    // Wait for `/v1/sets` pagination to finish before classifying candidate buckets and
    // filtering revealed Crucible sets so page-2..N candidates never misclassify as Premier,
    // while avoiding an infinite spinner if a subsequent page fetch errors out.
    if (
      ballotQuery.isPending ||
      (ballotQuery.data &&
        (sets.isPending || (sets.hasNextPage && !sets.isFetchNextPageError)))
    ) {
      return { status: "loading" };
    }
    if (!ballotQuery.data) return null;
    if (sets.isError && !sets.data) return { status: "unavailable" };
    const { page, seasonStartAt } = ballotQuery.data;
    const cutoffDate = new Date(page.cutoff);
    const openedDate = new Date(page.openedAt);
    const nextDropDate =
      seasonStartAt && Number.isFinite(Date.parse(seasonStartAt))
        ? new Date(seasonStartAt)
        : new Date(cutoffDate.getTime() + 168 * 3_600_000);
    const closes = shortDate(cutoffDate);
    const nextDrop = shortDate(nextDropDate);
    const seasonLabel = seasonCodeOf(nextDropDate);
    const crucibleAutoDrop = findCrucibleAutoDropForDate(
      crucibleManifest.rotationQueue,
      nextDropDate,
    );
    const revealedCrucibleCodes = new Set(
      crucibleAutoDrop
        ? crucibleAutoDrop.sets.map((s) => s.code.toUpperCase())
        : [],
    );
    const winners = page.items.filter((c) => c.winner === true);

    const mappedCandidates = page.items
      .map((item) => {
        const localMeta = setMetaById.get(item.setId);
        const code = localMeta?.code ?? null;
        const sf = code ? scryfallByCode.get(code) : undefined;
        // Preserve explicit DB null `setType`/`releasedAt` when `localMeta` is present
        // so client bucket classification matches SQL `sweep_quarterly_seasons_and_supply`.
        const setType = localMeta ? localMeta.setType : (sf?.setType ?? null);
        const releasedAt = localMeta
          ? localMeta.releasedAt
          : (sf?.releasedAt ?? null);
        const releaseYear =
          releasedAt && releasedAt.length >= 4 ? releasedAt.slice(0, 4) : null;
        return {
          setId: item.setId,
          name: item.name,
          code,
          bucket:
            item.slotKind ?? classifyBallotBucket(setType, releasedAt, openedDate),
          releaseYear,
          artUrl: localMeta?.keyArtUrl ?? null,
        };
      })
      .filter(
        (candidate) =>
          !page.isOpen ||
          !candidate.code ||
          !revealedCrucibleCodes.has(candidate.code.toUpperCase()),
      );

    let results: BallotResult[] | null = null;
    if (page.publication !== null) {
      const winnerCodes = new Set<string>();
      results = winners.map((w) => {
        const localMeta = setMetaById.get(w.setId);
        const code = localMeta?.code?.toUpperCase() ?? null;
        if (code) winnerCodes.add(code);
        const sf = code ? scryfallByCode.get(code) : undefined;
        const setType = localMeta?.setType ?? sf?.setType ?? null;
        const releasedAt = localMeta?.releasedAt ?? sf?.releasedAt ?? null;
        const releaseYear =
          releasedAt && releasedAt.length >= 4 ? releasedAt.slice(0, 4) : null;
        const isCrucibleAuto = Boolean(code && revealedCrucibleCodes.has(code));
        const votes =
          !isCrucibleAuto &&
          w.finalApprovals != null &&
          Number.isFinite(Number(w.finalApprovals))
            ? Number(w.finalApprovals)
            : null;
        const packs =
          w.dropQuantity != null && Number.isFinite(Number(w.dropQuantity))
            ? Number(w.dropQuantity)
            : null;
        return {
          setId: w.setId,
          name: w.name,
          code,
          bucket:
            w.slotKind ?? classifyBallotBucket(setType, releasedAt, openedDate),
          releaseYear,
          artUrl: localMeta?.keyArtUrl ?? null,
          votes,
          packs,
          isCrucibleAuto,
        };
      });

      const authoritativeCrucibleWinners = page.publication.crucibleWinners;
      if (authoritativeCrucibleWinners !== undefined) {
        const manifestByCode = new Map(
          (crucibleAutoDrop?.sets ?? []).map((s) => [s.code.toUpperCase(), s]),
        );
        const existingWinnerIds = new Set(
          results.map((row) => row.setId).filter((id): id is string => id !== null),
        );
        for (const cw of authoritativeCrucibleWinners) {
          if (existingWinnerIds.has(cw.setId)) continue;
          const upperCode = cw.setCode.toUpperCase();
          const meta = setMetaById.get(cw.setId) ?? setMetaByCode.get(upperCode);
          const sf = scryfallByCode.get(upperCode);
          const releasedAt = meta?.releasedAt ?? sf?.releasedAt ?? null;
          const manifestEntry = manifestByCode.get(upperCode);
          const releaseYear =
            manifestEntry?.releaseYear ??
            (releasedAt && releasedAt.length >= 4 ? releasedAt.slice(0, 4) : null);
          const packs = Number.isFinite(Number(cw.dropQuantity))
            ? Number(cw.dropQuantity)
            : null;
          results.push({
            setId: cw.setId,
            name: cw.name,
            code: upperCode,
            releaseYear,
            artUrl: meta?.keyArtUrl ?? null,
            votes: null,
            packs,
            isCrucibleAuto: true,
          });
        }
      } else if (crucibleAutoDrop) {
        const missingAutoSets = crucibleAutoDrop.sets.filter((autoSet) => {
          const upper = autoSet.code.toUpperCase();
          if (winnerCodes.has(upper)) return false;
          // When DB set metadata is loaded, only include Crucible sets that exist in the catalogue.
          return setMetaByCode.size === 0 || setMetaByCode.has(upper);
        });
        const totalQty = Number(page.publication.quantity);
        const presentPacksSum = results.reduce(
          (acc, row) => acc + (row.packs ?? 0),
          0,
        );
        const unallocatedPacks =
          Number.isFinite(totalQty) && totalQty >= presentPacksSum
            ? totalQty - presentPacksSum
            : null;

        const includeExcludedCrucible =
          missingAutoSets.length > 0 &&
          (unallocatedPacks !== null
            ? unallocatedPacks > 0 || (totalQty === 0 && winners.length >= 5)
            : false);

        if (includeExcludedCrucible) {
          const count = missingAutoSets.length;
          const leftover =
            unallocatedPacks !== null ? unallocatedPacks % count : 0;
          missingAutoSets.forEach((autoSet, idx) => {
            const upperCode = autoSet.code.toUpperCase();
            const meta = setMetaByCode.get(upperCode);
            const estPacks =
              unallocatedPacks !== null
                ? Math.floor(unallocatedPacks / count) +
                  (idx < leftover ? 1 : 0)
                : null;
            results!.push({
              setId: meta?.id ?? null,
              name: autoSet.name,
              code: upperCode,
              releaseYear: autoSet.releaseYear,
              artUrl: meta?.keyArtUrl ?? null,
              votes: null,
              packs: estPacks,
              isCrucibleAuto: true,
            });
          });
        }
      }
    }

    // Filter saved picks against currently eligible candidates so SupplyPage banner copy
    // and VoteDialog stay consistent if a mid-ballot Crucible reveal removes a prior pick.
    const candidateIdSet = new Set(mappedCandidates.map((c) => c.setId));
    const eligibleSaved =
      candidateIdSet.size > 0
        ? page.approvedSetIds.filter((id) => candidateIdSet.has(id))
        : page.approvedSetIds;

    return {
      status: "ready",
      closes,
      nextDrop,
      seasonLabel,
      isOpen: page.isOpen,
      canVote: page.canVote,
      qualifies: page.qualifies,
      candidates: mappedCandidates,
      saved: eligibleSaved,
      crucibleAutoDrop,
      results,
      readFailed: ballotQuery.isError,
      save: ballotSave,
    };
  }, [
    ballotQuery.isPending,
    ballotQuery.data,
    ballotQuery.isError,
    sets.isPending,
    sets.hasNextPage,
    sets.isFetchNextPageError,
    sets.isError,
    sets.data,
    crucibleManifest.rotationQueue,
    setMetaById,
    setMetaByCode,
    scryfallByCode,
    ballotSave,
  ]);

  const saveBallot = useCallback(
    async (setIds: readonly string[]) => {
      if (!session || !services || !ballotQuery.data) return;
      setBallotSave({ kind: "pending" });
      try {
        const bearer = await ownerBearer(services, session);
        const res = await services.api.replaceSeasonBallot(
          bearer,
          ballotQuery.data.seasonId,
          { requestId: crypto.randomUUID(), setIds: [...setIds] },
        );
        if (res.status === "success") {
          setBallotSave(null);
          setCompleted({ kind: "voted" });
          await queries.invalidateQueries({
            queryKey: ["supply-ballot", session.accountId],
          });
        } else if (res.status === "fail") {
          setBallotSave({
            kind: "rejected",
            message: "Couldn’t save vote. Check your eligibility and choices.",
          });
        } else {
          setBallotSave({ kind: "unconfirmed", isChecking: false });
        }
      } catch {
        setBallotSave({ kind: "unconfirmed", isChecking: false });
      }
    },
    [session, services, ballotQuery.data, queries],
  );

  const checkBallot = useCallback(async () => {
    setBallotSave({ kind: "unconfirmed", isChecking: true });
    const fresh = await ballotQuery.refetch();
    setBallotSave(
      fresh.data ? null : { kind: "unconfirmed", isChecking: false },
    );
  }, [ballotQuery]);

  if (gap) return { status: gap };
  const hasInitialSets = Boolean(sets.data?.pages.length);
  const setsLoading =
    !hasInitialSets &&
    (sets.isPending || (sets.hasNextPage && !sets.isFetchNextPageError));
  if (setsLoading || supplyShop.isPending) {
    return { status: "loading" };
  }
  const readFailed =
    (sets.isError && !sets.data) || (supplyShop.isError && !supplyShop.data);
  const balance = Number(summary.data?.wallet.available);
  const activeQuoteQuery = isDirectPackTarget ? dialogQuote : sealedQuote;
  const dialogTerms = activeQuoteQuery.data
    ? termsOf(activeQuoteQuery.data.quote)
    : null;
  const quoteMatchesTarget =
    dialogTerms !== null &&
    target !== null &&
    dialogTerms.quantity === target.quantity &&
    !activeQuoteQuery.isPlaceholderData;
  return {
    status: "ready",
    tiles,
    isAppending: sets.hasNextPage || sets.isFetchingNextPage,
    isUnread: readFailed && tiles.length === 0,
    failure: readFailed && !isFailureDismissed ? LOAD_FAILED : null,
    dismissFailure: () => setIsFailureDismissed(true),
    retry: () => {
      setIsFailureDismissed(false);
      void sets.refetch();
      void supplyShop.refetch();
    },
    balance: Number.isSafeInteger(balance) ? balance : null,
    canBuy: session?.state === "active",
    quote: target
      ? {
          ...target,
          state: activeQuoteQuery.isError
            ? "failed"
            : quoteMatchesTarget
              ? "ready"
              : "loading",
          terms: dialogTerms,
        }
      : null,
    quoteFor,
    purchase,
    buy: (tileId, quantity, terms) => {
      if (terms.total === null || terms.totalText === null) return;
      if (purchase && purchase.stage.kind !== "rejected") return;
      const tile = tiles.find(
        (entry): entry is Extract<SupplyTile, { kind: "product" }> =>
          entry.kind === "product" && entry.id === tileId,
      );
      if (!tile) return;
      if (tile.recipeId === null) {
        setPurchase({ kind: "sealed_buy", tileId, setName: tile.setName, quantity, terms, stage: { kind: "pending" } });
        setWantsSubmit({ kind: "sealed_buy", command: {
          requestId: crypto.randomUUID(), poolId: terms.policyId, sealedProductId: tileId, quantity,
          maxTotalCoins: terms.totalText,
        } });
        return;
      }
      setPurchase({ tileId, setName: tile.setName, quantity, terms, stage: { kind: "pending" } });
      setWantsSubmit({
        kind: "pack_buy",
        command: {
          requestId: crypto.randomUUID(),
          recipeId: tileId,
          expectedPolicyId: terms.policyId,
          quantity: String(quantity),
          expectedRevision: terms.revision,
          expectedTotal: terms.totalText,
        },
      });
    },
    checkPurchase: () => {
      if (!purchase || purchase.stage.kind !== "unconfirmed") return;
      if (journal.status !== "saved" || journal.value.state !== "unresolved") {
        settle(journal.status === "saved" ? journal.value : null);
        return;
      }
      setPurchase(
        withStage(purchase, { kind: "unconfirmed", isChecking: true }),
      );
      run.mutate(
        { type: "recover", expected: journal.value },
        { onSuccess: settle, onError: () => settle(null) },
      );
    },
    dismissPurchase: () =>
      setPurchase((current) =>
        current?.stage.kind === "rejected" ? null : current,
      ),
    ballot,
    saveBallot: (ids) => void saveBallot(ids),
    checkBallot: () => void checkBallot(),
    dismissBallot: () => setBallotSave(null),
    completed,
    dismissCompleted: () => setCompleted(null),
  };
}
