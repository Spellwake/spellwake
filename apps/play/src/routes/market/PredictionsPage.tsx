import {
  useCallback,
  useDeferredValue,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useReducer,
  useState,
  type ReactElement,
} from "react";
import {
  parseAsArrayOf,
  parseAsBoolean,
  parseAsInteger,
  parseAsString,
  parseAsStringLiteral,
  useQueryStates,
} from "nuqs";
import { AnimatePresence, motion } from "motion/react";
import { Plus } from "@spellwake/ui/icons";
import {
  ActionButton,
  CoinAmount,
  Dialog,
  EmptyState,
  FilterChip,
  FiltersButton,
  QuantityStepper,
  SelectMenu,
  TextField,
} from "@spellwake/ui";
import {
  activeFilterCount,
  buildCardFilterChips,
  CARD_COLORS,
  CARD_FINISHES,
  RARITIES,
  type CardFacets,
  type CardQuery,
} from "../../collection/card-sources";
import { CONSTRUCTED_FORMAT_NAMES } from "../../data/formats";
import { resolveCardDisplayName } from "../../data/card-display-name";
import { useAccountSummary } from "../../data/account";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { InspectorStage, SplitStageSkeleton } from "../../components/stage";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { SetBadge } from "../../components/SetBadge";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import { SortSelector } from "../../components/SortSelector";
import { StageEmpty } from "../../components/StageEmpty";
import { useScryfallSets } from "../../data/scryfall-sets";
import { toArtCropUrl } from "../../data/scryfall-images";
import { CardFace } from "../cards/CardFace";
import { CardFilters } from "../cards/CardFilters";
import { CardPreviewStage } from "../cards/CardPreviewStage";
import { useContentWarningBlurred } from "../cards/card-preview-policy";
import { FilterPanel } from "../cards/FilterPanel";
import * as cardsCss from "../cards/cards.css";
import {
  BET_BLOCK_COPY,
  betStatus,
  entryOf,
  filterPredictions,
  longDay,
  phaseOf,
  predictionSets,
  questionOf,
  questionStatus,
  returnedOf,
  shortDay,
  usd,
  type Prediction,
  type PredictionsSource,
  type ReadyPredictions,
  type Side,
  type SideQuote,
} from "../../market/prediction-sources";
import {
  COIN,
  formatDisplayTreatment,
  MarketInspector,
} from "./ListingDialogs";
import { CreatePredictionDialog } from "./CreatePredictionDialog";
import {
  cardHasHoverFoilStage,
  clearElementTilt,
  unifiedTileTilt,
} from "../cards/card-tilt";
import { useShellLayout } from "../../lib/display-scale";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import * as m from "./market.css";
import * as s from "./predictions.css";

const SCOPES = ["open", "awaiting", "resolved", "bets", "all"] as const;
type Scope = (typeof SCOPES)[number];
const SCOPE_LABELS: Record<Scope, string> = {
  open: "Open",
  awaiting: "Awaiting result",
  resolved: "Resolved",
  bets: "My bets",
  all: "All predictions",
};

const PREDICTION_SORTS = ["deadline-asc", "deadline-desc", "name-asc"] as const;
type PredictionSort = (typeof PREDICTION_SORTS)[number];
const PREDICTION_SORT_LABELS: Record<PredictionSort, string> = {
  "deadline-asc": "Ending soon",
  "deadline-desc": "Ending latest",
  "name-asc": "Card A–Z",
};

