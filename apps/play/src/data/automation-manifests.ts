/**
 * React Query hooks for live server-synced automation manifests:
 * - Canadian Highlander Points List (`GET /v1/formats/canadian-highlander/points`)
 * - Commander Brackets Manifest (`GET /v1/formats/commander/brackets-manifest`)
 * - Materialized Collection Play Event Calendar (`GET /v1/events/calendar`)
 *
 * All responses are parsed through Zod schemas; transient HTTP failures throw so
 * React Query can retry instead of caching `null` for an hour.
 */

import { useQuery } from "@tanstack/react-query";
import { z } from "zod";
import { useAccount } from "../auth/AccountProvider";
import { ownerBearer } from "./account";
import type { SyncedCanlanderManifest } from "./canlander-points";
import type { SyncedCommanderBracketManifest } from "./commander-brackets";

const canlanderManifestSchema = z.object({
  sourceUrl: z.string(),
  fetchedAtRfc3339: z.string(),
  contentDigest: z.string(),
  entries: z.array(
    z.object({
      cardName: z.string(),
      normalizedName: z.string(),
      points: z.number().int().min(1).max(10),
    }),
  ),
});

const canlanderResponseSchema = z.object({
  status: z.literal("success"),
  data: z.object({
    manifest: canlanderManifestSchema.nullable(),
  }),
});

const commanderManifestSchema = z.object({
  id: z.string().nullable().optional(),
  sourceDigest: z.string(),
  mldCardNames: z.array(z.string()),
  extraTurnCardNames: z.array(z.string()),
  nonlandTutorCardNames: z.array(z.string()),
  permanentFastManaCardNames: z.array(z.string()).optional(),
  twoCardCombos: z.array(
    z.object({
      cardA: z.string(),
      cardB: z.string(),
      earlyGame: z.boolean(),
    }),
  ),
  gameChangerCount: z.number().int().nonnegative().nullable().optional(),
  publishedAt: z.string().nullable().optional(),
});

const commanderManifestResponseSchema = z.object({
  status: z.literal("success"),
  data: z.object({
    manifest: commanderManifestSchema.nullable(),
  }),
});

const calendarOccurrenceSchema = z.object({
  id: z.string(),
  idempotencyKey: z.string(),
  eventKind: z.string(),
  title: z.string(),
  formatKey: z.string(),
  setCode: z.string().nullable(),
  startsAt: z.string(),
  limitedEventId: z.string().nullable(),
  swissTournamentId: z.string().nullable(),
  state: z.string(),
});

const calendarResponseSchema = z.object({
  status: z.literal("success"),
  data: z.object({
    occurrences: z.array(calendarOccurrenceSchema),
  }),
});

export type SyncedCalendarOccurrence = z.infer<typeof calendarOccurrenceSchema>;

async function fetchAuthenticatedJson<T>(
  origin: string,
  path: string,
  token: string,
  schema: z.ZodType<T>,
  signal?: AbortSignal,
): Promise<T> {
  const response = await fetch(`${origin}${path}`, {
    method: "GET",
    headers: {
      Authorization: `Bearer ${token}`,
      Accept: "application/json",
    },
    ...(signal ? { signal } : {}),
  });
  if (!response.ok) {
    throw new Error(`Manifest request ${path} failed with HTTP ${response.status}.`);
  }
  return schema.parse(await response.json());
}

/** Fetches the latest server-synced Canadian Highlander points manifest when signed in. */
export function useSyncedCanlanderManifest(): SyncedCanlanderManifest | null {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;

  const query = useQuery({
    queryKey: [
      "automation-canlander-manifest",
      services?.api.origin,
      owner?.accountId,
      owner?.sessionId,
    ],
    enabled: Boolean(owner && services),
    staleTime: 60 * 60 * 1000,
    retry: 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const token = await ownerBearer(services, owner);
      const parsed = await fetchAuthenticatedJson(
        services.api.origin,
        "/v1/formats/canadian-highlander/points",
        token,
        canlanderResponseSchema,
        signal,
      );
      return parsed.data.manifest;
    },
  });

  return query.data ?? null;
}

/** Fetches the latest server-synced Commander Brackets manifest (Scryfall oracle_tags + Spellbook). */
export function useSyncedCommanderBracketManifest(): SyncedCommanderBracketManifest | null {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;

  const query = useQuery({
    queryKey: [
      "automation-commander-brackets-manifest",
      services?.api.origin,
      owner?.accountId,
      owner?.sessionId,
    ],
    enabled: Boolean(owner && services),
    staleTime: 60 * 60 * 1000,
    retry: 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const token = await ownerBearer(services, owner);
      const parsed = await fetchAuthenticatedJson(
        services.api.origin,
        "/v1/formats/commander/brackets-manifest",
        token,
        commanderManifestResponseSchema,
        signal,
      );
      return parsed.data.manifest;
    },
  });

  return query.data ?? null;
}

/** Fetches materialized Collection Play calendar occurrences from Postgres. */
export function useSyncedEventCalendar(): readonly SyncedCalendarOccurrence[] | null {
  const { state, services } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;

  const query = useQuery({
    queryKey: [
      "automation-event-calendar",
      services?.api.origin,
      owner?.accountId,
      owner?.sessionId,
    ],
    enabled: Boolean(owner && services),
    staleTime: 5 * 60 * 1000,
    retry: 1,
    queryFn: async ({ signal }) => {
      if (!owner || !services) return null;
      const token = await ownerBearer(services, owner);
      const parsed = await fetchAuthenticatedJson(
        services.api.origin,
        "/v1/events/calendar",
        token,
        calendarResponseSchema,
        signal,
      );
      return parsed.data.occurrences;
    },
  });

  return query.data ?? null;
}
