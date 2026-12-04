import { useEffect, useRef, useState, type ReactElement } from "react";
import { useScrollTopOnChange } from "../../lib/use-scroll-top-on-change";
import { useNavigate } from "react-router-dom";
import { parseAsBoolean, parseAsString, useQueryState } from "nuqs";
import { motion } from "motion/react";
import { Play, Plus, Upload } from "@spellwake/ui/icons";
import {
  ActionButton,
  EmptyState,
  FeedbackMessages,
  ObsidianButton,
  TextField,
  obsidianBrassTheme,
  toast,
} from "@spellwake/ui";
import { DeckBox, preloadDeckBoxAssets } from "@spellwake/deck-box";
import {
  ALL_FORMATS_LABEL,
  FormatSelector,
} from "../../components/FormatSelector";
import {
  failed,
  succeeded,
  type DeckShelfSource,
  type PlayMode,
  type SourceGap,
  type Outcome,
} from "../../decks/deck-sources";
import { ImportDeckDialog } from "../import/ImportDeckDialog";
import { lobbyPath } from "../../lobby/LobbyRoutes";
import type { QuestsSource } from "../../play/quest-sources";
import type { WelcomeMilestones } from "@spellwake/application-contracts";
import { QuestStrip } from "./QuestStrip";
import { WelcomeMilestoneBar } from "./WelcomeMilestoneBar";
import * as s from "./deck-shelf.css";

const ALL_FORMATS = ALL_FORMATS_LABEL;
/** What the shelf says when its source has no decks to give. Loading shows nothing. */
const GAP_COPY: Record<
  Exclude<SourceGap, "loading">,
  { title: string; description: string }
> = {
  "signed-out": {
    title: "Sign in to see your decks",
    description: "Your decks are saved to your account.",
  },
  unregistered: {
    title: "Finish creating your account",
    description: "Choose a username to start building decks.",
  },
  unavailable: {
    title: "Couldn’t load your decks",
    description: "Check your connection, then reload.",
  },
};
/** The deck Play was pressed for, and the two ways out of what it opens. */
export type PlayProps = {
  deck: { id: string; name: string; format: string };
  /** Opens the lobby with this deck. */
  onFriends: () => void;
  onClose: () => void;
};
const MODEL_URL = `${import.meta.env.BASE_URL}models/deck-box-leather.glb?bend=1`;
/** Tiles beyond this arrive together so a long shelf never keeps the eye waiting. */
const STAGGERED_TILES = 9;

/**
 * A mode's deck shelf. Collection and Open Play share this body inside
 * different navigation frames, as approved in the shared deck-library set.
 * The decks come from `source`, which is the account or the local preview.
 */
