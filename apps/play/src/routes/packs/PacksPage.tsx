import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { useNavigate } from "react-router-dom";
import {
  parseAsBoolean,
  parseAsString,
  parseAsStringLiteral,
  useQueryState,
} from "nuqs";
import { AnimatePresence, useReducedMotion } from "motion/react";
import { preloadPackStage } from "@spellwake/booster-pack";
import { Play, SlidersHorizontal } from "@spellwake/ui/icons";
import {
  ActionButton,
  Dialog,
  EmptyState,
  FilterChip,
  NotificationDot,
  SelectMenu,
  SettingSwitch,
  isLongOptionList,
  TextField,
} from "@spellwake/ui";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import {
  BrowseTile,
  InspectorStage,
  SealedPreviewStage,
  SplitStageSkeleton,
  stageStyles,
  useSignalFoldReady,
} from "../../components/stage";
import {
  PRODUCT_CATEGORIES,
  ProductTypeSelector,
} from "../../components/ProductTypeSelector";
import { SetBadge } from "../../components/SetBadge";
import { stripLeadingSetName } from "../../data/sealed-product-name";
import { SortSelector } from "../../components/SortSelector";
import { StageEmpty } from "../../components/StageEmpty";
import {
  PRODUCT_CATEGORY_LABELS,
  type ProductCategory,
} from "../../market/supply-sources";
import { isUniversesBeyondSet } from "../../data/universes-beyond";
import { FilterPanel } from "../cards/FilterPanel";
import { packsLabel, type PacksSource } from "../../collection/pack-sources";
import { useNewCollectionItems } from "../../collection/use-new-collection-items";
import { useShellLayout } from "../../lib/display-scale";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { PackOpening } from "./PackOpening";
import {
  classifyMtgjsonProductLine,
  resolveSealedModelKind,
} from "@spellwake/sealed-products";
import { SealedProductStill } from "./SealedProductStill";
import { useSetShowcaseArt } from "./pack-assets";
import * as s from "./packs.css";
import * as cards from "../cards/cards.css";

const ALL_SETS = "All sets";
const GAP_COPY = {
  "signed-out": { title: "Sign in to see your packs" },
  unregistered: { title: "Finish creating your account" },
} as const;

const PACK_SORTS = [
  "name-asc",
  "name-desc",
  "set-asc",
  "set-desc",
  "owned-desc",
  "owned-asc",
] as const;
type PackSort = (typeof PACK_SORTS)[number];

const PACK_SORT_LABELS: Record<PackSort, string> = {
  "name-asc": "Name A–Z",
  "name-desc": "Name Z–A",
  "set-asc": "Set A–Z",
  "set-desc": "Set Z–A",
  "owned-desc": "Owned most–least",
  "owned-asc": "Owned least–most",
};

function classifyOwnedPack(product: string): Exclude<ProductCategory, "all"> {
  const lower = product.toLowerCase();
  if (
    lower.includes("box") ||
    lower.includes("display") ||
    lower.includes("carton") ||
    lower.includes("case")
  ) {
    if (lower.includes("box set")) return "special";
    return "boxes";
  }
  if (
    lower.includes("bundle") ||
    lower.includes("prerelease") ||
    lower.includes("fat pack") ||
    lower.includes("gift edition")
  ) {
    return "bundles";
  }
  if (
    lower.includes("commander") ||
    lower.includes("precon") ||
    lower.includes("starter") ||
    lower.includes("challenger") ||
    lower.includes("deck")
  ) {
    return "precons";
  }
  if (
    lower.includes("secret lair") ||
    lower.includes("from the vault") ||
    lower.includes("spellbook") ||
    lower.includes("anthology") ||
    lower.includes("collector's edition")
  ) {
    return "special";
  }
  return "boosters";
}

/**
 * Collection Packs: all owned sealed products, searched and narrowed by
 * product type and set, with sorting and borderless pack opening.
 */
