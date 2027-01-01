import { useCallback, useEffect, useMemo, useState } from "react";
import {
  useInfiniteQuery,
  useQueries,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import type {
  CardMetadata,
  PredictionMarketSummary,
  PredictionPosition,
} from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import { useDebouncedValue } from "../lib/use-debounced-value";
import { friendlyErrorMessage, friendlyFailMessage } from "../lib/friendly-errors";
import { ownerBearer, useAccountSummary } from "../data/account";
import {
  formatDisplayNameFromSlug,
  parseCardCharacteristics,
} from "../data/card-metadata-adapter";
import { usePredictionCommand } from "../data/prediction-commands";
import type { PredictionJournal } from "../data/prediction-commands";
import { scryfallImage } from "../data/scryfall-images";
import {
  formatPrintingTreatment,
  parseBorderColor,
  resolveBackFaceUrl,
} from "../cosmetics/card-foils";
import { RARITIES, type Rarity } from "../collection/card-sources";
import {
  usePageCardMetadata,
  usePageLabels,
} from "../collection/connected-cards";
import {
  READ_ATTEMPTS,
  useInventoryGap,
} from "../collection/connected-inventory";
import {
  canonicalTarget,
  publicationTimes,
  utcDay,
  type Completed,
  type MyBet,
  type OpenPredictionOrder,
  type Prediction,
  type PredictionDraft,
  type PredictionsSource,
  type PrintingLabel,
  type PriceCheck,
  type ReadyPredictions,
} from "./prediction-sources";
import {
  quotePredictionBetFromBook,
  summarizePredictionBook,
} from "./prediction-book-quote";

const LOAD_FAILED = "Could not load predictions";
const UPDATE_FAILED = "Could not update predictions";
const CREATE_FAILED = "Couldn’t create prediction.";
const LOOKUP_SIZE = 100;
const PREPARE_POLLS = 10;
const PREPARE_PAUSE_MS = 2000;

const rarityOf = (rarity: string): Rarity | null =>
  (RARITIES as readonly string[]).includes(rarity) ? (rarity as Rarity) : null;

/** A wire amount as a number, or null when it is too large to show exactly. */
const exact = (amount: bigint): number | null =>
  amount <= BigInt(Number.MAX_SAFE_INTEGER) ? Number(amount) : null;

/**
 * One owner's matched positions on one market as the single bet the design
 * shows. Positions on both sides, or amounts too large to show exactly, are
 * not one bet, and no single result is claimed for them.
 */
export function betFromPositions(
  positions: readonly Pick<
    PredictionPosition,
    "side" | "quantity" | "actualCost"
  >[],
): MyBet {
  if (positions.length === 0) return { kind: "none" };
  const side = positions[0]!.side;
  if (positions.some((position) => position.side !== side))
    return { kind: "unverified" };
  let cost = 0n;
  let quantity = 0n;
  for (const position of positions) {
    cost += BigInt(position.actualCost);
    quantity += BigInt(position.quantity);
  }
  const shownCost = exact(cost);
  const win = exact(quantity * 100n);
  return shownCost === null || win === null
    ? { kind: "unverified" }
    : { kind: "bet", side, cost: shownCost, win };
}

function useOwner() {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  return { owner, services };
}

/** Every page of an owner read, fetched one after another. */
function useAllPages<Item>(
  family: string,
  read: (
    bearer: string,
    accountId: string,
    after: string | null,
    signal: AbortSignal,
  ) => Promise<
    | { status: "success"; data: { items: Item[]; nextCursor: string | null } }
    | { status: "fail" | "error" }
  >,
  automatic: boolean,
) {
  const { owner, services } = useOwner();
  const query = useInfiniteQuery({
    queryKey: ["predictions", owner?.accountId, services?.api.origin, family],
    enabled: !!owner && !!services,
    initialPageParam: null as string | null,
    staleTime: 30_000,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ pageParam, signal }) => {
      if (!owner || !services) throw new Error("Sign in to see predictions.");
      const result = await read(
        await ownerBearer(services, owner),
        owner.accountId,
        pageParam,
        signal,
      );
      if (result.status !== "success") throw new Error(LOAD_FAILED);
      return result.data;
    },
    getNextPageParam: (page) => page.nextCursor ?? undefined,
  });
  const { hasNextPage, isFetchingNextPage, isError, fetchNextPage } = query;
  useEffect(() => {
    if (automatic && hasNextPage && !isFetchingNextPage && !isError)
      void fetchNextPage();
  }, [automatic, hasNextPage, isFetchingNextPage, isError, fetchNextPage]);
  return query;
}

