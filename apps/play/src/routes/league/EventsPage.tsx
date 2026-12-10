import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import NumberFlow, { NumberFlowGroup } from "@number-flow/react";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { CoinPayoutRowsView } from "../events/PrizeBreakdown";
import * as prizeCss from "../events/prize-breakdown.css";
import {
  computeCoinPayoutRows,
  type PayoutModelKind,
} from "../events/tables-types";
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
  QuantityStepper,
  SelectMenu,
  SplitStageDialog,
  toast,
  useAllowsControlMotion,
} from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer, useDeckLibrary } from "../../data/account";
import { refreshEconomyQueries } from "../../data/economy-cache";
import {
  friendlyErrorMessage,
  friendlyFailMessage,
} from "../../lib/friendly-errors";
import { formatCoinText } from "../../lib/coin-text";
import {
  buildUpcomingCollectionCalendar,
  formatEventEntrySummary,
  setDisplayName,
  SYSTEM_EVENT_OPEN_WINDOW_MS,
  type CollectionCalendarEvent,
} from "../../league/event-calendar";
import { StageEmpty } from "../../components/StageEmpty";
import { SealedPreviewStage, stageStyles } from "../../components/stage";
import { CardFace } from "../cards/CardFace";
import {
  CardZoomOverlay,
  computeCardZoomOrigin,
  type CardZoomOrigin,
} from "../cards/CardZoomOverlay";
import { BannerCursorTrail } from "../market/BannerCursorTrail";
import { COIN_ICON_SRC as COIN } from "../../lib/coin-asset";
import {
  useFormatShowcaseCard,
  useSetShowcaseArt,
} from "../packs/pack-assets";
import { limitedOwnershipLabel } from "../events/tables-types";
import * as s from "./events.css";

const EMPTY_DECK_VALUE = "__no_eligible_deck__";

export type EventPhase = "open" | "running" | "full" | "upcoming" | "ended";

export type DisplayEvent = {
  id: string;
  title: string;
  eventKind: string;
  formatKey: string;
  setCode: string | null;
  setName: string | null;
  spoilerPackMix: readonly string[] | null;
  flightLabel: string | null;
  commanderBracket: number | null;
  startsAt: string;
  lobbyExpiresAt: string | null;
  state: string;
  unifiedEventId: string | null;
  limitedEventId: string | null;
  swissTournamentId: string | null;
  maxPlayers: number;
  participantCount: number;
  myParticipantId: string | null;
  myOwnedPacks: number;
  entryCoins: number;
  burnCoins: number;
  houseBonusCoins: number;
  houseBonusMaxPlayers: number;
  requiredProductKind: string | null;
  requiredProductQty: number;
  entrySummary: string;
};

export type ActiveHold = {
  kind: "unified_event" | "limited_enrollment" | "swiss_registration";
  targetId: string;
  eventId: string;
};

const FORMAT_FALLBACK_SET: Record<string, string> = {
  draft: "FDN",
  sealed: "FDN",
  standard: "FDN",
  modern: "MH3",
  pauper: "ISD",
  premodern: "ODY",
  legacy: "EMA",
  vintage: "VMA",
  pioneer: "THS",
  commander: "CMM",
  "canadian-highlander": "CMM",
  future: "FDN",
  tlr: "ISD",
};

function scryfallFormatForKey(formatKey: string): string {
  return formatKey.trim().toLowerCase();
}

export type EventShowcaseMedia = {
  readonly isSettled: boolean;
  readonly artUrl: string | null;
  readonly faceUrl: string | null;
  readonly cardName: string | null;
};

