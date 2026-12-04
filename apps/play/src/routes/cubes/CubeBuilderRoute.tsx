import { useMemo, type ReactElement } from "react";
import { useParams, useSearchParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer, useOwnProfile } from "../../data/account";
import type { CubeMode } from "@spellwake/application-contracts";
import { CubeBuilderPage } from "./CubeBuilderPage";
import {
  DEFAULT_COMMANDER_RULES,
  DEFAULT_STANDARD_RULES,
  DEMO_CUBES,
  type CubeWorkspaceItem,
} from "./cube-demo-data";

const CUSTOM_CARD_TIERS = new Set(["adept", "mage", "archmage", "benefactor"]);

function toWorkspaceItem(raw: Record<string, unknown>): CubeWorkspaceItem {
  const mode: CubeMode = raw.mode === "collection" ? "collection" : "open";
  const isCommanderCube = Boolean(
    raw.isCommanderCube ?? raw.is_commander_cube ?? false,
  );
  const baseRules = isCommanderCube
    ? DEFAULT_COMMANDER_RULES
    : DEFAULT_STANDARD_RULES;
  return {
    id: String(raw.id ?? raw.cubeId ?? "cube-live"),
    mode,
    name: String(raw.name ?? "Untitled Cube"),
    description:
      typeof raw.description === "string" ? raw.description : null,
    faceCardId:
      typeof raw.faceDefinitionId === "string"
        ? raw.faceDefinitionId
        : typeof raw.face_definition_id === "string"
          ? raw.face_definition_id
          : null,
    rules: {
      ...baseRules,
      isCommanderCube,
      packCount: Number(
        raw.defaultPackCount ?? raw.default_pack_count ?? baseRules.packCount,
      ),
      packSize: Number(
        raw.defaultPackSize ?? raw.default_pack_size ?? baseRules.packSize,
      ),
      picksPerPass: Number(
        raw.defaultPicksPerPass ??
          raw.default_picks_per_pass ??
          baseRules.picksPerPass,
      ),
      burnsPerPass: Number(
        raw.defaultBurnsPerPass ??
          raw.default_burns_per_pass ??
          baseRules.burnsPerPass,
      ),
      unlimitedBasicLands: Boolean(
        raw.unlimitedBasicLands ??
          raw.unlimited_basic_lands ??
          baseRules.unlimitedBasicLands,
      ),
    },
    entries: [],
    updatedAt:
      typeof raw.updatedAt === "string"
        ? raw.updatedAt
        : typeof raw.updated_at === "string"
          ? raw.updated_at
          : new Date().toISOString(),
  };
}

export function CubeBuilderRoute({
  defaultMode,
}: {
  defaultMode?: CubeMode;
}): ReactElement {
  const { cubeId } = useParams();
  const [searchParams] = useSearchParams();
  const { state, services } = useAccount();
  const profile = useOwnProfile();
  const queryClient = useQueryClient();

  const isDemo =
    (import.meta.env.DEV && searchParams.get("preview") === "demo") ||
    !services;
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  const tier = profile.data?.supporterTier?.trim().toLowerCase() ?? "";
  const hasCustomCardsTier = isDemo || CUSTOM_CARD_TIERS.has(tier);

  const cubesQuery = useQuery({
    queryKey: ["cubes", owner?.accountId ?? "anon"],
    enabled: Boolean(owner && services && !isDemo),
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [] as CubeWorkspaceItem[];
      const token = await ownerBearer(services, owner);
      const res = await services.api.listCubes(token, defaultMode, signal);
      if (res.status !== "success") return [] as CubeWorkspaceItem[];
      return res.data.cubes.map((c) =>
        toWorkspaceItem(c as Record<string, unknown>),
      );
    },
  });

  const initialCubes = useMemo(() => {
    if (isDemo) return DEMO_CUBES;
    if (cubesQuery.data && cubesQuery.data.length > 0) return cubesQuery.data;
    return DEMO_CUBES;
  }, [isDemo, cubesQuery.data]);

  const resolvedInitialCubeId =
    cubeId ??
    (defaultMode
      ? initialCubes.find((c) => c.mode === defaultMode)?.id
      : undefined);

  return (
    <CubeBuilderPage
      key={
        !isDemo && cubesQuery.data && cubesQuery.data.length > 0
          ? `live-${cubesQuery.data.length}`
          : "demo"
      }
      initialCubes={initialCubes}
      initialCubeId={resolvedInitialCubeId}
      hasCustomCardsTier={hasCustomCardsTier}
      onCreateCube={
        owner && services && !isDemo
          ? async (input) => {
              const token = await ownerBearer(services, owner);
              const res = await services.api.createCube(token, input);
              if (res.status === "success") {
                void queryClient.invalidateQueries({
                  queryKey: ["cubes", owner.accountId],
                });
                return { ok: true, cubeId: res.data.cubeId };
              }
              return { ok: false, message: "Could not create cube." };
            }
          : undefined
      }
      onSaveRevision={
        owner && services && !isDemo
          ? async (cube) => {
              const token = await ownerBearer(services, owner);
              const entries = cube.entries
                .filter((e) => e.definitionId !== null)
                .map((e) => ({
                  definitionId: e.definitionId!,
                  quantity: e.quantity,
                  tags: e.tags,
                }));
              const customEntries = cube.entries
                .filter((e) => e.customCardRevisionId !== null)
                .map((e) => ({
                  customCardRevisionId: e.customCardRevisionId!,
                  quantity: e.quantity,
                  tags: e.tags,
                }));
              const faceEntry = cube.entries.find((e) => e.id === cube.faceCardId);
              const res = await services.api.saveCubeRevision(token, cube.id, {
                entries,
                customEntries,
                rules: cube.rules,
                faceDefinitionId: faceEntry?.definitionId ?? null,
                faceCustomCardRevisionId: faceEntry?.customCardRevisionId ?? null,
                name: cube.name,
                description: cube.description,
              });
              if (res.status === "success") {
                void queryClient.invalidateQueries({
                  queryKey: ["cubes", owner.accountId],
                });
                return { ok: true };
              }
              return { ok: false, message: "Could not save cube revision." };
            }
          : undefined
      }
    />
  );
}
