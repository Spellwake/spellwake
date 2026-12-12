import type { ActiveSyncEventSummary } from "@spellwake/application-contracts";

// /match/:gameId expects a game ID. The session and event APIs return match IDs.
export function matchPath(matchId: string, spectator = false): string {
  const id = encodeURIComponent(matchId);
  return spectator ? `/spectate/${id}` : `/match?match=${id}`;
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
