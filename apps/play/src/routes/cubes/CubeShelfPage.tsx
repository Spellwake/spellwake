import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import { useNavigate } from "react-router-dom";
import { parseAsString, useQueryState } from "nuqs";
import { ActionButton, EmptyState, SelectMenu } from "@spellwake/ui";
import { CubeBox, preloadCubeBoxAssets } from "@spellwake/deck-box";
import type { CubeMode, CubeSummary } from "@spellwake/application-contracts";
import {
  ObjectShelfLayout,
  ShelfTile,
  shelfStyles,
} from "../../components/stage";
import { StageEmpty } from "../../components/StageEmpty";
import { toArtCropUrl } from "../../data/scryfall-images";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { caseStatus, cubeTile, openCube } from "./cube-case.css";
import { ImportCubeDialog } from "./ImportCubeDialog";
import {
  HostTableOverlay,
  type HostTableOverlayTarget,
} from "../events/HostTableOverlay";


const ALL_KINDS = "all";
type CubeKindFilter = "all" | "standard" | "commander";

const KIND_OPTIONS = [
  { value: "all", label: "All cubes" },
  { value: "standard", label: "Standard Cube" },
  { value: "commander", label: "Commander Cube" },
] as const;

const GAP_COPY = {
  "signed-out": { title: "Sign in to see your cubes" },
  unregistered: { title: "Finish creating your account" },
  unavailable: { title: "Couldn’t load your cubes" },
} as const;

export type CubeShelfSource =
  | { status: "loading" }
  | { status: "signed-out" | "unregistered" | "unavailable" }
  | {
      status: "ready";
      cubes: readonly CubeSummary[];
      /** Resolved showcase card `art_crop` URLs keyed by `CubeSummary.faceDefinitionId`. */
      faceArtByDefinitionId?: ReadonlyMap<string, string> | undefined;
      createCube: (input: {
        name: string;
        isCommanderCube: boolean;
      }) => Promise<{ ok: true; cubeId: string } | { ok: false; message: string }>;
      importCube: (input: {
        name?: string | undefined;
        isCommanderCube: boolean;
        text: string;
      }) => Promise<{ ok: true; cubeId: string } | { ok: false; message: string }>;
      resolveCubeLink: (
        url: string,
      ) => Promise<
        | { status: "ok"; name: string | null; text: string }
        | { status: "fail"; message: string }
      >;
    };

function cubeShelfIssues(cube: CubeSummary): string[] | null {
  const items: string[] = [];
  if (cube.cardCount < 180) {
    items.push(`Cubes need at least 180 cards (${cube.cardCount}/180).`);
  }
  const poolPerPlayer = cube.defaultPackCount * cube.defaultPackSize;
  if (
    poolPerPlayer > 0 &&
    cube.cardCount >= 180 &&
    cube.cardCount < poolPerPlayer * 2
  ) {
    items.push(
      `Draft rules need at least ${poolPerPlayer * 2} cards for 2 seats (${cube.defaultPackCount} × ${cube.defaultPackSize} per player).`,
    );
  }
  if (cube.collationMode === "tagged_slots") {
    const slots = cube.collationSlots ?? [];
    const slotSum = slots.reduce((acc, slot) => acc + slot.count, 0);
    if (slotSum > cube.defaultPackSize) {
      items.push(
        `Pack slots total ${slotSum} cards, which is ${slotSum - cube.defaultPackSize} over pack size (${cube.defaultPackSize}).`,
      );
    } else if (slotSum < cube.defaultPackSize) {
      items.push(
        `Pack slots total ${slotSum} cards, leaving ${cube.defaultPackSize - slotSum} unassigned in a ${cube.defaultPackSize}-card pack.`,
      );
    }
  }
  return items.length > 0 ? items : null;
}

function cubeSubtitle(cube: CubeSummary): string {
  const count = `${cube.cardCount} ${cube.cardCount === 1 ? "card" : "cards"}`;
  return cube.isCommanderCube ? `${count} · Commander` : count;
}

/**
 * Cube shelf for Open Play and Collection Play, built on the exact shared
 * ObjectShelfLayout and ShelfTile primitives as DeckShelfPage.
 */
