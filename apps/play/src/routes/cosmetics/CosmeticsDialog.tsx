import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactElement,
  type RefObject,
} from "react";
import { motion } from "motion/react";
import {
  ActionButton,
  ActionMenu,
  Dialog,
  SplitStageBackdrop,
  RadioGroup,
  TextField,
  type MenuCommand,
} from "@spellwake/ui";
import { ArrowRight, Check, ChevronDown } from "@spellwake/ui/icons";
import { resolveDice3DSpec } from "@spellwake/game-scene/dice";
import { resolvePlaymat } from "spellwake-renderer-benchmark/playmats";
import {
  clearElementTilt,
  unifiedTileTilt,
} from "../cards/card-tilt";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { openExternalUrl } from "../../lib/external-url";
import { resolveSleeve3DSpec } from "../../cosmetics/sleeve-catalog";
import {
  KIND_LABEL,
  KIND_NOUN,
  displayCosmeticName,
  matching,
  type CheckoutNotice,
  type CosmeticItem,
  type CosmeticKind,
  type CosmeticsSource,
  type DefaultSelection,
} from "../../cosmetics/cosmetic-sources";
import { useConnectedCosmetics } from "../../cosmetics/connected-cosmetics";
import type { Outcome } from "../../decks/deck-sources";
import { useCommand, useNotice } from "../account/operation";
import {
  COSMETIC_KIND_ICON,
  CosmeticPreviewProvider,
  ItemPreview,
  TileGrid,
  WearSeedControls,
  type CosmeticPreviewContextValue,
  type Tile,
} from "./CosmeticPicker";
import * as s from "./cosmetics.css";
import * as pets from "./pets.css";
import { previewFrame } from "./preview-layout.css";

const PLAYMAT_GROUP_ORDER: Readonly<Record<string, number>> = {
  brand: 0,
  store: 0,
  material: 1,
  art: 2,
  patreon: 3,
};

const SLEEVE_CATEGORY_ORDER: Readonly<Record<string, number>> = {
  "Free Default": 0,
  "Free Default Back": 0,
  "Classic Color Sleeve": 1,
  "Store Sleeve": 2,
  "Store Card Back": 2,
  "Patreon Sleeve": 3,
  "Patreon Card Back": 3,
};

function cosmeticCategoryRank(item: CosmeticItem): number {
  if (item.kind === "playmat") {
    const lookId =
      item.look && "playmat" in item.look ? item.look.playmat.id : item.id;
    const mat = resolvePlaymat(lookId) ?? resolvePlaymat(item.id);
    return mat ? (PLAYMAT_GROUP_ORDER[mat.group] ?? 99) : 99;
  }
  if (item.kind === "sleeve" || item.kind === "back") {
    const lookId =
      item.look && "sleeve3d" in item.look ? item.look.sleeve3d.id : item.id;
    const spec = resolveSleeve3DSpec(lookId) ?? resolveSleeve3DSpec(item.id);
    return spec ? (SLEEVE_CATEGORY_ORDER[spec.category] ?? 99) : 99;
  }
  if (item.kind === "dice") {
    const lookId =
      item.look && "dice3d" in item.look ? item.look.dice3d.id : item.id;
    const spec = resolveDice3DSpec(lookId) ?? resolveDice3DSpec(item.id);
    if (!spec) return 99;
    if (spec.category === "Free Default") return 0;
    if (spec.category === "Store") return 1;
    return 2;
  }
  return 99;
}

export function compareCosmetics(a: CosmeticItem, b: CosmeticItem): number {
  const rankDiff = cosmeticCategoryRank(a) - cosmeticCategoryRank(b);
  if (rankDiff !== 0) return rankDiff;
  return displayCosmeticName(a.name, a.kind).localeCompare(
    displayCosmeticName(b.name, b.kind),
    undefined,
    { sensitivity: "base" },
  );
}

/**
 * URL query values for the unified Cosmetics modal.
 * `"shop"` is accepted as an alias for `"all"` so any direct shop link opens
 * the modal pre-switched to the full catalog.
 */
export const COSMETIC_VIEWS = ["owned", "all", "shop"] as const;
export type CosmeticView = (typeof COSMETIC_VIEWS)[number];

type FilterMode = "owned" | "all";

const FILTER_OPTIONS = [
  { value: "owned", label: "Owned" },
  { value: "all", label: "All" },
] as const;

