import { useSavedFormats, formatOptions } from "../pools/pool-data";
import { useEffect, useRef, useState, type ReactElement } from "react";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { useNavigate } from "react-router-dom";
import { parseAsBoolean, parseAsString, useQueryState } from "nuqs";
import { ActionButton, EmptyState, toast } from "@spellwake/ui";
import { DeckBox, preloadDeckBoxAssets } from "@spellwake/deck-box";
import {
  ALL_FORMATS_LABEL,
  FormatSelector,
} from "../../components/FormatSelector";
import { filterFormatsByScope } from "../../data/formats";
import {
  ObjectShelfLayout,
  ShelfTile,
  shelfStyles,
} from "../../components/stage";
import { caseStatus, openDeck } from "./deck-case.css";
import { StageEmpty } from "../../components/StageEmpty";
import {
  failed,
  succeeded,
  type DeckShelfSource,
  type ShelfDeck,
  type SourceGap,
  type Outcome,
} from "../../decks/deck-sources";
import { ImportDeckDialog } from "../import/ImportDeckDialog";
import type { QuestsSource } from "../../play/quest-sources";
import { DECK_BOX_MODEL_URL } from "../../lib/deck-box-model";
import { QuestStrip } from "./QuestStrip";

const ALL_FORMATS = ALL_FORMATS_LABEL;
/** What the shelf says when its source has no decks to give. Loading shows nothing. */
const GAP_COPY: Record<Exclude<SourceGap, "loading">, { title: string }> = {
  "signed-out": { title: "Sign in to see your decks" },
  unregistered: { title: "Finish creating your account" },
  unavailable: { title: "Couldn’t load your decks" },
};
/** Collection offers ranked matchmaking or hosting with the selected deck. */
export type PlayProps = {
  deck: Pick<ShelfDeck, "id" | "name" | "appearance"> & {
    format: string;
    formatId: string;
  };
  /** Opens the table creation dialog with this deck's format. */
  onCreateTable: () => void;
  onClose: () => void;
};

/**
 * A mode's deck shelf. Collection and Open Play share this body inside
 * different navigation frames, built on the shared ObjectShelfLayout.
 */
const DECK_QUERY_PARSER = parseAsString.withDefault("");