export function CubeShelfPage({
  mode,
  source,
}: {
  mode: CubeMode;
  source: CubeShelfSource;
}): ReactElement {
  const navigate = useNavigate();
  const [query, setQuery] = useQueryState("q", parseAsString.withDefault(""));
  const [kindFilter, setKindFilter] = useQueryState(
    "kind",
    parseAsString.withDefault(ALL_KINDS),
  );
  const [isImportOpen, setIsImportOpen] = useState(false);
  const [hosting, setHosting] = useState<HostTableOverlayTarget | null>(null);
  const searchRegion = useRef<HTMLDivElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);

  useScrollTopOnChange(scrollRef, `${query}|${kindFilter}`);

  useEffect(() => {
    void preloadCubeBoxAssets(import.meta.env.BASE_URL).catch(() => undefined);
  }, []);

  const ready = source.status === "ready" ? source : null;
  const activeKind: CubeKindFilter =
    kindFilter === "standard" || kindFilter === "commander"
      ? kindFilter
      : "all";

  const visible = useMemo(() => {
    if (!ready) return [];
    const needle = query.trim().toLowerCase();
    return ready.cubes.filter((cube) => {
      if (activeKind === "commander" && !cube.isCommanderCube) return false;
      if (activeKind === "standard" && cube.isCommanderCube) return false;
      if (!needle) return true;
      return (
        cube.name.toLowerCase().includes(needle) ||
        (cube.description?.toLowerCase().includes(needle) ?? false)
      );
    });
  }, [ready, query, activeKind]);

  function handleCreate(): void {
    if (!ready) return;
    const kind = activeKind === "commander" ? "commander" : "standard";
    void navigate(
      `/cubes/new?mode=${encodeURIComponent(mode)}&kind=${encodeURIComponent(kind)}`,
    );
  }

  async function handleImport(
    text: string,
    suggestedName?: string,
  ): Promise<{ ok: true } | { ok: false; message: string }> {
    if (!ready) {
      return { ok: false, message: "Sign in to import a cube." };
    }
    const outcome = await ready.importCube({
      name: suggestedName,
      isCommanderCube: activeKind === "commander",
      text,
    });
    if (outcome.ok) {
      setIsImportOpen(false);
      void navigate(`/cubes/${outcome.cubeId}`);
      return { ok: true };
    }
    return outcome;
  }

  const isFiltered = query.trim() !== "" || activeKind !== "all";

  return (
    <ObjectShelfLayout
      mode={mode}
      label="Cubes"
      searchLabel="Search cubes"
      searchPlaceholder="Search cubes…"
      searchValue={query}
      onSearchChange={(value) => void setQuery(value || null)}
      searchRegionRef={searchRegion}
      filterControl={
        <SelectMenu
          label="Cube type"
          variant="toolbar"
          value={activeKind}
          options={KIND_OPTIONS}
          onValueChange={(value) =>
            void setKindFilter(value === ALL_KINDS ? null : value)
          }
        />
      }
      importLabel="Import cube"
      importDisabled={!ready}
      onImportClick={() => setIsImportOpen(true)}
      createLabel="Create cube"
      createDisabled={!ready}
      onCreateClick={() => handleCreate()}
      scrollRef={scrollRef}
      listLabel="Cube library"
      loading={source.status === "loading"}
      loadingLabel="Loading cubes"
      hasItems={source.status === "ready" && visible.length > 0}
      items={visible.map((cube, index) => (
        <div key={cube.id} className={cubeTile}>
          <ShelfTile
            index={index}
            title={cube.name}
            subtitle={cubeSubtitle(cube)}
            subtitleClassName={shelfStyles.cubeSubtitleLine}
            issues={cubeShelfIssues(cube)}
            onOpenIssues={() => void navigate(`/cubes/${cube.id}`)}
            actionLabel="Host"
            actionAriaLabel={`Host ${cube.name}`}
            onAction={() =>
              setHosting({
                mode,
                initialCubeId: cube.id,
              })
            }
            box={
              <CubeBox
                name={cube.name}
                faceArt={
                  cube.faceArtUrl
                    ? (toArtCropUrl(cube.faceArtUrl) ?? cube.faceArtUrl)
                    : (cube.facePrintingId
                        ? ready?.faceArtByDefinitionId?.get(cube.facePrintingId)
                        : undefined) ??
                      (cube.faceDefinitionId
                        ? ready?.faceArtByDefinitionId?.get(cube.faceDefinitionId)
                        : undefined) ??
                      null
                }
                assetBaseUrl={import.meta.env.BASE_URL}
                className={openCube}
                stageClassName={shelfStyles.boxStage}
                statusClassName={caseStatus}
                onInspect={() => void navigate(`/cubes/${cube.id}`)}
              />
            }
          />
        </div>
      ))}
      empty={
        <StageEmpty>
          {source.status === "loading" ? null : source.status !== "ready" ? (
            <EmptyState {...GAP_COPY[source.status]} />
          ) : isFiltered ? (
            <EmptyState
              title="No matching cubes"
              action={
                <ActionButton
                  treatment="compact-form"
                  onClick={() => {
                    void setQuery(null);
                    void setKindFilter(null);
                    searchRegion.current?.querySelector("input")?.focus();
                  }}
                >
                  Clear filters
                </ActionButton>
              }
            />
          ) : (
            <EmptyState
              title="No cubes yet"
              action={
                <ActionButton
                  treatment="compact-form"
                  onClick={() => handleCreate()}
                >
                  Create cube
                </ActionButton>
              }
            />
          )}
        </StageEmpty>
      }
    >
      <HostTableOverlay target={hosting} onClose={() => setHosting(null)} />
      {isImportOpen && ready && (
        <ImportCubeDialog
          onImport={handleImport}
          onResolveLink={ready.resolveCubeLink}
          onClose={() => setIsImportOpen(false)}
        />
      )}
    </ObjectShelfLayout>
  );
}
