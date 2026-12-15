import type { ActiveMatchSummary, TableOpening } from "@spellwake/application-contracts";

/** A queue reservation has no event. Bind the decision to the exact game
 * announced by the room handoff or the match's games list instead. */
export function reservedOpening(
  session: ActiveMatchSummary | null | undefined,
  matchId: string | null,
  gameId: string | undefined,
): TableOpening | undefined {
  if (!gameId || session?.state !== "ready" || session.matchId !== matchId ||
      session.opening?.gameId !== gameId) return undefined;
  return session.opening;
}

/** Each reroll contains just the tied leaders, in their original seat order. */
export function openingScores(opening: TableOpening) {
  const faces = new Map<string, number[]>();
  let contenders = opening.seats;
  for (const round of opening.rollRounds) {
    if (round.length !== contenders.length || contenders.length < 2)
      return null;
    const high = Math.max(...round);
    contenders = contenders.filter(({ seatId }, index) => {
      const face = round[index]!;
      faces.set(seatId, [...(faces.get(seatId) ?? []), face]);
      return face === high;
    });
  }
  if (
    contenders.length !== 1 ||
    contenders[0]?.seatId !== opening.chooserSeatId
  )
    return null;
  return faces;
}

/** The session RPC orders opening seats by seat_index. Match IDs and lobby
 * participant IDs differ, so never derive a second identity from a match ID. */
export function lobbyOpening(
  opening: TableOpening,
  participants: readonly {seatIndex: number; controllerKind: string; username: string}[],
): TableOpening {
  const seats = [...participants].sort((a, b) => a.seatIndex - b.seatIndex);
  if (seats.length !== opening.seats.length || opening.seats.some(
    (seat, i) => Boolean(seat.aiTier) !== (seats[i]?.controllerKind === "ai"),
  )) return opening;
  return {
    ...opening,
    seats: opening.seats.map((seat, i) =>
      seat.aiTier && seats[i]?.username ? { ...seat, name: seats[i]!.username } : seat,
    ),
  };
}

/** An active session may omit the opening after the reservation commits.
 * Preserve only the display result, never an older actionable session. */
export function displayedOpening(
  current: ActiveMatchSummary | null | undefined,
  previous: ActiveMatchSummary | null | undefined,
): ActiveMatchSummary | undefined {
  if (!current) return undefined;
  if (current.state === "active" && !current.opening && current.structure === "bo1" &&
      current.eventId && current.eventId === previous?.eventId &&
      current.matchId === previous.matchId && previous.opening && !previous.opening.preparing) {
    return { ...current, opening: { ...previous.opening, yourChoice: false } };
  }
  return current;
}

/** Keep the public roll on screen while the same game connects. A cached
 * reservation never grants the right to submit another opening choice. */
export function launchRoll(
  match: ActiveMatchSummary | null | undefined,
  eventId: string | undefined,
  matchId: string | null,
  gameId?: string | null,
): TableOpening | undefined {
  if (!eventId || !match?.opening || match.eventId !== eventId ||
      match.matchId !== matchId || (gameId && match.opening.gameId !== gameId) ||
      (match.state !== "ready" && match.state !== "active")) return undefined;
  return { ...match.opening, yourChoice: false };
}

export type RolledSeat = {
  seat: TableOpening["seats"][number];
  diceId: string;
  faces: readonly number[];
};

/** A ranked duel can arrive before the account summary or lobby lineup. */
export function openingViewerIndex(
  opening: TableOpening, viewerSeatId: string | undefined, lineupIndex: number,
): number {
  const seat = opening.seats.findIndex(s => s.seatId === viewerSeatId);
  if (seat >= 0) return seat;
  if (lineupIndex >= 0 && lineupIndex < opening.seats.length) return lineupIndex;
  const chooser = opening.seats.findIndex(s => s.seatId === opening.chooserSeatId);
  if (opening.yourChoice) return chooser;
  if (!opening.firstSeatId && opening.seats.length === 2 && chooser >= 0) return 1 - chooser;
  return -1;
}

/** Resolve ties in server order before rotating the display to the viewer. */
export function openingDice(opening: TableOpening, viewerIndex: number): RolledSeat[] {
  // Keep seats in order while the server is waiting to generate the roll.
  const scores = opening.preparing || opening.fromPreviousGame
    ? new Map(opening.seats.map(seat => [seat.seatId, []]))
    : openingScores(opening);
  if (!scores) return [];
  const seats = opening.seats.map(seat => ({
    seat, diceId: seat.diceId, faces: scores.get(seat.seatId)!,
  }));
  return viewerIndex > 0 ? [...seats.slice(viewerIndex), ...seats.slice(0, viewerIndex)] : seats;
}
