/**
 * Collection Play Automated Event Calendar helpers and Open Play sandbox framing.
 *
 * Mirrors `services/application/src/event_calendar.rs` so the Play/Events UI can
 * render upcoming daily/weekly Collection Play scheduled events and Quarterly Supply
 * Drop Prerelease weekends cleanly, while keeping Open Play a free player-hosted sandbox.
 */

export type CalendarWeekday =
  | "monday"
  | "tuesday"
  | "wednesday"
  | "thursday"
  | "friday"
  | "saturday"
  | "sunday";

export type ScheduledEventKind =
  | "weekly_swiss"
  | "spotlight_flashback_draft"
  | "friday_night_draft"
  | "weekend_major_swiss"
  | "commander_bracket_showcase"
  | "sealed_challenge"
  | "phantom_preview_constructed"
  | "quarterly_prerelease_sealed"
  | "quarterly_prerelease_draft"
  | "quarterly_prerelease_two_headed_giant";

export interface PhantomPreviewSpec {
  readonly setCode: string;
  readonly setName: string;
  readonly startDateIso: string; // YYYY-MM-DD (UTC)
  readonly endDateIso: string; // Pre-Prerelease Thursday YYYY-MM-DD (exclusive)
}

export interface CollectionCalendarEvent {
  readonly idempotencyKey: string;
  readonly startsAtIso: string;
  readonly weekday: CalendarWeekday;
  readonly flightLabel: string | null;
  readonly kind: ScheduledEventKind;
  readonly title: string;
  readonly formatKey: string;
  readonly commanderBracket: number | null;
  readonly setCode: string | null;
  readonly entryCoins: number;
  readonly burnCoins: number;
  readonly houseBonusCoins: number;
  readonly requiredProductKind: string | null;
  readonly requiredProductQty: number;
  readonly trophyTitle: string;
}

export interface QuarterlyPrereleaseSpec {
  readonly setCode: string;
  readonly setName: string;
  readonly startDateIso: string; // YYYY-MM-DD (UTC)
  readonly durationDays: number;
}

const WEEKDAYS: readonly CalendarWeekday[] = [
  "monday",
  "tuesday",
  "wednesday",
  "thursday",
  "friday",
  "saturday",
  "sunday",
];

/**
 * Every system-run scheduled event opens its table at `startsAtIso` and stays
 * open for 30 minutes (matching player-hosted table infrastructure). No two
 * system-run events may occupy overlapping 30-minute open windows.
 */
export const SYSTEM_EVENT_OPEN_WINDOW_MINUTES = 30;
export const SYSTEM_EVENT_OPEN_WINDOW_MS =
  SYSTEM_EVENT_OPEN_WINDOW_MINUTES * 60_000;

/**
 * System-run scheduled events are published 1 week in advance (every Monday at
 * 00:00 UTC) so the scheduler stamps every Limited slot with a concrete set
 * (or Chaos Draft).
 */
export const SYSTEM_EVENT_SCHEDULE_HORIZON_DAYS = 7;

export const DEFAULT_LIMITED_SET_CODE = "FDN";
export const DEFAULT_FLASHBACK_SET_CODE = "MH3";

export const SET_DISPLAY_NAMES: Record<string, string> = {
  FDN: "Foundations",
  MH3: "Modern Horizons 3",
  MH2: "Modern Horizons 2",
  DSK: "Duskmourn: House of Horror",
  BLB: "Bloomburrow",
  OTJ: "Outlaws of Thunder Junction",
  TDM: "Tarkir: Dragonstorm",
  FIN: "Final Fantasy",
  EOE: "Edge of Eternities",
  ISD: "Innistrad",
  KTK: "Khans of Tarkir",
  DOM: "Dominaria",
  RAV: "Ravnica: City of Guilds",
  TSP: "Time Spiral",
  LRW: "Lorwyn",
  "2X2": "Double Masters 2022",
  CMM: "Commander Masters",
  CHAOS: "Chaos Draft",
};

export function setDisplayName(setCode: string | null): string | null {
  if (!setCode) return null;
  const upper = setCode.trim().toUpperCase();
  return SET_DISPLAY_NAMES[upper] ?? upper;
}

