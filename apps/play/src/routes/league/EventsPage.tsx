import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Calendar, Eye, Layers, ShieldCheck, Trophy } from "lucide-react";
import type {
  AccountTrophy,
  CollectionCalendarOccurrence,
} from "@spellwake/application-contracts";
import {
  ActionButton,
  Dialog,
  EmptyState,
  FeedbackMessages,
  LoadingShape,
  LoadingState,
  PanelTabs,
  SelectMenu,
} from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer, useDeckLibrary } from "../../data/account";
import { refreshEconomyQueries } from "../../data/economy-cache";
import {
  buildUpcomingCollectionCalendar,
  formatEventEntrySummary,
  type CollectionCalendarEvent,
} from "../../league/event-calendar";
import {
  describeEventEntry,
  type LimitedEventTier,
} from "../../league/swiss-standings";
import { TitleTrail } from "../market/PredictionParts";
import * as league from "./league.css";
import * as s from "./events.css";

type DisplayEvent = {
  id: string;
  title: string;
  eventKind: string;
  formatKey: string;
  setCode: string | null;
  startsAt: string;
  state: string;
  limitedEventId: string | null;
  swissTournamentId: string | null;
  entryCoins: number;
  burnCoins: number;
  requiredProductKind: string | null;
  requiredProductQty: number;
  entrySummary: string;
};

type OnDemandQueueSpec = {
  tier: LimitedEventTier;
  title: string;
  cadence: string;
  structure: string;
  payoutNote: string;
};

const ON_DEMAND_LIMITED_QUEUES: readonly OnDemandQueueSpec[] = [
  {
    tier: "new_player_phantom_draft",
    title: "New Player Phantom Draft",
    cadence: "24/7 On-Demand · 8-Player Pod",
    structure: "3 rounds Swiss · Phantom cards · Open immediately",
    payoutNote: "0–3 refunds 250 coins · Top-heavy coin prizes from 85% pool",
  },
  {
    tier: "collection_phantom_draft",
    title: "Phantom Draft",
    cadence: "24/7 On-Demand · 8-Player Pod",
    structure: "3 rounds Swiss · Blinded registration & draft seats",
    payoutNote: "85% coin prize pool · 15% sink burn (225 coins)",
  },
  {
    tier: "collection_phantom_sealed",
    title: "Phantom Sealed League",
    cadence: "24/7 On-Demand · 6-Pack Sealed",
    structure: "5 matches · Play at your own pace · Phantom pool",
    payoutNote: "85% coin prize pool · 15% sink burn (300 coins)",
  },
  {
    tier: "collection_keeper_draft",
    title: "Keeper Draft",
    cadence: "24/7 On-Demand · 8-Player Pod",
    structure: "3 rounds Swiss · Keep every card you draft",
    payoutNote: "400 coins/player into prize pool · 200 coin burn",
  },
  {
    tier: "collection_keeper_sealed",
    title: "Keeper Sealed",
    cadence: "24/7 On-Demand · 6-Pack Sealed",
    structure: "5 matches · Keep every card you open",
    payoutNote: "400 coins/player into prize pool · 200 coin burn",
  },
];

function defaultEntryForKind(kind: string): {
  entryCoins: number;
  burnCoins: number;
  requiredProductKind: string | null;
  requiredProductQty: number;
} {
  switch (kind) {
    case "spotlight_flashback_draft":
      return {
        entryCoins: 600,
        burnCoins: 200,
        requiredProductKind: "draft_booster",
        requiredProductQty: 3,
      };
    case "friday_night_draft":
    case "quarterly_prerelease_draft":
      return {
        entryCoins: 600,
        burnCoins: 200,
        requiredProductKind: "play_booster",
        requiredProductQty: 3,
      };
    case "sealed_challenge":
      return {
        entryCoins: 600,
        burnCoins: 200,
        requiredProductKind: "play_booster",
        requiredProductQty: 6,
      };
    case "quarterly_prerelease_sealed":
    case "quarterly_prerelease_two_headed_giant":
      return {
        entryCoins: 600,
        burnCoins: 200,
        requiredProductKind: "prerelease_pack",
        requiredProductQty: 1,
      };
    case "phantom_preview_constructed":
      return {
        entryCoins: 400,
        burnCoins: 100,
        requiredProductKind: null,
        requiredProductQty: 0,
      };
    case "weekly_swiss":
    case "weekend_major_swiss":
    case "commander_bracket_showcase":
    default:
      return {
        entryCoins: 500,
        burnCoins: 75,
        requiredProductKind: null,
        requiredProductQty: 0,
      };
  }
}

