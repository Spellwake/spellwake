import { DECK_BOX_MODEL_URL } from "../../lib/deck-box-model";
import { useEffect, useMemo, useRef, useState, type ReactElement } from "react";
import { Navigate, useNavigate, useParams } from "react-router-dom";
import { useQuery } from "@tanstack/react-query";
import { DeckBoxStill, DEFAULT_APPEARANCE } from "@spellwake/deck-box";
import {
  ActionButton,
  ActionMenu,
  CoinAmount,
  ConfirmationDialog,
  Dialog,
  Divider,
  EmptyState,
  SplitStageBackdrop,
  TabBar,
  Tooltip,
  toast,
} from "@spellwake/ui";
import {
  ChevronLeft,
  ChevronRight,
  Lock,
  LogOut,
  MoreVertical,
  Pencil,
  Trophy,
} from "@spellwake/ui/icons";
import type {
  EventTournamentStructure,
  MessageReactionSummary,
} from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { EmblemLoader } from "../../components/shell/EmblemLoader";
import { usePageTitle } from "../../atoms/page-title";
import { eventDetailInterval } from "./lobby-countdown";
import { ownerBearer, useDeckLibrary } from "../../data/account";
import { toArtCropUrl } from "../../data/scryfall-images";
import { OptionalGlobalUtilityCluster } from "../../components/shell/GlobalUtilityCluster";
import { COIN_ICON_SRC } from "../../lib/coin-asset";
import { StageEmpty } from "../../components/StageEmpty";
import {
  ChatAvatarTooltip,
  MessageConversation,
} from "../messages/MessageThread";
import { useMessageReactions } from "../messages/use-message-reactions";
import type { HubStandingRow } from "./event-types";
import { TournamentDeckDialog } from "./TournamentDeckDialog";
import { activeEventPath, matchPath } from "./event-paths";
import { CoinPayoutRowsView, medalForRank } from "./PrizeBreakdown";
import { TableSeatAvatar } from "./TableAvatar";
import {
  cardSourceLabel,
  parseLentDeck,
  parsePrizeSlot,
  computeCoinPayoutRows,
  effectivePrizePoolSeats,
  parseChatMessage,
  parseParticipant,
  parseTableSummary,
  resolveTablePayoutModel,
  totalPrizePoolCoins,
  type CoinPayoutRow,
} from "./tables-types";
import {
  limitedRegistration,
  parseHubDeckCards,
  parseHubPairings,
  parseHubStandings,
  resolveHubRoundProgress,
  type HubPairingRow,
} from "./tournament-hub-data";

import * as d from "./event-dialog.css";
import * as prizeCss from "./prize-breakdown.css";
import * as s from "./tournament-hub.css";
type HubStructure = EventTournamentStructure;
type HubRoundState =
  "paired" | "bye" | "round_done" | "eliminated" | "waiting" | "complete";

type ChatItem = {
  id: string;
  sender: string;
  accountId: string | null;
  isMine: boolean;
  createdAt: string;
  body: string;
  reactions?: readonly MessageReactionSummary[] | undefined;
};

const STRUCTURE_LABELS: Record<HubStructure, string> = {
  single_match: "Single Match",
  swiss: "Swiss",
  single_elimination: "Single Elimination",
  round_robin: "Round Robin",
  multiplayer_pods: "Commander Pods",
};

function formatRecord(wins: number, losses: number, draws: number): string {
  return draws > 0 ? `${wins}–${losses}–${draws}` : `${wins}–${losses}`;
}

function standingScore(row: HubStandingRow | undefined, pods: boolean) {
  if (pods) return row?.matchPoints != null ? `${row.matchPoints} pts` : "—";
  return row?.wins != null && row.losses != null
    ? formatRecord(row.wins, row.losses, row.draws ?? 0)
    : "—";
}

function roundTitle(
  state: HubRoundState | null,
  table: HubPairingRow | null,
  standing: HubStandingRow | null,
) {
  if (standing?.dropped) return "Dropped";
  switch (state) {
    case "complete":
      if (standing?.rank === 1) return "First place";
      return standing?.rank ? `Finished #${standing.rank}` : "Final standings";
    case "eliminated":
      return "Eliminated";
    case "bye":
      return "Bye";
    case "round_done":
      if (table?.isDraw) return "Draw";
      if (table?.winnerIndex == null) return "Match complete";
      return table.players[table.winnerIndex]?.isSelf ? "Victory" : "Defeat";
    case "paired":
      return `${table?.isPod ? "Pod" : "Table"} ${table?.tableNumber}`;
    default:
      return standing ? "Waiting for pairings" : "Tournament in progress";
  }
}

