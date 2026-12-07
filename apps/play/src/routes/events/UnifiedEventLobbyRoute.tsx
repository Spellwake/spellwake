import { useMemo, useState, type ReactElement } from "react";
import { useNavigate, useParams, useSearchParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { EventPlayMode } from "@spellwake/application-contracts";
import { toast } from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import { filterFormatsByScope } from "../../data/formats";
import {
  HostTableDialog,
  type FormatOption,
  type HostTablePayload,
  type TableProfileOption,
} from "./HostTableDialog";
import { TableLobbyView } from "./TableLobbyView";
import { TablesBrowserPage } from "./TablesBrowserPage";
import {
  parseParticipant,
  parsePrizeSlot,
  parseTableSummary,
  type TableParticipantPreview,
  type TablePrizeSlotSummary,
  type TableSummary,
} from "./tables-types";

function extractFailMessage(res: { status: string; data?: unknown }, fallback: string): string {
  if (res.status === "fail" && res.data && typeof res.data === "object") {
    const first = Object.values(res.data as Record<string, unknown>).find(
      (v): v is string => typeof v === "string" && v.trim().length > 0,
    );
    if (first) return first;
  }
  return fallback;
}

function buildDemoTables(mode: EventPlayMode): {
  tables: TableSummary[];
  formats: Map<string, string>;
  activeLobbyId: string | null;
} {
  const now = Date.now();
  const min = 60_000;
  const formats = new Map<string, string>([
    ["fmt-standard", "Standard"],
    ["fmt-commander", "Commander"],
    ["fmt-pauper", "Pauper"],
    ["fmt-oathbreaker", "Oathbreaker"],
    ["fmt-legacy", "Legacy"],
  ]);

  const tables: TableSummary[] = [
    {
      id: "demo-active",
      origin: "player",
      hostAccountId: "demo-self",
      hostIsSpectator: false,
      hostUsername: "Maren",
      playMode: mode,
      visibility: "open",
      title: mode === "collection" ? "Foundations 8-Player Draft" : "Friday Standard Bo3",
      flightLabel: null,
      cardSource: mode === "collection" ? "booster_draft" : "constructed",
      tournamentStructure: mode === "collection" ? "swiss" : "single_match",
      tableProfileRevisionId: "prof-duel",
      tableProfileKey: "duel_1v1",
      formatId: mode === "collection" ? null : "fmt-standard",
      commanderBracket: null,
      targetSeats: mode === "collection" ? 8 : 2,
      minSeats: 2,
      totalRounds: mode === "collection" ? 3 : 1,
      currentRound: 0,
      allowAiBots: true,
      allowCustomCards: false,
      shareHostDecks: false,
      planechaseEnabled: false,
      rangeOfInfluence: null,
      isTwoHeadedGiant: false,
      isRanked: false,
      entryProductUnitCoins: mode === "collection" ? 50 : 0,
      requiredProductQty: mode === "collection" ? 3 : 0,
      prizeFeePerPlayerCoins: 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 21 * min).toISOString(),
      createdAt: new Date(now - 9 * min).toISOString(),
      filledSeats: mode === "collection" ? 6 : 1,
      isHost: true,
      isMember: true,
      hasFriendInLobby: false,
      participantsPreview:
        mode === "collection"
          ? [
              { id: "p1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "demo-self", username: "Maren", isSelf: true, deckSubmitted: true },
              { id: "p2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u2", username: "Dax", isSelf: false, deckSubmitted: true },
              { id: "p3", seatIndex: 2, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u3", username: "Lin", isSelf: false, deckSubmitted: true },
              { id: "p4", seatIndex: 3, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u4", username: "Sora", isSelf: false, deckSubmitted: false },
              { id: "p5", seatIndex: 4, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u5", username: "Bram", isSelf: false, deckSubmitted: false },
              { id: "p6", seatIndex: 5, controllerKind: "ai", aiTier: "normal", teamRef: null, accountId: null, username: "Bot", isSelf: false, deckSubmitted: true },
            ]
          : [
              { id: "p1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "demo-self", username: "Maren", isSelf: true, deckSubmitted: true },
            ],
    },
    {
      id: "demo-invited",
      origin: "player",
      hostAccountId: "u-kael",
      hostIsSpectator: false,
      hostUsername: "Kael",
      playMode: mode,
      visibility: "invite_only",
      title: "Oathbreaker Kingdoms · Planechase",
      flightLabel: null,
      cardSource: "constructed",
      tournamentStructure: "multiplayer_pods",
      tableProfileRevisionId: "prof-kingdoms",
      tableProfileKey: "kingdoms",
      formatId: "fmt-oathbreaker",
      commanderBracket: null,
      targetSeats: 5,
      minSeats: 5,
      totalRounds: 1,
      currentRound: 0,
      allowAiBots: false,
      allowCustomCards: false,
      shareHostDecks: true,
      planechaseEnabled: true,
      rangeOfInfluence: null,
      isTwoHeadedGiant: false,
      isRanked: false,
      entryProductUnitCoins: 0,
      requiredProductQty: 0,
      prizeFeePerPlayerCoins: 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 24 * min).toISOString(),
      createdAt: new Date(now - 6 * min).toISOString(),
      filledSeats: 3,
      isHost: false,
      isMember: false,
      hasFriendInLobby: true,
      participantsPreview: [
        { id: "i1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-kael", username: "Kael", isSelf: false },
        { id: "i2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-nora", username: "Nora", isSelf: false },
        { id: "i3", seatIndex: 2, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-tessa", username: "Tessa", isSelf: false },
      ],
    },
    {
      id: "demo-friends",
      origin: "player",
      hostAccountId: "u-evie",
      hostIsSpectator: false,
      hostUsername: "Evie",
      playMode: mode,
      visibility: "friends_only",
      title: "Un-Set Chaos FFA Draft",
      flightLabel: null,
      cardSource: "booster_draft",
      tournamentStructure: "multiplayer_pods",
      tableProfileRevisionId: "prof-cmdr",
      tableProfileKey: "commander_ffa",
      formatId: null,
      commanderBracket: null,
      setName: "Un-Set Mix",
      packMixLabel: "Unfinity · Unglued · Unhinged",
      conspiracyEnabled: true,
      limitedOwnership: mode === "collection" ? "keeper" : "open_free",
      packFundingMode: mode === "collection" ? "host_funded" : "none",
      targetSeats: 4,
      minSeats: 4,
      totalRounds: 1,
      currentRound: 0,
      allowAiBots: false,
      allowCustomCards: false,
      shareHostDecks: false,
      planechaseEnabled: true,
      rangeOfInfluence: null,
      isTwoHeadedGiant: false,
      isRanked: false,
      entryProductUnitCoins: 0,
      requiredProductQty: 3,
      prizeFeePerPlayerCoins: 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 19 * min).toISOString(),
      createdAt: new Date(now - 11 * min).toISOString(),
      filledSeats: 2,
      isHost: false,
      isMember: false,
      hasFriendInLobby: true,
      participantsPreview: [
        { id: "f1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-evie", username: "Evie", isSelf: false },
        { id: "f2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-milo", username: "Milo", isSelf: false },
      ],
    },
    {
      id: "demo-scheduled",
      origin: "system_scheduled",
      hostAccountId: null,
      hostIsSpectator: false,
      hostUsername: "Spellwake",
      playMode: mode,
      visibility: "open",
      title: "cEDH (Bracket 5) · Flight A",
      flightLabel: "Flight A",
      cardSource: "constructed",
      tournamentStructure: "swiss",
      tableProfileRevisionId: "prof-cmdr",
      tableProfileKey: "commander_ffa",
      formatId: "fmt-commander",
      commanderBracket: 5,
      targetSeats: 8,
      minSeats: 4,
      totalRounds: 3,
      currentRound: 0,
      allowAiBots: false,
      allowCustomCards: false,
      shareHostDecks: false,
      planechaseEnabled: false,
      rangeOfInfluence: null,
      isTwoHeadedGiant: false,
      isRanked: true,
      entryProductUnitCoins: 0,
      requiredProductQty: 0,
      prizeFeePerPlayerCoins: 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: mode === "collection" ? 200 : 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 14 * min).toISOString(),
      createdAt: new Date(now - 16 * min).toISOString(),
      filledSeats: 5,
      isHost: false,
      isMember: false,
      hasFriendInLobby: false,
      participantsPreview: [
        { id: "s1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-s1", username: "Rowan", isSelf: false },
        { id: "s2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-s2", username: "Juno", isSelf: false },
        { id: "s3", seatIndex: 2, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-s3", username: "Cyrus", isSelf: false },
        { id: "s4", seatIndex: 3, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-s4", username: "Iris", isSelf: false },
        { id: "s5", seatIndex: 4, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-s5", username: "Kip", isSelf: false },
      ],
    },
    {
      id: "demo-open-1",
      origin: "player",
      hostAccountId: "u-theo",
      hostIsSpectator: false,
      hostUsername: "Theo",
      playMode: mode,
      visibility: "open",
      title: mode === "collection" ? "Kaladesh Prerelease Sealed" : "Pauper 3-Round Swiss",
      flightLabel: null,
      cardSource: mode === "collection" ? "prerelease_sealed" : "constructed",
      tournamentStructure: "swiss",
      tableProfileRevisionId: "prof-duel",
      tableProfileKey: "duel_1v1",
      formatId: mode === "collection" ? null : "fmt-pauper",
      commanderBracket: null,
      setName: mode === "collection" ? "Kaladesh" : null,
      limitedOwnership: mode === "collection" ? "keeper" : "open_free",
      packFundingMode: mode === "collection" ? "player_funded" : "none",
      targetSeats: mode === "collection" ? 8 : 4,
      minSeats: 2,
      totalRounds: 3,
      currentRound: 0,
      allowAiBots: false,
      allowCustomCards: false,
      shareHostDecks: false,
      planechaseEnabled: false,
      rangeOfInfluence: null,
      isTwoHeadedGiant: false,
      isRanked: false,
      entryProductUnitCoins: mode === "collection" ? 250 : 0,
      requiredProductQty: mode === "collection" ? 1 : 0,
      prizeFeePerPlayerCoins: mode === "collection" ? 100 : 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 6 * min).toISOString(),
      createdAt: new Date(now - 24 * min).toISOString(),
      filledSeats: mode === "collection" ? 5 : 2,
      isHost: false,
      isMember: false,
      hasFriendInLobby: false,
      participantsPreview:
        mode === "collection"
          ? [
              { id: "o1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-theo", username: "Theo", isSelf: false },
              { id: "o2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-rina", username: "Rina", isSelf: false },
              { id: "o3", seatIndex: 2, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-cole", username: "Cole", isSelf: false },
              { id: "o4", seatIndex: 3, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-hana", username: "Hana", isSelf: false },
              { id: "o5", seatIndex: 4, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-dev", username: "Dev", isSelf: false },
            ]
          : [
              { id: "o1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-theo", username: "Theo", isSelf: false },
              { id: "o2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: null, accountId: "u-rina", username: "Rina", isSelf: false },
            ],
    },
    {
      id: "demo-open-2",
      origin: "player",
      hostAccountId: "u-soren",
      hostIsSpectator: false,
      hostUsername: "Soren",
      playMode: mode,
      visibility: "open",
      title: "Emperor 3v3 · Legacy",
      flightLabel: null,
      cardSource: "constructed",
      tournamentStructure: "single_match",
      tableProfileRevisionId: "prof-emperor",
      tableProfileKey: "emperor",
      formatId: "fmt-legacy",
      commanderBracket: null,
      targetSeats: 6,
      minSeats: 6,
      totalRounds: 1,
      currentRound: 0,
      allowAiBots: false,
      allowCustomCards: false,
      shareHostDecks: false,
      planechaseEnabled: false,
      rangeOfInfluence: 1,
      isTwoHeadedGiant: false,
      isRanked: false,
      entryProductUnitCoins: 0,
      requiredProductQty: 0,
      prizeFeePerPlayerCoins: 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 27 * min).toISOString(),
      createdAt: new Date(now - 3 * min).toISOString(),
      filledSeats: 4,
      isHost: false,
      isMember: false,
      hasFriendInLobby: false,
      participantsPreview: [
        { id: "e1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: "team_a", accountId: "u-soren", username: "Soren", isSelf: false },
        { id: "e2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: "team_a", accountId: "u-vera", username: "Vera", isSelf: false },
        { id: "e3", seatIndex: 2, controllerKind: "human", aiTier: null, teamRef: "team_b", accountId: "u-orion", username: "Orion", isSelf: false },
        { id: "e4", seatIndex: 3, controllerKind: "human", aiTier: null, teamRef: "team_b", accountId: "u-lyra", username: "Lyra", isSelf: false },
      ],
    },
    {
      id: "demo-open-3",
      origin: "player",
      hostAccountId: "u-malik",
      hostIsSpectator: false,
      hostUsername: "Malik",
      playMode: mode,
      visibility: "open",
      title: "Archenemy 1v3 · Commander",
      flightLabel: null,
      cardSource: "constructed",
      tournamentStructure: "single_match",
      tableProfileRevisionId: "prof-archenemy",
      tableProfileKey: "archenemy",
      formatId: "fmt-commander",
      commanderBracket: 3,
      targetSeats: 4,
      minSeats: 4,
      totalRounds: 1,
      currentRound: 0,
      allowAiBots: true,
      allowCustomCards: false,
      shareHostDecks: false,
      planechaseEnabled: false,
      rangeOfInfluence: null,
      isTwoHeadedGiant: false,
      isRanked: false,
      entryProductUnitCoins: 0,
      requiredProductQty: 0,
      prizeFeePerPlayerCoins: 0,
      hostExtraFeeCoins: 0,
      systemEntryCoins: 0,
      state: "lobby",
      startsAt: null,
      lobbyExpiresAt: new Date(now + 17 * min).toISOString(),
      createdAt: new Date(now - 13 * min).toISOString(),
      filledSeats: 3,
      isHost: false,
      isMember: false,
      hasFriendInLobby: false,
      participantsPreview: [
        { id: "a1", seatIndex: 0, controllerKind: "human", aiTier: null, teamRef: "archenemy", accountId: "u-malik", username: "Malik", isSelf: false },
        { id: "a2", seatIndex: 1, controllerKind: "human", aiTier: null, teamRef: "allies", accountId: "u-claire", username: "Claire", isSelf: false },
        { id: "a3", seatIndex: 2, controllerKind: "human", aiTier: null, teamRef: "allies", accountId: "u-zane", username: "Zane", isSelf: false },
      ],
    },
  ];

  return { tables, formats, activeLobbyId: "demo-active" };
}

export function UnifiedEventLobbyRoute({
  mode,
}: {
  mode?: EventPlayMode;
}): ReactElement {
  const { eventId } = useParams();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const { state, services } = useAccount();
  const queryClient = useQueryClient();

  const [hostOpen, setHostOpen] = useState(false);
  const [submittingHost, setSubmittingHost] = useState(false);
  const [joiningId, setJoiningId] = useState<string | null>(null);
  const [leavingId, setLeavingId] = useState<string | null>(null);
  const [lobbyBusy, setLobbyBusy] = useState<"start" | "leave" | "cancel" | "bot" | null>(null);

  const modeParam = searchParams.get("mode");
  const activeMode: EventPlayMode =
    mode ?? (modeParam === "open" ? "open" : "collection");
  const isDemo = import.meta.env.DEV && searchParams.get("preview") === "demo";
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;
  const canQueryLive = Boolean(owner && services && !isDemo);

  const formatsQuery = useQuery({
    queryKey: ["table-formats", owner?.accountId ?? "anon"],
    enabled: canQueryLive,
    staleTime: 5 * 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const token = await ownerBearer(services, owner);
      const res = await services.api.formats(token, null, signal);
      if (res.status !== "success") return [];
      return filterFormatsByScope(res.data.items, "constructed").map((f) => ({
        id: f.id,
        name: f.name,
      }));
    },
  });

  const profilesQuery = useQuery({
    queryKey: ["table-profiles", owner?.accountId ?? "anon"],
    enabled: canQueryLive && !eventId,
    staleTime: 5 * 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !owner.accountId) return [];
      const token = await ownerBearer(services, owner);
      const res = await services.api.tableProfiles(token, owner.accountId, signal);
      if (res.status !== "success") return [];
      return res.data.items.map((p): TableProfileOption => ({
        id: p.id,
        key: p.key,
        minSeats: Number(p.minimumSeats) || 2,
        maxSeats: Number(p.seatCapacity) || 2,
      }));
    },
  });

  const activeSessionQuery = useQuery({
    queryKey: ["my-active-session", owner?.accountId ?? "anon"],
    enabled: canQueryLive,
    staleTime: 10_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const token = await ownerBearer(services, owner);
      const res = await services.api.readMyActiveSession(token, signal);
      return res.status === "success" ? res.data : null;
    },
  });

  const tablesListQuery = useQuery({
    queryKey: ["tables-directory", activeMode, owner?.accountId ?? "anon"],
    enabled: canQueryLive && !eventId,
    refetchInterval: 10_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const token = await ownerBearer(services, owner);
      const res = await services.api.listEvents(
        token,
        { playMode: activeMode, state: "lobby", limit: 50 },
        signal,
      );
      if (res.status !== "success") return [];
      return res.data.events.map(parseTableSummary);
    },
  });

  const eventDetailQuery = useQuery({
    queryKey: ["event-detail", eventId ?? "none", owner?.accountId ?? "anon"],
    enabled: canQueryLive && Boolean(eventId),
    refetchInterval: 8_000,
    queryFn: async ({ signal }) => {
      if (!eventId || !owner || !services) return null;
      const token = await ownerBearer(services, owner);
      const res = await services.api.readEventDetail(token, eventId, signal);
      return res.status === "success" ? res.data : null;
    },
  });

  const demoData = useMemo(() => buildDemoTables(activeMode), [activeMode]);

  const formatOptions: FormatOption[] = isDemo
    ? Array.from(demoData.formats.entries()).map(([id, name]) => ({ id, name }))
    : (formatsQuery.data ?? []);

  const formatNameById = useMemo(() => {
    const map = new Map<string, string>();
    for (const fmt of formatOptions) {
      map.set(fmt.id, fmt.name);
    }
    return map;
  }, [formatOptions]);

  function invalidateTables() {
    void queryClient.invalidateQueries({ queryKey: ["tables-directory"] });
    void queryClient.invalidateQueries({ queryKey: ["my-active-session"] });
    if (eventId) {
      void queryClient.invalidateQueries({ queryKey: ["event-detail", eventId] });
    }
  }

  // Focused Table Lobby view (`/events/:eventId`)
  if (eventId) {
    const detail = eventDetailQuery.data;
    const rawEvent = detail?.event as Record<string, unknown> | undefined;
    const parsedTable: TableSummary | null = isDemo
      ? (demoData.tables.find((t) => t.id === eventId) ?? demoData.tables[0] ?? null)
      : rawEvent
        ? parseTableSummary({
            ...rawEvent,
            is_host: owner?.accountId ? rawEvent.host_account_id === owner.accountId : false,
            is_member: true,
          })
        : null;

    const participants: TableParticipantPreview[] = isDemo
      ? (parsedTable?.participantsPreview ?? [])
      : (detail?.participants ?? []).map(parseParticipant);

    const prizeSlots: TablePrizeSlotSummary[] = isDemo
      ? []
      : (detail?.prizeSlots ?? []).map(parsePrizeSlot);

    if (!parsedTable) {
      return (
        <TablesBrowserPage
          mode={activeMode}
          tables={[]}
          formatNameById={formatNameById}
          activeLobbyId={null}
          loading={eventDetailQuery.isLoading}
          joiningId={null}
          leavingId={null}
          onOpenHostDialog={() => navigate(`/${activeMode === "open" ? "open-play" : "collection"}/tables`)}
          onJoinTable={() => undefined}
          onReturnToLobby={() => undefined}
          onLeaveLobby={() => undefined}
        />
      );
    }

    const tablesReturnPath =
      parsedTable.playMode === "open" ? "/open-play/tables" : "/collection/tables";

    return (
      <TableLobbyView
        table={parsedTable}
        participants={participants}
        prizeSlots={prizeSlots}
        formatName={
          parsedTable.formatId ? (formatNameById.get(parsedTable.formatId) ?? null) : null
        }
        busyAction={lobbyBusy}
        onBack={() => navigate(tablesReturnPath)}
        onStart={async () => {
          if (!owner || !services || isDemo) {
            toast.info("Demo lobby cannot start a live match.");
            return;
          }
          setLobbyBusy("start");
          try {
            const token = await ownerBearer(services, owner);
            const res = await services.api.startEventLobby(token, parsedTable.id);
            if (res.status === "success") {
              invalidateTables();
              const nextState = String(res.data.state ?? "");
              if (nextState === "drafting") navigate(`/events/${parsedTable.id}/draft`);
              else if (nextState === "deckbuilding") navigate(`/events/${parsedTable.id}/deckbuild`);
              else navigate(`/events/${parsedTable.id}/hub`);
            } else {
              toast.error(extractFailMessage(res, "Could not start table."));
            }
          } finally {
            setLobbyBusy(null);
          }
        }}
        onAddBot={async () => {
          if (!owner || !services || isDemo) return;
          setLobbyBusy("bot");
          try {
            const token = await ownerBearer(services, owner);
            const res = await services.api.addEventAiBotSeat(token, parsedTable.id, {
              aiTier: "normal",
            });
            if (res.status === "success") {
              toast.success("AI bot added to seat.");
              invalidateTables();
            } else {
              toast.error(extractFailMessage(res, "Could not add AI bot."));
            }
          } finally {
            setLobbyBusy(null);
          }
        }}
        onLeave={async () => {
          if (!owner || !services || isDemo) {
            navigate(tablesReturnPath);
            return;
          }
          setLobbyBusy("leave");
          try {
            const token = await ownerBearer(services, owner);
            const res = await services.api.leaveEventLobby(token, parsedTable.id);
            if (res.status === "success") {
              toast.success("Left table lobby.");
              invalidateTables();
              navigate(tablesReturnPath);
            } else {
              toast.error(extractFailMessage(res, "Could not leave lobby."));
            }
          } finally {
            setLobbyBusy(null);
          }
        }}
        onCancel={async () => {
          if (!owner || !services || isDemo) {
            navigate(tablesReturnPath);
            return;
          }
          setLobbyBusy("cancel");
          try {
            const token = await ownerBearer(services, owner);
            const res = await services.api.cancelEventLobby(token, parsedTable.id);
            if (res.status === "success") {
              toast.success("Lobby canceled.");
              invalidateTables();
              navigate(tablesReturnPath);
            } else {
              toast.error(extractFailMessage(res, "Could not cancel lobby."));
            }
          } finally {
            setLobbyBusy(null);
          }
        }}
      />
    );
  }

  // Tables Browser view (`/open-play/tables` or `/collection/tables`)
  const tables = isDemo ? demoData.tables : (tablesListQuery.data ?? []);
  const activeLobbyId = isDemo
    ? demoData.activeLobbyId
    : (activeSessionQuery.data?.activeSyncEvent?.eventId ??
      tables.find((t) => t.isMember)?.id ??
      null);

  async function handleCreateTable(payload: HostTablePayload) {
    if (!owner || !services || isDemo) {
      toast.info("Sign in to host a live table.");
      setHostOpen(false);
      return;
    }
    setSubmittingHost(true);
    try {
      const token = await ownerBearer(services, owner);
      const res = await services.api.createEventLobby(token, {
        playMode: payload.playMode,
        title: payload.title,
        cardSource: payload.cardSource,
        tournamentStructure: payload.tournamentStructure,
        tableProfileRevisionId: payload.tableProfileRevisionId,
        ...(payload.formatId ? { formatId: payload.formatId } : {}),
        ...(payload.commanderBracket !== undefined
          ? { commanderBracket: payload.commanderBracket }
          : {}),
        ...(payload.limitedOwnership
          ? { limitedOwnership: payload.limitedOwnership }
          : {}),
        ...(payload.packFundingMode
          ? { packFundingMode: payload.packFundingMode }
          : {}),
        ...(payload.packMixLabel ? { packMixLabel: payload.packMixLabel } : {}),
        targetSeats: payload.targetSeats,
        totalRounds: payload.totalRounds,
        visibility: payload.visibility,
        allowAiBots: payload.allowAiBots,
        allowCustomCards: payload.allowCustomCards,
        shareHostDecks: payload.shareHostDecks,
        planechaseEnabled: payload.planechaseEnabled,
        conspiracyEnabled: payload.conspiracyEnabled,
        ...(payload.rangeOfInfluence !== undefined
          ? { rangeOfInfluence: payload.rangeOfInfluence }
          : {}),
        prizeFeePerPlayerCoins: payload.prizeFeePerPlayerCoins,
      });
      if (res.status === "success") {
        setHostOpen(false);
        invalidateTables();
        navigate(`/events/${res.data.eventId}`);
      } else {
        toast.error(extractFailMessage(res, "Could not create table."));
      }
    } finally {
      setSubmittingHost(false);
    }
  }

  async function handleJoinTable(table: TableSummary) {
    if (!owner || !services || isDemo) {
      navigate(`/events/${table.id}${isDemo ? "?preview=demo" : ""}`);
      return;
    }
    setJoiningId(table.id);
    try {
      const token = await ownerBearer(services, owner);
      const res = await services.api.joinEventLobby(token, table.id, {});
      if (res.status === "success") {
        invalidateTables();
        navigate(`/events/${table.id}`);
      } else {
        toast.error(extractFailMessage(res, "Could not join table."));
      }
    } finally {
      setJoiningId(null);
    }
  }

  async function handleLeaveFromBrowser(table: TableSummary) {
    if (!owner || !services || isDemo) return;
    setLeavingId(table.id);
    try {
      const token = await ownerBearer(services, owner);
      const res = table.isHost
        ? await services.api.cancelEventLobby(token, table.id)
        : await services.api.leaveEventLobby(token, table.id);
      if (res.status === "success") {
        toast.success(table.isHost ? "Lobby canceled." : "Left table lobby.");
        invalidateTables();
      } else {
        toast.error(extractFailMessage(res, "Could not update lobby."));
      }
    } finally {
      setLeavingId(null);
    }
  }

  return (
    <>
      <TablesBrowserPage
        mode={activeMode}
        tables={tables}
        formatNameById={formatNameById}
        activeLobbyId={activeLobbyId}
        loading={!isDemo && tablesListQuery.isLoading}
        joiningId={joiningId}
        leavingId={leavingId}
        onOpenHostDialog={() => setHostOpen(true)}
        onJoinTable={handleJoinTable}
        onReturnToLobby={(table) =>
          navigate(`/events/${table.id}${isDemo ? "?preview=demo" : ""}`)
        }
        onLeaveLobby={handleLeaveFromBrowser}
      />

      <HostTableDialog
        open={hostOpen}
        mode={activeMode}
        profiles={
          isDemo
            ? [
                { id: "prof-duel", key: "duel_1v1", minSeats: 2, maxSeats: 2 },
                { id: "prof-cmdr", key: "commander_ffa", minSeats: 4, maxSeats: 4 },
                { id: "prof-ffa", key: "free_for_all", minSeats: 3, maxSeats: 6 },
                { id: "prof-2hg", key: "two_headed_giant", minSeats: 4, maxSeats: 4 },
                { id: "prof-kingdoms", key: "kingdoms", minSeats: 5, maxSeats: 6 },
                { id: "prof-emperor", key: "emperor", minSeats: 6, maxSeats: 6 },
                { id: "prof-archenemy", key: "archenemy", minSeats: 4, maxSeats: 4 },
              ]
            : (profilesQuery.data ?? [])
        }
        formats={formatOptions}
        submitting={submittingHost}
        onClose={() => setHostOpen(false)}
        onSubmit={handleCreateTable}
      />
    </>
  );
}
