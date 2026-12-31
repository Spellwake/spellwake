import { useMemo } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import type { DeckDetail } from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";

export interface LobbyDeckCandidate {
  id: string;
  revisionId: string;
  /** True when local cache or summary metadata already marks this deck invalid. */
  knownInvalid?: boolean;
}

export interface InspectLobbyDecksResult {
  issuesByRevision: Record<string, string>;
  hasValidDeck: boolean;
  checkedCount: number;
  hadFetchError: boolean;
}

/**
 * Matches `app.lobby_deck_issue` Commander format check (`format.key = 'commander'`),
 * falling back to format name when only display metadata is available.
 */
export function isCommanderFormat(
  formatKey: string | null | undefined,
  formatName?: string | null,
): boolean {
  return (
    formatKey?.trim().toLowerCase() === "commander" ||
    formatName?.trim().toLowerCase() === "commander"
  );
}

function parseEntryQuantity(quantity: string): bigint {
  try {
    return BigInt(quantity);
  } catch {
    return 0n;
  }
}

/**
 * Evaluates the structural deck completeness rules enforced by `app.lobby_deck_issue`
 * on `POST /v1/events/:id/ready`, without relying on browser-local `deckIssuesCacheAtom`.
 */
export function lobbyDeckCompletenessIssue(
  detail: DeckDetail,
  options: {
    expectedRevisionId?: string | null;
    allowCustomCards: boolean;
  },
): string | null {
  const { revision, deck } = detail;
  if (
    !revision ||
    (options.expectedRevisionId && revision.id !== options.expectedRevisionId)
  ) {
    return "Select an eligible deck.";
  }

  const customEntries = revision.customEntries ?? [];
  if (
    !options.allowCustomCards &&
    (deck.hasCustomCards || customEntries.length > 0)
  ) {
    return "Choose a deck with supported cards.";
  }

  const commander = isCommanderFormat(deck.format.key, deck.format.name);

  if (commander) {
    const hasUnresolvedPrinting = revision.entries.some(
      (entry) =>
        (entry.section === "main" || entry.section === "commander") &&
        entry.printingId === null,
    );
    if (hasUnresolvedPrinting) {
      return "Save this deck again to resolve its card printings.";
    }

    let totalCopies = 0n;
    let commanderRows = 0;
    let commanderCopies = 0n;

    for (const entry of revision.entries) {
      if (entry.section !== "main" && entry.section !== "commander") continue;
      const qty = parseEntryQuantity(entry.quantity);
      totalCopies += qty;
      if (entry.section === "commander") {
        commanderRows += 1;
        commanderCopies += qty;
      }
    }

    for (const entry of customEntries) {
      if (entry.section !== "main" && entry.section !== "commander") continue;
      const qty = parseEntryQuantity(entry.quantity);
      totalCopies += qty;
      if (entry.section === "commander") {
        commanderRows += 1;
        commanderCopies += qty;
      }
    }

    if (
      totalCopies !== 100n ||
      commanderRows < 1 ||
      commanderRows > 2 ||
      commanderCopies < 1n ||
      commanderCopies > 2n
    ) {
      return "Choose a complete Commander deck.";
    }
    return null;
  }

  let mainCopies = 0n;
  for (const entry of revision.entries) {
    if (entry.section === "main") {
      mainCopies += parseEntryQuantity(entry.quantity);
    }
  }
  for (const entry of customEntries) {
    if (entry.section === "main") {
      mainCopies += parseEntryQuantity(entry.quantity);
    }
  }
  if (mainCopies < 60n) {
    return "Choose a complete constructed deck.";
  }

  return null;
}

/**
 * Combines server 409 rejections, summary flags, inspected completeness issues,
 * and browser-local builder legality cache into a single deck eligibility result.
 */
