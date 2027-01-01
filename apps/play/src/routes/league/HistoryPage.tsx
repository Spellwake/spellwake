import {
  memo,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactElement,
} from "react";
import { parseAsString, useQueryState } from "nuqs";
import { ChevronDown, Download, Info } from "@spellwake/ui/icons";
import {
  ActionButton,
  ActionMenu,
  EmptyState,
  SelectMenu,
  isLongOptionList,
  TextField,
  Tooltip,
} from "@spellwake/ui";
import { DEFAULT_UNBADGED_SEAL_ID } from "@spellwake/rank-emblem/spec";
import { Portrait } from "../../account/Portrait";
import { usePublicPlayerIdentity } from "../../account/player-portrait";
import { StageEmpty } from "../../components/StageEmpty";
import { formatOption, isLimitedFormat } from "../../data/formats";
import {
  formatMatchHistoryCsv,
  formatMatchHistoryJson,
  summarizeMatchHistory,
} from "../../league/fair-play-stats";
import {
  OUTCOME_LABEL,
  durationLine,
  opponentsLine,
  playedLine,
  type HistoryFormatOption,
  type HistoryMatch,
  type HistorySource,
} from "../../league/history-sources";
import { useArrival } from "../../lib/arrival";
import { useToastFeedback } from "../../lib/use-toast-feedback";
import { GAP_COPY } from "./LeagueParts";
import * as standingsCss from "./standings.css";
import * as h from "./history.css";
import { MatchDetails } from "./MatchDetails";

type QueueFilter = "all" | "ranked" | "casual";
type OutcomeFilter = "all" | "won" | "lost" | "draw";

const NOTICE_MS = 5000;

function downloadTextFile(
  filename: string,
  content: string,
  mimeType: string,
): void {
  const blob = new Blob([content], { type: mimeType });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  link.click();
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}

const OpponentAvatar = memo(function OpponentAvatar({
  playerId,
  sealId,
  diameter,
}: {
  playerId: string | null;
  sealId: import("@spellwake/rank-emblem/spec").PortraitSealId;
  diameter: number;
}): ReactElement {
  const identity = usePublicPlayerIdentity(playerId);
  return (
    <Portrait
      portrait={identity.portrait}
      sealId={sealId ?? identity.sealId ?? DEFAULT_UNBADGED_SEAL_ID}
      diameter={diameter}
      seed={playerId}
    />
  );
});

const OpponentCell = memo(function OpponentCell({
  match,
  onProfile,
  onDetails,
}: {
  match: HistoryMatch;
  onProfile: (playerId: string) => void;
  onDetails: (match: HistoryMatch) => void;
}): ReactElement {
  const details = match.opponentDetails ?? [];
  const primary = details[0] ?? null;
  const label = opponentsLine(match.opponents);
  const isMultiplayer = match.opponents.length > 1;
  const canOpenProfile = !isMultiplayer && Boolean(primary?.playerId);
  const shownAvatars = details.slice(0, 3);

  return (
    <span className={h.opponentCell} role="cell">
      <button
        type="button"
        className={h.opponentButton}
        disabled={!isMultiplayer && !canOpenProfile}
        title={isMultiplayer ? match.opponents.join(", ") : undefined}
        aria-label={
          isMultiplayer
            ? `Match details against ${match.opponents.join(", ")}`
            : canOpenProfile
              ? `${label}’s profile`
              : label
        }
        aria-haspopup={isMultiplayer || canOpenProfile ? "dialog" : undefined}
        onClick={() => {
          if (isMultiplayer) {
            onDetails(match);
          } else if (primary?.playerId) {
            onProfile(primary.playerId);
          }
        }}
      >
        {isMultiplayer && shownAvatars.length > 1 ? (
          <span className={h.opponentStack} aria-hidden="true">
            {shownAvatars.map((opp, idx) => (
              <span key={opp.playerId ?? `${opp.username}-${idx}`} className={h.opponentStackItem}>
                <OpponentAvatar
                  playerId={opp.playerId}
                  sealId={opp.sealId}
                  diameter={34}
                />
              </span>
            ))}
          </span>
        ) : (
          <OpponentAvatar
            playerId={primary?.playerId ?? null}
            sealId={primary?.sealId ?? DEFAULT_UNBADGED_SEAL_ID}
            diameter={40}
          />
        )}
        <span className={h.opponentName}>{label}</span>
      </button>
    </span>
  );
});

