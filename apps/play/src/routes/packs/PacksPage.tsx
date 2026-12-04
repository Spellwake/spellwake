import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { useNavigate } from "react-router-dom";
import { parseAsString, parseAsStringLiteral, useQueryState } from "nuqs";
import { motion, useReducedMotion } from "motion/react";
import { preloadPackStage } from "@spellwake/booster-pack";
import { Play } from "@spellwake/ui/icons";
import {
  ActionButton,
  EmptyState,
  FeedbackMessages,
  SelectMenu,
  TextField,
} from "@spellwake/ui";
import {
  BrowseTile,
  InspectorStage,
  SealedPreviewStage,
  stageStyles,
} from "../../components/stage";
import {
  PRODUCT_CATEGORIES,
  ProductTypeSelector,
} from "../../components/ProductTypeSelector";
import { SortSelector } from "../../components/SortSelector";
import { StageEmpty } from "../../components/StageEmpty";
import type { ProductCategory } from "../../market/supply-sources";
import { packsLabel, type PacksSource } from "../../collection/pack-sources";
import { useShellLayout } from "../../lib/display-scale";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { PackOpening } from "./PackOpening";
import { SealedProductStill } from "./SealedProductStill";
import { useSetShowcaseArt } from "./pack-assets";
import * as s from "./packs.css";
import * as cards from "../cards/cards.css";

const ALL_SETS = "All sets";
const STAGGERED_TILES = 8;
const LOADING_TILES = 4;
const GAP_COPY = {
  "signed-out": {
    title: "Sign in to see your packs",
    description: "Your packs are saved to your account.",
  },
  unregistered: {
    title: "Finish creating your account",
    description: "Choose a username to start collecting.",
  },
} as const;

const PACK_SORTS = ["name-asc", "name-desc", "owned-desc", "set-asc"] as const;
type PackSort = (typeof PACK_SORTS)[number];

