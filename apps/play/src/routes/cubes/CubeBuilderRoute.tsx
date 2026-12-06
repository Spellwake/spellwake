import { useCallback, useMemo, useState, type ReactElement } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type {
  CardMetadata,
  CubeMode,
  CubeRules,
} from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { builderCardFromMetadata } from "../../data/card-metadata-adapter";
import { toArtCropUrl } from "../../data/scryfall-images";
import { useDebouncedValue } from "../../lib/use-debounced-value";
import {
  CubeBuilderPage,
  type CubeBuilderData,
  type CubeBuilderSource,
  type CubeCard,
  type CubeEntry,
} from "./CubeBuilderPage";

function cubeCardFromMetadata(meta: CardMetadata): CubeCard {
  const facts = builderCardFromMetadata(meta);
  return {
    definitionId: meta.definitionId,
    printingId: meta.printingId,
    name: facts.name,
    type: facts.type,
    manaValue: facts.manaValue,
    colors: facts.colors,
    cost: facts.cost,
    faceUrl: facts.faceUrl || null,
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

function parseDetail(
  raw: {
    cube: Record<string, unknown>;
    revision: Record<string, unknown> | null;
    entries: Array<Record<string, unknown>>;
  },
  fallbackId: string,
): CubeBuilderData {
  const c = raw.cube;
  const r = raw.revision ?? {};
  const mode: CubeMode = c.mode === "collection" ? "collection" : "open";
  const isCommanderCube = Boolean(
    r.isCommanderCube ??
      r.is_commander_cube ??
      c.isCommanderCube ??
      c.is_commander_cube ??
      false,
  );
  const base = isCommanderCube
    ? DEFAULT_COMMANDER_RULES
    : DEFAULT_STANDARD_RULES;

  const rules: CubeRules = {
    draftMethod:
      (r.draftMethod ?? r.draft_method ?? c.defaultDraftMethod) === "sealed"
        ? "sealed"
        : "booster_draft",
    packCount: Number(
      r.packCount ??
        r.pack_count ??
        c.defaultPackCount ??
        base.packCount,
    ),
    packSize: Number(
      r.packSize ?? r.pack_size ?? c.defaultPackSize ?? base.packSize,
    ),
    picksPerPass: Number(
      r.picksPerPass ?? r.picks_per_pass ?? base.picksPerPass,
    ),
    burnsPerPass: Number(
      r.burnsPerPass ?? r.burns_per_pass ?? base.burnsPerPass,
    ),
    collationMode:
      (r.collationMode ?? r.collation_mode) === "tagged_slots"
        ? "tagged_slots"
        : "random",
    collationSlots: Array.isArray(r.collationSlots ?? r.collation_slots)
      ? ((r.collationSlots ?? r.collation_slots) as CubeRules["collationSlots"])
      : null,
    isCommanderCube,
    minDeckSize: Number(r.minDeckSize ?? r.min_deck_size ?? base.minDeckSize),
    startingLife: Number(
      r.startingLife ?? r.starting_life ?? base.startingLife,
    ),
    unlimitedBasicLands: Boolean(
      r.unlimitedBasicLands ??
        r.unlimited_basic_lands ??
        base.unlimitedBasicLands,
    ),
  };

  const entries: CubeEntry[] = raw.entries.map((item, idx) => {
    const definitionId = String(
      item.definitionId ?? item.definition_id ?? `entry-${idx}`,
    );
    const name = String(item.cardName ?? item.card_name ?? item.name ?? definitionId);
    const quantity = Math.max(1, Number(item.quantity ?? 1));
    const tags = Array.isArray(item.tags)
      ? item.tags.filter((t): t is string => typeof t === "string")
      : [];
    const printingId =
      typeof item.printingId === "string"
        ? item.printingId
        : typeof item.printing_id === "string"
          ? item.printing_id
          : null;
    return {
      id: definitionId,
      definitionId,
      printingId,
      name,
      quantity,
      tags,
    };
  });

  return {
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
    rules,
    entries,
  };
}

/** Connected Cube Builder route backed by `/v1/cubes/:cubeId` and real card search. */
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

  const [searchQuery, setSearchQuery] = useState("");
  const [searchColor, setSearchColor] = useState("all");
  const [searchType, setSearchType] = useState("All types");
  const debouncedQuery = useDebouncedValue(searchQuery.trim(), 220);

  const richSearch = useQuery({
    queryKey: [
      "cube-builder-rich-search",
      owner?.accountId,
      owner?.sessionId,
      debouncedQuery,
    ],
    enabled: Boolean(owner && services && debouncedQuery.length > 0),
    staleTime: 60_000,
    retry: 1,
    queryFn: async ({ signal }): Promise<CardMetadata[]> => {
      if (!owner || !services) return [];
      const res = await services.api.searchCardsRich(
        await ownerBearer(services, owner),
        { query: debouncedQuery, limit: 60 },
        signal,
      );
      if (res.status !== "success") {
        throw new Error("Couldn’t search card metadata.");
      }
      return res.data.items;
    },
  });

  const searchResults = useMemo((): CubeCard[] => {
    const seenDefinitions = new Set<string>();
    const mapped: CubeCard[] = [];
    for (const meta of richSearch.data ?? []) {
      if (seenDefinitions.has(meta.definitionId)) continue;
      seenDefinitions.add(meta.definitionId);
      mapped.push(cubeCardFromMetadata(meta));
    }
    return mapped.filter((card) => {
      if (searchColor !== "all") {
        if (searchColor === "C") {
          if (card.colors.length !== 0) return false;
        } else if (
          !card.colors.includes(searchColor as "W" | "U" | "B" | "R" | "G")
        ) {
          return false;
        }
      }
      if (
        searchType !== "All types" &&
        !card.type.toLowerCase().includes(searchType.toLowerCase())
      ) {
        return false;
      }
      return true;
    });
  }, [richSearch.data, searchColor, searchType]);

  const detailQuery = useQuery({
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

  const entryDefinitionIds = useMemo(() => {
    const ids = new Set<string>();
    for (const entry of detailQuery.data?.entries ?? []) {
      ids.add(entry.definitionId);
    }
    return [...ids].sort();
  }, [detailQuery.data?.entries]);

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
      rules: newIsCommander ? DEFAULT_COMMANDER_RULES : DEFAULT_STANDARD_RULES,
      entries: [],
    }),
    [newMode, newIsCommander],
  );

  const hydratedCube = useMemo((): CubeBuilderData | null => {
    if (isNew) return newDraftCube;
    const base = detailQuery.data;
    if (!base) return null;
    const metaByDefId = entryMetadataQuery.data;
    if (!metaByDefId || metaByDefId.size === 0) return base;
    return {
      ...base,
      entries: base.entries.map((entry) => {
        const card = metaByDefId.get(entry.definitionId);
        return card ? { ...entry, card } : entry;
      }),
    };
  }, [isNew, newDraftCube, detailQuery.data, entryMetadataQuery.data]);

  const save = useCallback(
    async (draft: {
      name: string;
      description: string | null;
      faceDefinitionId: string | null;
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
      const res = await services.api.saveCubeRevision(token, targetCubeId, {
        name: draft.name,
        description: draft.description,
        faceDefinitionId: draft.faceDefinitionId,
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
            res.status === "error"
              ? res.message
              : "Couldn’t save this cube revision.",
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
      // Optimistically update the cube shelf cache and pre-seed the face-art map so
      // returning to the shelf renders the new face artwork immediately with zero flash.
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
        void navigate(`/cubes/${targetCubeId}`, { replace: true });
      }
      return { ok: true as const };
    },
    [owner, services, cubeId, isNew, newMode, queryClient, navigate],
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

  const importText = useCallback(
    async (text: string) => {
      if (!owner || !services) {
        return { ok: false as const, message: "Sign in to import a cube list." };
      }
      const token = await ownerBearer(services, owner);
      const res = await services.api.importCubeCobra(token, { text });
      if (res.status !== "success") {
        return {
          ok: false as const,
          message:
            res.status === "error"
              ? res.message
              : "Couldn’t parse that cube list.",
        };
      }
      const entries: CubeEntry[] = res.data.entries.map((item) => ({
        id: item.cardId,
        definitionId: item.cardId,
        printingId: null,
        name: item.name,
        quantity: item.quantity,
        tags: item.tags,
      }));
      return { ok: true as const, entries };
    },
    [owner, services],
  );

  const source: CubeBuilderSource = useMemo(() => {
    if (!cubeId) return { status: "missing" };
    if (state.status === "loading" || (!isNew && detailQuery.isPending)) {
      return { status: "loading" };
    }
    if ((!isNew && detailQuery.isError) || !hydratedCube) {
      return { status: "unavailable" };
    }
    return {
      status: "ready",
      cube: hydratedCube,
      search: {
        query: searchQuery,
        setQuery: setSearchQuery,
        color: searchColor,
        setColor: setSearchColor,
        type: searchType,
        setType: setSearchType,
        state:
          debouncedQuery.length === 0
            ? "idle"
            : richSearch.isPending
              ? "loading"
              : richSearch.isError
                ? "failed"
                : "ready",
        results: searchResults,
      },
      save,
      archive,
      importText,
    };
  }, [
    cubeId,
    isNew,
    state.status,
    detailQuery.isPending,
    detailQuery.isError,
    hydratedCube,
    searchQuery,
    searchColor,
    searchType,
    debouncedQuery,
    richSearch.isPending,
    richSearch.isError,
    searchResults,
    save,
    archive,
    importText,
  ]);

  return <CubeBuilderPage source={source} />;
}
