import { expect, test } from "bun:test";
import {
  tableOpeningSchema,
  openingChoiceResponseSchema,
} from "@spellwake/application-contracts";
import { displayedOpening, launchRoll, lobbyOpening, openingDice, openingScores } from "./opening-roll";

const seatIds = [1, 2, 3, 4].map(
  (n) => `00000000-0000-4000-8000-00000000000${n}`,
);
const opening = tableOpeningSchema.parse({
  gameId: "00000000-0000-4000-8000-000000000006",
  chooserSeatId: seatIds[3],
  firstSeatId: null,
  yourChoice: false,
  seats: seatIds.map((seatId) => ({
    seatId,
    name: "Player",
    aiTier: null,
    diceId: seatIds[2],
  })),
  rollRounds: [
    [7, 19, 4, 19],
    [8, 8],
    [1, 12],
  ],
});

test("ties reroll in original seat order until the server chooser wins", () => {
  expect([...openingScores(opening)!.values()]).toEqual([
    [7],
    [19, 8, 1],
    [4],
    [19, 8, 12],
  ]);
  expect(openingScores({ ...opening, chooserSeatId: seatIds[0]! })).toBeNull();
  expect(
    openingScores({ ...opening, rollRounds: [[7, 19, 4, 19], [15]] }),
  ).toBeNull();
  expect(
    tableOpeningSchema.safeParse({ ...opening, rollRounds: [] }).success,
  ).toBe(false);
  expect(
    tableOpeningSchema.safeParse({ ...opening, rollRounds: [[0, 21]] }).success,
  ).toBe(false);
});

test("opening choice accepts the native response for duels and multiplayer", () => {
  const selection = {
    gameId: opening.gameId,
    chooserSeatId: seatIds[3],
    firstSeatId: seatIds[1],
    yourChoice: true,
    rolls: [4, 18],
  };
  expect(openingChoiceResponseSchema.safeParse(selection).success).toBe(true);
  expect(
    openingChoiceResponseSchema.safeParse({
      ...selection,
      seatIds,
      rolls: opening.rollRounds[0],
      rollRounds: opening.rollRounds,
    }).success,
  ).toBe(true);
});

test("the roll handed to a connecting table is read-only and belongs to this launch", () => {
  const reservation = {
    matchId: "match", eventId: "event", mode: "open", structure: "bo1",
    eventPairingId: null, state: "ready", opening: { ...opening, yourChoice: true },
  } as const;
  expect(launchRoll(reservation, "event", "match", opening.gameId)).toEqual(opening);
  expect(reservation.opening.yourChoice).toBe(true);
  const active = { ...reservation, state: "active", opening: { ...opening, firstSeatId: seatIds[2]! } };
  const { opening: last, ...live } = active;
  expect(displayedOpening(live, active)?.opening).toEqual(last);
  expect(displayedOpening(live, reservation)?.opening?.yourChoice).toBe(false);
  expect(displayedOpening({ ...live, structure: "bo3" }, active)?.opening).toBeUndefined();
  expect(displayedOpening({ ...live, matchId: "next" }, active)?.opening).toBeUndefined();
  expect(displayedOpening({ ...live, eventId: "next" }, active)?.opening).toBeUndefined();
  expect(launchRoll(active, "event", "match")).toEqual(active.opening);
  expect(launchRoll(active, "other", "match")).toBeUndefined();
  expect(launchRoll(active, "event", "other")).toBeUndefined();
  expect(launchRoll(active, "event", "match", "other")).toBeUndefined();
  expect(launchRoll({ ...active, state: "completed" }, "event", "match")).toBeUndefined();
  expect(launchRoll(null, "event", "match")).toBeUndefined();
});

test("opening rolls preserve the sorted lobby identities through rerolls", () => {
  const roll = {
    ...opening,
    seats: opening.seats.map((s, i) => i ? { ...s, name: null, aiTier: "advanced" } : s),
  };
  const players = ["Host", "Onyx", "Alchemist", "Chronicle"].map((username, i) => ({
    seatIndex: i * 2, username, controllerKind: i ? "ai" : "human",
  })).reverse();
  const result = lobbyOpening(roll, players);
  expect(result.seats.map((s) => s.name)).toEqual(["Player", "Onyx", "Alchemist", "Chronicle"]);
  expect(openingScores(result)).toEqual(openingScores(roll));
  expect(lobbyOpening(roll, players.slice(1))).toBe(roll);
});

test("viewer-first dice retain the owner and every tied roll before rotating", () => {
  const custom = {
    ...opening, seats: opening.seats.map((seat, i) => ({ ...seat, diceId: seatIds[i]! })),
  };
  expect(openingDice(custom, 3).map(({ seat, diceId, faces }) =>
    [seat.seatId, diceId, faces],
  )).toEqual([
    [seatIds[3]!, seatIds[3]!, [19, 8, 12]],
    [seatIds[0]!, seatIds[0]!, [7]],
    [seatIds[1]!, seatIds[1]!, [19, 8, 1]],
    [seatIds[2]!, seatIds[2]!, [4]],
  ]);
  expect(openingDice({ ...opening, chooserSeatId: seatIds[0]! }, 0)).toEqual([]);
});
