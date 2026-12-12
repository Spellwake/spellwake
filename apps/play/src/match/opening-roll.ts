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
