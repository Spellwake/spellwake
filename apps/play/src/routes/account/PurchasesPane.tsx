import { useEffect, useRef, type ReactElement } from "react";
import { ChevronLeft } from "@spellwake/ui/icons";
import { EmptyState, LoadingShape, LoadingState } from "@spellwake/ui";
import type { PurchaseHistory } from "../../account/account-sources";
import { purchaseDate } from "../../account/purchase-rows";
import type { useNotice } from "./operation";
import * as s from "./account-modal.css";

const SKELETON_ROWS = [0, 1, 2, 3] as const;

/** In-place right-pane purchase ledger with incremental scroll pagination. */
export function PurchasesPane({
  purchases,
  onBack,
  say,
}: {
  purchases: PurchaseHistory;
  onBack: () => void;
  say: ReturnType<typeof useNotice>["say"];
}): ReactElement {
  const scroller = useRef<HTMLDivElement>(null);
  const sentinel = useRef<HTMLDivElement>(null);
  const { loadMore } = purchases;
  const hasFailed = purchases.state === "failed";

  useEffect(() => {
    if (hasFailed) say("Couldn’t load purchases.");
  }, [hasFailed, say]);

  useEffect(() => {
    const root = scroller.current;
    const target = sentinel.current;
    if (!root || !target || !loadMore) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) loadMore();
      },
      { root, rootMargin: "120px" },
    );
    observer.observe(target);
    return () => observer.disconnect();
  }, [loadMore, purchases.rows.length]);

  return (
    <>
      <header className={s.subViewHeader}>
        <button
          type="button"
          className={s.backButton}
          aria-label="Back to account"
          onClick={onBack}
        >
          <ChevronLeft aria-hidden="true" size={22} strokeWidth={1.8} />
        </button>
        <h3 className={s.subViewTitle}>Purchase history</h3>
      </header>

      <div className={s.subViewBody}>
        {purchases.rows.length === 0 ? (
          <div className={s.ledger}>
            {purchases.state === "loading" ? (
              <LoadingState label="Loading purchases">
                <div className={s.skeletonRows}>
                  {SKELETON_ROWS.map((row) => (
                    <LoadingShape key={row} width="100%" height="1.2em" />
                  ))}
                </div>
              </LoadingState>
            ) : (
              <div className={s.ledgerEmptyBox}>
                {purchases.state === "ready" && (
                  <EmptyState title="No purchases yet" illustration="market" />
                )}
              </div>
            )}
          </div>
        ) : (
          <div
            ref={scroller}
            className={s.ledger}
            role="region"
            aria-label="Purchase history"
            tabIndex={0}
          >
            <div className={s.ledgerTable} role="table" aria-label="Purchase history">
              <div className={s.ledgerHeader} role="rowgroup">
                <div className={s.ledgerRow} role="row">
                  <span role="columnheader">Item</span>
                  <span role="columnheader">Date</span>
                  <span className={s.ledgerAmount} role="columnheader">
                    Amount
                  </span>
                  <span role="columnheader">Status</span>
                </div>
              </div>
              <div className={s.ledgerBody} role="rowgroup">
                {purchases.rows.map((row) => (
                  <div className={s.ledgerRow} role="row" key={row.id}>
                    <span className={s.ledgerItem} role="cell">
                      {row.item}
                    </span>
                    <span className={s.ledgerDate} role="cell">
                      {purchaseDate(row.date)}
                    </span>
                    <span className={s.ledgerAmount} role="cell">
                      {row.amount}
                    </span>
                    <span className={s.ledgerStatusCell} role="cell">
                      <span
                        className={
                          row.status === "Paid"
                            ? `${s.ledgerStatus} ${s.ledgerStatusPaid}`
                            : s.ledgerStatus
                        }
                      >
                        {row.status}
                      </span>
                    </span>
                  </div>
                ))}
              </div>
            </div>
            <div ref={sentinel} className={s.ledgerMore} />
          </div>
        )}
      </div>
    </>
  );
}
