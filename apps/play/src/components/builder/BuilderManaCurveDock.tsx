import { useId, useRef, type KeyboardEvent, type ReactElement } from "react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { X } from "@spellwake/ui/icons";
import { motionLanguage as m } from "../../lib/motion";
import {
  formatPipCount,
  MANA_CURVE_BUCKET_LABELS,
  type ManaCurveBucketIndex,
  type ManaCurveSummary,
} from "./mana-curve";
import * as s from "./mana-curve.css";

const MAX_BAR_PX = 62;
const MAX_SPARK_PX = 16;

export type BuilderManaCurveDockProps = {
  summary: ManaCurveSummary;
  isExpanded: boolean;
  onToggleExpanded: () => void;
  activeBucket: ManaCurveBucketIndex | null;
  onSelectBucket: (bucket: ManaCurveBucketIndex | null) => void;
  onReturnToDeck?: () => void;
};

/**
 * Shared collapsible Mana Curve bottom dock for BuilderListPane.
 * Renders a quiet 1-line sparkline + stat summary when collapsed and a stacked
 * creatures/spells histogram + KPI + color-pip breakdown when expanded.
 */
export function BuilderManaCurveDock({
  summary,
  isExpanded,
  onToggleExpanded,
  activeBucket,
  onSelectBucket,
  onReturnToDeck,
}: BuilderManaCurveDockProps): ReactElement {
  const panelId = useId();
  const barRefs = useRef<(HTMLButtonElement | null)[]>([]);
  const prefersReducedMotion = useReducedMotion();
  const useCompactPipGrid = summary.pips.length >= 4;

  const avgText =
    summary.averageManaValue !== null
      ? summary.averageManaValue.toFixed(2)
      : "—";

  const handleBarKeyDown = (
    event: KeyboardEvent<HTMLButtonElement>,
    index: number,
  ): void => {
    if (event.key === "Escape") {
      if (activeBucket !== null) {
        event.preventDefault();
        onSelectBucket(null);
      }
      return;
    }

    if (event.key === "ArrowUp" && onReturnToDeck) {
      event.preventDefault();
      onReturnToDeck();
      return;
    }

    let step = 0;
    if (event.key === "ArrowRight") step = 1;
    else if (event.key === "ArrowLeft") step = -1;
    else if (event.key === "Home") {
      event.preventDefault();
      const first = barRefs.current.find((btn) => btn && !btn.disabled);
      first?.focus();
      return;
    } else if (event.key === "End") {
      event.preventDefault();
      for (let i = barRefs.current.length - 1; i >= 0; i -= 1) {
        const candidate = barRefs.current[i];
        if (candidate && !candidate.disabled) {
          candidate.focus();
          return;
        }
      }
      return;
    }

    if (step === 0) return;
    event.preventDefault();
    // Move to the next enabled bucket bar, wrapping around.
    const count = summary.buckets.length;
    for (let offset = 1; offset <= count; offset += 1) {
      const nextIdx = (index + step * offset + count) % count;
      const nextBtn = barRefs.current[nextIdx];
      if (nextBtn && !nextBtn.disabled) {
        nextBtn.focus();
        return;
      }
    }
  };

  return (
    <div
      className={s.dock}
      data-builder-curve-dock=""
      aria-label="Mana curve summary"
    >
      <div className={s.summaryRow}>
        <button
          type="button"
          className={s.summaryTrigger}
          aria-label={isExpanded ? "Collapse mana curve" : "Expand mana curve"}
          aria-expanded={isExpanded}
          aria-controls={panelId}
          onClick={onToggleExpanded}
          onKeyDown={(event) => {
            if (event.key === "ArrowUp" && onReturnToDeck) {
              event.preventDefault();
              onReturnToDeck();
            }
          }}
        >
          {!isExpanded && (
            <span className={s.sparkline} aria-hidden="true">
              {summary.buckets.map((bucket) => {
                const height =
                  bucket.total > 0
                    ? Math.max(
                        3,
                        Math.round(
                          (bucket.total / summary.maxBucketTotal) *
                            MAX_SPARK_PX,
                        ),
                      )
                    : 2;
                return (
                  <span
                    key={bucket.index}
                    className={s.sparkBar}
                    data-empty={bucket.total === 0 ? "true" : undefined}
                    style={{ height: `${height}px` }}
                  />
                );
              })}
            </span>
          )}

          <span className={s.title}>Mana Curve</span>

          {isExpanded ? (
            <span className={s.legend}>
              <span className={s.legendItem}>
                <span
                  className={`${s.swatch} ${s.swatchCreatures}`}
                  aria-hidden="true"
                />
                Creatures ({summary.creatureCount})
              </span>
              <span className={s.legendItem}>
                <span
                  className={`${s.swatch} ${s.swatchSpells}`}
                  aria-hidden="true"
                />
                Non-creatures ({summary.nonCreatureCount})
              </span>
            </span>
          ) : (
            <span className={s.summaryStats}>
              <span className={s.statPair}>
                <span>Avg</span>
                <strong className={s.summaryEmphasis}>{avgText}</strong>
              </span>
              <span className={s.statSecondary}>
                <span className={s.dotSep} aria-hidden="true" />
                <span className={s.statPair}>
                  <strong className={s.summaryEmphasis}>
                    {summary.spellCount}
                  </strong>
                  <span>{summary.spellCount === 1 ? "spell" : "spells"}</span>
                </span>
                <span className={s.dotSep} aria-hidden="true" />
                <span className={s.statPair}>
                  <strong className={s.summaryEmphasis}>
                    {summary.landCount}
                  </strong>
                  <span>{summary.landCount === 1 ? "land" : "lands"}</span>
                </span>
              </span>
            </span>
          )}

          <span className={s.summaryRight}>
            {!isExpanded ? (
              summary.pips.length > 0 && (
                <span
                  className={s.miniPipTrack}
                  data-dense={useCompactPipGrid ? "true" : undefined}
                  aria-hidden="true"
                >
                  {summary.pips.map((pip) => (
                    <span key={pip.color} className={s.miniPipItem}>
                      <img
                        className={s.miniPipImg}
                        src={`/mana-symbols/${pip.color}.svg`}
                        alt=""
                      />
                      {formatPipCount(pip.count)}
                    </span>
                  ))}
                </span>
              )
            ) : activeBucket === null ? (
              <span className={s.filterHint}>Click bar to highlight</span>
            ) : null}
          </span>
        </button>

        {activeBucket !== null && (
          <button
            type="button"
            className={s.clearFilterBtn}
            aria-label={`Clear mana value ${MANA_CURVE_BUCKET_LABELS[activeBucket]} highlight`}
            onClick={() => onSelectBucket(null)}
          >
            <span>MV {MANA_CURVE_BUCKET_LABELS[activeBucket]}</span>
            <X size={11} aria-hidden="true" />
          </button>
        )}

        <button
          type="button"
          className={s.chevronBadge}
          data-open={isExpanded ? "true" : "false"}
          tabIndex={-1}
          aria-hidden="true"
          onClick={onToggleExpanded}
        >
          <svg
            width="14"
            height="14"
            viewBox="0 0 14 14"
            fill="none"
            aria-hidden="true"
          >
            <motion.path
              initial={false}
              animate={{
                d: isExpanded
                  ? "M3.5 5.25 L7 8.75 L10.5 5.25"
                  : "M3.5 8.75 L7 5.25 L10.5 8.75",
              }}
              transition={{
                duration: prefersReducedMotion ? 0 : 0.2,
                ease: m.ease.arrive,
              }}
              stroke="currentColor"
              strokeWidth="1.75"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
          </svg>
        </button>
      </div>

      <AnimatePresence initial={false}>
        {isExpanded && (
          <motion.div
            id={panelId}
            className={s.bodyCollapse}
            initial={
              prefersReducedMotion
                ? { opacity: 0 }
                : { height: 0, opacity: 0 }
            }
            animate={
              prefersReducedMotion
                ? { opacity: 1 }
                : { height: "auto", opacity: 1 }
            }
            exit={
              prefersReducedMotion
                ? { opacity: 0 }
                : { height: 0, opacity: 0 }
            }
            transition={{
              duration: prefersReducedMotion ? 0.08 : 0.22,
              ease: m.ease.arrive,
            }}
          >
            <div className={s.body}>
              <div className={s.histogramPane}>
                <div
                  className={s.histogram}
                  role="group"
                  aria-label="Mana value buckets"
                >
                  {summary.buckets.map((bucket) => {
                    const isActive = activeBucket === bucket.index;
                    const isDim = activeBucket !== null && !isActive;
                    const creaturePx =
                      bucket.creatures > 0
                        ? Math.max(
                            3,
                            Math.round(
                              (bucket.creatures / summary.maxBucketTotal) *
                                MAX_BAR_PX,
                            ),
                          )
                        : 0;
                    const nonCreaturePx =
                      bucket.nonCreatures > 0
                        ? Math.max(
                            3,
                            Math.round(
                              (bucket.nonCreatures / summary.maxBucketTotal) *
                                MAX_BAR_PX,
                            ),
                          )
                        : 0;
                    const totalPx = creaturePx + nonCreaturePx;

                    return (
                      <button
                        key={bucket.index}
                        ref={(el) => {
                          barRefs.current[bucket.index] = el;
                        }}
                        type="button"
                        className={s.bucketBtn}
                        disabled={bucket.total === 0}
                        aria-pressed={isActive}
                        data-active={isActive ? "true" : undefined}
                        data-dim={isDim ? "true" : undefined}
                        aria-label={
                          bucket.total === 0
                            ? `Mana value ${bucket.label}: 0 cards`
                            : `Mana value ${bucket.label}: ${bucket.total} ${bucket.total === 1 ? "card" : "cards"} (${bucket.creatures} creatures, ${bucket.nonCreatures} non-creatures)`
                        }
                        onClick={() =>
                          onSelectBucket(isActive ? null : bucket.index)
                        }
                        onKeyDown={(event) =>
                          handleBarKeyDown(event, bucket.index)
                        }
                      >
                        <div className={s.barTrack}>
                          <span
                            className={s.bucketCount}
                            data-zero={bucket.total === 0 ? "true" : undefined}
                            aria-hidden="true"
                          >
                            {bucket.total}
                          </span>
                          {bucket.total > 0 ? (
                            <div
                              className={s.barStack}
                              style={{ height: `${totalPx}px` }}
                              aria-hidden="true"
                            >
                              {creaturePx > 0 && (
                                <div
                                  className={s.barSegCreatures}
                                  style={{ height: `${creaturePx}px` }}
                                />
                              )}
                              {nonCreaturePx > 0 && (
                                <div
                                  className={s.barSegNonCreatures}
                                  style={{ height: `${nonCreaturePx}px` }}
                                />
                              )}
                            </div>
                          ) : (
                            <div className={s.barZeroRule} aria-hidden="true" />
                          )}
                        </div>
                        <span className={s.bucketLabel} aria-hidden="true">
                          {bucket.label}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className={s.divider} aria-hidden="true" />

              <div className={s.statsPane}>
                <div className={s.kpiGrid}>
                  <div className={s.kpiCell}>
                    <span className={s.kpiLabel}>Avg MV</span>
                    <span className={s.kpiValue}>{avgText}</span>
                  </div>
                  <div className={s.kpiCell}>
                    <span className={s.kpiLabel}>Spells</span>
                    <span className={s.kpiValue}>{summary.spellCount}</span>
                  </div>
                  <div className={s.kpiCell}>
                    <span className={s.kpiLabel}>Lands</span>
                    <span className={s.kpiValue}>{summary.landCount}</span>
                  </div>
                </div>

                <div className={s.pipsSection}>
                  <div className={s.pipsHeader}>
                    <span>Color Pips</span>
                    <span>{formatPipCount(summary.totalPips)} total</span>
                  </div>
                  {summary.pips.length === 0 ? (
                    <span className={s.pipEmptyNote}>No colored mana pips</span>
                  ) : (
                    <div
                      className={
                        useCompactPipGrid ? s.pipsGridCompact : s.pipsList
                      }
                    >
                      {summary.pips.map((pip) => (
                        <div
                          key={pip.color}
                          className={
                            useCompactPipGrid ? s.pipRowCompact : s.pipRow
                          }
                          title={`${pip.color}: ${formatPipCount(pip.count)} pips (${pip.percent}%)`}
                        >
                          <img
                            className={s.pipImg}
                            src={`/mana-symbols/${pip.color}.svg`}
                            alt={pip.color}
                          />
                          <div className={s.pipTrack} aria-hidden="true">
                            <div
                              className={`${s.pipFillBase} ${s.pipFillByColor[pip.color]}`}
                              style={{ width: `${pip.percent}%` }}
                            />
                          </div>
                          <span className={s.pipCount}>
                            <span>{formatPipCount(pip.count)}</span>
                            {!useCompactPipGrid && (
                              <span className={s.pipPercent}>
                                {pip.percent}%
                              </span>
                            )}
                          </span>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
