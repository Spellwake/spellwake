import type { AiQuotaStatus } from "@spellwake/application-contracts";
import type {
  TableChatMessage,
  TableParticipantPreview,
  TableSummary,
} from "./tables-types";

export const teamOptions = Array.from("ABCDEF", (letter) => ({
  label: "Team " + letter,
  value: "team_" + letter.toLowerCase(),
}));

export function openTeams(key: string | null | undefined) {
  return key === "teams" || key === "alternating_teams";
}

export function teamIssue(key: string | null | undefined, seats: readonly { teamRef: string | null }[]) {
  if (!openTeams(key) || seats.length < 2) return null;
  const counts = new Map<string, number>();
  for (const { teamRef } of seats) {
    if (!teamRef || !teamOptions.some((option) => option.value === teamRef)) {
      return "Choose a team for every seat.";
    }
    counts.set(teamRef, (counts.get(teamRef) ?? 0) + 1);
  }
  if (counts.size < 2) return "Choose at least two teams.";
  if (key === "alternating_teams" && new Set(counts.values()).size > 1) {
    return "Alternating Teams needs equal team sizes.";
  }
  return null;
}

/** Pod assignments survive deckbuilding. Only the draft phase is waiting on packs. */
export function startingDraft(table: TableSummary, participants: readonly TableParticipantPreview[]) {
  return table.state === "drafting" &&
    (table.cardSource === "booster_draft" || table.cardSource === "cube_draft") &&
    (participants.some((p) => p.podIndex != null) || Boolean(table.ownPodSeats?.length));
}

/** Open Play constructed single games receive an explicit bot deck check. */
export function seatReady(table: TableSummary, player: TableParticipantPreview): boolean {
  if (player.controllerKind !== "ai") {
    return Boolean(player.isReady && (table.cardSource !== "constructed" || player.deckSubmitted));
  }
  return table.origin !== "player" || table.playMode !== "open" ||
    table.cardSource !== "constructed" || table.tournamentStructure !== "single_match" ||
    player.isReady === true;
}

/** A zero balance wins even when the account normally displays Unlimited. */
export function canUseAdvanced(quota: AiQuotaStatus | null) {
  return Boolean(
    quota &&
    (quota.remainingToday === null
      ? quota.displayUnlimited
      : quota.remainingToday > 0),
  );
}

/** Basic Bots are silently available unless the server reports an active cooldown. */
export function canUseBasic(quota: AiQuotaStatus | null) {
  return quota?.basicCooldown !== true;
}

/** Only new messages from other players should light the Chat dot. */
export function hasIncomingMessage(
  previous: readonly TableChatMessage[],
  current: readonly TableChatMessage[],
  self: string | null,
) {
  if (!current.length || previous === current) return false;
  const seen = new Set(previous.map((message) => message.id));
  return current.some(
    (message) =>
      message.kind === "message" &&
      message.senderAccountId &&
      message.senderAccountId !== self &&
      !seen.has(message.id),
  );
}

export type LobbySeat = {
  index: number;
  player: TableParticipantPreview | null;
  anonymous: boolean;
};
export type SeatPage = { label: string; seats: LobbySeat[] };

/** Registration pages are consecutive vacancies. Only the server can assign pods. */
export function seatPages(
  table: TableSummary,
  players: readonly TableParticipantPreview[],
  blind: boolean,
  assigned: boolean,
): SeatPage[] {
  const bySeat = new Map(players.map((p) => [p.seatIndex, p]));
  const occupied = new Set(table.occupiedSeats);
  const at = (index: number): LobbySeat => ({
    index,
    player: bySeat.get(index) ?? null,
    anonymous: blind && occupied.has(index),
  });
  if (assigned && blind) {
    return [
      {
        label: "Your draft pod",
        seats: (table.ownPodSeats?.length
          ? table.ownPodSeats
          : players.filter((p) => p.isSelf).map((p) => p.seatIndex)
        ).map(at),
      },
    ];
  }
  if (assigned) {
    const pods = new Map<number, LobbySeat[]>();
    for (const p of players) {
      if (p.podIndex == null) continue;
      const group = pods.get(p.podIndex) ?? [];
      group.push(at(p.seatIndex));
      pods.set(p.podIndex, group);
    }
    if (pods.size)
      return [...pods]
        .sort(([a], [b]) => a - b)
        .map(([index, seats]) => ({
          label: "Pod " + (index + 1) + " of " + pods.size,
          seats,
        }));
  }
  return Array.from(
    { length: Math.max(1, Math.ceil(table.targetSeats / 16)) },
    (_, page) => {
      const start = page * 16,
        end = Math.min(start + 16, table.targetSeats);
      return {
        label: "Seats " + (start + 1) + "–" + end,
        seats: Array.from({ length: end - start }, (_, i) => at(start + i)),
      };
    },
  );
}
