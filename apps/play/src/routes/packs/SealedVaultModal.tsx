import {
  useEffect,
  useMemo,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactElement,
  type RefObject,
} from "react";
import { useNavigate } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import {
  Box,
  PackageOpen,
  Plus,
  RefreshCw,
  ShoppingBag,
  Sparkles,
} from "lucide-react";
import {
  ActionButton,
  Dialog,
  RangeSlider,
  SelectMenu,
  TextField,
} from "@spellwake/ui";
import {
  SealedProduct3D,
  UNIVERSAL_SEALED_CATALOG,
  UNIVERSAL_SEALED_CATALOG_LIST,
  defaultFinishForProductLine,
  defaultPackThicknessForProductLine,
  loadLiveMtgjsonSetCatalog,
  openSealedProduct,
  type OpenSealedMode,
  type OpenSealedResult,
  type OpenedCardSlot,
  type SealedCatalogIndexEntry,
  type SealedProductDefinition,
  type SealedProductSkin,
} from "@spellwake/sealed-products";
import { inferPackTier } from "@spellwake/booster-pack";
import { useAccount } from "../../auth/AccountProvider";
import { useDemoCollection } from "../../collection/demo-collection";
import { ownerBearer } from "../../data/account";
import { usePackProducts } from "../../data/economy-queries";
import { useFullMtgSealedIndex } from "../../data/sealed-index";
import { CardFace } from "../cards/CardFace";
import * as s from "./sealed-vault.css";

type CategoryFilter =
  | "all"
  | "boosters"
  | "boxes"
  | "bundles"
  | "decks"
  | "vintage";

type VaultListItem = {
  skuKey: string;
  setCode: string;
  setName: string;
  title: string;
  releaseYear: number;
  era: string;
  productLine: SealedProductDefinition["productLine"];
  physicalModelKind: SealedProductDefinition["physicalModelKind"];
  legalityScope: SealedProductDefinition["legalityScope"];
  packCount: number | null;
  cardCount: number | null;
  isContainer: boolean;
  msrpUsdCents: number;
  basePriceCoins: number;
  packEquivalentUnits: number;
  accentColor: string;
  artUrl?: string | null;
  description: string;
  source: "builtin" | "mtgjson";
  builtinDef?: SealedProductDefinition;
};

const LIST_WINDOW_STEP = 120;

function matchesFilter(item: VaultListItem, filter: CategoryFilter): boolean {
  if (filter === "all") return true;
  if (filter === "boosters") return item.physicalModelKind === "booster_pack";
  if (filter === "boxes") {
    return (
      item.physicalModelKind === "booster_box" ||
      item.physicalModelKind === "master_carton" ||
      item.physicalModelKind === "multiplayer_board_box"
    );
  }
  if (filter === "bundles") {
    return (
      item.physicalModelKind === "bundle_box" ||
      item.physicalModelKind === "prerelease_pack" ||
      item.physicalModelKind === "collector_vault_box"
    );
  }
  if (filter === "decks") {
    return (
      item.physicalModelKind === "commander_precon_box" ||
      item.physicalModelKind === "starter_kit_box" ||
      item.physicalModelKind === "vintage_deck_box"
    );
  }
  return (
    item.physicalModelKind === "secret_lair_sleeve" ||
    item.physicalModelKind === "vintage_deck_box" ||
    item.releaseYear <= 1998 ||
    item.legalityScope !== "tournament_legal"
  );
}

