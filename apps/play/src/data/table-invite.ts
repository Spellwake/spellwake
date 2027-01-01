import {
  identifierSchema,
  eventVisibilitySchema,
} from "@spellwake/application-contracts";
import type { SupabaseClient } from "@supabase/supabase-js";
import { z } from "zod";
import { isTableUnavailable, type ApplicationApi } from "./application-api";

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

// Keep private codes out of request URLs and use the application API for all invitations.
export function tableInvitationClient(
  client: SupabaseClient,
  api: ApplicationApi,
) {
  async function bearer() {
    const { data } = await client.auth.getSession();
    const token = data.session?.access_token;
    if (!token) throw new Error("Sign in to use table invitations.");
    return token;
  }
  return {
    async preview(invite: TableInvite, signal: AbortSignal) {
      const res = await api.tableInvitation(
        await bearer(),
        { kind: "preview", ...invitation.parse(invite) },
        signal,
      );
      if (isTableUnavailable(res)) return null;
      if (res.status !== "success")
        throw new Error("Couldn’t open this invitation.");
      const result = previewSchema.parse(res.data);
      if (result?.state === "available" && result.event.id !== invite.eventId)
        throw new Error("Unexpected table.");
      return result;
    },
    async send(eventId: string, recipientId: string) {
      const res = await api.tableInvitation(await bearer(), {
        kind: "send",
        eventId: identifierSchema.parse(eventId),
        recipientId: identifierSchema.parse(recipientId),
      });
      if (res.status !== "success" || res.data !== true)
        throw new Error("Couldn’t invite this friend.");
    },
    async listWithFriend(
      friendId: string,
      signal: AbortSignal,
    ): Promise<FriendEventInvite[]> {
      const res = await api.listFriendEventInvitations(
        await bearer(),
        identifierSchema.parse(friendId),
        signal,
      );
      if (res.status !== "success")
        throw new Error("Couldn’t load table invitations.");
      return z.array(friendEventInviteSchema).parse(res.data ?? []);
    },
  };
}