/**
 * Infinite-scroll printing search for Create Prediction, backed by Spellwake's
 * canonical Postgres printing catalogue (`/v1/catalogue/cards`). Populates
 * immediately when opened (`query === ""`) and supports live search filtering.
 */
function useCardSearch(query: string | null) {
  const { owner, services } = useOwner();
  const needle = query?.trim() ?? "";
  const cards = useInfiniteQuery({
    queryKey: [
      "prediction-cards-rich",
      owner?.accountId,
      services?.api.origin,
      needle,
    ],
    enabled: Boolean(owner && services && query !== null),
    initialPageParam: null as string | null,
    staleTime: 1000 * 60 * 5,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ pageParam, signal }) => {
      if (!owner || !services) throw new Error("Sign in to search cards.");
      const result = await services.api.searchCardsRich(
        await ownerBearer(services, owner),
        {
          ...(needle ? { query: needle } : {}),
          ...(pageParam ? { after: pageParam } : {}),
          limit: 50,
        },
        signal,
      );
      if (result.status !== "success") throw new Error("Couldn’t load cards.");
      return {
        items: result.data.items.map(
          (item): PrintingLabel => ({
            printingId: item.printingId,
            name: item.name,
            ...(item.flavorName ? { flavorName: item.flavorName } : {}),
            setCode: item.setCode ? item.setCode.toUpperCase() : null,
            collectorNumber: null,
            finish: formatPrintingTreatment({
              finish: item.finish,
            }),
            faceUrl:
              item.imageUrl ?? scryfallImage(item.externalPrintingRef, "normal"),
          }),
        ),
        nextCursor: result.data.nextCursor,
      };
    },
    getNextPageParam: (page) => page.nextCursor ?? undefined,
  });
  const items = useMemo(
    () => (cards.data?.pages ?? []).flatMap((page) => page.items),
    [cards.data],
  );
  return { cards, items, needle };
}

/**
 * The exact printing's price source for a new prediction. A printing with no
 * usable price yet is prepared from the retained daily source, then read
 * again; reading alone never creates one.
 */
function usePriceCheck(printingId: string | null) {
  const { owner, services } = useOwner();
  return useQuery({
    queryKey: ["prediction-source", owner?.accountId, printingId],
    enabled: !!owner && !!services && printingId !== null,
    retry: READ_ATTEMPTS - 1,
    staleTime: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !printingId)
        throw new Error("Sign in to check prices.");
      const read = async () =>
        services.api.predictionPublicationSource(
          await ownerBearer(services, owner),
          owner.accountId,
          printingId,
          signal,
        );
      let result = await read();
      if (result.status === "success")
        return {
          state: "ready" as const,
          probeId: result.data.source.probeId,
          currentUsd: result.data.source.currentUsd,
        };
      if (result.status === "fail" && "printing" in result.data)
        return { state: "unavailable" as const, probeId: null, currentUsd: null };
      if (result.status !== "fail" || !("price" in result.data))
        throw new Error("Couldn’t check the price.");
      for (let poll = 0; poll < PREPARE_POLLS; poll += 1) {
        const prepared = await services.api.preparePredictionSource(
          await ownerBearer(services, owner),
          owner.accountId,
          printingId,
          signal,
        );
        if (prepared.status === "error")
          throw new Error("Couldn’t check the price.");
        if (prepared.status === "fail") {
          if ("printing" in prepared.data || "price" in prepared.data)
            return { state: "unavailable" as const, probeId: null, currentUsd: null };
          throw new Error("Couldn’t check the price.");
        }
        if (prepared.data.state === "unavailable")
          return { state: "unavailable" as const, probeId: null, currentUsd: null };
        if (prepared.data.state === "completed") break;
        await new Promise((resolve) =>
          window.setTimeout(resolve, PREPARE_PAUSE_MS),
        );
      }
      result = await read();
      if (result.status === "success")
        return {
          state: "ready" as const,
          probeId: result.data.source.probeId,
          currentUsd: result.data.source.currentUsd,
        };
      if (
        result.status === "fail" &&
        ("printing" in result.data || "price" in result.data)
      )
        return { state: "unavailable" as const, probeId: null, currentUsd: null };
      throw new Error("Couldn’t check the price.");
    },
  });
}

