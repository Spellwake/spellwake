import { scryfallImage } from "../data/scryfall-images";
import { useMemo } from "react";
import { useQueries, useQuery } from "@tanstack/react-query";
import {
  UNLIMITED_BASIC_LAND_PRINTINGS,
  isUnlimitedBasicLandPrinting,
  type CardMetadata,
  type CatalogueLabels,
} from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "../data/account";
import {
  formatDisplayNameFromSlug,
  parseCardCharacteristics,
  parseManaCostSymbols,
} from "../data/card-metadata-adapter";
import { CONSTRUCTED_FORMAT_NAMES, isConstructedFormat } from "../data/formats";
import {
  formatPrintingTreatment,
  parseBorderColor,
} from "../cosmetics/card-foils";
import {
  orderPrintings,
  RARITIES,
  type CardsSource,
  type OwnedCard,
  type OwnedPrinting,
  type Rarity,
} from "./card-sources";
import {
  READ_ATTEMPTS,
  useInventoryGap,
  useWholeInventory,
} from "./connected-inventory";

const LOAD_FAILED = "Couldn’t load your cards.";
const MORE_FAILED = "Couldn’t load more cards.";
const LOOKUP_SIZE = 100;

const rarityOf = (rarity: string): Rarity | null =>
  (RARITIES as readonly string[]).includes(rarity) ? (rarity as Rarity) : null;

/** Names and printing labels for one page of owned printings: the printings first, then their cards. */
export function usePageLabels(pages: readonly (readonly string[])[]) {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  return useQueries({
    queries: pages.map((printingIds) => ({
      queryKey: [
        "collection-labels",
        owner?.accountId,
        owner?.sessionId,
        printingIds,
      ],
      enabled: !!owner && !!services && printingIds.length > 0,
      staleTime: Infinity,
      retry: READ_ATTEMPTS - 1,
      queryFn: async ({
        signal,
      }: {
        signal: AbortSignal;
      }): Promise<CatalogueLabels> => {
        if (!owner || !services) throw new Error("Sign in to load cards.");
        const look = async (definitionIds: string[], ids: string[]) => {
          const result = await services.api.catalogue(
            await ownerBearer(services, owner),
            { definitionIds, printingIds: ids },
            signal,
          );
          if (result.status !== "success")
            throw new Error("Card names could not be loaded.");
          return result.data;
        };
        const printings = (await look([], [...printingIds])).printings;
        const definitionIds = [
          ...new Set(printings.map((printing) => printing.definitionId)),
        ];
        const cards: CatalogueLabels["cards"] = [];
        for (let at = 0; at < definitionIds.length; at += LOOKUP_SIZE)
          cards.push(
            ...(await look(definitionIds.slice(at, at + LOOKUP_SIZE), []))
              .cards,
          );
        return { cards, printings };
      },
    })),
    // Combined results keep their identity until a page's data changes.
    combine: (results) => ({
      pages: results.map((result) => result.data),
      isError: results.some((result) => result.isError),
      isPending: results.some(
        (result, index) => result.isPending && (pages[index]?.length ?? 0) > 0,
      ),
    }),
  });
}

/** Rich metadata (type, rules, mana value, colors, legality) for printing pages. */
export function usePageCardMetadata(pages: readonly (readonly string[])[]) {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  return useQueries({
    queries: pages.map((printingIds) => ({
      queryKey: [
        "collection-card-metadata",
        owner?.accountId,
        owner?.sessionId,
        printingIds,
      ],
      enabled: !!owner && !!services && printingIds.length > 0,
      staleTime: 5 * 60_000,
      retry: 1,
      queryFn: async ({
        signal,
      }: {
        signal: AbortSignal;
      }): Promise<CardMetadata[]> => {
        if (!owner || !services) return [];
        const bearer = await ownerBearer(services, owner);
        const out: CardMetadata[] = [];
        for (let at = 0; at < printingIds.length; at += LOOKUP_SIZE) {
          const res = await services.api.cardMetadata(
            bearer,
            { printingIds: printingIds.slice(at, at + LOOKUP_SIZE) },
            signal,
          );
          if (res.status !== "success") {
            throw new Error("Card metadata could not be loaded.");
          }
          out.push(...res.data.printings, ...res.data.definitions);
        }
        return out;
      },
    })),
    combine: (results) =>
      results.flatMap((result) => result.data ?? []),
  });
}

const UNLIMITED_BASIC_CACHE_KEY = "spellwake.unlimited-basic-printing-ids.v1";
const UNLIMITED_BASIC_CACHE_SIGNATURE = UNLIMITED_BASIC_LAND_PRINTINGS.map(
  (entry) => `${entry.setCode}:${entry.collectorNumber}:${entry.finish}`,
).join(",");