export function openWindowsOverlap(
  startsAtMsA: number,
  startsAtMsB: number,
  windowMs: number = SYSTEM_EVENT_OPEN_WINDOW_MS,
): boolean {
  return Math.abs(startsAtMsA - startsAtMsB) < windowMs;
}

/**
 * Global weekday flights covering Americas Prime (01:00 UTC = 8 PM EST / 5 PM PST),
 * Americas Late (03:00 UTC = 10 PM EST / 7 PM PST), West Coast Night
 * (06:00 UTC = 1 AM EST / 10 PM PST), APAC Prime (09:00 UTC = 6 PM JST / 4 AM EST),
 * and Europe Prime (17:00 UTC = 6 PM CET / 12 PM EST).
 */
export const WEEKDAY_FLIGHTS: readonly {
  readonly suffix: string;
  readonly utcHour: number;
  readonly label: string;
}[] = [
  { suffix: "na", utcHour: 1, label: "Americas Prime" },
  { suffix: "na-late", utcHour: 3, label: "Americas Late" },
  { suffix: "west", utcHour: 6, label: "West Coast Night" },
  { suffix: "apac", utcHour: 9, label: "APAC Prime" },
  { suffix: "eu", utcHour: 17, label: "Europe Prime" },
];

const SATURDAY_MAJORS: readonly { formatKey: string; title: string }[] = [
  { formatKey: "legacy", title: "Legacy Major" },
  { formatKey: "pioneer", title: "Pioneer Major" },
  { formatKey: "premodern", title: "Premodern Major" },
  { formatKey: "vintage", title: "Vintage Major" },
];

function unixDayFromUtcDate(isoDate: string): number {
  const ms = Date.parse(`${isoDate}T00:00:00Z`);
  if (!Number.isFinite(ms)) {
    throw new Error(`Invalid UTC date: ${isoDate}`);
  }
  return Math.floor(ms / 86_400_000);
}

function weekdayFromUnixDay(unixDay: number): CalendarWeekday {
  const idx = (((unixDay + 3) % 7) + 7) % 7;
  return WEEKDAYS[idx]!;
}