export function resolveLobbyDeckIssue(params: {
  hasCustomCards?: boolean | undefined;
  allowCustomCards: boolean;
  cachedIssues?: readonly string[] | null | undefined;
  inspectedIssue?: string | null | undefined;
  rejectedIssue?: string | null | undefined;
}): { hasIssues: boolean; issueMessage: string | null } {
  const {
    hasCustomCards = false,
    allowCustomCards,
    cachedIssues,
    inspectedIssue,
    rejectedIssue,
  } = params;

  const issueMessage =
    rejectedIssue ??
    (!allowCustomCards && hasCustomCards
      ? "Choose a deck with supported cards."
      : null) ??
    inspectedIssue ??
    (cachedIssues && cachedIssues.length > 0 ? (cachedIssues[0] ?? null) : null);

  return {
    hasIssues: Boolean(issueMessage),
    issueMessage,
  };
}

/**
 * Extracts a deck-specific conflict message from a `POST /v1/events/:id/ready`
 * 409 response (`{ status: "fail", data: { deck: "..." } }`).
 */
export function extractDeckRejectionMessage(
  response: { status: string; data?: unknown },
): string | null {
  if (
    response.status !== "fail" ||
    !response.data ||
    typeof response.data !== "object"
  ) {
    return null;
  }
  const deckError = (response.data as Record<string, unknown>).deck;
  if (typeof deckError !== "string") return null;
  const trimmed = deckError.trim();
  return trimmed.length > 0 ? trimmed : null;
}

/**
 * Inspects uncached candidate decks with bounded concurrency (and optional
 * short-circuit on the first valid deck for JoinTableDialog) without N+1 bursts.
 */
export async function inspectLobbyDecks(options: {
  candidates: readonly LobbyDeckCandidate[];
  fetchDeck: (
    candidate: LobbyDeckCandidate,
    signal?: AbortSignal,
  ) => Promise<DeckDetail | null>;
  allowCustomCards: boolean;
  stopOnFirstValid?: boolean;
  concurrency?: number;
  signal?: AbortSignal;
}): Promise<InspectLobbyDecksResult> {
  const {
    candidates,
    fetchDeck,
    allowCustomCards,
    stopOnFirstValid = false,
    concurrency = 4,
    signal,
  } = options;

  const toInspect = candidates.filter((deck) => !deck.knownInvalid);
  const issuesByRevision: Record<string, string> = {};
  let hasValidDeck = false;
  let checkedCount = 0;
  let hadFetchError = false;

  if (toInspect.length === 0) {
    return { issuesByRevision, hasValidDeck, checkedCount, hadFetchError };
  }

  if (stopOnFirstValid) {
    for (const candidate of toInspect) {
      if (signal?.aborted) break;
      checkedCount += 1;
      const detail = await fetchDeck(candidate, signal).catch(() => null);
      if (signal?.aborted) break;
      if (!detail) {
        hadFetchError = true;
        continue;
      }
      const issue = lobbyDeckCompletenessIssue(detail, {
        expectedRevisionId: candidate.revisionId,
        allowCustomCards,
      });
      if (issue) {
        issuesByRevision[candidate.revisionId] = issue;
      } else {
        hasValidDeck = true;
        break;
      }
    }
    return { issuesByRevision, hasValidDeck, checkedCount, hadFetchError };
  }

  let cursor = 0;
  const workerCount = Math.max(1, Math.min(concurrency, toInspect.length));

  async function worker() {
    while (!signal?.aborted) {
      const idx = cursor++;
      if (idx >= toInspect.length) return;
      const candidate = toInspect[idx]!;
      checkedCount += 1;
      const detail = await fetchDeck(candidate, signal).catch(() => null);
      if (signal?.aborted) return;
      if (!detail) {
        hadFetchError = true;
        continue;
      }
      const issue = lobbyDeckCompletenessIssue(detail, {
        expectedRevisionId: candidate.revisionId,
        allowCustomCards,
      });
      if (issue) {
        issuesByRevision[candidate.revisionId] = issue;
      } else {
        hasValidDeck = true;
      }
    }
  }

  await Promise.all(Array.from({ length: workerCount }, () => worker()));
  return { issuesByRevision, hasValidDeck, checkedCount, hadFetchError };
}