export function PacksPage({ source }: { source: PacksSource }): ReactElement {
  const filterId = useId();
  const navigate = useNavigate();
  const [query, setQuery] = useQueryState("q", parseAsString.withDefault(""));
  const [setName, setSetName] = useQueryState("set", parseAsString);
  const [category, setCategory] = useQueryState(
    "category",
    parseAsStringLiteral(PRODUCT_CATEGORIES).withDefault("all"),
  );
  const [includeUniversesBeyond, setIncludeUniversesBeyond] = useQueryState(
    "ub",
    parseAsBoolean.withDefault(true),
  );
  const [sort, setSort] = useQueryState(
    "sort",
    parseAsStringLiteral(PACK_SORTS).withDefault("name-asc"),
  );
  const [isFilterOpen, setIsFilterOpen] = useState(false);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const isCompact = useShellLayout() === "compact";
  const searchRegion = useRef<HTMLDivElement>(null);
  const filtersButton = useRef<HTMLButtonElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  useScrollTopOnChange(
    scrollRef,
    `${query}|${setName ?? ""}|${category}|${includeUniversesBeyond}|${sort}`,
  );
  const ready = source.status === "ready" ? source : null;
  // Only packs that can be opened now: those in a trade or listed are not counted.
  const packs = useMemo(
    () => (ready?.packs ?? []).filter((pack) => pack.available > 0),
    [ready?.packs],
  );
  // The set menu lists the sets owned, and stays the same while searching.
  const sets = useMemo(() => {
    const codesByName = new Map<string, Set<string>>();
    for (const pack of packs) {
      const codes = codesByName.get(pack.setName) ?? new Set<string>();
      if (pack.setCode) codes.add(pack.setCode);
      codesByName.set(pack.setName, codes);
    }
    return codesByName;
  }, [packs]);
  const chosenSet = setName && sets.has(setName) ? setName : null;
  const needle = query.trim().toLowerCase();
  const visible = useMemo(() => {
    const filtered = packs.filter(
      (pack) =>
        (includeUniversesBeyond ||
          !isUniversesBeyondSet({
            code: pack.setCode,
            name: pack.setName,
            product: pack.product,
          })) &&
        (chosenSet === null || pack.setName === chosenSet) &&
        (category === "all" || classifyOwnedPack(pack.product) === category) &&
        [pack.setName, pack.product, pack.setCode ?? ""].some((text) =>
          text.toLowerCase().includes(needle),
        ),
    );
    return [...filtered].sort((a, b) => {
      if (sort === "name-desc") return b.product.localeCompare(a.product);
      if (sort === "set-asc")
        return (
          a.setName.localeCompare(b.setName) ||
          a.product.localeCompare(b.product)
        );
      if (sort === "set-desc")
        return (
          b.setName.localeCompare(a.setName) ||
          a.product.localeCompare(b.product)
        );
      if (sort === "owned-desc")
        return b.available - a.available || a.product.localeCompare(b.product);
      if (sort === "owned-asc")
        return a.available - b.available || a.product.localeCompare(b.product);
      return a.product.localeCompare(b.product);
    });
  }, [packs, includeUniversesBeyond, chosenSet, category, needle, sort]);
  const selected =
    visible.find((pack) => pack.id === selectedId) ?? visible[0] ?? null;
  const selectedShowcase = useSetShowcaseArt(
    selected?.setCode ?? null,
    Boolean(selected),
  );
  const filterCount =
    (category !== "all" ? 1 : 0) +
    (chosenSet !== null ? 1 : 0) +
    (!includeUniversesBeyond ? 1 : 0);
  const isFiltered = needle !== "" || filterCount > 0;
  const opening = ready?.opening ?? null;
  const packInventoryEntries = useMemo(
    () => packs.map((pack) => ({ id: pack.id, count: pack.available })),
    [packs],
  );
  const { newIds: newPackIds, dismissItem: dismissNewPack } =
    useNewCollectionItems("packs", packInventoryEntries, !!ready && !ready.isUnread);
  // Fetch the 3D opening once the library has settled, so Open pack starts at once.
  const reduce = useReducedMotion() ?? false;
  const canOpen = !!ready?.canOpen && packs.some((pack) => pack.available > 0);
  useEffect(() => {
    if (reduce || !canOpen) return;
    const timer = window.setTimeout(preloadPackStage, 1200);
    return () => window.clearTimeout(timer);
  }, [reduce, canOpen]);
  const openingPack = packs.find((pack) => pack.id === opening?.packId);

  function resetFilters(): void {
    void setSetName(null);
    void setCategory(null);
    void setIncludeUniversesBeyond(null);
  }

  function clearFilters(): void {
    void setQuery(null);
    resetFilters();
    searchRegion.current?.querySelector("input")?.focus();
  }

  const chips: { key: string; label: string; remove: () => void }[] = [
    ...(!includeUniversesBeyond
      ? [
          {
            key: "ub",
            label: "No Universes Beyond",
            remove: () => void setIncludeUniversesBeyond(null),
          },
        ]
      : []),
    ...(category !== "all"
      ? [
          {
            key: "category",
            label: PRODUCT_CATEGORY_LABELS[category],
            remove: () => void setCategory(null),
          },
        ]
      : []),
    ...(chosenSet !== null
      ? [
          {
            key: "set",
            label: chosenSet,
            remove: () => void setSetName(null),
          },
        ]
      : []),
  ];

  const filters = ready ? (
    <>
      <section className={cards.facet} aria-labelledby={`${filterId}-ub`}>
        <div className={cards.facetSwitchRow}>
          <label
            className={cards.facetSwitchLabel}
            id={`${filterId}-ub`}
            htmlFor={`${filterId}-ub-switch`}
          >
            Universes Beyond
          </label>
          <SettingSwitch
            id={`${filterId}-ub-switch`}
            label="Universes Beyond"
            checked={includeUniversesBeyond}
            onCheckedChange={(ub) =>
              void setIncludeUniversesBeyond(ub ? null : false)
            }
          />
        </div>
      </section>
      <section className={cards.facet} aria-labelledby={`${filterId}-category`}>
        <h3 className={cards.facetLabel} id={`${filterId}-category`}>
          Product type
        </h3>
        <div>
          <ProductTypeSelector
            value={category}
            onValueChange={(value) =>
              void setCategory(value === "all" ? null : value)
            }
          />
        </div>
      </section>
      <section className={cards.facet} aria-labelledby={`${filterId}-set`}>
        <h3 className={cards.facetLabel} id={`${filterId}-set`}>
          Set
        </h3>
        <div>
          <SelectMenu
            label="Set"
            searchable={isLongOptionList(sets.size)}
            value={chosenSet ?? ALL_SETS}
            options={[
              { value: ALL_SETS, label: ALL_SETS },
              ...Array.from(sets, ([name, codes]) => ({
                value: name,
                label: name,
                keywords: [...codes].join(" "),
              })),
            ]}
            onValueChange={(value) =>
              void setSetName(value === ALL_SETS ? null : value)
            }
          />
        </div>
      </section>
    </>
  ) : null;

  const showDesktopInspector = !isCompact && Boolean(selected);

  useToastFeedback(
    ready?.notice
      ? [
          {
            id: "packs-notice",
            text: ready.notice,
            onDismiss: ready.dismissNotice,
          },
        ]
      : source.status === "unavailable"
        ? [{ id: "packs-unavailable", text: "Couldn’t load packs." }]
        : [],
  );

  const isDataLoading =
    source.status === "loading" ||
    (ready?.isAppending && ready.packs.length === 0);
  const firstFoldIds = useMemo(
    () => visible.slice(0, 6).map((pack) => pack.id),
    [visible],
  );
  const [readyFoldIds, setReadyFoldIds] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const markStillReady = useCallback((id: string) => {
    setReadyFoldIds((prev) => {
      if (prev.has(id)) return prev;
      const next = new Set(prev);
      next.add(id);
      return next;
    });
  }, []);
  const readyFoldCount = useMemo(
    () =>
      firstFoldIds.reduce(
        (acc, id) => acc + (readyFoldIds.has(id) ? 1 : 0),
        0,
      ),
    [firstFoldIds, readyFoldIds],
  );
  const foldReady = useSignalFoldReady(
    firstFoldIds.length,
    readyFoldCount,
    !isDataLoading,
    3500,
  );
  const showSkeletonOverlay =
    !isDataLoading && firstFoldIds.length > 0 && !foldReady;

  return (
    <section className={stageStyles.page} aria-labelledby="packs-heading">
      <h1
        id="packs-heading"
        className={s.srOnly}
        tabIndex={-1}
        data-packs-heading=""
      >
        Packs
      </h1>
      <div className={s.toolbar}>
        <div className={s.search} ref={searchRegion}>
          <TextField
            type="search"
            label="Search sets and products"
            placeholder="Search sets and products…"
            value={query}
            onValueChange={(value) => void setQuery(value || null)}
            hideLabel
            treatment="compact-form"
          />
        </div>
        <button
          ref={filtersButton}
          type="button"
          className={cards.filtersButton}
          aria-expanded={isFilterOpen}
          aria-haspopup="dialog"
          disabled={!ready}
          onClick={() => setIsFilterOpen((open) => !open)}
        >
          <SlidersHorizontal className={cards.chevron} aria-hidden="true" />
          <span>Filters</span>
          {filterCount > 0 && (
            <span className={cards.filtersCount}>{filterCount}</span>
          )}
        </button>
        <div className={s.filterControls}>
          <div className={cards.sortWrap}>
            <SortSelector
              value={sort}
              options={PACK_SORTS.map((value) => ({
                value,
                label: PACK_SORT_LABELS[value],
              }))}
              onValueChange={(value) =>
                void setSort(value === "name-asc" ? null : value)
              }
              disabled={!ready}
            />
          </div>
        </div>
      </div>

      {chips.length > 0 && (
        <div className={cards.chips} aria-label="Active filters" role="group">
          <AnimatePresence initial={false}>
            {chips.map((chip) => (
              <FilterChip
                key={chip.key}
                label={chip.label}
                onRemove={chip.remove}
              />
            ))}
          </AnimatePresence>
          <button
            type="button"
            className={cards.clearFilters}
            onClick={resetFilters}
          >
            Clear filters
          </button>
        </div>
      )}

      {isDataLoading ? (
        <SplitStageSkeleton label="Loading packs" variant="wide" />
      ) : (
      <div
        style={{
          position: "relative",
          flex: 1,
          minHeight: 0,
          display: "flex",
          flexDirection: "column",
        }}
      >
      {showSkeletonOverlay && (
        <div
          style={{
            position: "absolute",
            inset: 0,
            zIndex: 2,
            display: "flex",
            flexDirection: "column",
          }}
        >
          <SplitStageSkeleton label="Loading packs" variant="wide" />
        </div>
      )}
      <div
        className={
          showDesktopInspector
            ? stageStyles.splitGrid
            : stageStyles.splitGridSolo
        }
        aria-hidden={showSkeletonOverlay || undefined}
        inert={showSkeletonOverlay || undefined}
        style={
          showSkeletonOverlay
            ? { opacity: 0, pointerEvents: "none" }
            : undefined
        }
      >
        {visible.length > 0 ? (
          <div
            ref={scrollRef}
            className={stageStyles.scroll}
            role="region"
            aria-label="Pack library"
            tabIndex={-1}
          >
            <ul className={stageStyles.grid}>
              {visible.map((pack, index) => {
                const isSelected = selected?.id === pack.id;
                return (
                  <li key={pack.id} className={s.tile}>
                    <BrowseTile
                      selected={isSelected}
                      onPointerEnter={() => dismissNewPack(pack.id)}
                      onClick={(event) => {
                        dismissNewPack(pack.id);
                        setSelectedId(pack.id);
                        if (
                          isCompact &&
                          ready?.canOpen &&
                          pack.available >= 1 &&
                          !opening
                        ) {
                          opener.current = event.currentTarget;
                          ready.open(pack.id);
                        }
                      }}
                      artOverlay={
                        newPackIds.has(pack.id) ? (
                          <NotificationDot
                            placement="corner"
                            size="lg"
                            className={s.newPackDot}
                          />
                        ) : undefined
                      }
                      art={(() => {
                        const productLine =
                          pack.productLine ??
                          classifyMtgjsonProductLine(
                            undefined,
                            undefined,
                            pack.product,
                          );
                        const modelKind =
                          pack.modelKind ??
                          resolveSealedModelKind(productLine, pack.product);
                        return (
                          <SealedProductStill
                            setCode={pack.setCode ?? "MTG"}
                            setName={pack.setName}
                            title={pack.product}
                            productLine={productLine}
                            modelKind={modelKind}
                            artUrl={pack.keyArtUrl ?? null}
                            packCount={pack.packCount ?? null}
                            eager={index < 12}
                            onReady={
                              index < 6 && !foldReady
                                ? () => markStillReady(pack.id)
                                : undefined
                            }
                          />
                        );
                      })()}
                    >
                      <span className={s.tileFooterRow}>
                        <span className={stageStyles.tileBody}>
                          <span className={stageStyles.tileTitle}>
                            {pack.setName}
                          </span>
                          <span className={stageStyles.tileMeta}>
                            {stripLeadingSetName(pack.setName, pack.product)}
                          </span>
                        </span>
                        <span className={s.packQtyBadge} aria-hidden="true">
                          ×{pack.available}
                        </span>
                      </span>
                      <span className={s.srOnly}>
                        {packsLabel(pack.available)}
                      </span>
                    </BrowseTile>
                  </li>
                );
              })}
            </ul>
          </div>
        ) : (
          <StageEmpty>
            {source.status === "signed-out" ||
            source.status === "unregistered" ? (
              <EmptyState {...GAP_COPY[source.status]} />
            ) : source.status === "unavailable" ||
              ready?.isUnread ? null : isFiltered && packs.length > 0 ? (
              <EmptyState
                title="No matching packs"
                action={
                  <ActionButton
                    treatment="compact-form"
                    onClick={clearFilters}
                  >
                    Clear filters
                  </ActionButton>
                }
              />
            ) : (
              <EmptyState
                title="No packs yet"
                action={
                  <ActionButton
                    treatment="compact-form"
                    onClick={() => void navigate("/market/supply")}
                  >
                    Go to Supply
                  </ActionButton>
                }
              />
            )}
          </StageEmpty>
        )}

        {showDesktopInspector && selected && (
          <InspectorStage
            label="Pack details"
            backdropArtUrl={selected.keyArtUrl ?? selectedShowcase.artUrl}
            selectionKey={selected.id}
            covered={isFilterOpen}
          >
            <div className={stageStyles.inspectorBody}>
              {(() => {
                const productLine =
                  selected.productLine ??
                  classifyMtgjsonProductLine(
                    undefined,
                    undefined,
                    selected.product,
                  );
                const modelKind =
                  selected.modelKind ??
                  resolveSealedModelKind(productLine, selected.product);
                return (
                  <SealedPreviewStage
                    setCode={selected.setCode ?? "MTG"}
                    setName={selected.setName}
                    title={selected.product}
                    productLine={productLine}
                    modelKind={modelKind}
                    artUrl={selected.keyArtUrl ?? null}
                    packCount={selected.packCount ?? null}
                  />
                );
              })()}
              <header className={stageStyles.inspectorHeader}>
                <p className={stageStyles.inspectorEyebrow}>
                  <SetBadge
                    setCode={selected.setCode}
                    setName={selected.setName}
                    variant="full"
                    size="sm"
                  />
                </p>
                <div className={s.inspectorTitleRow}>
                  <h2 className={stageStyles.inspectorTitle}>
                    {stripLeadingSetName(selected.setName, selected.product)}
                  </h2>
                  <span
                    className={s.packQtyBadge}
                    aria-label={packsLabel(selected.available)}
                  >
                    ×{selected.available}
                  </span>
                </div>
              </header>
              <button
                type="button"
                className={stageStyles.primaryPillAction}
                aria-label={`Open a ${selected.product}`}
                disabled={
                  !ready?.canOpen || selected.available < 1 || !!opening
                }
                onClick={(event) => {
                  opener.current = event.currentTarget;
                  ready?.open(selected.id);
                }}
              >
                <Play
                  size={15}
                  fill="currentColor"
                  aria-hidden="true"
                  style={{ display: "block", flexShrink: 0, transform: "translateY(-0.5px)" }}
                />
                <span>Open pack</span>
              </button>
            </div>
          </InspectorStage>
        )}
      </div>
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
      {opening && ready && (
        <PackOpening
          opening={opening}
          setName={openingPack?.setName}
          setCode={openingPack?.setCode ?? null}
          artUrl={openingPack?.keyArtUrl ?? null}
          canOpenAnother={
            !!openingPack && openingPack.available > 0 && ready.canOpen
          }
          onCheck={ready.checkOpening}
          onClose={ready.closeOpening}
          onOpenAnother={() => {
            const packId = opening.packId;
            ready.closeOpening();
            ready.open(packId);
          }}
          returnFocusRef={opener}
        />
      )}
    </section>
  );
}
