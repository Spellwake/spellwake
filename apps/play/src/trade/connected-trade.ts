import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  identifierSchema,
  type TradeSession,
} from "@spellwake/application-contracts";
import { usePublicPlayerIdentity } from "../account/player-portrait";
import { useAccount } from "../auth/AccountProvider";
import { usePageLabels } from "../collection/connected-cards";
import { useWholeInventory } from "../collection/connected-inventory";
import { ownerBearer, useAccountSummary } from "../data/account";
import { usePackProducts } from "../data/economy-queries";
import { scryfallImage } from "../data/scryfall-images";
import {
  formatPrintingTreatment,
  parseBorderColor,
  resolveBackFaceUrl,
  type CardBorderColor,
} from "../cosmetics/card-foils";
import {
  capQuantity,
  COINS_ID,
  inTrayOrder,
  type OfferLine,
  type Readiness,
  type TradeAsset,
  type TradeHolding,
  type TradePending,
  type TradeSource,
  type TradeStage,
} from "./trade-sources";

import { latestTrade } from "./session-order";

const POLL_MS = 2000;
const COIN_ASSET: TradeAsset = {
  id: COINS_ID,
  kind: "coin",
  name: "Coins",
  detail: null,
  artUrl: null,
  setName: null,
};

function readinessOf(ready: boolean, confirmed: boolean): Readiness {
  if (confirmed) return "confirmed";
  if (ready) return "ready";
  return "editing";
}

type ResolvedPrintingMeta = {
  name: string;
  setCode: string | null;
  setName: string;
  finish: string;
  layout: string | null;
  typeLine: string | null;
  backUrl: string | null;
  collectorNumber: string | null;
  promoTypes: readonly string[] | null;
  borderColor: CardBorderColor | null;
  squareCorners: boolean;
  externalPrintingRef: string;
};

type ResolvedPackMeta = {
  name: string;
  setCode?: string | null | undefined;
  setName: string;
};

function assetFromSessionItem(
  item: TradeSession["initiatorItems"][number],
  knownHoldings: ReadonlyMap<string, TradeHolding>,
  resolvedPrintings: ReadonlyMap<string, ResolvedPrintingMeta>,
  packNames: ReadonlyMap<string, ResolvedPackMeta>,
): OfferLine {
  const existing = knownHoldings.get(item.assetId);
  if (existing) {
    return {
      id: existing.id,
      kind: existing.kind,
      name: existing.name,
      detail: existing.detail,
      artUrl: existing.artUrl,
      faceUrl: existing.faceUrl ?? null,
      setCode: existing.setCode ?? null,
      finish: existing.finish ?? null,
      layout: existing.layout ?? null,
      typeLine: existing.typeLine ?? null,
      backUrl: existing.backUrl ?? null,
      collectorNumber: existing.collectorNumber ?? null,
      promoTypes: existing.promoTypes ?? null,
      borderColor: existing.borderColor ?? null,
      squareCorners: existing.squareCorners === true,
      serialNumber: existing.serialNumber ?? null,
      setName: existing.setName,
      quantity: Number(item.quantity) || 0,
    };
  }
  const raw = item.asset;
  const kindRaw = typeof raw["kind"] === "string" ? raw["kind"] : "card";
  const kind =
    kindRaw === "pack" || kindRaw === "sealed_product" ? "pack" : "card";
  if (kind === "pack") {
    const recipeId =
      typeof raw["recipeId"] === "string" ? raw["recipeId"] : null;
    const product = recipeId ? packNames.get(recipeId) : undefined;
    const sealedTitle =
      typeof raw["title"] === "string" && raw["title"].trim()
        ? raw["title"].trim()
        : null;
    const setCode =
      product?.setCode ??
      (typeof raw["setCode"] === "string" ? raw["setCode"] : null);
    return {
      id: item.assetId,
      kind: "pack",
      name:
        sealedTitle ??
        product?.name ??
        (typeof raw["name"] === "string" && raw["name"].trim()
          ? raw["name"]
          : "Booster pack"),
      detail: product?.setName ?? setCode ?? null,
      artUrl: null,
      setCode,
      setName:
        product?.setName ??
        (typeof raw["setName"] === "string" ? raw["setName"] : setCode),
      quantity: Number(item.quantity) || 0,
    };
  }
  const printingId =
    typeof raw["printingId"] === "string" ? raw["printingId"] : null;
  const resolved = printingId ? resolvedPrintings.get(printingId) : undefined;
  const name =
    resolved?.name ??
    (typeof raw["name"] === "string" && raw["name"].trim()
      ? raw["name"]
      : "Card");
  const setCode =
    resolved?.setCode ??
    (typeof raw["setCode"] === "string" ? raw["setCode"].toUpperCase() : null);
  const finish =
    resolved?.finish === "foil"
      ? "Foil"
      : typeof raw["finish"] === "string"
        ? raw["finish"]
        : null;
  const extRef =
    resolved?.externalPrintingRef ??
    (typeof raw["externalPrintingRef"] === "string"
      ? raw["externalPrintingRef"]
      : null);
  return {
    id: item.assetId,
    kind: "card",
    name,
    detail: [setCode, finish].filter(Boolean).join(" · ") || null,
    artUrl: extRef ? scryfallImage(extRef, "art_crop") : null,
    faceUrl: extRef ? scryfallImage(extRef, "normal") : null,
    setCode,
    finish: resolved?.finish ?? (typeof raw["finish"] === "string" ? raw["finish"] : "nonfoil"),
    layout: resolved?.layout ?? (typeof raw["layout"] === "string" ? raw["layout"] : null),
    typeLine: resolved?.typeLine ?? (typeof raw["typeLine"] === "string" ? raw["typeLine"] : null),
    backUrl: resolved?.backUrl ?? null,
    collectorNumber: resolved?.collectorNumber ?? null,
    promoTypes: resolved?.promoTypes ?? null,
    borderColor: resolved?.borderColor ?? null,
    squareCorners: resolved?.squareCorners === true,
    serialNumber: typeof raw["serialNumber"] === "string" ? raw["serialNumber"] : null,
    setName:
      resolved?.setName ??
      (typeof raw["setName"] === "string" ? raw["setName"] : null),
    quantity: Number(item.quantity) || 0,
  };
}