export function buildUpcomingCollectionCalendar(
  startDateIso: string,
  dayCount: number,
  activePrerelease?: QuarterlyPrereleaseSpec | null,
  activePhantomPreview?: PhantomPreviewSpec | null,
): readonly CollectionCalendarEvent[] {
  const safeDays = Math.max(1, Math.min(60, Math.floor(dayCount)));
  const startDay = unixDayFromUtcDate(startDateIso);
  const preStart = activePrerelease
    ? unixDayFromUtcDate(activePrerelease.startDateIso)
    : null;
  const preEnd =
    activePrerelease && preStart !== null
      ? preStart + Math.max(1, Math.floor(activePrerelease.durationDays))
      : null;
  const phantomStart = activePhantomPreview
    ? unixDayFromUtcDate(activePhantomPreview.startDateIso)
    : null;
  const phantomEnd = activePhantomPreview
    ? unixDayFromUtcDate(activePhantomPreview.endDateIso)
    : null;

  const events: CollectionCalendarEvent[] = [];

  for (let offset = 0; offset < safeDays; offset++) {
    const unixDay = startDay + offset;
    const weekday = weekdayFromUnixDay(unixDay);
    const weekIdx =
      ((Math.floor((unixDay + 3) / 7) % SATURDAY_MAJORS.length) +
        SATURDAY_MAJORS.length) %
      SATURDAY_MAJORS.length;

    const push = (
      slotKey: string,
      utcHour: number,
      flightLabel: string | null,
      kind: ScheduledEventKind,
      title: string,
      formatKey: string,
      commanderBracket: number | null,
      setCode: string | null,
      entryCoins: number,
      burnCoins: number,
      houseBonusCoins: number,
      requiredProductKind: string | null,
      requiredProductQty: number,
      trophyTitle: string,
    ) => {
      const startsAtMs = (unixDay * 86_400 + utcHour * 3_600) * 1000;
      if (
        events.some((existing) =>
          openWindowsOverlap(Date.parse(existing.startsAtIso), startsAtMs),
        )
      ) {
        return;
      }
      const startsAtIso = new Date(startsAtMs).toISOString();
      const dateIso = startsAtIso.slice(0, 10);
      const idempotencyKey = setCode
        ? `${slotKey}:${setCode.toLowerCase()}:${dateIso}`
        : `${slotKey}:${dateIso}`;
      events.push({
        idempotencyKey,
        startsAtIso,
        weekday,
        flightLabel,
        kind,
        title,
        formatKey,
        commanderBracket,
        setCode,
        entryCoins,
        burnCoins,
        houseBonusCoins,
        requiredProductKind,
        requiredProductQty,
        trophyTitle,
      });
    };

    const pushWeekdayFlights = (
      prefix: string,
      kind: ScheduledEventKind,
      title: string,
      formatKey: string,
      entryCoins: number,
      burnCoins: number,
      houseBonusCoins: number,
      requiredProductKind: string | null,
      requiredProductQty: number,
      trophyTitle: string,
      setCode: string | null = null,
    ) => {
      for (const flight of WEEKDAY_FLIGHTS) {
        push(
          `${prefix}-${flight.suffix}`,
          flight.utcHour,
          flight.label,
          kind,
          title,
          formatKey,
          null,
          setCode,
          entryCoins,
          burnCoins,
          houseBonusCoins,
          requiredProductKind,
          requiredProductQty,
          trophyTitle,
        );
      }
    };

    if (weekday === "monday") {
      pushWeekdayFlights("mon-pauper", "weekly_swiss", "Pauper Weekly Swiss", "pauper", 500, 0, 150, null, 0, "Pauper Champion");
    } else if (weekday === "tuesday") {
      pushWeekdayFlights("tue-standard", "weekly_swiss", "Standard Weekly Swiss", "standard", 500, 0, 150, null, 0, "Standard Champion");
    } else if (weekday === "wednesday") {
      pushWeekdayFlights("wed-premodern", "weekly_swiss", "Premodern Weekly Swiss", "premodern", 500, 0, 150, null, 0, "Premodern Champion");
    } else if (weekday === "thursday") {
      pushWeekdayFlights("thu-modern", "weekly_swiss", "Modern Weekly Swiss", "modern", 500, 0, 150, null, 0, "Modern Champion");
    } else if (weekday === "friday") {
      pushWeekdayFlights("fri-draft", "friday_night_draft", "Keeper Draft", "draft", 600, 0, 200, "play_booster", 3, "FNM Draft 3-0 Trophy", DEFAULT_LIMITED_SET_CODE);
    } else if (weekday === "saturday") {
      const major = SATURDAY_MAJORS[weekIdx]!;
      push("sat-fnm-na", 1, "Americas Prime", "friday_night_draft", "Keeper Draft", "draft", null, DEFAULT_LIMITED_SET_CODE, 600, 0, 200, "play_booster", 3, "FNM Draft 3-0 Trophy");
      push("sat-fnm-na-late", 3, "Americas Late", "friday_night_draft", "Keeper Draft", "draft", null, DEFAULT_LIMITED_SET_CODE, 600, 0, 200, "play_booster", 3, "FNM Draft 3-0 Trophy");
      push("sat-fnm-west", 6, "West Coast Night", "friday_night_draft", "Keeper Draft", "draft", null, DEFAULT_LIMITED_SET_CODE, 600, 0, 200, "play_booster", 3, "FNM Draft 3-0 Trophy");
      push("sat-major-early", 16, "Weekend Early", "weekend_major_swiss", major.title, major.formatKey, null, null, 500, 0, 250, null, 0, "Weekend Major Champion");
      push("sat-flashback-draft", 18, "Weekend Prime", "spotlight_flashback_draft", "Spotlight Flashback Draft", "draft", null, DEFAULT_FLASHBACK_SET_CODE, 600, 0, 200, "draft_booster", 3, "Flashback Draft 3-0 Trophy");
      push("sat-major-late", 21, "Weekend Americas", "weekend_major_swiss", major.title, major.formatKey, null, null, 500, 0, 250, null, 0, "Weekend Major Champion");
    } else {
      const major = SATURDAY_MAJORS[weekIdx]!;
      push("sun-major-night", 3, "Americas Late", "weekend_major_swiss", major.title, major.formatKey, null, null, 500, 0, 250, null, 0, "Weekend Major Champion");
      push("sun-flashback-west", 6, "West Coast Night", "spotlight_flashback_draft", "Spotlight Flashback Draft", "draft", null, DEFAULT_FLASHBACK_SET_CODE, 600, 0, 200, "draft_booster", 3, "Flashback Draft 3-0 Trophy");
      push("sun-commander-b3", 16, "Bracket 3", "commander_bracket_showcase", "Commander Bracket 3", "commander", 3, null, 500, 0, 150, null, 0, "Commander Bracket 3 Champion");
      push("sun-sealed-challenge", 17, "Weekend Prime", "sealed_challenge", "Keeper Sealed Challenge", "sealed", null, DEFAULT_LIMITED_SET_CODE, 600, 0, 250, "play_booster", 6, "Sealed Champion");
      push("sun-canlander-eu", 18, "Europe Prime", "weekly_swiss", "Canadian Highlander Weekly", "canadian-highlander", null, null, 500, 0, 150, null, 0, "Canadian Highlander Champion");
      push("sun-commander-b4", 19, "Bracket 4", "commander_bracket_showcase", "Commander Bracket 4", "commander", 4, null, 500, 0, 150, null, 0, "Commander Bracket 4 Champion");
      push("sun-tlr-pm", 21, "Weekend Prime", "weekly_swiss", "Tiny Leaders Reborn", "tlr", null, null, 500, 0, 150, null, 0, "Tiny Leaders Reborn Champion");
      push("sun-commander-b5", 22, "Bracket 5 · cEDH", "commander_bracket_showcase", "cEDH (Bracket 5)", "commander", 5, null, 500, 0, 150, null, 0, "cEDH Bracket 5 Champion");
    }

    if (
      activePhantomPreview &&
      phantomStart !== null &&
      phantomEnd !== null &&
      unixDay >= phantomStart &&
      unixDay < phantomEnd
    ) {
      const setUpper = activePhantomPreview.setCode.trim().toUpperCase();
      push(
        "phantom-preview",
        19,
        "Spoiler Preview",
        "phantom_preview_constructed",
        `${activePhantomPreview.setName} Phantom Preview Constructed`,
        "future",
        null,
        setUpper,
        400,
        0,
        150,
        null,
        0,
        `${setUpper} Preview Champion`,
      );
    }

    if (
      activePrerelease &&
      preStart !== null &&
      preEnd !== null &&
      unixDay >= preStart &&
      unixDay < preEnd
    ) {
      const setUpper = activePrerelease.setCode.trim().toUpperCase();
      push(
        "prerelease-sealed",
        18,
        "Prerelease",
        "quarterly_prerelease_sealed",
        `${activePrerelease.setName} Prerelease Sealed`,
        "sealed",
        null,
        setUpper,
        600,
        0,
        250,
        "prerelease_pack",
        1,
        `${setUpper} Prerelease Champion`,
      );
      push(
        "prerelease-draft",
        21,
        "Prerelease",
        "quarterly_prerelease_draft",
        `${activePrerelease.setName} Pre-Prerelease Draft`,
        "draft",
        null,
        setUpper,
        600,
        0,
        200,
        "play_booster",
        3,
        `${setUpper} Pre-Prerelease Draft Trophy`,
      );
      push(
        "prerelease-2hg",
        20,
        "Prerelease 2HG",
        "quarterly_prerelease_two_headed_giant",
        `${activePrerelease.setName} Two-Headed Giant Prerelease`,
        "sealed",
        null,
        setUpper,
        600,
        0,
        250,
        "prerelease_pack",
        1,
        `${setUpper} 2HG Prerelease Champion`,
      );
    }
  }

  return events.sort(
    (a, b) =>
      a.startsAtIso.localeCompare(b.startsAtIso) ||
      a.idempotencyKey.localeCompare(b.idempotencyKey),
  );
}

export function formatEventEntrySummary(ev: CollectionCalendarEvent): string {
  const parts: string[] = [];
  if (ev.requiredProductKind && ev.requiredProductQty > 0) {
    const label = ev.requiredProductKind.replace(/_/g, " ");
    parts.push(`${ev.requiredProductQty}x ${label}`);
  }
  if (ev.entryCoins > 0) {
    parts.push(`${ev.entryCoins} coins`);
  }
  return parts.length > 0 ? parts.join(" + ") : "Free entry";
}
