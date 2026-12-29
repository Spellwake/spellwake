import { ApplicationApi } from "./application-api";
import { describe, expect, test } from "bun:test";
import {
  tableInvitationClient,
  readTableInvite,
  tableInviteAddress,
  tableInviteLocation,
} from "./table-invite";

const eventId = "47e13f6d-12fe-46e4-a104-d49515b79d58";
const origin = "https://play.example.test";

describe("table invitations", () => {
  test("a private entry code stays in the fragment across sign-in", () => {
    for (const inviteCode of ["023abcABC123", "c7".repeat(16)]) {
      const invite = { eventId, inviteCode };
      const url = new URL(tableInviteAddress(origin, "/", invite));
      expect(url.pathname).toBe(`/events/${eventId}`);
      expect(url.search).toBe("");
      expect(readTableInvite(url)).toEqual(invite);
      expect(tableInviteLocation(invite)).toBe(`${url.pathname}${url.hash}`);
      expect(tableInviteAddress(origin, "/play/", invite)).toBe(
        `${origin}/play${url.pathname}${url.hash}`,
      );
    }
  });

  test("public and named invitations request confirmation without a credential", () => {
    const invite = { eventId, inviteCode: null };
    expect(tableInviteLocation(invite)).toBe(`/events/${eventId}#join`);
    expect(
      readTableInvite(new URL(tableInviteAddress(origin, "/", invite))),
    ).toEqual(invite);
  });

  test("rejoin routes and incomplete, malformed or unrelated links are not invites", () => {
    for (const path of [
      `/events/${eventId}`,
      `/events/${eventId}#invite=`,
      `/events/${eventId}#invite=abcdef&redirect=another`,
      `/events/${eventId}/draft#join`,
      `/events/${eventId}#invite=${"c".repeat(65)}`,
      "/events/garbage#join",
    ]) {
      expect(readTableInvite(new URL(path, origin))).toBeNull();
    }
  });
});

test("invitation previews and sends keep codes out of URLs and use the signed-in API", async () => {
  const calls: unknown[] = [];
  const api = ApplicationApi.create(origin, async (url, options) => {
    calls.push([
      url,
      new Headers(options?.headers).get("authorization"),
      JSON.parse(String(options?.body)),
    ]);
    return Response.json({
      status: "success",
      data: calls.length === 1 ? { state: "private" } : true,
    });
  })!;
  const client = {
    auth: {
      getSession: async () => ({
        data: { session: { access_token: "owner" } },
      }),
    },
  } as unknown as Parameters<typeof tableInvitationClient>[0];
  const invites = tableInvitationClient(client, api);
  const invite = { eventId, inviteCode: "secretCode" };
  expect(await invites.preview(invite, new AbortController().signal)).toEqual({
    state: "private",
  });
  const recipientId = crypto.randomUUID();
  await invites.send(eventId, recipientId);
  expect(calls).toEqual([
    [
      origin + "/v1/social/event-invitations",
      "Bearer owner",
      { kind: "preview", ...invite },
    ],
    [
      origin + "/v1/social/event-invitations",
      "Bearer owner",
      { kind: "send", eventId, recipientId },
    ],
  ]);
});
