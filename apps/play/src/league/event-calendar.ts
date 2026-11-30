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
  readonly kind: ScheduledEventKind;
  readonly title: string;
  readonly formatKey: string;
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

const SATURDAY_MAJORS: readonly { formatKey: string; title: string }[] = [
  { formatKey: "legacy", title: "Saturday Legacy Major" },
  { formatKey: "pioneer", title: "Saturday Pioneer Major" },
  { formatKey: "canadian-highlander", title: "Saturday Canadian Highlander Major" },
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
      kind: ScheduledEventKind,
      title: string,
      formatKey: string,
      setCode: string | null,
      entryCoins: number,
      burnCoins: number,
      requiredProductKind: string | null,
      requiredProductQty: number,
      trophyTitle: string,
    ) => {
      const startsAtIso = new Date((unixDay * 86_400 + utcHour * 3_600) * 1000).toISOString();
      events.push({
        idempotencyKey: `calendar:${slotKey}:${unixDay}:${setCode ? setCode.toLowerCase() : formatKey}`,
        startsAtIso,
        weekday,
        kind,
        title,
        formatKey,
        setCode,
        entryCoins,
        burnCoins,
        requiredProductKind,
        requiredProductQty,
        trophyTitle,
      });
    };

    if (weekday === "monday") {
      push("mon-pauper-swiss", 23, "weekly_swiss", "Monday Pauper Weekly Swiss", "pauper", null, 500, 75, null, 0, "Monday Pauper Champion");
    } else if (weekday === "tuesday") {
      push("tue-standard-swiss", 23, "weekly_swiss", "Tuesday Standard Weekly Swiss", "standard", null, 500, 75, null, 0, "Tuesday Standard Champion");
    } else if (weekday === "wednesday") {
      push("wed-flashback-draft", 23, "spotlight_flashback_draft", "Wednesday Spotlight Flashback Draft", "draft", null, 600, 200, "draft_booster", 3, "Flashback Draft 3-0 Trophy");
    } else if (weekday === "thursday") {
      push("thu-modern-swiss", 23, "weekly_swiss", "Thursday Modern Weekly Swiss", "modern", null, 500, 75, null, 0, "Thursday Modern Champion");
    } else if (weekday === "friday") {
      push("fri-fnm-draft", 23, "friday_night_draft", "Friday Night Keeper Draft", "draft", null, 600, 200, "play_booster", 3, "FNM Draft 3-0 Trophy");
    } else if (weekday === "saturday") {
      const major = SATURDAY_MAJORS[weekIdx]!;
      push("sat-weekend-major", 18, "weekend_major_swiss", major.title, major.formatKey, null, 500, 75, null, 0, "Weekend Major Champion");
    } else {
      push("sun-sealed-challenge", 18, "sealed_challenge", "Sunday Keeper Sealed Challenge", "sealed", null, 600, 200, "play_booster", 6, "Sunday Sealed Champion");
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
        "phantom-preview-constructed",
        20,
        "phantom_preview_constructed",
        `${activePhantomPreview.setName} Phantom Preview Constructed`,
        "future-standard",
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
        19,
        "quarterly_prerelease_sealed",
        `${activePrerelease.setName} Prerelease Sealed`,
        "sealed",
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
        "quarterly_prerelease_draft",
        `${activePrerelease.setName} Pre-Prerelease Draft`,
        "draft",
        setUpper,
        600,
        200,
        "play_booster",
        3,
        `${setUpper} Pre-Prerelease Draft Trophy`,
      );
      push(
        "prerelease-2hg",
        22,
        "quarterly_prerelease_two_headed_giant",
        `${activePrerelease.setName} Two-Headed Giant Prerelease`,
        "sealed",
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
