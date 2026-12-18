import type { ActiveSyncEventSummary } from "@spellwake/application-contracts";

// /match/:gameId expects a game ID. Passing game+context skips the extra matchGames lookup.
export function matchPath(
  matchId: string,
  spectator = false,
  gameId?: string | null,
  contextId?: string | null,
  eventId?: string | null,
  mode?: "open" | "collection" | null,
): string {
  const id = encodeURIComponent(matchId);
  if (spectator) return `/spectate/${id}`;
  const query = new URLSearchParams({ match: matchId });
  if (gameId) query.set("game", gameId);
  if (contextId) query.set("context", contextId);
  if (eventId) query.set("event", eventId);
  if (mode === "open") query.set("mode", "open");
  return `/match?${query.toString()}`;
}

export function activeEventPath(
  event: Pick<ActiveSyncEventSummary, "eventId" | "state" | "tournamentStructure">,
): string {
  const lobby = `/events/${encodeURIComponent(event.eventId)}`;
  switch (event.state) {
    case "lobby":
      return lobby;
    case "drafting":
      return `${lobby}/draft`;
    case "deckbuilding":
      return `${lobby}/deckbuild`;
    case "running":
      // A running table can still be waiting for admission. Only the lobby
      // can retry a failed start and follow the resulting match.
      return event.tournamentStructure === "single_match" ? lobby : `${lobby}/hub`;
  }
}
