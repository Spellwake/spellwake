import {
  memo,
  useCallback,
  useDeferredValue,
  useEffect,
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
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { SortSelector } from "../../components/SortSelector";
import { StageEmpty } from "../../components/StageEmpty";
import {
  ActionButton,
  Dialog,
  EmptyState,
  FilterChip,
  FiltersButton,
  NotificationDot,
  TextField,
} from "@spellwake/ui";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import {
  InspectorStage,
  SplitStageSkeleton,
  stageStyles,
  useImageFoldReady,
} from "../../components/stage";
import {
  activeFilterCount,
  buildCardFilterChips,
  CARD_COLORS,
  CARD_FINISHES,
  copiesLabel,
  matchCards,
  NEUTRAL_QUERY,
  ownedSets,
  RARITIES,
  SORTS,
  type CardQuery,
  type CardsSource,
  type OwnedCard,
  type OwnedPrinting,
  type SortKey,
} from "../../collection/card-sources";
import { isFoilFinish } from "../../cosmetics/card-foils";
import { manaSymbolUrl } from "../../data/builder-catalogue";
import { useNewCollectionItems } from "../../collection/use-new-collection-items";
import { useArrival } from "../../lib/arrival";
import { useShellLayout } from "../../lib/display-scale";
import { motionLanguage as m } from "../../lib/motion";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { toArtCropUrl } from "../../data/scryfall-images";
import { resolveCardDisplayName } from "../../data/card-display-name";
import { CardFace, type ArtState } from "./CardFace";
import { CardFilters } from "./CardFilters";
import { FilterPanel } from "./FilterPanel";
import { CardInspector } from "./CardInspector";
import { cardTileTiltHandlers } from "./card-tilt";
import {
  resolveCardFlipPreview,
  useContentWarningBlurred,
} from "./card-preview-policy";
import { CardZoomOverlay, type CardZoomCard } from "./CardZoomOverlay";
import { shell } from "../events/event-dialog.css";
import * as s from "./cards.css";

const ART_FAILED = "Couldn’t load card artwork.";
const GAP_COPY = {
  "signed-out": { title: "Sign in to see your cards" },
  unregistered: { title: "Finish creating your account" },
} as const;

/** Everything the gallery is narrowed and ordered by lives in the address, so returning restores it. */
const queryParsers = {
  q: parseAsString.withDefault(""),
  sort: parseAsStringLiteral(SORTS.map(({ key }) => key)).withDefault(
    "name-asc",
  ),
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
  card: parseAsString,
  printing: parseAsString,
};

function buildCollectionZoomCard(
  card: OwnedCard,
  printing: OwnedPrinting,
): CardZoomCard {
  const display = resolveCardDisplayName(card.name, printing.flavorName);
  const flip = resolveCardFlipPreview({
    url: printing.faceUrl,
    backUrl: printing.backUrl,
    layout: printing.layout,
    rulesText: card.rules,
    name: card.name,
  });
  return {
    url: printing.faceUrl,
    backUrl: flip.backUrl,
    name: display.inlineText,
    rulesText: card.rules,
    finish: printing.finish,
    setCode: printing.setCode,
    collectorNumber: printing.number,
    layout: flip.layout,
    typeLine: card.type,
    promoTypes: printing.promoTypes,
    serialNumber: printing.serialNumber,
    borderColor: printing.borderColor,
    squareCorners: printing.squareCorners,
  };
}

interface CollectionTileProps {
  card: OwnedCard;
  shown: OwnedPrinting;
  index: number;
  isCompact: boolean;
  isChosen: boolean;
  isNew: boolean;
  arrivalDelay: number | null;
  onDismissNew: (id: string) => void;
  onActivateTile: (
    card: OwnedCard,
    shown: OwnedPrinting,
    tileFaceEl: HTMLElement | null,
    forceZoom: boolean,
  ) => void;
}

const CollectionCardTile = memo(function CollectionCardTile({
  card,
  shown,
  index,
  isCompact,
  isChosen,
  isNew,
  arrivalDelay,
  onDismissNew,
  onActivateTile,
}: CollectionTileProps): ReactElement {
  const display = resolveCardDisplayName(card.name, shown.flavorName);
  // Foil cards own their 3D pointer tilt inside `FoilCardCanvas` via the same
  // `@spellwake/game-scene/physical-card` math, so disable CSS tile tilt on
  // foils to guarantee zero double-tilt.
  const isFoil = isFoilFinish(
    shown.finish,
    shown.promoTypes,
    shown.serialNumber,
  );
  const tiltHandlers = useMemo(
    () => cardTileTiltHandlers({ scale: 1.035, disabled: isFoil }),
    [isFoil],
  );

  const findFaceElement = (target: HTMLButtonElement): HTMLElement | null =>
    target.querySelector<HTMLElement>("[data-card-face]");

  return (
    <motion.li
      initial={
        arrivalDelay === null ? false : { opacity: 0, y: m.travel / 2 }
      }
      animate={{ opacity: 1, y: 0 }}
      transition={{
        duration: m.duration.scene,
        ease: m.ease.arrive,
        delay: arrivalDelay ?? 0,
      }}
    >
      <button
        type="button"
        className={s.tile}
        data-card={card.id}
        data-card-tile=""
        // Without a side inspector a tile opens its card instead of staying chosen.
        {...(isCompact ? {} : { "aria-pressed": isChosen })}
        aria-label={`${display.inlineText}, ${card.isUnlimitedBasic ? "Unlimited copies" : copiesLabel(card.copies)}${card.printings.length > 1 ? `, ${card.printings.length} printings` : ""}`}
        onPointerEnter={() => onDismissNew(card.id)}
        onClick={(event) => {
          onDismissNew(card.id);
          onActivateTile(
            card,
            shown,
            findFaceElement(event.currentTarget),
            false,
          );
        }}
        onDoubleClick={(event) => {
          if (isCompact) return;
          onDismissNew(card.id);
          onActivateTile(
            card,
            shown,
            findFaceElement(event.currentTarget),
            true,
          );
        }}
        {...tiltHandlers}
      >
        <span className={s.tileFace}>
          {isNew && (
            <NotificationDot
              placement="corner"
              size="lg"
              className={s.newCardDot}
            />
          )}
          <CardFace
            url={shown.faceUrl}
            name={display.inlineText}
            finish={shown.finish}
            setCode={shown.setCode}
            collectorNumber={shown.number}
            layout={shown.layout}
            promoTypes={shown.promoTypes}
            serialNumber={shown.serialNumber}
            borderColor={shown.borderColor}
            squareCorners={shown.squareCorners}
            loading={index < 12 ? "eager" : "lazy"}
          />
          <span className={s.count} aria-hidden="true">
            {card.isUnlimitedBasic ? (
              <>
                ×<span className={s.infinity}>∞</span>
              </>
            ) : (
              `×${card.copies}`
            )}
          </span>
        </span>
        <span className={s.caption} aria-hidden="true">
          <span className={s.name}>{display.primary}</span>
          {display.oracleSubtitle && (
            <span className={s.oracleSubtitle}>{display.oracleSubtitle}</span>
          )}
        </span>
      </button>
    </motion.li>
  );
});

/**
 * Collection Cards: every owned card once, with its total copies, narrowed by
 * search and filters and ordered by the chosen sort. The inspector shows the
 * chosen card and its owned printings. Nothing here changes what is owned.
 */
export function CardsPage({ source }: { source: CardsSource }): ReactElement {
  const [params, setParams] = useQueryStates(queryParsers);
  const isCompact = useShellLayout() === "compact";
  const [filterKey, resetDrafts] = useReducer((key: number) => key + 1, 0);
  const [isFilterOpen, setIsFilterOpen] = useState(false);
  const [isInspecting, setIsInspecting] = useState(false);
  const [promotedZoom, setPromotedZoom] = useState<{
    card: CardZoomCard;
    sourceElement: HTMLElement | null;
  } | null>(null);
  const [dismissed, setDismissed] = useState<string | null>(null);
  const [artFailed, setArtFailed] = useState(false);
  const searchRegion = useRef<HTMLDivElement>(null);
  const filtersButton = useRef<HTMLButtonElement>(null);
  const scrollRegion = useRef<HTMLDivElement>(null);
  const inspectorContainerRef = useRef<HTMLDivElement>(null);

  const ready = source.status === "ready" ? source : null;
  const facets = ready?.facets;
  // Filters a source cannot honour never narrow it, even from an old address.
  const query: CardQuery = {
    search: params.q,
    sort: params.sort,
    format: facets?.formats?.includes(params.format ?? "")
      ? params.format
      : null,
    sets: params.set,
    colorMode: params.identity ? "identity" : "color",
    colors: facets?.color ? params.color : [],
    colorless: facets?.color ? params.colorless : false,
    types: facets?.type ? params.type : [],
    rarities: facets?.rarity ? params.rarity : [],
    manaMin: facets?.manaValue ? params.mvmin : null,
    manaMax: facets?.manaValue ? params.mvmax : null,
    finish: facets?.finish ? params.finish : "any",
    includeUniversesBeyond: facets?.universesBeyond ? params.ub : true,
  };
  const sorts = SORTS.filter(
    ({ key }) => facets?.manaValue || !key.startsWith("mana"),
  );
  // The query is rebuilt from the address each render, so it is compared by value.
  const queryKey = JSON.stringify(query);
  const deferredQueryKey = useDeferredValue(queryKey);
  useScrollTopOnChange(scrollRegion, queryKey);
  const matches = useMemo(
    () =>
      ready
        ? matchCards(ready.cards, JSON.parse(deferredQueryKey) as CardQuery)
        : [],
    [ready, deferredQueryKey],
  );
  const sets = useMemo(() => ownedSets(ready?.cards ?? []), [ready]);
  const cardInventoryEntries = useMemo(
    () =>
      (ready?.cards ?? []).map((card) => ({ id: card.id, count: card.copies })),
    [ready?.cards],
  );
  const { newIds: newCardIds, dismissItem: dismissNewCard } =
    useNewCollectionItems(
      "cards",
      cardInventoryEntries,
      !!ready && !ready.isUnread && !ready.isAppending,
    );

  // The chosen card stays chosen while it matches; otherwise the first result is.
  const chosen =
    matches.find((match) => match.card.id === params.card) ??
    matches[0] ??
    null;
  const printing: OwnedPrinting | null =
    chosen?.card.printings.find((p) => p.id === params.printing) ??
    chosen?.printing ??
    null;
  const isChosenContentWarningBlurred = useContentWarningBlurred(
    chosen?.card.name ?? "",
  );

  const update = useCallback(
    (next: Partial<CardQuery>) => {
      void setParams({
        ...("search" in next ? { q: next.search || null } : {}),
        ...("sort" in next ? { sort: next.sort } : {}),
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
    update({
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
  const clearAll = (): void => {
    update({ ...NEUTRAL_QUERY, sort: query.sort });
    searchRegion.current?.querySelector("input")?.focus();
  };

  // A newly chosen card scrolls into view without taking keyboard focus.
  const chosenId = chosen?.card.id ?? null;
  useEffect(() => {
    if (!chosenId) return;
    scrollRegion.current
      ?.querySelector<HTMLElement>(`[data-card="${CSS.escape(chosenId)}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [chosenId, query.sort]);
  useEffect(() => setArtFailed(false), [printing?.id]);
  const onArtState = useCallback(
    (state: ArtState) => state === "failed" && setArtFailed(true),
    [],
  );

  const chosenIdRef = useRef(chosenId);
  chosenIdRef.current = chosenId;

  const handleActivateTile = useCallback(
    (
      card: OwnedCard,
      shown: OwnedPrinting,
      tileFaceEl: HTMLElement | null,
      forceZoom: boolean,
    ) => {
      void setParams({ card: card.id, printing: null });
      if (isCompact) {
        setIsInspecting(true);
        return;
      }
      if ((forceZoom || card.id === chosenIdRef.current) && shown.faceUrl) {
        setPromotedZoom({
          card: buildCollectionZoomCard(card, shown),
          sourceElement: tileFaceEl,
        });
      }
    },
    [isCompact, setParams],
  );

  // Keyboard inspection (`I`) lifts the selected card directly from its actual
  // originating tile element (or inspector stage when viewing an alternate printing).
  useEffect(() => {
    if (isCompact || !chosen || !printing || isFilterOpen || promotedZoom) {
      return;
    }
    const handleKeyDown = (event: KeyboardEvent): void => {
      if (
        event.defaultPrevented ||
        event.repeat ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey
      ) {
        return;
      }
      if (event.key.toLowerCase() !== "i") return;
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable)
      ) {
        return;
      }
      if (
        document.querySelector(
          '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"]',
        )
      ) {
        return;
      }
      if (!printing.faceUrl) return;
      event.preventDefault();
      const usingTilePrinting = printing.id === chosen.printing.id;
      const tileFaceEl = usingTilePrinting
        ? (scrollRegion.current?.querySelector<HTMLElement>(
            `[data-card="${CSS.escape(chosen.card.id)}"] [data-card-face]`,
          ) ?? null)
        : null;
      if (tileFaceEl) {
        setPromotedZoom({
          card: buildCollectionZoomCard(chosen.card, printing),
          sourceElement: tileFaceEl,
        });
        return;
      }
      // Delegate to the active inspector CardPreviewStage so it preserves
      // rotation/flip sync and unmounts its live foil stage cleanly.
      const inspectorFrameEl =
        inspectorContainerRef.current?.querySelector<HTMLElement>(
          '[data-card-preview-frame="active"]',
        ) ?? null;
      inspectorFrameEl?.click();
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [isCompact, chosen, printing, isFilterOpen, promotedZoom]);

  const count = activeFilterCount(query);
  const chips = buildCardFilterChips(query, sets, update);

  const isDataLoading =
    matches.length === 0 &&
    (source.status === "loading" ||
      (ready?.isAppending && ready.cards.length === 0));
  const foldUrls = useMemo(
    () => matches.slice(0, 12).map((entry) => entry.printing.faceUrl),
    [matches],
  );
  const foldReady = useImageFoldReady(foldUrls, !isDataLoading, {
    limit: 12,
    timeoutMs: 1200,
  });
  const showSkeleton = isDataLoading || (matches.length > 0 && !foldReady);

  // A dense grid takes a shorter beat between tiles than a list of rows.
  const arrival = useArrival(matches.length > 0 && !showSkeleton, {
    stagger: m.stagger / 2,
    most: 14,
  });
  const failure = ready?.failure ?? null;
  const messages = [
    ...(failure && dismissed !== failure
      ? [{ id: "read", text: failure, onDismiss: () => setDismissed(failure) }]
      : []),
    ...(artFailed && dismissed !== ART_FAILED
      ? [
          {
            id: "art",
            text: ART_FAILED,
            onDismiss: () => setDismissed(ART_FAILED),
          },
        ]
      : []),
  ];
  useToastFeedback(messages);

  const filters =
    ready && facets ? (
      <CardFilters
        key={filterKey}
        query={query}
        facets={facets}
        sets={sets}
        onChange={update}
      />
    ) : null;

  const showDesktopInspector = !isCompact && Boolean(chosen && printing);

  return (
    <section className={stageStyles.page} aria-label="Cards">
      <div className={s.toolbar}>
        <div className={s.search} ref={searchRegion}>
          <TextField
            type="search"
            label="Search cards"
            placeholder="Search cards…"
            value={query.search}
            onValueChange={(value) => update({ search: value })}
            hideLabel
            treatment="toolbar"
          />
        </div>
        <FiltersButton
          ref={filtersButton}
          open={isFilterOpen}
          count={count}
          disabled={!ready}
          onClick={() => setIsFilterOpen((open) => !open)}
        />
        <div className={s.toolbarSpacer} />
        <div className={s.sortWrap}>
          <SortSelector
            value={query.sort}
            options={sorts.map(({ key, label }) => ({ value: key, label }))}
            onValueChange={(value) => update({ sort: value as SortKey })}
            disabled={!ready}
          />
        </div>
      </div>
      {chips.length > 0 && (
        <div className={s.chips} aria-label="Active filters" role="group">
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
            className={s.clearFilters}
            onClick={resetFilters}
          >
            Clear filters
          </button>
        </div>
      )}

      {showSkeleton ? (
        <SplitStageSkeleton label="Loading cards" variant="cards" />
      ) : (
        <div
          className={
            showDesktopInspector
              ? stageStyles.splitGrid
              : stageStyles.splitGridSolo
          }
        >
          {matches.length > 0 ? (
            <div
              ref={scrollRegion}
              className={stageStyles.scroll}
              role="region"
              aria-label="Card gallery"
              tabIndex={-1}
            >
              <ul className={s.grid}>
                {matches.map(({ card, printing: shown }, index) => (
                  <CollectionCardTile
                    key={card.id}
                    card={card}
                    shown={shown}
                    index={index}
                    isCompact={isCompact}
                    isChosen={card.id === chosen?.card.id}
                    isNew={newCardIds.has(card.id)}
                    arrivalDelay={arrival.delayOf(index)}
                    onDismissNew={dismissNewCard}
                    onActivateTile={handleActivateTile}
                  />
                ))}
              </ul>
              {ready?.isAppending && (
                <EmblemLoader label="Loading more cards" size="sm" />
              )}
            </div>
          ) : (
            <StageEmpty>
              {source.status === "signed-out" ||
              source.status === "unregistered" ? (
                <EmptyState {...GAP_COPY[source.status]} />
              ) : source.status === "unavailable" || ready?.isUnread ? null : ready &&
                ready.cards.length > 0 ? (
                <EmptyState
                  title="No matching cards"
                  action={
                    <ActionButton treatment="compact-form" onClick={clearAll}>
                      Clear search and filters
                    </ActionButton>
                  }
                />
              ) : (
                <EmptyState title="No cards yet" />
              )}
            </StageEmpty>
          )}

          {showDesktopInspector && chosen && printing && (
            <div ref={inspectorContainerRef} style={{ display: "contents" }}>
              <InspectorStage
                className={s.inspectorFrame}
                label="Card details"
                backdropArtUrl={
                  isChosenContentWarningBlurred
                    ? null
                    : toArtCropUrl(printing.faceUrl)
                }
                selectionKey={chosen.card.id}
                covered={isFilterOpen}
              >
                <CardInspector
                  card={chosen.card}
                  printing={printing}
                  onChoosePrinting={(next) =>
                    void setParams({ card: chosen.card.id, printing: next.id })
                  }
                  onArtState={onArtState}
                />
              </InspectorStage>
            </div>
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
          className={shell}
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
      {isCompact &&
        chosen &&
        printing &&
        (() => {
          const chosenDisplay = resolveCardDisplayName(
            chosen.card.name,
            printing.flavorName,
          );
          const countText = chosen.card.isUnlimitedBasic
            ? "Unlimited copies"
            : copiesLabel(chosen.card.copies);
          return (
            <Dialog
              open={isInspecting}
              className={`${shell} ${s.inspectorDialog}`}
              title={chosenDisplay.primary}
              subtitle={
                chosenDisplay.oracleSubtitle
                  ? `${chosenDisplay.oracleSubtitle} · ${countText}`
                  : countText
              }
              onClose={() => setIsInspecting(false)}
            >
              <CardInspector
                card={chosen.card}
                printing={printing}
                inDialog
                onChoosePrinting={(next) =>
                  void setParams({ card: chosen.card.id, printing: next.id })
                }
                onArtState={onArtState}
              />
            </Dialog>
          );
        })()}
      <CardZoomOverlay
        card={promotedZoom?.card ?? null}
        origin={null}
        sourceElement={promotedZoom?.sourceElement ?? null}
        onClose={() => setPromotedZoom(null)}
      />
    </section>
  );
}
