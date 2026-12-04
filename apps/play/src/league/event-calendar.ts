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

/** Evenly spaced 8-hour global weekday flights (`01:00`, `09:00`, `17:00` UTC). */
export const WEEKDAY_FLIGHTS: readonly {
  readonly suffix: string;
  readonly utcHour: number;
  readonly label: string;
}[] = [
  { suffix: "na", utcHour: 1, label: "Americas Prime" },
  { suffix: "apac", utcHour: 9, label: "APAC Prime" },
  { suffix: "eu", utcHour: 17, label: "Europe Prime" },
];

const SATURDAY_MAJORS: readonly { formatKey: string; title: string }[] = [
  { formatKey: "legacy", title: "Saturday Legacy Major" },
  { formatKey: "pioneer", title: "Saturday Pioneer Major" },
  { formatKey: "premodern", title: "Saturday Premodern Major" },
  { formatKey: "vintage", title: "Saturday Vintage Major" },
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
      requiredProductKind: string | null,
      requiredProductQty: number,
      trophyTitle: string,
    ) => {
      const startsAtIso = new Date((unixDay * 86_400 + utcHour * 3_600) * 1000).toISOString();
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
      requiredProductKind: string | null,
      requiredProductQty: number,
      trophyTitle: string,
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
          null,
          entryCoins,
          burnCoins,
          requiredProductKind,
          requiredProductQty,
          trophyTitle,
        );
      }
    };

    if (weekday === "monday") {
      pushWeekdayFlights("mon-pauper", "weekly_swiss", "Monday Pauper Weekly Swiss", "pauper", 500, 75, null, 0, "Monday Pauper Champion");
    } else if (weekday === "tuesday") {
      pushWeekdayFlights("tue-standard", "weekly_swiss", "Tuesday Standard Weekly Swiss", "standard", 500, 75, null, 0, "Tuesday Standard Champion");
    } else if (weekday === "wednesday") {
      pushWeekdayFlights("wed-premodern", "weekly_swiss", "Wednesday Premodern Weekly Swiss", "premodern", 500, 75, null, 0, "Wednesday Premodern Champion");
    } else if (weekday === "thursday") {
      pushWeekdayFlights("thu-modern", "weekly_swiss", "Thursday Modern Weekly Swiss", "modern", 500, 75, null, 0, "Thursday Modern Champion");
    } else if (weekday === "friday") {
      pushWeekdayFlights("fri-draft", "friday_night_draft", "Friday Night Keeper Draft", "draft", 600, 200, "play_booster", 3, "FNM Draft 3-0 Trophy");
    } else if (weekday === "saturday") {
      const major = SATURDAY_MAJORS[weekIdx]!;
      push("sat-major-early", 16, "Weekend Early", "weekend_major_swiss", major.title, major.formatKey, null, null, 500, 75, null, 0, "Weekend Major Champion");
      push("sat-flashback-draft", 18, "Weekend Prime", "spotlight_flashback_draft", "Saturday Spotlight Flashback Draft", "draft", null, null, 600, 200, "draft_booster", 3, "Flashback Draft 3-0 Trophy");
      push("sat-major-late", 21, "Weekend Americas", "weekend_major_swiss", major.title, major.formatKey, null, null, 500, 75, null, 0, "Weekend Major Champion");
    } else {
      push("sun-commander-b3", 16, "Bracket 3", "commander_bracket_showcase", "Sunday Commander Bracket 3 Tournament", "commander", 3, null, 500, 75, null, 0, "Commander Bracket 3 Champion");
      push("sun-sealed-challenge", 17, "Weekend Prime", "sealed_challenge", "Sunday Keeper Sealed Challenge", "sealed", null, null, 600, 200, "play_booster", 6, "Sunday Sealed Champion");
      push("sun-canlander-eu", 18, "Europe Prime", "weekly_swiss", "Sunday Canadian Highlander Weekly", "canadian-highlander", null, null, 500, 75, null, 0, "Canadian Highlander Champion");
      push("sun-commander-b4", 19, "Bracket 4", "commander_bracket_showcase", "Sunday Commander Bracket 4 Tournament", "commander", 4, null, 500, 75, null, 0, "Commander Bracket 4 Champion");
      push("sun-commander-b5", 22, "Bracket 5 · cEDH", "commander_bracket_showcase", "Sunday cEDH (Bracket 5) Tournament", "commander", 5, null, 500, 75, null, 0, "cEDH Bracket 5 Champion");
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
        100,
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
        200,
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
        200,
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
