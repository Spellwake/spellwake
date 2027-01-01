import { recoverRead } from "../../data/recover-read";
import { useCallback, useMemo, useState, type ReactElement } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  isUnlimitedBasicLandPrinting,
  UNLIMITED_BASIC_LAND_PRINTINGS,
  type AppearanceSelection,
  type CardMetadata,
  type CubeMode,
  type CubeRules,
} from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { useConnectedCards } from "../../collection/connected-cards";
import type { MtgColorFilterValue } from "../../components/ColorSelector";
import {
  appearanceOf,
  resolveDefaultSelection,
  useAccountDefaultSelection,
  useConnectedAppearanceOptions,
} from "../../cosmetics/connected-cosmetics";
import type { DefaultSelection } from "../../cosmetics/cosmetic-sources";
import { ownerBearer } from "../../data/account";
import { isExcludedCatalogueCard } from "../../data/catalogue-policy";
import { toArtCropUrl } from "../../data/scryfall-images";
import {
  builderCardFromMetadata,
  matchesBuilderColorFilter,
  matchesBuilderTypeFilter,
  parseCardCharacteristics,
} from "../../data/card-metadata-adapter";
import { useDebouncedValue } from "../../lib/use-debounced-value";
import {
  friendlyErrorMessage,
  friendlyFailMessage,
} from "../../lib/friendly-errors";
import {
  CubeBuilderPage,
  type CubeBuilderData,
  type CubeBuilderSource,
  type CubeCard,
  type CubeEntry,
} from "./CubeBuilderPage";

const MIN_SEARCH_CHARS = 2;

function cubeCardFromMetadata(meta: CardMetadata): CubeCard {
  const facts = builderCardFromMetadata(meta);
  return {
    definitionId: meta.definitionId,
    printingId: meta.printingId,
    name: facts.name,
    ...(facts.flavorName ? { flavorName: facts.flavorName } : {}),
    type: facts.type,
    rules: facts.rules || null,
    manaValue: facts.manaValue,
    colors: facts.colors,
    cost: facts.cost,
    faceUrl: facts.faceUrl || null,
    backUrl: facts.backUrl ?? null,
    finish: meta.finish ?? facts.finish ?? null,
    layout: meta.layout ?? facts.layout ?? null,
    promoTypes: facts.promoTypes ?? null,
    setCode: meta.setCode ?? facts.printing?.set ?? null,
    collectorNumber:
      parseCardCharacteristics(meta).collectorNumber ??
      facts.printing?.number ??
      null,
    ...(facts.isUniversesBeyond != null
      ? { isUniversesBeyond: facts.isUniversesBeyond }
      : {}),
  };
}

const DEFAULT_STANDARD_RULES: CubeRules = {
  draftMethod: "booster_draft",
  packCount: 3,
  packSize: 15,
  picksPerPass: 1,
  burnsPerPass: 0,
  collationMode: "random",
  collationSlots: null,
  isCommanderCube: false,
  minDeckSize: 40,
  startingLife: 20,
  unlimitedBasicLands: true,
};

const DEFAULT_COMMANDER_RULES: CubeRules = {
  draftMethod: "booster_draft",
  packCount: 3,
  packSize: 20,
  picksPerPass: 2,
  burnsPerPass: 0,
  collationMode: "random",
  collationSlots: null,
  isCommanderCube: true,
  minDeckSize: 60,
  startingLife: 40,
  unlimitedBasicLands: true,
};

type RawCubeAppearance = {
  backId: string | null;
  sleeveId: string | null;
  diceId: string | null;
  playmatId: string | null;
};

function parseRawAppearance(c: Record<string, unknown>): RawCubeAppearance | null {
  const backId =
    typeof c.back_id === "string"
      ? c.back_id
      : typeof c.backId === "string"
        ? c.backId
        : null;
  const sleeveId =
    typeof c.sleeve_id === "string"
      ? c.sleeve_id
      : typeof c.sleeveId === "string"
        ? c.sleeveId
        : null;
  const diceId =
    typeof c.dice_id === "string"
      ? c.dice_id
      : typeof c.diceId === "string"
        ? c.diceId
        : null;
  const playmatId =
    typeof c.playmat_id === "string"
      ? c.playmat_id
      : typeof c.playmatId === "string"
        ? c.playmatId
        : null;
  if (!backId && !sleeveId && !diceId && !playmatId) return null;
  return { backId, sleeveId, diceId, playmatId };
}

