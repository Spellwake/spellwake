import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactElement,
} from "react";
import NumberFlow, { NumberFlowGroup } from "@number-flow/react";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { useNavigate } from "react-router-dom";
import { CoinPayoutRowsView } from "../events/PrizeBreakdown";
import * as prizeCss from "../events/prize-breakdown.css";
import type { LimitedPackOption } from "../events/HostTableDialog";
import { JoinTableDialog } from "../events/JoinTableDialog";
import { removeUnavailableTable, unavailableTableToast } from "../events/table-directory";

import {
  computeCoinPayoutRows,
  type PayoutModelKind,
  type TablePackEntry,
  type TableSummary,
} from "../events/tables-types";
import {
  Calendar,
  Check,
  ChevronLeft,
  ChevronRight,
} from "@spellwake/ui/icons";
import type {
  CollectionCalendarOccurrence,
  CollectionCalendarPackMixEntry,
} from "@spellwake/application-contracts";
import {
  EmptyState,
  LoadingShape,
  SplitStageDialog,
  toast,
  useAllowsControlMotion,
} from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer, useAccountSummary } from "../../data/account";
import { isTableUnavailable } from "../../data/application-api";
import { refreshEconomyQueries } from "../../data/economy-cache";
import {
  friendlyErrorMessage,
  friendlyFailMessage,
} from "../../lib/friendly-errors";
import { formatCoinText } from "../../lib/coin-text";
import {
  eventsCalendarWindow,
  formatEventEntrySummary,
  initialDayColumnScrollTop,
  setDisplayName,
  startOfLocalWeek,
  SYSTEM_EVENT_OPEN_WINDOW_MS,
  type CollectionCalendarEvent,
} from "../../league/event-calendar";
import { StageEmpty } from "../../components/StageEmpty";
import { SealedPreviewStage } from "../../components/stage";
import * as marketCss from "../market/market.css";
import { grip } from "../cards/card-interaction.css";
import { resolveMenuCardCursor } from "../cards/card-tilt";
import { CardFace } from "../cards/CardFace";
import { toEventCardZoomCard } from "../events/event-card-inspection";
import { EventMediaZoomOverlay, useOriginZoom } from "../events/EventMediaZoom";
import { BannerCursorTrail } from "../market/BannerCursorTrail";
import { COIN_ICON_SRC as COIN } from "../../lib/coin-asset";
import {
  useFormatShowcaseCard,
  useSetShowcaseArt,
} from "../packs/pack-assets";
import { limitedOwnershipLabel } from "../events/tables-types";
import * as s from "./events.css";

export type EventPhase = "open" | "running" | "full" | "upcoming" | "ended";

export type DisplayEvent = {
  id: string;
  title: string;
  eventKind: string;
  formatKey: string;
  setCode: string | null;
  setName: string | null;
  spoilerPackMix: readonly string[] | null;
  packMix: readonly CollectionCalendarPackMixEntry[] | null;
  flightLabel: string | null;
  commanderBracket: number | null;
  startsAt: string;
  lobbyExpiresAt: string | null;
  state: string;
  unifiedEventId: string | null;
  limitedEventId: string | null;
  maxPlayers: number | null;
  participantCount: number;
  myParticipantId: string | null;
  myOwnedPacks: number | null;
  entryCoins: number | null;
  burnCoins: number | null;
  houseBonusCoins: number | null;
  houseBonusMaxPlayers: number | null;
  requiredProductKind: string | null;
  requiredProductQty: number;
  entrySummary: string | null;
};