function PredictionGridTile({
  prediction,
  index,
  isSelected,
  yesChance,
  noChance,
  setName,
  onSelect,
}: {
  prediction: Prediction;
  index: number;
  isSelected: boolean;
  yesChance: number | null;
  noChance: number | null;
  setName: string | null;
  onSelect: () => void;
}): ReactElement {
  const artRef = useRef<HTMLSpanElement>(null);
  const isFoilCard = cardHasHoverFoilStage(prediction.card);

  useLayoutEffect(() => {
    if (isFoilCard) clearElementTilt(artRef.current);
  }, [isFoilCard]);

  const phase = phaseOf(prediction);
  const resolvedLabel =
    prediction.outcome === "yes"
      ? "Resolved · Yes"
      : prediction.outcome === "no"
        ? "Resolved · No"
        : "Resolved · Void";

  return (
    <motion.button
      type="button"
      className={m.productCard}
      aria-pressed={isSelected}
      initial={{ opacity: 0, y: 10 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{
        duration: 0.24,
        ease: [0.22, 1, 0.36, 1],
        delay: Math.min(index, 12) * 0.025,
      }}
      onClick={onSelect}
      {...unifiedTileTilt(artRef, { scale: 1.03, isFoilCard })}
    >
      <span className={m.productArtBox}>
        <span ref={artRef} className={m.productArtInner}>
          <CardFace
            url={prediction.card.faceUrl}
            backUrl={prediction.card.backUrl ?? null}
            name={prediction.card.name}
            finish={prediction.card.finish}
            setCode={prediction.card.setCode}
            layout={prediction.card.layout}
            collectorNumber={prediction.card.collectorNumber}
            promoTypes={prediction.card.promoTypes}
            borderColor={prediction.card.borderColor ?? null}
            squareCorners={prediction.card.squareCorners === true}
            serialNumber={prediction.card.serialNumber ?? null}
            neonColor={prediction.card.neonColor}
            patternKind={prediction.card.patternKind}
            hideFinishTag
            loading={index < 12 ? "eager" : "lazy"}
          />
        </span>
      </span>

      <span className={s.splitTileBody}>
        <span className={s.splitTileQuestion}>{questionOf(prediction)}</span>
        <span className={s.splitTilePrinting}>
          <SetBadge
            setCode={prediction.card.setCode}
            setName={setName}
            variant="full"
            size="sm"
          />
          {formatDisplayTreatment(prediction.card.finish) && (
            <span>{`· ${formatDisplayTreatment(prediction.card.finish)}`}</span>
          )}
        </span>
      </span>

      {phase === "betting" ? (
        yesChance !== null && noChance !== null ? (
          <span className={s.tileOddsFooter}>
            <span className={s.tileOddsLabels}>
              <span
                className={s.tileOddsYesLabel}
                data-picked={
                  prediction.mine.kind === "bet" &&
                  prediction.mine.side === "yes"
                    ? "true"
                    : undefined
                }
                data-dimmed={
                  prediction.mine.kind === "bet" &&
                  prediction.mine.side === "no"
                    ? "true"
                    : undefined
                }
              >
                {`Yes ${yesChance}%`}
              </span>
              <span
                className={s.tileOddsNoLabel}
                data-picked={
                  prediction.mine.kind === "bet" &&
                  prediction.mine.side === "no"
                    ? "true"
                    : undefined
                }
                data-dimmed={
                  prediction.mine.kind === "bet" &&
                  prediction.mine.side === "yes"
                    ? "true"
                    : undefined
                }
              >
                {`No ${noChance}%`}
              </span>
            </span>
            <span className={s.tileAccentBar} aria-hidden="true">
              <span
                className={s.tileAccentYes}
                data-picked={
                  prediction.mine.kind === "bet" &&
                  prediction.mine.side === "yes"
                    ? "true"
                    : undefined
                }
                data-dimmed={
                  prediction.mine.kind === "bet" &&
                  prediction.mine.side === "no"
                    ? "true"
                    : undefined
                }
                style={{
                  width: `${yesChance}%`,
                }}
              />
              <span
                className={s.tileAccentNo}
                data-picked={
                  prediction.mine.kind === "bet" &&
                  prediction.mine.side === "no"
                    ? "true"
                    : undefined
                }
                data-dimmed={
                  prediction.mine.kind === "bet" &&
                  prediction.mine.side === "yes"
                    ? "true"
                    : undefined
                }
                style={{
                  width: `${noChance}%`,
                }}
              />
            </span>
          </span>
        ) : (
          <span className={s.tileResolvedLine}>Open · No offers yet</span>
        )
      ) : phase === "resolved" ? (
        <span
          className={s.tileResolvedLine}
          data-tone={
            prediction.outcome === "yes" || prediction.outcome === "no"
              ? prediction.outcome
              : undefined
          }
        >
          {resolvedLabel}
        </span>
      ) : (
        <span className={s.tileResolvedLine}>Awaiting result</span>
      )}
    </motion.button>
  );
}

const PREDICTION_CARD_FACETS: CardFacets = {
  formats: CONSTRUCTED_FORMAT_NAMES,
  color: true,
  type: true,
  rarity: true,
  manaValue: true,
  finish: true,
  universesBeyond: true,
};

const queryParsers = {
  scope: parseAsStringLiteral(SCOPES).withDefault("open"),
  sort: parseAsStringLiteral(PREDICTION_SORTS).withDefault("deadline-asc"),
  q: parseAsString.withDefault(""),
  format: parseAsString,
  set: parseAsArrayOf(parseAsString).withDefault([]),
  color: parseAsArrayOf(parseAsStringLiteral(CARD_COLORS)).withDefault([]),
  identity: parseAsBoolean.withDefault(false),
  colorless: parseAsBoolean.withDefault(false),
  type: parseAsArrayOf(parseAsString).withDefault([]),
  rarity: parseAsArrayOf(parseAsStringLiteral(RARITIES)).withDefault([]),
  mvmin: parseAsInteger,
  mvmax: parseAsInteger,
  finish: parseAsStringLiteral(CARD_FINISHES).withDefault("any"),
  ub: parseAsBoolean.withDefault(true),
  prediction: parseAsString,
};

const GAP_COPY = {
  "signed-out": {
    title: "Sign in to make predictions",
  },
  unregistered: {
    title: "Finish creating your account",
  },
} as const;

const SIDE_NAME: Record<Side, string> = { yes: "Yes", no: "No" };
const MAX_SHARES = 100;

/** The scroll body asks for more as its end comes into view. */
function useContinuation(
  body: React.RefObject<HTMLElement | null>,
  onEnd: () => void,
  active: boolean,
) {
  const end = useRef<HTMLDivElement>(null);
  const latest = useRef(onEnd);
  latest.current = onEnd;
  useEffect(() => {
    const node = end.current;
    if (!active || !node || typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) latest.current();
      },
      { root: body.current, rootMargin: "0px 0px 320px 0px" },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [active, body]);
  return end;
}

/**
 * The Prediction inspector, beside the gallery on desktop and in a sheet on
 * mobile: the card over the question asked about it, then the Yes or No side,
 * how many shares, and what they would pay.
 */
function PredictionInspector({
  prediction,
  source,
  artUrl,
}: {
  prediction: Prediction;
  source: ReadyPredictions;
  artUrl: string | null;
}): ReactElement {
  const [shares, setShares] = useState(1);
  const [selectedSide, setSelectedSide] = useState<Side>("yes");

  const id = prediction.id;
  const canBetHere = entryOf(prediction) === "bet";
  const phase = phaseOf(prediction);

  useEffect(() => {
    setShares(1);
    setSelectedSide("yes");
  }, [id]);

  const block = source.betBlock ?? (phase !== "betting" ? "closed" : null);

  const bookSummary =
    (source.quote?.predictionId === id ? source.quote.book : null) ??
    prediction.bookSummary ??
    null;

  const yesCost = bookSummary?.yesPriceCents ?? 50;
  const noCost = bookSummary?.noPriceCents ?? 50;
  const unitCost = selectedSide === "yes" ? yesCost : noCost;
  const maxAffordable =
    source.balance !== null
      ? Math.max(1, Math.min(MAX_SHARES, Math.floor(source.balance / unitCost)))
      : MAX_SHARES;
  const activeShares = Math.max(1, Math.min(maxAffordable, shares));
  const totalCost = activeShares * unitCost;
  const payout = activeShares * 100;
  const profit = payout - totalCost;
  const profitPct = totalCost > 0 ? Math.round((profit / totalCost) * 100) : 0;
  const shortOfCoins = source.balance !== null && totalCost > source.balance;

  const { quoteFor } = source;
  useEffect(() => {
    if (!canBetHere || block || shortOfCoins) {
      quoteFor(null, 0);
      return;
    }
    quoteFor(id, totalCost, unitCost);
  }, [canBetHere, id, block, shortOfCoins, totalCost, unitCost, quoteFor]);

  useEffect(() => () => quoteFor(null, 0), [quoteFor]);

  const quote =
    source.quote &&
    source.quote.predictionId === id &&
    source.quote.amount === totalCost &&
    source.quote.limitCostCoins === unitCost
      ? source.quote
      : null;

  const sideQuote = (side: Side): SideQuote =>
    quote ? quote[side] : { kind: "checking" };

  const activeQuote = sideQuote(selectedSide);

  const { data: accountSummary } = useAccountSummary();
  const atPredictionOrderCap =
    accountSummary?.tradeRestricted === true &&
    (source.openOrders?.length ?? 0) >= 5;

  const canSubmit =
    !source.betPending &&
    !shortOfCoins &&
    !atPredictionOrderCap &&
    activeQuote.kind === "ready";
  const isWaitingForInitialBook =
    bookSummary === null && activeQuote.kind === "checking";
  const buyVisuallyDisabled =
    source.betPending ||
    shortOfCoins ||
    atPredictionOrderCap ||
    isWaitingForInitialBook ||
    activeQuote.kind === "unavailable";

  const handleSubmit = () => {
    if (!canSubmit || activeQuote.kind !== "ready") return;
    source.placeBet(
      prediction.id,
      selectedSide,
      totalCost,
      activeQuote.revision,
      unitCost,
    );
  };

  const question = questionOf(prediction);
  const myBet = prediction.mine.kind === "bet" ? prediction.mine : null;
  const timing = prediction.currentUsd
    ? `Now ${usd(prediction.currentUsd)} · Ends ${shortDay(prediction.deadline)}`
    : `Ends ${shortDay(prediction.deadline)}`;

  const scryfallSets = useScryfallSets();
  const setNameOf = (code: string | null | undefined): string | null => {
    if (!code) return null;
    const lower = code.toLowerCase();
    return (
      scryfallSets.find((entry) => entry.code.toLowerCase() === lower)?.name ??
      null
    );
  };
  const treatment = formatDisplayTreatment(prediction.card.finish);

  return (
    <MarketInspector
      artUrl={artUrl}
      title={question}
      longTitle
      meta={
        <>
          <SetBadge
            setCode={prediction.card.setCode}
            setName={
              prediction.card.setName ?? setNameOf(prediction.card.setCode)
            }
            variant="full"
            size="sm"
          />
          {treatment && <span>{`· ${treatment}`}</span>}
        </>
      }
      art={
        <div className={m.inspectorArtStage}>
          <div className={m.inspectorArtFrame}>
            <CardPreviewStage
              url={prediction.card.faceUrl}
              backUrl={prediction.card.backUrl ?? null}
              name={prediction.card.name}
              finish={prediction.card.finish}
              setCode={prediction.card.setCode}
              layout={prediction.card.layout}
              typeLine={prediction.card.type}
              collectorNumber={prediction.card.collectorNumber}
              promoTypes={prediction.card.promoTypes}
              borderColor={prediction.card.borderColor ?? null}
              squareCorners={prediction.card.squareCorners === true}
              serialNumber={prediction.card.serialNumber ?? null}
              neonColor={prediction.card.neonColor}
              patternKind={prediction.card.patternKind}
              showControls
              hideFinishTag
            />
          </div>
        </div>
      }
    >
      {canBetHere ? (
        <section className={m.tradeSection} aria-label="Buy shares">
          <div className={m.tradeHead}>
            <span className={m.tradeLabel}>Buy shares</span>
            <span className={m.tradeSub}>{timing}</span>
          </div>

          {block ? (
            <p className={m.tradeSub}>{BET_BLOCK_COPY[block]}</p>
          ) : (
            <>
              <div
                className={s.sideSegmented}
                role="group"
                aria-label="Prediction side"
              >
                {(["yes", "no"] as const).map((side) => (
                  <button
                    key={side}
                    type="button"
                    className={s.sideSegment}
                    data-side={side}
                    aria-pressed={selectedSide === side}
                    disabled={source.betPending}
                    onClick={() => {
                      setSelectedSide(side);
                      if (canBetHere && !block) {
                        const nextUnit = side === "yes" ? yesCost : noCost;
                        const nextTotal = activeShares * nextUnit;
                        if (source.balance === null || nextTotal <= source.balance) {
                          quoteFor(id, nextTotal, nextUnit);
                        }
                      }
                    }}
                  >
                    <span>{SIDE_NAME[side]}</span>
                    <span className={s.sideCost}>
                      <img className={m.inlineCoin} src={COIN} alt="" />
                      <span>
                        {(side === "yes" ? yesCost : noCost).toLocaleString()}
                      </span>
                    </span>
                  </button>
                ))}
              </div>

              <QuantityStepper
                label="Shares"
                ariaLabel="Shares"
                decreaseLabel="Decrease shares"
                increaseLabel="Increase shares"
                value={activeShares}
                min={1}
                max={maxAffordable}
                showMax
                disabled={source.betPending}
                onChange={(next) => {
                  setShares(next);
                  if (canBetHere && !block) {
                    const nextTotal = next * unitCost;
                    if (source.balance === null || nextTotal <= source.balance) {
                      quoteFor(id, nextTotal, unitCost);
                    }
                  }
                }}
              />

              <div className={m.splitLedger}>
                <div className={m.splitLedgerRow}>
                  <span>{`If ${SIDE_NAME[selectedSide]} wins`}</span>
                  <CoinAmount
                    className={s.ledgerCoins}
                    amount={payout}
                    iconSrc={COIN}
                  />
                </div>
                <div className={m.splitLedgerRow}>
                  <span>{`Your profit (+${profitPct}%)`}</span>
                  <CoinAmount
                    className={s.ledgerCoins}
                    amount={profit}
                    iconSrc={COIN}
                  />
                </div>
              </div>

              <button
                type="button"
                className={m.inspectorAction}
                disabled={buyVisuallyDisabled}
                aria-busy={
                  !buyVisuallyDisabled && activeQuote.kind !== "ready"
                    ? true
                    : undefined
                }
                onClick={handleSubmit}
              >
                {source.betPending ? (
                  "Submitting…"
                ) : atPredictionOrderCap ? (
                  "5 open orders max"
                ) : isWaitingForInitialBook ? (
                  "Checking…"
                ) : (
                  <>
                    {`Buy ${activeShares.toLocaleString()} ${SIDE_NAME[selectedSide]} for ${totalCost.toLocaleString()}`}
                    <img className={m.inlineCoinBtn} src={COIN} alt="" />
                  </>
                )}
              </button>
            </>
          )}
        </section>
      ) : (
        <section
          className={m.tradeSection}
          aria-label={myBet ? "Your bet" : "Status"}
        >
          <div className={m.tradeHead}>
            <div className={m.tradeCopy}>
              <span className={m.tradeLabel}>
                {myBet ? "Your bet" : "Status"}
              </span>
              <span className={m.tradeSub}>
                {myBet
                  ? phase === "betting"
                    ? timing
                    : betStatus(prediction, myBet)
                  : questionStatus(prediction)}
              </span>
            </div>
            {myBet && (
              <span className={s.betSide} data-side={myBet.side}>
                {SIDE_NAME[myBet.side]}
              </span>
            )}
          </div>

          {(myBet || (phase === "resolved" && prediction.evidence)) && (
            <div className={m.splitLedger}>
              {phase === "resolved" && prediction.evidence && (
                <div className={m.splitLedgerRow}>
                  <span>{`Price on ${shortDay(prediction.evidence.date)}`}</span>
                  <span className={m.splitLedgerVal}>
                    {usd(prediction.evidence.usd)}
                  </span>
                </div>
              )}
              {myBet && (
                <div className={m.splitLedgerRow}>
                  <span>Wagered</span>
                  <CoinAmount
                    className={s.ledgerCoins}
                    amount={myBet.cost}
                    iconSrc={COIN}
                    tone="primary"
                  />
                </div>
              )}
              {myBet && phase !== "awaiting" && (
                <div className={m.splitLedgerRow}>
                  <span>{phase === "betting" ? "If you win" : "Returned"}</span>
                  <CoinAmount
                    className={s.ledgerCoins}
                    amount={
                      phase === "betting" || !prediction.outcome
                        ? myBet.win
                        : returnedOf(myBet, prediction.outcome)
                    }
                    iconSrc={COIN}
                  />
                </div>
              )}
            </div>
          )}

          {phase === "resolved" &&
            prediction.outcome === "void" &&
            prediction.voidReason && (
              <p className={m.tradeSub}>{prediction.voidReason}</p>
            )}

          {phase === "awaiting" && (
            <p className={m.tradeSub}>
              {`Betting closed. Resolves on ${longDay(prediction.deadline)}.`}
            </p>
          )}
        </section>
      )}
    </MarketInspector>
  );
}

/**
 * Market Predictions: search, scope, sort and Create prediction over a gallery
 * of cards with their Yes and No odds, beside Market's two-tone inspector.
 */
export function PredictionsPage({
  source,
}: {
  source: PredictionsSource;
}): ReactElement {
  const [params, setParams] = useQueryStates(queryParsers);
  const [isCreating, setIsCreating] = useState(false);
  const [filterKey, resetDrafts] = useReducer((key: number) => key + 1, 0);
  const [isFilterOpen, setIsFilterOpen] = useState(false);
  const [isInspecting, setIsInspecting] = useState(false);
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
  const createButton = useRef<HTMLButtonElement>(null);
  const filtersButton = useRef<HTMLButtonElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const isCompact = useShellLayout() === "compact";

  const ready = source.status === "ready" ? source : null;
  const scope: Scope = params.scope;
  const sort: PredictionSort = params.sort;
  const query = params.q;
  const cardFilterQuery: CardQuery = {
    search: params.q,
    format: params.format,
    sets: params.set,
    colorMode: params.identity ? "identity" : "color",
    colors: params.color,
    colorless: params.colorless,
    types: params.type,
    rarities: params.rarity,
    manaMin: params.mvmin,
    manaMax: params.mvmax,
    finish: params.finish,
    includeUniversesBeyond: params.ub,
    sort: "name-asc",
  };
  const cardFilterKey = JSON.stringify(cardFilterQuery);
  const deferredFilterKey = useDeferredValue(cardFilterKey);
  const filterCount = activeFilterCount(cardFilterQuery);
  useScrollTopOnChange(scrollRef, `${scope}|${sort}|${cardFilterKey}`);

  const updateFilters = useCallback(
    (next: Partial<CardQuery>) => {
      void setParams({
        ...("search" in next ? { q: next.search || null } : {}),
        ...("format" in next ? { format: next.format ?? null } : {}),
        ...("sets" in next
          ? { set: next.sets?.length ? [...next.sets] : null }
          : {}),
        ...("colorMode" in next
          ? { identity: next.colorMode === "identity" || null }
          : {}),
        ...("colors" in next
          ? { color: next.colors?.length ? [...next.colors] : null }
          : {}),
        ...("colorless" in next ? { colorless: next.colorless || null } : {}),
        ...("types" in next
          ? { type: next.types?.length ? [...next.types] : null }
          : {}),
        ...("rarities" in next
          ? { rarity: next.rarities?.length ? [...next.rarities] : null }
          : {}),
        ...("manaMin" in next ? { mvmin: next.manaMin ?? null } : {}),
        ...("manaMax" in next ? { mvmax: next.manaMax ?? null } : {}),
        ...("finish" in next
          ? { finish: next.finish === "any" ? null : (next.finish ?? null) }
          : {}),
        ...("includeUniversesBeyond" in next
          ? { ub: next.includeUniversesBeyond === false ? false : null }
          : {}),
      });
    },
    [setParams],
  );

  const resetFilters = (): void => {
    resetDrafts();
    updateFilters({
      format: null,
      sets: [],
      colors: [],
      colorless: false,
      types: [],
      rarities: [],
      manaMin: null,
      manaMax: null,
      finish: "any",
      includeUniversesBeyond: true,
    });
  };

  const clearSearchAndFilters = (): void => {
    void setParams({
      q: null,
      format: null,
      set: null,
      color: null,
      identity: null,
      colorless: null,
      type: null,
      rarity: null,
      mvmin: null,
      mvmax: null,
      finish: null,
      ub: null,
    });
  };

  const isExploreBacked =
    scope === "open" ||
    scope === "awaiting" ||
    scope === "resolved" ||
    scope === "all";

  const baseItems = useMemo(() => {
    if (!ready) return [];
    if (scope === "bets") return ready.mine.bets.items;
    if (scope === "open") {
      return ready.explore.items.filter((item) => phaseOf(item) === "betting");
    }
    if (scope === "awaiting") {
      return ready.explore.items.filter((item) => phaseOf(item) === "awaiting");
    }
    if (scope === "resolved") {
      return ready.explore.items.filter((item) => phaseOf(item) === "resolved");
    }
    return ready.explore.items;
  }, [ready, scope]);

  // Searching or filtering Explore loads remaining pages so results cover every prediction.
  const explore = ready?.explore ?? null;
  useEffect(() => {
    if (
      isExploreBacked &&
      explore &&
      (query.trim() || filterCount > 0) &&
      explore.hasMore &&
      !explore.isAppending
    ) {
      explore.loadMore();
    }
  }, [isExploreBacked, explore, query, filterCount]);

  const endRef = useContinuation(
    scrollRef,
    () => explore?.loadMore(),
    isExploreBacked && Boolean(explore?.hasMore),
  );

  const sets = useMemo(() => predictionSets(baseItems), [baseItems]);
  const chips = buildCardFilterChips(cardFilterQuery, sets, updateFilters);

  const shown = useMemo(() => {
    const matched = filterPredictions(
      baseItems,
      JSON.parse(deferredFilterKey) as CardQuery,
    );
    return [...matched].sort((a, b) => {
      if (sort === "deadline-desc") {
        return (
          b.deadline.localeCompare(a.deadline) ||
          a.card.name.localeCompare(b.card.name)
        );
      }
      if (sort === "name-asc") {
        return (
          a.card.name.localeCompare(b.card.name) ||
          a.deadline.localeCompare(b.deadline)
        );
      }
      return (
        a.deadline.localeCompare(b.deadline) ||
        a.card.name.localeCompare(b.card.name)
      );
    });
  }, [baseItems, deferredFilterKey, sort]);

  const selected =
    shown.find((entry) => entry.id === params.prediction) ?? shown[0] ?? null;

  const select = (id: string | null) =>
    void setParams({ prediction: id }, { history: "replace" });

  const completed = ready?.completed ?? null;
  useEffect(() => {
    if (completed?.kind === "created") setIsCreating(false);
    if (completed?.kind === "bet" && isCompact) setIsInspecting(false);
  }, [completed, isCompact]);

  const messages = ready
    ? [
        ...(ready.failure
          ? [
              {
                id: "read",
                tone: "error" as const,
                text: ready.failure,
                onDismiss: ready.dismissFailure,
              },
            ]
          : []),
        ...(ready.commandFailure
          ? [
              {
                id: "command",
                tone: "error" as const,
                text: ready.commandFailure,
                onDismiss: ready.dismissCommandFailure,
              },
            ]
          : []),
        ...(completed
          ? [
              {
                id: "done",
                tone: "success" as const,
                text:
                  completed.kind === "bet"
                    ? "Bet placed."
                    : "Prediction created.",
                onDismiss: ready.dismissCompleted,
              },
            ]
          : []),
      ]
    : [];
  useToastFeedback(messages);

  const isLoading =
    source.status === "loading" ||
    (ready !== null &&
      ((isExploreBacked &&
        ready.explore.state === "loading" &&
        shown.length === 0) ||
        (scope === "bets" && ready.mine.bets.state === "loading")));

  const showDesktopInspector =
    !isCompact && ready !== null && selected !== null;

  const hasSearch = query.trim().length > 0;
  const isFiltered = hasSearch || filterCount > 0;

  const filters = ready ? (
    <CardFilters
      key={filterKey}
      query={cardFilterQuery}
      facets={PREDICTION_CARD_FACETS}
      sets={sets}
      onChange={updateFilters}
    />
  ) : null;

  const selectedCardBlurred = useContentWarningBlurred(
    selected?.card.name ?? "",
  );
  const selectedArtUrl =
    selected && !selectedCardBlurred
      ? (toArtCropUrl(selected.card.faceUrl) ?? selected.card.faceUrl ?? null)
      : null;
  return (
    <section className={m.ledgerPage} aria-label="Predictions" role="region">
      <div
        className={m.toolbar}
        role="toolbar"
        aria-label="Predictions controls"
        aria-controls="market-predictions-grid"
      >
        <div className={m.search}>
          <TextField
            type="search"
            label="Search predictions"
            placeholder="Search predictions…"
            value={query}
            disabled={!ready}
            onValueChange={(value) => void setParams({ q: value || null })}
            hideLabel
            treatment="toolbar"
          />
        </div>
        <FiltersButton
          ref={filtersButton}
          open={isFilterOpen}
          count={filterCount}
          disabled={!ready}
          onClick={() => setIsFilterOpen((open) => !open)}
        />

        <div className={m.toolbarSpacer} aria-hidden="true" />

        <div
          className={m.toolbarActions}
          role="group"
          aria-label="Predictions actions"
        >
          <div className={s.toolbarSelectWrap}>
            <SelectMenu
              label="Filter predictions"
              variant="toolbar"
              value={scope}
              options={SCOPES.map((value) => ({
                value,
                label: SCOPE_LABELS[value],
              }))}
              onValueChange={(value) =>
                void setParams({
                  scope: value === "open" ? null : (value as Scope),
                  prediction: null,
                })
              }
              disabled={!ready}
            />
          </div>
          <div className={s.toolbarSortWrap}>
            <SortSelector
              label="Sort predictions"
              value={sort}
              options={PREDICTION_SORTS.map((value) => ({
                value,
                label: PREDICTION_SORT_LABELS[value],
              }))}
              onValueChange={(value) =>
                void setParams({
                  sort:
                    value === "deadline-asc" ? null : (value as PredictionSort),
                })
              }
              disabled={!ready}
            />
          </div>
          <button
            ref={createButton}
            type="button"
            className={m.primaryPill}
            aria-haspopup="dialog"
            disabled={!ready}
            onClick={() => setIsCreating(true)}
          >
            <Plus className={m.chevronIcon} aria-hidden="true" />
            Create prediction
          </button>
        </div>
      </div>

      {chips.length > 0 && (
        <div
          className={cardsCss.chips}
          aria-label="Active filters"
          role="group"
        >
          <AnimatePresence initial={false}>
            {chips.map((chip) => (
              <FilterChip
                key={chip.key}
                label={chip.label}
                visual={
                  chip.manaSymbol ? (
                    <img src={manaSymbolUrl(chip.manaSymbol)} alt="" />
                  ) : undefined
                }
                onRemove={chip.remove}
              />
            ))}
          </AnimatePresence>
          <button
            type="button"
            className={cardsCss.clearFilters}
            onClick={resetFilters}
          >
            Clear filters
          </button>
        </div>
      )}

      {shown.length === 0 && isLoading ? (
        <SplitStageSkeleton
          label="Loading predictions"
          variant="predictions"
          gridId="market-predictions-grid"
        />
      ) : (
        <div className={showDesktopInspector ? m.splitGrid : m.splitGridSolo}>
          <div
            className={m.productScroll}
            id="market-predictions-grid"
            ref={scrollRef}
          >
            {shown.length > 0 ? (
              <>
                <div
                  className={s.splitTileGrid}
                  role="region"
                  aria-label="Predictions"
                >
                  {shown.map((prediction, index) => {
                    const isSelected =
                      !isCompact && selected?.id === prediction.id;
                    const liveBook =
                      ready?.quote?.predictionId === prediction.id &&
                      ready.quote.book
                        ? ready.quote.book
                        : prediction.bookSummary;
                    return (
                      <PredictionGridTile
                        key={prediction.id}
                        prediction={prediction}
                        index={index}
                        isSelected={isSelected}
                        yesChance={liveBook?.yesChance ?? null}
                        noChance={liveBook?.noChance ?? null}
                        setName={
                          prediction.card.setName ??
                          setNameOf(prediction.card.setCode)
                        }
                        onSelect={() => {
                          select(prediction.id);
                          if (isCompact) setIsInspecting(true);
                        }}
                      />
                    );
                  })}
                </div>
                <div ref={endRef} />
                {isExploreBacked && ready?.explore.isAppending && (
                  <EmblemLoader label="Loading more predictions" size="sm" />
                )}
              </>
            ) : (
              <StageEmpty>
                {source.status === "signed-out" ||
                source.status === "unregistered" ? (
                  <EmptyState {...GAP_COPY[source.status]} />
                ) : source.status === "unavailable" ? (
                  <EmptyState title="Predictions unavailable" />
                ) : isFiltered ? (
                  <EmptyState
                    title="No matching predictions"
                    action={
                      <ActionButton
                        treatment="compact-form"
                        onClick={clearSearchAndFilters}
                      >
                        {hasSearch && filterCount > 0
                          ? "Clear search and filters"
                          : filterCount > 0
                            ? "Clear filters"
                            : "Clear search"}
                      </ActionButton>
                    }
                  />
                ) : scope === "bets" ? (
                  <EmptyState
                    illustration="predictions"
                    title="No bets yet"
                    action={
                      <ActionButton
                        treatment="compact-form"
                        onClick={() => void setParams({ scope: null })}
                      >
                        Explore predictions
                      </ActionButton>
                    }
                  />
                ) : scope === "awaiting" ? (
                  <EmptyState
                    illustration="predictions"
                    title="No predictions awaiting result"
                    action={
                      <ActionButton
                        treatment="compact-form"
                        onClick={() => void setParams({ scope: null })}
                      >
                        View open predictions
                      </ActionButton>
                    }
                  />
                ) : scope === "resolved" ? (
                  <EmptyState
                    illustration="predictions"
                    title="No resolved predictions yet"
                    action={
                      <ActionButton
                        treatment="compact-form"
                        onClick={() => void setParams({ scope: null })}
                      >
                        View open predictions
                      </ActionButton>
                    }
                  />
                ) : (
                  <EmptyState
                    illustration="predictions"
                    title="No predictions yet"
                    action={
                      <ActionButton
                        treatment="compact-form"
                        onClick={() => setIsCreating(true)}
                      >
                        Create prediction
                      </ActionButton>
                    }
                  />
                )}
              </StageEmpty>
            )}
          </div>

          {showDesktopInspector && selected && ready && (
            <InspectorStage
              className={m.inspectorStage}
              label="Selected prediction"
              selectionKey={selected.id}
              covered={isFilterOpen}
            >
              <PredictionInspector
                prediction={selected}
                source={ready}
                artUrl={selectedArtUrl}
              />
            </InspectorStage>
          )}
        </div>
      )}

      {isFilterOpen && filters && !isCompact && (
        <FilterPanel
          onClose={() => {
            setIsFilterOpen(false);
            filtersButton.current?.focus();
          }}
          onReset={resetFilters}
        >
          {filters}
        </FilterPanel>
      )}
      {isCompact && (
        <Dialog
          open={isFilterOpen && !!filters}
          title="Filters"
          onClose={() => setIsFilterOpen(false)}
          actions={
            <ActionButton treatment="compact-form" onClick={resetFilters}>
              Reset filters
            </ActionButton>
          }
        >
          {filters}
        </Dialog>
      )}

      {isCompact && ready && selected && (
        <Dialog
          open={isInspecting}
          title={
            resolveCardDisplayName(selected.card.name, selected.card.flavorName)
              .inlineText
          }
          chrome="bare"
          className={m.inspectorSheet}
          onClose={() => {
            ready.dismissCommandFailure();
            setIsInspecting(false);
          }}
        >
          <PredictionInspector
            prediction={selected}
            source={ready}
            artUrl={selectedArtUrl}
          />
        </Dialog>
      )}

      {ready && isCreating && (
        <CreatePredictionDialog
          open
          source={ready}
          returnFocusRef={createButton}
          onClose={() => {
            ready.dismissCommandFailure();
            setIsCreating(false);
          }}
        />
      )}
    </section>
  );
}