const MatchRow = memo(function MatchRow({
  match,
  now,
  onOpen,
  onDetails,
  onProfile,
}: {
  match: HistoryMatch;
  now: Date;
  onDetails: (match: HistoryMatch) => void;
  onOpen?: ((matchId: string) => void) | undefined;
  onProfile: (playerId: string) => void;
}): ReactElement {
  const delta = match.rating?.delta ?? null;
  const deltaSign =
    delta === null ? undefined : delta > 0 ? "pos" : delta < 0 ? "neg" : "zero";
  const deltaText =
    delta === null
      ? null
      : delta > 0
        ? `+${delta.toLocaleString()}`
        : delta < 0
          ? `−${Math.abs(delta).toLocaleString()}`
          : "0";
  const played = playedLine(match.startedAt, now);

  return (
    <div className={h.row} role="row" data-outcome={match.outcome}>
      <span className={h.resultCell} role="cell">
        <span className={h.outcomeText} data-outcome={match.outcome}>
          {OUTCOME_LABEL[match.outcome]}
        </span>
        {match.games && (
          <span
            className={h.gamesScore}
            aria-label={`${match.games.you} games to ${match.games.them}`}
          >
            {match.games.you}–{match.games.them}
          </span>
        )}
      </span>

      <OpponentCell match={match} onProfile={onProfile} onDetails={onDetails} />

      <span className={h.formatDeckCell} role="cell">
        {match.deckName && (
          <span className={h.deckName} title={match.deckName}>
            {match.deckName}
          </span>
        )}
        <span className={h.formatLine} data-standalone={!match.deckName}>
          {match.formatName}{match.ranked && " · Ranked"}
        </span>
      </span>

      <span className={h.durationCell} role="cell">
        {durationLine(match.durationSec)}
      </span>

      <span className={h.ratingCell} role="cell">
        {match.rating ? (
          <>
            <span>{match.rating.after.toLocaleString()}</span>
            {deltaText !== null && (
              <span className={h.ratingDelta} data-sign={deltaSign}>
                {deltaText}
              </span>
            )}
          </>
        ) : (
          <span className={h.noRating}>—</span>
        )}
      </span>

      <span className={h.playedCell} role="cell">
        {played}
      </span>

      <span className={h.replayCell} role="cell">
        <Tooltip
          text="Match details"
          className={h.detailsButton}
          aria-label={`Match details against ${opponentsLine(match.opponents)}, ${played}`}
          aria-haspopup="dialog"
          onClick={() => onDetails(match)}
        >
          <Info size={20} aria-hidden />
        </Tooltip>
        {onOpen &&
          !(match.outcome === "no-result" && (match.durationSec == null || match.durationSec < 5)) && (
          <ActionButton
            treatment="compact-form"
            aria-label={`Replay: ${OUTCOME_LABEL[match.outcome]} against ${opponentsLine(match.opponents)}, ${match.formatName}, ${played}`}
            onClick={() => onOpen(match.matchId)}
          >
            Replay
          </ActionButton>
        )}
      </span>
    </div>
  );
});

function SkeletonRows({ count }: { count: number }): ReactElement {
  return (
    <div aria-hidden="true">
      {Array.from({ length: count }, (_, idx) => (
        <div key={idx} className={h.row}>
          <span className={h.skeletonBar} style={{ width: "74px" }} />
          <span className={h.skeletonBar} style={{ width: "62%" }} />
          <span className={h.skeletonBar} style={{ width: "70%" }} />
          <span className={h.skeletonBar} style={{ width: "36px" }} />
          <span className={h.skeletonBar} style={{ width: "68px" }} />
          <span className={h.skeletonBar} style={{ width: "54px" }} />
          <span className={h.skeletonBar} style={{ width: "52px" }} />
        </div>
      ))}
    </div>
  );
}

/**
 * League · History: finished matches newest-first in the shared `Standings`
 * split layout (`416px` left Formats rail + main smoked-obsidian stage) using
 * canonical `@spellwake/ui` controls (`TextField`, `ActionMenu`,
 * `ActionButton`, `SelectMenu`, `StageEmpty`).
 */
const EMPTY_HISTORY_ENTRIES: readonly Extract<
  HistorySource,
  { status: "ready" }
>["entries"][number][] = [];
const EMPTY_HISTORY_SEASONS: NonNullable<
  Extract<HistorySource, { status: "ready" }>["seasons"]
