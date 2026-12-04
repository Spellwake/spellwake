import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import { useNavigate } from "react-router-dom";
import { parseAsString, useQueryState } from "nuqs";
import { motion } from "motion/react";
import { Play, Plus, Upload } from "@spellwake/ui/icons";
import {
  ActionButton,
  EmptyState,
  ObsidianButton,
  SelectMenu,
  TextField,
  obsidianBrassTheme,
  toast,
} from "@spellwake/ui";
import { CubeBox, preloadCubeBoxModel } from "@spellwake/deck-box";
import type { CubeMode, CubeSummary } from "@spellwake/application-contracts";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { StageEmpty } from "../../components/StageEmpty";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { ImportCubeDialog } from "./ImportCubeDialog";
import * as s from "../collection/deck-shelf.css";

const CUBE_MODEL_URL = `${import.meta.env.BASE_URL}models/cube_fatpack_box.glb`;
const STAGGERED_TILES = 9;

const ALL_KINDS = "all";
type CubeKindFilter = "all" | "standard" | "commander";

const KIND_OPTIONS = [
  { value: "all", label: "All cubes" },
  { value: "standard", label: "Standard Cube" },
  { value: "commander", label: "Commander Cube" },
] as const;

const GAP_COPY = {
  "signed-out": {
    title: "Sign in to see your cubes",
    description: "Your cubes are saved to your account.",
  },
  unregistered: {
    title: "Finish creating your account",
    description: "Choose a username to start building cubes.",
  },
  unavailable: {
    title: "Couldn’t load your cubes",
    description: "Check your connection, then reload.",
  },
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
        name: string;
        isCommanderCube: boolean;
        text: string;
      }) => Promise<{ ok: true; cubeId: string } | { ok: false; message: string }>;
    };

function cubeSubtitle(cube: CubeSummary): string {
  const kind = cube.isCommanderCube ? "Commander Cube" : "Cube";
  const count = `${cube.cardCount} ${cube.cardCount === 1 ? "card" : "cards"}`;
  return `${kind} · ${count}`;
}

/**
 * Cube shelf for Open Play and Collection Play, sharing the exact toolbar,
 * 3D shelf grid, and quiet visual grammar of DeckShelfPage.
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
  const [isCreating, setIsCreating] = useState(false);
  const [isImportOpen, setIsImportOpen] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);

  useScrollTopOnChange(scrollRef, `${query}|${kindFilter}`);

  useEffect(() => {
    void preloadCubeBoxModel(CUBE_MODEL_URL).catch(() => undefined);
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

  async function handleCreate(): Promise<void> {
    if (!ready || isCreating) return;
    setIsCreating(true);
    try {
      const outcome = await ready.createCube({
        name: "Untitled Cube",
        isCommanderCube: activeKind === "commander",
      });
      if (outcome.ok) {
        void navigate(`/cubes/${outcome.cubeId}`);
      } else {
        toast.error(outcome.message);
      }
    } finally {
      setIsCreating(false);
    }
  }

  async function handleImport(
    text: string,
    suggestedName?: string,
  ): Promise<{ ok: true } | { ok: false; message: string }> {
    if (!ready) {
      return { ok: false, message: "Sign in to import a cube." };
    }
    const outcome = await ready.importCube({
      name: suggestedName ?? "Imported Cube",
      isCommanderCube: activeKind === "commander",
      text,
    });
    if (outcome.ok) {
      setIsImportOpen(false);
      toast.success("Cube imported.");
      void navigate(`/cubes/${outcome.cubeId}`);
      return { ok: true };
    }
    return outcome;
  }

  const tablesPath = mode === "open" ? "/open-play/tables" : "/collection/tables";
  const isFiltered = query.trim() !== "" || activeKind !== "all";

  return (
    <section
      className={`${obsidianBrassTheme} ${s.page}`}
      data-mode={mode}
      aria-label="Cubes"
    >
      <div className={s.toolbar}>
        <div className={s.search}>
          <TextField
            type="search"
            label="Search cubes"
            placeholder="Search cubes..."
            value={query}
            onValueChange={(value) => void setQuery(value || null)}
            hideLabel
          />
        </div>
        <div className={`${s.format} ${s.formatWide}`}>
          <SelectMenu
            label="Cube type"
            value={activeKind}
            options={KIND_OPTIONS}
            onValueChange={(value) =>
              void setKindFilter(value === ALL_KINDS ? null : value)
            }
          />
        </div>
        <ActionButton
          icon={<Upload />}
          disabled={!ready}
          onClick={() => setIsImportOpen(true)}
        >
          Import cube
        </ActionButton>
        <ObsidianButton
          variant="framedGold"
          disabled={!ready || isCreating}
          onClick={() => void handleCreate()}
        >
          <Plus size={19} aria-hidden="true" />
          {isCreating ? "Creating…" : "Create cube"}
        </ObsidianButton>
      </div>

      {source.status === "loading" ? (
        <StageEmpty>
          <EmblemLoader label="Loading cubes" />
        </StageEmpty>
      ) : source.status !== "ready" ? (
        <StageEmpty>
          <EmptyState {...GAP_COPY[source.status]} />
        </StageEmpty>
      ) : visible.length > 0 ? (
        <div
          ref={scrollRef}
          className={s.scroll}
          role="region"
          aria-label="Cube library"
          tabIndex={0}
        >
          <div className={s.grid}>
            {visible.map((cube, index) => (
              <motion.article
                key={cube.id}
                className={s.deck}
                initial={{ opacity: 0, y: 12 }}
                animate={{ opacity: 1, y: 0 }}
                transition={{
                  duration: 0.28,
                  ease: [0.22, 1, 0.36, 1],
                  delay: Math.min(index, STAGGERED_TILES) * 0.032,
                }}
              >
                <CubeBox
                  name={cube.name}
                  faceArt={
                    cube.faceDefinitionId
                      ? (ready?.faceArtByDefinitionId?.get(
                          cube.faceDefinitionId,
                        ) ?? null)
                      : null
                  }
                  modelUrl={CUBE_MODEL_URL}
                  className={s.open}
                  stageClassName={s.boxStage}
                  statusClassName={s.boxStatus}
                  onInspect={() => void navigate(`/cubes/${cube.id}`)}
                />
                <div className={s.caption}>
                  <div className={s.title}>
                    <h2 className={s.name} title={cube.name}>
                      {cube.name}
                    </h2>
                    <p className={s.formatLine}>{cubeSubtitle(cube)}</p>
                  </div>
                  <span className={s.play}>
                    <ActionButton
                      treatment="compact-form"
                      icon={<Play fill="currentColor" />}
                      aria-label={`Host ${cube.name}`}
                      onClick={() =>
                        void navigate(
                          `${tablesPath}?cube=${encodeURIComponent(cube.id)}`,
                        )
                      }
                    >
                      Host
                    </ActionButton>
                  </span>
                </div>
              </motion.article>
            ))}
          </div>
        </div>
      ) : (
        <StageEmpty>
          {isFiltered ? (
            <EmptyState
              title="No matching cubes"
              action={
                <ActionButton
                  treatment="compact-form"
                  onClick={() => {
                    void setQuery(null);
                    void setKindFilter(null);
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
                  pending={isCreating}
                  onClick={() => void handleCreate()}
                >
                  Create cube
                </ActionButton>
              }
            />
          )}
        </StageEmpty>
      )}

      {isImportOpen && ready && (
        <ImportCubeDialog
          onImport={handleImport}
          onClose={() => setIsImportOpen(false)}
        />
      )}
    </section>
  );
}
