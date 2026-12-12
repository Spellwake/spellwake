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
  type PlayMode,
  type SourceGap,
  type Outcome,
} from "../../decks/deck-sources";
import { ImportDeckDialog } from "../import/ImportDeckDialog";
import type { QuestsSource } from "../../play/quest-sources";
import { QuestStrip } from "./QuestStrip";

const ALL_FORMATS = ALL_FORMATS_LABEL;
/** What the shelf says when its source has no decks to give. Loading shows nothing. */
const GAP_COPY: Record<Exclude<SourceGap, "loading">, { title: string }> = {
  "signed-out": { title: "Sign in to see your decks" },
  unregistered: { title: "Finish creating your account" },
  unavailable: { title: "Couldn’t load your decks" },
};
/** The deck Play was pressed for, and the two ways out of what it opens. */
export type PlayProps = {
  deck: { id: string; name: string; format: string };
  /** Opens the table creation dialog with this deck's format. */
  onCreateTable: () => void;
  onClose: () => void;
};
const MODEL_URL = `${import.meta.env.BASE_URL}models/deck-box-leather.glb?v=9c6e2b10`;

/**
 * A mode's deck shelf. Collection and Open Play share this body inside
 * different navigation frames, built on the shared ObjectShelfLayout.
 */
export function DeckShelfPage({
  mode,
  source,
  play,
  quests,
}: {
  mode: PlayMode;
  source: DeckShelfSource;
  /** What Play on a deck opens. It comes from the account or the preview, as the decks do. */
  play: (props: PlayProps) => ReactElement;
  /** Today's quests, shown along the bottom edge. Absent where there are none to read. */
  quests?: QuestsSource;
}): ReactElement {
  const navigate = useNavigate();
  const [query, setQuery] = useQueryState("q", parseAsString.withDefault(""));
  // The address carries the format's name, which reads the same from either source.
  const [formatName, setFormatName] = useQueryState("format", parseAsString);
  const scrollRef = useRef<HTMLDivElement>(null);
  useScrollTopOnChange(scrollRef, `${query}|${formatName ?? ""}`);
  const [playing, setPlaying] = useState<{
    id: string;
    name: string;
    format: string;
  } | null>(null);
  const [isImporting, setIsImporting] = useQueryState("import", parseAsBoolean);
  const searchRegion = useRef<HTMLDivElement>(null);

  // Start downloading the shared 3D leather deck box model and PBR maps immediately.
  useEffect(() => {
    void preloadDeckBoxAssets(MODEL_URL, import.meta.env.BASE_URL).catch(
      () => undefined,
    );
  }, []);

  const shelf = source.status === "ready" ? source : null;
  const formats = filterFormatsByScope(shelf?.formats ?? [], "constructed");
  const format = formats.find((choice) => choice.name === formatName) ?? null;
  const needle = query.trim().toLowerCase();
  const visible = (shelf?.decks ?? []).filter(
    (deck) =>
      deck.name.toLowerCase().includes(needle) &&
      (format === null || deck.format.id === format.id),
  );
  const isFiltered = needle !== "" || format !== null;

  const standardFormatId = formats.find(
    (choice) => choice.name.toLowerCase() === "standard",
  )?.id;
  /** The format a new deck starts in: the shelf's active filter, otherwise Standard. */
  const newDeckFormat = (): string | undefined =>
    format?.id ?? standardFormatId ?? formats[0]?.id;

  function create(): void {
    const formatId = newDeckFormat();
    if (!shelf || formatId === undefined) return;
    shelf.rememberFormat(formatId);
    void navigate(
      `/decks/new?mode=${encodeURIComponent(mode)}&format=${encodeURIComponent(formatId)}`,
    );
  }

  async function importList(text: string, name?: string): Promise<Outcome> {
    const formatId = newDeckFormat();
    if (!shelf || formatId === undefined)
      return failed("Couldn’t import deck.");
    const result = await shelf.importDeck(formatId, text, name);
    if (result.status !== "success") return result;
    shelf.rememberFormat(formatId);
    // Clear `?import=true` in-place before pushing the builder route so Back
    // never reopens the Import Deck modal.
    await setIsImporting(null, { history: "replace" });
    const { deckId, importedCount, totalCount, missingCount } = result.value;
    if (
      missingCount !== undefined &&
      missingCount > 0 &&
      importedCount !== undefined &&
      totalCount !== undefined
    ) {
      toast.warning(
        `Imported ${importedCount} of ${totalCount} cards (${missingCount} missing)`,
        { duration: 15000, closeButton: true },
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
      searchPlaceholder="Search decks..."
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
          value={format?.name ?? ALL_FORMATS}
          onValueChange={(value) => {
            const chosen = formats.find((choice) => choice.name === value);
            void setFormatName(chosen?.name ?? null);
            if (chosen) shelf?.rememberFormat(chosen.id);
          }}
        />
      }
      importLabel="Import deck"
      importDisabled={!shelf}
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
          subtitle={deck.format.name}
          issues={deck.issues ?? null}
          onOpenIssues={() => void navigate(`/decks/${deck.id}`)}
          actionLabel="Play"
          actionAriaLabel={`Play ${deck.name}`}
          onAction={() =>
            setPlaying({
              id: deck.id,
              name: deck.name,
              format: deck.format.name,
            })
          }
          box={
            <DeckBox
              name={deck.name}
              appearance={deck.appearance}
              modelUrl={MODEL_URL}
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
            <EmptyState {...GAP_COPY[source.status]} />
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
        play({
          deck: playing,
          onCreateTable: () => {
            const params = new URLSearchParams({
              host: "1",
              format: playing.format,
              deck: playing.id,
            });
            void navigate(
              `${mode === "open" ? "/open-play/tables" : "/collection/tables"}?${params.toString()}`,
            );
          },
          onClose: () => setPlaying(null),
        })}
      {isImporting && shelf && (
        <ImportDeckDialog
          onImport={importList}
          onResolveLink={resolveDeckLink}
          onClose={() => void setIsImporting(null)}
        />
      )}
    </ObjectShelfLayout>
  );
}
