import { useCallback, useMemo, type ReactElement } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "@spellwake/ui";
import type { CubeMode } from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import {
  useAccountDefaultSelection,
  useConnectedAppearanceOptions,
} from "../../cosmetics/connected-cosmetics";
import { ownerBearer } from "../../data/account";
import { resolveDeckLines } from "../../data/deck-resolution";
import { scryfallImage, toArtCropUrl } from "../../data/scryfall-images";
import {
  CUBE_CONSIDERING_TAG,
  isCubeCobraCsvText,
  mergeImportedCubeRules,
  parseCubeCsv,
  parseCubeMetadataHeader,
  parseCubePlainText,
  parseForgeMetadataName,
  resolveImportedAppearance,
  type ParsedCubeTextEntry,
} from "../../data/spellwake-list-format";
import { CubeShelfPage, type CubeShelfSource } from "./CubeShelfPage";

/** Connected Cube shelf backed by `/v1/cubes`. */
export function CubeShelfRoute({ mode }: { mode: CubeMode }): ReactElement {
  const { state, services } = useAccount();
  const queryClient = useQueryClient();
  const accountDefaults = useAccountDefaultSelection();
  const appearanceOptions = useConnectedAppearanceOptions();

  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;

  const cubesQuery = useQuery({
    queryKey: ["cubes", mode, owner?.accountId, owner?.sessionId],
    enabled: Boolean(owner && services),
    queryFn: async ({ signal }) => {
      if (!owner || !services) throw new Error("Sign in to load your cubes.");
      const token = await ownerBearer(services, owner);
      const res = await services.api.listCubes(token, mode, signal);
      if (res.status !== "success") {
        throw new Error("Couldn’t load your cubes.");
      }
      return res.data.cubes;
    },
    refetchOnWindowFocus: true,
  });

  const { faceDefinitionIds, facePrintingIds } = useMemo(() => {
    const defIds = new Set<string>();
    const printIds = new Set<string>();
    for (const cube of cubesQuery.data ?? []) {
      if (cube.faceDefinitionId) defIds.add(cube.faceDefinitionId);
      if (cube.facePrintingId) printIds.add(cube.facePrintingId);
    }
    return {
      faceDefinitionIds: [...defIds].sort(),
      facePrintingIds: [...printIds].sort(),
    };
  }, [cubesQuery.data]);

  const faceArtQuery = useQuery({
    queryKey: [
      "cube-face-art",
      owner?.accountId,
      owner?.sessionId,
      faceDefinitionIds.join(","),
      facePrintingIds.join(","),
    ],
    enabled: Boolean(
      owner &&
        services &&
        (faceDefinitionIds.length > 0 || facePrintingIds.length > 0),
    ),
    staleTime: 5 * 60_000,
    queryFn: async ({ signal }): Promise<ReadonlyMap<string, string>> => {
      if (
        !owner ||
        !services ||
        (faceDefinitionIds.length === 0 && facePrintingIds.length === 0)
      ) {
        return new Map();
      }
      const token = await ownerBearer(services, owner);
      const artByKey = new Map<string, string>();
      for (let at = 0; at < faceDefinitionIds.length; at += 100) {
        const res = await services.api.cardMetadata(
          token,
          { definitionIds: faceDefinitionIds.slice(at, at + 100) },
          signal,
        );
        if (res.status !== "success") continue;
        for (const meta of res.data.definitions) {
          const url =
            scryfallImage(meta.externalPrintingRef, "art_crop") ??
            toArtCropUrl(meta.imageUrl);
          if (url) artByKey.set(meta.definitionId, url);
        }
      }
      for (let at = 0; at < facePrintingIds.length; at += 100) {
        const res = await services.api.cardMetadata(
          token,
          { printingIds: facePrintingIds.slice(at, at + 100) },
          signal,
        );
        if (res.status !== "success") continue;
        for (const meta of res.data.printings) {
          const url =
            scryfallImage(meta.externalPrintingRef, "art_crop") ??
            toArtCropUrl(meta.imageUrl);
          if (url) artByKey.set(meta.printingId, url);
        }
      }
      return artByKey;
    },
  });

  const createCube = useCallback(
    async (input: { name: string; isCommanderCube: boolean }) => {
      if (!owner || !services) {
        return { ok: false as const, message: "Sign in to create a cube." };
      }
      const token = await ownerBearer(services, owner);
      const res = await services.api.createCube(token, {
        mode,
        name: input.name,
        isCommanderCube: input.isCommanderCube,
      });
      if (res.status !== "success") {
        return {
          ok: false as const,
          message:
            res.status === "error"
              ? res.message
              : "Couldn’t create that cube.",
        };
      }
      await queryClient.invalidateQueries({ queryKey: ["cubes"] });
      return { ok: true as const, cubeId: res.data.cubeId };
    },
    [owner, services, mode, queryClient],
  );

  const importCube = useCallback(
    async (input: {
      name?: string | undefined;
      isCommanderCube: boolean;
      text: string;
    }) => {
      if (!owner || !services) {
        return { ok: false as const, message: "Sign in to import a cube." };
      }
      const token = await ownerBearer(services, owner);
      const cubeMeta = parseCubeMetadataHeader(input.text);
      const forgeName = parseForgeMetadataName(input.text);

      // Parse CSV and plain text locally to preserve Considering sections,
      // exact printing hints, and tags; fall back to the server CubeCobra parser
      // if local parsing yields no entries.
      let entries: ParsedCubeTextEntry[] = isCubeCobraCsvText(input.text)
        ? parseCubeCsv(input.text)
        : parseCubePlainText(input.text);
      if (entries.length === 0) {
        const parsed = await services.api.importCubeCobra(token, {
          text: input.text,
        });
        if (parsed.status !== "success") {
          return {
            ok: false as const,
            message:
              parsed.status === "error"
                ? parsed.message
                : "Couldn’t parse that cube list.",
          };
        }
        entries = parsed.data.entries.map((e, index) => ({
          line: index + 1,
          name: e.name,
          quantity: e.quantity,
          section: "main" as const,
          tags: [...e.tags],
          printingHint: null,
        }));
      }
      if (entries.length === 0) {
        return { ok: false as const, message: "No cards found in that cube list." };
      }

      // Resolve parsed card names (and optional printing hints) to canonical UUIDs.
      const lookupLines = entries.map((e, index) => ({
        line: index + 1,
        section: "main" as const,
        quantity: String(e.quantity),
        name: e.name,
        sourceText: e.name,
        printingHint: e.printingHint,
      }));
      let resolved = await resolveDeckLines(services.api, token, lookupLines);

      // If a specific printing hint wasn't found, fall back to name-only lookup.
      const fallbackIndices: number[] = [];
      for (let i = 0; i < resolved.length; i += 1) {
        const r = resolved[i];
        if (r && r.state === "missing" && r.line.printingHint) {
          fallbackIndices.push(i);
        }
      }
      if (fallbackIndices.length > 0) {
        const retried = await resolveDeckLines(
          services.api,
          token,
          fallbackIndices.map((idx) => ({
            ...lookupLines[idx]!,
            printingHint: null,
          })),
        );
        resolved = resolved.map((item) => item);
        for (let k = 0; k < fallbackIndices.length; k += 1) {
          const idx = fallbackIndices[k]!;
          const retry = retried[k];
          if (retry && retry.state === "resolved") {
            resolved[idx] = retry;
          }
        }
      }

      const mergedByKey = new Map<
        string,
        {
          definitionId: string;
          printingId: string | null;
          quantity: number;
          tags: Set<string>;
        }
      >();
      let faceDefinitionId: string | null = null;
      let facePrintingId: string | null = null;
      const faceNeedle = cubeMeta?.faceCard?.name.trim().toLowerCase() ?? null;
      const faceSetNeedle =
        cubeMeta?.faceCard?.setCode?.trim().toLowerCase() ?? null;
      const faceNumNeedle =
        cubeMeta?.faceCard?.collectorNumber?.trim().toLowerCase() ?? null;
      let faceMatchedExactPrinting = false;
      let skipped = 0;
      for (let i = 0; i < entries.length; i += 1) {
        const raw = entries[i]!;
        const match = resolved[i];
        if (!match || match.state !== "resolved") {
          skipped += 1;
          continue;
        }
        const defId = match.identity.definitionId;
        const printingId = match.identity.printingId;
        if (faceNeedle && raw.name.trim().toLowerCase() === faceNeedle) {
          const isExactPrinting = Boolean(
            faceSetNeedle &&
              raw.printingHint?.setCode.trim().toLowerCase() ===
                faceSetNeedle &&
              (!faceNumNeedle ||
                raw.printingHint?.collectorNumber?.trim().toLowerCase() ===
                  faceNumNeedle),
          );
          if (isExactPrinting && !faceMatchedExactPrinting) {
            faceDefinitionId = defId;
            facePrintingId = printingId;
            faceMatchedExactPrinting = true;
          } else if (!faceDefinitionId) {
            faceDefinitionId = defId;
            facePrintingId = printingId;
          }
        }
        const entryTags = new Set(raw.tags);
        if (raw.section === "considering") {
          entryTags.add(CUBE_CONSIDERING_TAG);
        }
        const mergeKey = `${defId}:${printingId ?? ""}:${raw.section}`;
        const existing = mergedByKey.get(mergeKey);
        if (existing) {
          existing.quantity = Math.min(99, existing.quantity + raw.quantity);
          for (const t of entryTags) existing.tags.add(t);
        } else {
          mergedByKey.set(mergeKey, {
            definitionId: defId,
            printingId,
            quantity: Math.min(99, Math.max(1, raw.quantity)),
            tags: entryTags,
          });
        }
      }
      if (mergedByKey.size === 0) {
        return {
          ok: false as const,
          message: "Couldn’t match any card names in that cube list.",
        };
      }

      if (!faceDefinitionId && cubeMeta?.faceCard) {
        const faceResolved = await resolveDeckLines(services.api, token, [
          {
            line: 1,
            section: "main",
            quantity: "1",
            name: cubeMeta.faceCard.name,
            sourceText: cubeMeta.faceCard.name,
            printingHint: cubeMeta.faceCard.setCode
              ? {
                  setCode: cubeMeta.faceCard.setCode,
                  ...(cubeMeta.faceCard.collectorNumber
                    ? { collectorNumber: cubeMeta.faceCard.collectorNumber }
                    : {}),
                }
              : null,
          },
        ]);
        const faceHit = faceResolved[0];
        if (faceHit?.state === "resolved") {
          const matchingEntry =
            [...mergedByKey.values()].find(
              (e) =>
                e.definitionId === faceHit.identity.definitionId &&
                (faceHit.identity.printingId === null ||
                  e.printingId === faceHit.identity.printingId),
            ) ??
            [...mergedByKey.values()].find(
              (e) => e.definitionId === faceHit.identity.definitionId,
            );
          if (matchingEntry) {
            faceDefinitionId = matchingEntry.definitionId;
            facePrintingId = matchingEntry.printingId;
          }
        }
      }

      if (!faceDefinitionId) {
        const defaultFace =
          [...mergedByKey.values()].find(
            (e) => !e.tags.has(CUBE_CONSIDERING_TAG),
          ) ?? [...mergedByKey.values()][0];
        if (defaultFace) {
          faceDefinitionId = defaultFace.definitionId;
          facePrintingId = defaultFace.printingId;
        }
      }

      const mergedRules = mergeImportedCubeRules(
        cubeMeta?.rules,
        input.isCommanderCube,
      );
      const ownedItems =
        appearanceOptions.items.state === "ready"
          ? appearanceOptions.items.items
          : [];
      const resolvedAppearance = cubeMeta?.appearance
        ? resolveImportedAppearance(
            cubeMeta.appearance,
            ownedItems,
            accountDefaults.defaults,
          )
        : null;
      const cubeName =
        cubeMeta?.name?.trim().slice(0, 128) ||
        forgeName?.slice(0, 128) ||
        input.name?.trim().slice(0, 128) ||
        "Imported Cube";

      const created = await services.api.createCube(token, {
        mode,
        name: cubeName,
        isCommanderCube: mergedRules.isCommanderCube,
      });
      if (created.status !== "success") {
        return {
          ok: false as const,
          message:
            created.status === "error"
              ? created.message
              : "Couldn’t create that cube.",
        };
      }
      const saved = await services.api.saveCubeRevision(
        token,
        created.data.cubeId,
        {
          entries: [...mergedByKey.values()].map((e) => ({
            definitionId: e.definitionId,
            printingId: e.printingId,
            quantity: e.quantity,
            tags: [...e.tags],
          })),
          rules: mergedRules,
          ...(cubeMeta?.description ? { description: cubeMeta.description } : {}),
          ...(faceDefinitionId
            ? {
                faceDefinitionId,
                ...(facePrintingId ? { facePrintingId } : {}),
              }
            : {}),
          ...(resolvedAppearance ? { appearance: resolvedAppearance } : {}),
        },
      );
      if (saved.status !== "success") {
        return {
          ok: false as const,
          message:
            saved.status === "error"
              ? saved.message
              : "Cube was created, but its card list couldn’t be saved.",
        };
      }
      if (skipped > 0) {
        toast(
          `Imported ${mergedByKey.size} cards (${skipped} unrecognized ${skipped === 1 ? "line" : "lines"} skipped).`,
        );
      }
      await queryClient.invalidateQueries({ queryKey: ["cubes"] });
      return { ok: true as const, cubeId: created.data.cubeId };
    },
    [
      owner,
      services,
      mode,
      queryClient,
      appearanceOptions.items,
      accountDefaults.defaults,
    ],
  );

  const resolveCubeLink = useCallback(
    async (
      url: string,
    ): Promise<
      | { status: "ok"; name: string | null; text: string }
      | { status: "fail"; message: string }
    > => {
      if (!owner || !services) {
        return {
          status: "fail",
          message: "Couldn’t open link. Paste or upload a list.",
        };
      }
      try {
        const token = await ownerBearer(services, owner);
        const res = await services.api.resolveCubeLink(token, url);
        if (res.status === "success") {
          return { status: "ok", name: res.data.name, text: res.data.text };
        }
        if (res.status === "fail") {
          if (res.data.url === "not_found") {
            return {
              status: "fail",
              message:
                "Cube not found or private. Check the link or paste a list.",
            };
          }
          if (res.data.url === "unsupported") {
            return { status: "fail", message: "Use a Cube Cobra link." };
          }
          if (res.data.url === "too_large") {
            return { status: "fail", message: "Cube is too large to import." };
          }
        }
        return {
          status: "fail",
          message: "Couldn’t open link. Paste or upload a list.",
        };
      } catch {
        return {
          status: "fail",
          message: "Couldn’t open link. Paste or upload a list.",
        };
      }
    },
    [owner, services],
  );

  const source: CubeShelfSource = useMemo(() => {
    if (state.status === "loading") return { status: "loading" };
    if (state.status === "signed_out") return { status: "signed-out" };
    if (state.status !== "ready" || !services) return { status: "unavailable" };
    if (!state.session.accountId) return { status: "unregistered" };
    if (cubesQuery.isPending) return { status: "loading" };
    if (cubesQuery.isError) return { status: "unavailable" };
    return {
      status: "ready",
      cubes: cubesQuery.data ?? [],
      faceArtByDefinitionId: faceArtQuery.data,
      createCube,
      importCube,
      resolveCubeLink,
    };
  }, [
    state,
    services,
    cubesQuery.isPending,
    cubesQuery.isError,
    cubesQuery.data,
    faceArtQuery.data,
    createCube,
    importCube,
    resolveCubeLink,
  ]);

  return <CubeShelfPage mode={mode} source={source} />;
}