export function DeckShelfPage({
  mode,
  source,
  play,
  quests,
}: {
  source: DeckShelfSource;
  /** Today's quests, shown along the bottom edge. Absent where there are none to read. */
  quests?: QuestsSource;
} & (
  | { mode: "open"; play?: never }
  | { mode: "collection"; play: (props: PlayProps) => ReactElement }
)): ReactElement {
  const navigate = useNavigate();
  const [query, setQuery] = useQueryState("q", DECK_QUERY_PARSER);
  // Built-ins use names. Custom names can collide, so filter those by revision.
  const [formatName, setFormatName] = useQueryState("format", parseAsString);
  const scrollRef = useRef<HTMLDivElement>(null);
  useScrollTopOnChange(scrollRef, `${query}|${formatName ?? ""}`);
  const [playing, setPlaying] = useState<PlayProps["deck"] | null>(null);
  const [isImporting, setIsImporting] = useQueryState("import", parseAsBoolean);
  const searchRegion = useRef<HTMLDivElement>(null);

  // Start downloading the shared 3D leather deck box model and PBR maps immediately.
  useEffect(() => {
    void preloadDeckBoxAssets(
      DECK_BOX_MODEL_URL,
      import.meta.env.BASE_URL,
    ).catch(() => undefined);
  }, []);

  const shelf = source.status === "ready" ? source : null;
  const formats = filterFormatsByScope(shelf?.formats ?? [], "constructed");
  const format = formats.find((choice) => choice.name === formatName) ?? null;
  const library = useSavedFormats(mode === "open");
  const pools = mode === "open" ? (library.data?.pools ?? []) : [];
  // An older revision can remain on a deck after its owner publishes an edit.
  const byRevision = new Map<
    string,
    {
      id: string;
      name: string;
      code?: string;
      baseId: string;
      baseName?: string;
    }
  >();
  for (const deck of shelf?.decks ?? []) {
    if (deck.cardPool && mode === "open")
      byRevision.set(deck.cardPool.id, {
        ...deck.cardPool,
        baseId: deck.format.id,
        baseName: deck.format.name,
      });
  }
  for (const saved of pools) {
    if (saved.rules.baseFormatId)
      byRevision.set(saved.id, {
        id: saved.id,
        name: saved.name,
        code: saved.code,
        baseId: saved.rules.baseFormatId,
        ...(saved.rules.baseName ? { baseName: saved.rules.baseName } : {}),
      });
  }
  const pool = byRevision.get(formatName ?? "");
  const customOptions = formatOptions([...byRevision.values()], formats);
  const needle = query.trim().toLowerCase();
  const visible = (shelf?.decks ?? []).filter(
    (deck) =>
      deck.name.toLowerCase().includes(needle) &&
      (pool
        ? deck.cardPool?.id === pool.id
        : format === null || (!deck.cardPool && deck.format.id === format.id)),
  );
  const isFiltered = needle !== "" || format !== null || !!pool;

  const commanderFormatId = formats.find(
    (choice) => choice.name.toLowerCase() === "commander",
  )?.id;
  /** The format a new deck starts in: the shelf's active filter, otherwise Commander. */
  const newDeckFormat = (): string | undefined =>
    pool?.baseId ?? format?.id ?? commanderFormatId ?? formats[0]?.id;

  function hostTable(deck: PlayProps["deck"]): void {
    const params = new URLSearchParams({
      host: "1",
      format: deck.format,
      deck: deck.id,
    });
    const selected = shelf?.decks.find((d) => d.id === deck.id)?.cardPool;
    if (selected) params.set("pool", selected.id);
    const path = mode === "open" ? "/open-play/tables" : "/collection/tables";
    void navigate(`${path}?${params}`);
  }

  function create(): void {
    const formatId = newDeckFormat();
    if (!shelf || formatId === undefined) return;
    shelf.rememberFormat(formatId);
    void navigate(
      `/decks/new?mode=${encodeURIComponent(mode)}&format=${encodeURIComponent(formatId)}${pool ? "&pool=" + encodeURIComponent(pool.id) : ""}`,
    );
  }

  async function importList(
    text: string,
    name?: string,
    explicitFormatId?: string,
  ): Promise<Outcome> {
    const formatId = explicitFormatId ?? pool?.id ?? newDeckFormat();
    if (!shelf || formatId === undefined)
      return failed("Couldn’t import deck.");
    const result = await shelf.importDeck(
      formatId,
      text,
      name,
      explicitFormatId || pool ? { explicitFormat: true } : undefined,
    );
    if (result.status !== "success") return result;
    shelf.rememberFormat(byRevision.get(formatId)?.baseId ?? formatId);
    // Clear `?import=true` in-place before pushing the builder route so Back
    // never reopens the Import Deck modal.
    await setIsImporting(null, { history: "replace" });
    const { deckId, importedCount, totalCount, missingCount, missingNames } =
      result.value;
    if (
      missingCount !== undefined &&
      missingCount > 0 &&
      importedCount !== undefined &&
      totalCount !== undefined
    ) {
      const preview =
        missingNames && missingNames.length > 0
          ? missingNames.length <= 5
            ? missingNames.join(", ")
            : `${missingNames.slice(0, 5).join(", ")} + ${missingNames.length - 5} more`
          : undefined;
      toast.warning(
        `Imported ${importedCount} of ${totalCount} cards (${missingCount} missing)`,
        {
          ...(preview ? { description: `Missing: ${preview}` } : {}),
          duration: 15000,
          closeButton: true,
        },
      );
    }
    void navigate(`/decks/${deckId}`);
    return succeeded(undefined);
  }

  async function resolveDeckLink(
    url: string,
  ): Promise<Outcome<{ name: string | null; text: string }>> {
    if (!shelf) return failed("Couldn’t open link. Paste or upload a list.");
    return shelf.resolveDeckLink(url);
  }

  function clearFilters(): void {
    void setQuery(null);
    void setFormatName(null);
    searchRegion.current?.querySelector("input")?.focus();
  }

  return (
    <ObjectShelfLayout
      mode={mode}
      label="Decks"
      searchLabel="Search decks"
      searchPlaceholder="Search decks…"
      searchValue={query}
      onSearchChange={(value) => void setQuery(value || null)}
      searchRegionRef={searchRegion}
      filterControl={
        <FormatSelector
          formats={formats}
          scope="constructed"
          variant="toolbar"
          valueMode="name"
          includeAll
          customOptions={customOptions}
          value={pool?.id ?? format?.name ?? ALL_FORMATS}
          onValueChange={(value) => {
            if (byRevision.has(value)) {
              void setFormatName(value);
              return;
            }
            const chosen = formats.find((choice) => choice.name === value);
            void setFormatName(chosen?.name ?? null);
            if (chosen) shelf?.rememberFormat(chosen.id);
          }}
        />
      }
      importLabel="Import deck"
      importDisabled={!shelf || shelf.importLoading}
      onImportClick={() => void setIsImporting(true)}
      createLabel="Create deck"
      createDisabled={!shelf}
      onCreateClick={() => void create()}
      scrollRef={scrollRef}
      listLabel="Deck library"
      hasItems={visible.length > 0}
      items={visible.map((deck, index) => (
        <ShelfTile
          key={deck.id}
          index={index}
          title={deck.name}
          subtitle={deck.cardPool?.name ?? deck.format.name}
          issues={deck.issues ?? null}
          onOpenIssues={() => void navigate(`/decks/${deck.id}`)}
          actionLabel="Play"
          actionAriaLabel={`Play ${deck.name}`}
          onAction={() => {
            const selected = {
              id: deck.id,
              name: deck.name,
              format: deck.format.name,
              formatId: deck.format.id,
              appearance: deck.appearance,
            };
            if (mode === "open") hostTable(selected);
            else setPlaying(selected);
          }}
          box={
            <DeckBox
              name={deck.name}
              appearance={deck.appearance}
              modelUrl={DECK_BOX_MODEL_URL}
              artworkUrl={import.meta.env.BASE_URL}
              className={openDeck}
              stageClassName={shelfStyles.boxStage}
              statusClassName={caseStatus}
              onInspect={() => void navigate(`/decks/${deck.id}`)}
            />
          }
        />
      ))}
      listFooter={quests && <QuestStrip source={quests} place="list" />}
      empty={
        <StageEmpty>
          {source.status === "loading" ? null : source.status !== "ready" ? (
            <EmptyState
              {...GAP_COPY[source.status]}
              action={
                source.status === "unavailable" && source.retry ? (
                  <ActionButton treatment="compact-form" onClick={source.retry}>
                    Try again
                  </ActionButton>
                ) : undefined
              }
            />
          ) : isFiltered ? (
            <EmptyState
              title="No matching decks"
              action={
                <ActionButton treatment="compact-form" onClick={clearFilters}>
                  Clear filters
                </ActionButton>
              }
            />
          ) : (
            <EmptyState
              title="No decks yet"
              action={
                <ActionButton
                  treatment="compact-form"
                  onClick={() => void create()}
                >
                  Create deck
                </ActionButton>
              }
            />
          )}
        </StageEmpty>
      }
    >
      {quests && <QuestStrip source={quests} place="edge" />}
      {playing &&
        play &&
        play({
          deck: playing,
          onCreateTable: () => hostTable(playing),
          onClose: () => setPlaying(null),
        })}
      {isImporting && shelf && (
        <ImportDeckDialog
          formats={[
            ...formats.map((choice) => ({
              value: choice.id,
              label: choice.name,
            })),
            ...customOptions.map((choice, index) => ({
              ...choice,
              dividerBefore: index === 0,
            })),
          ]}
          initialFormatId={pool?.id ?? newDeckFormat()}
          onImport={importList}
          onResolveLink={resolveDeckLink}
          onClose={() => void setIsImporting(null)}
        />
      )}
    </ObjectShelfLayout>
  );
}