const TABLETOP_KINDS: readonly CosmeticKind[] = [
  "sleeve",
  "back",
  "dice",
  "playmat",
  "pet",
];
const EFFECT_KINDS: readonly CosmeticKind[] = [
  "card_effect",
  "sleeve_effect",
  "playmat_effect",
];
const PILL_LABEL: Readonly<Record<CosmeticKind, string>> = {
  sleeve: "Sleeves",
  back: "Backs",
  dice: "Dice",
  playmat: "Playmats",
  pet: "Pets",
  card_effect: "Card effects",
  sleeve_effect: "Sleeve effects",
  playmat_effect: "Playmat effects",
};

const RESULT_MS = 4000;
const SPRING_PLATE = {
  type: "spring" as const,
  stiffness: 480,
  damping: 36,
};

/** The source's status line. A result leaves by itself; a working line stays. */
function useShownNotice(notice: CheckoutNotice | null): CheckoutNotice | null {
  const [hidden, setHidden] = useState<CheckoutNotice | null>(null);
  useEffect(() => {
    if (!notice || notice.kind !== "result") return;
    const timer = window.setTimeout(() => setHidden(notice), RESULT_MS);
    return () => window.clearTimeout(timer);
  }, [notice]);
  return notice && notice !== hidden ? notice : null;
}

export type CosmeticsDialogMode = "cosmetics" | "appearance";

export type AppearanceSelectionOverride = {
  /** Categories that may be left at None. Defaults to the source's optional categories. */
  optional?: readonly CosmeticKind[];
  /** Currently locked-in selection for this deck or cube. */
  saved: DefaultSelection;
  /** Locks in an updated selection for this deck or cube. */
  save: (selection: DefaultSelection) => Promise<Outcome>;
};

/**
 * Unified Cosmetics & Appearance modal:
 * - `mode="cosmetics"`: browse owned + marketplace items, randomize wear/playmat
 *   seeds, and set account-wide defaults ("Set as default" / "Default").
 * - `mode="appearance"`: browse owned + marketplace items (including buying on
 *   the fly) and select per-deck or per-cube appearance ("Select" / "Selected"),
 *   without the account-level Randomize control.
 */