export function DeckShelfPage({
  mode,
  source,
  play,
  quests,
  welcomeMilestones,
}: {
  mode: PlayMode;
  source: DeckShelfSource;
  /** What Play on a deck opens. It comes from the account or the preview, as the decks do. */
  play: (props: PlayProps) => ReactElement;
  /** Today's quests, shown along the bottom edge. Absent where there are none to read. */
  quests?: QuestsSource;
  /** Progressive Welcome Milestone tracker for new Collection Play accounts. */
  welcomeMilestones?: WelcomeMilestones | null;
}): ReactElement {
  const navigate = useNavigate();
  const [query, setQuery] = useQueryState("q", parseAsString.withDefault(""));
  // The address carries the format's name, which reads the same from either source.
  const [formatName, setFormatName] = useQueryState("format", parseAsString);
  const scrollRef = useRef<HTMLDivElement>(null);
  useScrollTopOnChange(scrollRef, `${query}|${formatName ?? ""}`);
  const [createFailure, setCreateFailure] = useState<string | null>(null);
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
  const formats = shelf?.formats ?? [];
  const format = formats.find((choice) => choice.name === formatName) ?? null;
  const needle = query.trim().toLowerCase();
  const visible = (shelf?.decks ?? []).filter(
    (deck) =>
      deck.name.toLowerCase().includes(needle) &&
      (format === null || deck.format.id === format.id),
  );
  const isFiltered = needle !== "" || format !== null;

  function create(): void {
    const formatId = newDeckFormat();
    if (!shelf || formatId === undefined) return;
    shelf.rememberFormat(formatId);
    void navigate(
      `/decks/new?mode=${encodeURIComponent(mode)}&format=${encodeURIComponent(formatId)}`,
    );
  }
  /** The format a new deck starts in: the shelf's filter, then the last used, then the first. */
  const newDeckFormat = (): string | undefined =>
    format?.id ?? shelf?.lastFormatId ?? formats[0]?.id;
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
    } else {
      toast.success("Imported deck", { duration: 2500 });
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
    <section
      className={`${obsidianBrassTheme} ${s.page}`}
      data-mode={mode}
      aria-label="Decks"
    >
      <div className={s.toolbar}>
        <div className={s.search} ref={searchRegion}>
          <TextField
            type="search"
            label="Search decks"
            placeholder="Search decks..."
            value={query}
            onValueChange={(value) => void setQuery(value || null)}
            hideLabel
          />
        </div>
        <div className={`${s.format} ${s.formatWide}`}>
          <FormatSelector
            formats={formats}
            valueMode="name"
            includeAll
            value={format?.name ?? ALL_FORMATS}
            onValueChange={(value) => {
              const chosen = formats.find((choice) => choice.name === value);
              void setFormatName(chosen?.name ?? null);
              if (chosen) shelf?.rememberFormat(chosen.id);
            }}
          />
        </div>
        <ActionButton
          icon={<Upload />}
          disabled={!shelf}
          onClick={() => void setIsImporting(true)}
        >
          Import deck
        </ActionButton>
        <ObsidianButton
          variant="framedGold"
          disabled={!shelf}
          onClick={() => void create()}
        >
          <Plus size={19} aria-hidden="true" />
          Create deck
        </ObsidianButton>
      </div>

      {visible.length > 0 ? (
        <div
          ref={scrollRef}
          className={s.scroll}
          role="region"
          aria-label="Deck library"
          tabIndex={0}
        >
          <div className={s.grid}>
            {visible.map((deck, index) => (
              <motion.article
                key={deck.id}
                className={s.deck}
                initial={{ opacity: 0, y: 12 }}
                animate={{ opacity: 1, y: 0 }}
                transition={{
                  duration: 0.28,
                  ease: [0.22, 1, 0.36, 1],
                  delay: Math.min(index, STAGGERED_TILES) * 0.032,
                }}
              >
                <DeckBox
                  name={deck.name}
                  appearance={deck.appearance}
                  modelUrl={MODEL_URL}
                  artworkUrl={import.meta.env.BASE_URL}
                  className={s.open}
                  stageClassName={s.boxStage}
                  statusClassName={s.boxStatus}
                  onInspect={() => void navigate(`/decks/${deck.id}`)}
                />
                <div className={s.caption}>
                  <div className={s.title}>
                    <h2 className={s.name} title={deck.name}>
                      {deck.name}
                    </h2>
                    <p className={s.formatLine}>{deck.format.name}</p>
                  </div>
                  <span className={s.play}>
                    <ActionButton
                      treatment="compact-form"
                      icon={<Play fill="currentColor" />}
                      aria-label={`Play ${deck.name}`}
                      onClick={() =>
                        setPlaying({
                          id: deck.id,
                          name: deck.name,
                          format: deck.format.name,
                        })
                      }
                    >
                      Play
                    </ActionButton>
                  </span>
                </div>
              </motion.article>
            ))}
          </div>
          {/* Where the dock floats over the page, milestones & quests end the list. */}
          {welcomeMilestones && (
            <WelcomeMilestoneBar milestones={welcomeMilestones} place="list" />
          )}
          {quests && <QuestStrip source={quests} place="list" />}
        </div>
      ) : (
        <div className={s.center}>
          {source.status === "loading" ? null : source.status !== "ready" ? (
            <EmptyState {...GAP_COPY[source.status]} />
          ) : isFiltered ? (
            <EmptyState
              title="No matching decks"
              description="Try another name or format."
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
        </div>
      )}

      <FeedbackMessages
        label="Deck library messages"
        presentation="toast"
        items={
          createFailure === null
            ? []
            : [
                {
                  id: "create-failed",
                  text: createFailure,
                  onDismiss: () => setCreateFailure(null),
                },
              ]
        }
      />
      {/* On a wide screen milestones & quests stay along the bottom edge, under the decks. */}
      {welcomeMilestones && (
        <WelcomeMilestoneBar milestones={welcomeMilestones} place="edge" />
      )}
      {quests && <QuestStrip source={quests} place="edge" />}
      {playing &&
        play({
          deck: playing,
          onFriends: () =>
            void navigate(`${lobbyPath(mode)}?deck=${playing.id}`),
          onClose: () => setPlaying(null),
        })}
      {isImporting && shelf && (
        <ImportDeckDialog
          onImport={importList}
          onResolveLink={resolveDeckLink}
          onClose={() => void setIsImporting(null)}
        />
      )}
    </section>
  );
}