function parseDetail(
  raw: {
    cube: Record<string, unknown>;
    revision: Record<string, unknown> | null;
    entries: Array<Record<string, unknown>>;
  },
  fallbackId: string,
): { data: CubeBuilderData; rawAppearance: RawCubeAppearance | null } {
  const c = raw.cube;
  const r = raw.revision ?? {};
  const rs = (
    r.rules_snapshot && typeof r.rules_snapshot === "object"
      ? r.rules_snapshot
      : r.rulesSnapshot && typeof r.rulesSnapshot === "object"
        ? r.rulesSnapshot
        : {}
  ) as Record<string, unknown>;
  const mode: CubeMode = c.mode === "collection" ? "collection" : "open";
  const isCommanderCube = Boolean(
    rs.isCommanderCube ??
      rs.is_commander_cube ??
      r.isCommanderCube ??
      r.is_commander_cube ??
      c.isCommanderCube ??
      c.is_commander_cube ??
      false,
  );
  const base = isCommanderCube
    ? DEFAULT_COMMANDER_RULES
    : DEFAULT_STANDARD_RULES;

  const rawCollationMode =
    rs.collationMode ??
    rs.collation_mode ??
    r.collationMode ??
    r.collation_mode ??
    c.collationMode ??
    c.collation_mode;
  const rawCollationSlots =
    rs.collationSlots ??
    rs.collation_slots ??
    r.collationSlots ??
    r.collation_slots ??
    c.collationSlots ??
    c.collation_slots;

  const rules: CubeRules = {
    draftMethod:
      (rs.draftMethod ??
        rs.draft_method ??
        r.draftMethod ??
        r.draft_method ??
        c.defaultDraftMethod ??
        c.default_draft_method) === "sealed"
        ? "sealed"
        : "booster_draft",
    packCount: Number(
      rs.packCount ??
        rs.pack_count ??
        r.packCount ??
        r.pack_count ??
        c.defaultPackCount ??
        c.default_pack_count ??
        base.packCount,
    ),
    packSize: Number(
      rs.packSize ??
        rs.pack_size ??
        r.packSize ??
        r.pack_size ??
        c.defaultPackSize ??
        c.default_pack_size ??
        base.packSize,
    ),
    picksPerPass: Number(
      rs.picksPerPass ??
        rs.picks_per_pass ??
        r.picksPerPass ??
        r.picks_per_pass ??
        c.defaultPicksPerPass ??
        c.default_picks_per_pass ??
        base.picksPerPass,
    ),
    burnsPerPass: Number(
      rs.burnsPerPass ??
        rs.burns_per_pass ??
        r.burnsPerPass ??
        r.burns_per_pass ??
        c.defaultBurnsPerPass ??
        c.default_burns_per_pass ??
        base.burnsPerPass,
    ),
    collationMode:
      rawCollationMode === "tagged_slots" ? "tagged_slots" : "random",
    collationSlots: Array.isArray(rawCollationSlots)
      ? (rawCollationSlots as CubeRules["collationSlots"])
      : null,
    isCommanderCube,
    minDeckSize: Number(
      rs.minDeckSize ??
        rs.min_deck_size ??
        r.minDeckSize ??
        r.min_deck_size ??
        c.minDeckSize ??
        c.min_deck_size ??
        base.minDeckSize,
    ),
    startingLife: Number(
      rs.startingLife ??
        rs.starting_life ??
        r.startingLife ??
        r.starting_life ??
        c.startingLife ??
        c.starting_life ??
        base.startingLife,
    ),
    unlimitedBasicLands: Boolean(
      rs.unlimitedBasicLands ??
        rs.unlimited_basic_lands ??
        r.unlimitedBasicLands ??
        r.unlimited_basic_lands ??
        c.unlimitedBasicLands ??
        c.unlimited_basic_lands ??
        base.unlimitedBasicLands,
    ),
  };

  const entries: CubeEntry[] = raw.entries.map((item, idx) => {
    const definitionId = String(
      item.definitionId ?? item.definition_id ?? `entry-${idx}`,
    );
    const printingId =
      typeof item.printingId === "string"
        ? item.printingId
        : typeof item.printing_id === "string"
          ? item.printing_id
          : null;
    const id =
      typeof item.id === "string" && item.id.length > 0
        ? item.id
        : `${definitionId}:${printingId ?? "default"}:${idx}`;
    const name = String(
      item.cardName ?? item.card_name ?? item.name ?? definitionId,
    );
    const quantity = Math.max(1, Number(item.quantity ?? 1));
    const tags = Array.isArray(item.tags)
      ? item.tags.filter((t): t is string => typeof t === "string")
      : [];
    return {
      id,
      definitionId,
      printingId,
      name,
      quantity,
      tags,
    };
  });

  return {
    data: {
      id: String(c.id ?? fallbackId),
      mode,
      name: String(c.name ?? "Untitled Cube"),
      description: typeof c.description === "string" ? c.description : null,
      faceDefinitionId:
        typeof c.faceDefinitionId === "string"
          ? c.faceDefinitionId
          : typeof c.face_definition_id === "string"
            ? c.face_definition_id
            : null,
      facePrintingId:
        typeof c.facePrintingId === "string"
          ? c.facePrintingId
          : typeof c.face_printing_id === "string"
            ? c.face_printing_id
            : null,
      appearance: null,
      rules,
      entries,
    },
    rawAppearance: parseRawAppearance(c),
  };
}