function linesFromSide(
  items: TradeSession["initiatorItems"],
  coinsRaw: string,
  holdingsMap: ReadonlyMap<string, TradeHolding>,
  resolvedPrintings: ReadonlyMap<string, ResolvedPrintingMeta>,
  packNames: ReadonlyMap<string, ResolvedPackMeta>,
): OfferLine[] {
  const lines = items
    .map((item) =>
      assetFromSessionItem(item, holdingsMap, resolvedPrintings, packNames),
    )
    .filter((line) => line.quantity > 0);
  const coins = Number(coinsRaw) || 0;
  if (coins > 0) {
    lines.push({ ...COIN_ASSET, quantity: coins });
  }
  return inTrayOrder(lines);
}

/**
 * Bilateral live trade room backed by `/v1/trades/sessions/*`.
 * Finds or opens an active session with `partnerId`, polls every 2 seconds
 * while active, synchronizes offer edits, readiness, confirmation, and
 * cancellation against the session revision.
 */
export function useConnectedTrade(partnerId: string): TradeSource {
  const { state, services } = useAccount();
  const queries = useQueryClient();
  const summary = useAccountSummary();
  const inventory = useWholeInventory();
  const isValidPartner = identifierSchema.safeParse(partnerId).success;
  const owner = useMemo(
    () =>
      state.status === "ready" && state.session.accountId
        ? { ...state.session, accountId: state.session.accountId }
        : null,
    [state],
  );

  const [sessionId, setSessionId] = useState<string | null>(null);
  const [session, storeSession] = useState<TradeSession | null>(null);
  const sessionRef = useRef<TradeSession | null>(null);
  const setSession = useCallback((incoming: TradeSession) => {
    const next = latestTrade(sessionRef.current, incoming);
    sessionRef.current = next;
    storeSession(next);
  }, []);
  const offerQueueRef = useRef<Promise<void>>(Promise.resolve());
  const [initState, setInitState] = useState<"idle" | "loading" | "failed">(
    "idle",
  );
  const [pending, setPending] = useState<TradePending>(null);
  const [unconfirmed, setUnconfirmed] = useState<boolean>(false);
  const [isChecking, setIsChecking] = useState<boolean>(false);
  const [notice, setNotice] = useState<string | null>(null);

  // Locate an existing active session with this partner, or create one.
  useEffect(() => {
    if (!owner || !services || !isValidPartner || sessionId) return;
    setInitState("loading");
    let cancelled = false;
    (async () => {
      try {
        const bearer = await ownerBearer(services, owner);
        const findExisting = async () => {
          const existing = await services.api.tradeSessions(bearer, {
            state: "active",
            limit: 50,
          });
          if (existing.status !== "success")
            throw new Error("Couldn’t check current trades.");
          return existing.data.items.find(
            (s) =>
              (s.initiator.id === owner.accountId &&
                s.counterparty.id === partnerId) ||
              (s.counterparty.id === owner.accountId &&
                s.initiator.id === partnerId),
          );
        };
        let match = await findExisting();
        if (cancelled) return;
        if (!match) {
          const created = await services.api.createTradeSession(
            bearer,
            partnerId,
            crypto.randomUUID(),
          );
          if (cancelled) return;
          // A concurrent open or a lost create response may already have seated both players.
          match =
            created.status === "success"
              ? created.data.session
              : await findExisting();
        }
        if (cancelled) return;
        if (match) {
          setSessionId(match.id);
          setSession(match);
          setInitState("idle");
        } else {
          setInitState("failed");
        }
      } catch {
        if (!cancelled) setInitState("failed");
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [owner, services, isValidPartner, partnerId, sessionId]);

  // Poll the active session every 2s for counterparty updates.
  const detailQuery = useQuery({
    queryKey: ["trade-session", owner?.accountId, sessionId],
    enabled: !!owner && !!services && !!sessionId,
    refetchInterval: session?.state === "active" ? POLL_MS : false,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !sessionId) return null;
      const res = await services.api.tradeSessionDetail(
        await ownerBearer(services, owner),
        sessionId,
        signal,
      );
      if (res.status !== "success") throw new Error("Trade unavailable.");
      return res.data.session;
    },
  });

  useEffect(() => {
    if (detailQuery.data) {
      setSession(detailQuery.data);
      if (detailQuery.data.state !== "active") setUnconfirmed(false);
    }
  }, [detailQuery.data]);

  // Resolve inventory labels, pack product names, and partner portrait.
  const products = usePackProducts(Boolean(owner && services));
  const {
    hasNextPage: hasMoreProducts,
    isFetchingNextPage: isFetchingProducts,
    isError: productsError,
    fetchNextPage: fetchMoreProducts,
  } = products;
  useEffect(() => {
    if (hasMoreProducts && !isFetchingProducts && !productsError) {
      void fetchMoreProducts();
    }
  }, [hasMoreProducts, isFetchingProducts, productsError, fetchMoreProducts]);
  const partnerIdentity = usePublicPlayerIdentity(
    isValidPartner ? partnerId : null,
  );
  const packNames = useMemo(
    () =>
      new Map(
        (products.data?.pages ?? []).flatMap((page) =>
          page.items.map((product) => [product.id, product] as const),
        ),
      ),
    [products.data],
  );
  const printingPages = useMemo(() => {
    const ownedPages = inventory.pages.map((items) =>
      items.flatMap((item) =>
        item.asset.kind === "card" ? [item.asset.printingId] : [],
      ),
    );
    const seen = new Set(ownedPages.flat());
    const sessionPrintings: string[] = [];
    for (const item of [
      ...(session?.initiatorItems ?? []),
      ...(session?.counterpartyItems ?? []),
    ]) {
      const pid = item.asset["printingId"];
      if (typeof pid === "string" && !seen.has(pid)) {
        seen.add(pid);
        sessionPrintings.push(pid);
      }
    }
    return sessionPrintings.length > 0
      ? [...ownedPages, sessionPrintings]
      : ownedPages;
  }, [inventory.pages, session?.initiatorItems, session?.counterpartyItems]);
  const labels = usePageLabels(printingPages);

  const { holdings, resolvedPrintings } = useMemo(() => {
    const cardNames = new Map<string, string>();
    const cardTypeLines = new Map<string, string>();
    const printings = new Map<
      string,
      {
        definitionId: string;
        setCode: string | null;
        setName: string;
        finish: string;
        layout: string | null;
        backUrl: string | null;
        collectorNumber: string | null;
        promoTypes: readonly string[] | null;
        borderColor: CardBorderColor | null;
        squareCorners: boolean;
        externalPrintingRef: string;
      }
    >();
    for (const page of labels.pages) {
      for (const card of page?.cards ?? []) {
        cardNames.set(card.id, card.name);
        if (card.typeLine) cardTypeLines.set(card.id, card.typeLine);
      }
      for (const p of page?.printings ?? []) {
        const isRawNonfoil = /^non-?foil$/i.test(p.finish.trim());
        const promoTypes =
          !isRawNonfoil && p.promoTypes && p.promoTypes.length > 0
            ? p.promoTypes
            : null;
        const faceUrl = scryfallImage(p.externalPrintingRef, "normal");
        printings.set(p.id, {
          definitionId: p.definitionId,
          setCode: p.set.code?.toUpperCase() ?? null,
          setName: p.set.name,
          finish: formatPrintingTreatment({
            finish: p.finish,
            promoTypes,
            frameEffects: p.frameEffects ?? null,
            borderColor: p.borderColor ?? null,
          }),
          layout: p.layout ?? null,
          backUrl: resolveBackFaceUrl({
            backImageRef: p.backImageRef,
            externalPrintingRef: p.externalPrintingRef,
            layout: p.layout,
            imageUrl: faceUrl,
          }),
          collectorNumber: p.collectorNumber,
          promoTypes,
          borderColor: parseBorderColor(p.borderColor) ?? null,
          squareCorners: p.squareCorners === true,
          externalPrintingRef: p.externalPrintingRef,
        });
      }
    }
    const resolved = new Map<string, ResolvedPrintingMeta>();
    for (const [id, p] of printings) {
      const name = cardNames.get(p.definitionId);
      if (name) {
        resolved.set(id, {
          name,
          setCode: p.setCode,
          setName: p.setName,
          finish: p.finish,
          layout: p.layout,
          typeLine: cardTypeLines.get(p.definitionId) ?? null,
          backUrl: p.backUrl,
          collectorNumber: p.collectorNumber,
          promoTypes: p.promoTypes,
          borderColor: p.borderColor,
          squareCorners: p.squareCorners,
          externalPrintingRef: p.externalPrintingRef,
        });
      }
    }
    const list: TradeHolding[] = [];
    for (const items of inventory.pages) {
      for (const item of items) {
        const owned = Number(item.available) || 0;
        if (owned <= 0) continue;
        if (item.asset.kind === "card") {
          const p = resolved.get(item.asset.printingId);
          if (!p) continue;
          list.push({
            id: item.assetId,
            kind: "card",
            name: p.name,
            detail:
              [p.setCode, p.finish === "foil" ? "Foil" : null]
                .filter(Boolean)
                .join(" · ") || null,
            artUrl: scryfallImage(p.externalPrintingRef, "art_crop"),
            faceUrl: scryfallImage(p.externalPrintingRef, "normal"),
            setCode: p.setCode,
            finish: p.finish,
            layout: p.layout,
            typeLine: p.typeLine,
            backUrl: p.backUrl,
            collectorNumber: p.collectorNumber,
            promoTypes: p.promoTypes,
            borderColor: p.borderColor,
            squareCorners: p.squareCorners,
            serialNumber:
              "serialNumber" in item.asset && typeof item.asset.serialNumber === "string"
                ? item.asset.serialNumber
                : null,
            setName: p.setName,
            owned,
          });
        } else if (item.asset.kind === "pack") {
          const product = packNames.get(item.asset.recipeId);
          list.push({
            id: item.assetId,
            kind: "pack",
            name: product?.name ?? "Booster pack",
            detail: product?.setName ?? null,
            artUrl: null,
            faceUrl: null,
            setCode: product?.setCode ?? null,
            finish: null,
            setName: product?.setName ?? null,
            owned,
          });
        } else if (item.asset.kind === "sealed_product") {
          const code = item.asset.setCode?.toUpperCase() ?? null;
          list.push({
            id: item.assetId,
            kind: "pack",
            name: item.asset.title ?? "Sealed product",
            detail: code,
            artUrl: null,
            faceUrl: null,
            setCode: code,
            finish: null,
            setName: code,
            owned,
          });
        }
      }
    }
    const coins = Number(summary.data?.wallet.available);
    if (Number.isSafeInteger(coins) && coins > 0) {
      list.push({ ...COIN_ASSET, owned: coins });
    }
    return { holdings: list, resolvedPrintings: resolved };
  }, [inventory.pages, labels.pages, packNames, summary.data?.wallet.available]);

  const holdingsMap = useMemo(
    () => new Map(holdings.map((h) => [h.id, h] as const)),
    [holdings],
  );

  const isInitiator =
    session && owner ? session.initiator.id === owner.accountId : true;

  const ownLines = useMemo(
    () =>
      session
        ? linesFromSide(
            isInitiator ? session.initiatorItems : session.counterpartyItems,
            isInitiator ? session.initiatorCoins : session.counterpartyCoins,
            holdingsMap,
            resolvedPrintings,
            packNames,
          )
        : [],
    [session, isInitiator, holdingsMap, resolvedPrintings, packNames],
  );

  const otherLines = useMemo(
    () =>
      session
        ? linesFromSide(
            isInitiator ? session.counterpartyItems : session.initiatorItems,
            isInitiator ? session.counterpartyCoins : session.initiatorCoins,
            holdingsMap,
            resolvedPrintings,
            packNames,
          )
        : [],
    [session, isInitiator, holdingsMap, resolvedPrintings, packNames],
  );

  const applyOfferMutation = useCallback(
    (
      computeNext: (
        currentSession: TradeSession,
      ) => { coins: number; items: { assetId: string; quantity: number }[] },
    ) => {
      if (!owner || !services) return;
      offerQueueRef.current = offerQueueRef.current
        .catch(() => {})
        .then(async () => {
          let active = sessionRef.current;
          if (!active || active.state !== "active") return;
          const sendOnce = async (target: TradeSession) => {
            const payload = computeNext(target);
            const bearer = await ownerBearer(services, owner);
            return services.api.updateTradeSessionOffer(bearer, target.id, {
              expectedRevision: Number(target.revision),
              coins: payload.coins,
              items: payload.items,
            });
          };
          try {
            let res = await sendOnce(active);
            // Reapplying an increment after a lost acknowledgment can add the item twice.
            if (res.status === "fail" && res.data.revision === "conflict") {
              const fresh = await detailQuery.refetch();
              if (fresh.isSuccess && fresh.data && fresh.data.state === "active") {
                setSession(fresh.data);
                active = fresh.data;
                res = await sendOnce(active);
              }
            }
            if (res.status === "success") {
              setSession(res.data.session);
              setNotice(null);
            } else {
              setNotice(res.status === "error" ? "Offer unconfirmed. Check the updated trade before adding again." : "Couldn’t update offer.");
              void detailQuery.refetch();
            }
          } catch {
            setNotice("Couldn’t reach the server.");
          }
        });
    },
    [owner, services, detailQuery],
  );

  const setQuantity = useCallback(
    (assetId: string, quantity: number) => {
      const held = holdingsMap.get(assetId);
      const capped = held
        ? capQuantity(quantity, held.owned)
        : Math.max(0, Math.floor(quantity));
      applyOfferMutation((currentSession) => {
        const mineIsInitiator =
          owner ? currentSession.initiator.id === owner.accountId : true;
        const currentCoins = Number(
          mineIsInitiator
            ? currentSession.initiatorCoins
            : currentSession.counterpartyCoins,
        ) || 0;
        const currentItems = (
          mineIsInitiator
            ? currentSession.initiatorItems
            : currentSession.counterpartyItems
        )
          .map((item) => ({
            assetId: item.assetId,
            quantity: Number(item.quantity) || 0,
          }))
          .filter((item) => item.quantity > 0);

        if (assetId === COINS_ID) {
          return { coins: capped, items: currentItems };
        }
        const exists = currentItems.some((item) => item.assetId === assetId);
        const nextItems = exists
          ? currentItems
              .map((item) =>
                item.assetId === assetId ? { ...item, quantity: capped } : item,
              )
              .filter((item) => item.quantity > 0)
          : capped > 0
            ? [...currentItems, { assetId, quantity: capped }]
            : currentItems;
        return { coins: currentCoins, items: nextItems };
      });
    },
    [holdingsMap, owner, applyOfferMutation],
  );

  const add = useCallback(
    (assetId: string) => {
      const held = holdingsMap.get(assetId);
      applyOfferMutation((currentSession) => {
        const mineIsInitiator =
          owner ? currentSession.initiator.id === owner.accountId : true;
        const currentCoins = Number(
          mineIsInitiator
            ? currentSession.initiatorCoins
            : currentSession.counterpartyCoins,
        ) || 0;
        const currentItems = (
          mineIsInitiator
            ? currentSession.initiatorItems
            : currentSession.counterpartyItems
        )
          .map((item) => ({
            assetId: item.assetId,
            quantity: Number(item.quantity) || 0,
          }))
          .filter((item) => item.quantity > 0);

        if (assetId === COINS_ID) {
          const nextCoins = held
            ? capQuantity(currentCoins + 1, held.owned)
            : currentCoins + 1;
          return { coins: nextCoins, items: currentItems };
        }
        const existing = currentItems.find((item) => item.assetId === assetId);
        const nextQty = (existing?.quantity ?? 0) + 1;
        const capped = held ? capQuantity(nextQty, held.owned) : nextQty;
        const nextItems = existing
          ? currentItems.map((item) =>
              item.assetId === assetId ? { ...item, quantity: capped } : item,
            )
          : capped > 0
            ? [...currentItems, { assetId, quantity: capped }]
            : currentItems;
        return { coins: currentCoins, items: nextItems };
      });
    },
    [holdingsMap, owner, applyOfferMutation],
  );

  const setReadyFlag = useCallback(
    async (ready: boolean, kind: "ready" | "edit") => {
      if (!owner || !services || !session || pending) return;
      setPending(kind);
      const offerFingerprint = (s: TradeSession) =>
        JSON.stringify({
          ic: s.initiatorCoins,
          cc: s.counterpartyCoins,
          ii: s.initiatorItems.map((i) => [i.assetId, i.quantity]),
          ci: s.counterpartyItems.map((i) => [i.assetId, i.quantity]),
        });
      try {
        const bearer = await ownerBearer(services, owner);
        let res = await services.api.setTradeSessionReady(
          bearer,
          session.id,
          Number(session.revision),
          ready,
        );
        const isRevisionConflict =
          res.status === "fail" &&
          typeof res.data === "object" &&
          res.data !== null &&
          "revision" in res.data &&
          res.data.revision === "conflict";
        if (isRevisionConflict) {
          const fresh = await services.api.tradeSessionDetail(
            bearer,
            session.id,
          );
          if (fresh.status === "success" && fresh.data.session.state === "active") {
            const latest = fresh.data.session;
            setSession(latest);
            // If only readiness changed (e.g., both players clicked Ready within the
            // same poll window) and offers are identical, safely retry once.
            if (!ready || offerFingerprint(latest) === offerFingerprint(session)) {
              res = await services.api.setTradeSessionReady(
                bearer,
                latest.id,
                Number(latest.revision),
                ready,
              );
            } else {
              setNotice("Offers changed — review before readying.");
              return;
            }
          }
        }
        if (res.status === "success") {
          setSession(res.data.session);
          setNotice(null);
        } else {
          const isUneven =
            res.status === "fail" &&
            typeof res.data === "object" &&
            res.data !== null &&
            "value" in res.data &&
            res.data.value === "uneven_trade";
          setNotice(
            isUneven
              ? "Uneven trade — balance offers before readying."
              : ready
                ? "Couldn’t mark ready. Check your items."
                : "Couldn’t unready right now.",
          );
          void detailQuery.refetch();
        }
      } catch {
        setNotice("Couldn’t reach the server.");
      } finally {
        setPending(null);
      }
    },
    [owner, services, session, pending, detailQuery],
  );

  const settleInFlightRef = useRef(false);
  const [countdownRetryAt, setCountdownRetryAt] = useState<number | null>(null);
  const trade = useCallback(async () => {
    if (!owner || !services || !session || settleInFlightRef.current) return;
    settleInFlightRef.current = true;
    setPending("trade");
    try {
      const bearer = await ownerBearer(services, owner);
      const res = await services.api.confirmTradeSession(
        bearer,
        session.id,
        Number(session.revision),
      );
      if (res.status === "success") {
        setCountdownRetryAt(null);
        setSession(res.data.session);
        setNotice(null);
        if (res.data.session.state === "completed") {
          await Promise.all([
            queries.invalidateQueries({
              queryKey: ["account-summary", owner.accountId],
            }),
            queries.invalidateQueries({
              queryKey: ["economy-inventory", owner.accountId],
            }),
          ]);
        }
      } else if (res.status === "fail") {
        const stillCounting =
          typeof res.data === "object" &&
          res.data !== null &&
          "countdown" in res.data &&
          res.data.countdown === "in_progress";
        if (stillCounting) {
          // Wait cleanly before retrying so minor client/server clock skew does not spam 409s.
          setCountdownRetryAt(Date.now() + 750);
        } else {
          setCountdownRetryAt(null);
          setNotice("Trade terms changed. Review and try again.");
        }
        void detailQuery.refetch();
      } else {
        setUnconfirmed(true);
      }
    } catch {
      setUnconfirmed(true);
    } finally {
      settleInFlightRef.current = false;
      setPending(null);
    }
  }, [owner, services, session, queries, detailQuery]);

  // Automatically settle when the 5-second server countdown reaches zero.
  const tradeRef = useRef(trade);
  tradeRef.current = trade;
  const countdownEndsAt = session?.countdownEndsAt ?? null;
  const bothReady =
    session?.state === "active" &&
    session.initiatorReady &&
    session.counterpartyReady;
  useEffect(() => {
    if (!bothReady || !countdownEndsAt || unconfirmed) {
      setCountdownRetryAt(null);
      return;
    }
    const endMs = Date.parse(countdownEndsAt);
    if (!Number.isFinite(endMs)) return;
    const targetMs = Math.max(endMs + 250, countdownRetryAt ?? 0);
    const delayMs = Math.max(0, targetMs - Date.now());
    const timer = window.setTimeout(() => {
      void tradeRef.current();
    }, delayMs);
    return () => window.clearTimeout(timer);
  }, [bothReady, countdownEndsAt, unconfirmed, session?.revision, countdownRetryAt]);

  const cancel = useCallback(async () => {
    if (!owner || !services || !session || pending) return;
    setPending("cancel");
    try {
      const bearer = await ownerBearer(services, owner);
      const res = await services.api.cancelTradeSession(bearer, session.id);
      if (res.status === "success") {
        setSession(res.data.session);
        setNotice(null);
      } else {
        setNotice("Couldn’t cancel trade.");
      }
    } catch {
      setNotice("Couldn’t reach the server.");
    } finally {
      setPending(null);
    }
  }, [owner, services, session, pending]);

  const checkStatus = useCallback(async () => {
    setIsChecking(true);
    try {
      const fresh = await detailQuery.refetch();
      if (fresh.data) {
        setSession(fresh.data);
        setUnconfirmed(false);
      }
    } finally {
      setIsChecking(false);
    }
  }, [detailQuery]);

  if (state.status === "signed_out") return { status: "signed-out" };
  if (state.status !== "ready") return { status: "loading" };
  if (state.session.state === "needs_registration")
    return { status: "unregistered" };
  if (!isValidPartner || initState === "failed")
    return { status: "unavailable" };
  if (!session) return { status: "loading" };

  const partner = isInitiator ? session.counterparty : session.initiator;
  const ownStatus = readinessOf(
    isInitiator ? session.initiatorReady : session.counterpartyReady,
    isInitiator ? session.initiatorConfirmed : session.counterpartyConfirmed,
  );
  const otherStatus = readinessOf(
    isInitiator ? session.counterpartyReady : session.initiatorReady,
    isInitiator ? session.counterpartyConfirmed : session.initiatorConfirmed,
  );

  const stage: TradeStage =
    session.state === "completed"
      ? { kind: "complete", gave: ownLines, received: otherLines }
      : session.state === "canceled"
        ? { kind: "closed", reason: "canceled" }
        : unconfirmed
          ? { kind: "unconfirmed", isChecking }
          : { kind: "open" };

  return {
    status: "ready",
    partner: {
      id: partner.id,
      name: partner.username,
      portrait: partnerIdentity.portrait,
      sealId: partnerIdentity.sealId,
    },
    own: { status: ownStatus, lines: ownLines },
    other: { status: otherStatus, lines: otherLines },
    countdownEndsAt: session.countdownEndsAt ?? null,
    expiresAt: session.expiresAt ?? null,
    unevenTrade: session.unevenTrade ?? false,
    unevenDirection: !session.unevenTrade
      ? null
      : session.unevenSide === "initiator"
        ? isInitiator
          ? "own_short"
          : "partner_short"
        : session.unevenSide === "counterparty"
          ? isInitiator
            ? "partner_short"
            : "own_short"
          : session.unevenSide === "both"
            ? "both"
            : null,
    holdings,
    holdingsState:
      inventory.isPending || labels.isPending
        ? "loading"
        : inventory.isExhausted && holdings.length === 0
          ? "failed"
          : "ready",
    stage,
    pending,
    notice,
    dismissNotice: () => setNotice(null),
    setQuantity,
    add,
    ready: () => void setReadyFlag(true, "ready"),
    editItems: () => void setReadyFlag(false, "edit"),
    trade: () => void trade(),
    cancel: () => void cancel(),
    checkStatus: () => void checkStatus(),
  };
}