const PACK_SORT_LABELS: Record<PackSort, string> = {
  "name-asc": "Name (A–Z)",
  "name-desc": "Name (Z–A)",
  "owned-desc": "Most owned",
  "set-asc": "Set (A–Z)",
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
  const navigate = useNavigate();
  const [query, setQuery] = useQueryState("q", parseAsString.withDefault(""));
  const [setName, setSetName] = useQueryState("set", parseAsString);
  const [category, setCategory] = useQueryState(
    "category",
    parseAsStringLiteral(PRODUCT_CATEGORIES).withDefault("all"),
  );
  const [sort, setSort] = useQueryState(
    "sort",
    parseAsStringLiteral(PACK_SORTS).withDefault("name-asc"),
  );
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const isCompact = useShellLayout() === "compact";
  const searchRegion = useRef<HTMLDivElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  useScrollTopOnChange(
    scrollRef,
    `${query}|${setName ?? ""}|${category}|${sort}`,
  );
  const ready = source.status === "ready" ? source : null;
  // Only packs that can be opened now: those in a trade or listed are not counted.
  const packs = useMemo(
    () => (ready?.packs ?? []).filter((pack) => pack.available > 0),
    [ready?.packs],
  );
  // The set menu lists the sets owned, and stays the same while searching.
  const sets = useMemo(
    () => [...new Set(packs.map((pack) => pack.setName))],
    [packs],
  );
  const chosenSet = setName && sets.includes(setName) ? setName : null;
  const needle = query.trim().toLowerCase();
  const visible = useMemo(() => {
    const filtered = packs.filter(
      (pack) =>
        (chosenSet === null || pack.setName === chosenSet) &&
        (category === "all" || classifyOwnedPack(pack.product) === category) &&
        [pack.setName, pack.product, pack.setCode ?? ""].some((text) =>
          text.toLowerCase().includes(needle),
        ),
    );
    return [...filtered].sort((a, b) => {
      if (sort === "name-desc") return b.product.localeCompare(a.product);
      if (sort === "owned-desc")
        return b.available - a.available || a.product.localeCompare(b.product);
      if (sort === "set-asc")
        return (
          a.setName.localeCompare(b.setName) ||
          a.product.localeCompare(b.product)
        );
      return a.product.localeCompare(b.product);
    });
  }, [packs, chosenSet, category, needle, sort]);
  const selected =
    visible.find((pack) => pack.id === selectedId) ?? visible[0] ?? null;
  const selectedShowcase = useSetShowcaseArt(
    selected?.setCode ?? null,
    Boolean(selected),
  );
  const isFiltered = needle !== "" || chosenSet !== null || category !== "all";
  const opening = ready?.opening ?? null;
  // Fetch the 3D opening once the library has settled, so Open pack starts at once.
  const reduce = useReducedMotion() ?? false;
  const canOpen = !!ready?.canOpen && packs.some((pack) => pack.available > 0);
  useEffect(() => {
    if (reduce || !canOpen) return;
    const timer = window.setTimeout(preloadPackStage, 1200);
    return () => window.clearTimeout(timer);
  }, [reduce, canOpen]);
  const openingPack = packs.find((pack) => pack.id === opening?.packId);

  function clearFilters(): void {
    void setQuery(null);
    void setSetName(null);
    void setCategory(null);
    searchRegion.current?.querySelector("input")?.focus();
  }

  const showDesktopInspector = !isCompact && Boolean(selected);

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
        <div className={s.filterControls}>
          <div className={s.filterSelect}>
            <ProductTypeSelector
              value={category}
              onValueChange={(value) =>
                void setCategory(value === "all" ? null : value)
              }
              disabled={!ready}
            />
          </div>
          <div className={s.filterSelect}>
            <SelectMenu
              label="Set"
              value={chosenSet ?? ALL_SETS}
              options={[ALL_SETS, ...sets].map((value) => ({
                value,
                label: value,
              }))}
              onValueChange={(value) =>
                void setSetName(value === ALL_SETS ? null : value)
              }
              disabled={!ready}
            />
          </div>
          <div className={s.filterSelect}>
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

      <div
        className={
          showDesktopInspector
            ? stageStyles.splitGrid
            : stageStyles.splitGridSolo
        }
      >
        {source.status === "loading" ? (
          <div
            className={stageStyles.scroll}
            role="status"
            aria-label="Loading packs"
          >
            <ul className={stageStyles.grid} aria-hidden="true">
              {Array.from({ length: LOADING_TILES }, (_, index) => (
                <li key={index} className={s.tile}>
                  <span className={s.wrapperSlot}>
                    <span className={s.blank} />
                  </span>
                </li>
              ))}
            </ul>
          </div>
        ) : visible.length > 0 ? (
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
                  <motion.li
                    key={pack.id}
                    className={s.tile}
                    initial={{ opacity: 0, y: 12 }}
                    animate={{ opacity: 1, y: 0 }}
                    transition={{
                      duration: 0.28,
                      ease: [0.22, 1, 0.36, 1],
                      delay: Math.min(index, STAGGERED_TILES) * 0.04,
                    }}
                  >
                    <BrowseTile
                      selected={isSelected}
                      onClick={(event) => {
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
                        <span className={cards.count} aria-hidden="true">
                          ×{pack.available}
                        </span>
                      }
                      art={
                        <SealedProductStill
                          setCode={pack.setCode ?? "MTG"}
                          setName={pack.setName}
                          title={pack.product}
                          productLine="play_booster"
                          modelKind="booster_pack"
                          artUrl={pack.keyArtUrl ?? null}
                        />
                      }
                    >
                      <span className={stageStyles.tileBody}>
                        <span className={stageStyles.tileTitle}>
                          {pack.setName}
                        </span>
                        <span className={stageStyles.tileMeta}>
                          {pack.product}
                        </span>
                      </span>
                      <span className={s.srOnly}>
                        {packsLabel(pack.available)}
                      </span>
                    </BrowseTile>
                  </motion.li>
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
          >
            <div className={stageStyles.inspectorBody}>
              <SealedPreviewStage
                setCode={selected.setCode ?? "MTG"}
                setName={selected.setName}
                title={selected.product}
                productLine="play_booster"
                modelKind="booster_pack"
                artUrl={selected.keyArtUrl ?? null}
              />
              <header className={stageStyles.inspectorHeader}>
                <p className={stageStyles.inspectorEyebrow}>
                  {`${selected.setName} · ${packsLabel(selected.available)}`}
                </p>
                <h2 className={stageStyles.inspectorTitle}>
                  {selected.product}
                </h2>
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
                <Play size={16} fill="currentColor" aria-hidden="true" />
                Open pack
              </button>
            </div>
          </InspectorStage>
        )}
      </div>

      <FeedbackMessages
        label="Packs messages"
        presentation="toast"
        items={
          ready?.notice
            ? [
                {
                  id: "notice",
                  text: ready.notice,
                  onDismiss: ready.dismissNotice,
                },
              ]
            : source.status === "unavailable"
              ? [{ id: "unavailable", text: "Couldn’t load packs." }]
              : []
        }
      />
      {opening && ready && (
        <PackOpening
          opening={opening}
          setName={openingPack?.setName}
          setCode={openingPack?.setCode ?? null}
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