export function CosmeticsDialog({
  mode = "cosmetics",
  source,
  view,
  onViewChange,
  selection,
  showcaseCardFaceUrl,
  onClose,
  returnFocusRef,
}: {
  mode?: CosmeticsDialogMode;
  source: CosmeticsSource;
  view?: CosmeticView;
  onViewChange?: (view: CosmeticView) => void;
  /** Per-deck or per-cube selection override used when `mode="appearance"`. */
  selection?: AppearanceSelectionOverride | null;
  /** Optional deck/cube showcase card front face URL (falls back to Lightning Bolt). */
  showcaseCardFaceUrl?: string | null;
  onClose: () => void;
  returnFocusRef?: RefObject<HTMLElement | null>;
}): ReactElement {
  const isAppearance = mode === "appearance";
  const dialogTitle = isAppearance ? "Appearance" : "Cosmetics";
  const panelId = useId();
  const catPlateId = useId();
  const [portalHost, setPortalHost] = useState<HTMLDivElement | null>(null);
  const [localView, setLocalView] = useState<CosmeticView>("owned");
  const resolvedView = view ?? localView;
  const handleViewChange = onViewChange ?? setLocalView;
  const ready = source.status === "ready" ? source : null;
  const filter: FilterMode = resolvedView === "owned" ? "owned" : "all";
  const [kind, setKind] = useState<CosmeticKind>(
    ready?.categories[0] ?? "sleeve",
  );
  const [query, setQuery] = useState("");
  const galleryRef = useRef<HTMLDivElement>(null);
  useScrollTopOnChange(galleryRef, `${filter}|${kind}|${query}`);

  const readyCategories = ready?.categories;
  const optionalSelection = selection?.optional;
  const categories = useMemo(
    () =>
      (readyCategories ?? []).filter(
        (k) => k !== "pet" || !isAppearance || optionalSelection?.includes("pet"),
      ),
    [readyCategories, isAppearance, optionalSelection],
  );
  useEffect(() => {
    if (categories.length > 0 && !categories.includes(kind)) {
      setKind(categories[0] ?? "sleeve");
    }
  }, [categories, kind]);

  const tabletopCategories = useMemo(
    () => TABLETOP_KINDS.filter((k) => categories.includes(k)),
    [categories],
  );
  const effectCategories = useMemo(
    () => EFFECT_KINDS.filter((k) => categories.includes(k)),
    [categories],
  );
  const isEffectKind = effectCategories.includes(kind);
  const ownsPet = ready?.items.some((item) => item.kind === "pet" && item.isOwned);

  function chooseCategory(category: CosmeticKind) {
    if (category === "pet" && kind !== "pet" && filter === "owned" && !ownsPet) {
      handleViewChange("all");
    }
    setKind(category);
  }

  /** Arrow keys move between the tabs, which share one stop in the tab order. */
  function moveCategory(event: KeyboardEvent<HTMLDivElement>): void {
    const step =
      event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    const tabs = [
      ...event.currentTarget.querySelectorAll<HTMLButtonElement>(
        '[role="tab"]',
      ),
    ];
    const from = tabs.indexOf(event.target as HTMLButtonElement);
    if (step === 0 || from < 0) return;
    event.preventDefault();
    const to = (from + step + tabs.length) % tabs.length;
    tabs[to]?.focus();
    const next = tabletopCategories[to];
    if (next) chooseCategory(next);
  }

  const activeSelection = isAppearance
    ? (selection ?? null)
    : (ready?.defaults ?? null);
  const [optimisticDefaults, setOptimisticDefaults] = useState<
    Partial<Record<CosmeticKind, string | null>>
  >({});
  const effectiveSelection = activeSelection
    ? { ...activeSelection.saved, ...optimisticDefaults }
    : null;
  const previewContext = useMemo<CosmeticPreviewContextValue>(
    () => ({
      cardFaceUrl: isAppearance ? (showcaseCardFaceUrl ?? null) : null,
      ...(effectiveSelection ? { backId: effectiveSelection.back, sleeveId: effectiveSelection.sleeve } : {}),
      playmatId: isAppearance ? (effectiveSelection?.playmat ?? null) : null,
    }),
    [
      isAppearance,
      showcaseCardFaceUrl,
      effectiveSelection?.back,
      effectiveSelection?.sleeve,
      effectiveSelection?.playmat,
    ],
  );
  const savedDefaultId =
    kind in optimisticDefaults
      ? (optimisticDefaults[kind] ?? null)
      : activeSelection
        ? activeSelection.saved[kind]
        : null;
  const optionalKinds =
    activeSelection?.optional ?? ready?.defaults?.optional ?? ["sleeve", "playmat", "pet"];
  const isOptionalKind = optionalKinds.includes(kind);

  // `undefined` follows the category's saved default (or first tile).
  // `null` explicitly selects the None tile on optional categories.
  const [inspectedId, setInspectedId] = useState<string | null | undefined>(
    undefined,
  );
  useEffect(() => {
    setInspectedId(undefined);
  }, [kind, filter]);

  const inView = useMemo(() => {
    const items = ready?.items ?? [];
    return filter === "owned" ? items.filter((item) => item.isOwned) : items;
  }, [ready?.items, filter]);

  const shown = useMemo(() => {
    const filtered = matching(inView, kind, query);
    if (isEffectKind) return filtered;
    return [...filtered].sort(compareCosmetics);
  }, [inView, kind, query, isEffectKind]);

  const galleryState =
    ready?.state ?? (source.status === "loading" ? "loading" : "failed");
  // None is a choice among items, so it waits for them.
  const showNoneTile =
    isOptionalKind &&
    query.trim() === "" &&
    (ready?.state === "ready" || inView.length > 0);

  const tiles: Tile[] = useMemo(
    () => [
      ...(showNoneTile ? [{ item: null }] : []),
      ...shown.map((item) => ({
        item,
        detail: !item.isOwned
          ? (item.price ?? (item.patreonUrl ? "Patreon" : null))
          : null,
      })),
    ],
    [showNoneTile, shown],
  );

  const activeTile = useMemo(() => {
    if (inspectedId !== undefined) {
      const match = tiles.find((t) => (t.item?.id ?? null) === inspectedId);
      if (match) return match;
    }
    // Preview the first available pet without changing the checked None choice.
    if (kind === "pet" && filter === "all" && !ownsPet && !savedDefaultId) {
      return tiles.find((tile) => tile.item) ?? tiles[0] ?? null;
    }
    if (activeSelection) {
      const savedMatch = tiles.find(
        (t) => (t.item?.id ?? null) === savedDefaultId,
      );
      if (savedMatch) return savedMatch;
    }
    return tiles[0] ?? null;
  }, [inspectedId, tiles, activeSelection, savedDefaultId, kind, filter, ownsPet]);

  const selectedTileId = activeTile ? (activeTile.item?.id ?? null) : null;
  const selected =
    selectedTileId !== null
      ? (shown.find((item) => item.id === selectedTileId) ?? null)
      : null;

  const checkout = ready?.checkout ?? null;
  const choose = checkout?.choose;
  useEffect(() => {
    choose?.(selected?.id ?? null);
  }, [selected?.id, choose]);

  const saveCommand = useCommand();
  const saveNotice = useNotice();
  const hasFailed =
    ready?.state === "failed" ||
    (source.status !== "ready" && source.status !== "loading");
  const failure = useMemo<CheckoutNotice | null>(
    () =>
      hasFailed ? { text: "Couldn’t load cosmetics.", kind: "result" } : null,
    [hasFailed],
  );
  const shownNotice = useShownNotice(checkout?.notice ?? failure);
  const feedbackItems = useMemo(
    () => [
      ...saveNotice.items,
      ...(shownNotice ? [{ id: shownNotice.text, text: shownNotice.text }] : []),
    ],
    [saveNotice.items, shownNotice],
  );
  useToastFeedback(feedbackItems);

  const isOwnedOrNone = selected === null ? showNoneTile : selected.isOwned;
  const isCurrentDefault =
    activeSelection !== null &&
    isOwnedOrNone &&
    selectedTileId === savedDefaultId &&
    activeTile !== null;

  const handleSetDefault = (): void => {
    if (!activeSelection || !isOwnedOrNone || isCurrentDefault) return;
    const targetKind = kind;
    const nextSelection = {
      ...activeSelection.saved,
      ...optimisticDefaults,
      [targetKind]: selectedTileId,
    };
    setOptimisticDefaults((prev) => ({ ...prev, [targetKind]: selectedTileId }));
    void saveCommand
      .run(() => activeSelection.save(nextSelection))
      .then((outcome) => {
        if (outcome && outcome.status !== "success") {
          setOptimisticDefaults((prev) => {
            const next = { ...prev };
            delete next[targetKind];
            return next;
          });
          saveNotice.say(outcome.message);
        }
      });
  };

  const backdropArtUrl =
    selected?.look && "imageUrl" in selected.look
      ? selected.look.imageUrl
      : null;

  const isInteractiveWebGL = kind === "pet" || Boolean(
    selected?.look &&
      ("sleeve3d" in selected.look ||
        "dice3d" in selected.look ||
        "wear" in selected.look ||
        "playmat" in selected.look ||
        "playmatEffect" in selected.look),
  );
  const stageTiltRef = useRef<HTMLDivElement>(null);
  const stageTiltHandlers = useMemo(
    () =>
      unifiedTileTilt(stageTiltRef, {
        scale: 1.03,
        disabled: isInteractiveWebGL,
      }),
    [isInteractiveWebGL],
  );
  useLayoutEffect(() => {
    if (isInteractiveWebGL) clearElementTilt(stageTiltRef.current);
  }, [isInteractiveWebGL]);

  const effectCommands: MenuCommand[] = effectCategories.map((effectKind) => {
    const Icon = COSMETIC_KIND_ICON[effectKind];
    return {
      id: effectKind,
      label: KIND_LABEL[effectKind],
      leading: <Icon aria-hidden="true" />,
      current: kind === effectKind,
    };
  });

  const stageAction = (() => {
    if (!activeTile) return null;
    if (isOwnedOrNone) {
      if (!activeSelection) return null;
      if (isCurrentDefault) {
        return (
          <span className={s.stageStatus} aria-live="polite">
            <Check aria-hidden="true" />
            {isAppearance ? "Selected" : "Default"}
          </span>
        );
      }
      return (
        <ActionButton
          treatment="form"
          emphasis="primary"
          className={s.stageAction}
          onClick={handleSetDefault}
        >
          {isAppearance ? "Select" : "Set as default"}
        </ActionButton>
      );
    }
    if (selected?.isSold && checkout) {
      const listing = selected.kofiListingId;
      return (
        <ActionButton
          treatment="form"
          className={s.stageAction}
          emphasis="primary"
          pending={checkout.isBusy}
          onClick={() => {
            checkout.buy(selected.id, listing);
          }}
        >
          {listing
            ? `Unlock on Ko-fi · ${selected.price} ↗`
            : selected.price ? `Support to unlock · ${selected.price}` : "Support to unlock"}
        </ActionButton>
      );
    }
    if (selected?.patreonUrl) {
      const patreonUrl = selected.patreonUrl;
      const tierSuffix = selected.badge?.replace(/^Patreon\s+/i, "");
      return (
        <ActionButton
          treatment="form"
          className={s.stageAction}
          emphasis="primary"
          onClick={() => {
            void openExternalUrl(patreonUrl);
          }}
        >
          {tierSuffix ? `Patreon Exclusive · ${tierSuffix}` : "Patreon Exclusive"}
        </ActionButton>
      );
    }
    if (selected?.badge) {
      return <span className={s.stageStatus}>{selected.badge}</span>;
    }
    if (selected && !selected.isOwned) {
      return <span className={s.stageStatus}>Unavailable</span>;
    }
    return null;
  })();

  return (
    <Dialog
      open
      title={dialogTitle}
      chrome="bare"
      showCloseButton
      className={s.modalShell}
      busy={saveCommand.isBusy || (checkout?.isBusy ?? false)}
      onClose={onClose}
      {...(returnFocusRef ? { returnFocusRef } : {})}
    >
      <CosmeticPreviewProvider value={previewContext}>
        <div
          ref={setPortalHost}
          className={s.modalBody}
          data-cosmetic-picker={isAppearance ? "appearance" : filter}
        >
        <aside
          className={s.showcaseChamber}
          aria-label={isAppearance ? "Appearance preview" : "Cosmetic preview"}
        >
          <SplitStageBackdrop artUrl={backdropArtUrl} />
          <span className={s.showcaseGlow} aria-hidden="true" />
          <div className={s.splitShowcase}>
            {!isAppearance && <WearSeedControls item={selected} />}
            <div
              className={previewFrame}
              {...stageTiltHandlers}
            >
              <div ref={stageTiltRef} className={s.stageTiltInner}>
                <ItemPreview item={selected} kind={kind} showBackdrop={false} />
              </div>
            </div>
            <div className={s.stageBottomOverlay}>
              <div className={s.splitCaption}>
                <h3 className={s.splitItemName}>
                  {activeTile
                    ? selected
                      ? displayCosmeticName(selected.name, selected.kind)
                      : "None"
                    : ""}
                </h3>
                {activeTile && (
                  <p className={s.splitItemKind}>{KIND_NOUN[kind]}</p>
                )}
              </div>
              <div className={s.stageActionRow}>{stageAction}</div>
            </div>
          </div>
        </aside>

        <div className={s.catalogPane}>
          <header className={s.catalogHeader}>
            <h2 className={s.catalogTitle}>{dialogTitle}</h2>
          </header>
          <div
            className={categories.includes("pet") ? pets.categoryRow : s.categoryRow}
          >
            <div
              role="tablist"
              aria-label="Cosmetic categories"
              className={s.categoryPills}
              onKeyDown={moveCategory}
            >
              {tabletopCategories.map((cat) => {
                const isActive = kind === cat;
                return (
                  <button
                    key={cat}
                    type="button"
                    role="tab"
                    aria-selected={isActive}
                    aria-controls={panelId}
                    // With an effect open no tab is active, so the first takes the stop.
                    tabIndex={
                      isActive || (isEffectKind && cat === tabletopCategories[0])
                        ? 0
                        : -1
                    }
                    className={s.categoryPill}
                    onClick={() => chooseCategory(cat)}
                  >
                    {isActive && (
                      <motion.span
                        layoutId={`cosmetics-cat-${catPlateId}`}
                        className={s.pillPlate}
                        transition={SPRING_PLATE}
                      />
                    )}
                    <span className={s.pillLabel}>{PILL_LABEL[cat]}</span>
                  </button>
                );
              })}
            </div>
            {effectCategories.length > 0 && (
              <>
                <span className={s.categoryDivider} aria-hidden="true" />
                <ActionMenu
                  label="Effects"
                  commands={effectCommands}
                  portalContainer={portalHost}
                  onCommand={(id) => setKind(id as CosmeticKind)}
                  trigger={
                    <button
                      type="button"
                      className={s.effectsTrigger}
                      data-active={isEffectKind ? "true" : undefined}
                      title={isEffectKind ? PILL_LABEL[kind] : undefined}
                    >
                      {isEffectKind && (
                        <motion.span
                          layoutId={`cosmetics-cat-${catPlateId}`}
                          className={s.pillPlate}
                          transition={SPRING_PLATE}
                        />
                      )}
                      <span className={s.pillLabel}>
                        <span className={s.effectsLabel}>
                          {isEffectKind ? PILL_LABEL[kind] : "Effects"}
                        </span>
                        <ChevronDown aria-hidden="true" />
                      </span>
                    </button>
                  }
                />
              </>
            )}
          </div>

          <div className={s.filterRow}>
            <RadioGroup
              treatment="segmented"
              segmentSize="compact"
              label="Catalog filter"
              value={filter}
              onValueChange={handleViewChange}
              options={FILTER_OPTIONS}
            />
            <div className={s.searchWrap}>
              <TextField
                label="Search cosmetics"
                hideLabel
                type="search"
                placeholder="Search cosmetics…"
                autoComplete="off"
                spellCheck={false}
                value={query}
                onValueChange={setQuery}
                treatment="compact-form"
              />
            </div>
          </div>

          <div
            id={panelId}
            role="tabpanel"
            aria-label={KIND_NOUN[kind]}
            className={s.splitGallery}
          >
            <TileGrid
              scrollRef={galleryRef}
              kind={kind}
              tiles={tiles}
              selectedId={selectedTileId}
              showTick={activeSelection !== null}
              checkedId={savedDefaultId}
              state={galleryState}
              emptyText="No cosmetics found."
              onSelect={(itemId) => setInspectedId(itemId)}
              footer={
                filter === "owned" && ready?.state === "ready" ? (
                  <div className={s.ownedFooter}>
                    <ActionButton
                      treatment="form"
                      onClick={() => handleViewChange("all")}
                    >
                      Browse all
                      <ArrowRight size={18} aria-hidden="true" />
                    </ActionButton>
                  </div>
                ) : undefined
              }
            />
          </div>
        </div>
        </div>
      </CosmeticPreviewProvider>
    </Dialog>
  );
}

