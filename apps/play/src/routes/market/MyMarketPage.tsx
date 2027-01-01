import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import { Link } from "react-router-dom";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import {
  CoinAmount,
  ConfirmationDialog,
  EmptyState,
  SelectMenu,
  TabBar,
} from "@spellwake/ui";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import {
  displayListingName,
  listingName,
  type BuyOrder,
  type Listing,
  type ListingsSource,
} from "../../market/listing-sources";
import {
  betStatus,
  phaseOf,
  questionOf,
  type OpenPredictionOrder,
  type PredictionsSource,
} from "../../market/prediction-sources";
import { resolveCardDisplayName } from "../../data/card-display-name";
import { useScryfallSets } from "../../data/scryfall-sets";
import { SetBadge } from "../../components/SetBadge";
import {
  CancelDialog,
  COIN,
  formatDisplayTreatment,
  ListingArt,
} from "./ListingDialogs";
import {
  shouldBlurContentWarningCard,
  useContentWarningRevision,
} from "../cards/card-preview-policy";
import * as m from "./market.css";
import * as s from "./my-market.css";

type TabId = "listings" | "orders" | "predictions";
type ListingStatus = "active" | "completed" | "cancelled";
type OrderStatus = "open" | "filled" | "cancelled";
type PredictionStatus = "open" | "resolved";

const LISTING_STATUS_OPTIONS: readonly {
  value: ListingStatus;
  label: string;
}[] = [
  { value: "active", label: "Active" },
  { value: "completed", label: "Completed" },
  { value: "cancelled", label: "Cancelled" },
];

const ORDER_STATUS_OPTIONS: readonly { value: OrderStatus; label: string }[] = [
  { value: "open", label: "Open" },
  { value: "filled", label: "Filled" },
  { value: "cancelled", label: "Cancelled" },
];

const PREDICTION_STATUS_OPTIONS: readonly {
  value: PredictionStatus;
  label: string;
}[] = [
  { value: "open", label: "Open" },
  { value: "resolved", label: "Resolved" },
];

const LISTING_EMPTY_TITLES: Record<ListingStatus, string> = {
  active: "No active listings",
  completed: "No completed listings",
  cancelled: "No cancelled listings",
};

const ORDER_EMPTY_TITLES: Record<OrderStatus, string> = {
  open: "No open buy orders",
  filled: "No filled buy orders",
  cancelled: "No cancelled buy orders",
};

const PREDICTION_EMPTY_TITLES: Record<PredictionStatus, string> = {
  open: "No open predictions",
  resolved: "No resolved predictions",
};

/**
 * My activity: your listings, your buy orders with the coins each one holds in
 * escrow, and your predictions, as one board with a status filter per tab.
 */
