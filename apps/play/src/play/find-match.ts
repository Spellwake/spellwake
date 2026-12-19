import type { z } from "zod";
import {
  enqueueMatchmakingSchema,
  queueEntrySchema,
  type profileConfigurationSchema,
  type tableProfileSchema,
} from "@spellwake/application-contracts";
import type { PlayMode, ShelfDeck } from "../decks/deck-sources";
import type { WaitRange } from "../data/ranked-queue-timing";

export type MatchLength = "single" | "three";
export const LENGTH_LABEL: Record<MatchLength, string> = {
  single: "Single game",
  three: "Best of three",
};

type TableProfile = z.infer<typeof tableProfileSchema>;
type ProfileConfiguration = z.infer<typeof profileConfigurationSchema>;
export type QueueEntry = z.infer<typeof queueEntrySchema>;
/** One table a deck may be queued for. */
export type QueueChoice = { profileId: string; configurationKey: string };

/** Returns true when a matchmaking configuration key is scoped to Collection Ranked play only. */
export function isRankedOnlyConfiguration(configurationKey: string): boolean {
  return /-ranked-bo[13]$/.test(configurationKey);
}

/**
 * The tables a format can be queued for, by match length: every configuration
 * of that format on a profile that takes part in matchmaking, excluding
 * Collection-only Ranked queues when browsing in Open Play mode.
 */
export function queueChoices(
  profiles: readonly TableProfile[],
  configurations: ReadonlyMap<string, readonly ProfileConfiguration[]>,
  formatId: string,
  mode?: PlayMode,
): Record<MatchLength, QueueChoice[]> {
  const choices: Record<MatchLength, QueueChoice[]> = { single: [], three: [] };
  for (const profile of profiles) {
    if (!profile.hasMatchmaking) continue;
    for (const configuration of configurations.get(profile.id) ?? []) {
      if (configuration.formatId !== formatId) continue;
      if (mode === "open" && isRankedOnlyConfiguration(configuration.key)) {
        continue;
      }
      choices[configuration.structure === "bo3" ? "three" : "single"].push({
        profileId: profile.id,
        configurationKey: configuration.key,
      });
    }
  }
  return choices;
}

/**
 * Seat count for each match length when every eligible configuration for that
 * length shares the same table size (for example, 4 for cEDH or 2 for 1v1),
 * otherwise null.
 */
export function queueSeatCounts(
  profiles: readonly TableProfile[],
  configurations: ReadonlyMap<string, readonly ProfileConfiguration[]>,
  formatId: string,
  mode?: PlayMode,
): Record<MatchLength, number | null> {
  const seen: Record<MatchLength, Set<number>> = {
    single: new Set(),
    three: new Set(),
  };
  for (const profile of profiles) {
    if (!profile.hasMatchmaking) continue;
    for (const configuration of configurations.get(profile.id) ?? []) {
      if (configuration.formatId !== formatId) continue;
      if (mode === "open" && isRankedOnlyConfiguration(configuration.key)) {
        continue;
      }
      const seats = Number(configuration.seatCount);
      if (Number.isInteger(seats) && seats >= 2) {
        seen[configuration.structure === "bo3" ? "three" : "single"].add(seats);
      }
    }
  }
  return {
    single: seen.single.size === 1 ? [...seen.single][0]! : null,
    three: seen.three.size === 1 ? [...seen.three][0]! : null,
  };
}

/**
 * The request that queues one deck for the given tables against players
 * only. Null where the contract would refuse it, so nothing invalid is sent.
 */
export function enqueueRequest(input: {
  requestId: string;
  mode: PlayMode;
  ranked: boolean;
  deckRevisionId: string;
  choices: readonly QueueChoice[];
}): z.infer<typeof enqueueMatchmakingSchema> | null {
  const competitive = input.ranked && input.mode === "collection";
  const choices = competitive
    ? input.choices
    : input.choices.filter(
        (choice) => !isRankedOnlyConfiguration(choice.configurationKey),
      );
  const request = enqueueMatchmakingSchema.safeParse({
    requestId: input.requestId,
    mode: input.mode,
    // Only a Collection deck can be played for rank.
    competitive,
    alternatives: [
      {
        deckRevisionId: input.deckRevisionId,
        choices: choices.map((choice) => ({
          ...choice,
          maximumAiSeats: "0",
          maximumSponsoredAiSeats: "0",
        })),
      },
    ],
  });
  return request.success ? request.data : null;
}