const EMPTY_ISSUES: Record<string, string> = {};

/**
 * Hydrates authoritative deck completeness for format-matching decks when
 * `deckIssuesCacheAtom` is cold or stale. Each immutable `(deckId, revisionId)`
 * is fetched at most once and cached with `staleTime: Infinity` in React Query.
 */
export function useLobbyDeckReadiness(options: {
  enabled: boolean;
  decks: readonly LobbyDeckCandidate[];
  allowCustomCards: boolean;
  priorityRevisionIds?: readonly (string | null | undefined)[];
  stopOnFirstValid?: boolean;
}) {
  const {
    enabled,
    decks,
    allowCustomCards,
    priorityRevisionIds,
    stopOnFirstValid = false,
  } = options;
  const { state, services } = useAccount();
  const queryClient = useQueryClient();
  const owner =
    state.status === "ready" && state.session.accountId ? state.session : null;

  const orderedCandidates = useMemo(() => {
    const active = decks.filter((d) => !d.knownInvalid);
    if (active.length <= 1 || !priorityRevisionIds?.length) return active;
    const priority = new Set(
      priorityRevisionIds.filter(
        (id): id is string => typeof id === "string" && id.length > 0,
      ),
    );
    if (priority.size === 0) return active;
    const first: LobbyDeckCandidate[] = [];
    const rest: LobbyDeckCandidate[] = [];
    for (const deck of active) {
      if (priority.has(deck.revisionId)) first.push(deck);
      else rest.push(deck);
    }
    return [...first, ...rest];
  }, [decks, priorityRevisionIds]);

  const candidatesKey = useMemo(
    () =>
      orderedCandidates
        .map((d) => `${d.id}:${d.revisionId}`)
        .join(","),
    [orderedCandidates],
  );

  const shouldRun = Boolean(
    enabled && owner && services && orderedCandidates.length > 0,
  );

  const query = useQuery({
    queryKey: [
      "lobby-deck-readiness",
      owner?.accountId ?? "anon",
      allowCustomCards,
      stopOnFirstValid,
      candidatesKey,
    ],
    enabled: shouldRun,
    staleTime: Infinity,
    gcTime: 30 * 60_000,
    retry: false,
    queryFn: async ({ signal }) => {
      if (!owner || !services) {
        return {
          issuesByRevision: EMPTY_ISSUES,
          hasValidDeck: false,
          checkedCount: 0,
          hadFetchError: false,
        };
      }
      const token = await ownerBearer(services, owner);
      return inspectLobbyDecks({
        candidates: orderedCandidates,
        allowCustomCards,
        stopOnFirstValid,
        signal,
        fetchDeck: async (candidate, fetchSignal) => {
          return queryClient.fetchQuery({
            queryKey: [
              "lobby-deck-revision-detail",
              owner.accountId,
              candidate.id,
              candidate.revisionId,
            ],
            staleTime: Infinity,
            gcTime: 30 * 60_000,
            retry: false,
            queryFn: async ({ signal: innerSignal }) => {
              const combinedSignal =
                fetchSignal && innerSignal
                  ? AbortSignal.any([innerSignal, fetchSignal])
                  : (fetchSignal ?? innerSignal);
              const res = await services.api.deck(
                token,
                candidate.id,
                combinedSignal,
              );
              if (res.status !== "success") {
                throw new Error("Couldn’t inspect deck.");
              }
              return res.data;
            },
          });
        },
      });
    },
  });

  return {
    issuesByRevision: query.data?.issuesByRevision ?? EMPTY_ISSUES,
    hasValidDeck: query.data?.hasValidDeck ?? false,
    hadFetchError: query.data?.hadFetchError ?? false,
    pending: shouldRun && query.isPending,
    error: shouldRun && query.isError,
  };
}
