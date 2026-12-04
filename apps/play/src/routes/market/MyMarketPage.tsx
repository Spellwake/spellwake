import { useMemo, useRef, useState, type ReactElement } from "react";
import { Link } from "react-router-dom";
import { ArrowUpRight, Plus } from "@spellwake/ui/icons";
import { CoinAmount, EmptyState, FeedbackMessages } from "@spellwake/ui";
import {
  listingName,
  type Listing,
  type ListingsSource,
} from "../../market/listing-sources";
import {
  questionOf,
  type PredictionsSource,
} from "../../market/prediction-sources";
import { SetBadge } from "../../components/SetBadge";
import { BuyOrderDialog, type BuyOrderTarget } from "./BuyOrderDialog";
import { CreateListingDialog } from "./CreateListingDialog";
import { CancelDialog, COIN, ListingArt } from "./ListingDialogs";
import * as s from "./market.css";

const isSpecialFinish = (finish: string): boolean =>
  finish.trim().length > 0 && finish.toLowerCase() !== "nonfoil";

/**
 * Dedicated "My activity" hub pinned to the bottom of the Market side rail:
 * overview strip plus your active listings, open buy orders, and predictions.
 */
export function MyMarketPage({
  listingsSource,
  predictionsSource,
}: {
  listingsSource: ListingsSource;
  predictionsSource: PredictionsSource;
}): ReactElement {
  const ready = listingsSource.status === "ready" ? listingsSource : null;
  const [cancelling, setCancelling] = useState<Listing | null>(null);
  const [isCreating, setIsCreating] = useState(false);
  const [isPlacingOrder, setIsPlacingOrder] = useState(false);
  const [busyOrderId, setBusyOrderId] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const createBtn = useRef<HTMLButtonElement>(null);
  const orderBtn = useRef<HTMLButtonElement>(null);
  const returnFocus = useRef<HTMLElement | null>(null);

  const myListings = useMemo(
    () => (ready?.listings ?? []).filter((entry) => entry.isMine),
    [ready],
  );
  const myOrders = useMemo(
    () => (ready?.buyOrders ?? []).filter((entry) => entry.isMine),
    [ready],
  );
  const myPredictions = useMemo(() => {
    if (predictionsSource.status !== "ready") return [];
    return predictionsSource.mine.bets.items;
  }, [predictionsSource]);

  const escrowedTotal = useMemo(
    () => myOrders.reduce((sum, order) => sum + order.totalCoins, 0),
    [myOrders],
  );

  const buyOrderTargets = useMemo<readonly BuyOrderTarget[]>(() => {
    if (!ready) return [];
    const byId = new Map<string, BuyOrderTarget>();
    for (const listing of ready.listings) {
      if (!listing.assetId) continue;
      const unit =
        listing.total !== null && listing.quantity > 0
          ? Math.max(1, Math.round(listing.total / listing.quantity))
          : null;
      const existing = byId.get(listing.assetId);
      if (
        !existing ||
        (unit !== null &&
          (existing.referenceUnitPrice === null ||
            unit < existing.referenceUnitPrice))
      ) {
        byId.set(listing.assetId, {
          assetId: listing.assetId,
          item: listing.item,
          referenceUnitPrice: unit,
        });
      }
    }
    for (const asset of ready.assets ?? []) {
      if (!byId.has(asset.id)) {
        byId.set(asset.id, {
          assetId: asset.id,
          item: asset.item,
          referenceUnitPrice: null,
        });
      }
    }
    for (const pack of ready.catalogPacks ?? []) {
      if (!byId.has(pack.assetId)) {
        byId.set(pack.assetId, {
          assetId: pack.assetId,
          item: pack.item,
          referenceUnitPrice: null,
        });
      }
    }
    return [...byId.values()].sort((a, b) =>
      listingName(a.item).localeCompare(listingName(b.item)),
    );
  }, [ready]);

  const messages = [
    ...(notice
      ? [
          {
            id: "my-market-notice",
            tone: "success" as const,
            text: notice,
            onDismiss: () => setNotice(null),
          },
        ]
      : []),
  ];

  return (
    <section className={s.ledgerPage} aria-label="My listings">
      <div className={s.myMarketHeader}>
        <div className={s.myMarketTitleGroup}>
          <h1 className={s.myMarketTitle}>My listings</h1>
          <p className={s.myMarketSummary}>
            Manage your active market listings, open buy orders, and predictions
          </p>
        </div>

        <div className={s.toolbarActions}>
          <button
            ref={createBtn}
            type="button"
            className={s.primaryPill}
            disabled={!ready?.canTrade}
            onClick={() => setIsCreating(true)}
          >
            <Plus className={s.chevronIcon} aria-hidden="true" />
            New listing
          </button>
        </div>
      </div>

      <div className={s.activityScroll}>
        <div className={s.activityStats} aria-label="Activity summary">
          <div className={s.activityStatCard}>
            <span className={s.activityStatLabel}>Active listings</span>
            <span className={s.activityStatValue}>{myListings.length}</span>
          </div>
          <div className={s.activityStatCard}>
            <span className={s.activityStatLabel}>Open buy orders</span>
            <span className={s.activityStatValue}>{myOrders.length}</span>
          </div>
          <div className={s.activityStatCard}>
            <span className={s.activityStatLabel}>Escrowed</span>
            <span className={s.activityStatValue}>
              {escrowedTotal.toLocaleString("en-US")}
              <img className={s.inlineCoinBtn} src={COIN} alt="" />
            </span>
          </div>
          <div className={s.activityStatCard}>
            <span className={s.activityStatLabel}>Predictions</span>
            <span className={s.activityStatValue}>{myPredictions.length}</span>
          </div>
        </div>

        <div className={s.myMarketGrid}>
          <section className={s.myMarketPanel} aria-label="Active listings">
            <header className={s.myMarketPanelHead}>
              <h2 className={s.myMarketPanelTitle}>Active listings</h2>
              <span className={s.capsuleCount}>{myListings.length}</span>
            </header>

            {myListings.length > 0 ? (
              <div className={s.myMarketList}>
                {myListings.map((listing) => {
                  const isFoil =
                    listing.item.kind === "card" &&
                    isSpecialFinish(listing.item.finish);
                  const unitPrice =
                    listing.total !== null &&
                    listing.quantity > 1 &&
                    listing.total % listing.quantity === 0
                      ? listing.total / listing.quantity
                      : null;
                  return (
                    <div key={listing.id} className={s.myMarketRow}>
                      <div className={s.myMarketThumb}>
                        <ListingArt item={listing.item} hideFinishTag />
                      </div>
                      <div className={s.myMarketRowBody}>
                        <div className={s.myMarketRowTitleLine}>
                          <span className={s.myMarketRowName}>
                            {listingName(listing.item)}
                          </span>
                          {isFoil && listing.item.kind === "card" && (
                            <span className={s.foilPill}>
                              {listing.item.finish}
                            </span>
                          )}
                        </div>
                        <span className={s.myMarketRowMeta}>
                          <SetBadge
                            setCode={listing.item.setCode}
                            setName={listing.item.setName}
                            size="sm"
                          />
                          {listing.item.kind === "card"
                            ? ` · ${listing.quantity} ${listing.quantity === 1 ? "copy" : "copies"}`
                            : ` · ${listing.quantity} ${listing.quantity === 1 ? "pack" : "packs"}`}
                        </span>
                      </div>
                      <div className={s.myMarketRowEnd}>
                        <span className={s.myMarketRowPrice}>
                          <CoinAmount
                            amount={unitPrice ?? listing.total}
                            iconSrc={COIN}
                            unit={unitPrice !== null ? "/ ea" : undefined}
                          />
                        </span>
                        <button
                          type="button"
                          className={s.dangerPillSmall}
                          onClick={(event) => {
                            returnFocus.current = event.currentTarget;
                            setCancelling(listing);
                          }}
                        >
                          Cancel
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            ) : (
              <div className={s.myMarketEmpty}>
                <EmptyState title="No active listings." />
              </div>
            )}
          </section>

          <section className={s.myMarketPanel} aria-label="Open buy orders">
            <header className={s.myMarketPanelHead}>
              <h2 className={s.myMarketPanelTitle}>Open buy orders</h2>
              <span className={s.capsuleCount}>{myOrders.length}</span>
            </header>

            {myOrders.length > 0 ? (
              <div className={s.myMarketList}>
                {myOrders.map((order) => {
                  const isFoil =
                    order.item.kind === "card" &&
                    isSpecialFinish(order.item.finish);
                  return (
                    <div key={order.id} className={s.myMarketRow}>
                      <div className={s.myMarketThumb}>
                        <ListingArt item={order.item} hideFinishTag />
                      </div>
                      <div className={s.myMarketRowBody}>
                        <div className={s.myMarketRowTitleLine}>
                          <span className={s.myMarketRowName}>
                            {listingName(order.item)}
                          </span>
                          {isFoil && order.item.kind === "card" && (
                            <span className={s.foilPill}>
                              {order.item.finish}
                            </span>
                          )}
                        </div>
                        <span className={s.myMarketRowMeta}>
                          <SetBadge
                            setCode={order.item.setCode}
                            setName={order.item.setName}
                            size="sm"
                          />
                          {` · Wants ${order.quantity} · ${order.totalCoins.toLocaleString("en-US")} escrowed`}
                        </span>
                      </div>
                      <div className={s.myMarketRowEnd}>
                        <span className={s.myMarketRowPrice}>
                          <CoinAmount
                            amount={order.unitPriceCoins}
                            iconSrc={COIN}
                            unit="/ ea"
                          />
                        </span>
                        <button
                          type="button"
                          className={s.dangerPillSmall}
                          disabled={
                            busyOrderId === order.id || !ready?.cancelBuyOrder
                          }
                          onClick={async () => {
                            if (!ready?.cancelBuyOrder) return;
                            setBusyOrderId(order.id);
                            try {
                              const res = await ready.cancelBuyOrder(order.id);
                              if (res.ok) {
                                setNotice(
                                  `Buy order cancelled (${order.totalCoins.toLocaleString("en-US")} coins refunded).`,
                                );
                              }
                            } finally {
                              setBusyOrderId(null);
                            }
                          }}
                        >
                          Cancel
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            ) : (
              <div className={s.myMarketEmpty}>
                <EmptyState title="No open buy orders." />
              </div>
            )}
          </section>
        </div>

        <section className={s.myMarketPanel} aria-label="Your predictions">
          <header className={s.myMarketPanelHead}>
            <h2 className={s.myMarketPanelTitle}>Your predictions</h2>
            <span className={s.capsuleCount}>{myPredictions.length}</span>
            <Link to="/market/predictions" className={s.myMarketLink}>
              Open Predictions
              <ArrowUpRight className={s.chevronIcon} aria-hidden="true" />
            </Link>
          </header>
          {myPredictions.length > 0 ? (
            <div className={s.myMarketList}>
              {myPredictions.slice(0, 6).map((prediction) => (
                <div key={prediction.id} className={s.myMarketRowPlain}>
                  <div className={s.myMarketRowBody}>
                    <span className={s.myMarketRowName}>
                      {questionOf(prediction)}
                    </span>
                    <span className={s.myMarketRowMeta}>
                      {prediction.card.name}
                      {prediction.mine.kind === "bet"
                        ? ` · ${prediction.mine.side === "yes" ? "Yes" : "No"}`
                        : ""}
                    </span>
                  </div>
                  <div className={s.myMarketRowEnd}>
                    <Link
                      to="/market/predictions"
                      className={s.secondaryPillSmall}
                    >
                      View
                    </Link>
                  </div>
                </div>
              ))}
            </div>
          ) : (
            <div className={s.myMarketEmpty}>
              <EmptyState title="No active predictions." />
            </div>
          )}
        </section>
      </div>

      {ready && (
        <>
          <CancelDialog
            open={cancelling !== null || ready.operation?.kind === "cancel"}
            listing={cancelling}
            operation={ready.operation}
            onCancelListing={() => {
              const target =
                ready.operation?.kind === "cancel"
                  ? ready.operation.listing
                  : cancelling;
              if (target) ready.cancel(target.id);
            }}
            onCheck={ready.checkStatus}
            onClose={() => {
              if (ready.operation?.kind === "cancel") ready.dismissOperation();
              setCancelling(null);
            }}
            returnFocusRef={returnFocus}
          />
          <CreateListingDialog
            open={isCreating || ready.operation?.kind === "create"}
            assets={ready.assets}
            buyTargets={buyOrderTargets}
            balance={ready.balance}
            operation={ready.operation}
            canTrade={ready.canTrade}
            onCreate={ready.create}
            {...(ready.placeBuyOrder
              ? {
                  onPlaceBuyOrder: async (input) => {
                    const res = await ready.placeBuyOrder!(input);
                    if (res.ok) {
                      setNotice(
                        `Bid placed (${input.quantity} × ${input.unitPriceCoins.toLocaleString("en-US")} coins).`,
                      );
                    }
                    return res;
                  },
                }
              : {})}
            onCheck={ready.checkStatus}
            onDismissRejection={ready.dismissOperation}
            onClose={() => setIsCreating(false)}
            returnFocusRef={createBtn}
          />
          {ready.placeBuyOrder && (
            <BuyOrderDialog
              open={isPlacingOrder}
              targets={buyOrderTargets}
              balance={ready.balance}
              onPlace={async (input) => {
                const res = await ready.placeBuyOrder!(input);
                if (res.ok) {
                  setNotice(
                    `Buy order placed (${input.quantity} × ${input.unitPriceCoins.toLocaleString("en-US")} coins escrowed).`,
                  );
                }
                return res;
              }}
              onClose={() => setIsPlacingOrder(false)}
              returnFocusRef={orderBtn}
            />
          )}
        </>
      )}

      <FeedbackMessages
        label="My activity messages"
        presentation="toast"
        items={messages}
      />
    </section>
  );
}