/** The queue's entries that read as the contract says. */
export function queueEntries(items: readonly unknown[]): QueueEntry[] {
  return items.flatMap((item) => {
    const entry = queueEntrySchema.safeParse(item);
    return entry.success ? [entry.data] : [];
  });
}

/**
 * The search this account has running, if any: the entry of the given
 * request where one is named, else any entry still waiting or just matched.
 */
export function activeEntry(
  entries: readonly QueueEntry[],
  intentId: string | null,
  ignoredClaimedRooms?: ReadonlySet<string>,
): QueueEntry | null {
  const live = entries.filter(
    (entry) =>
      entry.state !== "canceled" &&
      !(
        entry.state === "claimed" &&
        entry.claimedRoomId &&
        ignoredClaimedRooms?.has(entry.claimedRoomId)
      ),
  );
  return (
    (intentId
      ? live.find((entry) => entry.intentId === intentId)
      : live.find(
          (entry) => entry.state === "queued" || entry.state === "claimed",
        )) ?? null
  );
}

/** Why a search could not start, in the dialog's words. */
export function enqueueFailure(errors: Record<string, unknown>): string {
  if ("collection" in errors) return "This deck contains cards you don’t own.";
  if ("deck" in errors) return "Save this deck before finding a match.";
  if ("choice" in errors || "choices" in errors)
    return "This match isn’t available for this format.";
  return "Couldn’t start the search.";
}

/** "Standard · Best of three · Ranked" or "Commander · 4-player · Single game · Ranked". */
export function searchTerms(
  format: string,
  length: MatchLength,
  ranked: boolean,
  seatCount?: number | null,
): string {
  return [
    format,
    ...(seatCount && seatCount > 2 ? [`${seatCount}-player`] : []),
    LENGTH_LABEL[length],
    ...(ranked ? ["Ranked"] : []),
  ].join(" · ");
}

export function elapsedTime(seconds: number): string {
  return Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0");
}

/** Estimate is a range of total waits, never a second countdown. */
export function waitLabel(
  range: WaitRange | null | undefined,
  elapsed: number,
): string | null {
  if (!range || elapsed >= range.highSeconds) return null;
  const { lowSeconds: low, highSeconds: high } = range;
  if (low === 0) return `Estimated wait · Up to ${high} seconds`;
  const amount = low === high ? `About ${high}` : `${low}–${high}`;
  return `Estimated wait · ${amount} seconds`;
}

/** What the shelf and active matchmaking scene know about one queue intent. */
export type FindMatchSource = {
  /** Which match lengths this deck's format can be queued for. Null while that is read. */
  lengths: Record<MatchLength, boolean> | null;
  /** Uniform table seat count per match length (e.g. 4 for cEDH, 2 for 1v1), if known. */
  seatCounts?: Record<MatchLength, number | null> | null;
  /** Seat count of the active search, when known. */
  searchingSeatCount?: number | null;
  searchingLength?: MatchLength | null;
  waitEstimate?: WaitRange | null;
  /** On recovery, the active revision can belong to another deck on this shelf. */
  recoveredDeck?: Pick<ShelfDeck, "name" | "appearance" | "format"> | null;
  unavailableReason?: string | undefined;
  phase: "idle" | "starting" | "searching" | "found";
  /** When the search began, for its timer. */
  since: number | null;
  /** What the running search was started with; null for one found already running. */
  terms: string | null;
  /** Set when the last step failed; cleared by the next. */
  failure: string | null;
  find: (length: MatchLength, ranked: boolean) => void;
  /** True when the search has stopped and the dialog can safely close. */
  cancel: () => Promise<boolean>;
};
