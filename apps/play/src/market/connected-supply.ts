import { useCallback, useEffect, useMemo, useState } from "react";
import {
  useInfiniteQuery,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import {
  ballotPageSchema,
  type BallotPage,
  type EconomyCommand,
} from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer, useAccountSummary } from "../data/account";
import { refreshEconomyQueries } from "../data/economy-cache";
import { useEconomyCommand } from "../data/economy-commands";
import type { EconomyJournal } from "../data/economy-recovery";
import {
  usePackProducts,
  usePackQuote,
} from "../data/economy-queries";
import { useScryfallSets } from "../data/scryfall-sets";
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
  ballotDates,
  classifyBallotBucket,
  isCollectibleSupplySet,
  shortDate,
  type Ballot,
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
): EconomyCommand[] {
  const prefix = `spellwake.economy-command.v1:${origin}:${accountId}:pack_buy:`;
  const found: EconomyCommand[] = [];
  try {
    for (let index = 0; index < window.localStorage.length; index += 1) {
      const key = window.localStorage.key(index);
      if (!key?.startsWith(prefix)) continue;
      const value = JSON.parse(window.localStorage.getItem(key) ?? "null") as {
        state?: string;
        command?: { intent?: EconomyCommand };
      } | null;
      if (value?.state === "unresolved" && value.command?.intent)
        found.push(value.command.intent);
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

    const pools = supplyShop.data ?? [];
    const offeredCodes = new Set<string>();
    const productTiles: SupplyTile[] = [];

    for (const pool of pools) {
      const code = pool.setCode.toUpperCase();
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
        const waveCap = Math.max(
          0,
          Math.floor(pool.unlockedPackUnits / packEquiv),
        );
        const quarterRem = Math.max(
          0,
          Math.floor(pool.remainingPackUnits / packEquiv),
        );
        const availableNow = Math.max(0, sku.availableQuantity);
        // For wave-gated sets (unlocked < starting), show current wave capacity so Day-1
        // untouched supply displays 100% full (e.g. 640 / 640) rather than looking depleted.
        const displayTotal =
          pool.unlockedPackUnits < pool.startingPackUnits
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

    const bare = setList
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
  }, [sets.data, supplyShop.data, scryfallByCode]);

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
  const [purchase, setPurchase] = useState<Purchase | null>(null);
  const [wantsSubmit, setWantsSubmit] = useState<EconomyCommand | null>(null);
  const [completed, setCompleted] = useState<Completed | null>(null);
  const [isFailureDismissed, setIsFailureDismissed] = useState(false);
  const command = useEconomyCommand(
    purchase ? { kind: "pack_buy", targetId: purchase.tileId } : null,
  );
  const { journal, run } = command;
  const withStage = (current: Purchase, stage: PurchaseStage): Purchase => ({
    ...current,
    stage,
  });
  const settle = useCallback(
    (result: EconomyJournal | null) =>
      setPurchase((current) => {
        if (!current) return current;
        if (result?.state === "accepted") {
          const item = productList.find((entry) => entry.id === current.tileId);
          setCompleted({
            kind: "bought",
            setName: item?.setName ?? "sealed",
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
    [productList],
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
    queryFn: async ({
      signal,
    }): Promise<{
      seasonId: string;
      page: BallotPage;
    } | null> => {
      if (!session || !services) return null;
      const bearer = await ownerBearer(services, session);
      const seasonsRes = await services.api.seasons(bearer, null, 20, signal);
      if (seasonsRes.status !== "success") return null;
      const rawItems = Array.isArray(seasonsRes.data["items"])
        ? (seasonsRes.data["items"] as Array<Record<string, unknown>>)
        : [];
      // Quarterly ballots belong to the upcoming quarter's season (scheduled),
      // so check scheduled/future seasons first before falling back to active.
      const candidates = [...rawItems]
        .filter((s) => typeof s["id"] === "string")
        .sort((a, b) => {
          const rank = (entry: Record<string, unknown>): number =>
            entry["state"] === "scheduled"
              ? 0
              : entry["state"] === "active"
                ? 1
                : 2;
          const byState = rank(a) - rank(b);
          if (byState !== 0) return byState;
          const aStart = typeof a["startAt"] === "string" ? a["startAt"] : "";
          const bStart = typeof b["startAt"] === "string" ? b["startAt"] : "";
          return bStart.localeCompare(aStart);
        });

      for (const entry of candidates) {
        const seasonId = entry["id"] as string;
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
          if (nextRes.status !== "success") break;
          const nextParsed = ballotPageSchema.safeParse(nextRes.data);
          if (!nextParsed.success) break;
          allItems.push(...nextParsed.data.items);
          cursor = nextParsed.data.nextCursor;
        }
        return {
          seasonId,
          page: { ...firstParsed.data, items: allItems, nextCursor: null },
        };
      }
      return null;
    },
  });

  const setMetaById = useMemo(
    () =>
      new Map(
        (sets.data?.pages ?? []).flatMap((page) =>
          page.items.map(
            (set) =>
              [
                set.id,
                {
                  code: set.code?.toUpperCase() ?? null,
                  setType: set.setType ?? null,
                  releasedAt: set.releasedAt ?? null,
                  keyArtUrl: set.keyArtUrl ?? null,
                },
              ] as const,
          ),
        ),
      ),
    [sets.data],
  );

  const ballot: Ballot | null = useMemo(() => {
    if (ballotQuery.isPending) return { status: "loading" };
    if (!ballotQuery.data) return null;
    const { page } = ballotQuery.data;
    const dates = ballotDates(new Date(page.cutoff));
    const closes = shortDate(new Date(page.cutoff));
    const nextDrop = shortDate(dates.nextDrop);
    const seasonLabel = seasonCodeOf(dates.nextDrop);
    const winners = page.items.filter((c) => c.winner === true);
    return {
      status: "ready",
      closes,
      nextDrop,
      seasonLabel,
      isOpen: page.isOpen,
      canVote: page.canVote,
      qualifies: page.qualifies,
      candidates: page.items.map((item) => {
        const localMeta = setMetaById.get(item.setId);
        const code = localMeta?.code ?? null;
        const sf = code ? scryfallByCode.get(code) : undefined;
        const setType = localMeta?.setType ?? sf?.setType ?? null;
        const releasedAt = localMeta?.releasedAt ?? sf?.releasedAt ?? null;
        const releaseYear =
          releasedAt && releasedAt.length >= 4 ? releasedAt.slice(0, 4) : null;
        return {
          setId: item.setId,
          name: item.name,
          code,
          bucket: classifyBallotBucket(setType, releasedAt),
          releaseYear,
          artUrl: localMeta?.keyArtUrl ?? null,
        };
      }),
      saved: page.approvedSetIds,
      results:
        page.publication !== null
          ? winners.map((w) => ({
              name: w.name,
              votes: Number(w.finalApprovals ?? 0),
              packs: Number(w.dropQuantity ?? 0),
            }))
          : null,
      readFailed: ballotQuery.isError,
      save: ballotSave,
    };
  }, [
    ballotQuery.isPending,
    ballotQuery.data,
    ballotQuery.isError,
    setMetaById,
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
  return {
    status: "ready",
    tiles,
    isAppending: sets.hasNextPage || sets.isFetchingNextPage,
    isUnread: readFailed && tiles.length === 0,
    failure: readFailed && !isFailureDismissed ? LOAD_FAILED : null,
    dismissFailure: () => setIsFailureDismissed(true),
    balance: Number.isSafeInteger(balance) ? balance : null,
    canBuy: session?.state === "active",
    quote: target
      ? {
          ...target,
          state: activeQuoteQuery.isError
            ? "failed"
            : dialogTerms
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
        if (!session || !services) return;
        const maxTotalCoins = terms.totalText;
        const poolId = terms.policyId;
        setPurchase({ tileId, quantity, terms, stage: { kind: "pending" } });
        void (async () => {
          try {
            const bearer = await ownerBearer(services, session);
            const res = await services.api.buySealedProduct(bearer, {
              requestId: crypto.randomUUID(),
              poolId,
              sealedProductId: tileId,
              quantity,
              maxTotalCoins,
            });
            if (res.status === "success") {
              setCompleted({
                kind: "bought",
                setName: tile.setName,
                quantity,
              });
              setPurchase(null);
              await Promise.all([
                refreshEconomyQueries(
                  queries,
                  session.accountId,
                  services.api.origin,
                ),
                queries.invalidateQueries({
                  queryKey: ["sealed-product-quote", session.accountId],
                }),
              ]);
              return;
            }
            if (res.status === "fail") {
              const errors = res.data as Record<string, unknown>;
              const message =
                "coins" in errors
                  ? NO_COINS
                  : "price" in errors || "quote" in errors
                    ? CHANGED
                    : "stock" in errors
                      ? "Not enough stock available right now."
                      : "account" in errors
                        ? CLOSED
                        : "pool" in errors || "product" in errors
                          ? GONE
                          : "Couldn’t complete purchase. Try again.";
              setPurchase((current) =>
                current
                  ? withStage(current, { kind: "rejected", message })
                  : current,
              );
              await Promise.all([
                queries.invalidateQueries({
                  queryKey: ["set-supply-shop", session.accountId],
                }),
                queries.invalidateQueries({
                  queryKey: ["sealed-product-quote", session.accountId],
                }),
              ]);
              return;
            }
            setPurchase((current) =>
              current
                ? withStage(current, {
                    kind: "rejected",
                    message: "Couldn’t complete purchase. Try again.",
                  })
                : current,
            );
            void Promise.allSettled([
              refreshEconomyQueries(
                queries,
                session.accountId,
                services.api.origin,
              ),
              queries.invalidateQueries({
                queryKey: ["sealed-product-quote", session.accountId],
              }),
            ]);
          } catch {
            setPurchase((current) =>
              current
                ? withStage(current, {
                    kind: "rejected",
                    message: "Couldn’t complete purchase. Try again.",
                  })
                : current,
            );
            void Promise.allSettled([
              refreshEconomyQueries(
                queries,
                session.accountId,
                services.api.origin,
              ),
              queries.invalidateQueries({
                queryKey: ["sealed-product-quote", session.accountId],
              }),
            ]);
          }
        })();
        return;
      }
      setPurchase({ tileId, quantity, terms, stage: { kind: "pending" } });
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