export function MyMarketPage({
  listingsSource,
  predictionsSource,
}: {
  listingsSource: ListingsSource;
  predictionsSource: PredictionsSource;
}): ReactElement {
  const ready = listingsSource.status === "ready" ? listingsSource : null;
  const reducedMotion = useReducedMotion();
  useContentWarningRevision();
  const [activeTab, setActiveTab] = useState<TabId>(() => {
    if (
      listingsSource.status === "ready" &&
      predictionsSource.status === "ready"
    ) {
      if (listingsSource.listings.some((entry) => entry.isMine)) {
        return "listings";
      }
      if ((listingsSource.buyOrders ?? []).some((entry) => entry.isMine)) {
        return "orders";
      }
      const openPreds =
        predictionsSource.mine.bets.items.filter(
          (p) => phaseOf(p) !== "resolved",
        ).length + (predictionsSource.openOrders?.length ?? 0);
      if (openPreds > 0) {
        return "predictions";
      }
    }
    return "listings";
  });
  const userSelectedTabRef = useRef(false);
  const initialTabResolvedRef = useRef(
    listingsSource.status === "ready" && predictionsSource.status === "ready",
  );
  const [listingStatus, setListingStatus] = useState<ListingStatus>("active");
  const [orderStatus, setOrderStatus] = useState<OrderStatus>("open");
  const [predictionStatus, setPredictionStatus] =
    useState<PredictionStatus>("open");
  const [cancellingListing, setCancellingListing] = useState<Listing | null>(
    null,
  );
  const [cancellingOrder, setCancellingOrder] = useState<BuyOrder | null>(null);
  const [busyOrderId, setBusyOrderId] = useState<string | null>(null);
  const [cancellingPredictionOrder, setCancellingPredictionOrder] =
    useState<OpenPredictionOrder | null>(null);
  const [busyPredictionOrderId, setBusyPredictionOrderId] = useState<
    string | null
  >(null);
  const [notice, setNotice] = useState<string | null>(null);
  const returnFocus = useRef<HTMLElement | null>(null);

  useEffect(() => {
    if (ready?.completed?.kind === "cancelled") {
      setCancellingListing(null);
    }
  }, [ready?.completed]);

  const scryfallSets = useScryfallSets();
  const setNameByCode = useMemo(() => {
    const map = new Map<string, string>();
    for (const entry of scryfallSets) {
      map.set(entry.code.toLowerCase(), entry.name);
    }
    return map;
  }, [scryfallSets]);
  const setNameOf = (code: string | null | undefined): string | null =>
    code ? (setNameByCode.get(code.toLowerCase()) ?? null) : null;

  const rawListings = ready?.listings;
  const rawListingHistory = ready?.myListingHistory;
  const rawBuyOrders = ready?.buyOrders;
  const rawBuyOrderHistory = ready?.myBuyOrderHistory;
  const rawPredictionItems =
    predictionsSource.status === "ready"
      ? predictionsSource.mine.bets.items
      : null;
  const rawOpenPredictionOrders =
    predictionsSource.status === "ready"
      ? (predictionsSource.openOrders ?? null)
      : null;

  const myListings = useMemo(
    () => (rawListings ?? []).filter((entry) => entry.isMine),
    [rawListings],
  );
  const myListingHistory = useMemo(
    () => rawListingHistory ?? [],
    [rawListingHistory],
  );
  const myOrders = useMemo(
    () => (rawBuyOrders ?? []).filter((entry) => entry.isMine),
    [rawBuyOrders],
  );
  const myBuyOrderHistory = useMemo(
    () => rawBuyOrderHistory ?? [],
    [rawBuyOrderHistory],
  );
  const myPredictions = useMemo(
    () => rawPredictionItems ?? [],
    [rawPredictionItems],
  );
  const openPredictionOrders = useMemo(
    () => rawOpenPredictionOrders ?? [],
    [rawOpenPredictionOrders],
  );

  const shownListings = useMemo(() => {
    if (listingStatus === "completed") {
      return myListingHistory.filter((entry) => entry.state === "sold");
    }
    if (listingStatus === "cancelled") {
      return myListingHistory.filter((entry) => entry.state === "canceled");
    }
    return myListings;
  }, [myListings, myListingHistory, listingStatus]);

  const shownOrders = useMemo(() => {
    if (orderStatus === "filled") {
      return myBuyOrderHistory.filter((entry) => entry.state === "filled");
    }
    if (orderStatus === "cancelled") {
      return myBuyOrderHistory.filter((entry) => entry.state === "cancelled");
    }
    return myOrders;
  }, [myOrders, myBuyOrderHistory, orderStatus]);

  const shownPredictions = useMemo(() => {
    if (predictionStatus === "open") {
      return myPredictions.filter((p) => phaseOf(p) !== "resolved");
    }
    if (predictionStatus === "resolved") {
      return myPredictions.filter((p) => phaseOf(p) === "resolved");
    }
    return myPredictions;
  }, [myPredictions, predictionStatus]);
  const shownOpenPredictionOrders = useMemo(
    () => (predictionStatus === "open" ? openPredictionOrders : []),
    [openPredictionOrders, predictionStatus],
  );

  const openPredictionCount = useMemo(
    () =>
      myPredictions.filter((p) => phaseOf(p) !== "resolved").length +
      openPredictionOrders.length,
    [myPredictions, openPredictionOrders.length],
  );

  const sourcesSettled =
    listingsSource.status !== "loading" &&
    predictionsSource.status !== "loading";
  useEffect(() => {
    if (userSelectedTabRef.current || initialTabResolvedRef.current) return;
    if (!sourcesSettled) return;
    initialTabResolvedRef.current = true;
    if (myListings.length > 0) {
      setActiveTab("listings");
    } else if (myOrders.length > 0) {
      setActiveTab("orders");
    } else if (openPredictionCount > 0) {
      setActiveTab("predictions");
    }
  }, [sourcesSettled, myListings.length, myOrders.length, openPredictionCount]);

  const tabs: readonly { value: TabId; label: string; count: number }[] =
    useMemo(
      () => [
        { value: "listings", label: "Listings", count: myListings.length },
        { value: "orders", label: "Buy orders", count: myOrders.length },
        {
          value: "predictions",
          label: "Predictions",
          count: openPredictionCount,
        },
      ],
      [myListings.length, myOrders.length, openPredictionCount],
    );

  const messages = useMemo(
    () =>
      notice
        ? [
            {
              id: "my-market-notice",
              tone: "success" as const,
              text: notice,
              onDismiss: () => setNotice(null),
            },
          ]
        : [],
    [notice],
  );
  useToastFeedback(messages);

  const handleConfirmCancelOrder = async () => {
    if (!cancellingOrder || !ready?.cancelBuyOrder) return;
    const target = cancellingOrder;
    setBusyOrderId(target.id);
    try {
      const res = await ready.cancelBuyOrder(target.id);
      if (res.ok) {
        setCancellingOrder(null);
        setNotice("Buy order cancelled and refunded.");
      }
    } finally {
      setBusyOrderId(null);
    }
  };

  const handleConfirmCancelPredictionOrder = async () => {
    if (
      !cancellingPredictionOrder ||
      predictionsSource.status !== "ready" ||
      !predictionsSource.cancelOrder
    ) {
      return;
    }
    const target = cancellingPredictionOrder;
    setBusyPredictionOrderId(target.id);
    try {
      const res = await predictionsSource.cancelOrder(target.id);
      if (res.ok) {
        setCancellingPredictionOrder(null);
        setNotice("Prediction order cancelled and refunded.");
      }
    } finally {
      setBusyPredictionOrderId(null);
    }
  };

  return (
    <section className={s.page} aria-label="My activity">
      <div className={s.boardCard} role="table" aria-label="My activity">
        <header className={s.boardHeader}>
          <TabBar
            label="Position type"
            layout="inline"
            bordered={false}
            layoutId="my-listings-tab-indicator"
            value={activeTab}
            onValueChange={(next) => {
              userSelectedTabRef.current = true;
              setActiveTab(next);
            }}
            tabs={tabs}
          />

          <div className={s.headerFilter}>
            {activeTab === "listings" && (
              <SelectMenu
                label="Listing status"
                size="compact"
                value={listingStatus}
                options={LISTING_STATUS_OPTIONS}
                onValueChange={(value) =>
                  setListingStatus(value as ListingStatus)
                }
              />
            )}
            {activeTab === "orders" && (
              <SelectMenu
                label="Buy order status"
                size="compact"
                value={orderStatus}
                options={ORDER_STATUS_OPTIONS}
                onValueChange={(value) => setOrderStatus(value as OrderStatus)}
              />
            )}
            {activeTab === "predictions" && (
              <SelectMenu
                label="Prediction status"
                size="compact"
                value={predictionStatus}
                options={PREDICTION_STATUS_OPTIONS}
                onValueChange={(value) =>
                  setPredictionStatus(value as PredictionStatus)
                }
              />
            )}
          </div>
        </header>

        <AnimatePresence mode="wait" initial={false}>
          <motion.div
            key={activeTab}
            className={s.tabPanel}
            initial={reducedMotion ? false : { opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={reducedMotion ? { opacity: 1 } : { opacity: 0, y: -4 }}
            transition={{ duration: reducedMotion ? 0 : 0.14, ease: "easeOut" }}
          >
            {activeTab === "listings" && (
              <>
                <div className={s.tableHeadSell} role="row">
                  <span role="columnheader">Item</span>
                  <span role="columnheader" className={s.numCol}>
                    Qty
                  </span>
                  <span role="columnheader" className={s.numCol}>
                    Price
                  </span>
                  <span
                    role="columnheader"
                    className={`${s.numCol} ${s.hideCompact}`}
                  >
                    Total
                  </span>
                  <span role="columnheader" aria-label="Action" />
                </div>

                <div className={s.tableBody}>
                  {shownListings.length > 0 ? (
                    <div role="rowgroup">
                      {shownListings.map((listing) => {
                        const treatment =
                          listing.item.kind === "card"
                            ? formatDisplayTreatment(listing.item.finish)
                            : null;
                        const unitPrice =
                          listing.total !== null &&
                          listing.quantity > 0 &&
                          listing.total % listing.quantity === 0
                            ? listing.total / listing.quantity
                            : null;
                        const isHistorical = listingStatus !== "active";
                        return (
                          <div
                            key={listing.id}
                            className={s.rowSell}
                            role="row"
                          >
                            <div className={s.itemCell} role="cell">
                              <div className={s.thumb}>
                                <ListingArt item={listing.item} hideFinishTag />
                              </div>
                              <div className={s.itemMeta}>
                                <div className={s.itemTitleRow}>
                                  <span className={s.itemName}>
                                    {displayListingName(listing.item)}
                                  </span>
                                </div>
                                <span className={s.itemSub}>
                                  <SetBadge
                                    setCode={listing.item.setCode}
                                    setName={listing.item.setName}
                                    variant="full"
                                    size="sm"
                                  />
                                  {treatment && <span>{`· ${treatment}`}</span>}
                                </span>
                              </div>
                            </div>
                            <span className={s.numCol} role="cell">
                              {listing.quantity.toLocaleString("en-US")}
                            </span>
                            <span className={s.coinCol} role="cell">
                              <CoinAmount
                                amount={unitPrice ?? listing.total}
                                iconSrc={COIN}
                              />
                            </span>
                            <span
                              className={`${s.coinCol} ${s.hideCompact}`}
                              role="cell"
                            >
                              <CoinAmount
                                amount={listing.total}
                                iconSrc={COIN}
                              />
                            </span>
                            <div className={s.actionCol} role="cell">
                              {isHistorical ? (
                                <span
                                  className={
                                    listing.state === "sold"
                                      ? s.statusWon
                                      : s.statusMuted
                                  }
                                >
                                  {listing.state === "sold"
                                    ? "Sold"
                                    : "Cancelled"}
                                </span>
                              ) : (
                                <button
                                  type="button"
                                  className={m.dangerPillSmall}
                                  onClick={(event) => {
                                    returnFocus.current = event.currentTarget;
                                    setCancellingListing(listing);
                                  }}
                                >
                                  Cancel
                                </button>
                              )}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  ) : (
                    <div className={s.quietState}>
                      <EmptyState
                        illustration="market"
                        title={LISTING_EMPTY_TITLES[listingStatus]}
                      />
                    </div>
                  )}
                </div>
              </>
            )}

            {activeTab === "orders" && (
              <>
                <div className={s.tableHeadBuy} role="row">
                  <span role="columnheader">Item</span>
                  <span role="columnheader" className={s.numCol}>
                    Qty
                  </span>
                  <span role="columnheader" className={s.numCol}>
                    Bid / ea
                  </span>
                  <span
                    role="columnheader"
                    className={`${s.numCol} ${s.hideCompact}`}
                  >
                    Escrowed
                  </span>
                  <span role="columnheader" aria-label="Action" />
                </div>

                <div className={s.tableBody}>
                  {shownOrders.length > 0 ? (
                    <div role="rowgroup">
                      {shownOrders.map((order) => {
                        const treatment =
                          order.item.kind === "card"
                            ? formatDisplayTreatment(order.item.finish)
                            : null;
                        const isHistorical = orderStatus !== "open";
                        return (
                          <div key={order.id} className={s.rowBuy} role="row">
                            <div className={s.itemCell} role="cell">
                              <div className={s.thumb}>
                                <ListingArt item={order.item} hideFinishTag />
                              </div>
                              <div className={s.itemMeta}>
                                <div className={s.itemTitleRow}>
                                  <span className={s.itemName}>
                                    {displayListingName(order.item)}
                                  </span>
                                </div>
                                <span className={s.itemSub}>
                                  <SetBadge
                                    setCode={order.item.setCode}
                                    setName={order.item.setName}
                                    variant="full"
                                    size="sm"
                                  />
                                  {treatment && <span>{`· ${treatment}`}</span>}
                                </span>
                              </div>
                            </div>
                            <span className={s.numCol} role="cell">
                              {order.quantity.toLocaleString("en-US")}
                            </span>
                            <span className={s.coinCol} role="cell">
                              <CoinAmount
                                amount={order.unitPriceCoins}
                                iconSrc={COIN}
                              />
                            </span>
                            <span
                              className={`${s.coinCol} ${s.hideCompact}`}
                              role="cell"
                            >
                              <CoinAmount
                                amount={order.totalCoins}
                                iconSrc={COIN}
                              />
                            </span>
                            <div className={s.actionCol} role="cell">
                              {isHistorical ? (
                                <span
                                  className={
                                    order.state === "filled"
                                      ? s.statusWon
                                      : s.statusMuted
                                  }
                                >
                                  {order.state === "filled"
                                    ? "Filled"
                                    : "Cancelled"}
                                </span>
                              ) : (
                                <button
                                  type="button"
                                  className={m.dangerPillSmall}
                                  disabled={
                                    busyOrderId === order.id ||
                                    !ready?.cancelBuyOrder
                                  }
                                  onClick={(event) => {
                                    returnFocus.current = event.currentTarget;
                                    setCancellingOrder(order);
                                  }}
                                >
                                  Cancel
                                </button>
                              )}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  ) : (
                    <div className={s.quietState}>
                      <EmptyState
                        illustration="market"
                        title={ORDER_EMPTY_TITLES[orderStatus]}
                      />
                    </div>
                  )}
                </div>
              </>
            )}

            {activeTab === "predictions" && (
              <>
                <div className={s.tableHeadPred} role="row">
                  <span role="columnheader">Market</span>
                  <span role="columnheader">Side</span>
                  <span role="columnheader" className={s.numCol}>
                    Staked
                  </span>
                  <span role="columnheader" aria-label="Action" />
                </div>

                <div className={s.tableBody}>
                  {shownPredictions.length > 0 ||
                  shownOpenPredictionOrders.length > 0 ? (
                    <div role="rowgroup">
                      {shownPredictions.map((prediction) => {
                        const treatment = formatDisplayTreatment(
                          prediction.card.finish,
                        );
                        const status =
                          prediction.mine.kind === "bet"
                            ? betStatus(prediction, prediction.mine)
                            : null;
                        const resolvedOutcomeClass =
                          status === "Won"
                            ? s.statusWon
                            : status === "Lost"
                              ? s.statusLost
                              : s.statusMuted;
                        return (
                          <div
                            key={prediction.id}
                            className={s.rowPred}
                            role="row"
                          >
                            <div className={s.itemCell} role="cell">
                              <div className={s.thumb}>
                                {prediction.card.faceUrl && (
                                  <img
                                    src={prediction.card.faceUrl}
                                    alt={prediction.card.name}
                                    style={
                                      shouldBlurContentWarningCard(
                                        prediction.card.name,
                                      )
                                        ? {
                                            filter: "blur(10px)",
                                            transform: "scale(1.08)",
                                          }
                                        : undefined
                                    }
                                    loading="lazy"
                                    decoding="async"
                                  />
                                )}
                              </div>
                              <div className={s.itemMeta}>
                                <div className={s.itemTitleRow}>
                                  <span className={s.itemName}>
                                    {questionOf(prediction)}
                                  </span>
                                </div>
                                <span className={s.itemSub}>
                                  <SetBadge
                                    setCode={prediction.card.setCode}
                                    setName={
                                      prediction.card.setName ??
                                      setNameOf(prediction.card.setCode)
                                    }
                                    variant="full"
                                    size="sm"
                                  />
                                  {treatment && <span>{`· ${treatment}`}</span>}
                                  {status === "Awaiting result" && (
                                    <span>· Awaiting result</span>
                                  )}
                                </span>
                              </div>
                            </div>
                            <span
                              className={s.sideCol}
                              data-side={
                                prediction.mine.kind === "bet"
                                  ? prediction.mine.side
                                  : undefined
                              }
                              role="cell"
                            >
                              {prediction.mine.kind === "bet"
                                ? prediction.mine.side === "yes"
                                  ? "Yes"
                                  : "No"
                                : "—"}
                            </span>
                            <span className={s.coinCol} role="cell">
                              {prediction.mine.kind === "bet" ? (
                                <CoinAmount
                                  amount={prediction.mine.cost}
                                  iconSrc={COIN}
                                />
                              ) : (
                                "—"
                              )}
                            </span>
                            <div className={s.actionCol} role="cell">
                              {predictionStatus === "resolved" && status ? (
                                <span className={resolvedOutcomeClass}>
                                  {status}
                                </span>
                              ) : (
                                <Link
                                  to="/market/predictions"
                                  className={m.secondaryPillSmall}
                                >
                                  View
                                </Link>
                              )}
                            </div>
                          </div>
                        );
                      })}
                      {shownOpenPredictionOrders.map((order) => {
                        const treatment = formatDisplayTreatment(
                          order.prediction.card.finish,
                        );
                        return (
                          <div key={order.id} className={s.rowPred} role="row">
                            <div className={s.itemCell} role="cell">
                              <div className={s.thumb}>
                                {order.prediction.card.faceUrl && (
                                  <img
                                    src={order.prediction.card.faceUrl}
                                    alt={order.prediction.card.name}
                                    style={
                                      shouldBlurContentWarningCard(
                                        order.prediction.card.name,
                                      )
                                        ? {
                                            filter: "blur(10px)",
                                            transform: "scale(1.08)",
                                          }
                                        : undefined
                                    }
                                    loading="lazy"
                                    decoding="async"
                                  />
                                )}
                              </div>
                              <div className={s.itemMeta}>
                                <div className={s.itemTitleRow}>
                                  <span className={s.itemName}>
                                    {questionOf(order.prediction)}
                                  </span>
                                </div>
                                <span className={s.itemSub}>
                                  <SetBadge
                                    setCode={order.prediction.card.setCode}
                                    setName={
                                      order.prediction.card.setName ??
                                      setNameOf(order.prediction.card.setCode)
                                    }
                                    variant="full"
                                    size="sm"
                                  />
                                  {treatment && <span>{`· ${treatment}`}</span>}
                                  <span>· Open order</span>
                                </span>
                              </div>
                            </div>
                            <span
                              className={s.sideCol}
                              data-side={order.side}
                              role="cell"
                            >
                              {order.side === "yes" ? "Yes" : "No"}
                            </span>
                            <span className={s.coinCol} role="cell">
                              <CoinAmount
                                amount={order.reservedCoins}
                                iconSrc={COIN}
                              />
                            </span>
                            <div className={s.actionCol} role="cell">
                              {predictionsSource.status === "ready" &&
                              predictionsSource.cancelOrder ? (
                                <button
                                  type="button"
                                  className={m.dangerPillSmall}
                                  disabled={busyPredictionOrderId === order.id}
                                  onClick={(event) => {
                                    returnFocus.current = event.currentTarget;
                                    setCancellingPredictionOrder(order);
                                  }}
                                >
                                  Cancel
                                </button>
                              ) : (
                                <Link
                                  to="/market/predictions"
                                  className={m.secondaryPillSmall}
                                >
                                  View
                                </Link>
                              )}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                  ) : (
                    <div className={s.quietState}>
                      <EmptyState
                        illustration="predictions"
                        title={PREDICTION_EMPTY_TITLES[predictionStatus]}
                      />
                    </div>
                  )}
                </div>
              </>
            )}
          </motion.div>
        </AnimatePresence>
      </div>

      {ready && (
        <>
          <CancelDialog
            open={
              cancellingListing !== null || ready.operation?.kind === "cancel"
            }
            listing={cancellingListing}
            operation={ready.operation}
            onCancelListing={() => {
              const target =
                ready.operation?.kind === "cancel"
                  ? ready.operation.listing
                  : cancellingListing;
              if (target) ready.cancel(target.id);
            }}
            onCheck={ready.checkStatus}
            onClose={() => {
              if (ready.operation?.kind === "cancel") ready.dismissOperation();
              setCancellingListing(null);
            }}
            returnFocusRef={returnFocus}
          />
          <ConfirmationDialog
            open={cancellingOrder !== null}
            title="Cancel buy order"
            {...(cancellingOrder
              ? {
                  description: (
                    <>
                      Cancel your buy order for{" "}
                      {listingName(cancellingOrder.item)} and refund{" "}
                      <span className={s.inlineCoin}>
                        <CoinAmount
                          amount={cancellingOrder.totalCoins}
                          iconSrc={COIN}
                        />
                      </span>
                      ?
                    </>
                  ),
                }
              : {})}
            cancelLabel="Keep order"
            confirmLabel="Cancel buy order"
            tone="danger"
            pending={
              cancellingOrder !== null && busyOrderId === cancellingOrder.id
            }
            onCancel={() => {
              if (!busyOrderId) setCancellingOrder(null);
            }}
            onConfirm={() => void handleConfirmCancelOrder()}
            returnFocusRef={returnFocus}
          />
          <ConfirmationDialog
            open={cancellingPredictionOrder !== null}
            title="Cancel prediction order"
            {...(cancellingPredictionOrder
              ? {
                  description: (
                    <>
                      Cancel your{" "}
                      {cancellingPredictionOrder.side === "yes" ? "Yes" : "No"}{" "}
                      order on{" "}
                      {
                        resolveCardDisplayName(
                          cancellingPredictionOrder.prediction.card.name,
                          cancellingPredictionOrder.prediction.card.flavorName,
                        ).inlineText
                      }{" "}
                      and refund{" "}
                      <span className={s.inlineCoin}>
                        <CoinAmount
                          amount={cancellingPredictionOrder.reservedCoins}
                          iconSrc={COIN}
                        />
                      </span>
                      ?
                    </>
                  ),
                }
              : {})}
            cancelLabel="Keep order"
            confirmLabel="Cancel order"
            tone="danger"
            pending={
              cancellingPredictionOrder !== null &&
              busyPredictionOrderId === cancellingPredictionOrder.id
            }
            onCancel={() => {
              if (!busyPredictionOrderId) setCancellingPredictionOrder(null);
            }}
            onConfirm={() => void handleConfirmCancelPredictionOrder()}
            returnFocusRef={returnFocus}
          />
        </>
      )}
    </section>
  );
}
