import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactElement,
  type RefObject,
} from "react";
import { parseAsString, useQueryState } from "nuqs";
import { DEFAULT_UNBADGED_SEAL_ID } from "@spellwake/rank-emblem/spec";
import { ActionButton, EmptyState, SelectMenu } from "@spellwake/ui";
import {
  playedOf,
  ratingText,
  recordLong,
  recordShort,
  standingSealId,
  STARTING_RATING,
  tierLabelOf,
  type FormatRank,
  type LeagueSource,
  type Standings,
  type StandingRow,
} from "../../league/league-sources";
import { Portrait } from "../../account/Portrait";
import { StageEmpty } from "../../components/StageEmpty";
import { formatOption, isLimitedFormat } from "../../data/formats";
import { useArrival } from "../../lib/arrival";
import { GAP_COPY, LeagueNotice } from "./LeagueParts";
import { SeasonCountdown } from "./SeasonPage";
import * as seasonCss from "./season.css";
import * as s from "./standings.css";

type Own = NonNullable<Standings["own"]>;
const EMPTY_STANDINGS_FORMATS: readonly Extract<
  LeagueSource,
  { status: "ready" }
>["formats"][number][] = [];

/** One leaderboard row. Clicking the player opens their public profile dialog. */
const StandingTableRow = memo(function StandingTableRow({
  row,
  onProfile,
  rowRef,
  pinned = false,
  hidden = false,
}: {
  row: StandingRow | Own;
  onProfile: (playerId: string) => void;
  rowRef?: RefObject<HTMLDivElement | null>;
  pinned?: boolean;
  hidden?: boolean;
}): ReactElement {
  const unranked =
    row.record !== null &&
    playedOf(row.record) === 0 &&
    row.rating === STARTING_RATING;
  const sealId = unranked
    ? DEFAULT_UNBADGED_SEAL_ID
    : standingSealId(row.rating);
  const medal =
    !unranked && (row.place === 1 || row.place === 2 || row.place === 3)
      ? String(row.place)
      : undefined;

  return (
    <div
      ref={rowRef}
      className={pinned ? s.pinnedRow : s.row}
      data-you={row.isYou}
      data-hidden={hidden}
      aria-hidden={hidden || undefined}
      role="row"
    >
      <span
        className={s.place}
        data-medal={medal}
        data-you={row.isYou || undefined}
        role="cell"
      >
        {unranked ? "—" : (row.place ?? "—")}
      </span>

      <span role="cell" style={{ minWidth: 0 }}>
        <button
          type="button"
          className={s.playerButton}
          tabIndex={hidden ? -1 : undefined}
          aria-label={`${row.isYou ? "Your" : `${row.name}’s`} profile`}
          aria-haspopup="dialog"
          onClick={() => onProfile(row.playerId)}
        >
          <Portrait
            portrait={row.portrait}
            sealId={sealId}
            diameter={50}
            seed={row.playerId}
          />
          <span className={s.playerName}>{row.name}</span>
        </button>
      </span>

      <span className={s.rankCell} role="cell">
        <span className={s.rankLabel}>
          {unranked ? "Unranked" : tierLabelOf(row.rating)}
        </span>
      </span>

      <span className={s.ratingCol} role="cell">
        {unranked ? "—" : ratingText(row.rating)}
      </span>

      <span
        className={s.recordCol}
        role="cell"
        aria-label={unranked ? "No matches played" : recordLong(row.record)}
      >
        <span aria-hidden="true">
          {unranked ? "—" : recordShort(row.record)}
        </span>
      </span>
    </div>
  );
});

function SkeletonRows({ count }: { count: number }): ReactElement {
  return (
    <div aria-hidden="true">
      {Array.from({ length: count }, (_, index) => (
        <div key={index} className={s.row}>
          <span className={s.skeletonBar} style={{ width: 22 }} />
          <span style={{ display: "flex", alignItems: "center", gap: 14 }}>
            <span className={s.skeletonAvatar} />
            <span className={s.skeletonBar} style={{ width: "54%" }} />
          </span>
          <span className={s.skeletonBar} style={{ width: "66%" }} />
          <span
            className={s.skeletonBar}
            style={{ width: 54, justifySelf: "end" }}
          />
          <span
            className={s.skeletonBar}
            style={{ width: 48, justifySelf: "end" }}
          />
        </div>
      ))}
    </div>
  );
}

/**
 * League · Standings: shares Ranking's Season + countdown header, paired with
 * a 416px frosted Formats rail (exact mirror of `InspectorStage`) using
 * Spellwake's sliding selection plate and a clean dark-glass leaderboard.
 */
