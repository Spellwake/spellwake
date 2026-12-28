import {
  identifierSchema,
  eventVisibilitySchema,
} from "@spellwake/application-contracts";
import type { SupabaseClient } from "@supabase/supabase-js";
import { z } from "zod";
import type { ApplicationApi } from "./application-api";

const code = z.string().regex(/^[a-zA-Z0-9_-]{6,64}$/);
const invitation = z.object({
  eventId: identifierSchema,
  inviteCode: code.nullable(),
});
export type TableInvite = z.infer<typeof invitation>;
const heldKey = "spellwake.table-invite.v1";

export function tableInviteLocation({
  eventId,
  inviteCode,
}: TableInvite): string {
  return `/events/${encodeURIComponent(eventId)}#${inviteCode ? "invite=" + encodeURIComponent(inviteCode) : "join"}`;
}

export function tableInviteAddress(
  origin: string,
  base: string,
  invite: TableInvite,
): string {
  return new URL(base.replace(/\/$/, "") + tableInviteLocation(invite), origin)
    .href;
}

export function readTableInvite(location: {
  pathname: string;
  hash: string;
}): TableInvite | null {
  const eventId = /^\/events\/([^/]+)\/?$/.exec(location.pathname)?.[1];
  if (
    !eventId ||
    !(location.hash === "#join" || location.hash.startsWith("#invite="))
  )
    return null;
  const parsed = invitation.safeParse({
    eventId,
    inviteCode: location.hash === "#join" ? null : location.hash.slice(8),
  });
  return parsed.success ? parsed.data : null;
}

// Keep private link credentials out of query strings, redirects and referrers.
export function holdTableInvite(invite: TableInvite): void {
  try {
    window.sessionStorage.setItem(heldKey, JSON.stringify(invite));
  } catch {
    // Without tab storage the original link can still be reopened after sign-in.
  }
}

export function readHeldTableInvite(): TableInvite | null {
  try {
    const raw = window.sessionStorage.getItem(heldKey);
    if (!raw) return null;
    return invitation.parse(JSON.parse(raw));
  } catch {
    return null;
  }
}

export function takeHeldTableInvite(): TableInvite | null {
  const held = readHeldTableInvite();
  try {
    window.sessionStorage.removeItem(heldKey);
  } catch {
    // Storage may be unavailable in private browsing.
  }
  return held;
}

const previewSchema = z
  .discriminatedUnion("state", [
    z.object({
      state: z.literal("seated"),
      visibility: eventVisibilitySchema,
      inviteCode: code.nullable(),
      invited: z.array(identifierSchema),
    }),
    z.object({ state: z.literal("full") }),
    z.object({ state: z.literal("friends_only") }),
    z.object({ state: z.literal("private") }),
    z.object({
      state: z.literal("available"),
      inviteCode: code.nullable(),
      event: z
        .object({
          id: identifierSchema,
          title: z.string().min(1),
          play_mode: z.enum(["collection", "open"]),
          card_source: z.string().min(1),
          visibility: eventVisibilitySchema,
        })
        .catchall(z.unknown()),
    }),
  ])
  .nullable();

const friendEventInviteSchema = z.object({
  id: z.string().min(1),
  eventId: identifierSchema,
  title: z.string().min(1),
  senderId: identifierSchema,
  recipientId: identifierSchema,
  sentAt: z.string().min(1),
  state: z.enum(["open", "joined", "full", "started", "canceled", "expired"]),
});
export type TableInvitePreview = z.infer<typeof previewSchema>;
export type FriendEventInvite = z.infer<typeof friendEventInviteSchema>;

// Reuse the signed-in SDK client. Row-level access stays closed to unseated
// users. Only the constrained preview and host's named invitation are exposed.
export function tableInvitationClient(
  client: SupabaseClient,
  applicationApi?: ApplicationApi,
) {
  const api = client.schema("app");
  return {
    async preview(invite: TableInvite, signal: AbortSignal) {
      const { data, error } = await api
        .rpc("read_event_invitation", {
          p_event_id: invite.eventId,
          p_invite_code: invite.inviteCode,
        })
        .abortSignal(signal);
      if (error) throw new Error("Couldn’t open this invitation.");
      const result = previewSchema.parse(data);
      if (result?.state === "available" && result.event.id !== invite.eventId)
        throw new Error("Unexpected table.");
      return result;
    },
    async send(eventId: string, recipientId: string) {
      const { data, error } = await api.rpc("invite_event_friend", {
        p_event_id: identifierSchema.parse(eventId),
        p_recipient_id: identifierSchema.parse(recipientId),
      });
      if (error || !z.literal(true).safeParse(data).success)
        throw new Error("Couldn’t invite this friend.");
    },
    async listWithFriend(
      friendId: string,
      signal: AbortSignal,
    ): Promise<FriendEventInvite[]> {
      const parsedFriendId = identifierSchema.parse(friendId);
      if (applicationApi) {
        const { data: sessionData } = await client.auth.getSession();
        const bearer = sessionData.session?.access_token;
        if (!bearer) throw new Error("Couldn’t load table invitations.");
        const res = await applicationApi.listFriendEventInvitations(
          bearer,
          parsedFriendId,
          signal,
        );
        if (res.status !== "success") {
          throw new Error("Couldn’t load table invitations.");
        }
        return z.array(friendEventInviteSchema).parse(res.data ?? []);
      }
      const { data, error } = await api
        .rpc("list_friend_event_invitations", {
          p_friend_id: parsedFriendId,
        })
        .abortSignal(signal);
      if (error) throw new Error("Couldn’t load table invitations.");
      return z.array(friendEventInviteSchema).parse(data ?? []);
    },
  };
}
