import { describe, expect, test } from "bun:test";
import { inviteCandidates, inviteRefusal } from "./invite-players";

const person = (
  id: string,
  flags: Partial<Record<"isDeleted" | "isBlocked", boolean>> = {},
) => ({
  id,
  username: `player_${id}`,
  isDeleted: false,
  isBlocked: false,
  ...flags,
});

describe("the people a host can invite", () => {
  test("leave out anyone seated, blocked or deleted", () => {
    const found = inviteCandidates(
      [
        person("a"),
        person("b", { isBlocked: true }),
        person("c", { isDeleted: true }),
        person("d"),
      ],
      new Set(["d"]),
    );
    expect(found).toEqual([{ id: "a", name: "player_a", portrait: null }]);
  });
});

describe("a refused invitation", () => {
  test("says why in words", () => {
    expect(inviteRefusal({ player: "present" })).toBe(
      "They’re already in this game.",
    );
    expect(inviteRefusal({ player: "unavailable" })).toBe(
      "That player can’t be invited.",
    );
    expect(inviteRefusal({ invitation: "revoked" })).toBe(
      "Their invitation to this game was withdrawn.",
    );
    expect(inviteRefusal({ room: "unavailable" })).toBe(
      "This game isn’t taking invitations now.",
    );
    expect(inviteRefusal({ session: "unauthorized" })).toBe(
      "Couldn’t send invitation.",
    );
  });
});