export type ActiveHold = {
  kind: "unified_event" | "limited_enrollment";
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
    event && isLimitedOrSet ? backdropSetCode(event) : null;
  const scryfallSetCode =
    resolvedSetCode === "MYSTERY" || resolvedSetCode === "CHAOS" ? null : resolvedSetCode;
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
      cardName: setDisplayName(event.setCode),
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

/** Decorative backdrop art set code only — never use for factual event copy or pack identity. */
function backdropSetCode(ev: DisplayEvent): string {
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
  crucible: "Crucible",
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

function compactOwnershipLabel(ev: DisplayEvent): string | null {
  if (!isLimitedEvent(ev)) return null;
  return ev.requiredProductQty > 0 ? "Keep cards" : "Phantom";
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
  const ownership = compact
    ? compactOwnershipLabel(event)
    : limitedOwnershipInfo(event);
  const setLabel = setDisplayName(event.setCode);
  const packPrefix = hasPacks
    ? compact
      ? event.requiredProductKind === "prerelease_pack"
        ? `${event.requiredProductQty}× Kit`
        : `${event.requiredProductQty}× packs`
      : `${event.requiredProductQty}× ${
          setLabel ? `${setLabel} ` : ""
        }${productDisplayName(event.requiredProductKind!, event.requiredProductQty)}`
    : null;

  const hasCoins = event.entryCoins !== null && event.entryCoins > 0;

  if (!packPrefix && event.entryCoins === null) {
    if (compact && ownership) {
      return (
        <span className={s.eventMetaStack}>
          <span className={s.eventMetaOwnership}>{ownership}</span>
          <span className={s.eventMetaCost}>—</span>
        </span>
      );
    }
    return <span>{ownership ? `${ownership} · —` : "—"}</span>;
  }
  if (!packPrefix && event.entryCoins !== null && event.entryCoins <= 0) {
    if (compact && ownership) {
      return (
        <span className={s.eventMetaStack}>
          <span className={s.eventMetaOwnership}>{ownership}</span>
          <span className={s.eventMetaCost}>Free</span>
        </span>
      );
    }
    return <span>{ownership ? `${ownership} · Free` : "Free entry"}</span>;
  }

  if (compact) {
    const costRow = (
      <span className={s.eventMetaCost}>
        {packPrefix && <span>{packPrefix}</span>}
        {packPrefix && hasCoins && <span>+</span>}
        {hasCoins && <InlineCoin amount={event.entryCoins!} />}
      </span>
    );
    if (ownership) {
      return (
        <span className={s.eventMetaStack}>
          <span className={s.eventMetaOwnership}>{ownership}</span>
          {costRow}
        </span>
      );
    }
    return costRow;
  }

  return (
    <>
      {packPrefix && <span>{packPrefix}</span>}
      {packPrefix && hasCoins && <span>+</span>}
      {hasCoins && <InlineCoin amount={event.entryCoins!} />}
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
    if (
      ev.maxPlayers !== null &&
      ev.maxPlayers > 0 &&
      ev.participantCount >= ev.maxPlayers
    ) {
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
  const entryCoins = o.entryCoins ?? null;
  const burnCoins = o.burnCoins ?? null;
  const houseBonusCoins = o.houseBonusCoins ?? null;
  const houseBonusMaxPlayers = o.houseBonusMaxPlayers ?? null;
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
    packMix: o.packMix ?? null,
    flightLabel: o.flightLabel ?? null,
    commanderBracket: o.commanderBracket ?? null,
    startsAt: o.startsAt,
    lobbyExpiresAt: o.lobbyExpiresAt ?? null,
    state: o.state,
    unifiedEventId: o.unifiedEventId ?? null,
    limitedEventId: o.limitedEventId,
    maxPlayers: o.maxPlayers ?? null,
    participantCount: o.participantCount ?? 0,
    myParticipantId: o.myParticipantId ?? null,
    myOwnedPacks: o.myOwnedPacks ?? null,
    entryCoins,
    burnCoins,
    houseBonusCoins,
    houseBonusMaxPlayers,
    requiredProductKind,
    requiredProductQty,
    entrySummary:
      entryCoins !== null
        ? summarizeEntry({
            entryCoins,
            requiredProductKind,
            requiredProductQty,
          })
        : null,
  };
}

function localDateKey(date: Date): string {
  const y = date.getFullYear();
  const m = String(date.getMonth() + 1).padStart(2, "0");
  const d = String(date.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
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
              className={marketCss.primaryPill}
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
            className={marketCss.primaryPill}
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
  const code = backdropSetCode(event);
  const limited = isLimitedEvent(event);
  const cardHostRef = useRef<HTMLDivElement>(null);
  const zoom = useOriginZoom({
    resetKey: `${event.id}|${media.faceUrl ?? ""}`,
    fallbackPortalTarget: () => cardHostRef.current?.closest("dialog") ?? null,
  });

  if (limited) {
    const packSetCode = code === "MYSTERY" || code === "CHAOS" ? null : code;
    const packSetName =
      event.setName ??
      setDisplayName(event.setCode) ??
      formatDisplayName(event.formatKey);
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
    if (!canZoomCard || !media.faceUrl || !cardHostRef.current) return;
    zoom.openCard(
      toEventCardZoomCard({
        name: cardDisplayName,
        faceUrl: media.faceUrl,
      }),
      cardHostRef.current,
      { sourceKey: `league-event:${event.id}` },
    );
  };

  return (
    <div className={s.modalShowcase}>
      <div
        ref={cardHostRef}
        className={canZoomCard ? `${s.modalCardFrame} ${grip}` : s.modalCardFrame}
        data-card-cursor={
          canZoomCard
            ? resolveMenuCardCursor({ targetKind: "card", interactive: true })
            : undefined
        }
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
      <EventMediaZoomOverlay zoom={zoom} />
    </div>
  );
}

/**
 * League Events: top active/next-up atmospheric hero banner paired with a
 * full-width Mon-Sun weekly calendar and SplitStageDialog event inspection.
 */
export function EventsPage(): ReactElement {
  const navigate = useNavigate();
  const { state: accountState, services } = useAccount();
  const owner =
    accountState.status === "ready" && accountState.session.accountId
      ? { ...accountState.session, accountId: accountState.session.accountId }
      : null;
  const queries = useQueryClient();
  const { data: accountSummary } = useAccountSummary();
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
  const [joinTargetEvent, setJoinTargetEvent] = useState<DisplayEvent | null>(
    null,
  );
  const [busyId, setBusyId] = useState<string | null>(null);
  const [holdsByEvent, setHoldsByEvent] = useState<Record<string, ActiveHold>>(
    {},
  );
  const returnFocusRef = useRef<HTMLButtonElement | null>(null);

  const todayDate = useMemo(() => new Date(nowMs), [nowMs]);
  const todayKey = useMemo(() => localDateKey(todayDate), [todayDate]);
  const weekMonday = useMemo(
    () => startOfLocalWeek(todayDate, weekOffset),
    [todayDate, weekOffset],
  );
  const calendarWindow = useMemo(
    () => eventsCalendarWindow(todayDate, weekOffset),
    [todayDate, weekOffset],
  );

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

  const serverEvents = useMemo<readonly DisplayEvent[]>(() => {
    return (calendarQuery.data ?? []).map(mapServerOccurrence);
  }, [calendarQuery.data]);

  const weekEvents = useMemo<readonly DisplayEvent[]>(() => {
    const weekKeySet = new Set(weekDays.map((d) => d.key));
    return serverEvents
      .filter((ev) => {
        const d = new Date(ev.startsAt);
        return !Number.isNaN(d.getTime()) && weekKeySet.has(localDateKey(d));
      })
      .sort((a, b) => Date.parse(a.startsAt) - Date.parse(b.startsAt));
  }, [weekDays, serverEvents]);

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
    const pool = serverEvents;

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
  }, [serverEvents, nowMs]);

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

  const joinTargetSetCode = joinTargetEvent?.setCode
    ? joinTargetEvent.setCode.toUpperCase()
    : null;
  const joinTargetNeedsPacks = Boolean(
    joinTargetEvent &&
      isLimitedEvent(joinTargetEvent) &&
      joinTargetEvent.requiredProductQty > 0,
  );
  const joinTargetNeedsLiveQuote = Boolean(
    joinTargetNeedsPacks &&
      joinTargetSetCode &&
      joinTargetSetCode !== "CHAOS" && joinTargetSetCode !== "MYSTERY",
  );

  const joinTargetPackMix = useMemo(() => {
    const entries = joinTargetEvent?.packMix ?? null;
    return entries && entries.length > 1 ? entries : null;
  }, [joinTargetEvent]);

  const liveUnitPackQuoteQuery = useQuery({
    queryKey: [
      "event-live-supply-unit-quote",
      owner?.accountId ?? "anon",
      joinTargetSetCode ?? "none",
      joinTargetEvent?.requiredProductKind ?? "none",
      joinTargetPackMix
        ? joinTargetPackMix.map((e) => `${e.sealedProductId}:${e.quantity}`).join(",")
        : "single",
    ],
    enabled: Boolean(
      owner &&
        services &&
        joinTargetEvent &&
        joinTargetNeedsLiveQuote,
    ),
    staleTime: 15_000,
    queryFn: async ({ signal }) => {
      if (!owner || !services || !joinTargetSetCode) return null;
      const token = await ownerBearer(services, owner);

      const quoteOne = async (
        setCode: string,
        wantedKind: string,
        exactProductId?: string,
      ) => {
        const shopRes = await services.api.supplyShop(token, setCode, signal);
        if (shopRes.status !== "success") return null;
        const pool = shopRes.data.pools[0];
        if (!pool) return null;
        const isPrerelease = wantedKind === "prerelease_pack";
        const product =
          (exactProductId
            ? pool.products.find((p) => p.id === exactProductId)
            : undefined) ??
          (isPrerelease
            ? pool.products.find(
                (p) =>
                  p.productLine === "prerelease_pack" &&
                  p.title.toLowerCase().includes("prerelease") &&
                  !p.title.toLowerCase().includes("set of "),
              ) ??
              pool.products.find((p) => p.productLine === "prerelease_pack")
            : pool.products.find(
                (p) =>
                  p.packEquivalentUnits === 1 &&
                  wantedKind.length > 0 &&
                  (p.productLine.toLowerCase().includes(wantedKind.replace("_", " ")) ||
                    p.skuKey.toLowerCase().includes(wantedKind)),
              ) ??
              pool.products.find((p) => p.packEquivalentUnits === 1)) ??
          pool.products[0];
        if (!product) return null;
        const quoteRes = await services.api.supplyShopQuote(
          token,
          pool.poolId,
          product.id,
          1,
          signal,
        );
        if (quoteRes.status !== "success" || !quoteRes.data.quote.total) {
          return null;
        }
        const parsed = Number(quoteRes.data.quote.total);
        return Number.isFinite(parsed) && parsed > 0
          ? {
              unitCoins: parsed,
              productId: product.id,
              setCode: setCode.toUpperCase(),
              title: product.title,
              availableQuantity: Math.max(0, product.availableQuantity),
              poolId: pool.poolId,
            }
          : null;
      };

      if (joinTargetPackMix && joinTargetPackMix.length > 1) {
        const quoted = await Promise.all(
          joinTargetPackMix.map((entry) =>
            quoteOne(
              entry.setCode,
              entry.productLine ?? joinTargetEvent?.requiredProductKind ?? "",
              entry.sealedProductId,
            ),
          ),
        );
        if (quoted.some((q) => !q)) return null;
        const items = quoted.filter(
          (q): q is NonNullable<typeof q> => q !== null,
        );
        return { primary: items[0]!, items };
      }

      const single = await quoteOne(
        joinTargetSetCode,
        joinTargetEvent?.requiredProductKind ?? "",
      );
      return single ? { primary: single, items: [single] } : null;
    },
  });

  useEffect(() => {
    if (
      joinTargetEvent &&
      joinTargetNeedsLiveQuote &&
      !liveUnitPackQuoteQuery.isPending &&
      !liveUnitPackQuoteQuery.data
    ) {
      toast.error("Pack pricing is unavailable right now.");
      setJoinTargetEvent(null);
    }
  }, [
    joinTargetEvent,
    joinTargetNeedsLiveQuote,
    liveUnitPackQuoteQuery.isPending,
    liveUnitPackQuoteQuery.data,
  ]);

  const joinTablePacks = useMemo<LimitedPackOption[]>(() => {
    if (!joinTargetEvent || !joinTargetNeedsPacks) return [];
    const quoteData = liveUnitPackQuoteQuery.data;
    if (!quoteData || !joinTargetSetCode) return [];
    if (joinTargetPackMix && joinTargetPackMix.length > 1) {
      return joinTargetPackMix.map((entry, idx) => {
        const q = quoteData.items[idx] ?? quoteData.primary;
        return {
          id: entry.sealedProductId || q.productId,
          setCode: entry.setCode.toUpperCase(),
          setName:
            entry.setName ?? setDisplayName(entry.setCode) ?? entry.setCode,
          title: entry.title || q.title,
          unitCoins: q.unitCoins,
          ownedQuantity: entry.ownedPacks ?? 0,
          availableQuantity: q.availableQuantity,
          poolId: q.poolId,
        };
      });
    }
    const quote = quoteData.primary;
    const setName =
      joinTargetEvent.setName ?? setDisplayName(joinTargetSetCode) ?? joinTargetSetCode;
    return [
      {
        id: quote.productId,
        setCode: joinTargetSetCode,
        setName,
        title: quote.title,
        unitCoins: quote.unitCoins,
        ownedQuantity: joinTargetEvent.myOwnedPacks ?? 0,
        availableQuantity: quote.availableQuantity,
        poolId: quote.poolId,
      },
    ];
  }, [
    joinTargetEvent,
    joinTargetNeedsPacks,
    joinTargetPackMix,
    joinTargetSetCode,
    liveUnitPackQuoteQuery.data,
  ]);

  const joinTableSummary = useMemo<TableSummary | null>(() => {
    if (!joinTargetEvent) return null;
    if (joinTargetNeedsLiveQuote && !liveUnitPackQuoteQuery.data) return null;
    const quoteData = liveUnitPackQuoteQuery.data;
    const quotedPackMix: TablePackEntry[] | undefined =
      joinTargetPackMix && joinTargetPackMix.length > 1 && quoteData
        ? joinTargetPackMix.map((entry, idx) => {
            const q = quoteData.items[idx] ?? quoteData.primary;
            return {
              sealedProductId: entry.sealedProductId || q.productId,
              setCode: entry.setCode.toUpperCase(),
              setName:
                entry.setName ?? setDisplayName(entry.setCode) ?? entry.setCode,
              title: entry.title || q.title,
              quantity: entry.quantity * Math.max(1, joinTargetEvent.maxPlayers ?? 1),
              perPlayerQuantity: entry.quantity,
              unitCoins: q.unitCoins,
              productLine: entry.productLine ?? null,
              physicalModelKind: null,
            };
          })
        : undefined;
    return displayEventToTableSummary(
      joinTargetEvent,
      quoteData?.primary.unitCoins ?? 0,
      quoteData?.primary.productId ?? null,
      quotedPackMix,
    );
  }, [
    joinTargetEvent,
    joinTargetNeedsLiveQuote,
    joinTargetPackMix,
    liveUnitPackQuoteQuery.data,
  ]);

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

  const refreshAfterEventMutation = async () => {
    if (!owner || !services) return;
    await Promise.all([
      refreshEconomyQueries(queries, owner.accountId, services.api.origin),
      queries.invalidateQueries({
        queryKey: ["collection-event-calendar", owner.accountId],
      }),
      queries.invalidateQueries({
        queryKey: ["shell-active-system-event", owner.accountId],
      }),
    ]);
  };

  const joinUnifiedEvent = async (
    ev: DisplayEvent,
    packsToUse: number,
    ownedPackMix?: Record<string, number>,
  ) => {
    if (!owner || !services || !ev.unifiedEventId) return;
    const limited = isLimitedEvent(ev);
    setBusyId(ev.id);
    try {
      const bearer = await ownerBearer(services, owner);
      const res = await services.api.joinEventLobby(bearer, ev.unifiedEventId, {
        ...(limited && packsToUse > 0 ? { ownedPacksToUse: packsToUse } : {}),
        ...(limited && ownedPackMix && Object.keys(ownedPackMix).length > 0
          ? { ownedPackMix }
          : {}),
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
        setJoinTargetEvent(null);
        toast.success(`Entered ${ev.title}.`);
        await refreshAfterEventMutation();
        navigate(`/events/${ev.unifiedEventId}`);
      } else if (isTableUnavailable(res)) {
        setJoinTargetEvent(null);
        removeUnavailableTable(queries, ev.unifiedEventId);
        toast.error(...unavailableTableToast);
        void refreshAfterEventMutation();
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
        setJoinTargetEvent(null);
        toast.success(
          `Enrolled in ${ev.title} (Seat ${res.data.seatIndex + 1}).`,
        );
        await refreshAfterEventMutation();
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

  const tzLabel = useMemo(() => localTimezoneLabel(), []);
  const selectedHold = selectedEvent ? effectiveHoldFor(selectedEvent) : undefined;
  const isJoining = Boolean(joinTargetEvent && busyId === joinTargetEvent.id);

  // Auto-scroll each overflowing day column based on local time of day
  // (top earlier in the day, bottom later in the day) whenever the week loads.
  const dayScrollRefs = useRef<Map<string, HTMLDivElement>>(new Map());
  const setDayScrollRef = useCallback(
    (dayKey: string) => (el: HTMLDivElement | null) => {
      if (el) dayScrollRefs.current.set(dayKey, el);
      else dayScrollRefs.current.delete(dayKey);
    },
    [],
  );
  const weekKey = weekMonday.getTime();
  const renderedEventCount = eventsByDay.size;
  useLayoutEffect(() => {
    if (calendarQuery.isPending) return;
    const apply = () => {
      const now = new Date();
      for (const el of dayScrollRefs.current.values()) {
        el.scrollTop = initialDayColumnScrollTop(
          el.scrollHeight,
          el.clientHeight,
          now,
        );
      }
    };
    apply();
    const raf = window.requestAnimationFrame(apply);
    return () => window.cancelAnimationFrame(raf);
  }, [weekKey, renderedEventCount, calendarQuery.isPending, calendarQuery.dataUpdatedAt]);

  return (
    <div className={s.page}>
      {featuredEvent ? (
        <EventHeroBanner
          event={featuredEvent.event}
          phase={featuredEvent.phase}
          entered={Boolean(effectiveHoldFor(featuredEvent.event))}
          onOpenEvent={(ev) => setSelectedEventSnapshot(ev)}
          onCountdownZero={handleCountdownZero}
        />
      ) : calendarQuery.isPending ? (
        <div className={s.banner} aria-hidden="true">
          <div className={s.bannerIconWrap}>
            <span className={s.bannerSkeletonIcon} />
          </div>
          <div className={s.bannerCopy}>
            <div className={s.bannerSkeletonTitle} />
            <div className={s.bannerSkeletonDetail} />
          </div>
          <div className={s.bannerRight}>
            <div className={s.bannerSkeletonPill} />
          </div>
        </div>
      ) : null}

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

      {calendarQuery.isPending ? (
        <div
          className={s.calendarShell}
          role="status"
          aria-busy="true"
        >
          <span className={s.srOnly}>Loading weekly schedule…</span>
          <div className={s.calendarGrid} aria-hidden="true">
            {weekDays.map((day) => (
              <section
                key={day.key}
                className={s.dayColumn}
                data-today={day.isToday ? "true" : "false"}
              >
                <header className={s.dayHeader}>
                  <span className={s.dayName}>{day.weekdayShort}</span>
                  <span className={s.dayDate}>{day.dayNum}</span>
                </header>
                <div className={s.dayEvents}>
                  <div className={s.calendarSkeletonCell}>
                    <span className={s.calendarSkeletonTime} />
                    <span className={s.calendarSkeletonTitle} />
                    <span className={s.calendarSkeletonMeta} />
                  </div>
                  <div className={s.calendarSkeletonCell}>
                    <span className={s.calendarSkeletonTime} />
                    <span className={s.calendarSkeletonTitle} />
                    <span className={s.calendarSkeletonMeta} />
                  </div>
                </div>
              </section>
            ))}
          </div>
        </div>
      ) : calendarQuery.isError ? (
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
                    <div
                      className={s.dayEvents}
                      ref={setDayScrollRef(day.key)}
                    >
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
        returnFocusRef={returnFocusRef}
        onClose={() => setSelectedEventSnapshot(null)}
        onOpenEvent={(target) => {
          setSelectedEventSnapshot(null);
          navigate(`/events/${target}`);
        }}
        onRequestJoin={(ev) => {
          setSelectedEventSnapshot(null);
          setJoinTargetEvent(ev);
        }}
        onCountdownZero={handleCountdownZero}
      />

      <JoinTableDialog
        table={joinTableSummary}
        formatName={
          joinTargetEvent && !isLimitedEvent(joinTargetEvent)
            ? formatDisplayName(joinTargetEvent.formatKey)
            : null
        }
        packs={joinTablePacks}
        coinBalance={
          Number.isSafeInteger(Number(accountSummary?.wallet.available))
            ? Number(accountSummary?.wallet.available)
            : null
        }
        joining={isJoining}
        onClose={() => setJoinTargetEvent(null)}
        onConfirm={(_table, payload) => {
          if (!joinTargetEvent) return;
          void (joinTargetEvent.unifiedEventId
            ? joinUnifiedEvent(
                joinTargetEvent,
                payload.ownedPacksToUse,
                payload.ownedPackMix,
              )
            : isLimitedEvent(joinTargetEvent)
              ? enrollLimited(joinTargetEvent)
              : toast.error("This event has no active lobby."));
        }}
      />
    </div>
  );
}

function displayEventToTableSummary(
  ev: DisplayEvent,
  unitPackCoins: number,
  requiredSealedProductId: string | null,
  packMix?: readonly TablePackEntry[],
): TableSummary {
  const limited = isLimitedEvent(ev);
  const isSealed =
    ev.formatKey === "sealed" || ev.eventKind.includes("sealed");
  const isPrerelease = ev.eventKind.includes("prerelease");
  const isTwoHeadedGiant =
    ev.eventKind.includes("two_headed_giant") ||
    ev.formatKey.includes("two_headed") ||
    ev.title.toLowerCase().includes("two-headed");
  const isMultiplayerPod =
    !isTwoHeadedGiant &&
    (ev.eventKind === "commander_bracket_showcase" ||
      ev.commanderBracket !== null ||
      ev.formatKey === "commander" ||
      ev.formatKey === "paupercommander" ||
      ev.formatKey === "predh" ||
      ev.title.toLowerCase().includes("kingdoms"));
  const cardSource: TableSummary["cardSource"] = !limited
    ? "constructed"
    : isSealed
      ? isPrerelease
        ? "prerelease_sealed"
        : "sealed_deck"
      : "booster_draft";
  const tournamentStructure: TableSummary["tournamentStructure"] =
    isMultiplayerPod || isTwoHeadedGiant ? "multiplayer_pods" : "swiss";
  const setCode =
    limited && ev.setCode ? ev.setCode.toUpperCase() : null;
  const setName = limited
    ? (ev.setName ?? setDisplayName(setCode) ?? setCode)
    : null;

  return {
    id: ev.unifiedEventId ?? ev.id,
    origin: "system_scheduled",
    hostAccountId: null,
    hostIsSpectator: false,
    hostUsername: "Spellwake",
    playMode: "collection",
    visibility: "open",
    title: ev.title,
    flightLabel: ev.flightLabel,
    cardSource,
    tournamentStructure,
    tableProfileRevisionId: "",
    tableProfileKey: isTwoHeadedGiant
      ? "two_headed_giant_commander"
      : isMultiplayerPod
        ? "commander_ffa"
        : "duel_1v1",
    formatId: limited ? null : normalizeFormatSlug(ev.formatKey),
    commanderBracket: ev.commanderBracket,
    targetSeats: ev.maxPlayers ?? 0,
    minSeats: limited ? 6 : isMultiplayerPod || isTwoHeadedGiant ? 4 : 2,
    totalRounds: 3,
    currentRound: 0,
    allowAiBots: false,
    allowCustomCards: false,
    shareHostDecks: false,
    planechaseEnabled: false,
    rangeOfInfluence: null,
    isTwoHeadedGiant,
    isRanked: false,
    entryProductUnitCoins: unitPackCoins,
    requiredProductQty: limited ? ev.requiredProductQty : 0,
    requiredSealedProductId:
      limited && ev.requiredProductQty > 0 ? requiredSealedProductId : null,
    setCode,
    setName,
    ...(packMix && packMix.length > 0 ? { packMix } : {}),
    ...(limited
      ? {
          limitedOwnership:
            ev.requiredProductQty > 0 ? "keeper" : "system_phantom",
        }
      : {}),
    packFundingMode:
      limited && ev.requiredProductQty > 0 ? "player_funded" : "none",
    prizeFeePerPlayerCoins: 0,
    hostExtraFeeCoins: 0,
    systemEntryCoins: ev.entryCoins ?? 0,
    ...(ev.burnCoins !== null ? { systemBurnCoins: ev.burnCoins } : {}),
    ...(ev.houseBonusCoins !== null
      ? { systemHouseBonusCoins: ev.houseBonusCoins }
      : {}),
    ...(ev.houseBonusMaxPlayers !== null
      ? { systemHouseBonusMaxPlayers: ev.houseBonusMaxPlayers }
      : {}),
    prizeSlotCount: 0,
    state: "lobby",
    startsAt: ev.startsAt,
    lobbyExpiresAt: ev.lobbyExpiresAt,
    createdAt: ev.startsAt,
    filledSeats: ev.participantCount,
    isHost: false,
    isMember: Boolean(ev.myParticipantId),
    hasFriendInLobby: false,
    participantsPreview: [],
  };
}

export interface LeagueEventModalProps {
  selectedEvent: DisplayEvent | null;
  selectedPhase: EventPhase;
  selectedHold: ActiveHold | null;
  selectedMedia: EventShowcaseMedia;
  selectedArtUrl: string | null;
  returnFocusRef?: React.RefObject<HTMLButtonElement | null>;
  onClose: () => void;
  onOpenEvent: (unifiedEventId: string) => void;
  onRequestJoin: (event: DisplayEvent) => void;
  onCountdownZero: () => void;
}

export function LeagueEventModal({
  selectedEvent,
  selectedPhase,
  selectedHold,
  selectedMedia,
  selectedArtUrl,
  returnFocusRef,
  onClose,
  onOpenEvent,
  onRequestJoin,
  onCountdownZero,
}: LeagueEventModalProps): ReactElement {
  return (
    <SplitStageDialog
      open={selectedEvent !== null}
      title={selectedEvent?.title ?? "Event"}
      onClose={onClose}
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
        const actualSetCode = selectedEvent.setCode
          ? selectedEvent.setCode.toUpperCase()
          : null;
        const setName =
          selectedEvent.setName ??
          setDisplayName(actualSetCode) ??
          actualSetCode;
        const poolPerPlayer =
          Math.max(
            0,
            (selectedEvent.entryCoins ?? 0) - (selectedEvent.burnCoins ?? 0),
          ) + (selectedEvent.houseBonusCoins ?? 0);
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
        const modalCoinRows = computeCoinPayoutRows({
          prizePoolCoins: poolPerPlayer > 0 ? 10_000 : 0,
          targetSeats: eventPayoutModel === "record_pod" ? 8 : 4,
          payoutModel: eventPayoutModel,
          groupTiedRanks: true,
        });
        const prizeHeaderMeta =
          selectedEvent.houseBonusCoins !== null &&
          selectedEvent.houseBonusCoins > 0 ? (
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
          ) : selectedEvent.entryCoins !== null &&
            selectedEvent.entryCoins > 0 ? (
            <span>Entries</span>
          ) : null;
        const canJoinSelected = Boolean(
          selectedEvent.unifiedEventId ||
          (limited ? selectedEvent.limitedEventId : null),
        );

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
                          : actualSetCode === "MYSTERY"
                            ? (isSealed ? "Same mystery kit for everyone, revealed at start" : "3 packs from one set or block, revealed at start")
                          : actualSetCode === "CHAOS"
                            ? "3 mixed packs per player"
                          : selectedEvent.requiredProductKind === "prerelease_pack"
                            ? `${setName ? `${setName} ` : ""}Prerelease Kit`
                          : setName
                            ? `${hasPackEntry ? `${requiredPacks}× ` : isSealed ? "6× " : "3× "}${setName}`
                            : `${hasPackEntry ? `${requiredPacks}× ` : isSealed ? "6× " : "3× "}packs`}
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
                    {selectedEvent.entryCoins !== null ? (
                      <InlineCoin amount={selectedEvent.entryCoins} />
                    ) : (
                      <span>—</span>
                    )}
                    {hasPackEntry && (
                      <span>
                        +{" "}
                        {selectedEvent.requiredProductKind === "prerelease_pack"
                          ? `${requiredPacks}× Prerelease Kit`
                          : `${requiredPacks}× packs`}
                      </span>
                    )}
                  </dd>
                </div>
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
                    showCoins={false}
                    showSharePercent={false}
                  />
                </div>
              )}
            </div>

            <div className={s.modalFooter}>
              {selectedPhase === "running" ? (
                selectedEvent.unifiedEventId ? (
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
                selectedEvent.unifiedEventId ? (
                  <button
                    type="button"
                    className={s.modalPrimaryBtn}
                    onClick={() => onOpenEvent(selectedEvent.unifiedEventId!)}
                  >
                    Open event
                  </button>
                ) : (
                  <button
                    type="button"
                    className={s.modalPrimaryBtn}
                    disabled
                  >
                    Entered
                  </button>
                )
              ) : selectedPhase === "open" ? (
                <button
                  type="button"
                  className={s.modalPrimaryBtn}
                  disabled={!canJoinSelected}
                  onClick={() => onRequestJoin(selectedEvent)}
                >
                  Join event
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
