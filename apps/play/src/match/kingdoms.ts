import type { PlayerSnapshot } from "@spellwake/application-contracts";

/** A role card belongs to the authorized participant, never to the camera seat. */
export function participantRole(
  snapshot: Pick<PlayerSnapshot, "players" | "viewerSeatId">,
  spectating: boolean,
) {
  if (spectating) return;
  const seat = snapshot.players.find((player) => player.seatId === snapshot.viewerSeatId);
  if (!seat?.kingdomsRole || seat.eliminated) return;
  return { seatId: seat.seatId, role: seat.kingdomsRole, revealed: !!seat.kingdomsRevealed };
}
