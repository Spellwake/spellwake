import type { roomDetailSchema } from "@spellwake/application-contracts";
import type { z } from "zod";
import type {
  ApiResponse,
  RoomControlDisposition,
} from "../data/application-api";
import type { RoomOutcome } from "./room-intents";

type Room = z.infer<typeof roomDetailSchema>;
type Read = () => Promise<Room | null>;
type Lookup = () => Promise<ApiResponse<RoomControlDisposition>>;

/** A stale revision can fail qualification before the writer records a
 * receipt. Once a newer revision is visible, the old write cannot commit.
 * Check the original receipt again in case it caused that advance itself. */
export async function readyDisposition(
  expectedRevision: string,
  lookup: Lookup,
  read: Read,
): ReturnType<Lookup> {
  const prior = await lookup();
  if (prior.status !== "success" || prior.data.state !== "unknown")
    return prior;
  const current = await read();
  if (!current || BigInt(current.room.revision) <= BigInt(expectedRevision))
    return prior;
  const confirmed = await lookup();
  if (confirmed.status !== "success" || confirmed.data.state !== "unknown")
    return confirmed;
  return {
    status: "success",
    data: {
      state: "rejected",
      response: { status: "fail", data: { revision: "conflict" } },
    },
  };
}

/** Carry consent across another player's Ready only. Changing rules, seats or
 * the player's own list requires a new click against the updated lobby. */
function sameTable(before: Room, after: Room) {
  const a = before.room;
  const b = after.room;
  return (
    before.accountId === after.accountId &&
    a.id === b.id &&
    a.hostId === b.hostId &&
    a.configurationId === b.configurationId &&
    a.formatId === b.formatId &&
    a.profileId === b.profileId &&
    a.mode === b.mode &&
    a.competitive === b.competitive &&
    a.structure === b.structure &&
    a.targetSeatCount === b.targetSeatCount &&
    a.visibility === b.visibility &&
    a.allowCustomCards === b.allowCustomCards &&
    a.shareHostDecks === b.shareHostDecks &&
    before.slots.items.length === after.slots.items.length &&
    before.slots.items.every((slot) =>
      after.slots.items.some(
        (other) =>
          slot.id === other.id &&
          slot.accountId === other.accountId &&
          slot.seatIndex === other.seatIndex &&
          slot.controllerKind === other.controllerKind &&
          slot.deckRevisionId === other.deckRevisionId,
      ),
    )
  );
}

export async function readySeat(
  shown: Room,
  read: Read,
  submit: (revision: string) => Promise<RoomOutcome<unknown>>,
): Promise<RoomOutcome<unknown>> {
  const changed = {
    state: "rejected",
    errors: { revision: "conflict" },
  } as const;
  // Race at most once with each of the other occupied seats.
  let basis = shown;
  for (let i = 0; i < shown.slots.items.length; i++) {
    const current = await read();
    if (!current) return { state: "unknown" };
    const own = current.slots.items.find(
      (slot) => slot.accountId === shown.accountId,
    );
    if (!own || !sameTable(shown, current)) return changed;
    if (own.ready) return { state: "accepted", ack: undefined };
    if (current.room.state !== "lobby") return changed;
    if (
      current.room.revision !== basis.room.revision &&
      !current.slots.items.some(
        (slot) =>
          slot.accountId !== current.accountId &&
          slot.ready !== basis.slots.items.find((s) => s.id === slot.id)?.ready,
      )
    )
      return changed;
    const outcome = await submit(current.room.revision);
    if (
      outcome.state !== "rejected" ||
      outcome.errors["revision"] !== "conflict"
    )
      return outcome;
    basis = current;
  }
  return changed;
}