/**
 * Connected Appearance modal for Deck Builder and Cube Builder: uses the exact
 * same unified `CosmeticsDialog` in `"appearance"` mode so players can browse
 * owned items, open the marketplace to buy on the fly, and immediately select
 * them for the current deck or cube.
 */
export function AppearanceDialog({
  initial,
  optional,
  showcaseCardFaceUrl,
  onConfirm,
  onClose,
  returnFocusRef,
}: {
  initial: DefaultSelection;
  optional?: readonly CosmeticKind[];
  showcaseCardFaceUrl?: string | null;
  onConfirm: (selection: DefaultSelection) => Promise<Outcome>;
  onClose: () => void;
  returnFocusRef?: RefObject<HTMLElement | null>;
}): ReactElement {
  const source = useConnectedCosmetics();
  const accountSaved =
    source.status === "ready" ? (source.defaults?.saved ?? null) : null;
  const resolvedOptional =
    optional ??
    (source.status === "ready" ? source.defaults?.optional : undefined) ?? [
      "sleeve",
      "playmat",
    ];
  const mergedInitial = useMemo<DefaultSelection>(() => {
    if (!accountSaved) return initial;
    return {
      sleeve: resolvedOptional.includes("sleeve")
        ? initial.sleeve
        : (initial.sleeve ?? accountSaved.sleeve),
      back: initial.back ?? accountSaved.back,
      dice: initial.dice ?? accountSaved.dice,
      playmat: resolvedOptional.includes("playmat")
        ? initial.playmat
        : (initial.playmat ?? accountSaved.playmat),
      card_effect: initial.card_effect ?? accountSaved.card_effect,
      sleeve_effect: initial.sleeve_effect ?? accountSaved.sleeve_effect,
      playmat_effect: initial.playmat_effect ?? accountSaved.playmat_effect,
      pet: resolvedOptional.includes("pet") ? initial.pet : null,
    };
  }, [initial, accountSaved, resolvedOptional]);
  const selection = useMemo<AppearanceSelectionOverride>(
    () => ({
      saved: mergedInitial,
      save: onConfirm,
      optional: resolvedOptional,
    }),
    [mergedInitial, onConfirm, resolvedOptional],
  );
  return (
    <CosmeticsDialog
      mode="appearance"
      source={source}
      selection={selection}
      {...(showcaseCardFaceUrl !== undefined ? { showcaseCardFaceUrl } : {})}
      onClose={onClose}
      {...(returnFocusRef ? { returnFocusRef } : {})}
    />
  );
}
