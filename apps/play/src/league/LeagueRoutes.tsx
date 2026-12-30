import { useCallback, useEffect, type ReactElement } from "react";
import { useAtom } from "jotai";
import { atomWithStorage } from "jotai/utils";
import { parseAsString, useQueryState } from "nuqs";
import { useNavigate, useParams } from "react-router-dom";
import { useConnectedIdentity } from "../account/connected-account";
import { useConnectedReplay } from "../match/connected-replay";
import { ReplayPage } from "../routes/match/ReplayPage";
import { EventsPage } from "../routes/league/EventsPage";
import { HistoryPage } from "../routes/league/HistoryPage";
import { SeasonPage } from "../routes/league/SeasonPage";
import { StandingsPage } from "../routes/league/StandingsPage";
import { useConnectedLeague } from "./connected-league";
import { useConnectedHistory } from "./connected-history";
import type { LeagueSource } from "./league-sources";

/** League · This season, backed by the application API. */
export function SeasonRoute(): ReactElement {
  const navigate = useNavigate();
  const { portrait } = useConnectedIdentity();
  const openEvents = useCallback(
    () => void navigate("/league/events"),
    [navigate],
  );
  return (
    <SeasonPage
      source={useConnectedLeague(null)}
      portrait={portrait}
      onOpenEvents={openEvents}
    />
  );
}

/** League · Scheduled Collection Play Events & Trophies. */
export function EventsRoute(): ReactElement {
  return <EventsPage />;
}

/** The Standings format last viewed, kept for the next visit. */
const rememberedFormat = atomWithStorage<string | null>(
  "spellwake:league:standings-format:v2",
  null,
  undefined,
  { getOnInit: true },
);
function useStandingsFormat() {
  const [param, setParam] = useQueryState("format", parseAsString);
  const [remembered, setRemembered] = useAtom(rememberedFormat);
  const choose = useCallback(
    (formatId: string, replace = false) => {
      void setParam(formatId, { history: replace ? "replace" : "push" });
      if (!replace) setRemembered(formatId);
    },
    [setParam, setRemembered],
  );
  return { wanted: param ?? remembered, choose };
}
function Standings({
  source,
  wanted,
  choose,
}: {
  source: LeagueSource;
  wanted: string | null;
  choose: (formatId: string, replace?: boolean) => void;
}): ReactElement {
  const formats = source.status === "ready" ? source.formats : [];
  // Prefer Standard, then Crucible, then the first alphabetical format rather than raw DB order.
  const defaultFormat =
    formats.find((entry) => entry.name.toLowerCase() === "standard") ??
    formats.find((entry) => entry.name.toLowerCase() === "crucible") ??
    [...formats].sort((a, b) => a.name.localeCompare(b.name))[0] ??
    null;
  const chosen =
    formats.find((entry) => entry.id === wanted)?.id ??
    defaultFormat?.id ??
    null;
  useEffect(() => {
    if (chosen && chosen !== wanted) choose(chosen, true);
  }, [chosen, wanted, choose]);
  const navigate = useNavigate();
  const openEvents = useCallback(
    () => void navigate("/league/events"),
    [navigate],
  );
  return (
    <StandingsPage
      source={source}
      format={chosen}
      onFormat={choose}
      onOpenEvents={openEvents}
    />
  );
}

/** League · Standings, backed by the application API. */
export function StandingsRoute(): ReactElement {
  const { wanted, choose } = useStandingsFormat();
  const { portrait } = useConnectedIdentity();
  return (
    <Standings
      source={useConnectedLeague(wanted, portrait)}
      wanted={wanted}
      choose={choose}
    />
  );
}

/** Which game of the match is replayed, from the address. */
function useReplayGame(): [number, (index: number) => void] {
  const [game, setGame] = useQueryState("game", parseAsString);
  const index = Number.isSafeInteger(Number(game)) ? Math.max(0, Number(game) - 1) : 0;
  return [index, (next) => void setGame(String(next + 1))];
}

/** A finished match, replayed, backed by the application API. */
export function ReplayRoute(): ReactElement {
  const navigate = useNavigate();
  const { matchId = "" } = useParams();
  const [game, chooseGame] = useReplayGame();
  return (
    <ReplayPage
      matchId={matchId}
      source={useConnectedReplay(matchId, game, chooseGame)}
      onBack={() => void navigate("/league/history")}
    />
  );
}

/** League · History, backed by the application API. */
export function HistoryRoute(): ReactElement {
  const navigate = useNavigate();
  const handleOpen = useCallback(
    (matchId: string) => void navigate(`/league/history/${matchId}`),
    [navigate],
  );
  return <HistoryPage source={useConnectedHistory()} onOpen={handleOpen} />;
}