/**
 * The account's Predictions. Explore reads every published prediction page
 * by page; Your bets joins the account's matched positions to their
 * predictions, with returns from the fixed 100 coins per winning contract.
 * Create prediction checks the exact printing's price source and publishes
 * one journaled `publish_market`; pressing Create again after a failure looks
 * up or resends that same request first.
 *
 * A bet sends one `predictionBet` for the chosen side and amount.
 *
 * Not yet possible against this application, so shown as unavailable: the
 * questions this account created, which no read lists; and the dated price a
 * result rests on.
 */
export function useConnectedPredictions(): PredictionsSource {
  const gap = useInventoryGap();
  const { owner, services } = useOwner();
  const summary = useAccountSummary();
  const markets = useAllPages(
    "markets",
    (bearer, accountId, after, signal) =>
      services!.api.predictionMarkets(bearer, accountId, after, signal),
    false,
  );
  const positions = useAllPages(
    "positions",
    (bearer, accountId, after, signal) =>
      services!.api.predictionPositions(bearer, accountId, null, after, signal),
    true,
  );
  const orders = useAllPages(
    "orders",
    (bearer, accountId, after, signal) =>
      services!.api.predictionOrders(bearer, accountId, null, after, signal),
    true,
  );
  const marketList = useMemo(
    () => (markets.data?.pages ?? []).flatMap((page) => page.items),
    [markets.data],
  );
  const positionList = useMemo(
    () => (positions.data?.pages ?? []).flatMap((page) => page.items),
    [positions.data],
  );
  const openOrderList = useMemo(
    () =>
      (orders.data?.pages ?? [])
        .flatMap((page) => page.items)
        .filter(
          (order) =>
            order.state === "open" && BigInt(order.unfilledReservation) > 0n,
        ),
    [orders.data],
  );
  const positionsComplete =
    !!positions.data && !positions.hasNextPage && !positions.isError;

  // Predictions with a position or open order that Explore has not reached yet.
  const known = new Set(marketList.map((market) => market.id));
  const missing = [
    ...new Set([
      ...positionList.map((position) => position.marketId),
      ...openOrderList.map((order) => order.marketId),
    ]),
  ].filter((id) => !known.has(id));
  const details = useQueries({
    queries: missing.map((marketId) => ({
      queryKey: [
        "predictions",
        owner?.accountId,
        services?.api.origin,
        "market",
        marketId,
      ],
      enabled: !!owner && !!services,
      retry: READ_ATTEMPTS - 1,
      queryFn: async ({ signal }: { signal: AbortSignal }) => {
        if (!owner || !services) throw new Error(LOAD_FAILED);
        const result = await services.api.predictionMarket(
          await ownerBearer(services, owner),
          owner.accountId,
          marketId,
          signal,
        );
        if (result.status !== "success") throw new Error(LOAD_FAILED);
        return result.data.market.terms;
      },
    })),
    combine: (results) => ({
      terms: results.flatMap((result) => (result.data ? [result.data] : [])),
      isError: results.some((result) => result.isError),
    }),
  });

  const allTerms = useMemo(
    () => [...marketList, ...details.terms],
    [marketList, details.terms],
  );
  const [betTarget, setBetTarget] = useState<{
    predictionId: string;
    amount: number;
    limitCostCoins?: number | null;
  } | null>(null);
  const activePrintingId = useMemo(
    () =>
      betTarget
        ? (allTerms.find((terms) => terms.id === betTarget.predictionId)
            ?.printingId ?? null)
        : null,
    [betTarget, allTerms],
  );
  const activePrice = useQuery({
    queryKey: [
      "prediction-live-price",
      owner?.accountId,
      services?.api.origin,
      activePrintingId,
    ],
    enabled: Boolean(owner && services && activePrintingId),
    staleTime: 60_000,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !activePrintingId) return null;
      const res = await services.api.predictionPublicationSource(
        await ownerBearer(services, owner),
        owner.accountId,
        activePrintingId,
        signal,
      );
      return res.status === "success" ? res.data.source.currentUsd : null;
    },
  });
  const activeCurrentUsd = activePrice.data ?? null;
  const openMarketIds = useMemo(
    () =>
      [
        ...new Set(
          allTerms
            .filter((terms) => terms.state === "open" && terms.acceptingOrders)
            .map((terms) => terms.id),
        ),
      ].slice(0, 36),
    [allTerms],
  );
  const bookEntries = useQueries({
    queries: openMarketIds.map((marketId) => ({
      queryKey: [
        "predictions",
        owner?.accountId,
        services?.api.origin,
        "book",
        marketId,
      ],
      enabled: Boolean(owner && services),
      staleTime: 30_000,
      retry: READ_ATTEMPTS - 1,
      queryFn: async ({ signal }: { signal: AbortSignal }) => {
        if (!owner || !services) return [];
        const res = await services.api.predictionMarket(
          await ownerBearer(services, owner),
          owner.accountId,
          marketId,
          signal,
        );
          if (res.status === "error") throw new Error(LOAD_FAILED);
        return res.status === "success" ? res.data.market.book : [];
      },
    })),
    combine: (results) =>
      openMarketIds.flatMap((marketId, index) => {
        const book = results[index]?.data;
        return book ? ([[marketId, summarizePredictionBook(book)]] as const) : [];
      }),
  });
  const bookMap = useMemo(() => new Map(bookEntries), [bookEntries]);
  const printingPages = useMemo(() => {
    const ids = [...new Set(allTerms.map((terms) => terms.printingId))];
    const pages: string[][] = [];
    for (let at = 0; at < ids.length; at += LOOKUP_SIZE)
      pages.push(ids.slice(at, at + LOOKUP_SIZE));
    return pages;
  }, [allTerms]);
  const labels = usePageLabels(printingPages);
  const metadataList = usePageCardMetadata(printingPages);
  const metadataIndex = useMemo(() => {
    const byDef = new Map<string, CardMetadata>();
    const byPrinting = new Map<string, CardMetadata>();
    for (const meta of metadataList) {
      byDef.set(meta.definitionId, meta);
      byPrinting.set(meta.printingId, meta);
    }
    return { byDef, byPrinting };
  }, [metadataList]);
  const toPrediction = useCallback(
    (terms: PredictionMarketSummary): Prediction | null => {
      let printing = null;
      let cardMeta = null;
      for (const page of labels.pages) {
        printing ??=
          page?.printings.find((entry) => entry.id === terms.printingId) ??
          null;
      }
      if (!printing) return null;
      for (const page of labels.pages)
        cardMeta ??=
          page?.cards.find((card) => card.id === printing.definitionId) ?? null;
      if (!cardMeta) return null;
      const own = positionList.filter(
        (position) => position.marketId === terms.id,
      );
      const isRawNonfoil =
        printing.finish.trim().toLowerCase() === "nonfoil" ||
        printing.finish.trim().toLowerCase() === "non-foil";
      const promoTypes =
        !isRawNonfoil && printing.promoTypes && printing.promoTypes.length > 0
          ? printing.promoTypes
          : null;
      const richMeta =
        metadataIndex.byPrinting.get(printing.id) ??
        metadataIndex.byDef.get(printing.definitionId);
      const parsed = richMeta ? parseCardCharacteristics(richMeta) : null;
      let legality: Record<string, string> | null = cardMeta.legalities ?? null;
      if (richMeta && Object.keys(richMeta.legalities).length > 0) {
        legality = { ...(legality ?? {}) };
        for (const [k, v] of Object.entries(richMeta.legalities)) {
          const display = formatDisplayNameFromSlug(k);
          legality[display.toLowerCase()] = v.toLowerCase();
          legality[k.toLowerCase()] = v.toLowerCase();
        }
      }
      const flavorName =
        printing.flavorName ??
        metadataIndex.byPrinting.get(printing.id)?.flavorName ??
        null;
      return {
        id: terms.id,
        card: {
          printingId: terms.printingId,
          name: cardMeta.name,
          ...(flavorName ? { flavorName } : {}),
          setCode: printing.set.code?.toUpperCase() ?? null,
          setName: printing.set.name,
          collectorNumber: printing.collectorNumber,
          finish: formatPrintingTreatment({
            finish: printing.finish,
            promoTypes,
            frameEffects: printing.frameEffects ?? null,
            borderColor: printing.borderColor ?? null,
          }),
          layout: printing.layout ?? richMeta?.layout ?? null,
          ...(promoTypes ? { promoTypes } : {}),
          backUrl: resolveBackFaceUrl({
            backImageRef: printing.backImageRef,
            externalPrintingRef: printing.externalPrintingRef,
            layout: printing.layout ?? richMeta?.layout ?? null,
            imageUrl:
              richMeta?.imageUrl ??
              scryfallImage(printing.externalPrintingRef, "normal"),
          }),
          borderColor: parseBorderColor(printing.borderColor) ?? null,
          squareCorners: printing.squareCorners === true,
          faceUrl:
            richMeta?.imageUrl ??
            scryfallImage(printing.externalPrintingRef, "normal"),
          rarity: rarityOf(printing.rarity),
          type: cardMeta.typeLine ?? parsed?.typeLine ?? null,
          manaValue: cardMeta.manaValue ?? parsed?.manaValue ?? null,
          colors: cardMeta.colors ?? parsed?.colors ?? null,
          identity: cardMeta.colorIdentity ?? parsed?.colorIdentity ?? null,
          legality,
          ...(printing.isUniversesBeyond != null
            ? { isUniversesBeyond: printing.isUniversesBeyond }
            : {}),
        },
        targetUsd: terms.targetUsd,
        currentUsd:
          terms.printingId === activePrintingId ? activeCurrentUsd : null,
        bookSummary: bookMap.get(terms.id) ?? null,
        condition: terms.condition,
        deadline: utcDay(terms.deadline),
        closesAt: terms.tradingClosesAt,
        state: terms.state,
        accepting: terms.acceptingOrders,
        outcome: terms.outcome,
        evidence: null,
        voidReason: null,
        mine:
          own.length > 0 || positionsComplete
            ? betFromPositions(own)
            : { kind: "unknown" },
        authored: false,
      };
    },
    [
      labels.pages,
      metadataIndex,
      positionList,
      positionsComplete,
      bookMap,
      activePrintingId,
      activeCurrentUsd,
    ],
  );
  const explore = useMemo(
    () =>
      marketList.flatMap((terms) => {
        const prediction = toPrediction(terms);
        return prediction ? [prediction] : [];
      }),
    [marketList, toPrediction],
  );
  const bets = useMemo(
    () =>
      allTerms.flatMap((terms) => {
        const prediction = toPrediction(terms);
        return prediction &&
          prediction.mine.kind !== "none" &&
          prediction.mine.kind !== "unknown"
          ? [prediction]
          : [];
      }),
    [allTerms, toPrediction],
  );
  const openOrders = useMemo<OpenPredictionOrder[]>(() => {
    const byMarket = new Map<string, Prediction>();
    for (const terms of allTerms) {
      const prediction = toPrediction(terms);
      if (prediction) byMarket.set(terms.id, prediction);
    }
    const result: OpenPredictionOrder[] = [];
    for (const order of openOrderList) {
      const prediction = byMarket.get(order.marketId);
      if (!prediction) continue;
      const remaining = BigInt(order.quantity) - BigInt(order.filledQuantity);
      const reserved = BigInt(order.unfilledReservation);
      const limitCost = Number(order.limitCost);
      const remainingQuantity = exact(remaining);
      const reservedCoins = exact(reserved);
      if (
        remainingQuantity === null ||
        remainingQuantity <= 0 ||
        reservedCoins === null ||
        !Number.isSafeInteger(limitCost)
      ) {
        continue;
      }
      result.push({
        id: order.id,
        prediction,
        side: order.side,
        limitCost,
        remainingQuantity,
        reservedCoins,
      });
    }
    return result;
  }, [allTerms, toPrediction, openOrderList]);

  // Card search and the chosen printing's price source.
  const [cardQuery, setCardQuery] = useState<string | null>(null);
  const debouncedCardQuery = useDebouncedValue(cardQuery, 220);
  const search = useCardSearch(debouncedCardQuery);
  const [pricePrinting, setPricePrinting] = useState<string | null>(null);
  const priceRead = usePriceCheck(pricePrinting);
  const searchCards = useCallback(
    (query: string | null) => setCardQuery(query),
    [],
  );
  const checkPrice = useCallback(
    (printingId: string | null) => setPricePrinting(printingId),
    [],
  );

  // One publication at a time, journaled under its printing.
  const [publishTarget, setPublishTarget] = useState<{
    draft: PredictionDraft;
    started: boolean;
  } | null>(null);
  const [publishPending, setPublishPending] = useState(false);
  const [commandFailure, setCommandFailure] = useState<string | null>(null);
  const [completed, setCompleted] = useState<Completed | null>(null);
  const [isFailureDismissed, setIsFailureDismissed] = useState(false);
  const { journal, run } = usePredictionCommand(
    publishTarget
      ? {
          kind: "publish_market",
          targetId: publishTarget.draft.card.printingId,
        }
      : null,
  );
  const settle = useCallback((result: PredictionJournal | null) => {
    setPublishPending(false);
    setPublishTarget(null);
    if (result?.state === "accepted") {
      setCompleted({ kind: "created", predictionId: result.ack.resourceId });
      return;
    }
    setCommandFailure(CREATE_FAILED);
  }, []);
  const probeId = priceRead.data?.probeId ?? null;
  useEffect(() => {
    if (!publishTarget || publishTarget.started) return;
    const { draft } = publishTarget;
    // Each press starts once; the journal answers it.
    setPublishTarget({ draft, started: true });
    if (journal.status === "unavailable") return settle(null);
    const prior = journal.status === "saved" ? journal.value : null;
    // An earlier attempt whose answer never came is settled first, unchanged.
    if (prior?.state === "unresolved") {
      run.mutate(
        { type: "recover", expected: prior },
        { onSuccess: settle, onError: () => settle(null) },
      );
      return;
    }
    if (!probeId || pricePrinting !== draft.card.printingId)
      return settle(null);
    run.mutate(
      {
        type: "submit",
        expected: prior,
        draft: {
          kind: "publish_market",
          command: {
            requestId: crypto.randomUUID(),
            printingId: draft.card.printingId,
            probeId,
            targetUsd: canonicalTarget(draft.targetUsd),
            condition: draft.condition,
            ...publicationTimes(draft.deadline, draft.schedule),
          },
        },
      },
      { onSuccess: settle, onError: () => settle(null) },
    );
  }, [publishTarget, journal, run, settle, probeId, pricePrinting]);

  const queries = useQueryClient();
  const [betPending, setBetPending] = useState(false);

  // Live orderbook depth for the active prediction inspector so quotes & odds reflect real resting orders.
  const activeBook = useQuery({
    queryKey: [
      "predictions",
      owner?.accountId,
      services?.api.origin,
      "book",
      betTarget?.predictionId ?? null,
    ],
    enabled: Boolean(owner && services && betTarget?.predictionId),
    staleTime: 10_000,
    retry: READ_ATTEMPTS - 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !betTarget) return [];
      const res = await services.api.predictionMarket(
        await ownerBearer(services, owner),
        owner.accountId,
        betTarget.predictionId,
        signal,
      );
        if (res.status === "error") throw new Error(LOAD_FAILED);
        return res.status === "success" ? res.data.market.book : [];
    },
  });

  const quoteFor = useCallback(
    (
      predictionId: string | null,
      amount: number | null,
      limitCostCoins?: number | null,
    ) => {
      if (!predictionId || amount === null || amount <= 0) {
        setBetTarget(null);
      } else {
        setBetTarget({
          predictionId,
          amount,
          limitCostCoins: limitCostCoins ?? null,
        });
      }
    },
    [],
  );

  const quote: ReadyPredictions["quote"] = useMemo(() => {
    if (!betTarget) return null;
    const market = allTerms.find((m) => m.id === betTarget.predictionId);
    if (!market || !market.acceptingOrders) {
      return {
        predictionId: betTarget.predictionId,
        amount: betTarget.amount,
        limitCostCoins: betTarget.limitCostCoins ?? null,
        book: null,
        yes: { kind: "unavailable" },
        no: { kind: "unavailable" },
      };
    }
    if (activeBook.isPending) {
      return {
        predictionId: betTarget.predictionId,
        amount: betTarget.amount,
        limitCostCoins: betTarget.limitCostCoins ?? null,
        book: null,
        yes: { kind: "checking" },
        no: { kind: "checking" },
      };
    }
    const book = activeBook.data ?? [];
    const summary = summarizePredictionBook(book);
    const customLimit =
      betTarget.limitCostCoins != null ? betTarget.limitCostCoins : undefined;
    const yesQuote = quotePredictionBetFromBook(
      book,
      "yes",
      betTarget.amount,
      customLimit,
    );
    const noQuote = quotePredictionBetFromBook(
      book,
      "no",
      betTarget.amount,
      customLimit,
    );
    const revision = `${betTarget.predictionId}:${betTarget.amount}:${yesQuote.contracts}@${yesQuote.limitCostCoins}:${noQuote.contracts}@${noQuote.limitCostCoins}`;
    return {
      predictionId: betTarget.predictionId,
      amount: betTarget.amount,
      limitCostCoins: betTarget.limitCostCoins ?? null,
      book: summary,
      yes:
        yesQuote.contracts > 0
          ? {
              kind: "ready",
              win: yesQuote.win,
              revision,
              limitCostCoins: yesQuote.limitCostCoins,
              matchedContracts: yesQuote.matchedContracts,
            }
          : { kind: "unavailable" },
      no:
        noQuote.contracts > 0
          ? {
              kind: "ready",
              win: noQuote.win,
              revision,
              limitCostCoins: noQuote.limitCostCoins,
              matchedContracts: noQuote.matchedContracts,
            }
          : { kind: "unavailable" },
    };
  }, [betTarget, allTerms, activeBook.isPending, activeBook.data]);

  const placeBet = useCallback(
    async (
      predictionId: string,
      side: "yes" | "no",
      amount: number,
      limitCostCoins?: number | null,
    ) => {
      if (!owner || !services || betPending) return;
      setBetPending(true);
      setCommandFailure(null);
      try {
        const bearer = await ownerBearer(services, owner);
        const book = activeBook.data ?? [];
        const sideQuote = quotePredictionBetFromBook(
          book,
          side,
          amount,
          limitCostCoins ?? undefined,
        );
        if (sideQuote.contracts <= 0) {
          setCommandFailure("Couldn’t place bet.");
          return;
        }
        const res = await services.api.predictionBet(bearer, predictionId, {
          requestId: crypto.randomUUID(),
          side,
          limitCostCoins: sideQuote.limitCostCoins,
          quantity: sideQuote.contracts,
        });
        if (res.status === "success") {
          setCompleted({ kind: "bet" });
          await Promise.all([
            queries.invalidateQueries({
              queryKey: ["predictions", owner.accountId],
            }),
            queries.invalidateQueries({
              queryKey: ["account-summary", owner.accountId],
            }),
          ]);
        } else {
          const message =
            res.status === "fail"
              ? friendlyFailMessage(res.data, "Couldn’t place bet.")
              : friendlyErrorMessage(res.message, "Couldn’t place bet.");
          setCommandFailure(message);
        }
      } catch {
        setCommandFailure("Couldn’t connect. Check your connection and try again.");
      } finally {
        setBetPending(false);
      }
    },
    [owner, services, betPending, queries, activeBook.data],
  );

  if (gap) return { status: gap };
  if (markets.isPending || labels.isPending) return { status: "loading" };
  const exploreFailed = markets.isError && !markets.data;
  const anyFailed =
    markets.isError || positions.isError || details.isError || labels.isError;
  const balance = Number(summary.data?.wallet.available);
  const price: PriceCheck | null = pricePrinting
    ? priceRead.data
      ? priceRead.data.state === "ready"
        ? {
            printingId: pricePrinting,
            state: "ready",
            currentUsd: priceRead.data.currentUsd,
          }
        : { printingId: pricePrinting, state: priceRead.data.state }
      : priceRead.isError
        ? { printingId: pricePrinting, state: "failed" }
        : { printingId: pricePrinting, state: "checking" }
    : null;
  return {
    status: "ready",
    balance: Number.isSafeInteger(balance) ? balance : null,
    explore: {
      items: explore,
      state: exploreFailed
        ? "failed"
        : labels.isPending && explore.length === 0
          ? "loading"
          : "ready",
      isAppending: markets.isFetchingNextPage,
      hasMore: !!markets.hasNextPage,
      loadMore: () => {
        if (markets.hasNextPage && !markets.isFetchingNextPage)
          void markets.fetchNextPage();
      },
    },
    mine: {
      bets: {
        items: bets,
        state:
          positions.isError && !positions.data
            ? "failed"
            : positionsComplete
              ? "ready"
              : "loading",
      },
    },
    openOrders,
    cancelOrder: async (orderId) => {
      if (!owner || !services) {
        return { ok: false, message: "Sign in to cancel orders." };
      }
      try {
        const res = await services.api.predictionCommand(
          await ownerBearer(services, owner),
          {
            kind: "cancel_order",
            command: { orderId, requestId: crypto.randomUUID() },
          },
        );
        if (res.status === "success") {
          await Promise.all([
            queries.invalidateQueries({
              queryKey: ["predictions", owner.accountId],
            }),
            queries.invalidateQueries({ queryKey: ["account-summary"] }),
            queries.invalidateQueries({ queryKey: ["economy-inventory"] }),
          ]);
          return { ok: true };
        }
        return { ok: false, message: "Couldn’t cancel prediction order." };
      } catch {
        return { ok: false, message: "Couldn’t cancel prediction order." };
      }
    },
    failure:
      anyFailed && !isFailureDismissed
        ? exploreFailed
          ? LOAD_FAILED
          : UPDATE_FAILED
        : null,
    dismissFailure: () => setIsFailureDismissed(true),
    quoteFor,
    quote,
    betBlock: owner?.state === "active" ? null : "account",
    placeBet: (predictionId, side, amount, _revision, limitCostCoins) => {
      void placeBet(predictionId, side, amount, limitCostCoins);
    },
    betPending,
    searchCards,
    cards: {
      items: search.items,
      state:
        cardQuery === null
          ? "idle"
          : search.cards.isError
            ? "failed"
            : search.cards.isPending && search.items.length === 0
              ? "loading"
              : "ready",
      isAppending: search.cards.isFetchingNextPage,
      hasMore: !!search.cards.hasNextPage,
      loadMore: () => {
        if (search.cards.hasNextPage && !search.cards.isFetchingNextPage)
          void search.cards.fetchNextPage();
      },
    },
    checkPrice,
    price,
    publish: (draft) => {
      if (publishPending) return;
      setCommandFailure(null);
      setPublishPending(true);
      setPublishTarget({ draft, started: false });
    },
    publishPending,
    commandFailure,
    dismissCommandFailure: () => setCommandFailure(null),
    completed,
    dismissCompleted: () => setCompleted(null),
  };
}
