import type { SocialPersonSummary } from "@spellwake/application-contracts";
import type { InviteCandidate } from "./lobby-sources";

/** The people a host can invite: reachable, and not at the table already. */
export function inviteCandidates(
  people: readonly Pick<
    SocialPersonSummary,
    "id" | "username" | "isDeleted" | "isBlocked"
  >[],
  seated: ReadonlySet<string>,
): InviteCandidate[] {
  return people
    .filter(
      (person) =>
        !person.isDeleted && !person.isBlocked && !seated.has(person.id),
    )
    .map((person) => ({
      id: person.id,
      name: person.username,
      portrait: null,
    }));
}

/** Why an invitation by name was refused, said briefly. */
export function inviteRefusal(errors: Record<string, string>): string {
  if (errors.player === "present") return "They’re already in this game.";
  if ("player" in errors) return "That player can’t be invited.";
  if ("invitation" in errors)
    return "Their invitation to this game was withdrawn.";
  if ("room" in errors) return "This game isn’t taking invitations now.";
  return "Couldn’t send invitation.";
}
