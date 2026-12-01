import { useEffect, useRef, type ReactElement } from "react";
import { ArrowLeft } from "@spellwake/ui/icons";
import { LoadingShape, LoadingState } from "@spellwake/ui";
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
        <button type="button" className={s.backButton} onClick={onBack}>
          <ArrowLeft aria-hidden="true" size={16} strokeWidth={1.9} />
          Account
        </button>
        <span className={s.subViewDivider} aria-hidden="true" />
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
              <div className={s.emptyBox}>
                <p className={s.emptySub}>
                  {purchases.state === "ready" ? "No purchases yet" : ""}
                </p>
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
            <table className={s.table} role="table">
              <thead role="rowgroup">
                <tr role="row">
                  <th scope="col" role="columnheader">
                    Item
                  </th>
                  <th scope="col" role="columnheader">
                    Date
                  </th>
                  <th scope="col" role="columnheader">
                    Amount
                  </th>
                  <th scope="col" role="columnheader">
                    Status
                  </th>
                </tr>
              </thead>
              <tbody role="rowgroup">
                {purchases.rows.map((row) => (
                  <tr role="row" key={row.id}>
                    <td role="cell">{row.item}</td>
                    <td role="cell">{purchaseDate(row.date)}</td>
                    <td role="cell">{row.amount}</td>
                    <td role="cell">
                      <span
                        className={
                          row.status === "Paid"
                            ? `${s.ledgerStatus} ${s.ledgerStatusPaid}`
                            : s.ledgerStatus
                        }
                      >
                        {row.status}
                      </span>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            <div ref={sentinel} className={s.ledgerMore} />
          </div>
        )}
      </div>
    </>
  );
}
