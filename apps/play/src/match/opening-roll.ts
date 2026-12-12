import type { TableOpening } from "@spellwake/application-contracts";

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
