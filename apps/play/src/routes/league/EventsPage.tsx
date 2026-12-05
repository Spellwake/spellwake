import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import NumberFlow, { NumberFlowGroup } from "@number-flow/react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router-dom";
import {
  Calendar,
  Check,
  ChevronLeft,
  ChevronRight,
} from "@spellwake/ui/icons";
import type { CollectionCalendarOccurrence } from "@spellwake/application-contracts";
import {
  ActionButton,
  EmptyState,
  LoadingShape,
  LoadingState,
  SelectMenu,
  SplitStageDialog,
  toast,
} from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer, useDeckLibrary } from "../../data/account";
import { refreshEconomyQueries } from "../../data/economy-cache";
import {
  buildUpcomingCollectionCalendar,
  formatEventEntrySummary,
  setDisplayName,
  SYSTEM_EVENT_OPEN_WINDOW_MS,
  type CollectionCalendarEvent,
} from "../../league/event-calendar";
import { SealedPreviewStage, stageStyles } from "../../components/stage";
import { BannerCursorTrail } from "../market/BannerCursorTrail";
import { COIN } from "../market/ListingDialogs";
import { useSetShowcaseArt, useSetSymbol } from "../packs/pack-assets";
import * as s from "./events.css";

type EventPhase = "open" | "full" | "upcoming" | "ended";