/** Connected Cube Builder route backed by `/v1/cubes/:cubeId`, shared cosmetics defaults, and real card search. */
export function CubeBuilderRoute(): ReactElement {
  const { cubeId } = useParams();
  const [searchParams] = useSearchParams();
  const navigate = useNavigate();
  const isNew = cubeId === "new";
  const newMode: CubeMode =
    searchParams.get("mode") === "collection" ? "collection" : "open";
  const newIsCommander = searchParams.get("kind") === "commander";
  const { state, services } = useAccount();
  const queryClient = useQueryClient();

  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;

  const allOptions = useConnectedAppearanceOptions();
  const appearanceOptions = useMemo(() => ({
    ...allOptions,
    categories: allOptions.categories.filter((kind) => kind !== "pet"),
    optional: allOptions.optional.filter((kind) => kind !== "pet"),
  }), [allOptions]);
  const accountDefaults = useAccountDefaultSelection();

  const [searchQuery, setSearchQuery] = useState("");
  const [searchColor, setSearchColor] = useState<MtgColorFilterValue>("All");
  const [searchType, setSearchType] = useState("All");
  const trimmedQuery = searchQuery.trim();
  const hasSearchQuery = trimmedQuery.length >= MIN_SEARCH_CHARS;
  const debouncedQuery = useDebouncedValue(
    hasSearchQuery ? trimmedQuery : "",
    220,
  );

  const detailQuery = useQuery({
    ...recoverRead,
    queryKey: ["cube-detail", cubeId, owner?.accountId, owner?.sessionId],
    enabled: Boolean(owner && services && cubeId && !isNew),
    queryFn: async ({ signal }) => {
      if (!owner || !services || !cubeId) {
        throw new Error("Sign in to load this cube.");
      }
      const token = await ownerBearer(services, owner);
      const res = await services.api.readCubeDetail(token, cubeId, signal);
      if (res.status !== "success") {
        throw new Error("Couldn’t load this cube.");
      }
      return parseDetail(res.data, cubeId);
    },
  });

  const cubeMode: CubeMode = isNew
    ? newMode
    : (detailQuery.data?.data.mode ?? "open");
  const isCollectionCube = cubeMode === "collection";
  const collectionCards = useConnectedCards(isCollectionCube);
  const matchesUnlimitedBasicQuery =
    debouncedQuery.length > 0 &&
    UNLIMITED_BASIC_LAND_PRINTINGS.some((entry) =>
      entry.name.toLowerCase().includes(debouncedQuery.toLowerCase()),
    );

  const richSearch = useQuery({
    queryKey: [
      "cube-builder-rich-search",
      owner?.accountId,
      owner?.sessionId,
      debouncedQuery,
    ],
    enabled: Boolean(
      owner &&
        services &&
        debouncedQuery.length > 0 &&
        (!isCollectionCube || matchesUnlimitedBasicQuery),
    ),
    staleTime: 60_000,
    retry: 1,
    queryFn: async ({ signal }): Promise<CardMetadata[]> => {
      if (!owner || !services) return [];
      const res = await services.api.searchCardsRich(
        await ownerBearer(services, owner),
        { query: debouncedQuery, limit: 60, uniqueCards: true },
        signal,
      );
      if (res.status !== "success") {
        throw new Error("Couldn’t search card metadata.");
      }
      return res.data.items;
    },
  });

  const searchResults = useMemo((): CubeCard[] => {
    const q = debouncedQuery.toLowerCase();
    if (q.length === 0) return [];
    const matchesFilters = (card: CubeCard): boolean =>
      !isExcludedCatalogueCard({ layout: card.layout, typeLine: card.type }) &&
      matchesBuilderColorFilter(
        {
          colors: card.colors as ("W" | "U" | "B" | "R" | "G")[],
          type: card.type,
          cost: card.cost,
        },
        searchColor,
      ) && matchesBuilderTypeFilter({ type: card.type }, searchType);

    if (isCollectionCube) {
      const ownedCards =
        collectionCards.status === "ready" ? collectionCards.cards : [];
      const seenDefinitions = new Set<string>();
      const mapped: CubeCard[] = [];
      for (const ownedCard of ownedCards) {
        const primary = ownedCard.printings[0];
        if (!primary) continue;
        if (!ownedCard.name.toLowerCase().includes(q)) continue;
        seenDefinitions.add(ownedCard.id);
        mapped.push({
          definitionId: ownedCard.id,
          printingId: primary.id,
          name: ownedCard.name,
          ...(primary.flavorName ? { flavorName: primary.flavorName } : {}),
          type: ownedCard.type ?? "Card",
          rules: ownedCard.rules ?? null,
          manaValue: ownedCard.manaValue ?? 0,
          colors: ownedCard.colors ?? [],
          cost: ownedCard.cost ?? [],
          faceUrl: primary.faceUrl ?? null,
          backUrl: primary.backUrl ?? null,
          finish: primary.finish ?? null,
          layout: primary.layout ?? null,
          promoTypes: primary.promoTypes ?? null,
          serialNumber: primary.serialNumber ?? null,
          borderColor: primary.borderColor ?? null,
          squareCorners: primary.squareCorners ?? false,
          setCode: primary.setCode ?? null,
          collectorNumber: primary.number ?? null,
          ...((primary.isUniversesBeyond ?? ownedCard.isUniversesBeyond) != null
            ? {
                isUniversesBeyond:
                  primary.isUniversesBeyond ?? ownedCard.isUniversesBeyond,
              }
            : {}),
        });
      }
      if (matchesUnlimitedBasicQuery) {
        for (const meta of richSearch.data ?? []) {
          if (seenDefinitions.has(meta.definitionId)) continue;
          const collectorNumber =
            parseCardCharacteristics(meta).collectorNumber;
          if (
            !isUnlimitedBasicLandPrinting({
              setCode: meta.setCode,
              collectorNumber,
              finish: "nonfoil",
            })
          ) {
            continue;
          }
          seenDefinitions.add(meta.definitionId);
          mapped.push(cubeCardFromMetadata(meta));
        }
      }
      return mapped.filter(matchesFilters);
    }

    const seenDefinitions = new Set<string>();
    const mapped: CubeCard[] = [];
    for (const meta of richSearch.data ?? []) {
      if (seenDefinitions.has(meta.definitionId)) continue;
      seenDefinitions.add(meta.definitionId);
      mapped.push(cubeCardFromMetadata(meta));
    }
    return mapped.filter(matchesFilters);
  }, [
    isCollectionCube,
    collectionCards,
    matchesUnlimitedBasicQuery,
    debouncedQuery,
    richSearch.data,
    searchColor,
    searchType,
  ]);

  const entryDefinitionIds = useMemo(() => {
    const ids = new Set<string>();
    for (const entry of detailQuery.data?.data.entries ?? []) {
      ids.add(entry.definitionId);
    }
    return [...ids].sort();
  }, [detailQuery.data?.data.entries]);

  const entryMetadataQuery = useQuery({
    queryKey: [
      "cube-entry-metadata",
      owner?.accountId,
      owner?.sessionId,
      entryDefinitionIds.join(","),
    ],
    enabled: Boolean(owner && services && entryDefinitionIds.length > 0),
    staleTime: 5 * 60_000,
    retry: 1,
    queryFn: async ({ signal }): Promise<ReadonlyMap<string, CubeCard>> => {
      if (!owner || !services || entryDefinitionIds.length === 0) {
        return new Map();
      }
      const token = await ownerBearer(services, owner);
      const byDefId = new Map<string, CubeCard>();
      for (let at = 0; at < entryDefinitionIds.length; at += 100) {
        const res = await services.api.cardMetadata(
          token,
          { definitionIds: entryDefinitionIds.slice(at, at + 100) },
          signal,
        );
        if (res.status !== "success") continue;
        for (const meta of res.data.definitions) {
          byDefId.set(meta.definitionId, cubeCardFromMetadata(meta));
        }
      }
      return byDefId;
    },
  });

  const newDraftCube = useMemo(
    (): CubeBuilderData => ({
      id: "new",
      mode: newMode,
      name: "Untitled",
      description: null,
      faceDefinitionId: null,
      facePrintingId: null,
      appearance: accountDefaults.defaults,
      rules: newIsCommander ? DEFAULT_COMMANDER_RULES : DEFAULT_STANDARD_RULES,
      entries: [],
    }),
    [newMode, newIsCommander, accountDefaults.defaults],
  );

  const hydratedCube = useMemo((): CubeBuilderData | null => {
    if (isNew) return newDraftCube;
    const parsed = detailQuery.data;
    if (!parsed) return null;
    const base = parsed.data;
    const resolvedAppearance =
      parsed.rawAppearance &&
      parsed.rawAppearance.backId &&
      parsed.rawAppearance.diceId
        ? resolveDefaultSelection(
            {
              backId: parsed.rawAppearance.backId,
              sleeveId: parsed.rawAppearance.sleeveId,
              diceId: parsed.rawAppearance.diceId,
              playmatId: parsed.rawAppearance.playmatId,
            },
            appearanceOptions.items.items,
            accountDefaults.wearDefaults,
            accountDefaults.playmatEffectDefault,
          )
        : accountDefaults.defaults;
    const metaByDefId = entryMetadataQuery.data;
    return {
      ...base,
      appearance: resolvedAppearance,
      entries:
        metaByDefId && metaByDefId.size > 0
          ? base.entries.map((entry) => {
              const card = metaByDefId.get(entry.definitionId);
              return card ? { ...entry, name: card.name, card } : entry;
            })
          : base.entries,
    };
  }, [
    isNew,
    newDraftCube,
    detailQuery.data,
    appearanceOptions.items.items,
    accountDefaults.defaults,
    accountDefaults.wearDefaults,
    accountDefaults.playmatEffectDefault,
    entryMetadataQuery.data,
  ]);

  const save = useCallback(
    async (draft: {
      name: string;
      description: string | null;
      faceDefinitionId: string | null;
      facePrintingId: string | null;
      appearance: DefaultSelection | null;
      rules: CubeRules;
      entries: readonly CubeEntry[];
    }) => {
      if (!owner || !services || !cubeId) {
        return { ok: false as const, message: "Sign in to save this cube." };
      }
      const token = await ownerBearer(services, owner);
      let targetCubeId = cubeId;
      if (isNew) {
        const created = await services.api.createCube(token, {
          mode: newMode,
          name: draft.name,
          isCommanderCube: draft.rules.isCommanderCube,
        });
        if (created.status !== "success") {
          return {
            ok: false as const,
            message:
              created.status === "error"
                ? created.message
                : "Couldn’t create this cube.",
          };
        }
        targetCubeId = created.data.cubeId;
      }
      const wireAppearance: AppearanceSelection | null = draft.appearance
        ? appearanceOf(draft.appearance)
        : null;
      const res = await services.api.saveCubeRevision(token, targetCubeId, {
        name: draft.name,
        description: draft.description,
        faceDefinitionId: draft.faceDefinitionId,
        facePrintingId: draft.facePrintingId,
        // The cube contract has no player companion slot.
        ...(wireAppearance
          ? {
              appearance: {
                backId: wireAppearance.backId,
                sleeveId: wireAppearance.sleeveId,
                diceId: wireAppearance.diceId,
                playmatId: wireAppearance.playmatId,
              },
            }
          : {}),
        rules: draft.rules,
        entries: draft.entries.map((entry) => ({
          definitionId: entry.definitionId,
          printingId: entry.printingId,
          quantity: entry.quantity,
          tags: entry.tags,
        })),
      });
      if (res.status !== "success") {
        return {
          ok: false as const,
          message:
            res.status === "fail"
              ? friendlyFailMessage(res.data, "Couldn’t save this cube.")
              : friendlyErrorMessage(res.message, "Couldn’t save this cube."),
        };
      }
      const faceEntry = draft.faceDefinitionId
        ? draft.entries.find((e) => e.definitionId === draft.faceDefinitionId)
        : null;
      const faceArtUrl = faceEntry?.card?.faceUrl
        ? (toArtCropUrl(faceEntry.card.faceUrl) ?? faceEntry.card.faceUrl)
        : null;
      if (faceArtUrl) {
        const preload = new Image();
        preload.src = faceArtUrl;
      }
      const nextFaceDefIds = new Set<string>();
      queryClient.setQueriesData(
        { queryKey: ["cubes"] },
        (
          existing:
            | Array<{
                id: string;
                name: string;
                description: string | null;
                faceDefinitionId: string | null;
                [key: string]: unknown;
              }>
            | undefined,
        ) => {
          if (!Array.isArray(existing)) return existing;
          const updated = existing.map((cube) =>
            cube.id === targetCubeId
              ? {
                  ...cube,
                  name: draft.name,
                  description: draft.description,
                  faceDefinitionId: draft.faceDefinitionId,
                }
              : cube,
          );
          for (const cube of updated) {
            if (cube.faceDefinitionId) nextFaceDefIds.add(cube.faceDefinitionId);
          }
          return updated;
        },
      );
      if (draft.faceDefinitionId && faceArtUrl) {
        const mergedArt = new Map<string, string>();
        for (const [, data] of queryClient.getQueriesData<
          ReadonlyMap<string, string>
        >({ queryKey: ["cube-face-art"] })) {
          if (data instanceof Map) {
            for (const [k, v] of data) mergedArt.set(k, v);
          }
        }
        mergedArt.set(draft.faceDefinitionId, faceArtUrl);
        queryClient.setQueriesData(
          { queryKey: ["cube-face-art"] },
          (existing: ReadonlyMap<string, string> | undefined) => {
            const next = new Map(existing ?? []);
            next.set(draft.faceDefinitionId!, faceArtUrl);
            return next;
          },
        );
        if (nextFaceDefIds.size > 0) {
          const sortedIds = [...nextFaceDefIds].sort().join(",");
          queryClient.setQueryData(
            ["cube-face-art", owner.accountId, owner.sessionId, sortedIds],
            mergedArt,
          );
        }
      }
      await queryClient.invalidateQueries({ queryKey: ["cubes"] });
      await queryClient.invalidateQueries({
        queryKey: ["cube-detail", targetCubeId],
      });
      if (isNew) {
        void navigate(`/cubes/${targetCubeId}`, {
          replace: true,
          state: { savedDraftCubeId: targetCubeId },
        });
      }
      return { ok: true as const };
    },
    [owner, services, cubeId, isNew, newMode, queryClient, navigate],
  );

  const duplicate = useCallback(
    async (copyName: string) => {
      if (isNew || !owner || !services || !cubeId) {
        return {
          ok: false as const,
          message: "Sign in to duplicate this cube.",
        };
      }
      const token = await ownerBearer(services, owner);
      const res = await services.api.duplicateCube(token, cubeId, {
        name: copyName,
      });
      if (res.status !== "success") {
        return {
          ok: false as const,
          message:
            res.status === "error"
              ? res.message
              : "Couldn’t duplicate this cube.",
        };
      }
      await queryClient.invalidateQueries({ queryKey: ["cubes"] });
      return { ok: true as const, cubeId: res.data.cubeId };
    },
    [isNew, owner, services, cubeId, queryClient],
  );

  const archive = useCallback(async () => {
    if (isNew) return { ok: true as const };
    if (!owner || !services || !cubeId) {
      return { ok: false as const, message: "Sign in to archive this cube." };
    }
    const token = await ownerBearer(services, owner);
    const res = await services.api.archiveCube(token, cubeId);
    if (res.status !== "success") {
      return {
        ok: false as const,
        message:
          res.status === "error"
            ? res.message
            : "Couldn’t archive this cube.",
      };
    }
    await queryClient.invalidateQueries({ queryKey: ["cubes"] });
    return { ok: true as const };
  }, [isNew, owner, services, cubeId, queryClient]);

  const source: CubeBuilderSource = useMemo(() => {
    if (!cubeId) return { status: "missing" };
    if (
      state.status === "loading" ||
      (isNew && accountDefaults.isPending) ||
      (!isNew && detailQuery.isPending)
    ) {
      return { status: "loading" };
    }
    if ((!isNew && detailQuery.isError && !detailQuery.data) || !hydratedCube) {
      return {
        status: "unavailable",
        ...(!isNew ? { retry: () => void detailQuery.refetch() } : {}),
      };
    }
    // The previous result set must not be actionable while the query debounces.
    const searchState = (): "idle" | "loading" | "failed" | "ready" => {
      if (!hasSearchQuery) return "idle";
      if (debouncedQuery !== trimmedQuery) return "loading";
      if (isCollectionCube) {
        if (
          collectionCards.status === "loading" ||
          (matchesUnlimitedBasicQuery && richSearch.isPending)
        ) return "loading";
        return collectionCards.status === "unavailable" ? "failed" : "ready";
      }
      if (richSearch.isPending) return "loading";
      return richSearch.isError ? "failed" : "ready";
    };
    return {
      status: "ready",
      cube: hydratedCube,
      appearanceOptions,
      search: {
        query: searchQuery,
        setQuery: setSearchQuery,
        color: searchColor,
        setColor: setSearchColor,
        type: searchType,
        setType: setSearchType,
        state: searchState(),
        results: searchResults,
      },
      save,
      duplicate: isNew ? null : duplicate,
      archive: isNew ? null : archive,
    };
  }, [
    cubeId,
    isNew,
    state.status,
    accountDefaults.isPending,
    detailQuery.isPending,
    detailQuery.isError,
    hydratedCube,
    appearanceOptions,
    searchQuery,
    hasSearchQuery,
    trimmedQuery,
    searchColor,
    searchType,
    debouncedQuery,
    isCollectionCube,
    collectionCards.status,
    matchesUnlimitedBasicQuery,
    richSearch.isPending,
    richSearch.isError,
    searchResults,
    save,
    duplicate,
    archive,
  ]);

  return <CubeBuilderPage source={source} />;
}
