import { describe, expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { ApplicationApi, isTableUnavailable } from "../../data/application-api";
import { tableInvitationClient } from "../../data/table-invite";
import { isMissingTable, removeUnavailableTable } from "./table-directory";
import { parseTableSummary } from "./tables-types";

const eventId = "47e13f6d-12fe-46e4-a104-d49515b79d58";
const origin = "https://play.example.test";

describe("stale table selections", () => {
  const directory = {
    isSuccess: true,
    isFetchedAfterMount: true,
    data: [{ id: eventId }],
  };

  test("waits for a successful directory load before discarding a deep link", () => {
    expect(isMissingTable({ ...directory, data: undefined }, "missing")).toBe(
      false,
    );
    expect(
      isMissingTable({ ...directory, isFetchedAfterMount: false }, "missing"),
    ).toBe(false);
    expect(isMissingTable({ ...directory, isSuccess: false }, "missing")).toBe(
      false,
    );
    expect(isMissingTable(directory, null)).toBe(false);
  });

  test("checks each target independently, including when the last row disappears", () => {
    expect(isMissingTable(directory, eventId)).toBe(false);
    expect(isMissingTable(directory, "removed")).toBe(true);
    expect(isMissingTable({ ...directory, data: [] }, eventId)).toBe(true);
  });

  test("evicts the failed join immediately and invalidates both directories without losing other rows", () => {
    const client = new QueryClient();
    const open = ["tables-directory", "open", "owner"];
    const collection = ["tables-directory", "collection", "owner"];
    const session = ["my-active-session", "owner"];
    const live = parseTableSummary({ id: "live" });
    client.setQueryData(open, [parseTableSummary({ id: eventId }), live]);
    client.setQueryData(collection, [live]);
    client.setQueryData(session, {});
    removeUnavailableTable(client, eventId);
    expect(client.getQueryData(open)).toEqual([live]);
    expect(client.getQueryData(collection)).toEqual([live]);
    for (const key of [open, collection, session]) {
      expect(client.getQueryState(key)?.isInvalidated).toBe(true);
    }
    client.clear();
  });
});

describe("unavailable table responses", () => {
  test("recognizes event failures without treating other rejections as missing tables", () => {
    for (const event of [
      "not_found",
      "event not found",
      "unavailable",
      "Event lobby unavailable.",
    ]) {
      expect(isTableUnavailable({ status: "fail", data: { event } })).toBe(
        true,
      );
    }
    for (const data of [
      { deck: "not_found" },
      { seats: "full" },
      { rate: "limited" },
      { event: "Bots are temporarily unavailable." },
    ]) {
      expect(isTableUnavailable({ status: "fail", data })).toBe(false);
    }
    expect(
      isTableUnavailable({
        status: "error",
        code: "unavailable",
        message: "Service unavailable.",
      }),
    ).toBe(false);
  });

  test("does not retry a definitive join failure, even for a non-JSON 404", async () => {
    for (const response of [
      Response.json(
        { status: "fail", data: { event: "event not found" } },
        { status: 404 },
      ),
      new Response("Not Found", { status: 404 }),
      Response.json({ status: "error", code: "not_found", message: "Missing" }),
    ]) {
      let attempts = 0;
      const api = ApplicationApi.create(origin, async () => {
        attempts++;
        return response;
      })!;
      expect(
        isTableUnavailable(await api.joinEventLobby("owner", eventId)),
      ).toBe(true);
      expect(attempts).toBe(1);
    }
  });

  test("missing invitation previews resolve like expired invitations, but outages still throw", async () => {
    const client = {
      auth: {
        getSession: async () => ({
          data: { session: { access_token: "owner" } },
        }),
      },
    } as unknown as Parameters<typeof tableInvitationClient>[0];
    const responses = [
      new Response(null, { status: 404 }),
      Response.json({ status: "fail", data: { event: "not_found" } }),
      Response.json({ status: "success", data: null }),
      Response.json({
        status: "error",
        code: "unavailable",
        message: "Service unavailable.",
      }),
    ];
    const api = ApplicationApi.create(origin, async () => responses.shift()!)!;
    const invites = tableInvitationClient(client, api);
    const preview = () =>
      invites.preview(
        { eventId, inviteCode: null },
        new AbortController().signal,
      );
    expect(await preview()).toBeNull();
    expect(await preview()).toBeNull();
    expect(await preview()).toBeNull();
    await expect(preview()).rejects.toThrow("Couldn’t open this invitation.");
  });
});