function hexToNumber(hex: string, fallback: number): number {
  const clean = hex.replace(/^#/, "");
  const parsed = Number.parseInt(clean, 16);
  return Number.isFinite(parsed) ? parsed : fallback;
}

function formatMsrp(cents: number): string {
  return `$${(cents / 100).toFixed(2)}`;
}

function skinForItem(
  item: VaultListItem,
  resolvedDef?: SealedProductDefinition | null,
): SealedProductSkin {
  const accent = hexToNumber(item.accentColor, 0xe3b14d);
  const packTier =
    item.releaseYear <= 1998 ? "vintage" : inferPackTier(item.title);
  const thickness =
    resolvedDef?.packThickness ??
    (item.physicalModelKind === "booster_pack"
      ? defaultPackThicknessForProductLine(item.productLine)
      : undefined);
  return {
    setCode: item.setCode,
    title: item.setName,
    primaryColor: 0x162442,
    accentColor: accent,
    trimColor: 0x0b101d,
    finish: defaultFinishForProductLine(item.productLine),
    artUrl: resolvedDef?.artUrl ?? item.artUrl ?? null,
    symbolUrl: `https://svgs.scryfall.io/sets/${item.setCode.toLowerCase()}.svg`,
    packTier,
    ...(thickness ? { packThickness: thickness } : {}),
    ...(item.packCount ? { packCount: item.packCount } : {}),
    retailBadgeOverride: item.productLine.replaceAll("_", " ").toUpperCase(),
    contentsLineOverride: item.packCount
      ? `${item.packCount} PACKS · ${item.cardCount ? `${item.cardCount} CARDS` : item.era.toUpperCase()}`
      : item.cardCount
        ? `${item.cardCount} CARDS`
        : item.era.toUpperCase(),
    legalityScope: item.legalityScope,
  };
}

function indexEntryToVaultItem(entry: SealedCatalogIndexEntry): VaultListItem {
  return {
    skuKey: entry.skuKey,
    setCode: entry.setCode,
    setName: entry.setName,
    title: entry.title,
    releaseYear: entry.releaseYear,
    era:
      entry.releaseYear <= 1998
        ? "Vintage"
        : entry.releaseYear <= 2019
          ? "Modern"
          : "Current",
    productLine: entry.productLine,
    physicalModelKind: entry.physicalModelKind,
    legalityScope: entry.legalityScope,
    packCount: entry.packCount,
    cardCount: entry.cardCount,
    isContainer: entry.isContainer,
    msrpUsdCents: entry.msrpUsdCents,
    basePriceCoins: entry.basePriceCoins,
    packEquivalentUnits: entry.packEquivalentUnits,
    accentColor:
      entry.productLine === "collector_booster"
        ? "#d9a96a"
        : entry.releaseYear <= 1998
          ? "#c89b5a"
          : "#7fa9d9",
    description: `Authentic MTGJSON v5 ${entry.setName} (${entry.setCode}, ${entry.releaseDate}) sealed product. Compiles real set collation sheets, companion promos, and foil treatments live on open.`,
    source: "mtgjson",
  };
}

/**
 * Interactive 3D Sealed Product Vault & Live On-the-Fly Opener covering ALL
 * 4,367+ real Magic: The Gathering sealed products across all 22 product lines,
 * all 11 articulated 3D packaging forms, exact physical slot ordering, and all
 * 11 WebGL2 card foil shaders.
 *
 * Client-side openings here are simulator previews and never grant authoritative
 * Collection Play inventory; real account openings remain server-side Mint-on-Open.
 */
export function SealedVaultModal({
  open,
  onClose,
  returnFocusRef,
}: {
  open: boolean;
  onClose: () => void;
  returnFocusRef?: RefObject<HTMLElement | null>;
}): ReactElement | null {
  const navigate = useNavigate();
  const { state: accountState, services } = useAccount();
  const isPreview = accountState.status === "unconfigured";
  const owner =
    accountState.status === "ready" && accountState.session.accountId
      ? { ...accountState.session, accountId: accountState.session.accountId }
      : null;
  const isConnected =
    accountState.status === "ready" &&
    accountState.session.state !== "needs_registration";
  const supplyProducts = usePackProducts(isConnected && open);
  const serverCatalog = useQuery({
    queryKey: ["sealed-product-catalog", owner?.accountId],
    enabled: isConnected && open && !!owner && !!services,
    staleTime: 5 * 60_000,
    retry: 0,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const res = await services.api.sealedProductCatalog(
        await ownerBearer(services, owner),
        undefined,
        signal,
      );
      return res.status === "success" ? res.data.products : [];
    },
  });
  const serverCatalogBySku = useMemo(() => {
    const map = new Map<string, { title: string; basePriceCoins: string }>();
    for (const entry of serverCatalog.data ?? []) {
      map.set(entry.skuKey.toLowerCase().replaceAll("-", "_"), {
        title: entry.title,
        basePriceCoins: entry.basePriceCoins,
      });
    }
    return map;
  }, [serverCatalog.data]);
  const fullIndex = useFullMtgSealedIndex(open);
  const [, updateDemoCollection] = useDemoCollection();

  const [filter, setFilter] = useState<CategoryFilter>("all");
  const [search, setSearch] = useState<string>("");
  const [visibleCount, setVisibleCount] = useState<number>(LIST_WINDOW_STEP);
  const [selectedSku, setSelectedSku] = useState<string>("fdn_play_booster");
  const [openProgress, setOpenProgress] = useState<number>(0);
  const [result, setResult] = useState<OpenSealedResult | null>(null);
  const [activeCatalog, setActiveCatalog] = useState<
    ReadonlyMap<string, SealedProductDefinition>
  >(UNIVERSAL_SEALED_CATALOG);
  const [resolvedDef, setResolvedDef] =
    useState<SealedProductDefinition | null>(
      UNIVERSAL_SEALED_CATALOG.get("fdn_play_booster") ?? null,
    );
  const [isLoadingSet, setIsLoadingSet] = useState<boolean>(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [addedNotice, setAddedNotice] = useState<string | null>(null);
  const [openSourceKind, setOpenSourceKind] = useState<
    "mtgjson-live" | "offline-fallback" | null
  >(null);
  const [packIndex, setPackIndex] = useState<number>(0);
  const [selectedCardPos, setSelectedCardPos] = useState<number>(1);

  const allItems = useMemo((): readonly VaultListItem[] => {
    const builtins: VaultListItem[] = UNIVERSAL_SEALED_CATALOG_LIST.map(
      (def) => ({
        skuKey: def.skuKey,
        setCode: def.setCode,
        setName: def.setName,
        title: def.title,
        releaseYear: def.releaseYear,
        era: def.era,
        productLine: def.productLine,
        physicalModelKind: def.physicalModelKind,
        legalityScope: def.legalityScope,
        packCount: def.packCount,
        cardCount: def.cardCount,
        isContainer: def.isContainer,
        msrpUsdCents: def.msrpUsdCents,
        basePriceCoins: def.basePriceCoins,
        packEquivalentUnits: def.packEquivalentUnits,
        accentColor: def.accentColor,
        artUrl: def.artUrl ?? null,
        description: def.description,
        source: "builtin",
        builtinDef: def,
      }),
    );
    const seen = new Set(builtins.map((b) => b.skuKey));
    const extras = (fullIndex.data?.products ?? [])
      .filter((entry) => !seen.has(entry.skuKey))
      .map(indexEntryToVaultItem);
    return [...builtins, ...extras];
  }, [fullIndex.data]);

  const itemBySku = useMemo(
    () => new Map(allItems.map((item) => [item.skuKey, item] as const)),
    [allItems],
  );

  const filters = useMemo(
    (): readonly { id: CategoryFilter; label: string }[] => [
      { id: "all", label: `All (${allItems.length.toLocaleString()})` },
      { id: "boosters", label: "Boosters" },
      { id: "boxes", label: "Boxes & Cases" },
      { id: "bundles", label: "Bundles & Vaults" },
      { id: "decks", label: "Decks & Kits" },
      { id: "vintage", label: "Vintage & Lair" },
    ],
    [allItems.length],
  );

  useEffect(() => {
    setVisibleCount(LIST_WINDOW_STEP);
  }, [filter, search]);

  const supplyMatch = useMemo(() => {
    if (!isConnected) return null;
    const products = (supplyProducts.data?.pages ?? []).flatMap(
      (page) => page.items,
    );
    const chosen = itemBySku.get(selectedSku);
    if (!chosen) return null;
    const needleName = chosen.title.toLowerCase();
    const needleSet = chosen.setName.toLowerCase();
    return (
      products.find(
        (prod) =>
          prod.name.toLowerCase() === needleName ||
          (prod.setName.toLowerCase() === needleSet &&
            prod.name.toLowerCase().includes("booster")),
      ) ?? null
    );
  }, [isConnected, supplyProducts.data, itemBySku, selectedSku]);

  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase();
    return allItems.filter((item) => {
      if (!matchesFilter(item, filter)) return false;
      if (!needle) return true;
      return (
        item.title.toLowerCase().includes(needle) ||
        item.setName.toLowerCase().includes(needle) ||
        item.setCode.toLowerCase().includes(needle) ||
        item.productLine.includes(needle)
      );
    });
  }, [allItems, filter, search]);

  const shownList = useMemo(
    () => filtered.slice(0, visibleCount),
    [filtered, visibleCount],
  );

  const selectedItem = itemBySku.get(selectedSku) ?? allItems[0]!;
  const serverCatalogMatch =
    serverCatalogBySku.get(
      selectedItem.skuKey.toLowerCase().replaceAll("-", "_"),
    ) ?? null;
  const skin = useMemo(
    () => skinForItem(selectedItem, resolvedDef),
    [selectedItem, resolvedDef],
  );

  if (!open) return null;

  const chooseSku = (skuKey: string): void => {
    const next = itemBySku.get(skuKey);
    setSelectedSku(skuKey);
    setOpenProgress(0);
    setResult(null);
    setLoadError(null);
    setAddedNotice(null);
    setPackIndex(0);
    setSelectedCardPos(1);
    if (next?.builtinDef) {
      setActiveCatalog(UNIVERSAL_SEALED_CATALOG);
      setResolvedDef(next.builtinDef);
    } else {
      setResolvedDef(null);
    }
  };

  const onListKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>): void => {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    if (shownList.length === 0) return;
    const idx = shownList.findIndex((i) => i.skuKey === selectedItem.skuKey);
    const nextIdx =
      idx === -1
        ? event.key === "ArrowDown"
          ? 0
          : shownList.length - 1
        : (idx + (event.key === "ArrowDown" ? 1 : -1) + shownList.length) %
          shownList.length;
    const next = shownList[nextIdx];
    if (!next) return;
    chooseSku(next.skuKey);
    const btn = event.currentTarget.querySelector<HTMLElement>(
      `[data-sku="${CSS.escape(next.skuKey)}"]`,
    );
    btn?.focus();
  };

  const runOpen = async (
    skuKey: string,
    mode: OpenSealedMode,
    overrideCatalog?: ReadonlyMap<string, SealedProductDefinition>,
  ): Promise<void> => {
    setLoadError(null);
    setAddedNotice(null);
    const meta = itemBySku.get(skuKey);
    let catalogToUse: ReadonlyMap<string, SealedProductDefinition> | null =
      overrideCatalog && overrideCatalog.has(skuKey) && overrideCatalog !== UNIVERSAL_SEALED_CATALOG
        ? overrideCatalog
        : null;
    let targetSku = skuKey;
    let usedLiveMtgjson = catalogToUse !== null;

    const resolveLiveSku = (
      liveSet: ReadonlyMap<string, SealedProductDefinition>,
      item: VaultListItem,
    ): string | null => {
      if (liveSet.has(item.skuKey)) return item.skuKey;
      const all = [...liveSet.values()];
      const exactTitle = all.find(
        (d) => d.title.toLowerCase() === item.title.toLowerCase(),
      );
      if (exactTitle) return exactTitle.skuKey;
      // Match by exact productLine + container flag (e.g. play_booster, collector_booster, draft_booster, booster_box).
      const byLine = all.find(
        (d) =>
          d.productLine === item.productLine &&
          d.isContainer === item.isContainer &&
          (!item.packCount || !d.packCount || d.packCount === item.packCount),
      );
      if (byLine) return byLine.skuKey;
      const byLineAny = all.find((d) => d.productLine === item.productLine);
      if (byLineAny) return byLineAny.skuKey;
      return null;
    };

    // Always prefer the real, complete MTGJSON v5 set collation over tiny showcase subsets
    // so every opened card is an authentic printing from that exact set with exact finishes.
    if (!catalogToUse && meta) {
      setIsLoadingSet(true);
      try {
        const liveSet = await loadLiveMtgjsonSetCatalog(meta.setCode);
        const matchedSku = resolveLiveSku(liveSet, meta);
        if (matchedSku) {
          catalogToUse = liveSet;
          targetSku = matchedSku;
          usedLiveMtgjson = true;
          setActiveCatalog(liveSet);
          setResolvedDef(liveSet.get(matchedSku) ?? null);
        }
      } catch {
        // Offline or set unavailable on MTGJSON: fall back below if showcase exists.
      } finally {
        setIsLoadingSet(false);
      }
    }

    if (!catalogToUse) {
      if (UNIVERSAL_SEALED_CATALOG.has(skuKey)) {
        catalogToUse = UNIVERSAL_SEALED_CATALOG;
        targetSku = skuKey;
        usedLiveMtgjson = false;
      } else {
        setLoadError(
          `Could not load live MTGJSON v5 collation for ${meta?.setCode ?? skuKey}.`,
        );
        return;
      }
    }

    try {
      const opened = openSealedProduct(catalogToUse, targetSku, { mode });
      setOpenSourceKind(usedLiveMtgjson ? "mtgjson-live" : "offline-fallback");
      if (itemBySku.has(skuKey)) setSelectedSku(skuKey);
      setOpenProgress(1);
      setResult(opened);
      setPackIndex(0);
      const firstPack = opened.packs[0];
      if (firstPack && firstPack.cards.length > 0) {
        const highlight =
          [...firstPack.cards]
            .reverse()
            .find(
              (card) =>
                card.serialNumber ||
                card.rarity === "mythic" ||
                card.rarity === "rare",
            ) ?? firstPack.cards[firstPack.cards.length - 1]!;
        setSelectedCardPos(highlight.position);
      } else {
        setSelectedCardPos(1);
      }
    } catch (err: unknown) {
      setLoadError(
        err instanceof Error
          ? err.message
          : "This sealed SKU has no card-producing contents in MTGJSON yet.",
      );
    }
  };

  const addToPreviewShelf = (item: VaultListItem): void => {
    const packId = `vault-${item.skuKey}`;
    updateDemoCollection((existing) => {
      const hasPack = existing.packs.some((p) => p.id === packId);
      return {
        ...existing,
        packs: hasPack
          ? existing.packs.map((p) =>
              p.id === packId ? { ...p, owned: p.owned + 1 } : p,
            )
          : [
              ...existing.packs,
              {
                id: packId,
                product: item.title,
                setName: item.setName,
                setCode: item.setCode,
                owned: 1,
                held: 0,
              },
            ],
      };
    });
    setAddedNotice(`Added 1x ${item.title} to your preview Packs shelf.`);
  };

  const activePack = result?.packs[packIndex] ?? null;
  const activeCard: OpenedCardSlot | null =
    activePack?.cards.find((c) => c.position === selectedCardPos) ??
    activePack?.cards[0] ??
    null;

  const isHugeContainer =
    (selectedItem.cardCount ?? 0) > 600 ||
    selectedItem.productLine === "sealed_case";

  return (
    <Dialog
      open={open}
      title="Universal MTG Sealed Product Vault & Live Opener"
      subtitle={`${allItems.length.toLocaleString()} real Magic sealed products · 22 product lines · 11 3D forms · Live MTGJSON v5 collation & 11 WebGL2 foil shaders`}
      size="wide"
      className={s.modal}
      onClose={onClose}
      {...(returnFocusRef ? { returnFocusRef } : {})}
    >
      <div className={s.body}>
        <aside className={s.sidebar} aria-label="Sealed product catalog">
          <div className={s.filterBar}>
            <TextField
              label="Search all Magic sealed products"
              hideLabel
              type="search"
              treatment="compact-form"
              value={search}
              onValueChange={setSearch}
              placeholder="Search any MTG set or product (Kaladesh, Innistrad, Alpha…)"
            />
              {filters.map((entry) => (
                <button
                  key={entry.id}
                  type="button"
                  className={s.filterChip}
                  aria-pressed={filter === entry.id}
                  onClick={() => setFilter(entry.id)}
                >
                  {entry.label}
                </button>
              ))}
            </div>
            <div
              className={s.skuList}
              role="listbox"
              aria-label="Products"
              onKeyDown={onListKeyDown}
            >
              {shownList.map((item, idx) => {
                const isSelected = item.skuKey === selectedItem.skuKey;
                const fallbackFirst =
                  idx === 0 &&
                  !shownList.some((i) => i.skuKey === selectedItem.skuKey);
                return (
                  <button
                    key={item.skuKey}
                    type="button"
                    role="option"
                    aria-selected={isSelected}
                    tabIndex={isSelected || fallbackFirst ? 0 : -1}
                    data-sku={item.skuKey}
                    className={s.skuItem}
                    onClick={() => chooseSku(item.skuKey)}
                  >
                    <span className={s.skuTitle}>{item.title}</span>
                    <span className={s.skuMeta}>
                      <span className={s.badge}>{item.setCode}</span>
                      <span>{item.basePriceCoins.toLocaleString()} coins</span>
                      <span>{item.physicalModelKind.replaceAll("_", " ")}</span>
                      {item.legalityScope !== "tournament_legal" && (
                        <span className={s.badgeWarn}>
                          {item.legalityScope === "memorabilia_gold_border"
                            ? "Gold Border"
                            : "Un-Set"}
                        </span>
                      )}
                    </span>
                  </button>
                );
              })}
            </div>
            {filtered.length > shownList.length && (
              <div style={{ padding: "8px 12px" }}>
                <ActionButton
                  treatment="compact-form"
                  onClick={() =>
                    setVisibleCount((prev) => prev + LIST_WINDOW_STEP)
                  }
                >
                  Show more ({shownList.length.toLocaleString()} of{" "}
                  {filtered.length.toLocaleString()})
                </ActionButton>
              </div>
            )}
          </aside>

          <div className={s.workspace}>
            <section className={s.heroGrid}>
              <div className={s.stageBox}>
                <SealedProduct3D
                  kind={selectedItem.physicalModelKind}
                  skin={skin}
                  openProgress={openProgress}
                  size={260}
                />
                <div className={s.sliderRow}>
                  <span>Seal / Lid</span>
                  <div className={s.slider}>
                    <RangeSlider
                      label="Inspect lid or seal opening progress"
                      min={0}
                      max={100}
                      step={1}
                      value={Math.round(openProgress * 100)}
                      valueText={`${Math.round(openProgress * 100)}%`}
                      onValueChange={(next) => setOpenProgress(next / 100)}
                    />
                  </div>
                  <span>{Math.round(openProgress * 100)}%</span>
                </div>
              </div>

              <div className={s.detailsCol}>
                <div className={s.skuMeta}>
                  <span className={s.badge}>{selectedItem.setCode}</span>
                  <span className={s.badge}>{selectedItem.productLine}</span>
                  <span className={s.badge}>
                    {selectedItem.basePriceCoins.toLocaleString()} coins (
                    {formatMsrp(selectedItem.msrpUsdCents)} MSRP)
                  </span>
                  <span className={s.badge}>
                    {selectedItem.packEquivalentUnits} Smooth V2 unit
                    {selectedItem.packEquivalentUnits === 1 ? "" : "s"}
                  </span>
                  {selectedItem.legalityScope !== "tournament_legal" && (
                    <span className={s.badgeWarn}>
                      {selectedItem.legalityScope.replaceAll("_", " ")}
                    </span>
                  )}
                </div>
                <h3 className={s.productHeading}>{selectedItem.title}</h3>
                <p className={s.productDesc}>{selectedItem.description}</p>

                <div className={s.actionBar}>
                  {selectedItem.isContainer ? (
                    <>
                      <ActionButton
                        treatment="compact-form"
                        icon={<PackageOpen />}
                        disabled={isLoadingSet}
                        onClick={() =>
                          void runOpen(selectedItem.skuKey, "unpack_container")
                        }
                      >
                        {isLoadingSet
                          ? "Loading MTGJSON v5…"
                          : "Unpack Container"}
                      </ActionButton>
                      {!isHugeContainer && (
                        <ActionButton
                          treatment="compact-form"
                          icon={<Sparkles />}
                          disabled={isLoadingSet}
                          onClick={() =>
                            void runOpen(selectedItem.skuKey, "open_all")
                          }
                        >
                          Crack All Packs
                        </ActionButton>
                      )}
                    </>
                  ) : (
                    <ActionButton
                      treatment="compact-form"
                      icon={<Sparkles />}
                      disabled={isLoadingSet}
                      onClick={() =>
                        void runOpen(selectedItem.skuKey, "open_all")
                      }
                    >
                      {isLoadingSet
                        ? "Loading MTGJSON v5…"
                        : isPreview
                          ? "Open Live (MTGJSON v5)"
                          : "Open Preview Pack"}
                    </ActionButton>
                  )}
                  {isPreview ? (
                    <ActionButton
                      treatment="compact-form"
                      icon={<Plus />}
                      onClick={() => addToPreviewShelf(selectedItem)}
                    >
                      Add to Preview Shelf
                    </ActionButton>
                  ) : (
                    <ActionButton
                      treatment="compact-form"
                      emphasis="primary"
                      icon={<ShoppingBag />}
                      onClick={() => {
                        onClose();
                        void navigate(
                          `/market/supply?q=${encodeURIComponent(selectedItem.setName)}`,
                        );
                      }}
                    >
                      {supplyMatch
                        ? `Buy in Supply (${supplyMatch.name})`
                        : serverCatalogMatch
                          ? `Browse Live Supply (${BigInt(serverCatalogMatch.basePriceCoins).toLocaleString()} coins)`
                          : "Browse Live Supply"}
                    </ActionButton>
                  )}
                  {result && (
                    <ActionButton
                      treatment="compact-form"
                      icon={<RefreshCw />}
                      disabled={isLoadingSet}
                      onClick={() =>
                        void runOpen(result.skuKey, result.mode, activeCatalog)
                      }
                    >
                      Open Another
                    </ActionButton>
                  )}
                </div>

                {loadError && <p className={s.badgeWarn}>{loadError}</p>}
                {addedNotice && <p className={s.subtitle}>{addedNotice}</p>}

                <div className={s.manifestBox}>
                  <h4 className={s.manifestTitle}>
                    Physical Slot Order & Collation Manifest
                  </h4>
                  <ul className={s.manifestList}>
                    {resolvedDef?.variants?.[0]?.slots.map((slot) => (
                      <li key={slot.slotIndex} className={s.manifestItem}>
                        <span>
                          #{slot.slotIndex} · {slot.label}
                        </span>
                        <span>
                          ×{slot.count} (Ch. {slot.revealChapter})
                        </span>
                      </li>
                    ))}
                    {resolvedDef?.components?.map((comp, idx) => (
                      <li key={idx} className={s.manifestItem}>
                        <span>{comp.label}</span>
                        <span>
                          {comp.kind === "sub_product"
                            ? `×${comp.quantity} sealed`
                            : comp.kind.replaceAll("_", " ")}
                        </span>
                      </li>
                    ))}
                    {!resolvedDef && (
                      <li className={s.manifestItem}>
                        <span>
                          On-demand MTGJSON v5 set ({selectedItem.setCode})
                        </span>
                        <span>Click Open Live to compile sheets</span>
                      </li>
                    )}
                  </ul>
                </div>
              </div>
            </section>

            {result && (
              <section className={s.revealSection} aria-live="polite">
                <div className={s.revealHeader}>
                  <div>
                    <h4 className={s.manifestTitle}>
                      Mint-on-Open Preview Receipt · {result.receiptId}
                      {openSourceKind === "mtgjson-live"
                        ? " · Live MTGJSON v5"
                        : openSourceKind === "offline-fallback"
                          ? " · Offline Showcase"
                          : ""}
                    </h4>
                    <p className={s.subtitle}>
                      {result.packs.length > 0
                        ? `${result.packs.length} pack${result.packs.length === 1 ? "" : "s"} opened · ${result.totalCards} ordered cards`
                        : `${result.unpackedProducts.reduce((sum, p) => sum + p.quantity, 0)} child sealed items unpacked`}
                    </p>
                  </div>
                  {result.packs.length > 1 && (
                    <div className={s.actionBar}>
                      <SelectMenu
                        label="Choose opened pack to inspect"
                        valuePrefix="Inspect "
                        value={String(packIndex)}
                        options={result.packs.map((pack, idx) => ({
                          value: String(idx),
                          label: `Pack ${idx + 1} of ${result.packs.length} (${pack.cards.length} cards)`,
                        }))}
                        onValueChange={(next) => {
                          setPackIndex(Number(next));
                          setSelectedCardPos(1);
                        }}
                      />
                    </div>
                  )}
                </div>

                {result.unpackedProducts.length > 0 && (
                  <div className={s.unpackGrid}>
                    {result.unpackedProducts.map((child) => (
                      <div key={child.skuKey} className={s.unpackCard}>
                        <span className={s.skuTitle}>
                          ×{child.quantity} {child.title}
                        </span>
                        <span className={s.skuMeta}>{child.skuKey}</span>
                        <ActionButton
                          treatment="compact-form"
                          icon={<Box />}
                          onClick={() =>
                            void runOpen(
                              child.skuKey,
                              activeCatalog.get(child.skuKey)?.isContainer
                                ? "unpack_container"
                                : "open_all",
                              activeCatalog,
                            )
                          }
                        >
                          Open 1 Now
                        </ActionButton>
                      </div>
                    ))}
                  </div>
                )}

                {result.accessories.length > 0 && (
                  <div className={s.skuMeta}>
                    <span className={s.manifestTitle}>Accessories:</span>
                    {result.accessories.map((acc, idx) => (
                      <span key={idx} className={s.badge}>
                        {acc.label}
                      </span>
                    ))}
                  </div>
                )}

                {activePack && activeCard && (
                  <div className={s.revealLayout}>
                    <div className={s.inspectedCardBox}>
                      <CardFace
                        url={activeCard.faceUrl}
                        name={activeCard.name}
                        finish={activeCard.finishKind}
                        promoTypes={activeCard.promoTypes}
                        neonColor={activeCard.neonColor}
                        patternKind={activeCard.patternKind}
                        serialNumber={activeCard.serialNumber}
                        borderColor={activeCard.borderColor}
                        squareCorners={activeCard.squareCorners}
                        interactiveFoil
                        loading="eager"
                      />
                      <div className={s.skuTitle}>{activeCard.name}</div>
                      <div className={s.skuMeta}>
                        <span className={s.badge}>
                          Pos #{activeCard.position} ({activeCard.fromBack} from
                          back)
                        </span>
                        <span className={s.badge}>{activeCard.rarity}</span>
                        <span className={s.badge}>
                          {activeCard.finishKind.replaceAll("_", " ")}
                        </span>
                        {activeCard.serialNumber && (
                          <span className={s.badgeWarn}>
                            #{activeCard.serialNumber}
                          </span>
                        )}
                      </div>
                      <div className={s.subtitle}>{activeCard.slotLabel}</div>
                    </div>

                    <div className={s.cardGrid}>
                      {activePack.cards.map((card) => (
                        <button
                          key={`${activePack.packCode}-${card.position}`}
                          type="button"
                          className={s.cardButton}
                          aria-pressed={activeCard.position === card.position}
                          onClick={() => setSelectedCardPos(card.position)}
                        >
                          <div className={s.cardSlotCaption}>
                            <span>#{card.position}</span>
                            <span>{card.fromBack} back</span>
                          </div>
                          <CardFace
                            url={card.faceUrl}
                            name={card.name}
                            finish={card.finishKind}
                            promoTypes={card.promoTypes}
                            neonColor={card.neonColor}
                            patternKind={card.patternKind}
                            serialNumber={card.serialNumber}
                            borderColor={card.borderColor}
                            squareCorners={card.squareCorners}
                            loading="lazy"
                          />
                          <div className={s.cardNameCaption}>{card.name}</div>
                        </button>
                      ))}
                    </div>
                  </div>
                )}
              </section>
            )}
        </div>
      </div>
    </Dialog>
  );
}
