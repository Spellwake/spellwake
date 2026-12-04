import { useCallback, useMemo, type ReactElement } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { CubeMode } from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { scryfallImage, toArtCropUrl } from "../../data/scryfall-images";
import { CubeShelfPage, type CubeShelfSource } from "./CubeShelfPage";

/** Connected Cube shelf backed by `/v1/cubes`. */
export function CubeShelfRoute({ mode }: { mode: CubeMode }): ReactElement {
  const { state, services } = useAccount();
  const queryClient = useQueryClient();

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

  const faceDefinitionIds = useMemo(() => {
    const ids = new Set<string>();
    for (const cube of cubesQuery.data ?? []) {
      if (cube.faceDefinitionId) ids.add(cube.faceDefinitionId);
    }
    return [...ids].sort();
  }, [cubesQuery.data]);

  const faceArtQuery = useQuery({
    queryKey: [
      "cube-face-art",
      owner?.accountId,
      owner?.sessionId,
      faceDefinitionIds.join(","),
    ],
    enabled: Boolean(owner && services && faceDefinitionIds.length > 0),
    staleTime: 5 * 60_000,
    queryFn: async ({ signal }): Promise<ReadonlyMap<string, string>> => {
      if (!owner || !services || faceDefinitionIds.length === 0) {
        return new Map();
      }
      const token = await ownerBearer(services, owner);
      const artByDefId = new Map<string, string>();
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
          if (url) artByDefId.set(meta.definitionId, url);
        }
      }
      return artByDefId;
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
    async (input: { name: string; isCommanderCube: boolean; text: string }) => {
      if (!owner || !services) {
        return { ok: false as const, message: "Sign in to import a cube." };
      }
      const token = await ownerBearer(services, owner);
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
      const created = await services.api.createCube(token, {
        mode,
        name: input.name,
        isCommanderCube: input.isCommanderCube,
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
      const entries = parsed.data.entries;
      if (entries.length > 0) {
        await services.api.saveCubeRevision(token, created.data.cubeId, {
          entries: entries.map((e) => ({
            definitionId: e.cardId,
            printingId: null,
            quantity: e.quantity,
            tags: e.tags,
          })),
        });
      }
      await queryClient.invalidateQueries({ queryKey: ["cubes"] });
      return { ok: true as const, cubeId: created.data.cubeId };
    },
    [owner, services, mode, queryClient],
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
  ]);

  return <CubeShelfPage mode={mode} source={source} />;
}