export function StandingsPage({
  source,
  format,
  onFormat,
  onOpenEvents,
}: {
  source: LeagueSource;
  format: string | null;
  onFormat: (formatId: string) => void;
  onOpenEvents?: (() => void) | undefined;
}): ReactElement {
  const [, setPlayer] = useQueryState("player", parseAsString);
  const body = useRef<HTMLDivElement>(null);
  const ownRow = useRef<HTMLDivElement>(null);
  const end = useRef<HTMLDivElement>(null);
  const [isOwnInView, setIsOwnInView] = useState(false);

  const ready = source.status === "ready" ? source : null;
  const standings = ready?.standings ?? null;
  const formats = ready?.formats ?? EMPTY_STANDINGS_FORMATS;

  const ownRanksByFormat = useMemo(() => {
    const map = new Map<string, FormatRank>();
    for (const r of ready?.ranks?.rows ?? []) {
      map.set(r.format.id, r);
    }
    return map;
  }, [ready?.ranks?.rows]);

  const { constructedFormats, limitedFormats } = useMemo(() => {
    const constructed: Array<(typeof formats)[number]> = [];
    const limited: Array<(typeof formats)[number]> = [];
    for (const f of formats) {
      if (isLimitedFormat(f.name)) limited.push(f);
      else constructed.push(f);
    }
    constructed.sort((a, b) => a.name.localeCompare(b.name));
    limited.sort((a, b) => a.name.localeCompare(b.name));
    return { constructedFormats: constructed, limitedFormats: limited };
  }, [formats]);

  const orderedFormats = useMemo(
    () =>
      limitedFormats.length > 0
        ? [...constructedFormats, ...limitedFormats]
        : formats,
    [constructedFormats, limitedFormats, formats],
  );

  const ownLoaded = standings?.rows.some((row) => row.isYou) ?? false;
  const arrival = useArrival((standings?.rows.length ?? 0) > 0);

  useEffect(() => {
    body.current?.scrollTo({ top: 0 });
    setIsOwnInView(false);
  }, [format]);

  useEffect(() => {
    const node = ownRow.current;
    if (!node || !body.current) {
      setIsOwnInView(false);
      return;
    }
    const observer = new IntersectionObserver(
      (entries) =>
        setIsOwnInView(entries.some((entry) => entry.isIntersecting)),
      { root: body.current, threshold: 0.6 },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [ownLoaded, format, standings?.rows.length]);

  const loadMore = standings?.loadMore;
  const canLoad = !!standings?.hasMore && !standings.isAppending;
  useEffect(() => {
    const node = end.current;
    if (!node || !canLoad || !loadMore) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) loadMore();
      },
      { root: body.current, rootMargin: "0px 0px 300px 0px" },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [canLoad, loadMore]);

  const openProfile = useCallback(
    (playerId: string) => void setPlayer(playerId),
    [setPlayer],
  );
  const formatSelectOptions = useMemo(
    () => formats.map((entry) => formatOption(entry.name, entry.id)),
    [formats],
  );
  const seasonEndAt = ready?.season?.endAt ?? null;

  const activeFormatName =
    standings?.format.name ??
    formats.find((f) => f.id === format)?.name ??
    "Standings";

  const formatMetaLabel = (formatId: string): string => {
    const myRank = ownRanksByFormat.get(formatId);
    if (!myRank || (myRank.record !== null && playedOf(myRank.record) === 0)) {
      return "—";
    }
    return ratingText(myRank.rating);
  };

  if (
    source.status === "signed-out" ||
    source.status === "unregistered" ||
    source.status === "unavailable"
  ) {
    const emptyTitle =
      source.status === "unavailable"
        ? "Standings are unavailable."
        : GAP_COPY[source.status];
    return (
      <section className={s.page} aria-label="Standings" role="region">
        <StageEmpty>
          <EmptyState title={emptyTitle} />
        </StageEmpty>
        <LeagueNotice source={source} />
      </section>
    );
  }

  let content: ReactElement;
  if (source.status === "loading" || standings?.state === "loading") {
    content = <SkeletonRows count={6} />;
  } else if (
    !standings ||
    (standings.state === "failed" && standings.rows.length === 0)
  ) {
    content = <div className={s.quietState}>Unable to load standings.</div>;
  } else if (standings.rows.length === 0) {
    const isLimited =
      standings.format.category === "limited" ||
      (!standings.format.category && isLimitedFormat(activeFormatName));
    content = (
      <div className={s.quietState}>
        <EmptyState
          title="No ranked matches"
          illustration="ranked"
          action={
            isLimited && onOpenEvents ? (
              <ActionButton treatment="compact-form" onClick={onOpenEvents}>
                View scheduled events
              </ActionButton>
            ) : undefined
          }
        />
      </div>
    );
  } else {
    content = (
      <div role="rowgroup" {...arrival.group}>
        {standings.rows.map((row) => (
          <StandingTableRow
            key={row.playerId}
            row={row}
            onProfile={openProfile}
            {...(row.isYou ? { rowRef: ownRow } : {})}
          />
        ))}
        <div ref={end} />
        {standings.isAppending && <SkeletonRows count={2} />}
      </div>
    );
  }

  const own = standings?.own ?? null;
  const showPinned =
    !!standings && standings.state !== "loading" && own !== null;

  const handleRailKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (orderedFormats.length === 0) return;
    const currentIndex = orderedFormats.findIndex((f) => f.id === format);
    const activeIndex = currentIndex >= 0 ? currentIndex : 0;
    let nextIndex: number | null = null;
    if (event.key === "ArrowDown") {
      nextIndex = (activeIndex + 1) % orderedFormats.length;
    } else if (event.key === "ArrowUp") {
      nextIndex =
        (activeIndex - 1 + orderedFormats.length) % orderedFormats.length;
    } else if (event.key === "Home") {
      nextIndex = 0;
    } else if (event.key === "End") {
      nextIndex = orderedFormats.length - 1;
    }
    if (nextIndex === null) return;
    event.preventDefault();
    const next = orderedFormats[nextIndex];
    if (!next) return;
    onFormat(next.id);
    const button = event.currentTarget.querySelector<HTMLButtonElement>(
      `[data-format-id="${CSS.escape(next.id)}"]`,
    );
    button?.focus();
    button?.scrollIntoView({ block: "nearest" });
  };

  const renderRailItems = (items: typeof formats) =>
    items.map((entry) => {
      const isSelected = entry.id === format;
      return (
        <button
          key={entry.id}
          type="button"
          role="tab"
          data-format-id={entry.id}
          aria-selected={isSelected}
          aria-controls="league-standings-board"
          tabIndex={isSelected ? 0 : -1}
          className={s.formatButton}
          onClick={() => onFormat(entry.id)}
        >
          <span className={s.formatName}>{entry.name}</span>
          <span className={s.formatMeta}>{formatMetaLabel(entry.id)}</span>
        </button>
      );
    });

  return (
    <section className={s.page} aria-label="Standings" role="region">
      <header className={seasonCss.seasonHeader}>
        <h1 className={seasonCss.seasonTitle}>
          {ready?.season ? `Season ${ready.season.label}` : "This Season"}
        </h1>
        {seasonEndAt && (
          <div className={seasonCss.headerRight}>
            <SeasonCountdown endAt={seasonEndAt} />
          </div>
        )}
      </header>

      {formats.length > 0 && (
        <div className={s.compactBar}>
          <SelectMenu
            label="Ranked format"
            searchable
            value={format ?? formats[0]?.id ?? ""}
            options={formatSelectOptions}
            onValueChange={onFormat}
          />
        </div>
      )}

      <div className={s.splitLayout}>
        <aside className={s.formatRail} aria-label="Ranked formats">
          <div className={s.railHeader}>
            <h2 className={s.railTitle}>Formats</h2>
          </div>
          <div
            className={s.railScroll}
            role="tablist"
            aria-orientation="vertical"
            onKeyDown={handleRailKeyDown}
          >
            {limitedFormats.length > 0 ? (
              <>
                {constructedFormats.length > 0 && (
                  <>
                    <div className={s.railGroupLabel}>Constructed</div>
                    {renderRailItems(constructedFormats)}
                  </>
                )}
                <div className={s.railGroupLabel}>Limited</div>
                {renderRailItems(limitedFormats)}
              </>
            ) : (
              renderRailItems(formats)
            )}
          </div>
        </aside>

        <div
          id="league-standings-board"
          className={s.boardCard}
          role="table"
          aria-label={`${activeFormatName} standings`}
        >
          <div className={s.boardHeader}>
            <h2 className={s.boardTitle}>{activeFormatName}</h2>
            <span className={s.boardScope}>Top Players</span>
          </div>

          <div className={s.tableHead} role="row">
            <span role="columnheader">#</span>
            <span role="columnheader">Player</span>
            <span role="columnheader">Rank</span>
            <span role="columnheader" className={s.numCol}>
              Rating
            </span>
            <span role="columnheader" className={s.numCol}>
              Record
            </span>
          </div>

          <div className={s.tableBody} ref={body} tabIndex={0}>
            {content}
          </div>

          {showPinned && (
            <StandingTableRow
              row={own}
              onProfile={openProfile}
              pinned
              hidden={ownLoaded && isOwnInView}
            />
          )}
        </div>
      </div>

      <LeagueNotice source={source} />
    </section>
  );
}
