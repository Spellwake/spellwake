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
export const DEFAULT_LIMITED_SET_CODE = "FDN";

export const SET_DISPLAY_NAMES: Record<string, string> = {
  FDN: "Foundations",
  MH3: "Modern Horizons 3",
  MH2: "Modern Horizons 2",
  DSK: "Duskmourn: House of Horror",
  BLB: "Bloomburrow",
  OTJ: "Outlaws of Thunder Junction",
  DFT: "Aetherdrift",
  TDM: "Tarkir: Dragonstorm",
  FIN: "Final Fantasy",
  EOE: "Edge of Eternities",
  SPM: "Spider-Man",
  TLA: "Avatar: The Last Airbender",
  ECL: "Lorwyn Eclipsed",
  THS: "Theros",
  BNG: "Born of the Gods",
  JOU: "Journey into Nyx",
  LRW: "Lorwyn",
  MOR: "Morningtide",
  SHM: "Shadowmoor",
  EVE: "Eventide",
  M12: "Magic 2012",
  AKH: "Amonkhet",
  HOU: "Hour of Devastation",
  ISD: "Innistrad",
  KTK: "Khans of Tarkir",
  DOM: "Dominaria",
  RAV: "Ravnica: City of Guilds",
  TSP: "Time Spiral",
  "2X2": "Double Masters 2022",
  CMM: "Commander Masters",
  CHAOS: "Chaos Mix",
  MYSTERY: "Set revealed at start",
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

type WeeklyScheduleSlot = {
  readonly slotKey: string;
  readonly weekday: CalendarWeekday;
  readonly utcHour: number;
  readonly flightLabel: string;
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
};

/**
 * Canonical 47-slot weekly Collection Play schedule, mirrored from
 * `app.collection_event_schedule` (`enabled = true`) for demo/offline rendering.
 */
const COLLECTION_WEEKLY_SCHEDULE: readonly WeeklyScheduleSlot[] = [
  // Monday UTC (includes Sunday night Americas slots)
  { slotKey: "sun-vintage-na", weekday: "monday", utcHour: 1, flightLabel: "Americas Prime", kind: "weekend_major_swiss", title: "Vintage", formatKey: "vintage", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 250, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Vintage Champion" },
  { slotKey: "sun-commander-b3-na", weekday: "monday", utcHour: 3, flightLabel: "Americas Late", kind: "commander_bracket_showcase", title: "Commander Bracket 3", formatKey: "commander", commanderBracket: 3, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Commander Bracket 3 Champion" },
  { slotKey: "mon-standard-apac", weekday: "monday", utcHour: 9, flightLabel: "APAC Prime", kind: "weekly_swiss", title: "Standard", formatKey: "standard", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Standard Champion" },
  { slotKey: "mon-crucible-eu", weekday: "monday", utcHour: 17, flightLabel: "Europe Prime", kind: "weekly_swiss", title: "Crucible", formatKey: "crucible", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Crucible Champion" },
  { slotKey: "mon-pauper-eu", weekday: "monday", utcHour: 18, flightLabel: "Europe Prime", kind: "weekly_swiss", title: "Pauper", formatKey: "pauper", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Pauper Champion" },
  // Tuesday UTC (includes Monday night Americas slots)
  { slotKey: "mon-standard-na", weekday: "tuesday", utcHour: 1, flightLabel: "Americas Prime", kind: "weekly_swiss", title: "Standard", formatKey: "standard", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Standard Champion" },
  { slotKey: "mon-oathbreaker-na", weekday: "tuesday", utcHour: 2, flightLabel: "Weekly Spotlight", kind: "weekly_swiss", title: "Oathbreaker", formatKey: "oathbreaker", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Oathbreaker Champion" },
  { slotKey: "mon-commander-b3-late", weekday: "tuesday", utcHour: 3, flightLabel: "Americas Late", kind: "commander_bracket_showcase", title: "Commander Bracket 3", formatKey: "commander", commanderBracket: 3, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Commander Bracket 3 Champion" },
  { slotKey: "tue-pioneer-apac", weekday: "tuesday", utcHour: 9, flightLabel: "APAC Prime", kind: "weekly_swiss", title: "Pioneer", formatKey: "pioneer", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Pioneer Champion" },
  { slotKey: "tue-premodern-eu", weekday: "tuesday", utcHour: 18, flightLabel: "Europe Prime", kind: "weekly_swiss", title: "Premodern", formatKey: "premodern", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Premodern Champion" },
  // Wednesday UTC (includes Tuesday night Americas slots)
  { slotKey: "tue-pioneer-na", weekday: "wednesday", utcHour: 1, flightLabel: "Americas Prime", kind: "weekly_swiss", title: "Pioneer", formatKey: "pioneer", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Pioneer Champion" },
  { slotKey: "tue-pauper-edh-na", weekday: "wednesday", utcHour: 2, flightLabel: "Weekly Spotlight", kind: "weekly_swiss", title: "Pauper Commander", formatKey: "paupercommander", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Pauper Commander Champion" },
  { slotKey: "tue-premodern-na-late", weekday: "wednesday", utcHour: 3, flightLabel: "Americas Late", kind: "weekly_swiss", title: "Premodern", formatKey: "premodern", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Premodern Champion" },
  { slotKey: "tue-crucible-west", weekday: "wednesday", utcHour: 4, flightLabel: "West Coast & APAC", kind: "weekly_swiss", title: "Crucible", formatKey: "crucible", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Crucible Champion" },
  { slotKey: "wed-modern-apac", weekday: "wednesday", utcHour: 9, flightLabel: "APAC Prime", kind: "weekly_swiss", title: "Modern", formatKey: "modern", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Modern Champion" },
  { slotKey: "wed-duel-commander-eu", weekday: "wednesday", utcHour: 17, flightLabel: "Europe Prime", kind: "weekly_swiss", title: "Duel Commander", formatKey: "duel", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Duel Commander Champion" },
  { slotKey: "wed-commander-b3-eu", weekday: "wednesday", utcHour: 18, flightLabel: "Europe Prime", kind: "commander_bracket_showcase", title: "Commander Bracket 3", formatKey: "commander", commanderBracket: 3, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Commander Bracket 3 Champion" },
  // Thursday UTC (includes Wednesday night Americas slots)
  { slotKey: "wed-duel-commander-na", weekday: "thursday", utcHour: 0, flightLabel: "Americas Prime", kind: "weekly_swiss", title: "Duel Commander", formatKey: "duel", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Duel Commander Champion" },
  { slotKey: "wed-modern-na", weekday: "thursday", utcHour: 1, flightLabel: "Americas Prime", kind: "weekly_swiss", title: "Modern", formatKey: "modern", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Modern Champion" },
  { slotKey: "wed-penny-na", weekday: "thursday", utcHour: 2, flightLabel: "Weekly Spotlight", kind: "weekly_swiss", title: "Penny Dreadful", formatKey: "penny", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Penny Dreadful Champion" },
  { slotKey: "wed-legacy-na-late", weekday: "thursday", utcHour: 3, flightLabel: "Americas Late", kind: "weekly_swiss", title: "Legacy", formatKey: "legacy", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Legacy Champion" },
  { slotKey: "thu-legacy-apac", weekday: "thursday", utcHour: 9, flightLabel: "APAC Prime", kind: "weekly_swiss", title: "Legacy", formatKey: "legacy", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Legacy Champion" },
  { slotKey: "thu-prefire-eu", weekday: "thursday", utcHour: 18, flightLabel: "Europe Prime", kind: "weekly_swiss", title: "Pre-FIRE Modern", formatKey: "pre-fire-modern", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Pre-FIRE Modern Champion" },
  // Friday UTC (includes Thursday night Americas slots)
  { slotKey: "thu-pauper-na", weekday: "friday", utcHour: 1, flightLabel: "Americas Prime", kind: "weekly_swiss", title: "Pauper", formatKey: "pauper", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Pauper Champion" },
  { slotKey: "thu-predh-na", weekday: "friday", utcHour: 2, flightLabel: "Weekly Spotlight", kind: "weekly_swiss", title: "PreDH", formatKey: "predh", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "PreDH Champion" },
  { slotKey: "thu-prefire-na-late", weekday: "friday", utcHour: 3, flightLabel: "Americas Late", kind: "weekly_swiss", title: "Pre-FIRE Modern", formatKey: "pre-fire-modern", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Pre-FIRE Modern Champion" },
  { slotKey: "fri-draft-apac", weekday: "friday", utcHour: 9, flightLabel: "APAC Prime", kind: "friday_night_draft", title: "Crucible Keeper Draft", formatKey: "draft", commanderBracket: null, setCode: "THS", entryCoins: 600, burnCoins: 0, houseBonusCoins: 200, requiredProductKind: "draft_booster", requiredProductQty: 3, trophyTitle: "Crucible Keeper Draft 3-0 Trophy" },
  { slotKey: "fri-draft-eu-early", weekday: "friday", utcHour: 17, flightLabel: "Europe Early", kind: "friday_night_draft", title: "Standard Keeper Draft", formatKey: "draft", commanderBracket: null, setCode: DEFAULT_LIMITED_SET_CODE, entryCoins: 600, burnCoins: 0, houseBonusCoins: 200, requiredProductKind: "play_booster", requiredProductQty: 3, trophyTitle: "Standard Keeper Draft 3-0 Trophy" },
  { slotKey: "fri-phantom-draft-eu", weekday: "friday", utcHour: 18, flightLabel: "Europe Prime", kind: "friday_night_draft", title: "Crucible Phantom Draft", formatKey: "draft", commanderBracket: null, setCode: "LRW", entryCoins: 600, burnCoins: 0, houseBonusCoins: 200, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Crucible Phantom Draft 3-0 Trophy" },
  // Saturday UTC (includes Friday night Americas FNM slots)
  { slotKey: "fri-crucible-na", weekday: "saturday", utcHour: 0, flightLabel: "Americas Prime", kind: "weekly_swiss", title: "Crucible", formatKey: "crucible", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Crucible Champion" },
  { slotKey: "fri-draft-na", weekday: "saturday", utcHour: 1, flightLabel: "Americas Prime", kind: "friday_night_draft", title: "Crucible Keeper Draft", formatKey: "draft", commanderBracket: null, setCode: "SHM", entryCoins: 600, burnCoins: 0, houseBonusCoins: 200, requiredProductKind: "draft_booster", requiredProductQty: 3, trophyTitle: "Crucible Keeper Draft 3-0 Trophy" },
  { slotKey: "fri-commander-b3-na", weekday: "saturday", utcHour: 2, flightLabel: "Americas Prime", kind: "commander_bracket_showcase", title: "Commander Bracket 3", formatKey: "commander", commanderBracket: 3, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Commander Bracket 3 Champion" },
  { slotKey: "fri-phantom-draft-late", weekday: "saturday", utcHour: 3, flightLabel: "Americas Late", kind: "friday_night_draft", title: "Standard Phantom Draft", formatKey: "draft", commanderBracket: null, setCode: DEFAULT_LIMITED_SET_CODE, entryCoins: 600, burnCoins: 0, houseBonusCoins: 200, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Standard Phantom Draft 3-0 Trophy" },
  { slotKey: "fri-draft-west", weekday: "saturday", utcHour: 4, flightLabel: "West Coast Night", kind: "friday_night_draft", title: "Standard Keeper Draft", formatKey: "draft", commanderBracket: null, setCode: DEFAULT_LIMITED_SET_CODE, entryCoins: 600, burnCoins: 0, houseBonusCoins: 200, requiredProductKind: "play_booster", requiredProductQty: 3, trophyTitle: "Standard Keeper Draft 3-0 Trophy" },
  { slotKey: "sat-commander-b3-eu", weekday: "saturday", utcHour: 16, flightLabel: "Europe Prime", kind: "commander_bracket_showcase", title: "Commander Bracket 3", formatKey: "commander", commanderBracket: 3, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Commander Bracket 3 Champion" },
  { slotKey: "sat-sealed-challenge", weekday: "saturday", utcHour: 17, flightLabel: "Weekend Prime", kind: "sealed_challenge", title: "Crucible Keeper Sealed", formatKey: "sealed", commanderBracket: null, setCode: "THS", entryCoins: 600, burnCoins: 0, houseBonusCoins: 250, requiredProductKind: "prerelease_pack", requiredProductQty: 1, trophyTitle: "Crucible Keeper Sealed Champion" },
  { slotKey: "sat-standard-weekend", weekday: "saturday", utcHour: 21, flightLabel: "Weekend Prime", kind: "weekend_major_swiss", title: "Standard", formatKey: "standard", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 250, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Standard Champion" },
  // Sunday UTC (includes Saturday night Americas slots)
  { slotKey: "sat-standard-sealed", weekday: "sunday", utcHour: 0, flightLabel: "Americas Prime", kind: "sealed_challenge", title: "Standard Keeper Sealed", formatKey: "sealed", commanderBracket: null, setCode: DEFAULT_LIMITED_SET_CODE, entryCoins: 600, burnCoins: 0, houseBonusCoins: 250, requiredProductKind: "prerelease_pack", requiredProductQty: 1, trophyTitle: "Standard Keeper Sealed Champion" },
  { slotKey: "sat-modern-na", weekday: "sunday", utcHour: 1, flightLabel: "Americas Prime", kind: "weekend_major_swiss", title: "Modern", formatKey: "modern", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 250, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Modern Champion" },
  { slotKey: "sat-commander-b4-na", weekday: "sunday", utcHour: 2, flightLabel: "Americas Prime", kind: "commander_bracket_showcase", title: "Commander Bracket 4", formatKey: "commander", commanderBracket: 4, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Commander Bracket 4 Champion" },
  { slotKey: "sat-commander-b5-west", weekday: "sunday", utcHour: 4, flightLabel: "West Coast Night", kind: "commander_bracket_showcase", title: "Unlimited (Bracket 5)", formatKey: "commander", commanderBracket: 5, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Unlimited Bracket 5 Champion" },
  { slotKey: "sun-vintage-eu", weekday: "sunday", utcHour: 16, flightLabel: "Europe Prime", kind: "weekend_major_swiss", title: "Vintage", formatKey: "vintage", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 250, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Vintage Champion" },
  { slotKey: "sun-canlander-eu", weekday: "sunday", utcHour: 18, flightLabel: "Europe Prime", kind: "weekly_swiss", title: "Canadian Highlander", formatKey: "canadian-highlander", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Canadian Highlander Champion" },
  { slotKey: "sun-commander-b4", weekday: "sunday", utcHour: 19, flightLabel: "Weekend Prime", kind: "commander_bracket_showcase", title: "Commander Bracket 4", formatKey: "commander", commanderBracket: 4, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Commander Bracket 4 Champion" },
  { slotKey: "sun-oldschool-pm", weekday: "sunday", utcHour: 20, flightLabel: "Weekend Prime", kind: "weekly_swiss", title: "Old School 93/94", formatKey: "oldschool", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Old School 93/94 Champion" },
  { slotKey: "sun-tlr-pm", weekday: "sunday", utcHour: 21, flightLabel: "Weekend Prime", kind: "weekly_swiss", title: "Tiny Leaders Reborn", formatKey: "tlr", commanderBracket: null, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Tiny Leaders Reborn Champion" },
  { slotKey: "sun-commander-b5", weekday: "sunday", utcHour: 22, flightLabel: "Weekend Prime", kind: "commander_bracket_showcase", title: "Unlimited (Bracket 5)", formatKey: "commander", commanderBracket: 5, setCode: null, entryCoins: 500, burnCoins: 0, houseBonusCoins: 150, requiredProductKind: null, requiredProductQty: 0, trophyTitle: "Unlimited Bracket 5 Champion" },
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

    for (const slot of COLLECTION_WEEKLY_SCHEDULE) {
      if (slot.weekday !== weekday) continue;
      push(
        slot.slotKey,
        slot.utcHour,
        slot.flightLabel,
        slot.kind,
        slot.title,
        slot.formatKey,
        slot.commanderBracket,
        slot.setCode,
        slot.entryCoins,
        slot.burnCoins,
        slot.houseBonusCoins,
        slot.requiredProductKind,
        slot.requiredProductQty,
        slot.trophyTitle,
      );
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

export function startOfLocalWeek(anchor: Date, weekOffset: number): Date {
  const d = new Date(
    anchor.getFullYear(),
    anchor.getMonth(),
    anchor.getDate(),
  );
  const mondayShift = (d.getDay() + 6) % 7;
  d.setDate(d.getDate() - mondayShift + weekOffset * 7);
  return d;
}

/**
 * Computes the stable multi-week query window shared between `EventsPage` and
 * navigation hover prefetching (`route-preload.ts`) so React Query cache keys
 * match identically and adjacent week jumps never flicker.
 */
export function eventsCalendarWindow(
  anchor: Date,
  weekOffset = 0,
): { from: string; until: string } {
  const currentWeekMonday = startOfLocalWeek(anchor, 0);
  const weekMonday = startOfLocalWeek(anchor, weekOffset);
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
}

/**
 * Computes the initial vertical scroll offset for an overflowing calendar day
 * column based on the viewer's local time of day:
 * - Earlier in the day (before 12:00): top (`0`).
 * - Midday (12:00–16:00): smooth proportional progression.
 * - Later in the day (16:00+): bottom (`scrollHeight - clientHeight`).
 */
export function initialDayColumnScrollTop(
  scrollHeight: number,
  clientHeight: number,
  now: Date = new Date(),
): number {
  const maxScroll = Math.max(0, scrollHeight - clientHeight);
  if (maxScroll <= 0) return 0;
  const hour = now.getHours() + now.getMinutes() / 60;
  if (hour < 12) return 0;
  if (hour >= 16) return maxScroll;
  return Math.round(((hour - 12) / 4) * maxScroll);
}
