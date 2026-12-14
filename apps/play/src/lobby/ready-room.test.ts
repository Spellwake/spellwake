import { expect, test } from "bun:test";
import {
  readyRoomDispositionSchema,
  roomDetailSchema,
} from "@spellwake/application-contracts";
import { readyDisposition, readySeat } from "./ready-room";

const id = (n: number) =>
  `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
function lobby(revision: string, peerReady: boolean) {
  return roomDetailSchema.parse({
    accountId: id(1),
    room: {
      id: id(4),
      hostId: id(2),
      formatId: id(5),
      profileId: id(6),
      mode: "collection",
      competitive: true,
      visibility: "private",
      state: "lobby",
      revision,
      structure: "bo3",
      configurationId: id(7),
      targetSeatCount: "2",
      countdownAt: null,
    },
    slots: {
      nextCursor: null,
      items: [1, 2].map((n) => ({
        id: id(10 + n),
        seatIndex: String(n - 1),
        accountId: id(n),
        controllerKind: "human",
        ready: n === 2 && peerReady,
        deckRevisionId: n === 1 ? id(13) : null,
      })),
    },
  });
}
const unknown = {
  status: "success",
  data: { state: "unknown", response: null },
} as const;
const accepted = {
  status: "success",
  data: {
    state: "accepted",
    response: {
      status: "success",
      data: { resourceId: id(4), revision: "2" },
    },
  },
} as const;

test("an unapplied stale ready becomes a journalable conflict only after checking again", async () => {
  let reads = 0;
  const stale = await readyDisposition(
    "1",
    async () => {
      reads++;
      return unknown;
    },
    async () => lobby("2", true),
  );
  expect(reads).toBe(2);
  expect(
    stale.status === "success" && readyRoomDispositionSchema.parse(stale.data),
  ).toEqual({
    state: "rejected",
    response: { status: "fail", data: { revision: "conflict" } },
  });
  let first = true;
  expect(
    await readyDisposition(
      "1",
      async () => {
        if (!first) return accepted;
        first = false;
        return unknown;
      },
      async () => lobby("2", true),
    ),
  ).toEqual(accepted);
  expect(
    await readyDisposition(
      "1",
      async () => unknown,
      async () => lobby("1", false),
    ),
  ).toEqual(unknown);
  expect(
    await readyDisposition(
      "1",
      async () => unknown,
      async () => null,
    ),
  ).toEqual(unknown);
});

test("one Ready click survives a peer racing it, without replaying the same revision", async () => {
  const attempts: string[] = [];
  const result = await readySeat(
    lobby("1", false),
    async () => (attempts.length ? lobby("2", true) : lobby("1", false)),
    async (revision) => {
      attempts.push(revision);
      return revision === "1"
        ? { state: "rejected", errors: { revision: "conflict" } }
        : { state: "accepted", ack: accepted.data.response.data };
    },
  );
  expect(attempts).toEqual(["1", "2"]);
  expect(result.state).toBe("accepted");
});

test("ready protects changed decks, rules and players, and respects existing readiness", async () => {
  const original = lobby("1", false);
  const noWrite = async (): Promise<never> => {
    throw new Error("unexpected write");
  };
  const deck = lobby("2", true);
  deck.slots.items[0]!.deckRevisionId = id(20);
  const rules = lobby("2", true);
  rules.room.configurationId = id(21);
  const players = lobby("2", true);
  players.slots.items[1]!.accountId = id(22);
  for (const next of [deck, rules, players, lobby("2", false)]) {
    expect((await readySeat(original, async () => next, noWrite)).state).toBe(
      "rejected",
    );
  }
  const already = lobby("2", false);
  already.slots.items[0]!.ready = true;
  expect((await readySeat(original, async () => already, noWrite)).state).toBe(
    "accepted",
  );
});
