import {
  identifierSchema,
  notificationSchema,
} from "@spellwake/application-contracts";
import { z } from "zod";

/** What an update is about, where the app knows; anything else is shown as sent. */
export type UpdateKind =
  | "trade-offer"
  | "trade-accepted"
  | "sold"
  | "game-invite"
  | "crucible-update"
  | "other";

/** One update as the Updates thread shows it. */
export type Update = {
  id: string;
  kind: UpdateKind;
  /** The server's own short line: "Trade offer received". */
  text: string;
  /** What the update is about: a trade, a listing or a game's lobby. */
  sourceRef: string;
  /** Who sent a game invitation; null for every other update. */
  fromId: string | null;
  /** Table invitations use the event confirmation, never the legacy room join. */
  eventId?: string;
  /** Non-null when a table invitation is no longer joinable (e.g. Cancelled, Started, Table full). */
  inviteStatusLabel?: string;
  /** Unread when it was read from the server; stays so for the visit that marks it. */
  isNew: boolean;
};

const KIND: Record<string, UpdateKind> = {
  trade_offer: "trade-offer",
  trade_accepted: "trade-accepted",
  market_sold: "sold",
  crucible_update: "crucible-update",
};

/** A game invitation's line before, or without, its sender's name. */
export const GAME_INVITE = "You’re invited to a game";
/** A game invitation names its lobby and its host instead of a line to show. */
const gameInviteSchema = z.object({
  roomId: identifierSchema,
  invitedBy: identifierSchema,
});
const tableInviteSchema = z.object({
  eventId: identifierSchema,
  invitedBy: identifierSchema,
});
function gameInvite(body: string): z.infer<typeof gameInviteSchema> | null {
  try {
    const parsed = gameInviteSchema.safeParse(JSON.parse(body));
    return parsed.success ? parsed.data : null;
  } catch {
    return null;
  }
}

/**
 * The updates that read as the contract says, unread first. The server keeps
 * no time for an update, so within each group they keep the order it sent.
 */
export function updates(items: readonly unknown[]): Update[] {
  const read = items.flatMap((item): Update[] => {
    const parsed = notificationSchema.safeParse(item);
    if (!parsed.success) return [];
    const { id, sourceKind, sourceRef, body, readAt } = parsed.data;
    // Direct messages have their own threads & unread counters; never leak into Updates.
    if (sourceKind === "dm_message") return [];
    const isNew = readAt === null;
    if (sourceKind === "event_invite") {
      try {
        const table = tableInviteSchema.parse(JSON.parse(body));
        if (table.eventId !== sourceRef) return [];
        return [{
          id, kind: "game-invite", text: GAME_INVITE, sourceRef,
          fromId: table.invitedBy, eventId: table.eventId, isNew,
        }];
      } catch {
        return [];
      }
    }
    if (sourceKind === "room_invite") {
      // One that names no lobby is still shown, and leads nowhere.
      const invite = gameInvite(body);
      return [
        {
          id,
          kind: invite ? "game-invite" : "other",
          text: GAME_INVITE,
          sourceRef: invite?.roomId ?? sourceRef,
          fromId: invite?.invitedBy ?? null,
          isNew,
        },
      ];
    }
    return [
      {
        id,
        kind: KIND[sourceKind] ?? "other",
        text: body,
        sourceRef,
        fromId: null,
        isNew,
      },
    ];
  });
  return [
    ...read.filter((update) => update.isNew),
    ...read.filter((update) => !update.isNew),
  ];
}

/** The unread updates to mark read, a hundred at most, as the server takes them. */
export function toMarkRead(list: readonly Update[]): string[] {
  return list
    .filter((update) => update.isNew)
    .slice(0, 100)
    .map((update) => update.id);
}

/** A game invitation's line once its sender's name is known. */
export function named(
  update: Update,
  names: ReadonlyMap<string, string>,
): Update {
  const name = update.fromId ? names.get(update.fromId) : undefined;
  return update.kind === "game-invite" && name
    ? { ...update, text: `${name} invited you to a game` }
    : update;
}

/** Where an update leads: a trade's room, your listings, a game's lobby, or nowhere. */
export type UpdateTarget =
  | { to: "trade"; tradeId: string }
  | { to: "listings" }
  | { to: "game"; roomId: string }
  | { to: "table"; eventId: string }
  | { to: "crucible" }
  | null;
export function targetOf(update: Update): UpdateTarget {
  if (update.kind === "game-invite" && update.eventId)
    return { to: "table", eventId: update.eventId };
  if (update.kind === "game-invite")
    return { to: "game", roomId: update.sourceRef };
  if (update.kind === "trade-offer")
    return { to: "trade", tradeId: update.sourceRef };
  if (update.kind === "sold") return { to: "listings" };
  if (update.kind === "crucible-update") return { to: "crucible" };
  return null;
}

/** The other person in a trade, from the side the viewer is on. */
export function otherParty(
  trade: { sender: { id: string }; recipient: { id: string } },
  accountId: string,
): string {
  return trade.sender.id === accountId ? trade.recipient.id : trade.sender.id;
}