function readCachedUnlimitedBasicIds(): string[] | undefined {
  if (typeof window === "undefined") return undefined;
  try {
    const raw = window.localStorage.getItem(UNLIMITED_BASIC_CACHE_KEY);
    if (!raw) return undefined;
    const parsed = JSON.parse(raw) as {
      signature?: unknown;
      ids?: unknown;
    };
    if (
      parsed.signature !== UNLIMITED_BASIC_CACHE_SIGNATURE ||
      !Array.isArray(parsed.ids) ||
      parsed.ids.length !== UNLIMITED_BASIC_LAND_PRINTINGS.length ||
      !parsed.ids.every((id): id is string => typeof id === "string" && id.length > 0)
    ) {
      return undefined;
    }
    return parsed.ids;
  } catch {
    return undefined;
  }
}

function writeCachedUnlimitedBasicIds(ids: readonly string[]): void {
  if (
    typeof window === "undefined" ||
    ids.length !== UNLIMITED_BASIC_LAND_PRINTINGS.length
  ) {
    return;
  }
  try {
    window.localStorage.setItem(
      UNLIMITED_BASIC_CACHE_KEY,
      JSON.stringify({
        signature: UNLIMITED_BASIC_CACHE_SIGNATURE,
        ids,
      }),
    );
  } catch {
    // Storage quota or privacy mode; non-fatal.
  }
}

/** Resolves the 6 canonical unlimited basic land printing IDs once per session. */
function useUnlimitedBasicLandPrintingIds(enabled: boolean): {
  ids: readonly string[];
  isPending: boolean;
} {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  const isEnabled = enabled && Boolean(owner && services);
  const cachedIds = useMemo(() => readCachedUnlimitedBasicIds(), []);
  const query = useQuery({
    queryKey: [
      "collection-unlimited-basic-printings",
      owner?.accountId,
      owner?.sessionId,
      UNLIMITED_BASIC_CACHE_SIGNATURE,
    ],
    enabled: isEnabled,
    initialData: cachedIds,
    staleTime: Infinity,
    retry: 1,
    queryFn: async ({ signal }): Promise<string[]> => {
      if (!owner || !services) return [];
      const bearer = await ownerBearer(services, owner);
      const ids = await Promise.all(
        UNLIMITED_BASIC_LAND_PRINTINGS.map(async (entry) => {
          const cardsRes = await services.api.cards(
            bearer,
            entry.name,
            true,
            null,
            signal,
          );
          if (cardsRes.status !== "success") return null;
          const def = cardsRes.data.items.find(
            (c) => c.name.toLowerCase() === entry.name.toLowerCase(),
          );
          if (!def) return null;
          let after: string | null = null;
          for (let page = 0; page < 40; page++) {
            const printingsRes = await services.api.printings(
              bearer,
              def.id,
              after,
              signal,
            );
            if (printingsRes.status !== "success") return null;
            const match = printingsRes.data.items.find((p) =>
              isUnlimitedBasicLandPrinting({
                setCode: p.set.code,
                collectorNumber: p.collectorNumber,
                finish: p.finish,
              }),
            );
            if (match) return match.id;
            if (!printingsRes.data.nextCursor) return null;
            after = printingsRes.data.nextCursor;
          }
          return null;
        }),
      );
      const resolved = ids.filter((id): id is string => id !== null);
      writeCachedUnlimitedBasicIds(resolved);
      return resolved;
    },
  });
  return {
    ids: query.data ?? [],
    isPending: isEnabled && query.isPending && !query.isError,
  };
}

/**
 * The account's owned cards, combining catalogue printing labels with rich
 * metadata (type, rules, mana value, colors, and format legality) whenever the
 * metadata endpoint returns them.
 */