export function TournamentHubPage(): ReactElement {
  const navigate = useNavigate();
  const { eventId } = useParams();
  const { state: accountState, services } = useAccount();
  const session =
    accountState.status === "ready" &&
    accountState.session.state !== "needs_registration"
      ? accountState.session
      : null;

  const eventDetailQuery = useQuery({
    queryKey: ["event-detail", eventId, session?.accountId ?? "anon"],
    enabled: Boolean(eventId && services && session),
    queryFn: async ({ signal }) => {
      if (!services || !session || !eventId) return null;
      const bearer = await ownerBearer(services, session);
      const res = await services.api.readEventDetail(bearer, eventId, signal);
      if (res.status !== "success")
        throw new Error("Could not load tournament.");
      return res.data;
    },
    refetchInterval: ({ state }) => eventDetailInterval(state, state.data?.event),
  });

  const rawLiveEvent = (eventDetailQuery.data?.event ?? null) as Record<
    string,
    unknown
  > | null;
  const liveTable = useMemo(
    () => (rawLiveEvent ? parseTableSummary(rawLiveEvent) : null),
    [rawLiveEvent],
  );
  usePageTitle(liveTable?.title.trim() || null);
  const liveEventState =
    typeof rawLiveEvent?.state === "string" ? rawLiveEvent.state : null;
  const livePlayMode = liveTable?.playMode === "open" ? "open" : "collection";
  const tablesReturnPath =
    livePlayMode === "open" ? "/open-play/tables" : "/collection/tables";

  const [dropped, setDropped] = useState(false);
  const [confirmDropOpen, setConfirmDropOpen] = useState(false);
  const [isDropping, setIsDropping] = useState(false);

  const [board, setBoard] = useState<"standings" | "chat" | "tables">(
    "standings",
  );
  const [dialog, setDialog] = useState<"deck" | "prizes" | null>(null);
  const deckLibrary = useDeckLibrary();
  // Event Chat state
  const [chatDraft, setChatDraft] = useState("");
  const [isSendingChat, setIsSendingChat] = useState(false);
  const chatScrollRef = useRef<HTMLDivElement>(null);

  const structure: HubStructure | null = liveTable?.tournamentStructure ?? null;

  const isCommanderPods = structure === "multiplayer_pods";
  const isSingleElim = structure === "single_elimination";
  const currentRound: number | null =
    typeof rawLiveEvent?.current_round === "number" &&
    rawLiveEvent.current_round > 0
      ? rawLiveEvent.current_round
      : null;
  const totalRounds: number | null =
    typeof rawLiveEvent?.total_rounds === "number" &&
    rawLiveEvent.total_rounds > 0
      ? rawLiveEvent.total_rounds
      : null;
  const [selectedRound, setSelectedRound] = useState<number>(
    () => currentRound ?? 1,
  );
  const lastSyncedRoundRef = useRef<number | null>(currentRound);
  useEffect(() => {
    if (currentRound !== null && currentRound !== lastSyncedRoundRef.current) {
      lastSyncedRoundRef.current = currentRound;
      setSelectedRound(currentRound);
    }
  }, [currentRound]);

  const rawParticipants = useMemo(
    () =>
      Array.isArray(eventDetailQuery.data?.participants)
        ? (eventDetailQuery.data.participants as Record<string, unknown>[])
        : [],
    [eventDetailQuery.data?.participants],
  );
  const rawPairings = useMemo(
    () =>
      Array.isArray(eventDetailQuery.data?.pairings)
        ? (eventDetailQuery.data.pairings as Record<string, unknown>[])
        : [],
    [eventDetailQuery.data?.pairings],
  );
  const rawPodSeats = useMemo(
    () =>
      Array.isArray(eventDetailQuery.data?.podSeats)
        ? (eventDetailQuery.data.podSeats as Record<string, unknown>[])
        : [],
    [eventDetailQuery.data?.podSeats],
  );
  const rawMyDeck = useMemo(
    () =>
      Array.isArray(eventDetailQuery.data?.myDeck)
        ? (eventDetailQuery.data.myDeck as Record<string, unknown>[])
        : [],
    [eventDetailQuery.data?.myDeck],
  );

  const standings: readonly HubStandingRow[] = useMemo(
    () =>
      parseHubStandings(rawParticipants, session?.accountId ?? null, dropped),
    [dropped, rawParticipants, session?.accountId],
  );

  const allPairings: readonly HubPairingRow[] = useMemo(
    () =>
      parseHubPairings({
        rawParticipants,
        rawPairings,
        rawPodSeats,
        isCommanderPods,
        selfAccountId: session?.accountId ?? null,
      }),
    [
      isCommanderPods,
      rawPairings,
      rawParticipants,
      rawPodSeats,
      session?.accountId,
    ],
  );

  const roundProgress = useMemo(
    () => resolveHubRoundProgress(allPairings, currentRound),
    [allPairings, currentRound],
  );
  const myCurrentPairing = roundProgress.myCurrentPairing;

  const selfStanding = standings.find((row) => row.isSelf) ?? null;
  const effectiveDropped = dropped || Boolean(selfStanding?.dropped);

  const roundState: HubRoundState | null = useMemo(() => {
    if (liveEventState === "completed") return "complete";
    if (liveEventState !== "running") return null;
    if (myCurrentPairing) {
      if (myCurrentPairing.isBye) return "bye";
      if (myCurrentPairing.state === "completed") {
        if (
          isSingleElim &&
          myCurrentPairing.winnerIndex != null &&
          !myCurrentPairing.players[myCurrentPairing.winnerIndex]?.isSelf
        )
          return "eliminated";
        return "round_done";
      }
      if (myCurrentPairing.state === "canceled") return "waiting";
      return "paired";
    }
    if (
      isSingleElim &&
      currentRound !== null &&
      currentRound > 1 &&
      roundProgress.totalCount > 0 &&
      selfStanding
    ) {
      return "eliminated";
    }
    return "waiting";
  }, [
    currentRound,
    isSingleElim,
    liveEventState,
    myCurrentPairing,
    roundProgress.totalCount,
    selfStanding,
  ]);

  const roundNumbers = useMemo(() => {
    const set = new Set<number>();
    for (const p of allPairings) set.add(p.round);
    if (currentRound !== null && set.size > 0) set.add(currentRound);
    return Array.from(set).sort((a, b) => a - b);
  }, [allPairings, currentRound]);

  const activeFilterRound = roundNumbers.includes(selectedRound)
    ? selectedRound
    : (currentRound ?? roundNumbers[roundNumbers.length - 1] ?? 1);

  const pairings = useMemo(
    () => allPairings.filter((p) => p.round === activeFilterRound),
    [activeFilterRound, allPairings],
  );

  const eventTitle = liveTable?.title?.trim() || "";

  const canLeaveEvent =
    effectiveDropped ||
    roundState === "complete" ||
    roundState === "eliminated" ||
    (!!liveTable && !selfStanding);

  const registration = limitedRegistration(rawLiveEvent);
  const canEdit =
    !canLeaveEvent &&
    !!registration?.editMinimum &&
    (roundState === "round_done" || roundState === "bye");

  useEffect(() => {
    if (!eventId || !liveEventState) return;
    if (liveEventState === "canceled" || liveEventState === "cancelled") {
      toast("Event was cancelled");
      void navigate(tablesReturnPath, { replace: true });
      return;
    }
    if (liveEventState === "drafting") {
      void navigate(`/events/${eventId}/draft`, { replace: true });
    } else if (liveEventState === "deckbuilding") {
      void navigate(`/events/${eventId}/deckbuild`, { replace: true });
    }
  }, [eventId, liveEventState, navigate, tablesReturnPath]);

  // Warn before closing/reloading the browser tab while seated in an active live event.
  useEffect(() => {
    if (canLeaveEvent) return;
    const warn = (event: BeforeUnloadEvent): void => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [canLeaveEvent]);

  const prizeRows: readonly CoinPayoutRow[] = useMemo(() => {
    if (!liveTable) return [];
    const poolCoins = totalPrizePoolCoins(liveTable);
    if (poolCoins <= 0) return [];
    return computeCoinPayoutRows({
      prizePoolCoins: poolCoins,
      targetSeats: effectivePrizePoolSeats(liveTable),
      payoutModel: resolveTablePayoutModel(liveTable),
      groupTiedRanks: true,
    });
  }, [liveTable]);

  const chatMessages: readonly ChatItem[] = useMemo(() => {
    const raw = Array.isArray(eventDetailQuery.data?.messages)
      ? (eventDetailQuery.data.messages as Record<string, unknown>[])
      : [];
    const senderNames = new Map<string, string>();
    if (liveTable?.hostAccountId && liveTable.hostUsername) {
      senderNames.set(liveTable.hostAccountId, liveTable.hostUsername);
    }
    const rawParticipants = Array.isArray(eventDetailQuery.data?.participants)
      ? (eventDetailQuery.data.participants as Record<string, unknown>[])
      : [];
    for (const rawPart of rawParticipants) {
      const p = parseParticipant(rawPart);
      if (p.accountId && p.username) senderNames.set(p.accountId, p.username);
    }
    return raw.map((m) => {
      const parsed = parseChatMessage(m);
      const sender =
        (parsed.senderAccountId
          ? senderNames.get(parsed.senderAccountId)
          : null) ??
        (typeof m.sender_username === "string" ? m.sender_username : null) ??
        "";
      return {
        id: parsed.id,
        sender,
        accountId: parsed.senderAccountId,
        isMine: Boolean(
          session?.accountId && parsed.senderAccountId === session.accountId,
        ),
        createdAt: parsed.createdAt,
        body: parsed.body,
        reactions: parsed.reactions,
      };
    });
  }, [
    eventDetailQuery.data?.messages,
    eventDetailQuery.data?.participants,
    liveTable?.hostAccountId,
    liveTable?.hostUsername,
    session?.accountId,
  ]);

  const reactionsController = useMessageReactions("event", {
    contextKey: eventId ?? null,
    onReconciled: () => {
      void eventDetailQuery.refetch();
    },
  });
  const serverReactionsById = useMemo(
    () => new Map(chatMessages.map((m) => [m.id, m.reactions])),
    [chatMessages],
  );

  useEffect(() => {
    if (board !== "chat") return;
    const el = chatScrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [chatMessages.length, board]);

  const parsedMyDeck = useMemo(() => parseHubDeckCards(rawMyDeck), [rawMyDeck]);

  const handleConfirmDrop = async (): Promise<void> => {
    if (!eventId || !services || !session) {
      toast.error("Couldn't drop from event.");
      return;
    }
    setIsDropping(true);
    try {
      const bearer = await ownerBearer(services, session);
      const res = await services.api.dropFromEvent(bearer, eventId);
      if (res.status !== "success") {
        toast.error("Couldn't drop from event.");
        return;
      }
      setDropped(true);
      setConfirmDropOpen(false);
      toast.success("Dropped from event");
    } catch {
      toast.error("Couldn’t confirm drop.");
    } finally {
      setIsDropping(false);
    }
  };

  const handleSendChat = async (): Promise<void> => {
    const trimmed = chatDraft.trim();
    if (!trimmed || isSendingChat) return;
    if (!eventId || !services || !session) {
      toast.error("Couldn't send message.");
      return;
    }
    setIsSendingChat(true);
    try {
      const bearer = await ownerBearer(services, session);
      const res = await services.api.sendEventChatMessage(
        bearer,
        eventId,
        trimmed,
      );
      if (res.status !== "success") {
        toast.error("Couldn't send message.");
        return;
      }
      await eventDetailQuery.refetch();
      setChatDraft("");
    } catch {
      toast.error("Couldn’t send message.");
    } finally {
      setIsSendingChat(false);
    }
  };

  const revision = rawParticipants
    .map(parseParticipant)
    .find((p) => p.id === selfStanding?.participantId)?.deckRevisionId;
  const deck = revision
    ? deckLibrary.data?.pages
        .flatMap((page) => page.items)
        .find((d) => d.currentRevisionId === revision)
    : null;
  const appearance = useMemo(
    () => ({
      ...DEFAULT_APPEARANCE,
      colors: deck?.colorIdentity ?? [],
      faceArt:
        deck?.faceCard?.kind === "official"
          ? toArtCropUrl(deck.faceCard.artUrl)
          : (parsedMyDeck.main.find((card) => card.color !== "L" && card.artUrl)
              ?.artUrl ?? null),
    }),
    [deck, parsedMyDeck.main],
  );

  // Old bookmarks and in-flight rejoin links may still point at the hub.
  if (eventId && liveEventState === "running" && structure === "single_match") {
    const spectator = Boolean(
      liveTable?.hostIsSpectator &&
      session?.accountId &&
      liveTable.hostAccountId === session.accountId,
    );
    const target = liveTable?.activeMatchId
      ? matchPath(liveTable.activeMatchId, spectator)
      : activeEventPath({
          eventId,
          state: liveEventState,
          tournamentStructure: structure,
        });
    return <Navigate to={target} replace />;
  }

  if (!liveTable) {
    return (
      <StageEmpty>
        {eventDetailQuery.isError ? (
          <EmptyState
            illustration="tables"
            title="Couldn’t load tournament"
            action={
              <div style={{ display: "flex", gap: "10px", justifyContent: "center" }}>
                <ActionButton
                  treatment="compact-form"
                  onClick={() => void navigate(tablesReturnPath)}
                >
                  Back to tables
                </ActionButton>
                <ActionButton
                  treatment="compact-form"
                  emphasis="primary"
                  onClick={() => void eventDetailQuery.refetch()}
                >
                  Retry
                </ActionButton>
              </div>
            }
          />
        ) : (
          <EmblemLoader label="Loading tournament" />
        )}
      </StageEmpty>
    );
  }

  const loan = eventDetailQuery.data?.lentDecks
    .map(parseLentDeck)
    .find((p) => p.deckRevisionId === revision);
  const deckTitle =
    registration?.name || deck?.name || loan?.deckName || "Registered deck";
  const format =
    liveTable.cardSource === "constructed"
      ? (liveTable.cardPoolName ?? deck?.format.name ?? "Constructed")
      : cardSourceLabel(liveTable.cardSource);
  const prizes = (eventDetailQuery.data?.prizeSlots ?? []).map((slot) => ({
    ...parsePrizeSlot(slot),
    won:
      !!selfStanding &&
      "awarded_participant_id" in slot &&
      slot.awarded_participant_id === selfStanding.participantId,
  }));
  const awarded = prizes
    .filter((p) => p.won && p.assetKind === "coin")
    .reduce((sum, p) => sum + p.quantity, 0);
  const remaining = roundProgress.totalCount - roundProgress.completedCount;
  const unit = isCommanderPods ? "pod" : "table";
  const result = roundState === "round_done" || roundState === "eliminated";
  const finished = roundState === "complete";
  const table = myCurrentPairing;
  const showSeats = table && !effectiveDropped && !finished && !table.isBye;
  const roundLabel = currentRound
    ? `Round ${currentRound}${totalRounds ? " of " + totalRounds : ""}`
    : "Tournament";
  const title = roundTitle(roundState, table, selfStanding);
  const waiting =
    currentRound && totalRounds && currentRound < totalRounds
      ? `Waiting for Round ${currentRound + 1}`
      : "Waiting for final results";
  const roundIndex = roundNumbers.indexOf(activeFilterRound);
  const showTiebreak =
    !isCommanderPods &&
    !isSingleElim &&
    standings.some((r) => r.omwPct != null);
  const showTables =
    board === "tables" || (isSingleElim && !finished && board === "standings");
  const join = () => {
    if (!table?.matchId) return;
    if (table.state === "canceled" || table.state === "completed") {
      toast.error("This round has already advanced — refreshing pairings.");
      void eventDetailQuery.refetch();
      return;
    }
    void navigate(
      matchPath(table.matchId, false, table.gameId, null, eventId ?? null),
    );
  };
  return (
    <section className={s.page} aria-label="Tournament hub">
      <header className={s.header}>
        <img
          className={s.mark}
          src={`${import.meta.env.BASE_URL}logo.svg`}
          alt="Spellwake"
        />
        <Divider orientation="vertical" className={s.markDivider} />
        <div className={s.identity}>
          <h1 className={s.title}>{eventTitle}</h1>
          <div className={s.subtitle}>
            {[
              format,
              STRUCTURE_LABELS[liveTable.tournamentStructure],
              standings.length ? `${standings.length} players` : null,
            ]
              .filter(Boolean)
              .join(" · ")}
          </div>
        </div>
        {!canLeaveEvent && (
          <ActionMenu
            label="Event actions"
            commands={[
              {
                id: "drop",
                label: "Drop Event",
                leading: <LogOut />,
                danger: true,
              },
            ]}
            onCommand={() => setConfirmDropOpen(true)}
            trigger={
              <button className={s.tool} aria-label="Event actions">
                <MoreVertical />
              </button>
            }
          />
        )}
        <OptionalGlobalUtilityCluster />
      </header>
      <div className={s.layout}>
        <section className={s.arena} aria-label="Current round">
          <SplitStageBackdrop artUrl={appearance.faceArt} />
          <span className={s.arenaGlow} aria-hidden="true" />
          <div className={s.stage}>
            <h2 className={s.headline} aria-live="polite">
              {title}
            </h2>
            <div className={s.round}>
              {finished ? "Event complete" : roundLabel}
            </div>
            {showSeats ? (
              <div className={isCommanderPods ? s.pod : s.duel}>
                {table.players.map((pl, i) => (
                  <div key={pl.participantId} className={s.seat}>
                    <TableSeatAvatar
                      accountId={pl.accountId}
                      isBot={pl.isBot}
                      aiTier={pl.aiTier}
                      diameter={isCommanderPods ? 128 : 202}
                      interactive3D="preview"
                    />
                    <span className={s.name} title={pl.name}>
                      {pl.name}
                    </span>
                    <span className={s.record}>
                      {pl.isSelf && <span className={s.you}>You · </span>}
                      {standingScore(
                        standings.find(
                          (r) => r.participantId === pl.participantId,
                        ),
                        isCommanderPods,
                      )}
                    </span>
                    {!isCommanderPods && i === 0 && (
                      <span className={s.vs}>
                        {result
                          ? `${table.aGameWins}–${table.bGameWins}`
                          : "vs"}
                      </span>
                    )}
                  </div>
                ))}
              </div>
            ) : (
              selfStanding && (
                <div className={s.seat}>
                  <TableSeatAvatar
                    accountId={selfStanding.accountId}
                    isBot={false}
                    diameter={186}
                    interactive3D="preview"
                  />
                  <span className={s.name}>{selfStanding.playerName}</span>
                  <span className={s.record}>
                    {standingScore(selfStanding, isCommanderPods)}
                  </span>
                  {awarded > 0 && (
                    <CoinAmount amount={awarded} iconSrc={COIN_ICON_SRC} />
                  )}
                </div>
              )
            )}
            <div className={s.action} aria-live="polite">
              {canLeaveEvent ? (
                <ActionButton
                  treatment="form"
                  emphasis="primary"
                  className={s.join}
                  onClick={() => void navigate(tablesReturnPath)}
                >
                  Return to Tables
                </ActionButton>
              ) : roundState === "paired" ? (
                <ActionButton
                  treatment="form"
                  emphasis="primary"
                  className={s.join}
                  pending={!table?.matchId}
                  disabled={!table?.matchId}
                  onClick={join}
                >
                  {table?.matchId ? "Join Match" : "Preparing match…"}
                </ActionButton>
              ) : (
                (roundState === "bye" || result) && <span>{waiting}</span>
              )}
            </div>
          </div>
          <div className={s.tools}>
            {selfStanding && (
              <button
                type="button"
                className={s.tool}
                onClick={() => setDialog("deck")}
                aria-label={`View deck, ${deckTitle}`}
              >
                <DeckBoxStill
                  className={s.box}
                  appearance={appearance}
                  modelUrl={DECK_BOX_MODEL_URL}
                  artworkUrl={import.meta.env.BASE_URL}
                />
                <span className={s.deckLabel}>
                  <span className={s.deckName}>{deckTitle}</span>
                  <span className={s.view}>
                    {!canEdit && <Lock size={15} />} View deck
                  </span>
                </span>
              </button>
            )}
            {canEdit && eventId && (
              <button
                className={s.tool}
                onClick={() =>
                  void navigate(`/events/${eventId}/deckbuild?betweenRounds=1`)
                }
              >
                <Pencil size={18} /> Edit Deck
              </button>
            )}
            <button className={s.tool} onClick={() => setDialog("prizes")}>
              <Trophy size={19} /> Prizes
            </button>
          </div>
        </section>
        <section className={s.board} aria-label="Tournament board">
          {board !== "tables" && (
            <TabBar
              className={s.tabs}
              label="Event panels"
              layout="stretch"
              layoutId="tournament-board"
              value={board}
              onValueChange={(tab) =>
                setBoard(tab === "chat" ? "chat" : "standings")
              }
              tabs={[
                {
                  value: "standings",
                  label: isSingleElim && !finished ? "Bracket" : "Standings",
                },
                { value: "chat", label: "Event chat" },
              ]}
            />
          )}
          {board === "chat" ? (
            <MessageConversation
              scrollRef={chatScrollRef}
              ariaLabel="Event chat"
              currentUsername={reactionsController.currentUsername}
              onToggleReaction={
                reactionsController.canReact
                  ? (messageId, emoji) => {
                      void reactionsController.toggleReaction(
                        messageId,
                        emoji,
                        serverReactionsById.get(messageId),
                      );
                    }
                  : undefined
              }
              messages={chatMessages.map((msg) => ({
                id: msg.id,
                body: msg.body,
                createdAt: msg.createdAt,
                senderKey: msg.accountId ?? msg.sender,
                senderName: msg.sender,
                isMine: msg.isMine,
                reactions: reactionsController.resolveReactions(
                  msg.id,
                  msg.reactions,
                ),
              }))}
              empty={
                <StageEmpty>
                  <EmptyState size="compact" title="No messages yet" />
                </StageEmpty>
              }
              renderAvatar={(msg) => (
                <ChatAvatarTooltip label={msg.senderName || "Player"}>
                  <TableSeatAvatar
                    accountId={
                      chatMessages.find((m) => m.id === msg.id)?.accountId ??
                      null
                    }
                    isBot={false}
                    diameter={30}
                  />
                </ChatAvatarTooltip>
              )}
              composer={{
                label: "Message the event",
                placeholder: "Message the event…",
                value: chatDraft,
                maxLength: 500,
                canSubmit: chatDraft.trim().length > 0,
                isSending: isSendingChat,
                onChange: setChatDraft,
                onSend: () => void handleSendChat(),
              }}
            />
          ) : showTables ? (
            <>
              <div className={s.roundNav}>
                {board === "tables" && (
                  <button
                    className={s.tool}
                    onClick={() => setBoard("standings")}
                  >
                    <ChevronLeft size={18} /> Standings
                  </button>
                )}
                {roundNumbers.length > 0 && (
                  <div className={s.steps}>
                    <button
                      className={s.tool}
                      aria-label="Previous round"
                      disabled={roundIndex <= 0}
                      onClick={() =>
                        setSelectedRound(roundNumbers[roundIndex - 1]!)
                      }
                    >
                      <ChevronLeft />
                    </button>
                    {isSingleElim && totalRounds === activeFilterRound
                      ? "Finals"
                      : isSingleElim && totalRounds === activeFilterRound + 1
                        ? "Semifinals"
                        : `Round ${activeFilterRound}`}
                    <button
                      className={s.tool}
                      aria-label="Next round"
                      disabled={roundIndex >= roundNumbers.length - 1}
                      onClick={() =>
                        setSelectedRound(roundNumbers[roundIndex + 1]!)
                      }
                    >
                      <ChevronRight />
                    </button>
                  </div>
                )}
              </div>
              {pairings.length > 0 && (
                <div className={s.pairColumns}>
                  <span>{isCommanderPods ? "Pod" : "Table"}</span>
                  <span>Players</span>
                  <span>Status</span>
                </div>
              )}
              <div className={s.rows} key={activeFilterRound}>
                {!pairings.length && (
                  <StageEmpty>
                    <EmptyState title="Waiting for pairings" size="compact" />
                  </StageEmpty>
                )}
                {pairings.map((p) => (
                  <div
                    key={p.id}
                    className={s.pairing}
                    data-self={p.isSelf}
                    data-pod={p.isPod}
                  >
                    <span className={s.tableNumber}>{p.tableNumber}</span>
                    <div className={s.seats}>
                      {p.players.map((player, idx) => (
                        <div
                          key={player.participantId}
                          className={s.person}
                          data-winner={p.winnerIndex === idx}
                        >
                          <TableSeatAvatar
                            accountId={player.accountId}
                            isBot={player.isBot}
                            aiTier={player.aiTier}
                            diameter={36}
                          />
                          <span className={s.player} title={player.name}>
                            {player.name}
                          </span>
                        </div>
                      ))}
                    </div>
                    <div
                      className={s.pairStatus}
                      data-playing={p.state === "active" && !p.isBye}
                    >
                      {p.state === "completed" && !p.isPod && !p.isBye ? (
                        <>
                          <span className={s.quiet}>
                            {p.isDraw ? "Draw" : "Final"}
                          </span>
                          <span className={s.score}>
                            {p.aGameWins}–{p.bGameWins}
                          </span>
                        </>
                      ) : (
                        p.status
                      )}
                    </div>
                  </div>
                ))}
              </div>
            </>
          ) : (
            <>
              <div className={s.columns} data-ties={showTiebreak}>
                <span>#</span>
                <span>Player</span>
                <span>{isCommanderPods ? "Points" : "Record"}</span>
                {showTiebreak && (
                  <Tooltip
                    className={s.tiebreak}
                    text="Opponents’ match win percentage"
                  >
                    OMW%
                  </Tooltip>
                )}
              </div>
              <div className={s.rows}>
                {!standings.length && (
                  <StageEmpty>
                    <EmptyState title="No standings yet" size="compact" />
                  </StageEmpty>
                )}
                {standings.map((row) => (
                  <div
                    key={row.participantId}
                    className={s.standing}
                    data-ties={showTiebreak}
                    data-self={row.isSelf}
                  >
                    <span>{row.rank ?? "—"}</span>
                    <div className={s.person}>
                      <TableSeatAvatar
                        accountId={row.accountId}
                        isBot={!!row.isBot}
                        aiTier={row.aiTier ?? null}
                        diameter={46}
                      />
                      <span className={s.player} title={row.playerName}>
                        {row.playerName}
                      </span>
                      {row.dropped && <span className={s.quiet}>Dropped</span>}
                    </div>
                    <span>{standingScore(row, isCommanderPods)}</span>
                    {showTiebreak && (
                      <span className={s.quiet}>
                        {row.omwPct != null
                          ? `${Math.round(row.omwPct)}%`
                          : "—"}
                      </span>
                    )}
                  </div>
                ))}
              </div>
              <div className={s.footer}>
                <span>
                  {finished
                    ? "Event complete"
                    : result || roundState === "bye"
                      ? `${remaining} ${unit}${remaining === 1 ? "" : "s"} remaining`
                      : `Round ${currentRound ?? 1} · ${roundProgress.totalCount} ${unit}${roundProgress.totalCount === 1 ? "" : "s"}`}
                </span>
                <button
                  className={s.tool}
                  onClick={() => {
                    setSelectedRound(currentRound ?? roundNumbers.at(-1) ?? 1);
                    setBoard("tables");
                  }}
                >
                  View {unit}s <ChevronRight size={17} />
                </button>
              </div>
            </>
          )}
        </section>
      </div>
      {dialog === "deck" && (
        <TournamentDeckDialog
          title={deckTitle}
          main={parsedMyDeck.main}
          sideboard={parsedMyDeck.sideboard}
          onClose={() => setDialog(null)}
        />
      )}
      <Dialog
        open={dialog === "prizes"}
        title="Prizes"
        className={`${d.shell} ${s.prizeDialog}`}
        size="compact"
        onClose={() => setDialog(null)}
      >
        {prizes.length ? (
          <div className={s.prizeRows}>
            {prizes.map((p) => (
              <div key={p.id} className={prizeCss.prizeRow}>
                <span
                  className={prizeCss.prizeBadge}
                  data-medal={medalForRank(p.targetRank)}
                >
                  #{p.targetRank}
                </span>
                <span className={s.prize}>
                  {p.assetKind === "coin" ? (
                    <CoinAmount amount={p.quantity} iconSrc={COIN_ICON_SRC} />
                  ) : (
                    `${p.quantity} × ${p.label}`
                  )}
                </span>
              </div>
            ))}
          </div>
        ) : prizeRows.length ? (
          <div className={s.prizeRows}>
            <CoinPayoutRowsView rows={prizeRows} showCoins />
          </div>
        ) : (
          <EmptyState size="compact" title="No prizes" />
        )}
      </Dialog>
      <ConfirmationDialog
        open={confirmDropOpen}
        appearance="lobby"
        tone="danger"
        title="Drop event?"
        description="Dropping forfeits all remaining rounds and releases your seat commitment. You will not be able to rejoin this event."
        confirmLabel="Drop Event"
        cancelLabel="Stay in Event"
        onConfirm={() => {
          if (!isDropping) void handleConfirmDrop();
        }}
        onCancel={() => {
          if (!isDropping) setConfirmDropOpen(false);
        }}
      />
    </section>
  );
}