function summarizeEntry(entry: {
  entryCoins: number;
  requiredProductKind: string | null;
  requiredProductQty: number;
}): string {
  return formatEventEntrySummary(entry as CollectionCalendarEvent);
}

type ActiveHold = {
  kind: "limited_enrollment" | "swiss_registration";
  targetId: string;
  eventId: string;
};

const PREVIEW_TROPHIES: readonly AccountTrophy[] = [
  {
    id: "00000000-0000-4000-8000-000000000901",
    eventKind: "limited_pod",
    sourceEventId: "00000000-0000-4000-8000-000000000801",
    formatKey: "draft",
    title: "Foundations Friday Night Draft",
    recordLabel: "3-0",
    awardedAt: "2026-11-21T23:30:00Z",
  },
  {
    id: "00000000-0000-4000-8000-000000000902",
    eventKind: "weekly_swiss",
    sourceEventId: "00000000-0000-4000-8000-000000000802",
    formatKey: "modern",
    title: "Weekly Modern Swiss",
    recordLabel: "4-0",
    awardedAt: "2026-11-18T22:15:00Z",
  },
];

function formatStart(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toLocaleString(undefined, {
    weekday: "short",
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function formatKindLabel(kind: string): string {
  return kind
    .split("_")
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(" ");
}

function normalizeFormatSlug(value: string): string {
  return value.trim().toLowerCase().replace(/[\s_]+/g, "-");
}

function mapServerOccurrence(o: CollectionCalendarOccurrence): DisplayEvent {
  const defaults = defaultEntryForKind(o.eventKind);
  return {
    id: o.id,
    title: o.title,
    eventKind: o.eventKind,
    formatKey: o.formatKey,
    setCode: o.setCode,
    startsAt: o.startsAt,
    state: o.state,
    limitedEventId: o.limitedEventId,
    swissTournamentId: o.swissTournamentId,
    entryCoins: defaults.entryCoins,
    burnCoins: defaults.burnCoins,
    requiredProductKind: defaults.requiredProductKind,
    requiredProductQty: defaults.requiredProductQty,
    entrySummary: summarizeEntry(defaults),
  };
}

/**
 * League · Events & Trophies: scheduled Collection Play Limited pods, Weekly
 * Swiss tournaments, blind pod roster inspection, entry holds, and earned
 * account trophies.
 */
export function EventsPage(): ReactElement {
  const { state: accountState, services } = useAccount();
  const isPreview = accountState.status === "unconfigured";
  const owner =
    accountState.status === "ready" && accountState.session.accountId
      ? { ...accountState.session, accountId: accountState.session.accountId }
      : null;
  const queries = useQueryClient();
  const decks = useDeckLibrary();
  const {
    hasNextPage: hasMoreDecks,
    isFetchingNextPage: fetchingMoreDecks,
    fetchNextPage: fetchMoreDecks,
  } = decks;
  useEffect(() => {
    if (hasMoreDecks && !fetchingMoreDecks) void fetchMoreDecks();
  }, [hasMoreDecks, fetchingMoreDecks, fetchMoreDecks]);

  const [activeTab, setActiveTab] = useState<string>("upcoming");
  const [notice, setNotice] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [holdsByEvent, setHoldsByEvent] = useState<Record<string, ActiveHold>>(
    {},
  );
  const [rosterEvent, setRosterEvent] = useState<{
    occurrenceId: string;
    limitedEventId: string;
  } | null>(null);
  const [swissRegisterEvent, setSwissRegisterEvent] =
    useState<DisplayEvent | null>(null);
  const [selectedDeckId, setSelectedDeckId] = useState<string>("");
  const returnFocusRef = useRef<HTMLButtonElement | null>(null);

  const calendarQuery = useQuery({
    queryKey: ["collection-event-calendar", owner?.accountId],
    enabled: !isPreview && !!owner && !!services,
    staleTime: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const res = await services.api.collectionEventCalendar(
        await ownerBearer(services, owner),
        undefined,
        signal,
      );
      if (res.status !== "success") {
        throw new Error(
          res.status === "fail"
            ? (Object.values(res.data)[0] ?? "Events unavailable.")
            : res.message,
        );
      }
      return res.data.occurrences;
    },
  });

  const trophiesQuery = useQuery({
    queryKey: ["account-trophies", owner?.accountId],
    enabled: !isPreview && !!owner && !!services,
    staleTime: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return [];
      const res = await services.api.accountTrophies(
        await ownerBearer(services, owner),
        owner.accountId,
        signal,
      );
      return res.status === "success" ? res.data.trophies : [];
    },
  });

  const rosterQuery = useQuery({
    queryKey: [
      "limited-pod-roster",
      owner?.accountId,
      rosterEvent?.limitedEventId ?? null,
    ],
    enabled: !isPreview && !!owner && !!services && !!rosterEvent,
    staleTime: 10_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !rosterEvent) return null;
      const res = await services.api.limitedPodRoster(
        await ownerBearer(services, owner),
        rosterEvent.limitedEventId,
        signal,
      );
      if (res.status !== "success") {
        throw new Error(
          res.status === "fail"
            ? (Object.values(res.data)[0] ?? "Pod roster unavailable.")
            : res.message,
        );
      }
      return res.data;
    },
  });

  // Recover the caller's own Limited enrollment hold when inspecting a pod after reload.
  useEffect(() => {
    if (!rosterEvent || !rosterQuery.data) return;
    const ownSeat = rosterQuery.data.seats.find(
      (seat) => seat.isSelf && !seat.dropped && seat.enrollmentId,
    );
    if (!ownSeat?.enrollmentId) return;
    const enrollmentId = ownSeat.enrollmentId;
    setHoldsByEvent((prev) =>
      prev[rosterEvent.occurrenceId]
        ? prev
        : {
            ...prev,
            [rosterEvent.occurrenceId]: {
              kind: "limited_enrollment",
              targetId: enrollmentId,
              eventId: rosterEvent.occurrenceId,
            },
          },
    );
  }, [rosterEvent, rosterQuery.data]);

  const events = useMemo<readonly DisplayEvent[]>(() => {
    if (isPreview) {
      const todayIso = new Date().toISOString().slice(0, 10);
      return buildUpcomingCollectionCalendar(todayIso, 14).map((ev) => ({
        id: ev.idempotencyKey,
        title: ev.title,
        eventKind: ev.kind,
        formatKey: ev.formatKey,
        setCode: ev.setCode,
        startsAt: ev.startsAtIso,
        state: "scheduled",
        limitedEventId: null,
        swissTournamentId: null,
        entryCoins: ev.entryCoins,
        burnCoins: ev.burnCoins,
        requiredProductKind: ev.requiredProductKind,
        requiredProductQty: ev.requiredProductQty,
        entrySummary: formatEventEntrySummary(ev),
      }));
    }
    return (calendarQuery.data ?? []).map(mapServerOccurrence);
  }, [isPreview, calendarQuery.data]);

  const trophies: readonly AccountTrophy[] = isPreview
    ? PREVIEW_TROPHIES
    : (trophiesQuery.data ?? []);

  const eligibleDecks = useMemo(() => {
    if (!swissRegisterEvent) return [];
    const target = normalizeFormatSlug(swissRegisterEvent.formatKey);
    return (decks.data?.pages ?? [])
      .flatMap((page) => page.items)
      .filter(
        (d) =>
          d.mode === "collection" &&
          (normalizeFormatSlug(d.format.key) === target ||
            normalizeFormatSlug(d.format.name) === target),
      );
  }, [decks.data, swissRegisterEvent]);

  const refreshAfterEventMutation = async (limitedId?: string | null) => {
    if (!owner || !services) return;
    await Promise.all([
      refreshEconomyQueries(queries, owner.accountId, services.api.origin),
      queries.invalidateQueries({
        queryKey: ["collection-event-calendar", owner.accountId],
      }),
      ...(limitedId
        ? [
            queries.invalidateQueries({
              queryKey: ["limited-pod-roster", owner.accountId, limitedId],
            }),
          ]
        : [
            queries.invalidateQueries({
              queryKey: ["limited-pod-roster", owner.accountId],
            }),
          ]),
    ]);
  };

  const enrollLimited = async (ev: DisplayEvent) => {
    if (!owner || !services || !ev.limitedEventId) return;
    setBusyId(ev.id);
    setNotice(null);
    try {
      const res = await services.api.enrollLimitedEvent(
        await ownerBearer(services, owner),
        ev.limitedEventId,
        crypto.randomUUID(),
      );
      if (res.status === "success") {
        setHoldsByEvent((prev) => ({
          ...prev,
          [ev.id]: {
            kind: "limited_enrollment",
            targetId: res.data.resourceId,
            eventId: ev.id,
          },
        }));
        setNotice(
          `Enrolled in ${ev.title} (Seat ${res.data.seatIndex + 1}).`,
        );
        await refreshAfterEventMutation(ev.limitedEventId);
      } else {
        setNotice(
          res.status === "fail"
            ? (Object.values(res.data)[0] ?? "Couldn’t enroll in event.")
            : res.message,
        );
      }
    } catch {
      setNotice("Couldn’t reach the server to enroll.");
    } finally {
      setBusyId(null);
    }
  };

  const confirmSwissRegistration = async () => {
    if (
      !owner ||
      !services ||
      !swissRegisterEvent?.swissTournamentId ||
      !selectedDeckId
    ) {
      return;
    }
    setBusyId(swissRegisterEvent.id);
    setNotice(null);
    try {
      const bearer = await ownerBearer(services, owner);
      const detail = await services.api.deck(bearer, selectedDeckId);
      if (detail.status !== "success" || !detail.data.revision) {
        setNotice("Save at least one deck revision before registering.");
        return;
      }
      const res = await services.api.registerSwissTournament(
        bearer,
        swissRegisterEvent.swissTournamentId,
        {
          deckRevisionId: detail.data.revision.id,
          requestId: crypto.randomUUID(),
        },
      );
      if (res.status === "success") {
        setHoldsByEvent((prev) => ({
          ...prev,
          [swissRegisterEvent.id]: {
            kind: "swiss_registration",
            targetId: res.data.resourceId,
            eventId: swissRegisterEvent.id,
          },
        }));
        setNotice(`Registered for ${swissRegisterEvent.title}.`);
        setSwissRegisterEvent(null);
        await refreshAfterEventMutation();
      } else {
        setNotice(
          res.status === "fail"
            ? (Object.values(res.data)[0] ?? "Couldn’t register for tournament.")
            : res.message,
        );
      }
    } catch {
      setNotice("Couldn’t reach the server to register.");
    } finally {
      setBusyId(null);
    }
  };

  const cancelHold = async (
    hold: ActiveHold,
    title: string,
    limitedEventId: string | null,
  ) => {
    if (!owner || !services) return;
    setBusyId(hold.eventId);
    setNotice(null);
    try {
      const res = await services.api.cancelEventEntryHold(
        await ownerBearer(services, owner),
        {
          kind: hold.kind,
          targetId: hold.targetId,
          requestId: crypto.randomUUID(),
        },
      );
      if (res.status === "success") {
        setHoldsByEvent((prev) => {
          const next = { ...prev };
          delete next[hold.eventId];
          return next;
        });
        setNotice(`Released entry hold for ${title}.`);
        await refreshAfterEventMutation(limitedEventId);
      } else {
        setNotice(
          res.status === "fail"
            ? (Object.values(res.data)[0] ?? "Couldn’t cancel entry hold.")
            : res.message,
        );
      }
    } catch {
      setNotice("Couldn’t reach the server to cancel entry.");
    } finally {
      setBusyId(null);
    }
  };

  const eventsPanel = (
    <>
      {!isPreview && calendarQuery.isPending ? (
        <LoadingState label="Loading upcoming events…">
          <LoadingShape width={280} height={40} />
        </LoadingState>
      ) : !isPreview && calendarQuery.isError ? (
        <EmptyState
          title="Events unavailable"
          description="Couldn’t load the scheduled Collection Play event calendar."
        />
      ) : events.length === 0 ? (
        <EmptyState
          title="No scheduled events"
          description="Upcoming Limited pods and Weekly Swiss tournaments will appear here."
        />
      ) : (
        <div className={s.grid}>
          {events.map((ev) => {
            const hold = holdsByEvent[ev.id];
            const isBusy = busyId === ev.id;
            const isOpenForEntry =
              ev.state === "open" || ev.state === "registering";
            return (
              <article key={ev.id} className={s.card}>
                <div className={s.cardHead}>
                  <h2 className={s.cardTitle}>{ev.title}</h2>
                  <span className={s.statusPill}>
                    {formatKindLabel(ev.state)}
                  </span>
                </div>
                <p className={s.metaLine}>
                  <span className={s.metaAccent}>{ev.formatKey}</span>
                  {ev.setCode && <span>· {ev.setCode.toUpperCase()}</span>}
                  <span>· {formatStart(ev.startsAt)}</span>
                </p>
                <div className={s.actions}>
                  <div className={s.entrySummary}>
                    <span>{ev.entrySummary}</span>
                    {ev.burnCoins > 0 && (
                      <span className={s.entrySub}>
                        {ev.burnCoins.toLocaleString("en-US")} coin burn ·{" "}
                        {formatKindLabel(ev.eventKind)}
                      </span>
                    )}
                  </div>
                  <div className={s.actionGroup}>
                    {ev.limitedEventId && (
                      <ActionButton
                        treatment="compact-form"
                        icon={<Eye />}
                        onClick={(event) => {
                          returnFocusRef.current = event.currentTarget;
                          setRosterEvent({
                            occurrenceId: ev.id,
                            limitedEventId: ev.limitedEventId!,
                          });
                        }}
                      >
                        Pod
                      </ActionButton>
                    )}
                    {hold ? (
                      <ActionButton
                        treatment="compact-form"
                        disabled={isBusy}
                        onClick={() =>
                          void cancelHold(hold, ev.title, ev.limitedEventId)
                        }
                      >
                        Cancel entry
                      </ActionButton>
                    ) : ev.limitedEventId ? (
                      <ActionButton
                        treatment="compact-form"
                        emphasis="primary"
                        disabled={isBusy || !isOpenForEntry}
                        onClick={() => void enrollLimited(ev)}
                      >
                        Enroll
                      </ActionButton>
                    ) : ev.swissTournamentId ? (
                      <ActionButton
                        treatment="compact-form"
                        emphasis="primary"
                        disabled={isBusy || !isOpenForEntry}
                        onClick={(event) => {
                          returnFocusRef.current = event.currentTarget;
                          setSwissRegisterEvent(ev);
                          setSelectedDeckId("");
                        }}
                      >
                        Register
                      </ActionButton>
                    ) : (
                      <span className={s.statusPill}>Preview schedule</span>
                    )}
                  </div>
                </div>
              </article>
            );
          })}
        </div>
      )}
    </>
  );

  const queuesPanel = (
    <>
      <div className={s.queueBanner}>
        <strong>24/7 On-Demand Limited Queues:</strong> 8-player pods stay
        blinded through registration and drafting until picks lock at
        deckbuilding. Leaving a filling pod repeatedly triggers a 5-minute
        dodge cooldown. Standard Collection Play queues require a mature account
        (7 days + 25 PvP matches); New Player Phantom Draft is open immediately.
      </div>
      <div className={s.grid}>
        {ON_DEMAND_LIMITED_QUEUES.map((queue) => {
          const badge = describeEventEntry(queue.tier);
          return (
            <article key={queue.tier} className={s.card}>
              <div className={s.cardHead}>
                <h2 className={s.cardTitle}>{queue.title}</h2>
                <span className={s.statusPill}>
                  {badge.keepsCards ? "Keep Cards" : "Phantom"}
                </span>
              </div>
              <p className={s.metaLine}>
                <span className={s.metaAccent}>{queue.cadence}</span>
              </p>
              <p className={s.metaLine}>{queue.structure}</p>
              <p className={s.metaLine}>{queue.payoutNote}</p>
              <div className={s.actions}>
                <div className={s.entrySummary}>
                  <span>{badge.entryLabel}</span>
                  <span className={s.entrySub}>{badge.sinkLabel}</span>
                </div>
                <div className={s.queueBadgeRow}>
                  <span className={s.statusPill}>
                    {badge.maturityRequired
                      ? "7d + 25 PvP"
                      : "Open to new accounts"}
                  </span>
                </div>
              </div>
            </article>
          );
        })}
      </div>
    </>
  );

  const trophiesPanel = (
    <>
      {!isPreview && trophiesQuery.isPending ? (
        <LoadingState label="Loading trophies…">
          <LoadingShape width={240} height={36} />
        </LoadingState>
      ) : trophies.length === 0 ? (
        <EmptyState
          title="No trophies yet"
          description="Finish undefeated in a Collection Play Limited pod or Weekly Swiss tournament to earn permanent account trophies."
        />
      ) : (
        <div className={s.grid}>
          {trophies.map((trophy) => (
            <article key={trophy.id} className={s.card}>
              <div className={s.cardHead}>
                <h2 className={s.cardTitle}>{trophy.title}</h2>
                <span className={s.trophyRecord}>{trophy.recordLabel}</span>
              </div>
              <p className={s.metaLine}>
                <span className={s.metaAccent}>{trophy.formatKey}</span>
                <span>· {formatKindLabel(trophy.eventKind)}</span>
                <span>· {formatStart(trophy.awardedAt)}</span>
              </p>
            </article>
          ))}
        </div>
      )}
    </>
  );

  return (
    <section className={league.root} aria-label="League Events" role="region">
      <header>
        <h1 className={league.title}>
          Events
          <span className={league.trailSpace}>
            <TitleTrail />
          </span>
        </h1>
        <p className={league.seasonLine}>
          Collection Play Limited pods, 24/7 queues, Weekly Swiss tournaments,
          and permanent account trophies
        </p>
      </header>

      <div className={s.tabsWrap}>
        <PanelTabs
          label="League events views"
          value={activeTab}
          onValueChange={setActiveTab}
          tabs={[
            {
              value: "upcoming",
              label: `Upcoming (${events.length})`,
              icon: <Calendar size={15} aria-hidden="true" />,
              content: eventsPanel,
            },
            {
              value: "queues",
              label: `24/7 Queues (${ON_DEMAND_LIMITED_QUEUES.length})`,
              icon: <Layers size={15} aria-hidden="true" />,
              content: queuesPanel,
            },
            {
              value: "trophies",
              label: `Trophies (${trophies.length})`,
              icon: <Trophy size={15} aria-hidden="true" />,
              content: trophiesPanel,
            },
          ]}
        />
      </div>

      <FeedbackMessages
        label="Event status"
        presentation="toast"
        items={notice ? [{ id: "event-notice", text: notice }] : []}
      />

      <Dialog
        open={rosterEvent !== null}
        title="Limited Pod Roster"
        onClose={() => setRosterEvent(null)}
        returnFocusRef={returnFocusRef}
      >
        {rosterQuery.isPending ? (
          <LoadingState label="Reading pod roster…">
            <LoadingShape width={220} height={32} />
          </LoadingState>
        ) : rosterQuery.isError || !rosterQuery.data ? (
          <EmptyState
            title="Pod roster unavailable"
            description="This pod roster could not be loaded."
          />
        ) : (
          <div className={s.dialogStack}>
            <p className={s.dialogLead}>
              {rosterQuery.data.podBlinded
                ? "Seats stay blinded through registration and drafting until picks lock at deckbuilding to prevent queue-sync sniping."
                : "Current seated players for this Limited pod."}
            </p>
            <p className={s.metaLine}>
              <ShieldCheck size={15} aria-hidden="true" />
              <span>
                {rosterQuery.data.seats.length} / {rosterQuery.data.maxSeats}{" "}
                seated · {formatKindLabel(rosterQuery.data.state)}
              </span>
            </p>
            <ul className={s.rosterList}>
              {rosterQuery.data.seats.map((seat) => (
                <li key={seat.seatIndex} className={s.rosterRow}>
                  <span>
                    {seat.seatLabel}
                    {seat.isSelf ? " (You)" : ""}
                  </span>
                  <span>
                    {seat.wins}-{seat.losses}
                    {seat.draws > 0 ? `-${seat.draws}` : ""}
                  </span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </Dialog>

      <Dialog
        open={swissRegisterEvent !== null}
        title={
          swissRegisterEvent
            ? `Register for ${swissRegisterEvent.title}`
            : "Register for Swiss"
        }
        onClose={() => setSwissRegisterEvent(null)}
        returnFocusRef={returnFocusRef}
      >
        <div className={s.dialogStack}>
          <p className={s.dialogLead}>
            Choose a format-legal Collection Play deck to lock in for this Swiss
            tournament.
          </p>
          {eligibleDecks.length === 0 ? (
            <EmptyState
              title="No matching Collection decks"
              description={`Build a Collection Play ${swissRegisterEvent?.formatKey ?? ""} deck first to register.`}
            />
          ) : (
            <>
              <SelectMenu
                label="Deck"
                value={selectedDeckId}
                options={eligibleDecks.map((d) => ({
                  value: d.id,
                  label: d.name,
                }))}
                onValueChange={setSelectedDeckId}
              />
              <div className={s.actionGroup}>
                <ActionButton
                  treatment="compact-form"
                  emphasis="primary"
                  disabled={!selectedDeckId || busyId !== null}
                  onClick={() => void confirmSwissRegistration()}
                >
                  Confirm registration
                </ActionButton>
                <ActionButton
                  treatment="compact-form"
                  onClick={() => setSwissRegisterEvent(null)}
                >
                  Cancel
                </ActionButton>
              </div>
            </>
          )}
        </div>
      </Dialog>
    </section>
  );
}