> = [];

export function HistoryPage({
  source,
  onOpen,
}: {
  source: HistorySource;
  /** Opens a match's replay. */
  onOpen?: (matchId: string) => void;
}): ReactElement {
  const [details, setDetails] = useState<HistoryMatch | null>(null);
  const [, setPlayer] = useQueryState("player", parseAsString);
  const [selectedFormat, setSelectedFormat] = useState<string>("all");
  const [selectedSeason, setSelectedSeason] = useState<string>("all");
  const [queueFilter, setQueueFilter] = useState<QueueFilter>("all");
  const [outcomeFilter, setOutcomeFilter] = useState<OutcomeFilter>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const deferredSearch = useDeferredValue(searchQuery);

  const ready = source.status === "ready" ? source : null;
  const entries = ready?.entries ?? EMPTY_HISTORY_ENTRIES;
  const seasons = ready?.seasons ?? EMPTY_HISTORY_SEASONS;
  const activeSeasonWindow = useMemo(
    () =>
      selectedSeason === "all"
        ? null
        : (seasons.find((item) => item.id === selectedSeason) ?? null),
    [seasons, selectedSeason],
  );
  const loadedMatches = useMemo(
    () =>
      entries
        .map((entry) => entry.match)
        .filter((match): match is HistoryMatch => match !== null),
    [entries],
  );

  const formats: readonly HistoryFormatOption[] = useMemo(() => {
    const map = new Map<string, string>();
    for (const fmt of ready?.formats ?? []) {
      map.set(fmt.name, fmt.id);
    }
    for (const match of loadedMatches) {
      if (!map.has(match.formatName)) {
        map.set(match.formatName, match.formatId ?? match.formatName);
      }
    }
    return [...map.entries()].map(([name, id]) => ({ id, name }));
  }, [ready?.formats, loadedMatches]);

  const constructedFormats = useMemo(
    () =>
      formats
        .filter((f) => !isLimitedFormat(f.id) && !isLimitedFormat(f.name))
        .sort((a, b) => a.name.localeCompare(b.name)),
    [formats],
  );
  const limitedFormats = useMemo(
    () =>
      formats
        .filter((f) => isLimitedFormat(f.id) || isLimitedFormat(f.name))
        .sort((a, b) => a.name.localeCompare(b.name)),
    [formats],
  );

  const formatCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const match of loadedMatches) {
      counts.set(match.formatName, (counts.get(match.formatName) ?? 0) + 1);
    }
    return counts;
  }, [loadedMatches]);

  const filteredEntries = useMemo(() => {
    const needle = deferredSearch.trim().toLowerCase();
    const seasonStartMs = activeSeasonWindow
      ? Date.parse(activeSeasonWindow.startAt)
      : null;
    const seasonEndMs = activeSeasonWindow
      ? Date.parse(activeSeasonWindow.endAt)
      : null;
    return entries.filter((entry) => {
      if (!entry.match) {
        return (
          selectedFormat === "all" &&
          selectedSeason === "all" &&
          queueFilter === "all" &&
          outcomeFilter === "all" &&
          needle === ""
        );
      }
      const m = entry.match;
      if (selectedFormat !== "all" && m.formatName !== selectedFormat) {
        return false;
      }
      if (seasonStartMs !== null && seasonEndMs !== null) {
        const playedMs = Date.parse(m.startedAt);
        if (
          !Number.isFinite(playedMs) ||
          playedMs < seasonStartMs ||
          playedMs >= seasonEndMs
        ) {
          return false;
        }
      }
      if (queueFilter === "ranked" && !m.ranked) return false;
      if (queueFilter === "casual" && m.ranked) return false;
      if (outcomeFilter !== "all" && m.outcome !== outcomeFilter) return false;
      if (needle) {
        const oppMatch = m.opponents.some((name) =>
          name.toLowerCase().includes(needle),
        );
        const deckMatch = m.deckName?.toLowerCase().includes(needle) ?? false;
        const fmtMatch = m.formatName.toLowerCase().includes(needle);
        if (!oppMatch && !deckMatch && !fmtMatch) return false;
      }
      return true;
    });
  }, [
    entries,
    selectedFormat,
    selectedSeason,
    activeSeasonWindow,
    queueFilter,
    outcomeFilter,
    deferredSearch,
  ]);

  const filteredMatches = useMemo(
    () =>
      filteredEntries
        .map((entry) => entry.match)
        .filter((match): match is HistoryMatch => match !== null),
    [filteredEntries],
  );

  const summary = useMemo(
    () => summarizeMatchHistory(filteredMatches),
    [filteredMatches],
  );

  const hasFilteredEntries = filteredEntries.length > 0;
  const arrival = useArrival(hasFilteredEntries);
  const now = useMemo(() => new Date(), [entries]);
  const page = useRef<HTMLElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const end = useRef<HTMLDivElement>(null);

  const loadMore = ready?.loadMore;
  const canLoad = !!ready?.hasMore;
  useEffect(() => {
    const node = end.current;
    if (!node || !canLoad || !loadMore) return;
    const root =
      body.current && getComputedStyle(body.current).overflowY !== "visible"
        ? body.current
        : page.current;
    const observer = new IntersectionObserver(
      (seen) => {
        if (seen.some((entry) => entry.isIntersecting)) loadMore();
      },
      { root, rootMargin: "0px 0px 400px 0px" },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [canLoad, loadMore, hasFilteredEntries, entries.length]);

  const notice = ready?.notice ?? null;
  const dismissNotice = ready?.dismissNotice;
  useEffect(() => {
    if (!notice || !dismissNotice) return;
    const timer = window.setTimeout(dismissNotice, NOTICE_MS);
    return () => window.clearTimeout(timer);
  }, [notice, dismissNotice]);
  useToastFeedback(
    notice
      ? [{ id: "history-read", tone: "error", text: notice, onDismiss: dismissNotice }]
      : [],
  );

  const openProfile = useCallback(
    (playerId: string): void => {
      void setPlayer(playerId);
    },
    [setPlayer],
  );

  const orderedRailValues = useMemo(
    () => [
      "all",
      ...constructedFormats.map((f) => f.name),
      ...limitedFormats.map((f) => f.name),
    ],
    [constructedFormats, limitedFormats],
  );

  const handleRailKeyDown = (event: KeyboardEvent<HTMLDivElement>): void => {
    if (orderedRailValues.length === 0) return;
    const activeIndex = Math.max(0, orderedRailValues.indexOf(selectedFormat));
    let nextIndex: number | null = null;
    if (event.key === "ArrowDown") {
      nextIndex = (activeIndex + 1) % orderedRailValues.length;
    } else if (event.key === "ArrowUp") {
      nextIndex =
        (activeIndex - 1 + orderedRailValues.length) % orderedRailValues.length;
    } else if (event.key === "Home") {
      nextIndex = 0;
    } else if (event.key === "End") {
      nextIndex = orderedRailValues.length - 1;
    }
    if (nextIndex === null) return;
    event.preventDefault();
    const next = orderedRailValues[nextIndex];
    if (!next) return;
    setSelectedFormat(next);
    const button = event.currentTarget.querySelector<HTMLButtonElement>(
      `[data-format-value="${CSS.escape(next)}"]`,
    );
    button?.focus();
    button?.scrollIntoView({ block: "nearest" });
  };

  const hasTopFilters =
    selectedSeason !== "all" ||
    queueFilter !== "all" ||
    outcomeFilter !== "all" ||
    searchQuery.trim() !== "";

  let content: ReactElement;
  if (source.status === "loading") {
    content = <SkeletonRows count={6} />;
  } else if (source.status === "signed-out" || source.status === "unregistered") {
    content = (
      <StageEmpty>
        <p className={h.quietState}>{GAP_COPY[source.status]}</p>
      </StageEmpty>
    );
  } else if (source.status !== "ready") {
    content = (
      <StageEmpty>
        <p className={h.quietState}>History is unavailable.</p>
      </StageEmpty>
    );
  } else if (entries.length === 0) {
    content = notice ? (
      <StageEmpty>{null}</StageEmpty>
    ) : (
      <StageEmpty>
        <EmptyState title="No matches yet" illustration="ranked" />
      </StageEmpty>
    );
  } else if (filteredEntries.length === 0) {
    content = (
      <StageEmpty>
        <EmptyState
          title={hasTopFilters ? "No matching matches" : "No matches yet"}
          illustration="ranked"
          action={
            hasTopFilters ? (
              <ActionButton
                treatment="compact-form"
                onClick={() => {
                  setSelectedSeason("all");
                  setQueueFilter("all");
                  setOutcomeFilter("all");
                  setSearchQuery("");
                }}
              >
                Reset filters
              </ActionButton>
            ) : undefined
          }
        />
      </StageEmpty>
    );
  } else {
    content = (
      <div role="rowgroup" {...arrival.group}>
        {filteredEntries.map((entry) =>
          entry.match ? (
            <MatchRow
              key={entry.matchId}
              match={entry.match}
              now={now}
              onOpen={onOpen}
              onProfile={openProfile}
              onDetails={setDetails}
            />
          ) : (
            <SkeletonRows key={entry.matchId} count={1} />
          ),
        )}
        <div ref={end} />
      </div>
    );
  }

  const streakLabel = summary.currentStreak
    ? `${summary.currentStreak.count}${summary.currentStreak.outcome === "won" ? "W" : "L"}`
    : "—";

  const renderFormatButton = (value: string, label: string, count?: number) => {
    const isSelected = selectedFormat === value;
    return (
      <button
        key={value}
        type="button"
        role="tab"
        data-format-value={value}
        aria-selected={isSelected}
        tabIndex={isSelected ? 0 : -1}
        className={standingsCss.formatButton}
        onClick={() => setSelectedFormat(value)}
      >
        <span className={standingsCss.formatName}>{label}</span>
        {count !== undefined && count > 0 && (
          <span className={standingsCss.formatMeta}>{count}</span>
        )}
      </button>
    );
  };

  return (
    <section ref={page} className={h.page} aria-label="History" role="region">
      <div className={standingsCss.compactBar}>
        <SelectMenu
          label="Format"
          searchable
          value={selectedFormat}
          options={[
            { value: "all", label: "All formats" },
            ...formats.map((f) => formatOption(f.name)),
          ]}
          onValueChange={setSelectedFormat}
        />
      </div>

      <div className={standingsCss.splitLayout}>
        <aside className={standingsCss.formatRail} aria-label="Formats">
          <div className={standingsCss.railHeader}>
            <h2 className={standingsCss.railTitle}>Formats</h2>
          </div>

          <div
            className={standingsCss.railScroll}
            role="tablist"
            aria-orientation="vertical"
            onKeyDown={handleRailKeyDown}
          >
            {renderFormatButton("all", "All formats", loadedMatches.length)}
            {constructedFormats.length > 0 && (
              <>
                <div className={standingsCss.railGroupLabel}>Constructed</div>
                {constructedFormats.map((f) =>
                  renderFormatButton(f.name, f.name, formatCounts.get(f.name)),
                )}
              </>
            )}
            {limitedFormats.length > 0 && (
              <>
                <div className={standingsCss.railGroupLabel}>Limited</div>
                {limitedFormats.map((f) =>
                  renderFormatButton(f.name, f.name, formatCounts.get(f.name)),
                )}
              </>
            )}
          </div>
        </aside>

        <div className={h.mainColumn}>
          <div className={h.topBar}>
            <div className={h.searchField}>
              <TextField
                type="search"
                label="Search opponent or deck"
                hideLabel
                treatment="compact-form"
                placeholder="Search opponent or deck…"
                value={searchQuery}
                onValueChange={setSearchQuery}
              />
            </div>

            <div className={h.topBarActions}>
              <div className={h.selectWrap}>
                <SelectMenu
                  label="Season"
                  searchable={isLongOptionList(seasons.length)}
                  variant="toolbar"
                  value={selectedSeason}
                  options={[
                    { value: "all", label: "All seasons" },
                    ...seasons.map((season) => ({
                      value: season.id,
                      label: season.label,
                    })),
                  ]}
                  onValueChange={setSelectedSeason}
                />
              </div>
              <div className={h.selectWrap}>
                <SelectMenu
                  label="Queue"
                  variant="toolbar"
                  value={queueFilter}
                  options={[
                    { value: "all", label: "All queues" },
                    { value: "ranked", label: "Ranked" },
                    { value: "casual", label: "Casual" },
                  ]}
                  onValueChange={(value) => setQueueFilter(value as QueueFilter)}
                />
              </div>
              <div className={h.selectWrap}>
                <SelectMenu
                  label="Outcome"
                  variant="toolbar"
                  value={outcomeFilter}
                  options={[
                    { value: "all", label: "All outcomes" },
                    { value: "won", label: "Won" },
                    { value: "lost", label: "Lost" },
                    { value: "draw", label: "Draw" },
                  ]}
                  onValueChange={(value) =>
                    setOutcomeFilter(value as OutcomeFilter)
                  }
                />
              </div>
              <ActionMenu
                label="Export match history"
                disabled={filteredMatches.length === 0}
                commands={[
                  {
                    id: "csv",
                    label: "Export CSV",
                    leading: <Download size={14} />,
                    disabled: filteredMatches.length === 0,
                  },
                  {
                    id: "json",
                    label: "Export JSON",
                    leading: <Download size={14} />,
                    disabled: filteredMatches.length === 0,
                  },
                ]}
                onCommand={(id) => {
                  if (id === "csv") {
                    downloadTextFile(
                      "spellwake-match-history.csv",
                      formatMatchHistoryCsv(filteredMatches),
                      "text/csv;charset=utf-8",
                    );
                  } else if (id === "json") {
                    downloadTextFile(
                      "spellwake-match-history.json",
                      formatMatchHistoryJson(filteredMatches),
                      "application/json;charset=utf-8",
                    );
                  }
                }}
                trigger={
                  <ActionButton
                    icon={<Download size={15} />}
                    disabled={filteredMatches.length === 0}
                  >
                    <span>Export</span>
                    <ChevronDown size={14} aria-hidden="true" />
                  </ActionButton>
                }
              />
            </div>
          </div>

          <div className={h.ledgerStrip} aria-label="Match statistics">
            <div className={h.ledgerCell}>
              <span className={h.ledgerLabel}>Record</span>
              <span className={h.ledgerValue}>
                {summary.totalMatches > 0 ? (
                  <>
                    <span>{summary.wins}W</span>
                    <span>–</span>
                    <span className={h.ledgerLossAccent}>{summary.losses}L</span>
                    {summary.draws > 0 && (
                      <>
                        <span>–</span>
                        <span>{summary.draws}D</span>
                      </>
                    )}
                  </>
                ) : (
                  <span className={h.ledgerQuietAccent}>—</span>
                )}
              </span>
              <div className={h.ledgerSubSlot}>
                {summary.totalMatches > 0 ? (
                  <span className={h.ledgerSub}>
                    {summary.totalMatches === 1
                      ? "1 match"
                      : `${summary.totalMatches} matches`}
                  </span>
                ) : null}
              </div>
            </div>

            <div className={h.ledgerCell}>
              <span className={h.ledgerLabel}>Win Rate</span>
              <span className={h.ledgerValue}>
                {summary.winRatePct !== null ? (
                  `${summary.winRatePct}%`
                ) : (
                  <span className={h.ledgerQuietAccent}>—</span>
                )}
              </span>
              <div className={h.ledgerSubSlot} aria-hidden="true">
                {summary.winRatePct !== null ? (
                  <div className={h.winRateTrack}>
                    <div
                      className={h.winRateFill}
                      style={{ width: `${summary.winRatePct}%` }}
                    />
                  </div>
                ) : null}
              </div>
            </div>

            <div className={h.ledgerCell}>
              <span className={h.ledgerLabel}>Current Streak</span>
              <span className={h.ledgerValue}>
                <span
                  className={
                    summary.currentStreak?.outcome === "won"
                      ? h.ledgerWinAccent
                      : summary.currentStreak?.outcome === "lost"
                        ? h.ledgerLossAccent
                        : h.ledgerQuietAccent
                  }
                >
                  {streakLabel}
                </span>
              </span>
              <div className={h.ledgerSubSlot}>
                {summary.bestWinStreak > 0 ? (
                  <span className={h.ledgerSub}>
                    {`Best: ${summary.bestWinStreak}W`}
                  </span>
                ) : null}
              </div>
            </div>
          </div>

          <div
            className={standingsCss.boardCard}
            role="table"
            aria-label="Match history"
          >
            <div className={h.tableHead} role="row">
              <span role="columnheader">Result</span>
              <span role="columnheader">Opponent</span>
              <span role="columnheader">Deck & Format</span>
              <span role="columnheader" className={h.hideCompact}>
                Time
              </span>
              <span role="columnheader" className={h.hideCompact}>
                Rating
              </span>
              <span role="columnheader">Played</span>
              <span role="columnheader" aria-label="Match actions" />
            </div>

            <div className={h.tableBody} ref={body} tabIndex={0}>
              {content}
            </div>
          </div>
        </div>
      </div>
      {details && (
        <MatchDetails
          match={details}
          onProfile={openProfile}
          onClose={() => setDetails(null)}
        />
      )}
    </section>
  );
}