export function useConnectedCards(enabled = true): CardsSource {
  const gap = useInventoryGap();
  const inventory = useWholeInventory(enabled);
  const unlimitedBasics = useUnlimitedBasicLandPrintingIds(enabled);
  const unlimitedBasicIds = unlimitedBasics.ids;
  const unlimitedBasicPending = unlimitedBasics.isPending;
  const printingPages = useMemo(() => {
    if (!enabled) return [];
    const seen = new Set<string>();
    const pages = inventory.pages.map((items) =>
      items.flatMap((item) => {
        if (item.asset.kind !== "card") return [];
        seen.add(item.asset.printingId);
        return [item.asset.printingId];
      }),
    );
    const missingBasics = unlimitedBasicIds.filter((id) => !seen.has(id));
    if (missingBasics.length > 0) {
      pages.push(missingBasics);
    }
    return pages;
  }, [enabled, inventory.pages, unlimitedBasicIds]);
  const labels = usePageLabels(printingPages);
  const metadataList = usePageCardMetadata(printingPages);
  const labelsFailed = labels.isError;
  const labelsPending = labels.isPending;
  const labelData = labels.pages;
  const { cards, formats, hasRichTypes, hasRichColors, hasRichMana } = useMemo(() => {
    const owned = new Map<string, number>();
    for (const items of inventory.pages)
      for (const item of items)
        if (item.asset.kind === "card")
          // Only copies usable now: those held by trades or listings are left out.
          owned.set(item.asset.printingId, Number(item.available));
    const metaByDef = new Map<string, CardMetadata>();
    const metaByPrinting = new Map<string, CardMetadata>();
    for (const meta of metadataList) {
      metaByDef.set(meta.definitionId, meta);
      metaByPrinting.set(meta.printingId, meta);
    }
    const formatNames = new Set<string>();
    const cardMeta = new Map<
      string,
      NonNullable<CatalogueLabels["cards"][number]>
    >();
    const printingsByCard = new Map<string, OwnedPrinting[]>();
    for (const page of labelData) {
      for (const card of page?.cards ?? []) cardMeta.set(card.id, card);
      for (const printing of page?.printings ?? []) {
        const setCode = printing.set.code?.toUpperCase() ?? null;
        const isUnlimitedBasic = isUnlimitedBasicLandPrinting({
          setCode,
          collectorNumber: printing.collectorNumber,
          finish: printing.finish,
        });
        const copies = owned.get(printing.id) ?? 0;
        if (!copies && !isUnlimitedBasic) continue;
        const list = printingsByCard.get(printing.definitionId) ?? [];
        if (list.some((existing) => existing.id === printing.id)) continue;
        const squareCorners =
          Boolean(printing.squareCorners) ||
          setCode === "CED" ||
          setCode === "CEI";
        const borderColor =
          parseBorderColor(printing.borderColor) ??
          (squareCorners ? ("gold" as const) : null);
        const isRawNonfoil =
          printing.finish.trim().toLowerCase() === "nonfoil" ||
          printing.finish.trim().toLowerCase() === "non-foil";
        const promoTypes =
          !isRawNonfoil && printing.promoTypes && printing.promoTypes.length > 0
            ? printing.promoTypes
            : null;
        const meta = metaByPrinting.get(printing.id);
        const normalizedLayout = printing.layout?.trim().toLowerCase() ?? "";
        const hasBackFace =
          Boolean(printing.backImageRef) ||
          [
            "transform",
            "modal_dfc",
            "reversible_card",
            "double_faced_token",
          ].includes(normalizedLayout);
        const resolveBackUrl = (): string | null => {
          if (!hasBackFace) return null;
          if (printing.backImageRef?.startsWith("https://")) {
            return printing.backImageRef;
          }
          return (
            (printing.backImageRef
              ? scryfallImage(printing.backImageRef, "normal", "back")
              : null) ?? scryfallImage(printing.externalPrintingRef, "normal", "back")
          );
        };
        const flavorName = printing.flavorName ?? meta?.flavorName ?? null;
        list.push({
          id: printing.id,
          ...(flavorName ? { flavorName } : {}),
          setCode,
          setName: printing.set.name,
          number: printing.collectorNumber,
          finish: formatPrintingTreatment({
            finish: printing.finish,
            promoTypes,
            frameEffects: printing.frameEffects ?? null,
            borderColor: printing.borderColor ?? null,
            fullArt: printing.fullArt ?? null,
          }),
          rarity: rarityOf(printing.rarity),
          copies,
          faceUrl:
            meta?.imageUrl ??
            scryfallImage(printing.externalPrintingRef, "normal"),
          backUrl: resolveBackUrl(),
          ...(promoTypes ? { promoTypes } : {}),
          ...(printing.layout ? { layout: printing.layout } : {}),
          ...(squareCorners ? { squareCorners: true } : {}),
          ...(borderColor ? { borderColor } : {}),
          ...(printing.isUniversesBeyond != null
            ? { isUniversesBeyond: printing.isUniversesBeyond }
            : {}),
          ...(isUnlimitedBasic ? { isUnlimitedBasic: true } : {}),
        });
        printingsByCard.set(printing.definitionId, list);
      }
    }
    let anyTypes = false;
    let anyColors = false;
    let anyMana = false;
    // A card whose name is not yet known is left out until it is.
    const built = [...printingsByCard].flatMap(([id, printings]): OwnedCard[] => {
      const catMeta = cardMeta.get(id);
      if (!catMeta) return [];
      const ordered = orderPrintings(printings);
      const anyUb = ordered.some((p) => p.isUniversesBeyond === true);
      const anyUnlimitedBasic = ordered.some((p) => p.isUnlimitedBasic === true);
      const richMeta = metaByDef.get(id);
      const parsed = richMeta ? parseCardCharacteristics(richMeta) : null;
      const type = catMeta.typeLine ?? parsed?.typeLine ?? null;
      const colors = catMeta.colors ?? parsed?.colors ?? null;
      const manaValue = catMeta.manaValue ?? parsed?.manaValue ?? null;
      if (type) anyTypes = true;
      if (colors) anyColors = true;
      if (manaValue !== null && manaValue !== undefined) {
        anyMana = true;
      }
      let legality: Record<string, string> | null = catMeta.legalities ?? null;
      if (richMeta && Object.keys(richMeta.legalities).length > 0) {
        legality = { ...(legality ?? {}) };
        for (const [k, v] of Object.entries(richMeta.legalities)) {
          const display = formatDisplayNameFromSlug(k);
          formatNames.add(display);
          legality[display.toLowerCase()] = v.toLowerCase();
          legality[k.toLowerCase()] = v.toLowerCase();
        }
      }
      return [
        {
          id,
          name: catMeta.name,
          copies: ordered.reduce((sum, printing) => sum + printing.copies, 0),
          printings: ordered,
          type,
          rules: parsed?.rulesText ?? null,
          manaValue,
          colors,
          identity: catMeta.colorIdentity ?? parsed?.colorIdentity ?? null,
          legality,
          ...(parsed?.manaCost ? { cost: parseManaCostSymbols(parsed.manaCost) } : {}),
          ...(catMeta.isGameChanger != null
            ? { isGameChanger: catMeta.isGameChanger }
            : {}),
          ...(anyUb ? { isUniversesBeyond: true } : {}),
          ...(anyUnlimitedBasic ? { isUnlimitedBasic: true } : {}),
        },
      ];
    });
    return {
      cards: built,
      formats:
        formatNames.size > 0
          ? [...formatNames].sort((a, b) => a.localeCompare(b))
          : null,
      hasRichTypes: anyTypes,
      hasRichColors: anyColors,
      hasRichMana: anyMana,
    };
  }, [inventory.pages, labelData, metadataList]);

  const facets = useMemo(() => {
    const formatSet = new Set<string>();
    let hasColor = false;
    let hasType = false;
    let hasManaValue = false;
    for (const card of cards) {
      if (card.colors !== null || card.identity !== null) hasColor = true;
      if (card.type !== null) hasType = true;
      if (card.manaValue !== null) hasManaValue = true;
      if (card.legality) {
        for (const fmt of Object.keys(card.legality)) formatSet.add(fmt);
      }
    }
    return {
      formats: formatSet.size > 0 ? [...formatSet].sort() : null,
      color: hasColor,
      type: hasType,
      rarity: true,
      manaValue: hasManaValue,
    };
  }, [cards]);

  const availableFormats = useMemo(() => {
    const merged = new Set<string>(CONSTRUCTED_FORMAT_NAMES);
    for (const fmt of formats ?? []) {
      if (isConstructedFormat(fmt)) merged.add(fmt);
    }
    for (const fmt of facets.formats ?? []) {
      const display = formatDisplayNameFromSlug(fmt);
      if (isConstructedFormat(display)) merged.add(display);
    }
    return [...merged].sort((a, b) => a.localeCompare(b));
  }, [formats, facets.formats]);

  if (gap) return { status: gap };
  if (
    inventory.isPending ||
    inventory.isAppending ||
    unlimitedBasicPending ||
    labelsPending
  )
    return { status: "loading" };
  const isUnread = inventory.isExhausted && inventory.pages.length === 0;
  return {
    status: "ready",
    cards,
    facets: {
      formats: availableFormats,
      color: hasRichColors || facets.color,
      type: hasRichTypes || facets.type,
      rarity: true,
      manaValue: hasRichMana || facets.manaValue,
      finish: true,
      universesBeyond: true,
    },
    isAppending: inventory.isAppending || labelsPending,
    failure:
      inventory.isExhausted || labelsFailed
        ? isUnread || cards.length === 0
          ? LOAD_FAILED
          : MORE_FAILED
        : null,
    isUnread: isUnread || (labelsFailed && cards.length === 0),
  };
}