function useEventShowcaseMedia(event: DisplayEvent | null): EventShowcaseMedia {
  const isLimitedOrSet = Boolean(
    event && (isLimitedEvent(event) || event.setCode),
  );
  const resolvedSetCode =
    event && isLimitedOrSet ? effectiveSetCode(event) : null;
  const scryfallSetCode =
    resolvedSetCode === "CHAOS" ? "FDN" : resolvedSetCode;
  const setShowcase = useSetShowcaseArt(scryfallSetCode, isLimitedOrSet);
  const scryfallFormat =
    event && !isLimitedOrSet ? scryfallFormatForKey(event.formatKey) : null;
  const formatCard = useFormatShowcaseCard(
    scryfallFormat,
    Boolean(event && !isLimitedOrSet),
  );

  if (!event) {
    return { isSettled: true, artUrl: null, faceUrl: null, cardName: null };
  }
  if (isLimitedOrSet) {
    return {
      isSettled: setShowcase.isSettled,
      artUrl: setShowcase.artUrl,
      faceUrl: setShowcase.commanderCardUrl ?? setShowcase.dropCardUrls[0] ?? null,
      cardName: setDisplayName(resolvedSetCode),
    };
  }
  return {
    isSettled: formatCard.isSettled,
    artUrl: formatCard.artUrl,
    faceUrl: formatCard.faceUrl,
    cardName: formatCard.name,
  };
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

const FORMAT_DISPLAY_NAMES: Record<string, string> = {
  "canadian-highlander": "Canadian Highlander",
  "pre-fire-modern": "Pre-FIRE Modern",
  tlr: "Tiny Leaders Reborn",
  oldschool: "Old School 93/94",
  predh: "PreDH",
  paupercommander: "Pauper Commander",
  duel: "Duel Commander",
  penny: "Penny Dreadful",
  future: "Future Standard",
};

function formatDisplayName(formatKey: string): string {
  const normalized = formatKey.trim().toLowerCase();
  const explicit = FORMAT_DISPLAY_NAMES[normalized];
  if (explicit) return explicit;
  return formatKey
    .split(/[-_\s]+/)
    .filter(Boolean)
    .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
    .join(" ");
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

function limitedOwnershipInfo(ev: DisplayEvent): string | null {
  if (!isLimitedEvent(ev)) return null;
  return limitedOwnershipLabel(
    ev.requiredProductQty > 0 ? "keeper" : "system_phantom",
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
  const ownership = limitedOwnershipInfo(event);
  const setLabel = setDisplayName(event.setCode);
  const packPrefix = hasPacks
    ? compact
      ? `${event.requiredProductQty}× packs`
      : `${event.requiredProductQty}× ${
          setLabel ? `${setLabel} ` : ""
        }${productDisplayName(event.requiredProductKind!, event.requiredProductQty)}`
    : null;

  if (!packPrefix && event.entryCoins <= 0) {
    return <span>{ownership ? `${ownership} · Free` : "Free entry"}</span>;
  }
  return (
    <>
      {compact && ownership && <span>{ownership} ·</span>}
      {packPrefix && <span>{packPrefix}</span>}
      {packPrefix && event.entryCoins > 0 && <span>+</span>}
      {event.entryCoins > 0 && <InlineCoin amount={event.entryCoins} />}
    </>
  );
}

function eventExpiresIso(ev: DisplayEvent): string {
  if (ev.lobbyExpiresAt) return ev.lobbyExpiresAt;
  const startMs = Date.parse(ev.startsAt);
  if (Number.isFinite(startMs)) {
    return new Date(startMs + SYSTEM_EVENT_OPEN_WINDOW_MS).toISOString();
  }
  return ev.startsAt;
}

function eventPhase(ev: DisplayEvent, nowMs: number): EventPhase {
  const state = ev.state.toLowerCase();
  if (state === "full" || state === "filled" || state === "starting") {
    return "full";
  }
  if (state === "running" || state === "drafting" || state === "deckbuilding") {
    return "running";
  }
  if (
    state === "completed" ||
    state === "canceled" ||
    state === "cancelled" ||
    state === "finished" ||
    state === "expired"
  ) {
    return "ended";
  }
  const startMs = Date.parse(ev.startsAt);
  const explicitExpiresMs = ev.lobbyExpiresAt
    ? Date.parse(ev.lobbyExpiresAt)
    : NaN;
  const expiresMs = Number.isFinite(explicitExpiresMs)
    ? explicitExpiresMs
    : Number.isFinite(startMs)
      ? startMs + SYSTEM_EVENT_OPEN_WINDOW_MS
      : NaN;

  if (state === "open" || state === "registering" || state === "lobby") {
    if (Number.isFinite(expiresMs) && expiresMs <= nowMs) return "ended";
    if (ev.maxPlayers > 0 && ev.participantCount >= ev.maxPlayers) {
      return "full";
    }
    return "open";
  }
  if (Number.isFinite(expiresMs) && expiresMs <= nowMs) {
    return "ended";
  }
  if (Number.isFinite(startMs) && startMs <= nowMs) {
    return "open";
  }
  return "upcoming";
}

function mapServerOccurrence(o: CollectionCalendarOccurrence): DisplayEvent {
  const entryCoins = o.entryCoins ?? 0;
  const burnCoins = o.burnCoins ?? 0;
  const houseBonusCoins = o.houseBonusCoins ?? 0;
  const houseBonusMaxPlayers = o.houseBonusMaxPlayers ?? 64;
  const requiredProductKind = o.requiredProductKind ?? null;
  const requiredProductQty = o.requiredProductQty ?? 0;
  return {
    id: o.id,
    title: o.title,
    eventKind: o.eventKind,
    formatKey: o.formatKey,
    setCode: o.setCode,
    setName: o.setName ?? null,
    spoilerPackMix: o.spoilerPackMix ?? null,
    flightLabel: o.flightLabel ?? null,
    commanderBracket: o.commanderBracket ?? null,
    startsAt: o.startsAt,
    lobbyExpiresAt: o.lobbyExpiresAt ?? null,
    state: o.state,
    unifiedEventId: o.unifiedEventId ?? null,
    limitedEventId: o.limitedEventId,
    swissTournamentId: o.swissTournamentId,
    maxPlayers: o.maxPlayers ?? 64,
    participantCount: o.participantCount ?? 0,
    myParticipantId: o.myParticipantId ?? null,
    myOwnedPacks: o.myOwnedPacks ?? 0,
    entryCoins,
    burnCoins,
    houseBonusCoins,
    houseBonusMaxPlayers,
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
  lobbyExpiresAt: string | null = null,
): DisplayEvent {
  const limited =
    ev.kind.includes("draft") ||
    ev.kind.includes("sealed") ||
    ev.kind.includes("two_headed_giant");
  const startMs = Date.parse(ev.startsAtIso);
  const resolvedExpires =
    lobbyExpiresAt ??
    (Number.isFinite(startMs)
      ? new Date(startMs + SYSTEM_EVENT_OPEN_WINDOW_MS).toISOString()
      : null);
  return {
    id: ev.idempotencyKey,
    title: ev.title,
    eventKind: ev.kind,
    formatKey: ev.formatKey,
    setCode: ev.setCode,
    setName: setDisplayName(ev.setCode),
    spoilerPackMix: null,
    flightLabel: ev.flightLabel,
    commanderBracket: ev.commanderBracket,
    startsAt: ev.startsAtIso,
    lobbyExpiresAt: resolvedExpires,
    state,
    unifiedEventId: allowIds ? ev.idempotencyKey : null,
    limitedEventId: allowIds && limited ? ev.idempotencyKey : null,
    swissTournamentId: allowIds && !limited ? ev.idempotencyKey : null,
    maxPlayers: limited ? 8 : 64,
    participantCount: 0,
    myParticipantId: null,
    myOwnedPacks: allowIds ? ev.requiredProductQty : 0,
    entryCoins: ev.entryCoins,
    burnCoins: ev.burnCoins,
    houseBonusCoins: ev.houseBonusCoins,
    houseBonusMaxPlayers: 64,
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
  const delta = Math.ceil(Math.max(0, targetMs - nowMs) / 1000);
  const days = Math.floor(delta / 86400);
  const hours = Math.floor((delta % 86400) / 3600);
  const minutes = Math.floor((delta % 3600) / 60);
  const seconds = delta % 60;
  return { days, hours, minutes, seconds };
}

function EventCountdown({
  startsAt,
  label = "Opens in",
  hideZeroHours = false,
  onZero,
}: {
  startsAt: string;
  label?: string;
  hideZeroHours?: boolean;
  onZero?: () => void;
}): ReactElement {
  const targetMs = useMemo(() => {
    const parsed = Date.parse(startsAt);
    return Number.isFinite(parsed) ? parsed : Date.now();
  }, [startsAt]);

  const onZeroRef = useRef(onZero);
  onZeroRef.current = onZero;
  const firedZeroRef = useRef(false);

  const [rem, setRem] = useState(() => computeRemaining(targetMs, Date.now()));

  useEffect(() => {
    firedZeroRef.current = false;
    const tick = () => {
      const now = Date.now();
      const next = computeRemaining(targetMs, now);
      setRem(next);
      if (!firedZeroRef.current && now >= targetMs) {
        firedZeroRef.current = true;
        onZeroRef.current?.();
      }
    };
    tick();
    const timer = window.setInterval(tick, 1000);
    return () => window.clearInterval(timer);
  }, [targetMs]);

  const showHours = !hideZeroHours || rem.days > 0 || rem.hours > 0;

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
          {showHours && (
            <>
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
            </>
          )}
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
  onCountdownZero,
}: {
  event: DisplayEvent;
  phase: EventPhase;
  entered: boolean;
  onOpenEvent: (ev: DisplayEvent) => void;
  onCountdownZero: () => void;
}): ReactElement {
  const bannerRef = useRef<HTMLDivElement>(null);
  const bannerImgRef = useRef<HTMLImageElement>(null);
  const bannerMedia = useEventShowcaseMedia(event);
  const bannerArtUrl = bannerMedia.artUrl;
  const [artLoaded, setArtLoaded] = useState(false);

  useEffect(() => {
    const img = bannerImgRef.current;
    if (bannerArtUrl && img && img.complete && img.naturalWidth > 0) {
      setArtLoaded(true);
    } else {
      setArtLoaded(false);
    }
  }, [bannerArtUrl]);

  return (
    <div ref={bannerRef} className={s.banner}>
      {bannerArtUrl && (
        <img
          ref={bannerImgRef}
          className={s.bannerBackdropArt}
          data-loaded={artLoaded ? "true" : "false"}
          src={bannerArtUrl}
          alt=""
          aria-hidden="true"
          onLoad={() => setArtLoaded(true)}
          onError={() => setArtLoaded(false)}
        />
      )}
      <BannerCursorTrail hostRef={bannerRef} className={s.bannerTrailCanvas} />

      <div className={s.bannerIconWrap} aria-hidden="true">
        <span className={s.bannerIconBadge}>
          <Calendar className={s.bannerIcon} strokeWidth={1.8} />
        </span>
      </div>

      <div className={s.bannerCopy}>
        <h1 className={s.bannerTitle}>{event.title}</h1>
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
        {phase === "open" ? (
          <>
            <EventCountdown
              startsAt={eventExpiresIso(event)}
              label="Closes in"
              hideZeroHours
              onZero={onCountdownZero}
            />
            <button
              type="button"
              className={stageStyles.primaryPillAction}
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
          </>
        ) : phase === "full" || phase === "running" ? (
          <button
            type="button"
            className={stageStyles.primaryPillAction}
            disabled={phase === "full" && !entered}
            onClick={() => onOpenEvent(event)}
          >
            {phase === "running" ? (
              "View event"
            ) : entered ? (
              <>
                <Check size={16} strokeWidth={2.5} aria-hidden="true" />
                <span>Entered</span>
              </>
            ) : (
              "Join event"
            )}
          </button>
        ) : (
          <EventCountdown
            startsAt={event.startsAt}
            onZero={onCountdownZero}
          />
        )}
      </div>
    </div>
  );
}

function EventShowcaseChamber({
  event,
  media,
}: {
  event: DisplayEvent;
  media: EventShowcaseMedia;
}): ReactElement {
  const code = effectiveSetCode(event);
  const limited = isLimitedEvent(event);
  const cardHostRef = useRef<HTMLDivElement>(null);
  const [cardZoomed, setCardZoomed] = useState(false);
  const [cardLifted, setCardLifted] = useState(false);
  const [cardZoomOrigin, setCardZoomOrigin] = useState<CardZoomOrigin | null>(
    null,
  );

  useEffect(() => {
    setCardZoomed(false);
    setCardLifted(false);
  }, [event.id, media.faceUrl]);

  if (limited) {
    const packSetCode = code === "CHAOS" ? "FDN" : code;
    const packSetName =
      event.setName ?? setDisplayName(code) ?? formatDisplayName(event.formatKey);
    return (
      <div className={s.modalShowcase}>
        <SealedPreviewStage
          setCode={packSetCode}
          setName={packSetName}
          title={event.title}
          productLine={productLineForEvent(event)}
          artUrl={media.artUrl}
          size={280}
          framed={false}
        />
      </div>
    );
  }

  const cardDisplayName = media.cardName ?? formatDisplayName(event.formatKey);
  const canZoomCard = Boolean(media.faceUrl);
  const openCardZoom = (): void => {
    if (!canZoomCard || !cardHostRef.current) return;
    setCardZoomOrigin(
      computeCardZoomOrigin(cardHostRef.current.getBoundingClientRect()),
    );
    setCardLifted(true);
    setCardZoomed(true);
  };

  return (
    <div className={s.modalShowcase}>
      <div
        ref={cardHostRef}
        className={s.modalCardFrame}
        role={canZoomCard ? "button" : undefined}
        tabIndex={canZoomCard ? 0 : undefined}
        aria-label={canZoomCard ? `Inspect ${cardDisplayName}` : undefined}
        onClick={canZoomCard ? openCardZoom : undefined}
        onKeyDown={
          canZoomCard
            ? (e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  openCardZoom();
                }
              }
            : undefined
        }
        style={{
          cursor: canZoomCard ? "zoom-in" : undefined,
          opacity: cardLifted ? 0 : 1,
          pointerEvents: cardLifted ? "none" : undefined,
        }}
      >
        {media.faceUrl ? (
          <CardFace
            url={media.faceUrl}
            name={cardDisplayName}
            interactiveFoil
            hideFinishTag
            loading="eager"
          />
        ) : !media.isSettled ? (
          <LoadingShape width={190} height={266} />
        ) : (
          <CardFace
            url={null}
            name={formatDisplayName(event.formatKey)}
            hideFinishTag
          />
        )}
      </div>
      <CardZoomOverlay
        card={
          cardZoomed && media.faceUrl
            ? { url: media.faceUrl, name: cardDisplayName }
            : null
        }
        origin={cardZoomOrigin}
        portalTarget={cardHostRef.current?.closest("dialog") ?? null}
        onClose={() => setCardZoomed(false)}
        onExitComplete={() => setCardLifted(false)}
      />
    </div>
  );
}

/**
 * League Events: top active/next-up atmospheric hero banner paired with a
 * full-width Mon-Sun weekly calendar and SplitStageDialog event inspection.
 */
export function EventsPage(): ReactElement {
  const navigate = useNavigate();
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

  const allowsMotion = useAllowsControlMotion();
  const [weekNav, setWeekNav] = useState<{ offset: number; direction: 1 | -1 }>({
    offset: 0,
    direction: 1,
  });
  const weekOffset = weekNav.offset;
  const weekDirection = weekNav.direction;
  const jumpWeek = useCallback((nextOffset: number) => {
    setWeekNav((prev) => {
      const clamped = Math.min(1, nextOffset);
      if (clamped === prev.offset) return prev;
      return {
        offset: clamped,
        direction: clamped > prev.offset ? 1 : -1,
      };
    });
  }, []);
  const [selectedEventSnapshot, setSelectedEventSnapshot] =
    useState<DisplayEvent | null>(null);
  const [selectedDeckId, setSelectedDeckId] = useState<string>("");
  const [ownedPacksUsed, setOwnedPacksUsed] = useState(0);
  const [busyId, setBusyId] = useState<string | null>(null);

  useEffect(() => {
    setOwnedPacksUsed(0);
  }, [selectedEventSnapshot?.id]);
  const [holdsByEvent, setHoldsByEvent] = useState<Record<string, ActiveHold>>(
    {},
  );
  const returnFocusRef = useRef<HTMLButtonElement | null>(null);

  const todayDate = useMemo(() => new Date(nowMs), [nowMs]);
  const todayKey = useMemo(() => localDateKey(todayDate), [todayDate]);
  const currentWeekMonday = useMemo(
    () => startOfLocalWeek(todayDate, 0),
    [todayDate],
  );
  const weekMonday = useMemo(
    () => startOfLocalWeek(todayDate, weekOffset),
    [todayDate, weekOffset],
  );
  const calendarWindow = useMemo(() => {
    // Preload previous, current, and next week in one stable window so jumping
    // between adjacent weeks never triggers a loading flicker.
    const defaultFromMs = currentWeekMonday.getTime() - 8 * 86_400_000;
    const fromMs = Math.min(defaultFromMs, weekMonday.getTime() - 86_400_000);
    const rawUntilMs = Math.max(
      currentWeekMonday.getTime() + 15 * 86_400_000,
      weekMonday.getTime() + 8 * 86_400_000,
    );
    const maxUntilMs = fromMs + 58 * 86_400_000;
    return {
      from: new Date(fromMs).toISOString(),
      until: new Date(Math.min(rawUntilMs, maxUntilMs)).toISOString(),
    };
  }, [currentWeekMonday, weekMonday]);

  const calendarQuery = useQuery({
    queryKey: [
      "collection-event-calendar",
      owner?.accountId,
      calendarWindow.from,
      calendarWindow.until,
    ],
    enabled: !!owner && !!services,
    placeholderData: keepPreviousData,
    staleTime: 30_000,
    refetchInterval: 60_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const res = await services.api.collectionEventCalendar(
        await ownerBearer(services, owner),
        calendarWindow,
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

  const handleCountdownZero = useCallback(() => {
    setNowMs(Date.now());
    if (!owner) return;
    void queries.invalidateQueries({
      queryKey: ["collection-event-calendar", owner.accountId],
    });
    void queries.invalidateQueries({
      queryKey: ["shell-active-system-event", owner.accountId],
    });
  }, [owner, queries]);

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
    const weekKeySet = new Set(weekDays.map((d) => d.key));
    if (!isDemo) {
      return serverEvents
        .filter((ev) => {
          const d = new Date(ev.startsAt);
          return !Number.isNaN(d.getTime()) && weekKeySet.has(localDateKey(d));
        })
        .sort((a, b) => Date.parse(a.startsAt) - Date.parse(b.startsAt));
    }

    const startUtc = new Date(weekMonday.getTime() - 86_400_000);
    const generatedRaw = buildUpcomingCollectionCalendar(
      utcDateKey(startUtc),
      10,
    );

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
    if (
      isDemo &&
      demoBannerMode !== "next" &&
      weekOffset === 0 &&
      inWeek.length > 0
    ) {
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
      const isDemoActive = ev.idempotencyKey === demoActiveKey;
      const state = isDemoActive
        ? demoBannerMode === "full"
          ? "full"
          : "open"
        : startMs + SYSTEM_EVENT_OPEN_WINDOW_MS <= nowMs
          ? "completed"
          : startMs <= nowMs
            ? "open"
            : "scheduled";
      const inRealWindow =
        startMs <= nowMs && nowMs < startMs + SYSTEM_EVENT_OPEN_WINDOW_MS;
      const demoExpires =
        isDemoActive && !inRealWindow
          ? new Date(nowMs + 24 * 60_000).toISOString()
          : null;
      return mapGeneratedEvent(ev, state, isDemo, demoExpires);
    });
  }, [
    weekMonday,
    weekDays,
    serverEvents,
    isDemo,
    demoBannerMode,
    weekOffset,
    todayDate,
    todayKey,
    nowMs,
  ]);

  const eventsByDay = useMemo(() => {
    const map = new Map<string, DisplayEvent[]>();
    for (const day of weekDays) map.set(day.key, []);
    for (const ev of weekEvents) {
      const key = localDateKey(new Date(ev.startsAt));
      map.get(key)?.push(ev);
    }
    return map;
  }, [weekDays, weekEvents]);

  // Featured banner event: active open/full event first, then running, otherwise next upcoming event.
  const featuredEvent = useMemo<{
    event: DisplayEvent;
    phase: EventPhase;
  } | null>(() => {
    const pool = !isDemo
      ? serverEvents
      : (() => {
            const raw = buildUpcomingCollectionCalendar(
              utcDateKey(new Date(currentWeekMonday.getTime() - 86_400_000)),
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
              const isDemoActive = ev.idempotencyKey === demoActiveKey;
              const state = isDemoActive
                ? demoBannerMode === "full"
                  ? "full"
                  : "open"
                : startMs + SYSTEM_EVENT_OPEN_WINDOW_MS <= nowMs
                  ? "completed"
                  : startMs <= nowMs
                    ? "open"
                    : "scheduled";
              const inRealWindow =
                startMs <= nowMs &&
                nowMs < startMs + SYSTEM_EVENT_OPEN_WINDOW_MS;
              const demoExpires =
                isDemoActive && !inRealWindow
                  ? new Date(nowMs + 24 * 60_000).toISOString()
                  : null;
              return mapGeneratedEvent(ev, state, isDemo, demoExpires);
            });
          })();

    const active = pool.find((ev) => {
      const p = eventPhase(ev, nowMs);
      return p === "open" || p === "full";
    });
    if (active) return { event: active, phase: eventPhase(active, nowMs) };

    const running = pool.find((ev) => eventPhase(ev, nowMs) === "running");
    if (running) return { event: running, phase: "running" };

    const upcoming = pool
      .filter(
        (ev) =>
          eventPhase(ev, nowMs) === "upcoming" &&
          Date.parse(ev.startsAt) > nowMs,
      )
      .sort((a, b) => Date.parse(a.startsAt) - Date.parse(b.startsAt))[0];

    return upcoming ? { event: upcoming, phase: "upcoming" } : null;
  }, [
    isDemo,
    demoBannerMode,
    serverEvents,
    currentWeekMonday,
    todayKey,
    nowMs,
  ]);

  // Keep open modal synchronized with live server/week updates (countdown zero, join/leave).
  const selectedEvent = useMemo<DisplayEvent | null>(() => {
    if (!selectedEventSnapshot) return null;
    return (
      serverEvents.find((ev) => ev.id === selectedEventSnapshot.id) ??
      weekEvents.find((ev) => ev.id === selectedEventSnapshot.id) ??
      (featuredEvent?.event.id === selectedEventSnapshot.id
        ? featuredEvent.event
        : null) ??
      selectedEventSnapshot
    );
  }, [selectedEventSnapshot, serverEvents, weekEvents, featuredEvent]);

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
    if (selectedEvent.myParticipantId && selectedEvent.unifiedEventId) return;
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

  // Prune stale local unified holds whenever the server confirms the user is no longer seated.
  useEffect(() => {
    if (serverEvents.length === 0) return;
    setHoldsByEvent((prev) => {
      let changed = false;
      const next = { ...prev };
      for (const ev of serverEvents) {
        const local = next[ev.id];
        if (local?.kind === "unified_event" && !ev.myParticipantId) {
          delete next[ev.id];
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  }, [serverEvents]);

  const ownedMatchingPacks = selectedEvent?.myOwnedPacks ?? 0;

  const selectedLimited = Boolean(selectedEvent && isLimitedEvent(selectedEvent));
  const selectedRequiredPacks = selectedEvent?.requiredProductQty ?? 0;
  const selectedMaxOwnedPacks = Math.min(selectedRequiredPacks, ownedMatchingPacks);
  const selectedClampedOwned = Math.min(ownedPacksUsed, selectedMaxOwnedPacks);
  const selectedSupplyPacksNeeded =
    selectedLimited && selectedRequiredPacks > 0
      ? Math.max(0, selectedRequiredPacks - selectedClampedOwned)
      : 0;
  const selectedSetCodeForQuote = selectedEvent
    ? effectiveSetCode(selectedEvent)
    : null;
  const selectedPhaseForQuote = selectedEvent
    ? eventPhase(selectedEvent, nowMs)
    : null;

  const liveSupplyPackQuoteQuery = useQuery({
    queryKey: [
      "event-live-supply-quote",
      owner?.accountId ?? "anon",
      selectedSetCodeForQuote ?? "none",
      selectedEvent?.requiredProductKind ?? "none",
      selectedSupplyPacksNeeded,
    ],
    enabled: Boolean(
      owner &&
        services &&
        !isDemo &&
        selectedEvent &&
        selectedPhaseForQuote === "open" &&
        selectedSupplyPacksNeeded > 0 &&
        selectedSetCodeForQuote &&
        selectedSetCodeForQuote !== "CHAOS",
    ),
    staleTime: 15_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !selectedSetCodeForQuote) return null;
      const token = await ownerBearer(services, owner);
      const shopRes = await services.api.supplyShop(
        token,
        selectedSetCodeForQuote,
        signal,
      );
      if (shopRes.status !== "success") return null;
      const pool = shopRes.data.pools[0];
      if (!pool) return null;
      const wantedKind = selectedEvent?.requiredProductKind ?? "";
      const product =
        pool.products.find(
          (p) =>
            p.packEquivalentUnits === 1 &&
            wantedKind.length > 0 &&
            (p.productLine.toLowerCase().includes(wantedKind.replace("_", " ")) ||
              p.skuKey.toLowerCase().includes(wantedKind)),
        ) ??
        pool.products.find((p) => p.packEquivalentUnits === 1) ??
        pool.products[0];
      if (!product) return null;
      const quoteRes = await services.api.supplyShopQuote(
        token,
        pool.poolId,
        product.id,
        selectedSupplyPacksNeeded,
        signal,
      );
      if (quoteRes.status !== "success" || !quoteRes.data.quote.total) {
        return null;
      }
      const parsed = Number(quoteRes.data.quote.total);
      return Number.isFinite(parsed) && parsed > 0 ? parsed : null;
    },
  });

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

  const selectedMedia = useEventShowcaseMedia(selectedEvent);
  const selectedArtUrl = selectedMedia.artUrl;

  const effectiveHoldFor = useCallback(
    (ev: DisplayEvent): ActiveHold | undefined => {
      const phase = eventPhase(ev, nowMs);
      if (phase !== "open" && phase !== "full") return undefined;
      if (ev.unifiedEventId) {
        if (ev.myParticipantId) {
          return {
            kind: "unified_event",
            targetId: ev.unifiedEventId,
            eventId: ev.id,
          };
        }
        const local = holdsByEvent[ev.id];
        return local?.kind === "unified_event" ? local : undefined;
      }
      return holdsByEvent[ev.id];
    },
    [holdsByEvent, nowMs],
  );

  const refreshAfterEventMutation = async (limitedId?: string | null) => {
    if (!owner || !services) return;
    await Promise.all([
      refreshEconomyQueries(queries, owner.accountId, services.api.origin),
      queries.invalidateQueries({
        queryKey: ["collection-event-calendar", owner.accountId],
      }),
      queries.invalidateQueries({
        queryKey: ["shell-active-system-event", owner.accountId],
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

  const joinUnifiedEvent = async (ev: DisplayEvent, packsToUse: number) => {
    if (!owner || !services || !ev.unifiedEventId) return;
    const limited = isLimitedEvent(ev);
    if (!limited && (!selectedDeckId || selectedDeckId === EMPTY_DECK_VALUE)) {
      return;
    }
    setBusyId(ev.id);
    try {
      const bearer = await ownerBearer(services, owner);
      let deckRevisionId: string | null = null;
      if (!limited) {
        const detail = await services.api.deck(bearer, selectedDeckId);
        if (detail.status !== "success" || !detail.data.revision) {
          toast.error("Save your deck before registering.");
          return;
        }
        deckRevisionId = detail.data.revision.id;
      }
      const res = await services.api.joinEventLobby(bearer, ev.unifiedEventId, {
        ...(deckRevisionId ? { deckRevisionId } : {}),
        ...(limited && packsToUse > 0 ? { ownedPacksToUse: packsToUse } : {}),
      });
      if (res.status === "success") {
        setHoldsByEvent((prev) => ({
          ...prev,
          [ev.id]: {
            kind: "unified_event",
            targetId: ev.unifiedEventId!,
            eventId: ev.id,
          },
        }));
        toast.success(`Entered ${ev.title}.`);
        await refreshAfterEventMutation(ev.limitedEventId);
      } else {
        toast.error(
          formatCoinText(
            res.status === "fail"
              ? friendlyFailMessage(res.data, "Couldn’t join event.")
              : friendlyErrorMessage(res.message, "Couldn’t join event."),
          ),
        );
      }
    } catch {
      toast.error("Couldn’t connect. Check your connection and try again.");
    } finally {
      setBusyId(null);
    }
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
          formatCoinText(
            res.status === "fail"
              ? friendlyFailMessage(res.data, "Couldn’t enroll in event.")
              : friendlyErrorMessage(res.message, "Couldn’t enroll in event."),
          ),
        );
      }
    } catch {
      toast.error("Couldn’t connect. Check your connection and try again.");
    } finally {
      setBusyId(null);
    }
  };

  const registerSwiss = async (ev: DisplayEvent) => {
    if (
      !owner ||
      !services ||
      !ev.swissTournamentId ||
      !selectedDeckId ||
      selectedDeckId === EMPTY_DECK_VALUE
    ) {
      return;
    }
    setBusyId(ev.id);
    try {
      const bearer = await ownerBearer(services, owner);
      const detail = await services.api.deck(bearer, selectedDeckId);
      if (detail.status !== "success" || !detail.data.revision) {
        toast.error("Save your deck before registering.");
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
        setSelectedEventSnapshot(null);
        await refreshAfterEventMutation();
      } else {
        toast.error(
          formatCoinText(
            res.status === "fail"
              ? friendlyFailMessage(res.data, "Couldn’t register for event.")
              : friendlyErrorMessage(res.message, "Couldn’t register for event."),
          ),
        );
      }
    } catch {
      toast.error("Couldn’t connect. Check your connection and try again.");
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
      const bearer = await ownerBearer(services, owner);
      const res =
        hold.kind === "unified_event"
          ? await services.api.leaveEventLobby(bearer, hold.targetId)
          : await services.api.cancelEventEntryHold(bearer, {
              kind: hold.kind,
              targetId: hold.targetId,
              requestId: crypto.randomUUID(),
            });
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
          formatCoinText(
            res.status === "fail"
              ? friendlyFailMessage(res.data, "Couldn’t cancel entry.")
              : friendlyErrorMessage(res.message, "Couldn’t cancel entry."),
          ),
        );
      }
    } catch {
      toast.error("Couldn’t connect. Check your connection and try again.");
    } finally {
      setBusyId(null);
    }
  };

  const tzLabel = useMemo(() => localTimezoneLabel(), []);
  const selectedHold = selectedEvent ? effectiveHoldFor(selectedEvent) : undefined;
  const isModalBusy = Boolean(selectedEvent && busyId === selectedEvent.id);

  return (
    <div className={s.page}>
      {featuredEvent && (
        <EventHeroBanner
          event={featuredEvent.event}
          phase={featuredEvent.phase}
          entered={Boolean(effectiveHoldFor(featuredEvent.event))}
          onOpenEvent={(ev) => setSelectedEventSnapshot(ev)}
          onCountdownZero={handleCountdownZero}
        />
      )}

      <div className={s.calToolbar}>
        <div className={s.calNav}>
          <button
            type="button"
            className={s.navIconBtn}
            aria-label="Previous week"
            onClick={() => jumpWeek(weekOffset - 1)}
          >
            <ChevronLeft size={16} aria-hidden="true" />
          </button>
          <div className={s.weekRangeSlot}>
            <AnimatePresence
              mode="popLayout"
              initial={false}
              custom={weekDirection}
            >
              <motion.h2
                key={weekMonday.getTime()}
                custom={weekDirection}
                className={s.weekRangeLabel}
                initial={
                  allowsMotion
                    ? { opacity: 0, x: weekDirection * 14 }
                    : false
                }
                animate={{ opacity: 1, x: 0 }}
                exit={
                  allowsMotion
                    ? { opacity: 0, x: weekDirection * -14 }
                    : { opacity: 0 }
                }
                transition={
                  allowsMotion
                    ? { duration: 0.22, ease: [0.22, 1, 0.36, 1] }
                    : { duration: 0 }
                }
              >
                {formatWeekRange(weekMonday)}
              </motion.h2>
            </AnimatePresence>
          </div>
          <button
            type="button"
            className={s.navIconBtn}
            aria-label="Next week"
            disabled={weekOffset >= 1}
            onClick={() => jumpWeek(weekOffset + 1)}
          >
            <ChevronRight size={16} aria-hidden="true" />
          </button>
          {weekOffset !== 0 && (
            <button
              type="button"
              className={s.todayBtn}
              onClick={() => jumpWeek(0)}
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
        <StageEmpty>
          <EmptyState title="Schedule unavailable" />
        </StageEmpty>
      ) : (
        <div
          className={s.calendarShell}
          role="region"
          aria-label="Weekly event calendar"
        >
          <AnimatePresence
            mode="popLayout"
            initial={false}
            custom={weekDirection}
          >
            <motion.div
              key={weekMonday.getTime()}
              custom={weekDirection}
              className={s.calendarGrid}
              variants={{
                enter: (dir: 1 | -1) =>
                  allowsMotion ? { opacity: 0, x: dir * 36 } : { opacity: 1, x: 0 },
                center: { opacity: 1, x: 0 },
                exit: (dir: 1 | -1) =>
                  allowsMotion ? { opacity: 0, x: dir * -36 } : { opacity: 0, x: 0 },
              }}
              initial="enter"
              animate="center"
              exit="exit"
              transition={
                allowsMotion
                  ? { duration: 0.24, ease: [0.22, 1, 0.36, 1] }
                  : { duration: 0 }
              }
            >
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
                          const entered = Boolean(effectiveHoldFor(ev));
                          return (
                            <button
                              key={ev.id}
                              type="button"
                              className={s.eventCell}
                              data-state={phase}
                              onClick={(e) => {
                                returnFocusRef.current = e.currentTarget;
                                setSelectedEventSnapshot(ev);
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
                                {ev.title}
                              </span>
                              <span className={s.eventMeta}>
                                {phase === "open" ? (
                                  "Open now"
                                ) : phase === "running" ? (
                                  "In progress"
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
            </motion.div>
          </AnimatePresence>
        </div>
      )}

      <LeagueEventModal
        selectedEvent={selectedEvent}
        selectedPhase={selectedPhase}
        selectedHold={selectedHold ?? null}
        selectedMedia={selectedMedia}
        selectedArtUrl={selectedArtUrl}
        isModalBusy={isModalBusy}
        isDemo={isDemo}
        returnFocusRef={returnFocusRef}
        ownedMatchingPacks={ownedMatchingPacks}
        ownedPacksUsed={ownedPacksUsed}
        onChangeOwnedPacksUsed={setOwnedPacksUsed}
        liveSupplyPackCoins={
          selectedPhase === "open" ? (liveSupplyPackQuoteQuery.data ?? null) : null
        }
        liveSupplyPackQuoting={liveSupplyPackQuoteQuery.isPending}
        eligibleDecks={eligibleDecks}
        selectedDeckId={selectedDeckId}
        onSelectDeckId={setSelectedDeckId}
        rosterPending={rosterQuery.isPending}
        rosterSeats={rosterQuery.data?.seats ?? null}
        onClose={() => setSelectedEventSnapshot(null)}
        onOpenEvent={(target) => {
          setSelectedEventSnapshot(null);
          navigate(`/events/${target}`);
        }}
        onCancelHold={(hold, title, limitedEventId) =>
          void cancelHold(hold, title, limitedEventId)
        }
        onJoin={(ev, clampedOwned) =>
          void (ev.unifiedEventId
            ? joinUnifiedEvent(ev, clampedOwned)
            : isLimitedEvent(ev)
              ? enrollLimited(ev)
              : registerSwiss(ev))
        }
        onCountdownZero={handleCountdownZero}
      />
    </div>
  );
}

export interface LeagueEventModalRosterSeat {
  seatIndex: number;
  seatLabel: string;
  isSelf: boolean;
  dropped: boolean;
}

export interface LeagueEventModalProps {
  selectedEvent: DisplayEvent | null;
  selectedPhase: EventPhase;
  selectedHold: ActiveHold | null;
  selectedMedia: EventShowcaseMedia;
  selectedArtUrl: string | null;
  isModalBusy: boolean;
  isDemo: boolean;
  returnFocusRef?: React.RefObject<HTMLButtonElement | null>;
  ownedMatchingPacks: number;
  ownedPacksUsed: number;
  onChangeOwnedPacksUsed: (next: number) => void;
  liveSupplyPackCoins: number | null;
  liveSupplyPackQuoting: boolean;
  eligibleDecks: readonly { id: string; name: string }[];
  selectedDeckId: string;
  onSelectDeckId: (deckId: string) => void;
  rosterPending: boolean;
  rosterSeats: readonly LeagueEventModalRosterSeat[] | null;
  onClose: () => void;
  onOpenEvent: (unifiedEventId: string) => void;
  onCancelHold: (
    hold: ActiveHold,
    title: string,
    limitedEventId: string | null,
  ) => void;
  onJoin: (event: DisplayEvent, clampedOwned: number) => void;
  onCountdownZero: () => void;
}

export function LeagueEventModal({
  selectedEvent,
  selectedPhase,
  selectedHold,
  selectedMedia,
  selectedArtUrl,
  isModalBusy,
  isDemo,
  returnFocusRef,
  ownedMatchingPacks,
  ownedPacksUsed,
  onChangeOwnedPacksUsed,
  liveSupplyPackCoins,
  liveSupplyPackQuoting,
  eligibleDecks,
  selectedDeckId,
  onSelectDeckId,
  rosterPending,
  rosterSeats,
  onClose,
  onOpenEvent,
  onCancelHold,
  onJoin,
  onCountdownZero,
}: LeagueEventModalProps): ReactElement {
  return (
    <SplitStageDialog
      open={selectedEvent !== null}
      title={selectedEvent?.title ?? "Event"}
      onClose={onClose}
      busy={isModalBusy}
      showCloseButton
      {...(returnFocusRef ? { returnFocusRef } : {})}
      backdropArtUrl={selectedArtUrl}
      showcase={
        selectedEvent ? (
          <EventShowcaseChamber event={selectedEvent} media={selectedMedia} />
        ) : null
      }
    >
      {selectedEvent && (() => {
        const limited = isLimitedEvent(selectedEvent);
        const isSealed =
          selectedEvent.formatKey === "sealed" ||
          selectedEvent.eventKind.includes("sealed");
        const requiredPacks = selectedEvent.requiredProductQty;
        const hasPackEntry = limited && requiredPacks > 0;
        const ownership = limitedOwnershipInfo(selectedEvent);
        const maxOwnedPacks = Math.min(requiredPacks, ownedMatchingPacks);
        const clampedOwned = Math.min(ownedPacksUsed, maxOwnedPacks);
        const supplyPacksNeeded = Math.max(0, requiredPacks - clampedOwned);
        const resolvedLiveSupplyCoins =
          selectedPhase === "open" && supplyPacksNeeded > 0
            ? liveSupplyPackCoins
            : null;
        const exactCoinsDue =
          !hasPackEntry || supplyPacksNeeded === 0
            ? selectedEvent.entryCoins
            : resolvedLiveSupplyCoins !== null
              ? selectedEvent.entryCoins + resolvedLiveSupplyCoins
              : null;
        const resolvedSetCode = effectiveSetCode(selectedEvent);
        const setName =
          selectedEvent.setName ??
          setDisplayName(resolvedSetCode) ??
          resolvedSetCode;
        const poolPerPlayer =
          Math.max(0, selectedEvent.entryCoins - selectedEvent.burnCoins) +
          selectedEvent.houseBonusCoins;
        const isTwoHeadedGiant =
          selectedEvent.eventKind.includes("two_headed_giant") ||
          selectedEvent.formatKey.includes("two_headed") ||
          selectedEvent.title.toLowerCase().includes("two-headed");
        const isMultiplayerPod =
          !isTwoHeadedGiant &&
          (selectedEvent.eventKind === "commander_bracket_showcase" ||
            selectedEvent.commanderBracket !== null ||
            selectedEvent.formatKey === "commander" ||
            selectedEvent.formatKey === "paupercommander" ||
            selectedEvent.formatKey === "predh" ||
            selectedEvent.title.toLowerCase().includes("kingdoms"));
        const eventPayoutModel: PayoutModelKind = isTwoHeadedGiant
          ? "team_winner"
          : isMultiplayerPod
            ? "pod_winner"
            : limited
              ? "record_pod"
              : "swiss_place";
        const isLiveOpenWithPlayers =
          selectedPhase === "open" && selectedEvent.participantCount > 0;
        const projectedSeats = Math.max(
          selectedEvent.participantCount,
          eventPayoutModel === "record_pod" ? 8 : 4,
        );
        const netEntry = Math.max(
          0,
          selectedEvent.entryCoins - selectedEvent.burnCoins,
        );
        const livePodSeats =
          eventPayoutModel === "record_pod"
            ? Math.min(Math.max(selectedEvent.participantCount, 6), 10)
            : eventPayoutModel === "pod_winner" ||
                eventPayoutModel === "team_winner"
              ? Math.min(Math.max(selectedEvent.participantCount, 3), 4)
              : projectedSeats;
        const livePool =
          netEntry * livePodSeats +
          selectedEvent.houseBonusCoins * Math.min(livePodSeats, 64);
        const effectivePool = isLiveOpenWithPlayers
          ? livePool
          : poolPerPlayer > 0
            ? 10_000
            : 0;
        const modalCoinRows = computeCoinPayoutRows({
          prizePoolCoins: effectivePool,
          targetSeats: livePodSeats,
          payoutModel: eventPayoutModel,
          groupTiedRanks: true,
        });
        const prizeHeaderMeta = isLiveOpenWithPlayers ? (
          selectedEvent.houseBonusCoins > 0 ? (
            <>
              <span>{livePodSeats} players · +</span>
              <img
                src={COIN}
                alt="Coins"
                className={prizeCss.prizeMetaCoinIcon}
              />
              <span>
                {selectedEvent.houseBonusCoins.toLocaleString()} / player
              </span>
            </>
          ) : (
            <span>{livePodSeats} players</span>
          )
        ) : selectedEvent.houseBonusCoins > 0 ? (
          <>
            <span>Entries +</span>
            <img
              src={COIN}
              alt="Coins"
              className={prizeCss.prizeMetaCoinIcon}
            />
            <span>
              {selectedEvent.houseBonusCoins.toLocaleString()} / player
            </span>
          </>
        ) : selectedEvent.entryCoins > 0 ? (
          <span>100% of entries</span>
        ) : null;
        const canJoinSelected = Boolean(
          selectedEvent.unifiedEventId ||
            (limited
              ? selectedEvent.limitedEventId
              : selectedEvent.swissTournamentId),
        );
        const selectedLimitedId = selectedEvent.limitedEventId;

        return (
          <div className={s.modalPane}>
            <div className={s.modalHead}>
              <h2 className={s.modalTitle}>{selectedEvent.title}</h2>
              <p className={s.modalSubtitle}>
                {limited
                  ? `${setName ? `${setName} · ` : ""}${formatFullLocalStart(selectedEvent.startsAt)}`
                  : `${formatDisplayName(selectedEvent.formatKey)}${
                      selectedEvent.commanderBracket !== null
                        ? ` · Bracket ${selectedEvent.commanderBracket}`
                        : ""
                    } · ${formatFullLocalStart(selectedEvent.startsAt)}`}
              </p>
            </div>

            <div className={s.modalScrollBody}>
              {hasPackEntry && selectedPhase === "open" && !selectedHold && (
                <div className={s.packControlCard}>
                  <div className={s.packControlCopy}>
                    <span className={s.packControlTitle}>
                      Use your own packs
                    </span>
                    <span className={s.packControlHint}>
                      <span className={s.packControlHintName}>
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
                      {!isDemo && (
                        <span className={s.packControlHintOwned}>
                          {`· ${ownedMatchingPacks} owned`}
                        </span>
                      )}
                    </span>
                  </div>
                  <QuantityStepper
                    treatment="pill"
                    value={clampedOwned}
                    min={0}
                    max={maxOwnedPacks}
                    disabled={isModalBusy || maxOwnedPacks === 0}
                    ariaLabel="Use your own packs"
                    onChange={onChangeOwnedPacksUsed}
                  />
                </div>
              )}

              <dl className={s.summaryCard}>
                {limited && (
                  <div className={s.summaryRow}>
                    <dt>{isSealed ? "Sealed pool" : "Drafting"}</dt>
                    <dd className={s.summaryVal}>
                      <span>
                        {selectedEvent.spoilerPackMix &&
                        selectedEvent.spoilerPackMix.length > 0
                          ? (() => {
                              const counts = new Map<string, number>();
                              for (const code of selectedEvent.spoilerPackMix!) {
                                counts.set(code, (counts.get(code) ?? 0) + 1);
                              }
                              return [...counts.entries()]
                                .map(([code, n]) => `${n}× ${code}`)
                                .join(" · ");
                            })()
                          : `${hasPackEntry ? `${requiredPacks}× ` : isSealed ? "6× " : "3× "}${setName ?? "Standard"}`}
                      </span>
                    </dd>
                  </div>
                )}
                {limited && ownership && (
                  <div className={s.summaryRow}>
                    <dt>Cards</dt>
                    <dd className={s.summaryVal}>
                      <span>{ownership}</span>
                    </dd>
                  </div>
                )}
                <div className={s.summaryRow}>
                  <dt>Entry</dt>
                  <dd className={s.summaryVal}>
                    {hasPackEntry && supplyPacksNeeded > 0 ? (
                      exactCoinsDue !== null ? (
                        <>
                          <InlineCoin amount={exactCoinsDue} />
                          <span>
                            ({selectedEvent.entryCoins.toLocaleString()} +{" "}
                            {supplyPacksNeeded}× live Supply)
                          </span>
                        </>
                      ) : (
                        <>
                          <InlineCoin amount={selectedEvent.entryCoins} />
                          <span>
                            + {supplyPacksNeeded}× packs
                            {selectedPhase === "open" && liveSupplyPackQuoting
                              ? " (quoting…)"
                              : ""}
                          </span>
                        </>
                      )
                    ) : hasPackEntry && clampedOwned > 0 ? (
                      <>
                        <InlineCoin amount={selectedEvent.entryCoins} />
                        <span>+ {clampedOwned}× owned packs</span>
                      </>
                    ) : (
                      <InlineCoin amount={selectedEvent.entryCoins} />
                    )}
                  </dd>
                </div>
                {selectedPhase === "open" && (
                  <div className={s.summaryRow}>
                    <dt>Lobby</dt>
                    <dd className={s.summaryVal}>
                      Closes {formatLocalTime(eventExpiresIso(selectedEvent))}
                      {selectedEvent.participantCount > 0
                        ? ` · ${selectedEvent.participantCount} seated`
                        : ""}
                    </dd>
                  </div>
                )}
              </dl>

              {modalCoinRows.length > 0 && (
                <div className={s.modalSection}>
                  <div className={prizeCss.prizeHeader}>
                    <span className={prizeCss.prizeTitle}>Prizes</span>
                    {prizeHeaderMeta && (
                      <span className={prizeCss.prizeMeta}>
                        {prizeHeaderMeta}
                      </span>
                    )}
                  </div>
                  <CoinPayoutRowsView
                    rows={modalCoinRows}
                    showCoins={isLiveOpenWithPlayers}
                    showSharePercent={
                      isLiveOpenWithPlayers &&
                      eventPayoutModel === "swiss_place"
                    }
                  />
                </div>
              )}

              {(selectedPhase === "open" || selectedPhase === "full") &&
                limited &&
                selectedLimitedId &&
                !selectedEvent.unifiedEventId &&
                !isDemo && (
                  <div className={s.summaryCard}>
                    <span className={s.modalSectionLabel}>
                      Pod roster
                      {rosterSeats ? ` (${rosterSeats.length})` : ""}
                    </span>
                    {rosterPending ? (
                      <LoadingShape width={180} height={24} />
                    ) : rosterSeats && rosterSeats.length > 0 ? (
                      <ul className={s.rosterList}>
                        {rosterSeats.map((seat) => (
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
                    value={
                      eligibleDecks.length > 0
                        ? selectedDeckId
                        : EMPTY_DECK_VALUE
                    }
                    options={
                      eligibleDecks.length > 0
                        ? eligibleDecks.map((d) => ({
                            value: d.id,
                            label: d.name,
                          }))
                        : [
                            {
                              value: EMPTY_DECK_VALUE,
                              label: `No ${formatDisplayName(selectedEvent.formatKey)} collection decks`,
                            },
                          ]
                    }
                    disabled={eligibleDecks.length === 0}
                    onValueChange={(value) => {
                      if (value !== EMPTY_DECK_VALUE) onSelectDeckId(value);
                    }}
                  />
                </div>
              )}
            </div>

            <div className={s.modalFooter}>
              {selectedPhase === "running" ? (
                selectedEvent.unifiedEventId && !isDemo ? (
                  <button
                    type="button"
                    className={s.modalPrimaryBtn}
                    onClick={() => onOpenEvent(selectedEvent.unifiedEventId!)}
                  >
                    Open event
                  </button>
                ) : (
                  <span className={s.tzLabel}>Event in progress</span>
                )
              ) : selectedPhase === "ended" ? (
                <span className={s.tzLabel}>Event has ended</span>
              ) : selectedHold ? (
                <div className={s.modalFooterRow}>
                  {selectedEvent.unifiedEventId && !isDemo && (
                    <button
                      type="button"
                      className={s.modalPrimaryBtn}
                      onClick={() => onOpenEvent(selectedEvent.unifiedEventId!)}
                    >
                      Open lobby
                    </button>
                  )}
                  <ActionButton
                    emphasis="neutral"
                    pending={isModalBusy}
                    onClick={() =>
                      onCancelHold(
                        selectedHold,
                        selectedEvent.title,
                        selectedEvent.limitedEventId,
                      )
                    }
                  >
                    Cancel entry
                  </ActionButton>
                </div>
              ) : selectedPhase === "open" ? (
                <button
                  type="button"
                  className={s.modalPrimaryBtn}
                  disabled={
                    isModalBusy ||
                    isDemo ||
                    !canJoinSelected ||
                    (!limited &&
                      (!selectedDeckId ||
                        selectedDeckId === EMPTY_DECK_VALUE))
                  }
                  onClick={() => onJoin(selectedEvent, clampedOwned)}
                >
                  {isModalBusy ? (
                    "Joining…"
                  ) : exactCoinsDue !== null ? (
                    <>
                      <span>
                        Join for {exactCoinsDue.toLocaleString()}
                      </span>
                      <img
                        src={COIN}
                        alt=""
                        className={s.inlineCoinImg}
                      />
                    </>
                  ) : (
                    <>
                      <span>Join for</span>
                      <InlineCoin amount={selectedEvent.entryCoins} />
                      <span>+ {supplyPacksNeeded}× packs</span>
                    </>
                  )}
                </button>
              ) : selectedPhase === "full" ? (
                <button
                  type="button"
                  className={s.modalPrimaryBtn}
                  disabled
                >
                  Table full
                </button>
              ) : (
                <EventCountdown
                  startsAt={selectedEvent.startsAt}
                  onZero={onCountdownZero}
                />
              )}
            </div>
          </div>
        );
      })()}
    </SplitStageDialog>
  );
}