type DisplayEvent = {
  id: string;
  title: string;
  eventKind: string;
  formatKey: string;
  setCode: string | null;
  flightLabel: string | null;
  commanderBracket: number | null;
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

type ActiveHold = {
  kind: "limited_enrollment" | "swiss_registration";
  targetId: string;
  eventId: string;
};

const FORMAT_FALLBACK_SET: Record<string, string> = {
  draft: "FDN",
  sealed: "FDN",
  standard: "FDN",
  modern: "MH3",
  pauper: "CMR",
  premodern: "ONS",
  legacy: "EMA",
  vintage: "VMA",
  pioneer: "RTR",
  commander: "CMM",
  "canadian-highlander": "CMM",
  future: "FDN",
};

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

function isLimitedEvent(ev: DisplayEvent): boolean {
  return (
    ev.formatKey === "draft" ||
    ev.formatKey === "sealed" ||
    ev.eventKind.includes("draft") ||
    ev.eventKind.includes("sealed") ||
    ev.eventKind.includes("two_headed_giant")
  );
}

function effectiveSetCode(ev: DisplayEvent): string {
  if (ev.setCode) return ev.setCode.toUpperCase();
  if (ev.eventKind === "spotlight_flashback_draft") return "MH3";
  return FORMAT_FALLBACK_SET[ev.formatKey.toLowerCase()] ?? "FDN";
}

function productLineForEvent(
  ev: DisplayEvent,
): "play_booster" | "draft_booster" | "prerelease_pack" {
  if (ev.requiredProductKind === "draft_booster") return "draft_booster";
  if (ev.requiredProductKind === "prerelease_pack") return "prerelease_pack";
  return "play_booster";
}

function normalizeFormatSlug(value: string): string {
  return value.trim().toLowerCase().replace(/[\s_]+/g, "-");
}

function formatDisplayName(formatKey: string): string {
  if (formatKey === "canadian-highlander") return "Canadian Highlander";
  return formatKey
    .split(/[-_\s]+/)
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(" ");
}

function compactCellTitle(title: string): string {
  return title
    .replace(
      /^(Monday|Tuesday|Wednesday|Thursday|Saturday|Sunday)\s+/i,
      "",
    )
    .replace(/\s+Tournament$/i, "")
    .trim();
}

function productDisplayName(kind: string, qty: number): string {
  const base = kind
    .split("_")
    .filter(Boolean)
    .map((p) => p.charAt(0).toUpperCase() + p.slice(1))
    .join(" ");
  return qty === 1 ? base : `${base}s`;
}

function InlineCoin({ amount }: { amount: number }): ReactElement {
  return (
    <span className={s.inlineCoin}>
      <img src={COIN} alt="" className={s.inlineCoinImg} />
      <span>{amount.toLocaleString()}</span>
    </span>
  );
}

function EventEntryDisplay({
  event,
  compact = false,
}: {
  event: DisplayEvent;
  compact?: boolean;
}): ReactElement {
  const hasPacks = Boolean(
    event.requiredProductKind && event.requiredProductQty > 0,
  );
  const setLabel = setDisplayName(event.setCode);
  const packPrefix = hasPacks
    ? compact
      ? `${event.requiredProductQty}× packs`
      : `${event.requiredProductQty}× ${
          setLabel ? `${setLabel} ` : ""
        }${productDisplayName(event.requiredProductKind!, event.requiredProductQty)}`
    : null;

  if (!packPrefix && event.entryCoins <= 0) {
    return <span>Free entry</span>;
  }
  return (
    <>
      {packPrefix && <span>{packPrefix}</span>}
      {packPrefix && event.entryCoins > 0 && <span>+</span>}
      {event.entryCoins > 0 && <InlineCoin amount={event.entryCoins} />}
    </>
  );
}

const DEFAULT_SUPPLY_PACK_COINS = 400;

function eventPhase(ev: DisplayEvent, nowMs: number): EventPhase {
  const state = ev.state.toLowerCase();
  if (state === "full" || state === "filled" || state === "starting") {
    return "full";
  }
  if (state === "open" || state === "registering") {
    return "open";
  }
  if (
    state === "completed" ||
    state === "cancelled" ||
    state === "finished" ||
    state === "expired"
  ) {
    return "ended";
  }
  const startMs = Date.parse(ev.startsAt);
  if (
    Number.isFinite(startMs) &&
    startMs + SYSTEM_EVENT_OPEN_WINDOW_MS <= nowMs
  ) {
    return "ended";
  }
  return "upcoming";
}

function mapServerOccurrence(o: CollectionCalendarOccurrence): DisplayEvent {
  const defaults = defaultEntryForKind(o.eventKind);
  const entryCoins = o.entryCoins ?? defaults.entryCoins;
  const burnCoins = o.burnCoins ?? defaults.burnCoins;
  const requiredProductKind =
    o.requiredProductKind !== undefined
      ? o.requiredProductKind
      : defaults.requiredProductKind;
  const requiredProductQty =
    o.requiredProductQty ?? defaults.requiredProductQty;
  return {
    id: o.id,
    title: o.title,
    eventKind: o.eventKind,
    formatKey: o.formatKey,
    setCode: o.setCode,
    flightLabel: o.flightLabel ?? null,
    commanderBracket: o.commanderBracket ?? null,
    startsAt: o.startsAt,
    state: o.state,
    limitedEventId: o.limitedEventId,
    swissTournamentId: o.swissTournamentId,
    entryCoins,
    burnCoins,
    requiredProductKind,
    requiredProductQty,
    entrySummary: summarizeEntry({
      entryCoins,
      requiredProductKind,
      requiredProductQty,
    }),
  };
}

function mapGeneratedEvent(
  ev: CollectionCalendarEvent,
  state: string,
  allowIds: boolean,
): DisplayEvent {
  const limited =
    ev.kind.includes("draft") ||
    ev.kind.includes("sealed") ||
    ev.kind.includes("two_headed_giant");
  return {
    id: ev.idempotencyKey,
    title: ev.title,
    eventKind: ev.kind,
    formatKey: ev.formatKey,
    setCode: ev.setCode,
    flightLabel: ev.flightLabel,
    commanderBracket: ev.commanderBracket,
    startsAt: ev.startsAtIso,
    state,
    limitedEventId: allowIds && limited ? ev.idempotencyKey : null,
    swissTournamentId: allowIds && !limited ? ev.idempotencyKey : null,
    entryCoins: ev.entryCoins,
    burnCoins: ev.burnCoins,
    requiredProductKind: ev.requiredProductKind,
    requiredProductQty: ev.requiredProductQty,
    entrySummary: formatEventEntrySummary(ev),
  };
}

function startOfLocalWeek(anchor: Date, weekOffset: number): Date {
  const d = new Date(
    anchor.getFullYear(),
    anchor.getMonth(),
    anchor.getDate(),
  );
  const mondayShift = (d.getDay() + 6) % 7;
  d.setDate(d.getDate() - mondayShift + weekOffset * 7);
  return d;
}

function localDateKey(date: Date): string {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, "0");
  const d = String(date.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

function utcDateKey(date: Date): string {
  return date.toISOString().slice(0, 10);
}

function formatLocalTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return d.toLocaleTimeString(undefined, {
    hour: "numeric",
    minute: "2-digit",
  });
}

function formatFullLocalStart(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString(undefined, {
    weekday: "short",
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}

function formatWeekRange(monday: Date): string {
  const sunday = new Date(monday);
  sunday.setDate(monday.getDate() + 6);
  const sameMonth = monday.getMonth() === sunday.getMonth();
  const startLabel = monday.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });
  const endLabel = sunday.toLocaleDateString(undefined, {
    ...(sameMonth ? {} : { month: "short" }),
    day: "numeric",
  });
  return `${startLabel} \u2013 ${endLabel}`;
}

function localTimezoneLabel(): string {
  try {
    const parts = new Intl.DateTimeFormat(undefined, {
      timeZoneName: "short",
    }).formatToParts(new Date());
    const tz = parts.find((p) => p.type === "timeZoneName")?.value;
    return tz ? `Local time (${tz})` : "Local time";
  } catch {
    return "Local time";
  }
}

function computeRemaining(targetMs: number, nowMs: number) {
  const delta = Math.max(0, Math.floor((targetMs - nowMs) / 1000));
  const days = Math.floor(delta / 86400);
  const hours = Math.floor((delta % 86400) / 3600);
  const minutes = Math.floor((delta % 3600) / 60);
  const seconds = delta % 60;
  return { days, hours, minutes, seconds };
}

function EventCountdown({
  startsAt,
  label = "Opens in",
}: {
  startsAt: string;
  label?: string;
}): ReactElement {
  const targetMs = useMemo(() => {
    const parsed = Date.parse(startsAt);
    return Number.isFinite(parsed) ? parsed : Date.now();
  }, [startsAt]);

  const [rem, setRem] = useState(() => computeRemaining(targetMs, Date.now()));

  useEffect(() => {
    setRem(computeRemaining(targetMs, Date.now()));
    const timer = window.setInterval(() => {
      setRem(computeRemaining(targetMs, Date.now()));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [targetMs]);

  return (
    <div
      className={s.countdownPill}
      aria-label={`${label} ${rem.days} days, ${rem.hours} hours, ${rem.minutes} minutes, ${rem.seconds} seconds`}
    >
      <span className={s.countdownLabel}>{label}</span>
      <NumberFlowGroup>
        <span className={s.countdownUnits}>
          {rem.days > 0 && (
            <>
              <span className={s.countdownUnit}>
                <NumberFlow value={rem.days} trend={-1} />
                <span className={s.countdownSuffix}>d</span>
              </span>
              <span className={s.countdownSep} aria-hidden="true">
                :
              </span>
            </>
          )}
          <span className={s.countdownUnit}>
            <NumberFlow
              value={rem.hours}
              trend={-1}
              format={{ minimumIntegerDigits: 2 }}
            />
            <span className={s.countdownSuffix}>h</span>
          </span>
          <span className={s.countdownSep} aria-hidden="true">
            :
          </span>
          <span className={s.countdownUnit}>
            <NumberFlow
              value={rem.minutes}
              trend={-1}
              format={{ minimumIntegerDigits: 2 }}
            />
            <span className={s.countdownSuffix}>m</span>
          </span>
          <span className={s.countdownSep} aria-hidden="true">
            :
          </span>
          <span className={s.countdownUnit}>
            <NumberFlow
              value={rem.seconds}
              trend={-1}
              format={{ minimumIntegerDigits: 2 }}
            />
            <span className={s.countdownSuffix}>s</span>
          </span>
        </span>
      </NumberFlowGroup>
    </div>
  );
}

function EventHeroBanner({
  event,
  phase,
  entered,
  onOpenEvent,
}: {
  event: DisplayEvent;
  phase: EventPhase;
  entered: boolean;
  onOpenEvent: (ev: DisplayEvent) => void;
}): ReactElement {
  const bannerRef = useRef<HTMLDivElement>(null);
  const showcase = useSetShowcaseArt(effectiveSetCode(event), true);
  const [artLoaded, setArtLoaded] = useState(false);

  useEffect(() => {
    setArtLoaded(false);
  }, [showcase.artUrl]);

  return (
    <div ref={bannerRef} className={s.banner}>
      {showcase.artUrl && (
        <img
          className={s.bannerBackdropArt}
          data-loaded={artLoaded ? "true" : "false"}
          src={showcase.artUrl}
          alt=""
          aria-hidden="true"
          onLoad={() => setArtLoaded(true)}
        />
      )}
      <BannerCursorTrail hostRef={bannerRef} className={s.bannerTrailCanvas} />

      <div className={s.bannerIconWrap} aria-hidden="true">
        <span className={s.bannerIconBadge}>
          <Calendar className={s.bannerIcon} strokeWidth={1.8} />
        </span>
      </div>

      <div className={s.bannerCopy}>
        <div className={s.bannerTitleRow}>
          <h1 className={s.bannerTitle}>{event.title}</h1>
          {phase === "open" ? (
            <span className={s.livePill}>Open now</span>
          ) : phase === "full" ? (
            <span className={s.fullPill}>Table full</span>
          ) : (
            <span className={s.upcomingPill}>Next up</span>
          )}
        </div>
        <div className={s.bannerDetail}>
          <span>
            {formatDisplayName(event.formatKey)}
            {event.commanderBracket !== null
              ? ` · Bracket ${event.commanderBracket}`
              : ""}
          </span>
          <span aria-hidden="true">·</span>
          <EventEntryDisplay event={event} />
          {phase === "upcoming" && (
            <>
              <span aria-hidden="true">·</span>
              <span>{formatFullLocalStart(event.startsAt)}</span>
            </>
          )}
        </div>
      </div>

      <div className={s.bannerRight}>
        {phase === "open" || phase === "full" ? (
          <button
            type="button"
            className={stageStyles.primaryPillAction}
            disabled={phase === "full" && !entered}
            onClick={() => onOpenEvent(event)}
          >
            {entered ? (
              <>
                <Check size={16} strokeWidth={2.5} aria-hidden="true" />
                <span>Entered</span>
              </>
            ) : (
              "Join event"
            )}
          </button>
        ) : (
          <EventCountdown startsAt={event.startsAt} />
        )}
      </div>
    </div>
  );
}

function EventShowcaseChamber({
  event,
}: {
  event: DisplayEvent;
}): ReactElement {
  const code = effectiveSetCode(event);
  const limited = isLimitedEvent(event);
  const symbol = useSetSymbol(code, formatDisplayName(event.formatKey));

  if (limited) {
    return (
      <div className={s.modalShowcase}>
        <SealedPreviewStage
          setCode={code}
          setName={formatDisplayName(event.formatKey)}
          title={event.title}
          productLine={productLineForEvent(event)}
          size={232}
          framed={false}
        />
      </div>
    );
  }

  return (
    <div className={s.modalShowcase}>
      <div className={s.modalCrest} aria-hidden="true">
        {symbol.url ? (
          <span
            className={s.modalSetSymbol}
            style={{
              maskImage: `url("${symbol.url}")`,
              WebkitMaskImage: `url("${symbol.url}")`,
            }}
          />
        ) : (
          <Calendar size={42} strokeWidth={1.6} />
        )}
      </div>
    </div>
  );
}

/**
 * League Events: top active/next-up atmospheric hero banner paired with a
 * full-width Mon-Sun weekly calendar and SplitStageDialog event inspection.
 */
export function EventsPage(): ReactElement {
  const [searchParams] = useSearchParams();
  const isDemo = import.meta.env.DEV && searchParams.get("preview") === "demo";
  const demoBannerMode = isDemo ? searchParams.get("banner") : null;
  const { state: accountState, services } = useAccount();
  const owner =
    !isDemo && accountState.status === "ready" && accountState.session.accountId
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

  const [nowMs, setNowMs] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNowMs(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);

  const [weekOffset, setWeekOffset] = useState(0);
  const [selectedEvent, setSelectedEvent] = useState<DisplayEvent | null>(null);
  const [selectedDeckId, setSelectedDeckId] = useState<string>("");
  const [ownedPacksUsed, setOwnedPacksUsed] = useState(0);
  const [busyId, setBusyId] = useState<string | null>(null);

  useEffect(() => {
    setOwnedPacksUsed(0);
  }, [selectedEvent?.id]);
  const [holdsByEvent, setHoldsByEvent] = useState<Record<string, ActiveHold>>(
    {},
  );
  const returnFocusRef = useRef<HTMLButtonElement | null>(null);

  const calendarQuery = useQuery({
    queryKey: ["collection-event-calendar", owner?.accountId],
    enabled: !!owner && !!services,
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

  const selectedPhase = selectedEvent
    ? eventPhase(selectedEvent, nowMs)
    : "upcoming";
  const selectedLimitedId =
    selectedEvent &&
    (selectedPhase === "open" || selectedPhase === "full") &&
    selectedEvent.limitedEventId
      ? selectedEvent.limitedEventId
      : null;

  const rosterQuery = useQuery({
    queryKey: [
      "limited-pod-roster",
      owner?.accountId,
      selectedLimitedId,
    ],
    enabled: !!owner && !!services && !!selectedLimitedId,
    staleTime: 10_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !selectedLimitedId) return null;
      const res = await services.api.limitedPodRoster(
        await ownerBearer(services, owner),
        selectedLimitedId,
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

  useEffect(() => {
    if (!selectedEvent || !selectedLimitedId || !rosterQuery.data) return;
    const ownSeat = rosterQuery.data.seats.find(
      (seat) => seat.isSelf && !seat.dropped && seat.enrollmentId,
    );
    if (!ownSeat?.enrollmentId) return;
    const enrollmentId = ownSeat.enrollmentId;
    setHoldsByEvent((prev) =>
      prev[selectedEvent.id]
        ? prev
        : {
            ...prev,
            [selectedEvent.id]: {
              kind: "limited_enrollment",
              targetId: enrollmentId,
              eventId: selectedEvent.id,
            },
          },
    );
  }, [selectedEvent, selectedLimitedId, rosterQuery.data]);

  const todayDate = useMemo(() => new Date(nowMs), [nowMs]);
  const todayKey = useMemo(() => localDateKey(todayDate), [todayDate]);
  const weekMonday = useMemo(
    () => startOfLocalWeek(todayDate, weekOffset),
    [todayDate, weekOffset],
  );
  const weekDays = useMemo(() => {
    return Array.from({ length: 7 }, (_, i) => {
      const date = new Date(weekMonday);
      date.setDate(weekMonday.getDate() + i);
      return {
        date,
        key: localDateKey(date),
        weekdayShort: date.toLocaleDateString(undefined, { weekday: "short" }),
        dayNum: date.getDate(),
        isToday: localDateKey(date) === todayKey,
      };
    });
  }, [weekMonday, todayKey]);

  // Build server occurrences + seamless generated schedule for any week navigated to.
  const serverEvents = useMemo<readonly DisplayEvent[]>(() => {
    if (isDemo) return [];
    return (calendarQuery.data ?? []).map(mapServerOccurrence);
  }, [calendarQuery.data, isDemo]);

  const weekEvents = useMemo<readonly DisplayEvent[]>(() => {
    const startUtc = new Date(weekMonday.getTime() - 86_400_000);
    const generatedRaw = buildUpcomingCollectionCalendar(
      utcDateKey(startUtc),
      10,
    );

    const weekKeySet = new Set(weekDays.map((d) => d.key));
    const serverInWeek = serverEvents.filter((ev) => {
      const d = new Date(ev.startsAt);
      return !Number.isNaN(d.getTime()) && weekKeySet.has(localDateKey(d));
    });

    if (!isDemo && serverInWeek.length > 0) {
      return [...serverInWeek].sort(
        (a, b) => Date.parse(a.startsAt) - Date.parse(b.startsAt),
      );
    }

    const horizonEndMs = startOfLocalWeek(todayDate, 2).getTime();
    const inWeek = generatedRaw
      .filter((ev) => {
        const ms = Date.parse(ev.startsAtIso);
        return (
          ms < horizonEndMs &&
          weekKeySet.has(localDateKey(new Date(ev.startsAtIso)))
        );
      })
      .sort((a, b) => Date.parse(a.startsAtIso) - Date.parse(b.startsAtIso));

    // In demo mode on the current week, mark the single slot closest to now as open (or full).
    let demoActiveKey: string | null = null;
    if (isDemo && demoBannerMode !== "next" && weekOffset === 0 && inWeek.length > 0) {
      const todayEvents = inWeek.filter(
        (ev) => localDateKey(new Date(ev.startsAtIso)) === todayKey,
      );
      const pool = todayEvents.length > 0 ? todayEvents : inWeek;
      const closest = pool.reduce((best, cand) =>
        Math.abs(Date.parse(cand.startsAtIso) - nowMs) <
        Math.abs(Date.parse(best.startsAtIso) - nowMs)
          ? cand
          : best,
      );
      demoActiveKey = closest.idempotencyKey;
    }

    return inWeek.map((ev) => {
      const startMs = Date.parse(ev.startsAtIso);
      const state =
        ev.idempotencyKey === demoActiveKey
          ? demoBannerMode === "full"
            ? "full"
            : "open"
          : startMs + SYSTEM_EVENT_OPEN_WINDOW_MS <= nowMs
            ? "completed"
            : "scheduled";
      return mapGeneratedEvent(ev, state, isDemo);
    });
  }, [weekMonday, weekDays, serverEvents, isDemo, demoBannerMode, weekOffset, todayKey, nowMs]);

  const eventsByDay = useMemo(() => {
    const map = new Map<string, DisplayEvent[]>();
    for (const day of weekDays) map.set(day.key, []);
    for (const ev of weekEvents) {
      const key = localDateKey(new Date(ev.startsAt));
      map.get(key)?.push(ev);
    }
    return map;
  }, [weekDays, weekEvents]);

  // Featured banner event: active open/full event first, otherwise next upcoming event.
  const featuredEvent = useMemo<{
    event: DisplayEvent;
    phase: EventPhase;
  } | null>(() => {
    const pool =
      !isDemo && serverEvents.length > 0
        ? serverEvents
        : (() => {
            const currentMonday = startOfLocalWeek(todayDate, 0);
            const raw = buildUpcomingCollectionCalendar(
              utcDateKey(new Date(currentMonday.getTime() - 86_400_000)),
              14,
            );
            const sorted = [...raw].sort(
              (a, b) => Date.parse(a.startsAtIso) - Date.parse(b.startsAtIso),
            );
            let demoActiveKey: string | null = null;
            if (isDemo && demoBannerMode !== "next") {
              const todaySlots = sorted.filter(
                (ev) => localDateKey(new Date(ev.startsAtIso)) === todayKey,
              );
              const pickPool = todaySlots.length > 0 ? todaySlots : sorted;
              if (pickPool.length > 0) {
                demoActiveKey = pickPool.reduce((best, cand) =>
                  Math.abs(Date.parse(cand.startsAtIso) - nowMs) <
                  Math.abs(Date.parse(best.startsAtIso) - nowMs)
                    ? cand
                    : best,
                ).idempotencyKey;
              }
            }
            return sorted.map((ev) => {
              const startMs = Date.parse(ev.startsAtIso);
              const state =
                ev.idempotencyKey === demoActiveKey
                  ? demoBannerMode === "full"
                    ? "full"
                    : "open"
                  : startMs + SYSTEM_EVENT_OPEN_WINDOW_MS <= nowMs
                    ? "completed"
                    : "scheduled";
              return mapGeneratedEvent(ev, state, isDemo);
            });
          })();

    const active = pool.find((ev) => {
      const p = eventPhase(ev, nowMs);
      return p === "open" || p === "full";
    });
    if (active) return { event: active, phase: eventPhase(active, nowMs) };

    const upcoming = pool
      .filter(
        (ev) =>
          eventPhase(ev, nowMs) === "upcoming" &&
          Date.parse(ev.startsAt) > nowMs,
      )
      .sort((a, b) => Date.parse(a.startsAt) - Date.parse(b.startsAt))[0];

    return upcoming ? { event: upcoming, phase: "upcoming" } : null;
  }, [isDemo, demoBannerMode, serverEvents, todayDate, todayKey, nowMs]);

  const eligibleDecks = useMemo(() => {
    if (!selectedEvent || isLimitedEvent(selectedEvent)) return [];
    const target = normalizeFormatSlug(selectedEvent.formatKey);
    return (decks.data?.pages ?? [])
      .flatMap((page) => page.items)
      .filter(
        (d) =>
          d.mode === "collection" &&
          (normalizeFormatSlug(d.format.key) === target ||
            normalizeFormatSlug(d.format.name) === target),
      );
  }, [decks.data, selectedEvent]);

  useEffect(() => {
    if (!selectedEvent || isLimitedEvent(selectedEvent)) {
      setSelectedDeckId("");
      return;
    }
    setSelectedDeckId((prev) =>
      eligibleDecks.some((d) => d.id === prev)
        ? prev
        : (eligibleDecks[0]?.id ?? ""),
    );
  }, [selectedEvent, eligibleDecks]);

  const selectedShowcase = useSetShowcaseArt(
    selectedEvent ? effectiveSetCode(selectedEvent) : null,
    Boolean(selectedEvent),
  );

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
        toast.success(
          `Enrolled in ${ev.title} (Seat ${res.data.seatIndex + 1}).`,
        );
        await refreshAfterEventMutation(ev.limitedEventId);
      } else {
        toast.error(
          res.status === "fail"
            ? (Object.values(res.data)[0] ?? "Couldn’t enroll in event.")
            : res.message,
        );
      }
    } catch {
      toast.error("Couldn’t reach the server to enroll.");
    } finally {
      setBusyId(null);
    }
  };

  const registerSwiss = async (ev: DisplayEvent) => {
    if (!owner || !services || !ev.swissTournamentId || !selectedDeckId) return;
    setBusyId(ev.id);
    try {
      const bearer = await ownerBearer(services, owner);
      const detail = await services.api.deck(bearer, selectedDeckId);
      if (detail.status !== "success" || !detail.data.revision) {
        toast.error("Save at least one deck revision before registering.");
        return;
      }
      const res = await services.api.registerSwissTournament(
        bearer,
        ev.swissTournamentId,
        {
          deckRevisionId: detail.data.revision.id,
          requestId: crypto.randomUUID(),
        },
      );
      if (res.status === "success") {
        setHoldsByEvent((prev) => ({
          ...prev,
          [ev.id]: {
            kind: "swiss_registration",
            targetId: res.data.resourceId,
            eventId: ev.id,
          },
        }));
        toast.success(`Registered for ${ev.title}.`);
        setSelectedEvent(null);
        await refreshAfterEventMutation();
      } else {
        toast.error(
          res.status === "fail"
            ? (Object.values(res.data)[0] ?? "Couldn’t register for event.")
            : res.message,
        );
      }
    } catch {
      toast.error("Couldn’t reach the server to register.");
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
        toast.success(`Cancelled entry for ${title}.`);
        await refreshAfterEventMutation(limitedEventId);
      } else {
        toast.error(
          res.status === "fail"
            ? (Object.values(res.data)[0] ?? "Couldn’t cancel entry.")
            : res.message,
        );
      }
    } catch {
      toast.error("Couldn’t reach the server to cancel entry.");
    } finally {
      setBusyId(null);
    }
  };

  const tzLabel = useMemo(() => localTimezoneLabel(), []);
  const selectedHold = selectedEvent ? holdsByEvent[selectedEvent.id] : undefined;
  const isModalBusy = Boolean(selectedEvent && busyId === selectedEvent.id);

  return (
    <div className={s.page}>
      {featuredEvent && (
        <EventHeroBanner
          event={featuredEvent.event}
          phase={featuredEvent.phase}
          entered={Boolean(holdsByEvent[featuredEvent.event.id])}
          onOpenEvent={(ev) => setSelectedEvent(ev)}
        />
      )}

      <div className={s.calToolbar}>
        <div className={s.calNav}>
          <button
            type="button"
            className={s.navIconBtn}
            aria-label="Previous week"
            onClick={() => setWeekOffset((w) => w - 1)}
          >
            <ChevronLeft size={16} aria-hidden="true" />
          </button>
          <h2 className={s.weekRangeLabel}>{formatWeekRange(weekMonday)}</h2>
          <button
            type="button"
            className={s.navIconBtn}
            aria-label="Next week"
            disabled={weekOffset >= 1}
            onClick={() => setWeekOffset((w) => Math.min(1, w + 1))}
          >
            <ChevronRight size={16} aria-hidden="true" />
          </button>
          {weekOffset !== 0 && (
            <button
              type="button"
              className={s.todayBtn}
              onClick={() => setWeekOffset(0)}
            >
              Today
            </button>
          )}
        </div>
        <span className={s.tzLabel}>{tzLabel}</span>
      </div>

      {!isDemo && calendarQuery.isPending ? (
        <LoadingState label="Loading weekly schedule…">
          <LoadingShape width={280} height={40} />
        </LoadingState>
      ) : !isDemo && calendarQuery.isError ? (
        <EmptyState title="Schedule unavailable" />
      ) : (
        <div className={s.calendarGrid} role="region" aria-label="Weekly event calendar">
          {weekDays.map((day) => {
            const list = eventsByDay.get(day.key) ?? [];
            return (
              <section
                key={day.key}
                className={s.dayColumn}
                data-today={day.isToday ? "true" : "false"}
                aria-label={`${day.weekdayShort} ${day.dayNum}`}
              >
                <header className={s.dayHeader}>
                  <span className={s.dayName}>{day.weekdayShort}</span>
                  <span className={s.dayDate}>{day.dayNum}</span>
                </header>
                <div className={s.dayEvents}>
                  {list.length === 0 ? (
                    <p className={s.dayEmpty}>No events</p>
                  ) : (
                    list.map((ev) => {
                      const phase = eventPhase(ev, nowMs);
                      const entered = Boolean(holdsByEvent[ev.id]);
                      return (
                        <button
                          key={ev.id}
                          type="button"
                          className={s.eventCell}
                          data-state={phase}
                          onClick={(e) => {
                            returnFocusRef.current = e.currentTarget;
                            setSelectedEvent(ev);
                          }}
                        >
                          <span className={s.eventCellTop}>
                            <span className={s.eventTime}>
                              {formatLocalTime(ev.startsAt)}
                            </span>
                            {entered ? (
                              <span className={s.eventEnteredTag}>Entered</span>
                            ) : phase === "open" ? (
                              <span
                                className={s.eventLiveDot}
                                aria-label="Open now"
                              />
                            ) : null}
                          </span>
                          <span className={s.eventTitle}>
                            {compactCellTitle(ev.title)}
                          </span>
                          <span className={s.eventMeta}>
                            {phase === "open" ? (
                              "Open now"
                            ) : phase === "full" ? (
                              "Table full"
                            ) : (
                              <EventEntryDisplay event={ev} compact />
                            )}
                          </span>
                        </button>
                      );
                    })
                  )}
                </div>
              </section>
            );
          })}
        </div>
      )}

      <SplitStageDialog
        open={selectedEvent !== null}
        title={selectedEvent?.title ?? "Event"}
        onClose={() => setSelectedEvent(null)}
        busy={isModalBusy}
        showCloseButton={false}
        returnFocusRef={returnFocusRef}
        backdropArtUrl={selectedShowcase.artUrl}
        showcaseBadge={
          selectedEvent && selectedPhase !== "open" ? (
            selectedPhase === "full" ? (
              <span className={s.fullPill}>Table full</span>
            ) : selectedPhase === "upcoming" ? (
              <span className={s.upcomingPill}>Upcoming</span>
            ) : (
              <span className={s.endedPill}>Completed</span>
            )
          ) : null
        }
        showcase={
          selectedEvent ? <EventShowcaseChamber event={selectedEvent} /> : null
        }
      >
        {selectedEvent && (() => {
          const limited = isLimitedEvent(selectedEvent);
          const isSealed =
            selectedEvent.formatKey === "sealed" ||
            selectedEvent.eventKind.includes("sealed");
          const requiredPacks = selectedEvent.requiredProductQty;
          const hasPackEntry = limited && requiredPacks > 0;
          const clampedOwned = Math.min(ownedPacksUsed, requiredPacks);
          const supplyPacksNeeded = Math.max(0, requiredPacks - clampedOwned);
          const supplyPacksCoins = supplyPacksNeeded * DEFAULT_SUPPLY_PACK_COINS;
          const totalCoinsDue = selectedEvent.entryCoins + supplyPacksCoins;
          const setName = setDisplayName(selectedEvent.setCode);
          const poolPerPlayer = Math.max(
            0,
            selectedEvent.entryCoins - selectedEvent.burnCoins,
          );
          const podPool = poolPerPlayer * 8;
          const firstPrize = Math.round(podPool * 0.5);
          const secondPrize = Math.round(podPool * 0.25);

          return (
            <div className={s.modalPane}>
              <div className={s.modalHead}>
                <h2 className={s.modalTitle}>{selectedEvent.title}</h2>
                <p className={s.modalSubtitle}>
                  {hasPackEntry
                    ? `${setName ? `${setName} · ` : ""}${
                        isSealed
                          ? "Keep every card you open"
                          : "Keep every card you draft"
                      }`
                    : `${formatDisplayName(selectedEvent.formatKey)}${
                        selectedEvent.commanderBracket !== null
                          ? ` · Bracket ${selectedEvent.commanderBracket}`
                          : ""
                      } · ${formatFullLocalStart(selectedEvent.startsAt)}`}
                </p>
              </div>

              {hasPackEntry && selectedPhase === "open" && !selectedHold && (
                <div className={s.packControlCard}>
                  <div className={s.packControlCopy}>
                    <span className={s.packControlTitle}>
                      Use your own packs
                    </span>
                    <span className={s.packControlHint}>
                      {setName
                        ? `${setName} ${productDisplayName(
                            selectedEvent.requiredProductKind ?? "play_booster",
                            requiredPacks,
                          )}`
                        : productDisplayName(
                            selectedEvent.requiredProductKind ?? "play_booster",
                            requiredPacks,
                          )}
                    </span>
                  </div>
                  <div className={s.pillStepper}>
                    <button
                      type="button"
                      className={s.pillStepBtn}
                      aria-label="Use fewer of your own packs"
                      disabled={clampedOwned <= 0 || isModalBusy}
                      onClick={() =>
                        setOwnedPacksUsed((n) => Math.max(0, n - 1))
                      }
                    >
                      −
                    </button>
                    <span className={s.pillStepVal}>
                      {clampedOwned} / {requiredPacks}
                    </span>
                    <button
                      type="button"
                      className={s.pillStepBtn}
                      aria-label="Use more of your own packs"
                      disabled={clampedOwned >= requiredPacks || isModalBusy}
                      onClick={() =>
                        setOwnedPacksUsed((n) =>
                          Math.min(requiredPacks, n + 1),
                        )
                      }
                    >
                      +
                    </button>
                  </div>
                </div>
              )}

              <dl className={s.summaryCard}>
                <div className={s.summaryRow}>
                  <dt>Entry fee</dt>
                  <dd className={s.summaryVal}>
                    <InlineCoin amount={selectedEvent.entryCoins} />
                  </dd>
                </div>
                {hasPackEntry && supplyPacksNeeded > 0 && (
                  <div className={s.summaryRow}>
                    <dt>
                      {supplyPacksNeeded}×{" "}
                      {supplyPacksNeeded === 1
                        ? "Pack from Supply"
                        : "Packs from Supply"}
                    </dt>
                    <dd className={s.summaryVal}>
                      <InlineCoin amount={supplyPacksCoins} />
                    </dd>
                  </div>
                )}
                <div className={s.summaryRow}>
                  <dt>{limited ? "Prizes (3–0 / 2–1)" : "Prizes"}</dt>
                  <dd className={s.summaryVal}>
                    {limited && podPool > 0 ? (
                      <>
                        <InlineCoin amount={firstPrize} />
                        <span>/</span>
                        <span>{secondPrize.toLocaleString()}</span>
                      </>
                    ) : selectedEvent.entryCoins > 0 ? (
                      <span>
                        {Math.round(
                          (poolPerPlayer / selectedEvent.entryCoins) * 100,
                        )}
                        % of entry pool
                      </span>
                    ) : (
                      <span>Standard payout</span>
                    )}
                  </dd>
                </div>
                {selectedPhase === "open" && !selectedHold && (
                  <div className={s.summaryTotalRow}>
                    <dt>Total due</dt>
                    <dd className={s.summaryVal}>
                      <InlineCoin amount={totalCoinsDue} />
                    </dd>
                  </div>
                )}
              </dl>

              {(selectedPhase === "open" || selectedPhase === "full") &&
                limited &&
                selectedLimitedId &&
                !isDemo && (
                  <div className={s.summaryCard}>
                    <span className={s.modalSectionLabel}>
                      Pod roster
                      {rosterQuery.data
                        ? ` (${rosterQuery.data.seats.length})`
                        : ""}
                    </span>
                    {rosterQuery.isPending ? (
                      <LoadingShape width={180} height={24} />
                    ) : rosterQuery.data &&
                      rosterQuery.data.seats.length > 0 ? (
                      <ul className={s.rosterList}>
                        {rosterQuery.data.seats.map((seat) => (
                          <li key={seat.seatIndex} className={s.rosterRow}>
                            <span
                              className={seat.isSelf ? s.rosterSelf : undefined}
                            >
                              Seat {seat.seatIndex + 1} · {seat.seatLabel}
                              {seat.isSelf ? " (You)" : ""}
                            </span>
                            <span>{seat.dropped ? "Dropped" : "Ready"}</span>
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <span className={s.tzLabel}>No players seated yet.</span>
                    )}
                  </div>
                )}

              {selectedPhase === "open" && !limited && !selectedHold && (
                <div className={s.modalSection}>
                  <SelectMenu
                    label="Collection deck"
                    value={selectedDeckId}
                    options={
                      eligibleDecks.length > 0
                        ? eligibleDecks.map((d) => ({
                            value: d.id,
                            label: d.name,
                          }))
                        : [
                            {
                              value: "",
                              label: `No ${formatDisplayName(selectedEvent.formatKey)} collection decks`,
                            },
                          ]
                    }
                    disabled={eligibleDecks.length === 0}
                    onValueChange={setSelectedDeckId}
                  />
                </div>
              )}

              <div className={s.modalFooter}>
                {selectedHold ? (
                  <ActionButton
                    emphasis="neutral"
                    pending={isModalBusy}
                    onClick={() =>
                      void cancelHold(
                        selectedHold,
                        selectedEvent.title,
                        selectedEvent.limitedEventId,
                      )
                    }
                  >
                    Cancel entry
                  </ActionButton>
                ) : selectedPhase === "open" ? (
                  limited ? (
                    <button
                      type="button"
                      className={s.modalPrimaryBtn}
                      disabled={
                        isModalBusy || isDemo || !selectedEvent.limitedEventId
                      }
                      onClick={() => void enrollLimited(selectedEvent)}
                    >
                      {isModalBusy ? (
                        "Joining…"
                      ) : (
                        <>
                          <span>
                            Join for {totalCoinsDue.toLocaleString()}
                          </span>
                          <img
                            src={COIN}
                            alt=""
                            className={s.inlineCoinImg}
                          />
                        </>
                      )}
                    </button>
                  ) : (
                    <button
                      type="button"
                      className={s.modalPrimaryBtn}
                      disabled={
                        isModalBusy ||
                        isDemo ||
                        !selectedEvent.swissTournamentId ||
                        !selectedDeckId
                      }
                      onClick={() => void registerSwiss(selectedEvent)}
                    >
                      {isModalBusy ? (
                        "Joining…"
                      ) : (
                        <>
                          <span>
                            Join for {totalCoinsDue.toLocaleString()}
                          </span>
                          <img
                            src={COIN}
                            alt=""
                            className={s.inlineCoinImg}
                          />
                        </>
                      )}
                    </button>
                  )
                ) : selectedPhase === "full" ? (
                  <button
                    type="button"
                    className={s.modalPrimaryBtn}
                    disabled
                  >
                    Table full
                  </button>
                ) : selectedPhase === "upcoming" ? (
                  <EventCountdown startsAt={selectedEvent.startsAt} />
                ) : (
                  <span className={s.tzLabel}>Event has ended</span>
                )}
                <button
                  type="button"
                  className={s.modalCancelLink}
                  disabled={isModalBusy}
                  onClick={() => setSelectedEvent(null)}
                >
                  {selectedPhase === "open" && !selectedHold
                    ? "Cancel"
                    : "Close"}
                </button>
              </div>
            </div>
          );
        })()}
      </SplitStageDialog>
    </div>
  );
}
